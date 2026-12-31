// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 André Eikmeyer <andre.eikmeyer@kait2en.org>
//! One AWDL session: brings AWDL up, keeps it running, finds the AirDrop
//! receivers around and sends files to them on request. The own AirDrop
//! server always runs, the service is advertised while `receiving` is set.
//! Runs in its own thread, the netlink calls block.

use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use log::{info, warn};
use rand::RngCore;

use crate::airdrop::{File, Receiver, SendProgress};
use crate::awdl::{Awdl, MAX_FW_PEERS, Service, link_local, mac_str};
use crate::nl80211::Nl80211;
use crate::receive::{Handler, Server};

/// How often the AWDL requests are sent again, as macOS does.
const REFRESH: Duration = Duration::from_millis(2500);
/// Attempts of /Discover, each with a 1.5 s connect timeout and a 0.25 s pause.
const DISCOVER_ATTEMPTS: u32 = 10;
/// Pause between /Discover retries.
const DISCOVER_RETRY_PAUSE: Duration = Duration::from_millis(250);
/// Wait before retrying /Discover on an unreachable peer whose service instance
/// has not changed, avoiding continuous TCP SYN storms against neighbors.
const DISCOVER_FAIL_COOLDOWN: Duration = Duration::from_secs(15);
/// Clear cached receivers once nobody has been browsing for this long (e.g.
/// while AWDL stays up for receiving), since iOS closes port 8770 when our
/// BLE wake beacon is off.
const IDLE_RECEIVER_CLEAR: Duration = Duration::from_secs(15);
/// How long a receiver may stay silent before it is dropped.
const RECEIVER_TIMEOUT: Duration = Duration::from_secs(30);
/// Time the user on the receiver has to accept.
const ASK_TIMEOUT: Duration = Duration::from_secs(120);
/// Port of the own AirDrop server, the one macOS uses.
const AIRDROP_PORT: u16 = 8770;
/// TXT flags of the own service, the value macOS 15.4.1 announces.
const AIRDROP_FLAGS: u32 = 13311;

/// An AirDrop receiver, `id` is its AWDL MAC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceiverInfo {
    pub id: String,
    pub name: String,
}

pub struct SendRequest {
    pub id: String,
    pub sender: String,
    pub files: Vec<File>,
    pub reply: mpsc::Sender<Result<()>>,
    /// Hears when the receiver accepted and how much went out
    pub progress: mpsc::Sender<SendProgress>,
}

pub struct Session {
    stop: Arc<AtomicBool>,
    requests: mpsc::Sender<SendRequest>,
    thread: Option<JoinHandle<()>>,
}

impl Session {
    /// Starts AWDL on `primary`. `changed` gets the receiver list whenever
    /// it changes. `handler` takes the transfers of senders, they only find
    /// this device while `receiving` is set.
    pub fn start(
        primary: &str,
        handler: Arc<dyn Handler>,
        receiving: Arc<AtomicBool>,
        browsing: Arc<AtomicBool>,
        busy: Arc<AtomicBool>,
        changed: impl Fn(Vec<ReceiverInfo>) + Send + 'static,
    ) -> Result<Self> {
        let primary = ifindex(primary)?;
        let nl = Nl80211::open(primary)?;
        let events = nl.events()?;
        let awdl = Awdl::up(nl, random_mac(), awdl_host())?;
        info!("AWDL up on {} as {}", awdl.ifname, mac_str(&awdl.mac));
        let stop = Arc::new(AtomicBool::new(false));
        let listening = Arc::new(AtomicBool::new(false));
        spawn_server(link_local(&awdl.mac), awdl.ifindex, handler, stop.clone(), listening.clone());
        let (requests, request_rx) = mpsc::channel();
        let (ev_tx, ev_rx) = mpsc::channel();
        std::thread::spawn(move || {
            while let Ok(batch) = events.next() {
                for ev in batch {
                    if ev_tx.send(ev).is_err() {
                        return;
                    }
                }
            }
        });
        let thread_stop = stop.clone();
        let flags = SessionFlags { receiving, browsing, listening, busy };
        let thread = std::thread::spawn(move || {
            run(awdl, ev_rx, request_rx, thread_stop, &flags, changed);
        });
        Ok(Self { stop, requests, thread: Some(thread) })
    }

