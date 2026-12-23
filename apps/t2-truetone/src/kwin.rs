// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 T2 TrueTone KDE Contributors
//! KWin Wayland backend via the `t2truetone_kwin` plugin (`org.kait2en.KWin.TrueTone`).
//!
//! KWin applies `BackendOutput::setChannelFactors(QVector3D)` directly in linear
//! light inside its color pipeline, composing cleanly with ICC profiles and
//! affecting only the built-in internal panel.

use anyhow::{Context, Result, anyhow};
use zbus::blocking::{Connection, Proxy};
use zbus::proxy::CacheProperties;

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
