// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 André Eikmeyer <andre.eikmeyer@kait2en.org>
//! AirDrop receivers through the t2-drop service (org.t2drop on the system
//! bus). t2-airshare only talks to it over D-Bus, the AWDL and AirDrop code
//! lives in t2-drop.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use futures_util::StreamExt;
use zbus::proxy;
use zbus::zvariant::OwnedFd;

#[proxy(interface = "org.t2drop.Sender1", default_service = "org.t2drop", default_path = "/org/t2drop")]
trait Sender1 {
    fn browse(&self) -> zbus::Result<()>;
    fn receivers(&self) -> zbus::Result<Vec<(String, String)>>;
    fn send(&self, id: &str, names: Vec<String>, fds: Vec<OwnedFd>, sender_name: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    fn receivers_changed(&self, receivers: Vec<(String, String)>) -> zbus::Result<()>;

    #[zbus(signal)]
    fn send_progress(&self, id: String, accepted: bool, sent: u64, total: u64) -> zbus::Result<()>;
}

/// Whether the t2-drop service runs or can be started on this system.
pub async fn available(connection: &zbus::Connection) -> bool {
    let Ok(dbus) = zbus::fdo::DBusProxy::new(connection).await else { return false };
    let Ok(name) = zbus::names::BusName::try_from("org.t2drop") else { return false };
    if dbus.name_has_owner(name).await.unwrap_or(false) {
        return true;
    }
    dbus.list_activatable_names()
        .await
        .map(|names| names.iter().any(|n| n.as_str() == "org.t2drop"))
        .unwrap_or(false)
}

/// What the AirDrop browse reports to the send window.
pub enum Update {
    /// The receivers found, by id
    Receivers(HashMap<String, String>),
    /// The service cannot look for receivers while Bluetooth is off
    BluetoothOff,
    Failed(String),
}

fn bluetooth_off(err: &anyhow::Error) -> bool {
    matches!(
        err.downcast_ref::<zbus::Error>(),
        Some(zbus::Error::MethodError(name, _, _)) if name.as_str() == "org.t2drop.Error.BluetoothOff"
    )
}

/// Browses for AirDrop receivers and reports every change. Ends when
/// `report` returns false. Waits for the service while it is missing and
/// browses again after it restarted or failed. Stopping the task ends the
/// browse, the service notices the caller leaving the bus.
pub async fn browse(mut report: impl FnMut(Update) -> bool) -> Result<()> {
    let connection = zbus::Connection::system().await.context("system bus")?;
    let mut known = HashMap::new();
    let mut last_error = String::new();
    loop {
        if available(&connection).await {
            match browse_once(&connection, &mut known, &mut report).await {
                Ok(()) => return Ok(()),
                Err(err) => {
                    let update = if bluetooth_off(&err) {
                        Update::BluetoothOff
                    } else {
                        Update::Failed(format!("{err:#}"))
                    };
                    let text = format!("{err:#}");
                    if text != last_error {
                        last_error = text;
                        if !report(update) {
                            return Ok(());
                        }
                    }
                }
            }
            if !known.is_empty() {
                known.clear();
                if !report(Update::Receivers(known.clone())) {
                    return Ok(());
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

async fn browse_once(
    connection: &zbus::Connection,
    known: &mut HashMap<String, String>,
    report: &mut impl FnMut(Update) -> bool,
) -> Result<()> {
    let sender = Sender1Proxy::new(connection).await?;
    let mut changed = sender.receive_receivers_changed().await?;
    sender.browse().await?;
    let mut poll = tokio::time::interval(Duration::from_secs(2));
    poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        let list: HashMap<String, String> = tokio::select! {
            _ = poll.tick() => sender.receivers().await?.into_iter().collect(),
            sig = changed.next() => match sig {
                Some(sig) => match sig.args() {
                    Ok(args) => args.receivers().iter().cloned().collect(),
                    Err(_) => continue,
                },
                None => bail!("t2-drop signal stream closed"),
            },
        };
        if &list != known {
            *known = list;
            if !report(Update::Receivers(known.clone())) {
                return Ok(());
            }
        }
    }
}

/// How a send goes on.
pub enum SendState {
    /// The user on the receiver accepted.
    Accepted,
    /// Bytes of the upload sent so far, of all, after the acceptance.
    Sent(u64, u64),
}

/// Aborts a previous browse task once dropped or explicitly released.
pub struct AbortOnDrop(Option<tokio::task::JoinHandle<()>>);

impl AbortOnDrop {
    pub fn new(task: Option<tokio::task::JoinHandle<()>>) -> Self {
        Self(task)
    }

    fn abort_now(&mut self) {
        if let Some(task) = self.0.take() {
            task.abort();
        }
    }
}

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.abort_now();
    }
}

/// Sends `files` to the receiver `id` and returns once it has them.
/// `progress` hears when the receiver accepted and how much went out.
/// If `prev_browse` is provided, it is aborted only after this caller
/// registers its own `browse()` so t2-drop never bounces its beacon.
pub async fn send(
    id: &str,
    files: &[PathBuf],
    sender_name: &str,
    mut prev_browse: AbortOnDrop,
    mut progress: impl FnMut(SendState),
) -> Result<()> {
    let mut names = Vec::new();
    let mut fds = Vec::new();
    for path in files {
        let file = std::fs::File::open(path).with_context(|| format!("open {}", path.display()))?;
        names.push(
            path.file_name()
                .and_then(|n| n.to_str())
                .with_context(|| format!("no file name in {}", path.display()))?
                .to_owned(),
        );
        fds.push(OwnedFd::from(std::os::fd::OwnedFd::from(file)));
    }
    let connection = zbus::Connection::system().await.context("system bus")?;
    let sender = Sender1Proxy::new(&connection).await?;
    // The service only sends while someone browses, this caller included.
    sender.browse().await?;
    prev_browse.abort_now();
    let mut updates = sender.receive_send_progress().await?;
    let call = sender.send(id, names, fds, sender_name);
    tokio::pin!(call);
    let mut accepted = false;
    loop {
        tokio::select! {
            result = &mut call => {
                result?;
                return Ok(());
            }
            Some(update) = updates.next() => {
                let Ok(args) = update.args() else { continue };
                if args.id() != id || !args.accepted() {
                    continue;
                }
                if !accepted {
                    accepted = true;
                    progress(SendState::Accepted);
                }
                if *args.total() > 0 {
                    progress(SendState::Sent(*args.sent(), *args.total()));
                }
            }
        }
    }
}
