# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 André Eikmeyer <andre.eikmeyer@kait2en.org>
# Copyright (C) 2026 T2 TrueTone KDE Contributors

CARGO ?= cargo
CMAKE ?= cmake
INSTALL ?= install
GTK_UPDATE_ICON_CACHE ?= gtk-update-icon-cache

APP_ID := org.t2truetone.gtk
BIN_NAME := t2-truetone
CLI_NAME := t2truetone
BUILD_DIR := $(or $(CARGO_TARGET_DIR),target)/release
BIN_SRC := $(BUILD_DIR)/$(BIN_NAME)
CLI_SRC := $(BUILD_DIR)/$(CLI_NAME)
DESKTOP_SRC := $(APP_ID).desktop
ICON_SRC := assets/icons/hicolor/scalable/apps/$(APP_ID).svg
UNIT_SRC := systemd/t2-truetone.service
KWIN_PATH_SRC := systemd/t2-truetone-kwin-rebuild.path
KWIN_SVC_SRC := systemd/t2-truetone-kwin-rebuild.service
KWIN_REBUILD_SRC := scripts/t2-truetone-kwin-rebuild
UDEV_SRC := udev/70-t2-truetone.rules
EXTENSION_UUID := kait2en-autobrightness@kait2en
EXTENSION_SRC := integration/gnome-shell/$(EXTENSION_UUID)

PREFIX ?= /usr/local
BIN_DIR := $(PREFIX)/bin
LIBEXEC_DIR := $(PREFIX)/libexec
KWIN_SRC_DIR := $(PREFIX)/src/t2-truetone-kwin
APPS_DIR := $(PREFIX)/share/applications
ICONS_DIR := $(PREFIX)/share/icons/hicolor/scalable/apps
ICON_THEME_DIR := $(PREFIX)/share/icons/hicolor
USER_UNIT_DIR := $(PREFIX)/lib/systemd/user
SYS_UNIT_DIR := $(PREFIX)/lib/systemd/system
UDEV_DIR := $(PREFIX)/lib/udev/rules.d
EXTENSION_DIR := $(PREFIX)/share/gnome-shell/extensions/$(EXTENSION_UUID)

KWIN_BUILD_DIR := $(if $(CARGO_TARGET_DIR),$(CARGO_TARGET_DIR)/t2-truetone-kwin,kwin-plugin/build)

.PHONY: build build-rust build-kwin check-build install install-kwin uninstall clean

build: build-rust

build-rust:
	$(CARGO) build --release --locked

build-kwin:
	@if [ -f /usr/include/kwin/config-kwin.h ]; then \
		$(CMAKE) -S kwin-plugin -B $(KWIN_BUILD_DIR) -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX=/usr && \
		$(CMAKE) --build $(KWIN_BUILD_DIR); \
	else \
		echo "note: kwin-devel not installed; skipping KWin plugin build"; \
	fi

check-build:
	@test -x "$(BIN_SRC)" || { echo "error: $(BIN_SRC) is missing; run 'make build' as your normal user first" >&2; exit 1; }
	@test -x "$(CLI_SRC)" || { echo "error: $(CLI_SRC) is missing; run 'make build' as your normal user first" >&2; exit 1; }