    pub fn send(&self, request: SendRequest) -> Result<()> {
        self.requests.send(request).map_err(|_| anyhow!("AWDL session ended"))
    }

    pub fn is_running(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Known {
    name: String,
    port: u16,
}

struct SessionFlags {
    receiving: Arc<AtomicBool>,
    browsing: Arc<AtomicBool>,
    listening: Arc<AtomicBool>,
    busy: Arc<AtomicBool>,
}

fn run(
    mut awdl: Awdl,
    events: mpsc::Receiver<crate::nl80211::Event>,
    requests: mpsc::Receiver<SendRequest>,
    stop: Arc<AtomicBool>,
    flags: &SessionFlags,
    changed: impl Fn(Vec<ReceiverInfo>),
) {
    let instance = random_instance();
    let mut advertised = false;
    let (found_tx, found_rx) = mpsc::channel::<([u8; 6], String, u16, Option<String>)>();
    let (dead_tx, dead_rx) = mpsc::channel::<[u8; 6]>();
    let mut last_refresh = Instant::now();
    let mut browsing_idle_since: Option<Instant> = None;
    let mut asked: HashSet<[u8; 6]> = HashSet::new();
    let mut discover_cooldown: HashMap<[u8; 6], (String, Instant)> = HashMap::new();
    let mut known: HashMap<[u8; 6], Known> = HashMap::new();
    let mut published: Vec<ReceiverInfo> = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        let transfer_active = flags.busy.load(Ordering::Relaxed);
        if let Ok(ev) = events.recv_timeout(Duration::from_millis(50)) {
            if let Err(err) = awdl.handle_event(&ev, transfer_active) {
                warn!("{err:#}");
            }
            while let Ok(ev) = events.try_recv() {
                if let Err(err) = awdl.handle_event(&ev, transfer_active) {
                    warn!("{err:#}");
                }
            }
        }
        awdl.retry_sync(transfer_active);
        if last_refresh.elapsed() >= REFRESH {
            last_refresh = Instant::now();
            if let Err(err) = awdl.refresh() {
                warn!("AWDL refresh: {err:#}");
                break;
            }
        }

        // A sender that finds the service before the server listens waits
        // 5 s before it tries again
        let receive = flags.receiving.load(Ordering::Relaxed) && flags.listening.load(Ordering::Relaxed);
        if receive != advertised {
            let service = receive.then(|| Service { instance: instance.clone(), port: AIRDROP_PORT, flags: AIRDROP_FLAGS });
            match awdl.set_service(service) {
                Ok(()) => {
                    advertised = receive;
                    info!("AirDrop service {instance} {}", if receive { "advertised" } else { "withdrawn" });
                }
                Err(err) => {
                    warn!("AirDrop service: {err:#}");
                    break;
                }
            }
        }

        // Senders connect to the own server, their replies need the
        // neighbour entry and the firmware peer entry as well. Only consider
        // the top MAX_FW_PEERS most-recently-seen peers as unpinned so they
        // never thrash or evict pinned AirDrop receivers.
        if advertised {
            let mut macs: Vec<([u8; 6], Option<Instant>)> =
                awdl.peers.iter().map(|(mac, p)| (*mac, p.last_seen)).collect();
            macs.sort_by_key(|a| std::cmp::Reverse(a.1));
            macs.truncate(MAX_FW_PEERS);
            for (mac, _) in macs {
                if let Err(err) = awdl.add_peer(mac, false) {
                    warn!("peer {}: {err:#}", mac_str(&mac));
                }
            }
        }

        // Ask every new AirDrop receiver for its name only while a caller is
        // browsing/sending, and back off unreachable neighbors unless their
        // AirDrop service instance changes (e.g. switched to Everyone).
        let is_browsing = flags.browsing.load(Ordering::Relaxed);
        if is_browsing {
            browsing_idle_since = None;
            let now = Instant::now();
            discover_cooldown.retain(|_, (_, until)| *until > now);
            let new: Vec<_> = awdl
                .peers
                .values()
                .filter(|p| !asked.contains(&p.mac))
                .filter_map(|p| p.airdrop.as_ref().map(|a| (p.mac, a.0.clone(), a.1)))
                .filter(|(mac, inst, _)| {
                    discover_cooldown
                        .get(mac)
                        .is_none_or(|(prev_inst, until)| prev_inst != inst || now >= *until)
                })
                .collect();
            for (mac, inst, port) in new {
                match awdl.add_peer(mac, true) {
                    Ok(true) => {}
                    Ok(false) => continue,
                    Err(err) => {
                        warn!("peer {}: {err:#}", mac_str(&mac));
                        continue;
                    }
                }
                let Ok(receiver) = Receiver::new(&link_local(&mac), awdl.ifindex, port) else { continue };
                asked.insert(mac);
                discover_cooldown.remove(&mac);
                let tx = found_tx.clone();
                let thread_stop = stop.clone();
                std::thread::spawn(move || {
                    // The link local address of awdl0 is unusable until its
                    // duplicate address detection ends, so retry for a while.
                    let mut name = None;
                    for attempt in 1..=DISCOVER_ATTEMPTS {
                        if thread_stop.load(Ordering::Relaxed) {
                            break;
                        }
                        match receiver.discover() {
                            Ok(n) => {
                                name = n;
                                break;
                            }
                            Err(err) if attempt == DISCOVER_ATTEMPTS => {
                                warn!("discover {}: {err:#}", mac_str(&mac));
                            }
                            Err(err) => {
                                log::debug!("waiting for {} ({err})", mac_str(&mac));
                                std::thread::sleep(DISCOVER_RETRY_PAUSE);
                            }
                        }
                    }
                    let _ = tx.send((mac, inst, port, name));
                });
            }
        } else if !known.is_empty() {
            let since = *browsing_idle_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= IDLE_RECEIVER_CLEAR {
                for mac in known.keys().copied().collect::<Vec<_>>() {
                    awdl.clear_airdrop(&mac);
                }
                known.clear();
                asked.clear();
                discover_cooldown.clear();
                browsing_idle_since = None;
            }
        } else {
            discover_cooldown.retain(|_, (_, until)| *until > Instant::now());
        }
        while let Ok(mac) = dead_rx.try_recv() {
            if known.remove(&mac).is_some() {
                info!("dropping unreachable AirDrop receiver ({})", mac_str(&mac));
            }
            asked.remove(&mac);
            discover_cooldown.remove(&mac);
            awdl.clear_airdrop(&mac);
        }
        while let Ok((mac, inst, port, name)) = found_rx.try_recv() {
            match name {
                Some(name) => {
                    info!("AirDrop receiver {name} ({})", mac_str(&mac));
                    known.insert(mac, Known { name, port });
                }
                // Cool down briefly before retrying an unreachable neighbor
                None => {
                    asked.remove(&mac);
                    discover_cooldown.insert(mac, (inst, Instant::now() + DISCOVER_FAIL_COOLDOWN));
                    if !known.contains_key(&mac) {
                        awdl.unpin_peer(&mac);
                    }
                }
            }
        }

        // Drop receivers and firmware peers that went silent
        let now = Instant::now();
        known.retain(|mac, _| {
            awdl.peers
                .get(mac)
                .and_then(|p| p.last_seen)
                .is_some_and(|t| now.duration_since(t) < RECEIVER_TIMEOUT)
        });
        let keep: HashSet<[u8; 6]> = known.keys().copied().collect();
        awdl.prune_peers(RECEIVER_TIMEOUT, &keep);
        asked.retain(|mac| known.contains_key(mac) || awdl.peers.contains_key(mac));

        let mut list: Vec<ReceiverInfo> = known
            .iter()
            .map(|(mac, k)| ReceiverInfo { id: mac_str(mac), name: k.name.clone() })
            .collect();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        if list != published {
            published = list.clone();
            changed(list);
        }

        while let Ok(request) = requests.try_recv() {
            let target = known.iter().find(|(mac, _)| mac_str(mac) == request.id);
            let Some((&mac, k)) = target else {
                let _ = request.reply.send(Err(anyhow!("receiver {} is gone", request.id)));
                continue;
            };
            // Ensure the target receiver is pinned in the firmware peer table
            if let Err(err) = awdl.add_peer(mac, true) {
                warn!("peer {}: {err:#}", mac_str(&mac));
            }
            match Receiver::new(&link_local(&mac), awdl.ifindex, k.port) {
                Ok(receiver) => {
                    let target_name = k.name.clone();
                    let target_id = request.id.clone();
                    let dead_tx = dead_tx.clone();
                    std::thread::spawn(move || {
                        let SendRequest { sender, files, reply, progress, .. } = request;
                        let count = files.len();
                        info!("AirDrop sending {count} file(s) to {target_name} ({target_id})");
                        let r = receiver.send(&sender, files, ASK_TIMEOUT, &mut |p| {
                            let _ = progress.send(p);
                        });
                        match &r {
                            Ok(()) => info!("AirDrop sent to {target_name} ({target_id})"),
                            Err(err) => {
                                warn!("AirDrop send to {target_name} ({target_id}) failed: {err:#}");
                                if is_receiver_gone(err) {
                                    let _ = dead_tx.send(mac);
                                }
                            }
                        }
                        let _ = reply.send(r);
                    });
                }
                Err(err) => {
                    let _ = request.reply.send(Err(err));
                }
            }
        }
    }
    changed(Vec::new());
    awdl.down();
    info!("AWDL down");
}

/// Starts the AirDrop server once the link local address of the AWDL
/// interface is usable, which takes about 2 s after the interface comes
/// up. Sets `listening` then.
fn spawn_server(
    address: String,
    scope: u32,
    handler: Arc<dyn Handler>,
    stop: Arc<AtomicBool>,
    listening: Arc<AtomicBool>,
) {
    std::thread::spawn(move || {
        let server = loop {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            match Server::bind(&address, scope, AIRDROP_PORT) {
                Ok(server) => break server,
                Err(err) => {
                    log::debug!("AirDrop server: {err:#}");
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        };
        listening.store(true, Ordering::Relaxed);
        info!("AirDrop server on [{address}]:{AIRDROP_PORT}");
        server.serve(handler, &stop);
    });
}

/// A service instance name in the form macOS uses, 12 hex digits.
fn random_instance() -> String {
    let mut b = [0u8; 6];
    rand::thread_rng().fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// A host name in the form macOS uses on AWDL (a UUID).
fn awdl_host() -> String {
    let mut b = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut b);
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

fn random_mac() -> [u8; 6] {
    let mut mac = [0u8; 6];
    rand::thread_rng().fill_bytes(&mut mac);
    mac[0] = (mac[0] & 0xfe) | 0x02;
    mac
}

fn is_receiver_gone(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| {
        cause.downcast_ref::<std::io::Error>().is_some_and(|e| {
            matches!(e.kind(), std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::TimedOut)
        })
    })
}

fn ifindex(name: &str) -> Result<u32> {
    let c = CString::new(name)?;
    // SAFETY: c is a valid NUL terminated string.
    let index = unsafe { libc::if_nametoindex(c.as_ptr()) };
    if index == 0 {
        bail!("no interface {name}");
    }
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_connection_refused_and_timeout_as_receiver_gone() {
        let refused = anyhow::Error::new(std::io::Error::from(std::io::ErrorKind::ConnectionRefused))
            .context("connect to [fe80::1%16]:8770");
        assert!(is_receiver_gone(&refused));
        let timed_out = anyhow::Error::new(std::io::Error::from(std::io::ErrorKind::TimedOut))
            .context("connect to [fe80::1%16]:8770");
        assert!(is_receiver_gone(&timed_out));
        let declined = anyhow!("declined on the receiver");
        assert!(!is_receiver_gone(&declined));
    }
}
