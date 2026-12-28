// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 André Eikmeyer <andre.eikmeyer@kait2en.org>
//! AWDL through the firmware of the T2 Macs: the TLVs of the AWDL frames as
//! in macOS 15.4.1, election by following the master the peers announce,
//! and the AirDrop peers found in their action frames. The brcmfmac AWDL
//! vendor commands set the other firmware parameters.
//!
//! The TLVs start from what macOS sent on a MacBookAir9,1 (BCM4377). The
//! BCM4364 of the MacBookPro15,1 also needs an ARPA TLV with the own host
//! name.

use std::collections::{HashMap, HashSet};
use std::io;
use std::process::Command;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use log::{debug, info, warn};

use crate::nl80211::{Event, Master, Nl80211};

/// The AWDL MAC in the captured requests, replaced by the own one.
const CAPTURE_MAC: [u8; 6] = [0x62, 0xaf, 0x12, 0xd8, 0x0c, 0xd9];

const PAYLOAD: &str = "8b0006090000000000000000000018280062af12d80cd962af12d80cd9b90100000000000041000000410000000000000000000000b90100000c2f00639f4445000300000000000000240062af12d80cd90400000000007d100000b901000000000000085800008902000007090000006f001fffff0000110e00bf0c32008003faff0000faff00001502009201";
const OOB_AF_AUTO: &str = "ffffffffd8400000002500ff9473ffffffffffff000000000000000006000000000000000c000000000000008b0018280062af12d80cd962af12d80cd9b90100000000000041000000410000000000000000000000ba0100000c2f00639f4445000300000000000000240062af12d80cd90400000000007d100000b90100001e000000085800008b02000007090000006f001fffff0000110e00bf0c32008003faff0000faff00001502009201060900000000000000000000";

/// Apple OUI action frame of type AWDL
const AWDL_AF: [u8; 5] = [0x7f, 0x00, 0x17, 0xf2, 0x08];
const AWDL_AF_HDR: usize = 16;

const TLV_SERVICE_RESPONSE: u8 = 0x02;
const TLV_SERVICE_PARAMS: u8 = 0x06;
const TLV_DATA_PATH_STATE: u8 = 0x0c;
const TLV_ARPA: u8 = 0x10;
const TLV_VERSION: u8 = 0x15;
const TLV_HT_CAPS: u8 = 0x07;
const TLV_VHT_CAPS: u8 = 0x11;
/// HT capabilities element: id and length of its 26 byte body
const HT_IE: [u8; 2] = [0x2d, 0x1a];
const VHT_IE_ID: u8 = 0xbf;
const TLV_ELECTION_V2: u8 = 0x18;

/// How often and how long a master the firmware rejected is tried again.
/// After AWDL starts, Broadcom firmware can take ~2-2.5 s to finish channel
/// setup and learn a peer before `awdl_opmode` succeeds, so retrying every
/// 500 ms for 3 s lets local peers settle without false rejection.
const SYNC_RETRY: Duration = Duration::from_millis(500);
const SYNC_RETRY_FOR: Duration = Duration::from_secs(3);
/// How long a master may stay silent before re-electing from live peers.
const MASTER_TIMEOUT: Duration = Duration::from_secs(8);
/// Cooldown before retrying a master that the firmware repeatedly rejected.
const MASTER_REJECT_COOLDOWN: Duration = Duration::from_secs(10);
/// Cooldown during which a master that recently timed out will not preempt a
/// currently-synced master (still eligible if no other master is available).
const MASTER_TIMEOUT_COOLDOWN: Duration = Duration::from_secs(60);
/// Broadcom BCM4364 AWDL firmware peer table capacity (peer 9+ returns EBADE).
pub const MAX_FW_PEERS: usize = 8;
/// Minimum age advantage before an unpinned background peer may evict another
/// unpinned peer, preventing slot thrashing in dense neighborhoods.
const EVICT_HYSTERESIS: Duration = Duration::from_secs(5);
/// The compressed name macOS uses for _airdrop._tcp.local in PTR records.
const AIRDROP_PTR_NAME: [u8; 2] = [0xc0, 0x07];
/// Uncompressed suffix for _airdrop._tcp (with compressed .local 0xc00c).
const AIRDROP_UNCOMPRESSED_LOCAL: [u8; 16] =
    *b"\x08_airdrop\x04_tcp\xc0\x0c";
const DNS_PTR: u8 = 0x0c;
const DNS_SRV: u8 = 0x21;
const DNS_TXT: u8 = 0x10;
/// Compressed name suffixes as macOS writes them
const NAME_LOCAL: [u8; 2] = [0xc0, 0x0c];
const NAME_SELF: [u8; 2] = [0xc0, 0x00];
/// Service params TLV value macOS sends while it advertises AirDrop
const AIRDROP_SERVICE_PARAMS: [u8; 11] = [0, 0, 0, 0x0c, 0, 0, 0, 0x28, 0, 0x40, 0x04];

fn hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn replace_mac(buf: &mut [u8], from: &[u8; 6], to: &[u8; 6]) {
    let mut i = 0;
    while i + 6 <= buf.len() {
        if &buf[i..i + 6] == from {
            buf[i..i + 6].copy_from_slice(to);
            i += 6;
        } else {
            i += 1;
        }
    }
}

/// TLVs of an AWDL action frame body after the fixed header.
fn tlvs(mut body: &[u8]) -> Vec<(u8, &[u8])> {
    let mut out = Vec::new();
    while body.len() >= 3 {
        let len = u16::from_le_bytes([body[1], body[2]]) as usize;
        if body.len() < 3 + len {
            break;
        }
        out.push((body[0], &body[3..3 + len]));
        body = &body[3 + len..];
    }
    out
}

/// Inserts `tlv` in front of the version TLV. TLVs start at `tlv_off`, the
/// 16 bit length at `len_off` counts everything after it.
fn insert_tlv(data: &[u8], tlv_off: usize, len_off: usize, tlv: &[u8]) -> Vec<u8> {
    let mut i = tlv_off;
    while i + 3 <= data.len() && data[i] != TLV_VERSION {
        i += 3 + u16::from_le_bytes([data[i + 1], data[i + 2]]) as usize;
    }
    let i = i.min(data.len());
    let mut out = data[..i].to_vec();
    out.extend_from_slice(tlv);
    out.extend_from_slice(&data[i..]);
    let len = u16::from_le_bytes([data[len_off], data[len_off + 1]]) + tlv.len() as u16;
    out[len_off..len_off + 2].copy_from_slice(&len.to_le_bytes());
    out
}

