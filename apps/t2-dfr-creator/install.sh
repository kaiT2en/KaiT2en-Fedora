#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 mordu646 <dwaldecker@pm.me>
set -euo pipefail
APP_DIR=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
source "$APP_DIR/../../scripts/fedora/lib.sh"
require_root
require_fedora
require_command dnf install
dnf install -y gtk4 libadwaita python3-gobject python3-pillow potrace librsvg2-tools
install -d -m 0755 /usr/local/bin /usr/local/share/t2-dfr-creator/dfr_studio \
    /usr/local/share/applications /usr/local/share/icons/hicolor/scalable/apps
install -m 0644 "$APP_DIR"/dfr_studio/*.py /usr/local/share/t2-dfr-creator/dfr_studio/
install -m 0755 "$APP_DIR/t2-dfr-creator" /usr/local/bin/t2-dfr-creator
install -m 0644 "$APP_DIR/org.t2dfrcreator.gtk.desktop" /usr/local/share/applications/
install -m 0644 "$APP_DIR/org.t2dfrcreator.gtk.svg" /usr/local/share/icons/hicolor/scalable/apps/
gtk-update-icon-cache --force --ignore-theme-index /usr/local/share/icons/hicolor
update-desktop-database /usr/local/share/applications
info "t2-dfr-creator installed"
