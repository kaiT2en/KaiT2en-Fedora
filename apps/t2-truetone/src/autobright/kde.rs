// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Julian A. <jul.alx@outlook.com>
//! Built-in panel backlight control and manual-change detection on KDE Plasma 6
//! via PowerDevil's `org.kde.ScreenBrightness` D-Bus interface.
//!
//! PowerDevil updates Plasma's brightness slider automatically when we write
//! through `SetBrightnessWithContext`, suppresses the OSD with flag `1`, and
//! tags every `BrightnessChanged` signal with `source_client_context` so we
//! can distinguish user adjustments from our own ramps and idle dimming.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::mpsc::Sender;
use std::thread;

use anyhow::{Context, Result, anyhow};
use zbus::blocking::{Connection, Proxy};
use zbus::proxy::CacheProperties;

use super::curve::Curve;
use super::{Panel, log, unsupported};

const SERVICE: &str = "org.kde.ScreenBrightness";
const MANAGER_PATH: &str = "/org/kde/ScreenBrightness";
const MANAGER_IFACE: &str = "org.kde.ScreenBrightness";
const DISPLAY_IFACE: &str = "org.kde.ScreenBrightness.Display";

/// PowerDevil `SuppressIndicator` flag: update brightness silently without OSD.
const FLAG_SUPPRESS_INDICATOR: u32 = 1;
const CLIENT_CONTEXT: &str = "t2-truetone";

#[derive(Clone, Debug)]
pub struct KdeBacklight {
    pub dbus_name: String,
    pub label: String,
    pub min: i32,
    pub max: i32,
}

struct KdePanel {
    connection: Connection,
    backlight: KdeBacklight,
}

pub fn open(product: &str, curve: &Curve) -> Result<Option<Box<dyn Panel>>> {
    let connection = Connection::session().context("connecting to the session bus")?;
    let Some(backlight) = find_internal(&connection)? else {
        unsupported("PowerDevil reports no built-in backlight");
        return Ok(None);
    };
    log(&format!(
        "{product}, KDE {} ({}) range {}..{}, curve {curve:?}",
        backlight.dbus_name, backlight.label, backlight.min, backlight.max
    ));
    Ok(Some(Box::new(KdePanel { connection, backlight })))
}

impl Panel for KdePanel {
    fn linear(&self) -> Result<f32> {
        read_linear(&self.connection, &self.backlight)
    }

    fn min_linear(&self) -> f32 {
        self.backlight.min as f32 / self.backlight.max as f32
    }

    fn raw(&self, linear: f32) -> i32 {
        ((linear * self.backlight.max as f32).round() as i32).clamp(self.backlight.min, self.backlight.max)
    }

    fn show(&mut self, linear: f32) -> Result<()> {
        let value = self.raw(linear);
        if set_raw(&self.connection, &self.backlight, value).is_ok() {
            return Ok(());
        }
        self.backlight = refresh(&self.connection)?;
        set_raw(&self.connection, &self.backlight, value)
    }

    fn watch(&self, sender: Sender<()>) {
        watch(self.backlight.dbus_name.clone(), sender);
    }

    fn take_over(&self, state: &Path) -> Result<()> {
        take_over_autobrightness(&state.join("kde-autobrightness"));
        Ok(())
    }

    fn restore(&self, state: &Path) {
        restore_autobrightness(&state.join("kde-autobrightness"));
    }
}

fn manager_proxy(conn: &Connection) -> Result<Proxy<'_>> {
    Ok(zbus::blocking::proxy::Builder::new(conn)
        .destination(SERVICE)?
        .path(MANAGER_PATH)?
        .interface(MANAGER_IFACE)?
        .cache_properties(CacheProperties::No)
        .build()?)
}

fn display_proxy<'a>(conn: &'a Connection, dbus_name: &str) -> Result<Proxy<'a>> {
    let path = format!("{MANAGER_PATH}/{dbus_name}");
    Ok(zbus::blocking::proxy::Builder::new(conn)
        .destination(SERVICE)?
        .path(path)?
        .interface(DISPLAY_IFACE)?
        .cache_properties(CacheProperties::No)
        .build()?)
}

