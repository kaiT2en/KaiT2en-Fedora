// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 André Eikmeyer <andre.eikmeyer@kait2en.org>
//! Kernel Bluetooth management (MGMT) helpers for passive AirDrop sender
//! monitoring and LE scan/advertising timing.
//!
//! Using a kernel advertisement monitor keeps adapter discovery stopped, so
//! Linux's passive accept-list scan continues to reconnect paired BLE mice
//! and keyboards after sleep or idle without enabling experimental BlueZ
//! D-Bus interfaces.

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};

const BTPROTO_HCI: libc::c_int = 1;
const HCI_CHANNEL_CONTROL: u16 = 3;
const HCI_DEV_NONE: u16 = 0xffff;
const HCI_MAX_AD_LENGTH: usize = 31;

const MGMT_EV_CMD_COMPLETE: u16 = 0x0001;
const MGMT_EV_CMD_STATUS: u16 = 0x0002;
const MGMT_EV_INDEX_REMOVED: u16 = 0x0005;
const MGMT_EV_NEW_SETTINGS: u16 = 0x0006;
const MGMT_EV_DEVICE_FOUND: u16 = 0x0012;
const MGMT_EV_ADV_MONITOR_REMOVED: u16 = 0x002c;
const MGMT_EV_ADV_MONITOR_DEVICE_FOUND: u16 = 0x002f;

const MGMT_SETTING_POWERED: u32 = 1 << 0;

const MGMT_OP_READ_INFO: u16 = 0x0004;
const MGMT_OP_READ_DEF_SYSTEM_CONFIG: u16 = 0x004b;
const MGMT_OP_SET_DEF_SYSTEM_CONFIG: u16 = 0x004c;
const MGMT_OP_READ_ADV_MONITOR_FEATURES: u16 = 0x0051;
const MGMT_OP_ADD_ADV_PATTERNS_MONITOR: u16 = 0x0052;
const MGMT_OP_REMOVE_ADV_MONITOR: u16 = 0x0053;

/// LE advertising min/max interval, in units of 0.625 ms (net/bluetooth/mgmt_config.c)
const LE_ADV_MIN_INTERVAL: u16 = 0x000a;
const LE_ADV_MAX_INTERVAL: u16 = 0x000b;
/// LE scan interval and window for advertisement monitors, in units of 0.625 ms
const LE_SCAN_INT_ADV_MONITOR: u16 = 0x0013;
const LE_SCAN_WINDOW_ADV_MONITOR: u16 = 0x0014;

const BDADDR_LE_PUBLIC: u8 = 0x01;
const BDADDR_LE_RANDOM: u8 = 0x02;

#[repr(C)]
struct SockaddrHci {
    family: libc::sa_family_t,
    dev: u16,
    channel: u16,
}

/// LE scan timing in units of 0.625 ms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanTiming {
    pub interval: u16,
    pub window: u16,
}

/// LE advertising interval range in units of 0.625 ms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdvTiming {
    pub min: u16,
    pub max: u16,
}

/// One byte pattern for `MGMT_OP_ADD_ADV_PATTERNS_MONITOR`.
#[derive(Debug, Clone, Copy)]
pub struct AdvPattern<'a> {
    pub ad_type: u8,
    pub offset: u8,
    pub value: &'a [u8],
}

/// Relevant events read from an `AdvMonitor` management socket.
#[derive(Debug, PartialEq, Eq)]
pub enum MonitorEvent<'a> {
    DeviceFound { addr: [u8; 6], eir: &'a [u8] },
    Stopped,
    Other,
}

struct Mgmt(OwnedFd);

