// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 André Eikmeyer <andre.eikmeyer@kait2en.org>
//! The Bluetooth LE advertisement that makes Apple devices start their
//! AirDrop server: Apple manufacturer data of type 0x05 (AirDrop) with
//! version 1 and empty contact hashes, which receivers in "Everyone" mode
//! accept. The scanner looks for the same advertisement of senders, as
//! sharingd does before it starts its own server.

use std::collections::HashMap;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use log::{debug, warn};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, interface, proxy};

use crate::mgmt::{self, AdvMonitor, AdvPattern, AdvTiming, MonitorEvent, ScanTiming};

const ADVERTISEMENT_PATH: &str = "/org/t2drop/advertisement";
const APPLE: u16 = 0x004c;
const EIR_MANUFACTURER_DATA: u8 = 0xff;
/// Runtime record of the active kernel monitor handle, used to clean up an
/// orphaned monitor if the daemon is killed abruptly (SIGKILL).
const MONITOR_STATE_PATH: &str = "/run/t2-drop-adv-monitor";
/// Type 0x05, length 0x12, 8 zero bytes, version 1, four 16 bit contact
/// hashes, one zero byte
const AIRDROP: [u8; 20] = [0x05, 0x12, 0, 0, 0, 0, 0, 0, 0, 0, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0];

#[proxy(interface = "org.bluez.LEAdvertisingManager1", default_service = "org.bluez")]
trait LEAdvertisingManager1 {
    fn register_advertisement(
        &self,
        advertisement: &ObjectPath<'_>,
        options: HashMap<&str, &Value<'_>>,
    ) -> zbus::Result<()>;

    fn unregister_advertisement(&self, advertisement: &ObjectPath<'_>) -> zbus::Result<()>;
}

#[proxy(interface = "org.freedesktop.DBus.ObjectManager", default_service = "org.bluez", default_path = "/")]
trait BluezObjects {
    fn get_managed_objects(
        &self,
    ) -> zbus::Result<HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>>>;
}

struct Advertisement;

#[interface(name = "org.bluez.LEAdvertisement1")]
impl Advertisement {
    fn release(&self) {}

    #[zbus(property, name = "Type")]
    fn kind(&self) -> String {
        "broadcast".to_string()
    }

    #[zbus(property)]
    fn manufacturer_data(&self) -> HashMap<u16, OwnedValue> {
        let value = OwnedValue::try_from(Value::from(AIRDROP.to_vec())).expect("byte array converts");
        HashMap::from([(APPLE, value)])
    }
}

/// Bluetooth is powered off, so no advertisement can go out.
#[derive(Debug)]
pub struct BluetoothOff;

impl std::fmt::Display for BluetoothOff {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Bluetooth is off, Apple devices only start AirDrop after a Bluetooth LE request")
    }
}

impl std::error::Error for BluetoothOff {}

/// The adapter with LE advertising and whether it is powered.
async fn le_adapter(connection: &Connection) -> Result<OwnedObjectPath> {
    let objects = BluezObjectsProxy::new(connection).await?.get_managed_objects().await?;
    let (adapter, interfaces) = objects
        .into_iter()
        .find(|(_, i)| i.contains_key("org.bluez.LEAdvertisingManager1"))
        .context("no Bluetooth adapter with LE advertising")?;
    let powered = interfaces
        .get("org.bluez.Adapter1")
        .and_then(|a| a.get("Powered"))
        .and_then(|v| bool::try_from(v).ok())
        .unwrap_or(false);
    if !powered {
        return Err(BluetoothOff.into());
    }
    Ok(adapter)
}

/// Whether Apple manufacturer data holds an AirDrop (0x05) element.
fn is_airdrop(data: &[u8]) -> bool {
    let mut rest = data;
    while rest.len() >= 2 {
        let len = rest[1] as usize;
        if rest[0] == AIRDROP[0] {
            return true;
        }
        rest = rest.get(2 + len..).unwrap_or_default();
    }
    false
}

/// Whether raw BLE EIR/AD bytes contain an Apple AirDrop (0x05) element.
fn eir_has_airdrop(mut eir: &[u8]) -> bool {
    while let Some(&len) = eir.first() {
        let len = len as usize;
        if len == 0 {
            break;
        }
        let Some(field) = eir.get(1..1 + len) else { break };
        if field.len() >= 3
            && field[0] == EIR_MANUFACTURER_DATA
            && u16::from_le_bytes([field[1], field[2]]) == APPLE
            && is_airdrop(&field[3..])
        {
            return true;
        }
        eir = &eir[1 + len..];
    }
    false
}

/// How long a sender counts as near after its last AirDrop advertisement.
pub(crate) const SENDER_LOST: Duration = Duration::from_secs(30);