/// Find the built-in internal panel managed by PowerDevil.
pub fn find_internal(conn: &Connection) -> Result<Option<KdeBacklight>> {
    let names: Vec<String> = manager_proxy(conn)?
        .get_property("DisplaysDBusNames")
        .context("reading PowerDevil DisplaysDBusNames")?;

    for name in names {
        let Ok(proxy) = display_proxy(conn, &name) else { continue };
        let is_internal: bool = proxy.get_property("IsInternal").unwrap_or(false);
        if !is_internal {
            continue;
        }
        let max: i32 = proxy.get_property("MaxBrightness").context("reading MaxBrightness")?;
        if max <= 0 {
            continue;
        }
        let label: String = proxy.get_property("Label").unwrap_or_else(|_| name.clone());
        // Keep a ~1% floor so automatic dimming never turns the panel off completely.
        let min = ((max as f32 * 0.01).round() as i32).max(1);
        return Ok(Some(KdeBacklight { dbus_name: name, label, min, max }));
    }
    Ok(None)
}

pub fn read_linear(conn: &Connection, bl: &KdeBacklight) -> Result<f32> {
    let val: i32 = display_proxy(conn, &bl.dbus_name)?
        .get_property("Brightness")
        .context("reading PowerDevil Brightness")?;
    Ok((val as f32 / bl.max as f32).clamp(0.0, 1.0))
}

pub fn set_raw(conn: &Connection, bl: &KdeBacklight, value: i32) -> Result<()> {
    let clamped = value.clamp(bl.min, bl.max);
    display_proxy(conn, &bl.dbus_name)?
        .call_method("SetBrightnessWithContext", &(clamped, FLAG_SUPPRESS_INDICATOR, CLIENT_CONTEXT))
        .context("PowerDevil SetBrightnessWithContext")?;
    Ok(())
}

/// Watch `BrightnessChanged` on `org.kde.ScreenBrightness` and notify `sender`
/// whenever the internal display is adjusted by the user (ignoring our own
/// writes and PowerDevil's idle dimming).
pub fn watch(display_name: String, sender: Sender<()>) {
    thread::spawn(move || {
        if let Err(error) = run_watch(&display_name, &sender) {
            super::log(&format!("PowerDevil brightness watch stopped: {error:#}"));
        }
    });
}

fn is_external_manual_change(source_context: &str) -> bool {
    if source_context == CLIENT_CONTEXT {
        return false;
    }
    if source_context.starts_with("DimDisplay") || source_context == "AutoBrightness" {
        return false;
    }
    true
}

fn run_watch(display_name: &str, sender: &Sender<()>) -> Result<()> {
    let conn = Connection::session().context("connecting to session bus for PowerDevil watch")?;
    let proxy = manager_proxy(&conn)?;
    let signals = proxy.receive_signal("BrightnessChanged").context("subscribing to BrightnessChanged")?;
    for msg in signals {
        let Ok((name, _brightness, _client_name, source_context)): Result<(String, i32, String, String), _> =
            msg.body().deserialize()
        else {
            continue;
        };
        if name != display_name {
            continue;
        }
        if !is_external_manual_change(&source_context) {
            continue;
        }
        if sender.send(()).is_err() {
            break;
        }
    }
    Ok(())
}

/// Helper to refresh the internal backlight descriptor if PowerDevil restarted.
pub fn refresh(conn: &Connection) -> Result<KdeBacklight> {
    find_internal(conn)?.ok_or_else(|| anyhow!("the built-in PowerDevil backlight is gone"))
}

/// Strip ANSI CSI color escape sequences from `kscreen-doctor -o` output.
fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for next in chars.by_ref() {
                if ('@'..='~').contains(&next) {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Parse `kscreen-doctor -o` to find the built-in `eDP` output name and whether
/// KWin's own automatic brightness is currently enabled (`Some(true)`),
/// disabled (`Some(false)`), or unsupported (`None`).
fn parse_kscreen_autobrightness(raw_output: &str) -> Option<(String, Option<bool>)> {
    let clean = strip_ansi(raw_output);
    let mut current_output: Option<String> = None;
    let mut builtin: Option<(String, Option<bool>)> = None;

    for line in clean.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Output:") {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            let name = parts.get(1).map(|s| (*s).to_string());
            current_output = name.filter(|n| n.starts_with("eDP") || n.starts_with("LVDS"));
            if let Some(ref name) = current_output {
                builtin = Some((name.clone(), None));
            }
            continue;
        }
        if let (Some(name), Some(rest)) = (&current_output, trimmed.strip_prefix("Automatic brightness:")) {
            let lower = rest.trim().to_ascii_lowercase();
            let state = if lower.contains("unsupported") {
                None
            } else if lower.contains("enabled") {
                Some(true)
            } else if lower.contains("disabled") {
                Some(false)
            } else {
                None
            };
            builtin = Some((name.clone(), state));
        }
    }
    builtin
}

