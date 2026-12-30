// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 André Eikmeyer <andre.eikmeyer@kait2en.org>
// Copyright (C) 2026 Julian A. <jul.alx@outlook.com>
//! T2 TrueTone: ambient white point adaptation, evening mode and automatic
//! brightness for the built-in panel of T2 MacBooks under GNOME and KDE Plasma.

pub mod als;
pub mod autobright;
pub mod config;
pub mod daemon;
pub mod desktop;
pub mod gamma;
pub mod gnome;
pub mod kwin;
pub mod model;
pub mod mutter;
pub mod night;
pub mod status;

pub const SERVICE: &str = "t2-truetone.service";