/// IPv6 link local address of an AWDL MAC (EUI-64), as macOS forms it.
pub fn link_local(mac: &[u8; 6]) -> String {
    format!(
        "fe80::{:02x}{:02x}:{:02x}ff:fe{:02x}:{:02x}{:02x}",
        mac[0] ^ 0x02,
        mac[1],
        mac[2],
        mac[3],
        mac[4],
        mac[5]
    )
}

pub fn mac_str(mac: &[u8; 6]) -> String {
    mac.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(":")
}

/// What a peer announces in its election TLV.
#[derive(Debug, Clone, Copy)]
struct Election {
    /// Root (top) master of the AWDL election tree.
    master: [u8; 6],
    /// Direct 1-hop peer whose action frame carried this election.
    sync_peer: [u8; 6],
    master_counter: u32,
    distance: u32,
    master_metric: u32,
    last_seen: Instant,
}

impl Election {
    /// True when the peer we directly hear is itself the root master.
    fn is_direct(&self) -> bool {
        self.master == self.sync_peer && self.distance == 0
    }

    /// Address to pass to the firmware's awdl_opmode: always a directly-heard
    /// 1-hop neighbor (which equals `master` when `is_direct()`).
    fn sync_addr(&self) -> [u8; 6] {
        if self.is_direct() { self.master } else { self.sync_peer }
    }
}

/// A peer seen in AWDL action frames.
#[derive(Debug, Clone, Default)]
pub struct Peer {
    pub mac: [u8; 6],
    pub host: Option<String>,
    /// AirDrop service instance and port, from its PTR and SRV records
    pub airdrop: Option<(String, u16)>,
    airdrop_instance: Option<String>,
    airdrop_port: Option<u16>,
    pub last_seen: Option<Instant>,
    /// HT and VHT capabilities elements for awdl_peer_op, built from its
    /// TLVs as macOS builds them
    pub ies: Vec<u8>,
    election: Option<Election>,
}

/// Firmware peer table entry tracked in user space.
#[derive(Debug, Clone)]
struct PeerOp {
    ies: Vec<u8>,
    pinned: bool,
    last_used: Instant,
}

/// The HT capabilities element from the value of an HT capabilities TLV:
/// two leading bytes, then the start of the element body.
fn ht_ie(value: &[u8]) -> Option<Vec<u8>> {
    let body = value.get(2..)?;
    let mut ie = HT_IE.to_vec();
    ie.extend(body.iter().take(HT_IE[1] as usize));
    ie.resize(2 + HT_IE[1] as usize, 0);
    Some(ie)
}

/// The VHT capabilities element, the whole value of a VHT capabilities TLV.
fn vht_ie(value: &[u8]) -> Option<Vec<u8>> {
    (value.len() >= 2 && value[0] == VHT_IE_ID && value.len() == 2 + value[1] as usize).then(|| value.to_vec())
}

/// The AirDrop service this device advertises while it receives.
#[derive(Debug, Clone)]
pub struct Service {
    pub instance: String,
    pub port: u16,
    pub flags: u32,
}

pub struct Awdl {
    service: Option<Service>,
    nl: Nl80211,
    pub mac: [u8; 6],
    pub ifindex: u32,
    pub ifname: String,
    host: String,
    /// Two-letter country code written into TLV_DATA_PATH_STATE (0x0c).
    country: [u8; 2],
    /// Selected 5 GHz AWDL channel (149 or 44) for TLV_DATA_PATH_STATE social map.
    chan: u8,
    master: Option<Election>,
    /// True once the firmware accepted awdl_opmode for the current master.
    sync_ok: bool,
    pub peers: HashMap<[u8; 6], Peer>,
    /// Peers currently installed in the firmware peer table (bounded by MAX_FW_PEERS).
    peer_ops: HashMap<[u8; 6], PeerOp>,
    /// The firmware rejected the master: when it was first and last tried.
    sync_pending: Option<(Instant, Instant)>,
    /// Masters recently rejected by the firmware, skipped during cooldown.
    rejected_masters: HashMap<[u8; 6], Instant>,
    /// Masters that recently timed out; deprioritized so flaky distant peers
    /// cannot repeatedly hijack sync away from a working local master.
    timed_out_masters: HashMap<[u8; 6], Instant>,
}

impl Awdl {
    /// Creates the AWDL interface and starts AWDL with the firmware.
    pub fn up(mut nl: Nl80211, mac: [u8; 6], host: String) -> Result<Self> {
        let (country, chan) = match nl.reg_info() {
            Ok(reg) => {
                let code = if reg.alpha2[0].is_ascii_uppercase() && reg.alpha2[1].is_ascii_uppercase() {
                    reg.alpha2
                } else {
                    *b"DE"
                };
                let ch = reg.awdl_chan();
                info!(
                    "AWDL region {}: using 5 GHz channel {ch}",
                    std::str::from_utf8(&code).unwrap_or("DE")
                );
                (code, Some(ch))
            }
            Err(err) => {
                debug!("nl80211 GET_REG failed ({err:#}), defaulting to DE / ch 44");
                (*b"DE", None)
            }
        };
        let mut awdl = Awdl {
            service: None,
            nl,
            mac,
            ifindex: 0,
            ifname: String::new(),
            host,
            country,
            chan: chan.unwrap_or(44),
            master: None,
            sync_ok: false,
            peers: HashMap::new(),
            peer_ops: HashMap::new(),
            sync_pending: None,
            rejected_masters: HashMap::new(),
            timed_out_masters: HashMap::new(),
        };
        let (payload, oob) = awdl.frames();
        let (ifindex, effective_chan) = awdl.nl.start(mac, &payload, &oob, chan)?;
        awdl.ifindex = ifindex;
        if effective_chan != awdl.chan {
            awdl.chan = effective_chan;
            let _ = awdl.refresh();
        }
        awdl.ifname = match ifname(awdl.ifindex) {
            Ok(name) => name,
            Err(err) => {
                awdl.down();
                return Err(err);
            }
        };
        awdl.configure_netdev();
        Ok(awdl)
    }

    fn template(&self, hexstr: &str) -> Vec<u8> {
        let mut buf = hex(hexstr);
        replace_mac(&mut buf, &CAPTURE_MAC, &self.mac);
        buf
    }

    /// ARPA TLV with the own host name, laid out as macOS sends it.
    fn arpa_tlv(&self) -> Vec<u8> {
        let host = self.host.as_bytes();
        let mut tlv = vec![TLV_ARPA];
        tlv.extend_from_slice(&((host.len() + 4) as u16).to_le_bytes());
        tlv.push(0x03);
        tlv.push(host.len() as u8);
        tlv.extend_from_slice(host);
        tlv.extend_from_slice(&[0xc0, 0x0c]);
        tlv
    }

