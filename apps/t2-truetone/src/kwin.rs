// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Julian A. <jul.alx@outlook.com>
//! KWin Wayland backend via the `t2truetone_kwin` plugin (`org.kait2en.KWin.TrueTone`)
//! and KDE Night Light inhibition (`org.kde.KWin.NightLight`).
//!
//! KWin applies `BackendOutput::setChannelFactors(QVector3D)` directly in linear
//! light inside its color pipeline, composing cleanly with ICC profiles and
//! affecting only the built-in internal panel.

use std::time::Instant;

use anyhow::{Context, Result, anyhow};
use zbus::blocking::{Connection, Proxy};
use zbus::proxy::CacheProperties;

use crate::desktop::{DisplayOutput, GAIN_EPS, NightLight, TICK};

const PLUGIN_NAME: &str = "t2truetone_kwin";
const SERVICE: &str = "org.kait2en.KWin.TrueTone";
const PATH: &str = "/TrueTone";
const INTERFACE: &str = "org.kait2en.KWin.TrueTone";

pub struct Kwin {
    _conn: Connection,
    proxy: Proxy<'static>,
    pub connector: String,
}

impl Kwin {
    pub fn connect() -> Result<Self> {
        let conn = Connection::session().context("connecting to the session bus")?;
        ensure_plugin_loaded(&conn)?;

        let proxy: Proxy<'static> = zbus::blocking::proxy::Builder::new(&conn)
            .destination(SERVICE)?
            .path(PATH)?
            .interface(INTERFACE)?
            .cache_properties(CacheProperties::No)
            .build()
            .context("KWin TrueTone proxy")?;

        let has_internal: bool = proxy
            .call("HasInternalOutput", &())
            .context("querying KWin TrueTone plugin for internal panel")?;
        if !has_internal {
            return Err(anyhow!("no active built-in panel reported by KWin"));
        }
        let connector: String = proxy.call("InternalOutputName", &()).unwrap_or_else(|_| "eDP".into());
        Ok(Kwin { _conn: conn, proxy, connector })
    }

    pub fn has_internal_output(&self) -> Result<bool> {
        self.proxy.call("HasInternalOutput", &()).context("KWin HasInternalOutput")
    }

    pub fn set_channel_factors(&self, gains: [f64; 3]) -> Result<()> {
        self.proxy
            .call_method("SetChannelFactors", &(gains[0], gains[1], gains[2]))
            .context("KWin SetChannelFactors")?;
        Ok(())
    }

    pub fn reset(&self) -> Result<()> {
        self.proxy.call_method("Reset", &()).context("KWin Reset")?;
        Ok(())
    }
}

pub struct KwinOutput {
    kwin: Kwin,
    sent: Option<[f64; 3]>,
    checked: Instant,
}

impl KwinOutput {
    pub fn open() -> Result<Self> {
        let kwin = Kwin::connect()?;
        Ok(KwinOutput { kwin, sent: None, checked: Instant::now() })
    }
}

impl DisplayOutput for KwinOutput {
    fn checked(&self) -> Instant {
        self.checked
    }

    fn check(&mut self) -> Result<()> {
        self.checked = Instant::now();
        if !self.kwin.has_internal_output()? {
            return Err(anyhow!("built-in panel is no longer active in KWin"));
        }
        Ok(())
    }

    fn apply(&mut self, gains: [f64; 3]) -> Result<()> {
        if let Some(s) = self.sent {
            if (0..3).all(|i| (s[i] - gains[i]).abs() < GAIN_EPS) {
                return Ok(());
            }
        }
        self.kwin.set_channel_factors(gains)?;
        self.sent = Some(gains);
        Ok(())
    }