impl Mgmt {
    fn open() -> Result<Self> {
        // SAFETY: plain socket call, the result is checked.
        let fd = unsafe { libc::socket(libc::AF_BLUETOOTH, libc::SOCK_RAW | libc::SOCK_CLOEXEC, BTPROTO_HCI) };
        if fd < 0 {
            return Err(io::Error::last_os_error()).context("Bluetooth management socket");
        }
        // SAFETY: fd is a new descriptor owned by nobody else.
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let addr = SockaddrHci { family: libc::AF_BLUETOOTH as _, dev: HCI_DEV_NONE, channel: HCI_CHANNEL_CONTROL };
        // SAFETY: addr is a valid sockaddr_hci of the given size.
        let r = unsafe {
            libc::bind(
                fd.as_raw_fd(),
                &addr as *const SockaddrHci as *const libc::sockaddr,
                std::mem::size_of::<SockaddrHci>() as libc::socklen_t,
            )
        };
        if r < 0 {
            return Err(io::Error::last_os_error()).context("bind the Bluetooth management socket");
        }
        let timeout = libc::timeval { tv_sec: 2, tv_usec: 0 };
        // SAFETY: timeout is a valid timeval of the given size.
        unsafe {
            libc::setsockopt(
                fd.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_RCVTIMEO,
                &timeout as *const libc::timeval as *const libc::c_void,
                std::mem::size_of::<libc::timeval>() as libc::socklen_t,
            );
        }
        Ok(Self(fd))
    }