    /// Election TLV in the payload: follows the master if there is one.
    fn patch_election_tlv(&self, buf: &mut [u8], tlv_off: usize) {
        let Some(m) = self.master else { return };
        let mut i = tlv_off;
        while i + 3 <= buf.len() {
            let len = u16::from_le_bytes([buf[i + 1], buf[i + 2]]) as usize;
            if buf[i] == TLV_ELECTION_V2 && len >= 0x28 && i + 3 + 24 <= buf.len() {
                let v = i + 3;
                buf[v..v + 6].copy_from_slice(&m.master);
                buf[v + 6..v + 12].copy_from_slice(&m.sync_peer);
                buf[v + 12..v + 16].copy_from_slice(&m.master_counter.to_le_bytes());
                buf[v + 16..v + 20].copy_from_slice(&(m.distance + 1).to_le_bytes());
                buf[v + 20..v + 24].copy_from_slice(&m.master_metric.to_le_bytes());
                return;
            }
            i += 3 + len;
        }
    }

    /// Patches the country code and social channel bitmask in TLV 0x0c
    /// (Data Path State) to match the active regulatory domain and 5 GHz channel.
    fn patch_country_tlv(&self, buf: &mut [u8], tlv_off: usize) {
        patch_data_path_tlv(buf, tlv_off, self.country, self.chan);
    }

    fn payload(&self) -> Vec<u8> {
        let mut buf = insert_tlv(&self.template(PAYLOAD), 14, 0, &self.arpa_tlv());
        self.patch_election_tlv(&mut buf, 14);
        self.patch_country_tlv(&mut buf, 14);
        if self.service.is_some() {
            // The empty service params TLV at offset 2 gets the value macOS sends
            buf = replace_tlv(&buf, 2, 0, TLV_SERVICE_PARAMS, &AIRDROP_SERVICE_PARAMS);
        }
        buf
    }

    fn oob_af_auto(&self) -> Vec<u8> {
        let mut buf = insert_tlv(&self.template(OOB_AF_AUTO), 46, 44, &self.arpa_tlv());
        self.patch_election_tlv(&mut buf, 46);
        self.patch_country_tlv(&mut buf, 46);
        if let Some(service) = &self.service {
            // The empty service params TLV at the end is replaced by the
            // filled one and the PTR, SRV and TXT records
            let mut tail = tlv(TLV_SERVICE_PARAMS, &AIRDROP_SERVICE_PARAMS);
            for record in self.service_records(service) {
                tail.extend(tlv(TLV_SERVICE_RESPONSE, &record));
            }
            buf = replace_tlv(&buf, 46, 44, TLV_SERVICE_PARAMS, &[]);
            let len = u16::from_le_bytes([buf[44], buf[45]]) + tail.len() as u16;
            buf[44..46].copy_from_slice(&len.to_le_bytes());
            buf.extend(tail);
        }
        buf
    }

    /// PTR, SRV and TXT records of the AirDrop service, in the layout of
    /// the service response TLVs of macOS.
    fn service_records(&self, s: &Service) -> Vec<Vec<u8>> {
        let inst = s.instance.as_bytes();
        let host = self.host.as_bytes();
        let txt = format!("flags={}", s.flags);
        let mut instance_name = vec![inst.len() as u8];
        instance_name.extend_from_slice(inst);
        instance_name.extend_from_slice(&AIRDROP_PTR_NAME);

        let mut ptr_data = vec![inst.len() as u8];
        ptr_data.extend_from_slice(inst);
        ptr_data.extend_from_slice(&NAME_SELF);
        let mut srv_data = vec![0, 0, 0, 0];
        srv_data.extend_from_slice(&s.port.to_be_bytes());
        srv_data.push(host.len() as u8);
        srv_data.extend_from_slice(host);
        srv_data.extend_from_slice(&NAME_LOCAL);
        let mut txt_data = vec![txt.len() as u8];
        txt_data.extend_from_slice(txt.as_bytes());

        vec![
            service_record_bytes(&AIRDROP_PTR_NAME, DNS_PTR, &ptr_data),
            service_record_bytes(&instance_name, DNS_SRV, &srv_data),
            service_record_bytes(&instance_name, DNS_TXT, &txt_data),
        ]
    }

    /// Starts or stops advertising the AirDrop service in the frames.
    pub fn set_service(&mut self, service: Option<Service>) -> Result<()> {
        self.service = service;
        self.refresh()
    }

    /// The TLVs of awdl_payload and awdl_oob_af_auto, without the headers
    /// the driver adds.
    fn frames(&self) -> (Vec<u8>, Vec<u8>) {
        (self.payload()[2..].to_vec(), self.oob_af_auto()[46..].to_vec())
    }

    /// Sends the current TLVs, macOS repeats them while AWDL is up.
    pub fn refresh(&mut self) -> Result<()> {
        let (payload, oob) = self.frames();
        self.nl.set_frames(&payload, &oob)
    }

    /// awdl0 outside NetworkManager, with an EUI-64 link local address that
    /// is usable at once. Duplicate address detection would hold it back
    /// for about 2 s, the address comes from a random MAC.
    fn configure_netdev(&self) {
        let _ = Command::new("nmcli").args(["dev", "set", &self.ifname, "managed", "no"]).output();
        let conf = format!("/proc/sys/net/ipv6/conf/{}", self.ifname);
        let _ = std::fs::write(format!("{conf}/addr_gen_mode"), "0");
        let _ = std::fs::write(format!("{conf}/accept_dad"), "0");
        let _ = Command::new("ip").args(["link", "set", &self.ifname, "up"]).status();
    }