/// LE passive scan timing for the advertisement monitor: 30 ms every 120 ms
/// (25% duty cycle, lowered from the kernel's 50% default to leave 75%
/// airtime for Wi-Fi while still catching iPhone AirDrop beacons quickly).
const SENDER_SCAN: ScanTiming = ScanTiming { interval: 192, window: 48 };
/// Kernel default for `le_scan_int_adv_monitor` / `le_scan_window_adv_monitor`
/// (`DISCOV_LE_SCAN_INT_FAST` / `DISCOV_LE_SCAN_WIN_FAST`: 60 ms / 30 ms).
const KERNEL_ADV_MONITOR_SCAN: ScanTiming = ScanTiming { interval: 0x0060, window: 0x0030 };

/// Fast LE advertising interval while waking AirDrop receivers: 25-40 ms
/// (units of 0.625 ms), instead of the Linux kernel's 1280 ms default.
const AIRDROP_ADV: AdvTiming = AdvTiming { min: 40, max: 64 };
/// The kernel's default LE advertising interval: 1280 ms.
const KERNEL_ADV: AdvTiming = AdvTiming { min: 0x0800, max: 0x0800 };

/// Lowers the adapter's LE advertising interval for fast AirDrop wake-up,
/// returning the timing to restore when the beacon stops.
fn speed_up_adv(index: u16) -> Result<AdvTiming> {
    let before = mgmt::adv_timing(index)?;
    mgmt::set_adv_timing(index, AIRDROP_ADV)?;
    Ok(if before == AIRDROP_ADV { KERNEL_ADV } else { before })
}

/// The adapter index of a BlueZ adapter path like /org/bluez/hci0.
fn adapter_index(path: &OwnedObjectPath) -> Option<u16> {
    path.as_str().rsplit_once("/hci")?.1.parse().ok()
}

/// Sets the adapter's advertisement-monitor passive scan timing, returning
/// the previous value to restore on stop.
fn lower_adv_monitor_scan(index: u16) -> Result<ScanTiming> {
    let before = mgmt::adv_monitor_scan(index)?;
    mgmt::set_adv_monitor_scan(index, SENDER_SCAN)?;
    Ok(if before == SENDER_SCAN { KERNEL_ADV_MONITOR_SCAN } else { before })
}

fn parse_monitor_state(text: &str) -> Option<(u16, u16)> {
    let mut parts = text.split_whitespace();
    let index = parts.next()?.parse().ok()?;
    let handle = parts.next()?.parse().ok()?;
    (handle != 0 && parts.next().is_none()).then_some((index, handle))
}

fn cleanup_stale_monitor(index: u16) {
    let Ok(text) = std::fs::read_to_string(MONITOR_STATE_PATH) else { return };
    let _ = std::fs::remove_file(MONITOR_STATE_PATH);
    let Some((saved_index, handle)) = parse_monitor_state(&text) else { return };
    if saved_index != index {
        return;
    }
    if let Ok(handles) = mgmt::adv_monitor_handles(index)
        && handles.contains(&handle)
    {
        if let Err(err) = mgmt::remove_adv_monitor(index, handle) {
            warn!("remove stale advertisement monitor {handle}: {err:#}");
        } else {
            debug!("removed stale advertisement monitor {handle} on hci{index}");
        }
    }
}

fn save_monitor_handle(index: u16, handle: u16) {
    if let Err(err) = std::fs::write(MONITOR_STATE_PATH, format!("{index} {handle}\n")) {
        debug!("record advertisement monitor handle: {err}");
    }
}

fn clear_monitor_handle() {
    let _ = std::fs::remove_file(MONITOR_STATE_PATH);
}

