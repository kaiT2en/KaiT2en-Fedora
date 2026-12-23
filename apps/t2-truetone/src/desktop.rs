// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 T2 TrueTone KDE Contributors
//! Desktop environment detection and Night Light handoff for GNOME and KDE Plasma.

use zbus::blocking::{Connection, Proxy};
use zbus::proxy::CacheProperties;

use crate::gnome;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desktop {
    Kde,
    Gnome,
}

fn env_hint() -> Option<Desktop> {
    for var in ["XDG_CURRENT_DESKTOP", "XDG_SESSION_DESKTOP", "DESKTOP_SESSION"] {
        let Ok(val) = std::env::var(var) else { continue };
        let lower = val.to_ascii_lowercase();
        if lower.contains("kde") || lower.contains("plasma") {
            return Some(Desktop::Kde);
        }
        if lower.contains("gnome") {
            return Some(Desktop::Gnome);
        }
    }
    None
}

fn bus_has_name(conn: &Connection, name: &str) -> bool {
    let Ok(proxy) = Proxy::new(conn, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus") else {
        return false;
    };
    proxy.call::<_, _, bool>("NameHasOwner", &(name,)).unwrap_or(false)
}

/// Detect whether the active session is KDE Plasma (KWin) or GNOME (Mutter).
pub fn detect() -> Desktop {
    if let Some(d) = env_hint() {
        return d;
    }
    if let Ok(conn) = Connection::session() {
        if bus_has_name(&conn, "org.kde.KWin") {
            return Desktop::Kde;
        }
        if bus_has_name(&conn, "org.gnome.Mutter.DisplayConfig") {
            return Desktop::Gnome;
        }
    }
    Desktop::Gnome
}

/// Keeps the desktop environment's built-in Night Light out of the way while
/// T2 TrueTone controls the display white point, and restores it cleanly.
pub struct NightLight {
    desktop: Desktop,
    /// On KDE, KWin ties the inhibition cookie to the lifetime of the D-Bus
    /// connection, so holding the connection here ensures an automatic release
    /// even if the daemon crashes.
    kde_inhibit: Option<(Connection, u32)>,
}

impl NightLight {
    pub fn new(desktop: Desktop) -> Self {
        NightLight { desktop, kde_inhibit: None }
    }

    pub fn sync(&mut self, take_over: bool) {
        match self.desktop {
            Desktop::Gnome => {
                if take_over {
                    gnome::take_over(gnome::NIGHT_LIGHT);
                } else {
                    gnome::give_back(gnome::NIGHT_LIGHT);
                }
            }
            Desktop::Kde => {
                if take_over {
                    if self.kde_inhibit.is_none() {
                        match kde_inhibit() {
                            Ok(pair) => self.kde_inhibit = Some(pair),
                            Err(e) => eprintln!("t2-truetone: could not inhibit KDE Night Light: {e:#}"),
                        }
                    }
                } else if let Some((conn, cookie)) = self.kde_inhibit.take() {
                    if let Err(e) = kde_uninhibit(&conn, cookie) {
                        eprintln!("t2-truetone: could not uninhibit KDE Night Light: {e:#}");
                    }
                }
            }
        }
    }
}

impl Drop for NightLight {
    fn drop(&mut self) {
        if self.desktop == Desktop::Kde {
            self.sync(false);
        }
    }
}

fn kde_inhibit() -> anyhow::Result<(Connection, u32)> {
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

fn kde_uninhibit(conn: &Connection, cookie: u32) -> anyhow::Result<()> {
    let proxy: Proxy<'_> = zbus::blocking::proxy::Builder::new(conn)
        .destination("org.kde.KWin")?
        .path("/org/kde/KWin/NightLight")?
        .interface("org.kde.KWin.NightLight")?
        .cache_properties(CacheProperties::No)
        .build()?;
    proxy.call_method("uninhibit", &(cookie,))?;
    Ok(())
}