    /// Sends `opcode` for adapter `index` and returns the parameters of
    /// its Command Complete event.
    fn command(&self, opcode: u16, index: u16, params: &[u8]) -> Result<Vec<u8>> {
        ensure!(params.len() <= u16::MAX as usize, "Bluetooth management command too large");
        let mut msg = Vec::with_capacity(6 + params.len());
        msg.extend(opcode.to_le_bytes());
        msg.extend(index.to_le_bytes());
        msg.extend((params.len() as u16).to_le_bytes());
        msg.extend(params);
        loop {
            // SAFETY: msg is a valid buffer of the given length.
            let written = unsafe { libc::write(self.0.as_raw_fd(), msg.as_ptr().cast(), msg.len()) };
            if written >= 0 {
                ensure!(written as usize == msg.len(), "short write to Bluetooth management socket");
                break;
            }
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err).context("Bluetooth management command");
        }
        let started = std::time::Instant::now();
        let mut buf = [0u8; 1024];
        while started.elapsed() < Duration::from_secs(2) {
            // SAFETY: buf is a valid buffer of the given length.
            let n = unsafe { libc::read(self.0.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
            if n < 0 {
                let err = io::Error::last_os_error();
                if err.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(err).context("Bluetooth management reply");
            }
            let n = n as usize;
            if n < 9 {
                continue;
            }
            let event = u16::from_le_bytes([buf[0], buf[1]]);
            let ev_index = u16::from_le_bytes([buf[2], buf[3]]);
            let param_len = u16::from_le_bytes([buf[4], buf[5]]) as usize;
            if ev_index != index || param_len < 3 || 6 + param_len > n {
                continue;
            }
            let ev_opcode = u16::from_le_bytes([buf[6], buf[7]]);
            if ev_opcode != opcode {
                continue;
            }
            let status = buf[8];
            match event {
                MGMT_EV_CMD_COMPLETE if status == 0 => return Ok(buf[9..6 + param_len].to_vec()),
                MGMT_EV_CMD_COMPLETE | MGMT_EV_CMD_STATUS => {
                    bail!("Bluetooth management command {opcode:#06x} failed with status {status:#04x}")
                }
                _ => {}
            }
        }
        bail!("no reply to Bluetooth management command {opcode:#06x}")
    }
}

/// Registered kernel LE advertisement monitor and its non-blocking event socket.
/// Dropping it removes the handle if `close()` was not called.
pub struct AdvMonitor {
    fd: OwnedFd,
    index: u16,
    handle: u16,
}

impl AdvMonitor {
    pub fn add(index: u16, patterns: &[AdvPattern<'_>]) -> Result<Self> {
        let params = encode_adv_patterns(patterns)?;
        let mgmt = Mgmt::open()?;
        let reply = mgmt.command(MGMT_OP_ADD_ADV_PATTERNS_MONITOR, index, &params)?;
        ensure!(reply.len() >= 2, "short reply to MGMT_OP_ADD_ADV_PATTERNS_MONITOR");
        let handle = u16::from_le_bytes([reply[0], reply[1]]);
        ensure!(handle != 0, "kernel returned invalid advertisement monitor handle 0");

        // Verify the adapter is still powered after binding the event socket so
        // a power-off between the D-Bus check and monitor setup cannot be missed.
        let info = match mgmt.command(MGMT_OP_READ_INFO, index, &[]) {
            Ok(info) => info,
            Err(err) => {
                let _ = remove_adv_monitor(index, handle);
                return Err(err);
            }
        };
        if !parse_read_info_powered(&info) {
            let _ = remove_adv_monitor(index, handle);
            return Err(crate::ble::BluetoothOff.into());
        }

        let fd = mgmt.0;
        if let Err(err) = set_nonblocking(fd.as_raw_fd()) {
            let _ = remove_adv_monitor(index, handle);
            return Err(err).context("set management socket non-blocking");
        }
        Ok(Self { fd, index, handle })
    }

    pub fn handle(&self) -> u16 {
        self.handle
    }

    pub fn as_raw_fd(&self) -> libc::c_int {
        self.fd.as_raw_fd()
    }

    /// Reads one queued event from the non-blocking socket, or `Ok(None)` when empty.
    pub fn read_event<'a>(&self, buf: &'a mut [u8]) -> io::Result<Option<MonitorEvent<'a>>> {
        loop {
            // SAFETY: buf is a valid writable buffer of the given length.
            let n = unsafe { libc::read(self.fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
            if n < 0 {
                let err = io::Error::last_os_error();
                match err.kind() {
                    io::ErrorKind::WouldBlock => return Ok(None),
                    io::ErrorKind::Interrupted => continue,
                    _ => return Err(err),
                }
            }
            if n == 0 {
                return Ok(Some(MonitorEvent::Stopped));
            }
            return Ok(Some(parse_monitor_event(&buf[..n as usize], self.index, self.handle)));
        }
    }

    /// Removes the monitor from the kernel.
    pub fn close(mut self) -> Result<()> {
        let handle = std::mem::replace(&mut self.handle, 0);
        if handle != 0 {
            remove_adv_monitor(self.index, handle)?;
        }
        Ok(())
    }
}

impl Drop for AdvMonitor {
    fn drop(&mut self) {
        let handle = std::mem::replace(&mut self.handle, 0);
        if handle != 0 {
            let _ = remove_adv_monitor(self.index, handle);
        }
    }
}

fn parse_read_info_powered(reply: &[u8]) -> bool {
    // mgmt_rp_read_info: bdaddr(6) + version(1) + manufacturer(2) + supported(4) + current(4)
    let Some(bytes) = reply.get(13..17) else { return false };
    let current = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    current & MGMT_SETTING_POWERED != 0
}

fn set_nonblocking(fd: libc::c_int) -> io::Result<()> {
    // SAFETY: valid open file descriptor.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: valid open file descriptor and flags from F_GETFL.
    if unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn encode_adv_patterns(patterns: &[AdvPattern<'_>]) -> Result<Vec<u8>> {
    ensure!(!patterns.is_empty() && patterns.len() <= u8::MAX as usize, "invalid pattern count");
    let mut params = Vec::with_capacity(1 + patterns.len() * (3 + HCI_MAX_AD_LENGTH));
    params.push(patterns.len() as u8);
    for p in patterns {
        ensure!(
            !p.value.is_empty() && (p.offset as usize) + p.value.len() <= HCI_MAX_AD_LENGTH,
            "advertisement pattern out of bounds"
        );
        params.push(p.ad_type);
        params.push(p.offset);
        params.push(p.value.len() as u8);
        params.extend_from_slice(p.value);
        params.resize(params.len() + HCI_MAX_AD_LENGTH - p.value.len(), 0);
    }
    Ok(params)
}

fn parse_monitor_event(packet: &[u8], index: u16, handle: u16) -> MonitorEvent<'_> {
    if packet.len() < 6 {
        return MonitorEvent::Other;
    }
    let event = u16::from_le_bytes([packet[0], packet[1]]);
    let ev_index = u16::from_le_bytes([packet[2], packet[3]]);
    let param_len = u16::from_le_bytes([packet[4], packet[5]]) as usize;
    if ev_index != index {
        return MonitorEvent::Other;
    }
    let Some(params) = packet.get(6..6 + param_len) else {
        return MonitorEvent::Other;
    };
    match event {
        MGMT_EV_INDEX_REMOVED => MonitorEvent::Stopped,
        MGMT_EV_NEW_SETTINGS if params.len() >= 4 => {
            let settings = u32::from_le_bytes([params[0], params[1], params[2], params[3]]);
            if settings & MGMT_SETTING_POWERED == 0 {
                MonitorEvent::Stopped
            } else {
                MonitorEvent::Other
            }
        }
        MGMT_EV_ADV_MONITOR_REMOVED if params.len() >= 2 => {
            let removed = u16::from_le_bytes([params[0], params[1]]);
            if removed == handle { MonitorEvent::Stopped } else { MonitorEvent::Other }
        }
        MGMT_EV_DEVICE_FOUND => parse_device_found(params),
        MGMT_EV_ADV_MONITOR_DEVICE_FOUND if params.len() >= 2 => {
            let ev_handle = u16::from_le_bytes([params[0], params[1]]);
            // Handle 0 is emitted for software-filtered monitors (no controller offload);
            // non-zero handles identify a controller-offloaded monitor.
            if ev_handle == 0 || ev_handle == handle {
                parse_device_found(&params[2..])
            } else {
                MonitorEvent::Other
            }
        }
        _ => MonitorEvent::Other,
    }
}

fn parse_device_found(params: &[u8]) -> MonitorEvent<'_> {
    // mgmt_addr_info (7) + rssi (1) + flags (4) + eir_len (2) = 14 bytes
    if params.len() < 14 {
        return MonitorEvent::Other;
    }
    let addr_type = params[6];
    if addr_type != BDADDR_LE_PUBLIC && addr_type != BDADDR_LE_RANDOM {
        return MonitorEvent::Other;
    }
    let eir_len = u16::from_le_bytes([params[12], params[13]]) as usize;
    let Some(eir) = params.get(14..14 + eir_len) else {
        return MonitorEvent::Other;
    };
    let mut addr = [0u8; 6];
    addr.copy_from_slice(&params[0..6]);
    MonitorEvent::DeviceFound { addr, eir }
}

/// Active advertisement monitor handles registered on adapter `index`.
pub fn adv_monitor_handles(index: u16) -> Result<Vec<u16>> {
    let reply = Mgmt::open()?.command(MGMT_OP_READ_ADV_MONITOR_FEATURES, index, &[])?;
    parse_adv_monitor_handles(&reply)
}

fn parse_adv_monitor_handles(reply: &[u8]) -> Result<Vec<u16>> {
    // supported (4) + enabled (4) + max_handles (2) + max_patterns (1) + num_handles (2) = 13
    ensure!(reply.len() >= 13, "short reply to MGMT_OP_READ_ADV_MONITOR_FEATURES");
    let count = u16::from_le_bytes([reply[11], reply[12]]) as usize;
    let bytes = reply.get(13..13 + count * 2).context("truncated advertisement monitor handle list")?;
    Ok(bytes.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect())
}

/// Removes a single advertisement monitor handle from adapter `index`.
pub fn remove_adv_monitor(index: u16, handle: u16) -> Result<()> {
    // Handle 0 removes every monitor on the adapter, including other clients'.
    ensure!(handle != 0, "refusing to remove all advertisement monitors");
    Mgmt::open()?.command(MGMT_OP_REMOVE_ADV_MONITOR, index, &handle.to_le_bytes())?;
    Ok(())
}

/// The value of TLV `kind` in a system configuration.
fn tlv_u16(mut data: &[u8], kind: u16) -> Option<u16> {
    while data.len() >= 3 {
        let t = u16::from_le_bytes([data[0], data[1]]);
        let len = data[2] as usize;
        let value = data.get(3..3 + len)?;
        if t == kind && len == 2 {
            return Some(u16::from_le_bytes([value[0], value[1]]));
        }
        data = &data[3 + len..];
    }
    None
}

/// The LE passive scan timing for advertisement monitors on adapter `index`.
pub fn adv_monitor_scan(index: u16) -> Result<ScanTiming> {
    let config = Mgmt::open()?.command(MGMT_OP_READ_DEF_SYSTEM_CONFIG, index, &[])?;
    Ok(ScanTiming {
        interval: tlv_u16(&config, LE_SCAN_INT_ADV_MONITOR).context("no LE adv monitor scan interval")?,
        window: tlv_u16(&config, LE_SCAN_WINDOW_ADV_MONITOR).context("no LE adv monitor scan window")?,
    })
}

/// Sets the LE passive scan timing for advertisement monitors on adapter `index`.
pub fn set_adv_monitor_scan(index: u16, timing: ScanTiming) -> Result<()> {
    let mut params = Vec::new();
    for (kind, value) in [(LE_SCAN_INT_ADV_MONITOR, timing.interval), (LE_SCAN_WINDOW_ADV_MONITOR, timing.window)] {
        params.extend(kind.to_le_bytes());
        params.push(2);
        params.extend(value.to_le_bytes());
    }
    Mgmt::open()?.command(MGMT_OP_SET_DEF_SYSTEM_CONFIG, index, &params)?;
    Ok(())
}

/// The default LE advertising interval of adapter `index`.
pub fn adv_timing(index: u16) -> Result<AdvTiming> {
    let config = Mgmt::open()?.command(MGMT_OP_READ_DEF_SYSTEM_CONFIG, index, &[])?;
    Ok(AdvTiming {
        min: tlv_u16(&config, LE_ADV_MIN_INTERVAL).context("no LE adv min interval")?,
        max: tlv_u16(&config, LE_ADV_MAX_INTERVAL).context("no LE adv max interval")?,
    })
}

/// Sets the default LE advertising interval of adapter `index`.
pub fn set_adv_timing(index: u16, timing: AdvTiming) -> Result<()> {
    let mut params = Vec::new();
    for (kind, value) in [(LE_ADV_MIN_INTERVAL, timing.min), (LE_ADV_MAX_INTERVAL, timing.max)] {
        params.extend(kind.to_le_bytes());
        params.push(2);
        params.extend(value.to_le_bytes());
    }
    Mgmt::open()?.command(MGMT_OP_SET_DEF_SYSTEM_CONFIG, index, &params)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tlvs() {
        let data = [
            0x0a, 0x00, 0x02, 0x00, 0x08, 0x0b, 0x00, 0x02, 0x00, 0x08, 0x13, 0x00, 0x02, 0x60,
            0x00, 0x14, 0x00, 0x02, 0x30, 0x00,
        ];
        assert_eq!(tlv_u16(&data, LE_ADV_MIN_INTERVAL), Some(0x0800));
        assert_eq!(tlv_u16(&data, LE_ADV_MAX_INTERVAL), Some(0x0800));
        assert_eq!(tlv_u16(&data, LE_SCAN_INT_ADV_MONITOR), Some(0x0060));
        assert_eq!(tlv_u16(&data, LE_SCAN_WINDOW_ADV_MONITOR), Some(0x0030));
        assert_eq!(tlv_u16(&data, 0x0015), None);
    }

    #[test]
    fn encodes_apple_pattern() {
        let encoded = encode_adv_patterns(&[AdvPattern { ad_type: 0xff, offset: 0, value: &[0x4c, 0x00] }]).unwrap();
        assert_eq!(encoded.len(), 1 + 3 + HCI_MAX_AD_LENGTH);
        assert_eq!(&encoded[..6], &[1, 0xff, 0, 2, 0x4c, 0x00]);
        assert!(encoded[6..].iter().all(|&b| b == 0));
        assert!(encode_adv_patterns(&[]).is_err());
        assert!(encode_adv_patterns(&[AdvPattern { ad_type: 0xff, offset: 30, value: &[0x4c, 0x00] }]).is_err());
    }

    #[test]
    fn parses_device_found_and_adv_monitor_events() {
        let eir = [0x05, 0xff, 0x4c, 0x00, 0x05, 0x12];

        // Software-filtered MGMT_EV_DEVICE_FOUND
        let mut pkt = Vec::new();
        pkt.extend(MGMT_EV_DEVICE_FOUND.to_le_bytes());
        pkt.extend(0u16.to_le_bytes());
        pkt.extend(((14 + eir.len()) as u16).to_le_bytes());
        pkt.extend([1, 2, 3, 4, 5, 6, BDADDR_LE_RANDOM, 0xc0]);
        pkt.extend(0u32.to_le_bytes());
        pkt.extend((eir.len() as u16).to_le_bytes());
        pkt.extend(eir);
        assert_eq!(
            parse_monitor_event(&pkt, 0, 7),
            MonitorEvent::DeviceFound { addr: [1, 2, 3, 4, 5, 6], eir: &eir }
        );
        // Different adapter index is ignored
        assert_eq!(parse_monitor_event(&pkt, 1, 7), MonitorEvent::Other);
        // BR/EDR (type 0) is ignored
        pkt[12] = 0;
        assert_eq!(parse_monitor_event(&pkt, 0, 7), MonitorEvent::Other);

        // Hardware-offloaded MGMT_EV_ADV_MONITOR_DEVICE_FOUND matching handle 7
        let mut hw = Vec::new();
        hw.extend(MGMT_EV_ADV_MONITOR_DEVICE_FOUND.to_le_bytes());
        hw.extend(0u16.to_le_bytes());
        hw.extend(((16 + eir.len()) as u16).to_le_bytes());
        hw.extend(7u16.to_le_bytes());
        hw.extend([6, 5, 4, 3, 2, 1, BDADDR_LE_PUBLIC, 0xc0]);
        hw.extend(0u32.to_le_bytes());
        hw.extend((eir.len() as u16).to_le_bytes());
        hw.extend(eir);
        assert_eq!(
            parse_monitor_event(&hw, 0, 7),
            MonitorEvent::DeviceFound { addr: [6, 5, 4, 3, 2, 1], eir: &eir }
        );
        assert_eq!(parse_monitor_event(&hw, 0, 8), MonitorEvent::Other);
        // Software-filtered MGMT_EV_ADV_MONITOR_DEVICE_FOUND uses handle 0
        hw[6..8].copy_from_slice(&0u16.to_le_bytes());
        assert_eq!(
            parse_monitor_event(&hw, 0, 7),
            MonitorEvent::DeviceFound { addr: [6, 5, 4, 3, 2, 1], eir: &eir }
        );

        // Power off triggers Stopped; powered-on settings update is ignored
        let mut settings = Vec::new();
        settings.extend(MGMT_EV_NEW_SETTINGS.to_le_bytes());
        settings.extend(0u16.to_le_bytes());
        settings.extend(4u16.to_le_bytes());
        settings.extend(0u32.to_le_bytes());
        assert_eq!(parse_monitor_event(&settings, 0, 7), MonitorEvent::Stopped);
        settings[6..10].copy_from_slice(&MGMT_SETTING_POWERED.to_le_bytes());
        assert_eq!(parse_monitor_event(&settings, 0, 7), MonitorEvent::Other);

        // Adapter removal triggers Stopped
        let mut gone = Vec::new();
        gone.extend(MGMT_EV_INDEX_REMOVED.to_le_bytes());
        gone.extend(0u16.to_le_bytes());
        gone.extend(0u16.to_le_bytes());
        assert_eq!(parse_monitor_event(&gone, 0, 7), MonitorEvent::Stopped);

        // Monitor removed for our handle triggers Stopped, other handles ignored
        let mut rm = Vec::new();
        rm.extend(MGMT_EV_ADV_MONITOR_REMOVED.to_le_bytes());
        rm.extend(0u16.to_le_bytes());
        rm.extend(2u16.to_le_bytes());
        rm.extend(7u16.to_le_bytes());
        assert_eq!(parse_monitor_event(&rm, 0, 7), MonitorEvent::Stopped);
        assert_eq!(parse_monitor_event(&rm, 0, 8), MonitorEvent::Other);
    }

    #[test]
    fn parses_read_info_power_state() {
        let mut info = vec![0u8; 17];
        assert!(!parse_read_info_powered(&info));
        info[13..17].copy_from_slice(&MGMT_SETTING_POWERED.to_le_bytes());
        assert!(parse_read_info_powered(&info));
        assert!(!parse_read_info_powered(&[0u8; 10]));
    }

    #[test]
    fn parses_adv_monitor_feature_handles() {
        let mut reply = vec![0u8; 13];
        reply[11..13].copy_from_slice(&2u16.to_le_bytes());
        reply.extend(3u16.to_le_bytes());
        reply.extend(9u16.to_le_bytes());
        assert_eq!(parse_adv_monitor_handles(&reply).unwrap(), vec![3, 9]);
    }
}