fn make_eventfd() -> Result<OwnedFd> {
    // SAFETY: plain Linux syscall, checked below.
    let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
    if fd < 0 {
        return Err(io::Error::last_os_error()).context("eventfd");
    }
    // SAFETY: fd is a new descriptor owned by nobody else.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

fn signal_eventfd(fd: &OwnedFd) {
    let one = 1u64.to_ne_bytes();
    // SAFETY: valid 8-byte buffer for eventfd write.
    let _ = unsafe { libc::write(fd.as_raw_fd(), one.as_ptr().cast(), one.len()) };
}

type Senders = Arc<Mutex<HashMap<[u8; 6], Instant>>>;

/// Passive kernel LE advertisement monitor that tracks nearby AirDrop senders.
///
/// Unlike BlueZ's `Adapter1.StartDiscovery()`, a kernel advertisement monitor
/// leaves adapter discovery stopped so Linux's passive accept-list scan keeps
/// auto-reconnecting bonded BLE keyboards and mice across sleep and idle.
pub struct BeaconScanner {
    senders: Senders,
    alive: Arc<AtomicBool>,
    wake: Arc<OwnedFd>,
    worker: Option<std::thread::JoinHandle<()>>,
    restore: Option<(u16, ScanTiming)>,
}

impl BeaconScanner {
    pub async fn start() -> Result<Self> {
        let connection = Connection::system().await.context("system bus")?;
        let adapter_path = le_adapter(&connection).await?;
        let index = adapter_index(&adapter_path)
            .with_context(|| format!("unexpected Bluetooth adapter path {}", adapter_path.as_str()))?;

        let wake = Arc::new(make_eventfd()?);

        let (monitor, restore) = tokio::task::spawn_blocking(move || -> Result<_> {
            cleanup_stale_monitor(index);
            let restore = match lower_adv_monitor_scan(index) {
                Ok(before) => Some((index, before)),
                Err(err) => {
                    warn!("lower the Bluetooth advertisement monitor scan timing: {err:#}");
                    None
                }
            };
            let apple = APPLE.to_le_bytes();
            let pattern = AdvPattern { ad_type: EIR_MANUFACTURER_DATA, offset: 0, value: &apple };
            let monitor = match AdvMonitor::add(index, &[pattern]) {
                Ok(monitor) => monitor,
                Err(err) => {
                    if let Some((idx, timing)) = restore {
                        let _ = mgmt::set_adv_monitor_scan(idx, timing);
                    }
                    if err.downcast_ref::<BluetoothOff>().is_some() {
                        return Err(err);
                    }
                    return Err(err).context("register kernel BLE advertisement monitor");
                }
            };
            save_monitor_handle(index, monitor.handle());
            Ok((monitor, restore))
        })
        .await??;

        let senders: Senders = Arc::default();
        let alive = Arc::new(AtomicBool::new(true));

        let thread_senders = senders.clone();
        let thread_alive = alive.clone();
        let thread_wake = wake.clone();
        let worker = match std::thread::Builder::new()
            .name("t2drop-ble-mon".into())
            .spawn(move || run_monitor(monitor, thread_wake, thread_senders, thread_alive))
        {
            Ok(worker) => worker,
            Err(err) => {
                // `monitor` was moved into the closure and dropped on spawn failure.
                clear_monitor_handle();
                if let Some((idx, timing)) = restore {
                    let _ = tokio::task::spawn_blocking(move || mgmt::set_adv_monitor_scan(idx, timing)).await;
                }
                return Err(err).context("spawn Bluetooth monitor thread");
            }
        };

        debug!("monitoring for AirDrop senders on hci{index}");
        Ok(Self { senders, alive, wake, worker: Some(worker), restore })
    }

    /// When an AirDrop sender was most recently seen, if within `SENDER_LOST`.
    pub fn last_seen(&self) -> Option<Instant> {
        let mut senders = self.senders.lock().unwrap();
        senders.retain(|_, last| last.elapsed() < SENDER_LOST);
        senders.values().copied().max()
    }

    /// Whether the kernel advertisement monitor is still active.
    pub fn alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    pub async fn stop(mut self) {
        signal_eventfd(&self.wake);
        if let Some(worker) = self.worker.take() {
            let _ = tokio::task::spawn_blocking(move || {
                let _ = worker.join();
            })
            .await;
        }
        if let Some((index, timing)) = self.restore.take() {
            let r = tokio::task::spawn_blocking(move || mgmt::set_adv_monitor_scan(index, timing)).await;
            if let Ok(Err(err)) = r {
                warn!("set the Bluetooth advertisement monitor scan timing back: {err:#}");
            }
        }
    }
}

impl Drop for BeaconScanner {
    fn drop(&mut self) {
        signal_eventfd(&self.wake);
    }
}

fn run_monitor(monitor: AdvMonitor, wake: Arc<OwnedFd>, senders: Senders, alive: Arc<AtomicBool>) {
    let mut buf = [0u8; 2048];
    let mut fds = [
        libc::pollfd { fd: monitor.as_raw_fd(), events: libc::POLLIN, revents: 0 },
        libc::pollfd { fd: wake.as_raw_fd(), events: libc::POLLIN, revents: 0 },
    ];
    'poll: loop {
        fds[0].revents = 0;
        fds[1].revents = 0;
        // SAFETY: fds points to two valid pollfd entries.
        let r = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, -1) };
        if r < 0 {
            if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            break;
        }
        if fds[1].revents != 0 {
            break;
        }
        if fds[0].revents & libc::POLLIN != 0 {
            loop {
                match monitor.read_event(&mut buf) {
                    Ok(Some(MonitorEvent::DeviceFound { addr, eir })) => {
                        if eir_has_airdrop(eir) {
                            senders.lock().unwrap().insert(addr, Instant::now());
                        }
                    }
                    Ok(Some(MonitorEvent::Stopped)) => break 'poll,
                    Ok(Some(MonitorEvent::Other)) => {}
                    Ok(None) => break,
                    Err(err) => {
                        warn!("read Bluetooth advertisement monitor: {err}");
                        break 'poll;
                    }
                }
            }
        }
        if fds[0].revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
            break;
        }
    }
    alive.store(false, Ordering::Release);
    if let Err(err) = monitor.close() {
        debug!("remove advertisement monitor: {err:#}");
    }
    clear_monitor_handle();
}

