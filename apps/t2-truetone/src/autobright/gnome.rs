// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 André Eikmeyer <andre.eikmeyer@kait2en.org>
// Copyright (C) 2026 Julian A. <jul.alx@outlook.com>
//! GNOME automatic brightness backend: writes through mutter, reads back from
//! sysfs, keeps GNOME's own automatics out of the way, and restores the user's
//! settings when the service stops.
//!
//! The previous values are written to disk before anything is changed, and
//! only if no saved copy exists yet, so a crash and restart doesn't overwrite
//! the user's original settings with the service's own.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;

use anyhow::{Context, Result, anyhow, bail};
use zbus::blocking::Connection;

use super::backlight::{self, Backlight};
use super::curve::Curve;
use super::{EXTENSION, Panel, log, shell, unsupported};

const SCHEMA: &str = "org.gnome.settings-daemon.plugins.power";
/// Ambient light handling in gsd-power, and idle dimming, which would write
/// its own value back on wake.
const KEYS: [&str; 2] = ["ambient-enabled", "idle-dim"];

struct GnomePanel {
    connection: Connection,
    backlight: Backlight,
    actual: PathBuf,
}

impl GnomePanel {
    fn find(connection: Connection, backlight: Backlight) -> Result<Self> {
        let read = |path: &Path| fs::read_to_string(path).ok()?.trim().parse::<i32>().ok();
        let device = fs::read_dir("/sys/class/backlight")
            .context("reading /sys/class/backlight")?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .find(|device| read(&device.join("max_brightness")) == Some(backlight.max))
            .ok_or_else(|| anyhow!("no backlight device with max {}", backlight.max))?;
        Ok(GnomePanel { connection, backlight, actual: device.join("actual_brightness") })
    }
}

pub fn open(product: &str, curve: &Curve) -> Result<Option<Box<dyn Panel>>> {
    let connection = Connection::session().context("connecting to the session bus")?;
    let Some(backlight) = backlight::read(&connection)? else {
        unsupported("mutter reports no built-in backlight");
        return Ok(None);
    };
    let panel = match GnomePanel::find(connection, backlight) {
        Ok(panel) => panel,
        Err(error) => {
            unsupported(&format!("{error:#}"));
            return Ok(None);
        }
    };
    log(&format!(
        "{product}, {} range {}..{}, curve {curve:?}",
        panel.backlight.connector, panel.backlight.min, panel.backlight.max
    ));
    Ok(Some(Box::new(panel)))
}

impl Panel for GnomePanel {
    fn linear(&self) -> Result<f32> {
        let text = fs::read_to_string(&self.actual).with_context(|| format!("reading {}", self.actual.display()))?;
        Ok(text.trim().parse::<f32>()? / self.backlight.max as f32)
    }

    fn min_linear(&self) -> f32 {
        self.backlight.min as f32 / self.backlight.max as f32
    }

    fn raw(&self, linear: f32) -> i32 {
        ((linear * self.backlight.max as f32).round() as i32).clamp(self.backlight.min, self.backlight.max)
    }

    /// mutter hands out a new serial when the monitor setup changes, so a
    /// refused write is retried once with fresh data.
    fn show(&mut self, linear: f32) -> Result<()> {
        let value = self.raw(linear);
        if backlight::set(&self.connection, &self.backlight, value).is_ok() {
            return Ok(());
        }
        self.backlight =
            backlight::read(&self.connection)?.ok_or_else(|| anyhow!("the built-in backlight is gone"))?;
        backlight::set(&self.connection, &self.backlight, value)
    }

    fn watch(&self, sender: Sender<()>) {
        shell::watch(sender);
    }

    fn take_over(&self, state: &Path) -> Result<()> {
        let saved = state.join("gnome-settings");
        take_over(&saved)?;
        if let Err(error) = enable_extension(EXTENSION) {
            log(&format!("enabling the shell extension failed: {error:#}"));
        }
        if let Err(error) = shell::disable_auto_target(&self.connection) {
            if let Err(restore_err) = restore(&saved) {
                log(&format!("restoring GNOME settings failed: {restore_err:#}"));
            }
            return Err(error);
        }
        Ok(())
    }

    fn restore(&self, state: &Path) {
        if let Err(error) = restore(&state.join("gnome-settings")) {
            log(&format!("restoring GNOME settings failed: {error:#}"));
        }
    }
}

fn gsettings(args: &[&str]) -> Result<String> {
    let output = Command::new("gsettings").args(args).output().context("running gsettings")?;
    if !output.status.success() {
        bail!("gsettings {} failed: {}", args.join(" "), String::from_utf8_lossy(&output.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

pub fn take_over(saved: &Path) -> Result<()> {
    if !saved.exists() {
        let mut text = String::new();
        for key in KEYS {
            text.push_str(&format!("{key}={}\n", gsettings(&["get", SCHEMA, key])?));
        }
        fs::write(saved, text).with_context(|| format!("writing {}", saved.display()))?;
    }
    for key in KEYS {
        gsettings(&["set", SCHEMA, key, "false"])?;
    }
    Ok(())
}

/// The extension keeps the shell's slider on the brightness the service sets.
/// It is turned on for every user the service runs for, unless the user
/// switched it off, which puts it on the disabled list.
pub fn enable_extension(uuid: &str) -> Result<()> {
    let quoted = format!("'{uuid}'");
    if gsettings(&["get", "org.gnome.shell", "disabled-extensions"])?.contains(&quoted) {
        return Ok(());
    }
    let enabled = gsettings(&["get", "org.gnome.shell", "enabled-extensions"])?;
    if enabled.contains(&quoted) {
        return Ok(());
    }
    let list = match enabled.trim_start_matches("@as ").trim_end_matches(']').trim() {
        "[" => format!("[{quoted}]"),
        start => format!("{start}, {quoted}]"),
    };
    gsettings(&["set", "org.gnome.shell", "enabled-extensions", &list])?;
    Ok(())
}

pub fn restore(saved: &Path) -> Result<()> {
    let Ok(text) = fs::read_to_string(saved) else {
        return Ok(());
    };
    for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
        if KEYS.contains(&key) {
            gsettings(&["set", SCHEMA, key, value])?;
        }
    }
    fs::remove_file(saved).with_context(|| format!("removing {}", saved.display()))
}