    /// Updates master and peers from a firmware event. When `busy` is true
    /// (an AirDrop transfer is active), an already-synced master is kept
    /// untouched so the transfer is never interrupted.
    pub fn handle_event(&mut self, ev: &Event, busy: bool) -> Result<()> {
        match ev {
            Event::Role(role) => debug!("AWDL role {role}"),
            Event::Frame { addr, body } if body.len() > AWDL_AF_HDR && body.starts_with(&AWDL_AF) => {
                self.handle_frame(*addr, body, busy)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_frame(&mut self, addr: [u8; 6], body: &[u8], busy: bool) -> Result<()> {
        let mut election = None;
        let mut host = None;
        let mut airdrop = None;
        let mut instance = None;
        let mut ht = None;
        let mut vht = None;
        let now = Instant::now();
        for (kind, value) in tlvs(&body[AWDL_AF_HDR..]) {
            match kind {
                TLV_HT_CAPS => ht = ht_ie(value),
                TLV_VHT_CAPS => vht = vht_ie(value),
                TLV_ELECTION_V2 if value.len() >= 24 => {
                    election = Some(Election {
                        master: value[0..6].try_into().unwrap(),
                        sync_peer: addr,
                        master_counter: u32::from_le_bytes(value[12..16].try_into().unwrap()),
                        distance: u32::from_le_bytes(value[16..20].try_into().unwrap()),
                        master_metric: u32::from_le_bytes(value[20..24].try_into().unwrap()),
                        last_seen: now,
                    });
                }
                TLV_ARPA if value.len() > 2 => {
                    let len = value[1] as usize;
                    if let Some(name) = value.get(2..2 + len) {
                        host = Some(String::from_utf8_lossy(name).into_owned());
                    }
                }
                TLV_SERVICE_RESPONSE => {
                    if let Some((name, kind, data)) = service_record(value) {
                        if kind == DNS_PTR && is_airdrop_service_name(name) {
                            if let Some(label) = first_label(data) {
                                instance = Some(label);
                            }
                        } else if kind == DNS_SRV
                            && ends_with_airdrop_service_name(name)
                            && data.len() >= 6
                        {
                            // Only the SRV of an AirDrop instance, a Mac
                            // announces other services the same way
                            airdrop = Some(u16::from_be_bytes([data[4], data[5]]));
                            if instance.is_none() {
                                instance = first_label(name);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if addr == [0; 6] || addr == self.mac {
            return Ok(());
        }
        let new = !self.peers.contains_key(&addr);
        let peer = self.peers.entry(addr).or_insert_with(|| Peer { mac: addr, ..Default::default() });
        peer.last_seen = Some(now);
        let mut ies_changed = false;
        if let Some(ht) = ht {
            let ies: Vec<u8> = ht.into_iter().chain(vht.unwrap_or_default()).collect();
            if ies != peer.ies {
                peer.ies = ies;
                ies_changed = true;
            }
        }
        if host.is_some() {
            peer.host = host;
        }
        if let Some(inst) = instance {
            peer.airdrop_instance = Some(inst);
        }
        if let Some(port) = airdrop {
            peer.airdrop_port = Some(port);
        }
        if let (Some(inst), Some(port)) = (&peer.airdrop_instance, peer.airdrop_port) {
            if peer.airdrop.as_ref().map(|a| a.0.as_str()) != Some(inst.as_str())
                || peer.airdrop.as_ref().map(|a| a.1) != Some(port)
            {
                info!("AirDrop service {inst} on {} port {port}", mac_str(&addr));
            }
            peer.airdrop = Some((inst.clone(), port));
        }
        if let Some(e) = election {
            peer.election = Some(e);
        }
        // A peer added before its capabilities were known gets them now.
        // Do not abort frame handling on failure so election still runs.
        if ies_changed
            && self.peer_ops.contains_key(&addr)
            && let Err(err) = self.update_peer(addr)
        {
            debug!("peer {} IE update failed: {err:#}", mac_str(&addr));
            if is_ebade(&err) {
                self.peer_ops.remove(&addr);
            }
        }
        if new {
            info!("AWDL peer {}", mac_str(&addr));
        }
        if let Some(e) = election {
            self.follow(e, busy)?;
        }
        Ok(())
    }

    fn is_rejected(&self, sync_addr: &[u8; 6], now: Instant) -> bool {
        self.rejected_masters
            .get(sync_addr)
            .is_some_and(|t| now.duration_since(*t) < MASTER_REJECT_COOLDOWN)
    }

    fn is_timed_out(&self, sync_addr: &[u8; 6], now: Instant) -> bool {
        self.timed_out_masters
            .get(sync_addr)
            .is_some_and(|t| now.duration_since(*t) < MASTER_TIMEOUT_COOLDOWN)
    }

    /// Makes the firmware a slave of the current master. The firmware rejects
    /// a master it does not know yet; retry_sync() tries again briefly and
    /// switches to another candidate if it stays rejected.
    fn sync(&mut self) {
        let Some(e) = self.master else { return };
        let sync_addr = e.sync_addr();
        match self.nl.set_sync(Some(Master {
            addr: sync_addr,
            metric: e.master_metric,
            distance: (e.distance + 1).min(u8::MAX as u32) as u8,
        })) {
            Ok(()) => {
                self.sync_ok = true;
                self.rejected_masters.remove(&sync_addr);
                if self.sync_pending.take().is_some() {
                    info!("AWDL synchronized to {}", mac_str(&sync_addr));
                }
            }
            Err(err) => {
                self.sync_ok = false;
                let now = Instant::now();
                let first = match self.sync_pending {
                    Some((first, _)) => first,
                    None => {
                        debug!("AWDL sync to {}: {err:#}, trying again", mac_str(&sync_addr));
                        now
                    }
                };
                if now.duration_since(first) >= SYNC_RETRY_FOR {
                    warn!(
                        "AWDL sync to {} rejected after {} s, cooling down and re-electing",
                        mac_str(&sync_addr),
                        SYNC_RETRY_FOR.as_secs()
                    );
                    self.rejected_masters.insert(sync_addr, now);
                    self.master = None;
                    self.sync_pending = None;
                    if let Err(err) = self.elect_master() {
                        debug!("AWDL re-election: {err:#}");
                    }
                } else {
                    self.sync_pending = Some((first, now));
                }
            }
        }
    }

    /// Tries a rejected master again every SYNC_RETRY, expires silent masters,
    /// and re-elects if the current master disappears. Skipped while `busy` so
    /// an active AirDrop transfer is never disrupted by master churn.
    pub fn retry_sync(&mut self, busy: bool) {
        let now = Instant::now();
        self.rejected_masters.retain(|_, t| now.duration_since(*t) < MASTER_REJECT_COOLDOWN);
        self.timed_out_masters.retain(|_, t| now.duration_since(*t) < MASTER_TIMEOUT_COOLDOWN);
        if busy {
            return;
        }
        if let Some(m) = self.master
            && now.duration_since(m.last_seen) >= MASTER_TIMEOUT
        {
            info!("AWDL master {} timed out, re-electing", mac_str(&m.sync_addr()));
            self.timed_out_masters.insert(m.sync_addr(), now);
            self.master = None;
            self.sync_ok = false;
            self.sync_pending = None;
            let _ = self.elect_master();
            return;
        }
        if self.sync_pending.is_some_and(|(_, last)| last.elapsed() >= SYNC_RETRY) {
            self.sync();
        }
    }

    /// Picks the best currently-alive, non-rejected master from `self.peers`,
    /// preferring peers that have not recently timed out, or reverts the
    /// firmware to self-master if none is reachable.
    fn elect_master(&mut self) -> Result<()> {
        let now = Instant::now();
        let best = self
            .peers
            .values()
            .filter_map(|p| p.election)
            .filter(|e| {
                e.master != [0; 6]
                    && e.master != self.mac
                    && e.sync_addr() != self.mac
                    && now.duration_since(e.last_seen) < MASTER_TIMEOUT
                    && !self.is_rejected(&e.sync_addr(), now)
            })
            .max_by(|a, b| {
                master_priority(a, self.is_timed_out(&a.sync_addr(), now))
                    .cmp(&master_priority(b, self.is_timed_out(&b.sync_addr(), now)))
            });
        match best {
            Some(e) => {
                info!(
                    "following AWDL master {} (via {}, {}) metric {:#x}",
                    mac_str(&e.master),
                    mac_str(&e.sync_addr()),
                    if e.is_direct() { "direct" } else { "relay" },
                    e.master_metric
                );
                self.master = Some(e);
                self.sync_ok = false;
                self.sync_pending = None;
                self.refresh()?;
                self.sync();
            }
            None => {
                self.master = None;
                self.sync_ok = false;
                self.sync_pending = None;
                self.refresh()?;
                let _ = self.nl.set_sync(None);
            }
        }
        Ok(())
    }

    /// Follows the best reachable master peers announce, preferring direct
    /// 1-hop masters that our firmware can actually synchronize to.
    /// Never abandons a working synced master for a candidate the firmware
    /// rejects, and never switches masters while an AirDrop transfer is active.
    fn follow(&mut self, e: Election, busy: bool) -> Result<()> {
        let now = e.last_seen;
        if e.master == [0; 6] || e.master == self.mac || e.sync_addr() == self.mac {
            return Ok(());
        }
        if self.is_rejected(&e.sync_addr(), now) {
            return Ok(());
        }
        let same = self.master.is_some_and(|m| m.sync_addr() == e.sync_addr() && m.master == e.master);
        if same {
            // Keep the counter and last_seen of the current master up to date
            self.master = Some(e);
            return Ok(());
        }
        // Keep AWDL sync untouched while an AirDrop transfer is in flight
        if busy {
            return Ok(());
        }
        let e_timed_out = self.is_timed_out(&e.sync_addr(), now);
        // Do not abandon a healthy master for a flaky peer that recently timed out.
        if e_timed_out && self.master.is_some_and(|m| !self.is_timed_out(&m.sync_addr(), now)) {
            return Ok(());
        }
        let better = match self.master {
            None => true,
            Some(m) => {
                let m_timed_out = self.is_timed_out(&m.sync_addr(), now);
                if !self.sync_ok && e.is_direct() && !m.is_direct() && !e_timed_out {
                    true
                } else {
                    master_priority(&e, e_timed_out) > master_priority(&m, m_timed_out)
                }
            }
        };
        if !better {
            return Ok(());
        }
        // If we already have a working synced master, probe the new candidate
        // once and immediately roll back if the firmware rejects it instead of
        // breaking sync and triggering a -52 storm.
        if self.sync_ok
            && let Some(prev) = self.master
        {
            let cand_addr = e.sync_addr();
            match self.nl.set_sync(Some(Master {
                addr: cand_addr,
                metric: e.master_metric,
                distance: (e.distance + 1).min(u8::MAX as u32) as u8,
            })) {
                Ok(()) => {
                    info!(
                        "switched AWDL master to {} (via {}, {}) metric {:#x}",
                        mac_str(&e.master),
                        mac_str(&cand_addr),
                        if e.is_direct() { "direct" } else { "relay" },
                        e.master_metric
                    );
                    self.master = Some(e);
                    self.sync_ok = true;
                    self.sync_pending = None;
                    self.rejected_masters.remove(&cand_addr);
                    self.refresh()?;
                }
                Err(err) => {
                    debug!(
                        "keeping synced AWDL master {}, candidate {} rejected ({err:#})",
                        mac_str(&prev.sync_addr()),
                        mac_str(&cand_addr)
                    );
                    self.rejected_masters.insert(cand_addr, now);
                    // Restore previous working master in firmware
                    if self
                        .nl
                        .set_sync(Some(Master {
                            addr: prev.sync_addr(),
                            metric: prev.master_metric,
                            distance: (prev.distance + 1).min(u8::MAX as u32) as u8,
                        }))
                        .is_err()
                    {
                        self.sync_ok = false;
                        self.sync_pending = Some((now, now));
                    }
                }
            }
            return Ok(());
        }
        info!(
            "following AWDL master {} (via {}, {}) metric {:#x}",
            mac_str(&e.master),
            mac_str(&e.sync_addr()),
            if e.is_direct() { "direct" } else { "relay" },
            e.master_metric
        );
        self.master = Some(e);
        self.sync_ok = false;
        self.sync_pending = None;
        self.refresh()?;
        self.sync();
        Ok(())
    }

    fn current_sync_addr(&self) -> Option<[u8; 6]> {
        self.master.map(|m| m.sync_addr())
    }

    /// Evicts one lower-priority / oldest peer from the firmware peer table to
    /// make room for `incoming`. Returns true if a slot was freed.
    fn evict_one(&mut self, incoming: [u8; 6], incoming_pinned: bool) -> bool {
        let master = self.current_sync_addr();
        let victim = pick_eviction_victim(&self.peer_ops, &self.peers, incoming, incoming_pinned, master);
        if let Some(mac) = victim {
            debug!("evicting AWDL firmware peer {} to make room for {}", mac_str(&mac), mac_str(&incoming));
            self.remove_peer(mac);
            true
        } else {
            false
        }
    }

    /// Removes `mac` from the firmware peer table and neighbor cache.
    pub fn remove_peer(&mut self, mac: [u8; 6]) {
        if self.peer_ops.remove(&mac).is_some() {
            let _ = self.nl.peer_del(mac);
            let ll = link_local(&mac);
            let _ = Command::new("ip").args(["-6", "neigh", "del", &ll, "dev", &self.ifname]).output();
        }
    }

    /// Clears a peer's cached AirDrop service record (e.g. after the receiver
    /// closes port 8770 or browsing has been idle) so it is only re-discovered
    /// once it advertises `_airdrop._tcp` again, and unpins its firmware slot.
    pub fn clear_airdrop(&mut self, mac: &[u8; 6]) {
        if let Some(peer) = self.peers.get_mut(mac) {
            peer.airdrop = None;
            peer.airdrop_instance = None;
            peer.airdrop_port = None;
        }
        self.unpin_peer(mac);
    }

    /// Allows a firmware peer slot to be evicted by active peers.
    pub fn unpin_peer(&mut self, mac: &[u8; 6]) {
        if let Some(op) = self.peer_ops.get_mut(mac) {
            op.pinned = false;
        }
    }

    /// Drops peers silent for `timeout` (except those in `keep`) and frees
    /// their firmware peer slots so the 8-peer BCM4364 table never leaks.
    pub fn prune_peers(&mut self, timeout: Duration, keep: &HashSet<[u8; 6]>) {
        let now = Instant::now();
        let expired: Vec<[u8; 6]> = self
            .peers
            .iter()
            .filter(|(mac, p)| {
                !keep.contains(*mac) && !p.last_seen.is_some_and(|t| now.duration_since(t) < timeout)
            })
            .map(|(mac, _)| *mac)
            .collect();
        for mac in expired {
            self.peers.remove(&mac);
            self.remove_peer(mac);
        }
        let orphaned: Vec<[u8; 6]> = self
            .peer_ops
            .keys()
            .copied()
            .filter(|mac| !self.peers.contains_key(mac) && !keep.contains(mac))
            .collect();
        for mac in orphaned {
            self.remove_peer(mac);
        }
    }

    /// Makes a peer reachable for unicast: firmware peer entry and neighbour
    /// entry for its link local address. `pinned` peers (active AirDrop
    /// receivers/transfers) can evict background peers when the 8-slot
    /// firmware table is full. Returns Ok(true) if installed in firmware,
    /// Ok(false) if deferred because all slots hold higher-priority peers.
    pub fn add_peer(&mut self, mac: [u8; 6], pinned: bool) -> Result<bool> {
        let now = Instant::now();
        if let Some(op) = self.peer_ops.get_mut(&mac) {
            op.pinned |= pinned;
            op.last_used = now;
            return Ok(true);
        }
        if self.peer_ops.len() >= MAX_FW_PEERS && !self.evict_one(mac, pinned) {
            return Ok(false);
        }
        let ies = self.peers.get(&mac).map(|p| p.ies.clone()).unwrap_or_default();
        if let Err(err) = self.nl.peer_add(mac, &ies) {
            if is_ebade(&err) && self.evict_one(mac, pinned) {
                self.nl.peer_add(mac, &ies)?;
            } else {
                return Err(err);
            }
        }
        let ll = link_local(&mac);
        let status = match Command::new("ip")
            .args(["-6", "neigh", "replace", &ll, "lladdr", &mac_str(&mac), "nud", "permanent", "dev", &self.ifname])
            .status()
        {
            Ok(status) => status,
            Err(err) => {
                let _ = self.nl.peer_del(mac);
                return Err(err.into());
            }
        };
        if !status.success() {
            warn!("neighbour entry for {ll} failed");
        }
        self.peer_ops.insert(mac, PeerOp { ies, pinned, last_used: now });
        Ok(true)
    }

    /// Updates an already-installed firmware peer with its latest capabilities.
    fn update_peer(&mut self, mac: [u8; 6]) -> Result<()> {
        let ies = self.peers.get(&mac).map(|p| p.ies.clone()).unwrap_or_default();
        if !ies.is_empty() {
            debug!("peer {} with HT/VHT capabilities, {} bytes", mac_str(&mac), ies.len());
        }
        self.nl.peer_add(mac, &ies)?;
        if let Some(op) = self.peer_ops.get_mut(&mac) {
            op.ies = ies;
            op.last_used = Instant::now();
        }
        Ok(())
    }

    /// Removes peers and the interface.
    pub fn down(&mut self) {
        for mac in std::mem::take(&mut self.peer_ops).into_keys() {
            let _ = self.nl.peer_del(mac);
        }
        if let Err(err) = self.nl.stop() {
            warn!("AWDL interface down: {err:#}");
        }
    }
}

/// Replaces the 2-byte country code (bytes 2..4) and social-channel bitmask
/// (byte 5: bit 0 = ch 6, bit 1 = ch 44, bit 2 = ch 149) in TLV 0x0c.
fn patch_data_path_tlv(buf: &mut [u8], tlv_off: usize, country: [u8; 2], chan: u8) {
    let mut i = tlv_off;
    while i + 3 <= buf.len() {
        let len = u16::from_le_bytes([buf[i + 1], buf[i + 2]]) as usize;
        if buf[i] == TLV_DATA_PATH_STATE && len >= 6 && i + 3 + len <= buf.len() {
            buf[i + 5] = country[0];
            buf[i + 6] = country[1];
            if chan == 149 {
                buf[i + 8] |= 0x04;
            }
            return;
        }
        i += 3 + len;
    }
}

/// Ordering for AWDL master candidates: strongly prefer directly-heard masters
/// (`distance == 0`, `master == sync_peer`) so Broadcom firmware accepts
/// `awdl_opmode`, then compare standard AWDL election metric and MAC.
fn election_rank(e: &Election) -> (bool, u32, [u8; 6]) {
    (e.is_direct(), e.master_metric, e.master)
}

/// Election ordering with penalty for masters that recently timed out so flaky
/// distant peers cannot repeatedly hijack sync from a stable local peer.
fn master_priority(e: &Election, recently_timed_out: bool) -> (bool, (bool, u32, [u8; 6])) {
    (!recently_timed_out, election_rank(e))
}

/// Returns true if an anyhow error chain wraps Linux EBADE (errno 52), which
/// Broadcom firmware returns when the AWDL peer table is full.
fn is_ebade(err: &anyhow::Error) -> bool {
    err.chain()
        .find_map(|c| c.downcast_ref::<io::Error>())
        .and_then(io::Error::raw_os_error)
        == Some(libc::EBADE)
}

/// Chooses the lowest-priority, oldest peer to evict from the firmware table.
/// For unpinned incoming peers, only evicts a background peer that is older
/// than the incoming peer by at least EVICT_HYSTERESIS, preventing slot
/// thrashing when more than MAX_FW_PEERS devices are in range.
fn pick_eviction_victim(
    peer_ops: &HashMap<[u8; 6], PeerOp>,
    peers: &HashMap<[u8; 6], Peer>,
    incoming: [u8; 6],
    incoming_pinned: bool,
    master: Option<[u8; 6]>,
) -> Option<[u8; 6]> {
    let activity = |mac: &[u8; 6], op: &PeerOp| {
        peers.get(mac).and_then(|p| p.last_seen).unwrap_or(op.last_used)
    };
    let is_airdrop = |mac: &[u8; 6]| peers.get(mac).is_some_and(|p| p.airdrop.is_some());
    let incoming_seen = peers.get(&incoming).and_then(|p| p.last_seen);

    // Pass 1: unpinned, non-AirDrop, non-master peers (oldest first).
    let background = peer_ops
        .iter()
        .filter(|(mac, op)| {
            **mac != incoming && Some(**mac) != master && !op.pinned && !is_airdrop(mac)
        })
        .min_by_key(|(mac, op)| activity(mac, op))
        .and_then(|(mac, op)| {
            if incoming_pinned {
                return Some(*mac);
            }
            let victim_seen = activity(mac, op);
            let newer_enough = incoming_seen
                .is_some_and(|inc| inc.saturating_duration_since(victim_seen) >= EVICT_HYSTERESIS);
            newer_enough.then_some(*mac)
        });
    if background.is_some() || !incoming_pinned {
        return background;
    }

    // Pass 2 (only for pinned AirDrop peers): any non-master peer (oldest first).
    peer_ops
        .iter()
        .filter(|(mac, _)| **mac != incoming && Some(**mac) != master)
        .min_by_key(|(mac, op)| (op.pinned, activity(mac, op)))
        .map(|(mac, _)| *mac)
}

fn is_airdrop_service_name(name: &[u8]) -> bool {
    name == AIRDROP_PTR_NAME || name == AIRDROP_UNCOMPRESSED_LOCAL
}

fn ends_with_airdrop_service_name(name: &[u8]) -> bool {
    name.ends_with(&AIRDROP_PTR_NAME) || name.ends_with(&AIRDROP_UNCOMPRESSED_LOCAL)
}

/// The AWDL action frame body inside the data of an event.
fn tlv(kind: u8, value: &[u8]) -> Vec<u8> {
    let mut out = vec![kind];
    out.extend_from_slice(&(value.len() as u16).to_le_bytes());
    out.extend_from_slice(value);
    out
}

/// Replaces the value of the first TLV of `kind`, an empty `value` removes
/// it. TLVs start at `tlv_off`, the 16 bit length at `len_off` counts
/// everything after it.
fn replace_tlv(data: &[u8], tlv_off: usize, len_off: usize, kind: u8, value: &[u8]) -> Vec<u8> {
    let mut i = tlv_off;
    while i + 3 <= data.len() {
        let len = u16::from_le_bytes([data[i + 1], data[i + 2]]) as usize;
        if data[i] == kind {
            let mut out = data[..i].to_vec();
            if !value.is_empty() {
                out.extend(tlv(kind, value));
            }
            out.extend_from_slice(&data[(i + 3 + len).min(data.len())..]);
            let delta = out.len() as i32 - data.len() as i32;
            let total = (u16::from_le_bytes([data[len_off], data[len_off + 1]]) as i32 + delta) as u16;
            out[len_off..len_off + 2].copy_from_slice(&total.to_le_bytes());
            return out;
        }
        i += 3 + len;
    }
    data.to_vec()
}

/// A service response record: u16 length of name and type, name, type,
/// u16 data length, u16 0, data.
fn service_record_bytes(name: &[u8], kind: u8, data: &[u8]) -> Vec<u8> {
    let mut out = ((name.len() + 1) as u16).to_le_bytes().to_vec();
    out.extend_from_slice(name);
    out.push(kind);
    out.extend_from_slice(&(data.len() as u16).to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(data);
    out
}

/// One record of a service response TLV: name, record type and data.
/// Layout: u16 length of name and type, name, type, u16 data length,
/// u16 0, data.
fn service_record(v: &[u8]) -> Option<(&[u8], u8, &[u8])> {
    let n = u16::from_le_bytes([*v.first()?, *v.get(1)?]) as usize;
    if n == 0 {
        return None;
    }
    let name = v.get(2..1 + n)?;
    let kind = *v.get(1 + n)?;
    let dlen = u16::from_le_bytes([*v.get(2 + n)?, *v.get(3 + n)?]) as usize;
    let data = v.get(6 + n..6 + n + dlen)?;
    Some((name, kind, data))
}

/// The first DNS label of a record data.
fn first_label(data: &[u8]) -> Option<String> {
    let len = *data.first()? as usize;
    if len == 0 || len >= 0xc0 {
        return None;
    }
    data.get(1..1 + len).map(|l| String::from_utf8_lossy(l).into_owned())
}

fn ifname(ifindex: u32) -> Result<String> {
    let mut buf = [0u8; libc::IF_NAMESIZE];
    // SAFETY: buf has IF_NAMESIZE bytes as if_indextoname requires.
    let ret = unsafe { libc::if_indextoname(ifindex, buf.as_mut_ptr() as *mut libc::c_char) };
    if ret.is_null() {
        bail!("no interface with index {ifindex}");
    }
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    Ok(String::from_utf8_lossy(&buf[..end]).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_airdrop_records_of_macos() {
        let ptr = hex("0300c0070c0f0000000c303561323034633462316135c000");
        let (name, kind, data) = service_record(&ptr).unwrap();
        assert_eq!((name, kind), (&[0xc0, 0x07][..], DNS_PTR));
        assert_eq!(first_label(data).unwrap(), "05a204c4b1a5");
        let srv = hex(concat!(
            "10000c303561323034633462316135c007212d00000000000000224224",
            "64626364373433632d386666322d343735392d393830372d343533653964336565396132c00c"
        ));
        let (_, kind, data) = service_record(&srv).unwrap();
        assert_eq!(kind, DNS_SRV);
        assert_eq!(u16::from_be_bytes([data[4], data[5]]), 8770);
    }

    #[test]
    fn builds_the_airdrop_records_like_macos() {
        let inst = b"05a204c4b1a5";
        let host = b"dbcd743c-8ff2-4759-9807-453e9d3ee9a2";
        let mut name = vec![12u8];
        name.extend_from_slice(inst);
        name.extend_from_slice(&AIRDROP_PTR_NAME);
        let mut ptr = vec![12u8];
        ptr.extend_from_slice(inst);
        ptr.extend_from_slice(&NAME_SELF);
        assert_eq!(
            service_record_bytes(&AIRDROP_PTR_NAME, DNS_PTR, &ptr),
            hex("0300c0070c0f0000000c303561323034633462316135c000")
        );
        let mut srv = vec![0, 0, 0, 0, 0x22, 0x42, host.len() as u8];
        srv.extend_from_slice(host);
        srv.extend_from_slice(&NAME_LOCAL);
        assert_eq!(
            service_record_bytes(&name, DNS_SRV, &srv),
            hex(concat!(
                "10000c303561323034633462316135c007212d00000000000000224224",
                "64626364373433632d386666322d343735392d393830372d343533653964336565396132c00c"
            ))
        );
    }

    #[test]
    fn link_local_flips_the_local_bit() {
        assert_eq!(link_local(&[0x32, 0x09, 0xdb, 0x27, 0x82, 0x08]), "fe80::3009:dbff:fe27:8208");
    }

    #[test]
    fn inserts_the_arpa_tlv_before_the_version() {
        let p = hex(PAYLOAD);
        let out = insert_tlv(&p, 14, 0, &[0x10, 1, 0, 0xaa]);
        assert_eq!(out.len(), p.len() + 4);
        assert_eq!(u16::from_le_bytes([out[0], out[1]]), 0x8b + 4);
        assert_eq!(&out[out.len() - 9..out.len() - 5], &[0x10, 1, 0, 0xaa]);
    }
}

#[cfg(test)]
mod peer_ie_tests {
    use super::*;

    /// The awdl_peer_op macOS 15.4.1 sent for this device starts its HT
    /// element with 2d1a6f001fffff0000 and carries the VHT element
    /// bf0c32008003faff0000faff0000. Both come from the TLVs we send.
    #[test]
    fn builds_the_elements_macos_built_from_our_tlvs() {
        let payload = hex(PAYLOAD);
        let mut ht = None;
        let mut vht = None;
        for (kind, value) in tlvs(&payload[2..]) {
            match kind {
                TLV_HT_CAPS => ht = ht_ie(value),
                TLV_VHT_CAPS => vht = vht_ie(value),
                _ => {}
            }
        }
        let ht = ht.expect("HT TLV in the payload");
        assert_eq!(ht.len(), 28);
        assert_eq!(ht[..9], hex("2d1a6f001fffff0000")[..]);
        assert!(ht[9..].iter().all(|&b| b == 0));
        assert_eq!(vht.expect("VHT TLV in the payload"), hex("bf0c32008003faff0000faff0000"));
    }

    #[test]
    fn direct_master_outranks_higher_metric_relay() {
        let now = Instant::now();
        let relay = Election {
            master: [0x7a, 0xf8, 0xba, 0x2d, 0x98, 0xa3],
            sync_peer: [0x52, 0x25, 0xe4, 0x47, 0xa0, 0xc1],
            master_counter: 1,
            distance: 1,
            master_metric: 0x21a,
            last_seen: now,
        };
        let direct = Election {
            master: [0x6e, 0x2a, 0x7b, 0x0f, 0x10, 0x59],
            sync_peer: [0x6e, 0x2a, 0x7b, 0x0f, 0x10, 0x59],
            master_counter: 1,
            distance: 0,
            master_metric: 0x20c,
            last_seen: now,
        };
        assert!(!relay.is_direct());
        assert_eq!(relay.sync_addr(), relay.sync_peer);
        assert!(direct.is_direct());
        assert_eq!(direct.sync_addr(), direct.master);
        assert!(election_rank(&direct) > election_rank(&relay));
        // A stable local direct master outranks a higher-metric peer that recently timed out
        let flaky = Election { master_metric: 0x220, ..direct };
        assert!(master_priority(&direct, false) > master_priority(&flaky, true));
    }

    #[test]
    fn eviction_prefers_oldest_background_peer_and_protects_pinned_and_master() {
        let now = Instant::now();
        let old = now - Duration::from_secs(20);
        let mid = now - Duration::from_secs(10);
        let m_master = [0x01; 6];
        let m_pinned = [0x02; 6];
        let m_bg_old = [0x03; 6];
        let m_bg_new = [0x04; 6];
        let m_incoming = [0x05; 6];

        let mut peer_ops = HashMap::new();
        peer_ops.insert(m_master, PeerOp { ies: vec![], pinned: false, last_used: old });
        peer_ops.insert(m_pinned, PeerOp { ies: vec![], pinned: true, last_used: old });
        peer_ops.insert(m_bg_old, PeerOp { ies: vec![], pinned: false, last_used: old });
        peer_ops.insert(m_bg_new, PeerOp { ies: vec![], pinned: false, last_used: mid });

        let mut peers = HashMap::new();
        peers.insert(m_bg_old, Peer { mac: m_bg_old, last_seen: Some(old), ..Default::default() });
        peers.insert(m_bg_new, Peer { mac: m_bg_new, last_seen: Some(mid), ..Default::default() });
        peers.insert(m_incoming, Peer { mac: m_incoming, last_seen: Some(now), ..Default::default() });

        // Fresh background peer evicts strictly older background peer, never master or pinned
        assert_eq!(
            pick_eviction_victim(&peer_ops, &peers, m_incoming, false, Some(m_master)),
            Some(m_bg_old)
        );

        // An older background peer must NOT evict newer installed peers (prevents slot thrashing)
        let m_older_incoming = [0x06; 6];
        peers.insert(
            m_older_incoming,
            Peer { mac: m_older_incoming, last_seen: Some(old - Duration::from_secs(1)), ..Default::default() },
        );
        assert_eq!(
            pick_eviction_victim(&peer_ops, &peers, m_older_incoming, false, Some(m_master)),
            None
        );

        // If only master and pinned remain, unpinned background peer gets None
        peer_ops.remove(&m_bg_old);
        peer_ops.remove(&m_bg_new);
        assert_eq!(
            pick_eviction_victim(&peer_ops, &peers, m_incoming, false, Some(m_master)),
            None
        );
        // Pinned incoming AirDrop peer can evict oldest non-master peer
        assert_eq!(
            pick_eviction_victim(&peer_ops, &peers, m_incoming, true, Some(m_master)),
            Some(m_pinned)
        );
    }

    #[test]
    fn detects_ebade_in_anyhow_chain() {
        let err: anyhow::Error = io::Error::from_raw_os_error(libc::EBADE).into();
        let wrapped = err.context("AWDL peer add");
        assert!(is_ebade(&wrapped));
        let other: anyhow::Error = io::Error::from_raw_os_error(libc::ENOENT).into();
        assert!(!is_ebade(&other));
    }

    #[test]
    fn patches_country_code_in_data_path_tlv() {
        let mut p_au = hex(PAYLOAD);
        assert!(p_au.windows(4).any(|w| w == [b'D', b'E', 0x00, 0x03]));
        patch_data_path_tlv(&mut p_au, 14, *b"AU", 149);
        assert!(p_au.windows(4).any(|w| w == [b'A', b'U', 0x00, 0x07]));
        assert!(!p_au.windows(2).any(|w| w == b"DE"));

        let mut p_de = hex(PAYLOAD);
        patch_data_path_tlv(&mut p_de, 14, *b"DE", 44);
        assert!(p_de.windows(4).any(|w| w == [b'D', b'E', 0x00, 0x03]));
    }
}