/// A registered AirDrop advertisement, removed by `stop`.
pub struct AirDropBeacon {
    connection: Connection,
    adapter: OwnedObjectPath,
    /// Adapter index and the advertising interval to set back
    restore: Option<(u16, AdvTiming)>,
}

impl AirDropBeacon {
    pub async fn start() -> Result<Self> {
        let connection = Connection::system().await.context("system bus")?;
        let adapter = le_adapter(&connection).await?;
        let restore = match adapter_index(&adapter) {
            Some(index) => match tokio::task::spawn_blocking(move || speed_up_adv(index)).await? {
                Ok(before) => Some((index, before)),
                Err(err) => {
                    warn!("speed up the Bluetooth advertising interval: {err:#}");
                    None
                }
            },
            None => None,
        };
        let register: Result<()> = async {
            connection.object_server().at(ADVERTISEMENT_PATH, Advertisement).await?;
            LEAdvertisingManager1Proxy::builder(&connection)
                .path(adapter.clone())?
                .build()
                .await?
                .register_advertisement(&ObjectPath::try_from(ADVERTISEMENT_PATH)?, HashMap::new())
                .await
                .context("register AirDrop advertisement")?;
            Ok(())
        }
        .await;
        if let Err(err) = register {
            let _ = connection.object_server().remove::<Advertisement, _>(ADVERTISEMENT_PATH).await;
            if let Some((index, timing)) = restore {
                let _ = tokio::task::spawn_blocking(move || mgmt::set_adv_timing(index, timing)).await;
            }
            return Err(err);
        }
        debug!("AirDrop advertisement on {}", adapter.as_str());
        Ok(Self { connection, adapter, restore })
    }

    pub async fn stop(self) {
        let path = ObjectPath::try_from(ADVERTISEMENT_PATH).expect("valid path");
        if let Ok(manager) = LEAdvertisingManager1Proxy::builder(&self.connection)
            .path(self.adapter)
            .expect("valid path")
            .build()
            .await
        {
            let _ = manager.unregister_advertisement(&path).await;
        }
        let _ = self.connection.object_server().remove::<Advertisement, _>(ADVERTISEMENT_PATH).await;
        if let Some((index, timing)) = self.restore {
            let r = tokio::task::spawn_blocking(move || mgmt::set_adv_timing(index, timing)).await;
            if let Ok(Err(err)) = r {
                warn!("set the Bluetooth advertising interval back: {err:#}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_airdrop_among_apple_elements() {
        // Nearby info (0x10) first, then the AirDrop element macOS sends
        let mut data = vec![0x10, 0x02, 0x0b, 0x1c];
        data.extend([0x05, 0x12, 0, 0, 0, 0, 0, 0, 0, 0, 0x02, 1, 2, 3, 4, 5, 6, 7, 8, 0]);
        assert!(is_airdrop(&data));
        assert!(!is_airdrop(&[0x10, 0x02, 0x0b, 0x1c]));
        assert!(!is_airdrop(&[0x0c, 0x0e]));
    }

    #[test]
    fn finds_airdrop_in_raw_eir() {
        // Flags AD structure followed by Apple Manufacturer Specific Data containing AirDrop
        let mut eir = vec![0x02, 0x01, 0x1a];
        let mut apple = vec![0xff, 0x4c, 0x00, 0x10, 0x02, 0x0b, 0x1c];
        apple.extend(AIRDROP);
        eir.push(apple.len() as u8);
        eir.extend(apple);
        assert!(eir_has_airdrop(&eir));

        // Non-Apple manufacturer data with 0x05 byte must not match
        let other = [0x05, 0xff, 0x06, 0x00, 0x05, 0x01];
        assert!(!eir_has_airdrop(&other));

        // Truncated AD structure must fail cleanly
        assert!(!eir_has_airdrop(&[0x20, 0xff, 0x4c, 0x00]));
    }

    #[test]
    fn parses_monitor_state_file() {
        assert_eq!(parse_monitor_state("0 3\n"), Some((0, 3)));
        assert_eq!(parse_monitor_state("0 0\n"), None);
        assert_eq!(parse_monitor_state("garbage"), None);
    }
}