install: check-build
	$(INSTALL) -d -o root -g root -m 0755 $(BIN_DIR) $(APPS_DIR) $(ICONS_DIR) $(ICON_THEME_DIR) $(USER_UNIT_DIR) $(UDEV_DIR)
	$(INSTALL) -o root -g root -m 0755 $(BIN_SRC) $(BIN_DIR)/$(BIN_NAME)
	$(INSTALL) -o root -g root -m 0755 $(CLI_SRC) $(BIN_DIR)/$(CLI_NAME)
	$(INSTALL) -o root -g root -m 0644 $(DESKTOP_SRC) $(APPS_DIR)/$(APP_ID).desktop
	$(INSTALL) -o root -g root -m 0644 $(ICON_SRC) $(ICONS_DIR)/$(APP_ID).svg
	$(INSTALL) -o root -g root -m 0644 $(UNIT_SRC) $(USER_UNIT_DIR)/t2-truetone.service
	$(INSTALL) -o root -g root -m 0644 $(UDEV_SRC) $(UDEV_DIR)/70-t2-truetone.rules
	@if command -v gnome-shell >/dev/null 2>&1; then \
		$(INSTALL) -d -o root -g root -m 0755 $(EXTENSION_DIR) && \
		$(INSTALL) -o root -g root -m 0644 $(EXTENSION_SRC)/extension.js $(EXTENSION_SRC)/metadata.json $(EXTENSION_DIR)/; \
	fi
	@if [ -f /usr/include/kwin/config-kwin.h ] || command -v kwin_wayland >/dev/null 2>&1; then \
		$(MAKE) install-kwin; \
	fi
	udevadm control --reload
	udevadm trigger --action=change --subsystem-match=hidraw
	-if command -v $(GTK_UPDATE_ICON_CACHE) >/dev/null 2>&1; then \
		$(GTK_UPDATE_ICON_CACHE) --force --ignore-theme-index $(ICON_THEME_DIR); \
	fi

install-kwin:
	$(INSTALL) -d -o root -g root -m 0755 $(LIBEXEC_DIR) $(KWIN_SRC_DIR) $(SYS_UNIT_DIR)
	$(INSTALL) -o root -g root -m 0755 $(KWIN_REBUILD_SRC) $(LIBEXEC_DIR)/t2-truetone-kwin-rebuild
	$(INSTALL) -o root -g root -m 0644 kwin-plugin/CMakeLists.txt kwin-plugin/metadata.json kwin-plugin/truetoneplugin.h kwin-plugin/truetoneplugin.cpp $(KWIN_SRC_DIR)/
	$(INSTALL) -o root -g root -m 0644 $(KWIN_PATH_SRC) $(SYS_UNIT_DIR)/t2-truetone-kwin-rebuild.path
	$(INSTALL) -o root -g root -m 0644 $(KWIN_SVC_SRC) $(SYS_UNIT_DIR)/t2-truetone-kwin-rebuild.service
	$(LIBEXEC_DIR)/t2-truetone-kwin-rebuild --force
	systemctl daemon-reload
	systemctl enable --now t2-truetone-kwin-rebuild.path
	systemctl enable t2-truetone-kwin-rebuild.service

uninstall:
	-systemctl disable --now t2-truetone-kwin-rebuild.path 2>/dev/null
	-systemctl disable t2-truetone-kwin-rebuild.service 2>/dev/null
	rm -f $(BIN_DIR)/$(BIN_NAME)
	rm -f $(BIN_DIR)/$(CLI_NAME)
	rm -f $(APPS_DIR)/$(APP_ID).desktop
	rm -f $(ICONS_DIR)/$(APP_ID).svg
	rm -f $(USER_UNIT_DIR)/t2-truetone.service
	rm -f $(SYS_UNIT_DIR)/t2-truetone-kwin-rebuild.path
	rm -f $(SYS_UNIT_DIR)/t2-truetone-kwin-rebuild.service
	rm -f $(LIBEXEC_DIR)/t2-truetone-kwin-rebuild
	rm -rf $(KWIN_SRC_DIR)
	rm -rf /var/lib/t2-truetone
	rm -f /usr/lib64/qt6/plugins/kwin/plugins/t2truetone_kwin.so /usr/lib/qt6/plugins/kwin/plugins/t2truetone_kwin.so /usr/lib/x86_64-linux-gnu/qt6/plugins/kwin/plugins/t2truetone_kwin.so
	rm -f $(UDEV_DIR)/70-t2-truetone.rules
	rm -rf $(EXTENSION_DIR)
	-systemctl daemon-reload
	-udevadm control --reload
	@if [ -d "$(ICON_THEME_DIR)" ] && command -v $(GTK_UPDATE_ICON_CACHE) >/dev/null 2>&1; then \
		$(GTK_UPDATE_ICON_CACHE) --force --ignore-theme-index $(ICON_THEME_DIR); \
	fi

clean:
	$(CARGO) clean
	rm -rf $(KWIN_BUILD_DIR)
