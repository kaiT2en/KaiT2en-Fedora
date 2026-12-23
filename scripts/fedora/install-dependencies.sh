#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 André Eikmeyer <andre.eikmeyer@kait2en.org>

source "$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)/lib.sh"

require_root
require_repo_root
require_fedora
require_command dnf

KVER="$(kernel_release)"

if [[ "$KVER" == *.fc*.x86_64 ]]; then
	# kernel-devel-matched requires the kernel-devel of the same version as
	# kernel-core, so every later kernel update pulls its kernel-devel in for
	# the DKMS and patched module builds of the kernel-install hooks.
	development_package=("kernel-devel-$KVER" "kernel-devel-matched-$KVER")
else
	build_link="/lib/modules/$KVER/build"
	[[ -f "$build_link/Makefile" ]] ||
		fail "custom kernel build tree is unavailable at $build_link"
	build_tree=$(readlink -f "$build_link")
	info "using custom kernel build tree $build_tree"
	development_package=()
fi

info "installing Fedora build and runtime dependencies for $KVER"
packages=(
	plymouth-plugin-script \
	acpica-tools \
	alsa-ucm \
	dkms \
	gcc \
	gcc-c++ \
	make \
	python3 \
	python3-gobject \
	pkgconf-pkg-config \
	"${development_package[@]}" \
	kernel-headers \
	elfutils-libelf-devel \
	dracut \
	grubby \
	polkit \
	cargo \
	rust \
	nodejs-npm \
	gtk4-devel \
	libadwaita-devel \
	glib2-devel \
	libinput-devel \
	libplist-devel \
	systemd-devel \
	fprintd \
	fprintd-pam \
	libfprint \
	checkpolicy \
	policycoreutils-python-utils
)

# T2 AirShare adds "Send with T2 AirShare" to the Nautilus context menu through a
# nautilus-python extension, which only matters where Nautilus is installed.
rpm -q nautilus >/dev/null 2>&1 && packages+=(nautilus-python)

# T2 TrueTone builds a native KWin color-pipeline plugin on KDE Plasma (and
# automatically rebuilds it across KWin updates via a systemd path unit).
if has_ambient_light_sensor && { command -v kwin_wayland >/dev/null 2>&1 || rpm -q kwin >/dev/null 2>&1; }; then
	packages+=(
		cmake
		ninja-build
		extra-cmake-modules
		kwin-devel
		qt6-qtbase-devel
		qt6-qtbase-private-devel
		qt6-qtdeclarative-devel
		kf6-kconfig-devel
		kf6-kcoreaddons-devel
		kf6-kwindowsystem-devel
		wayland-devel
		libepoxy-devel
		libdrm-devel
		vulkan-loader-devel
		vulkan-headers
	)
fi

failed_packages=()
for package in "${packages[@]}"; do
	if ! dnf install -y "$package"; then
		warn "failed to install dependency $package; continuing"
		failed_packages+=("$package")
	fi
done

if (( ${#failed_packages[@]} > 0 )); then
	warn "dependency installation completed with errors in: ${failed_packages[*]}"
fi

info "dependencies installed"
