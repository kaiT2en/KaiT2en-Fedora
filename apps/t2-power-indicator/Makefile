# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 André Eikmeyer <andre.eikmeyer@kait2en.org>
NPM ?= npm
INSTALL ?= install
PREFIX ?= /usr/local
DESTDIR ?=

UUID := t2-power-indicator@kait2en
EXT_DIR := $(DESTDIR)$(PREFIX)/share/gnome-shell/extensions/$(UUID)
USER_DIR := $(HOME)/.local/share/gnome-shell/extensions/$(UUID)

.PHONY: all build install install-user uninstall uninstall-user clean
all: build

node_modules: package.json package-lock.json
	$(NPM) ci --no-fund --no-audit
	@touch $@

build: node_modules
	$(NPM) run build

dist/extension.js: build

install: dist/extension.js
	$(INSTALL) -d -m 0755 $(EXT_DIR)
	$(INSTALL) -m 0644 metadata.json dist/extension.js $(EXT_DIR)/

install-user: dist/extension.js
	$(INSTALL) -d -m 0755 $(USER_DIR)
	$(INSTALL) -m 0644 metadata.json dist/extension.js $(USER_DIR)/

uninstall:
	rm -rf $(EXT_DIR)

uninstall-user:
	rm -rf $(USER_DIR)

clean:
	rm -rf dist node_modules
