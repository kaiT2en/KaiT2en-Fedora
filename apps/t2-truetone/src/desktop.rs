// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Julian A. <jul.alx@outlook.com>
//! Desktop environment detection and backend traits for display white point
//! and Night Light handoff.

use std::time::{Duration, Instant};

use anyhow::Result;
use zbus::blocking::{Connection, Proxy};

pub const TICK: Duration = Duration::from_millis(100);
pub const GAIN_EPS: f64 = 2e-4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desktop {
    Gnome,
    Kde,
}

/// Compositor backend that applies per-channel linear RGB gains to the
/// built-in panel and fades back to neutral on shutdown.
pub trait DisplayOutput {
    fn checked(&self) -> Instant;
    fn check(&mut self) -> Result<()>;
    fn apply(&mut self, gains: [f64; 3]) -> Result<()>;
    fn restore(&mut self);
}

/// Keeps the desktop environment's built-in Night Light out of the way while
/// T2 TrueTone controls the display white point, and restores it cleanly.
pub trait NightLight {
    fn sync(&mut self, take_over: bool);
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

impl Desktop {
    pub fn open_output(self) -> Result<Box<dyn DisplayOutput>> {
        match self {
            Desktop::Gnome => Ok(Box::new(crate::mutter::MutterOutput::open()?)),
            Desktop::Kde => Ok(Box::new(crate::kwin::KwinOutput::open()?)),
        }
    }

    pub fn night_light(self) -> Box<dyn NightLight> {
        match self {
            Desktop::Gnome => Box::new(crate::gnome::GnomeNightLight),
            Desktop::Kde => Box::new(crate::kwin::KwinNightLight::new()),
        }
    }

    pub fn banner(self) -> &'static str {
        match self {
            Desktop::Gnome => "GNOME Night Light and auto brightness are turned off while T2 TrueTone is active",
            Desktop::Kde => "KDE Night Light and built-in auto brightness are paused while T2 TrueTone is active",
        }
    }
}
