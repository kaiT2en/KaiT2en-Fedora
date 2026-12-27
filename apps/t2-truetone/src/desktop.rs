// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Julian A. <jul.alx@outlook.com>
//! Desktop environment detection and backend traits for display white point
//! and Night Light handoff.

use std::time::{Duration, Instant};

use anyhow::Result;

pub const TICK: Duration = Duration::from_millis(100);
pub const GAIN_EPS: f64 = 2e-4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desktop {
    Gnome,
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

pub fn detect() -> Desktop {
    Desktop::Gnome
}

impl Desktop {
    pub fn open_output(self) -> Result<Box<dyn DisplayOutput>> {
        match self {
            Desktop::Gnome => Ok(Box::new(crate::mutter::MutterOutput::open()?)),
        }
    }

    pub fn night_light(self) -> Box<dyn NightLight> {
        match self {
            Desktop::Gnome => Box::new(crate::gnome::GnomeNightLight),
        }
    }

    pub fn banner(self) -> &'static str {
        match self {
            Desktop::Gnome => "GNOME Night Light and auto brightness are turned off while T2 TrueTone is active",
        }
    }
}