fn set_kscreen_autobrightness(output_name: &str, enabled: bool) -> Result<()> {
    let arg = format!("output.{output_name}.autoBrightness.{}", if enabled { "enable" } else { "disable" });
    let status = Command::new("kscreen-doctor")
        .arg(&arg)
        .status()
        .context("running kscreen-doctor")?;
    if !status.success() {
        return Err(anyhow!("kscreen-doctor {arg} exited with {status}"));
    }
    Ok(())
}

/// Save KWin's built-in automatic brightness setting once and disable it so it
/// does not compete with T2 TrueTone's macOS brightness curve.
pub fn take_over_autobrightness(saved: &Path) {
    let Ok(out) = Command::new("kscreen-doctor").arg("-o").output() else {
        return;
    };
    if !out.status.success() {
        return;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let Some((output_name, Some(currently_enabled))) = parse_kscreen_autobrightness(&text) else {
        return;
    };
    if !saved.exists() {
        let content = format!("output={output_name}\nenabled={currently_enabled}\n");
        if let Err(e) = fs::write(saved, content) {
            super::log(&format!("could not save {}: {e}, leaving KDE auto-brightness alone", saved.display()));
            return;
        }
    }
    if currently_enabled {
        match set_kscreen_autobrightness(&output_name, false) {
            Ok(()) => super::log(&format!("disabled KDE built-in automatic brightness on {output_name}")),
            Err(e) => super::log(&format!("could not disable KDE built-in automatic brightness: {e:#}")),
        }
    }
}

/// Restore KWin's built-in automatic brightness setting when T2 TrueTone stops.
pub fn restore_autobrightness(saved: &Path) {
    let Ok(text) = fs::read_to_string(saved) else {
        return;
    };
    let mut output_name: Option<&str> = None;
    let mut was_enabled: Option<bool> = None;
    for line in text.lines() {
        if let Some((k, v)) = line.split_once('=') {
            match k.trim() {
                "output" => output_name = Some(v.trim()),
                "enabled" => was_enabled = Some(v.trim() == "true"),
                _ => {}
            }
        }
    }
    if let (Some(name), Some(enabled)) = (output_name, was_enabled) {
        if enabled {
            if let Err(e) = set_kscreen_autobrightness(name, true) {
                super::log(&format!("could not restore KDE built-in automatic brightness: {e:#}"));
                return;
            }
        }
    }
    let _ = fs::remove_file(saved);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_own_and_idle_dim_contexts() {
        assert!(!is_external_manual_change("t2-truetone"));
        assert!(!is_external_manual_change("DimDisplay"));
        assert!(!is_external_manual_change("DimDisplay_idle"));
        assert!(!is_external_manual_change("AutoBrightness"));
        assert!(is_external_manual_change(""));
        assert!(is_external_manual_change("BrightnessControl"));
        assert!(is_external_manual_change("org.kde.plasma.brightness"));
    }

    #[test]
    fn parses_kscreen_autobrightness_with_ansi() {
        let sample = "\x1b[01;32mOutput: \x1b[0;0m1 eDP-1 abc-123\n\t\x1b[01;33menabled\x1b[0;0m\n\tAutomatic brightness: supported, enabled\nOutput: 2 DP-1 def-456\n\tAutomatic brightness: unsupported\n";
        assert_eq!(parse_kscreen_autobrightness(sample), Some(("eDP-1".into(), Some(true))));

        let disabled = "Output: 1 eDP-1 abc-123\n\tAutomatic brightness: supported, disabled\n";
        assert_eq!(parse_kscreen_autobrightness(disabled), Some(("eDP-1".into(), Some(false))));

        let unsupported = "Output: 1 eDP-1 abc-123\n\tAutomatic brightness: unsupported\n";
        assert_eq!(parse_kscreen_autobrightness(unsupported), Some(("eDP-1".into(), None)));
    }
}