    /// Fade back to neutral white over about 1.5 s, then release KWin control.
    fn restore(&mut self) {
        let from = self.sent.unwrap_or([1.0; 3]);
        for i in 1..=15 {
            let t = i as f64 / 15.0;
            let k = t * t * (3.0 - 2.0 * t);
            let g = [0, 1, 2].map(|c| from[c] + (1.0 - from[c]) * k);
            if let Err(e) = self.kwin.set_channel_factors(g) {
                eprintln!("t2-truetone: could not restore KWin channel factors: {e:#}");
                return;
            }
            std::thread::sleep(TICK);
        }
        if let Err(e) = self.kwin.reset() {
            eprintln!("t2-truetone: could not reset KWin TrueTone plugin: {e:#}");
        }
    }
}

/// Inhibits KDE's built-in Night Light while TrueTone or Evening Mode is active.
/// KWin ties the inhibition cookie to the lifetime of the D-Bus connection, so
/// holding the connection here ensures an automatic release even on a crash.
pub struct KwinNightLight {
    inhibit: Option<(Connection, u32)>,
}

impl KwinNightLight {
    pub fn new() -> Self {
        KwinNightLight { inhibit: None }
    }
}

impl Default for KwinNightLight {
    fn default() -> Self {
        Self::new()
    }
}

impl NightLight for KwinNightLight {
    fn sync(&mut self, take_over: bool) {
        if take_over {
            if self.inhibit.is_none() {
                match kde_inhibit() {
                    Ok(pair) => self.inhibit = Some(pair),
                    Err(e) => eprintln!("t2-truetone: could not inhibit KDE Night Light: {e:#}"),
                }
            }
        } else if let Some((conn, cookie)) = self.inhibit.take() {
            if let Err(e) = kde_uninhibit(&conn, cookie) {
                eprintln!("t2-truetone: could not uninhibit KDE Night Light: {e:#}");
            }
        }
    }
}

impl Drop for KwinNightLight {
    fn drop(&mut self) {
        self.sync(false);
    }
}

fn kde_inhibit() -> Result<(Connection, u32)> {
    let conn = Connection::session()?;
    let proxy: Proxy<'_> = zbus::blocking::proxy::Builder::new(&conn)
        .destination("org.kde.KWin")?
        .path("/org/kde/KWin/NightLight")?
        .interface("org.kde.KWin.NightLight")?
        .cache_properties(CacheProperties::No)
        .build()?;
    let cookie: u32 = proxy.call("inhibit", &())?;
    Ok((conn, cookie))
}

fn kde_uninhibit(conn: &Connection, cookie: u32) -> Result<()> {
    let proxy: Proxy<'_> = zbus::blocking::proxy::Builder::new(conn)
        .destination("org.kde.KWin")?
        .path("/org/kde/KWin/NightLight")?
        .interface("org.kde.KWin.NightLight")?
        .cache_properties(CacheProperties::No)
        .build()?;
    proxy.call_method("uninhibit", &(cookie,))?;
    Ok(())
}

fn bus_has_owner(conn: &Connection, name: &str) -> bool {
    let Ok(proxy) = Proxy::new(conn, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus") else {
        return false;
    };
    proxy.call::<_, _, bool>("NameHasOwner", &(name,)).unwrap_or(false)
}

/// Ask KWin to load `t2truetone_kwin` on demand if it isn't registered yet
/// (for instance, right after installation in an already-running session).
fn ensure_plugin_loaded(conn: &Connection) -> Result<()> {
    if bus_has_owner(conn, SERVICE) {
        return Ok(());
    }
    let plugins: Proxy<'_> = zbus::blocking::proxy::Builder::new(conn)
        .destination("org.kde.KWin")?
        .path("/Plugins")?
        .interface("org.kde.KWin.Plugins")?
        .cache_properties(CacheProperties::No)
        .build()
        .context("connecting to org.kde.KWin /Plugins")?;

    let loaded: bool = plugins
        .call("LoadPlugin", &(PLUGIN_NAME,))
        .context("asking KWin to load t2truetone_kwin plugin")?;

    if !loaded && !bus_has_owner(conn, SERVICE) {
        return Err(anyhow!(
            "KWin plugin '{PLUGIN_NAME}' could not be loaded (if KWin was recently updated, run sudo /usr/local/libexec/t2-truetone-kwin-rebuild)"
        ));
    }
    Ok(())
}
