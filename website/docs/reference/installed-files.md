# Installed files

KAIT2EN keeps Fedora's vanilla kernel and installs T2 hardware support as a
separate layer. The changes we are doing to your system are documented here to
provide transparency to users and devs.

## Repo location and updater

The guided installer creates a clean git checkout of the `main` branch at:

```text
/usr/local/src/KaiT2en-Fedora
```

**Never change files in this directory manually unless you are told to.**

`kait2en-install` fast-forwards this checkout and runs
`scripts/fedora/install.sh`. It refuses to overwrite local changes or use a
checkout with an unexpected Git remote. Its persistent files are:

```text
/usr/local/bin/kait2en-install
/var/lib/kait2en-installer/state
~/.local/state/kait2en/install.log
```

Every installer step and app records the commit it was last installed from,
one file per step or app:

```text
/var/lib/kait2en-installer/applied/<step>
/var/lib/kait2en-installer/applied/app:<app>
```

The experimental KaiT2en Update app compares these records with GitHub. It
uses `scripts/fedora/update-map` from the checkout to tell which steps and
apps have to run again. See [Updating](../post-install/updating.md).

## Multicall commands

`install.sh` installs a helper script and links the short commands to it. The
command name selects the action, see [Multicall commands](../post-install/multicall-commands.md).

```text
/usr/local/bin/kait2en-multicall
/usr/local/bin/edit-grub          -> kait2en-multicall
/usr/local/bin/update-grub        -> kait2en-multicall
/usr/local/bin/boot-macos         -> kait2en-multicall
/usr/local/bin/update-modules     -> kait2en-multicall
/usr/local/bin/update-apps        -> kait2en-multicall
```

`boot-macos` writes the EFI `BootNext` variable and `update-modules` and
`update-apps` reset the checkout at `/usr/local/src/KaiT2en-Fedora`.

## Kernel modules

The installer copies each DKMS source package to `/usr/src/<name>-<version>/`,
registers it and builds it for the running Fedora kernel. DKMS keeps
its build state below `/var/lib/dkms/` and rebuilds the modules for later
kernel updates. `modinfo -n <module>` prints the installed kernel object path.

| DKMS source | Installed module | Purpose |
| --- | --- | --- |
| `apple-t2-bridge` | `apple-t2-bridge` | T2 Bridge Controller: DMA queues, mailbox and power management |
| `apple-t2-bridge` | `apple-t2-vhci-hcd` | Virtual USB host for internal T2 input devices |
| `apple-t2-bridge` | `snd-apple-t2` | Apple T2 audio driver |
| `apple-t2-bridge` | `t2-ave` | Apple T2 AVE HEVC encoder |
| `apple-t2-bridge` | `t2-sidecar` | Sidecar video encoder over the T2 NCM link |
| `t2smc` | `t2smc` | Fan, temperature, charge-limit, RTC and SMC power limit access through hwmon |
| `t2bdrm` | `t2bdrm` | Touch Bar DRM display device |
| `t2touchbar` | `t2hid`, `t2touchbar_bl`, `t2touchbar_kbd` | Internal HID quirks, Touch Bar backlight and keyboard mode |
| `hid_t2magicmouse` | `hid_t2magicmouse` | Internal trackpad support with the required Asahi patches |
| `t2_precision_trackpad` | `t2_precision_trackpad` | Force Touch trackpad driver with dynamic surface geometry and a separate Force Click event |
| `t2_trackpad_actuator` | `t2_trackpad_actuator` | T2 Force Touch actuator transport |
| `t2mfi_fastcharge` | `t2mfi_fastcharge` | Fast-charge control for Apple MFi devices |
| `t2gmux` | `t2gmux` | GMUX handling on dual-GPU Macs |
| `t2smp` | `t2smp` | Defers secondary CPU hotplug to avoid firmware-sensitive resume delays |
| `t2sbs` | `t2sbs` | Smart Battery driver that refreshes the full charge capacity and reports the charge relative to it, replaces `sbs` |
| `linux-apfs-rw` | `apfs` | Read-only access to the macOS APFS container, vendored from upstream |

The installer also writes
`/etc/kernel/install.d/39-kait2en-dkms-cleanup.install`. The hook removes stale
DKMS build state before a kernel installation is retried.

On the MacBookPro15,1, MacBookPro16,1, MacBookPro16,4, iMac20,1 and iMac20,2,
the installer also builds a patched AMDGPU module and installs it for the
running kernel at:

```text
/usr/lib/modules/<kernel>/updates/kait2en-gpu-runtime-pm/amdgpu.ko.xz
```

The corresponding modprobe configuration is installed as
`/usr/lib/modprobe.d/kait2en-gpu-runtime-pm.conf`.

Unlike the T2 modules above, this patched AMDGPU module is not built by DKMS.
Instead, the installer copies the build script and the patches to
`/usr/local/libexec/kait2en/gpu-runtime-pm/` and writes
`/etc/kernel/install.d/45-kait2en-gpu-runtime-pm.install`. When Fedora installs
a new kernel, the hook builds the module for it after `40-dkms.install` and
before `50-dracut.install`, and logs to `/var/log/kait2en-gpu-runtime-pm.log`.
A failed build never aborts the kernel update. When a kernel is removed, the
hook deletes its module. To rebuild for a specific kernel by hand:

```bash
sudo /usr/local/libexec/kait2en/gpu-runtime-pm/install-gpu-runtime-pm.sh install <kernel>
```

Running the installer again refreshes the copy with the current patches.

On every MacBook and iMac with an Intel GPU, the installer also builds patched
i915 and DRM display helper modules. They enable PSR on Apple panels and, on
dual GPU T2 MacBook Pros, restore the panel brightness after the panel powers on:

```text
/usr/lib/modules/<kernel>/updates/kait2en-i915/i915.ko.xz
/usr/lib/modules/<kernel>/updates/kait2en-i915/drm_display_helper.ko.xz
```

They are built the same way as the AMDGPU module. The build script and patches
live in `/usr/local/libexec/kait2en/i915/`, the hook is
`/etc/kernel/install.d/47-kait2en-i915.install` and logs to
`/var/log/kait2en-i915.log`. To rebuild for a specific kernel by hand:

```bash
sudo /usr/local/libexec/kait2en/i915/install-i915.sh install <kernel>
```

On T2 Macs with a Titan Ridge or Ice Lake Thunderbolt controller, the
installer builds a patched thunderbolt module. On Titan Ridge it turns the
idle controller off and back on through the same ACPI sequence as macOS,
which lets the package reach the deep idle states.

```text
/usr/lib/modules/<kernel>/updates/kait2en-thunderbolt/thunderbolt.ko.xz
```

The build script and patches live in `/usr/local/libexec/kait2en/thunderbolt/`,
the hook is `/etc/kernel/install.d/47-kait2en-thunderbolt.install` and logs to
`/var/log/kait2en-thunderbolt.log`. To rebuild for a specific kernel by hand:

```bash
sudo /usr/local/libexec/kait2en/thunderbolt/install-thunderbolt.sh install <kernel>
```

The patched AMDGPU, i915, thunderbolt and wireless modules are built from the Fedora kernel
source, which is downloaded once per kernel and kept unpacked at:

```text
/var/cache/kait2en/kernel-source/<kernel>/linux
```

`/etc/kernel/install.d/44-kait2en-kernel-source.install` prepares it for every
new kernel before the build hooks run, logs to
`/var/log/kait2en-kernel-source.log` and deletes it when the kernel is removed.
Its copy of the script lives in `/usr/local/libexec/kait2en/kernel-source/`.

On every Mac with Broadcom WLAN or Bluetooth, the installer also builds patched
brcmfmac and Broadcom Bluetooth modules and installs them for the running
kernel at:

```text
/usr/lib/modules/<kernel>/updates/kait2en-wireless/brcmfmac.ko.xz
/usr/lib/modules/<kernel>/updates/kait2en-wireless/brcmfmac-wcc.ko.xz
/usr/lib/modules/<kernel>/updates/kait2en-wireless/brcmfmac-cyw.ko.xz
/usr/lib/modules/<kernel>/updates/kait2en-wireless/brcmfmac-bca.ko.xz
/usr/lib/modules/<kernel>/updates/kait2en-wireless/btbcm.ko.xz
/usr/lib/modules/<kernel>/updates/kait2en-wireless/hci_uart.ko.xz
/usr/lib/modules/<kernel>/updates/kait2en-wireless/hci_bcm4377.ko.xz
```

The build script and its patches are copied to
`/usr/local/libexec/kait2en/wireless/`, and
`/etc/kernel/install.d/46-kait2en-wireless.install` rebuilds the modules for
every new kernel after the GPU runtime PM hook. It logs to
`/var/log/kait2en-wireless.log`, never aborts the kernel update and deletes the
modules of a removed kernel. To rebuild for a specific kernel by hand:

```bash
sudo /usr/local/libexec/kait2en/wireless/install-wireless.sh install <kernel>
```

## Kernel arguments

`install-kernel-args.sh` updates every installed kernel entry with
`grubby --update-kernel=ALL`. Inspect the effective arguments with:

```bash
grubby --info=DEFAULT
```

KAIT2EN adds these arguments to every installed kernel through `grubby`:

```text
amdgpu.aspm=1
i915.enable_guc=2
intel_iommu=on
iommu=pt
pm_async=off
pcie_aspm=force
pcie_aspm.policy=powersave
pci=noaer
mem_sleep_default=deep
initcall_blacklist=cmos_init,magicmouse_driver_init
module_blacklist=acpi_tad,applesmc,macsmc,hid_apple,hid_appletb_bl,hid_appletb_kbd,hid_magicmouse,appletbdrm,apple_bce,apple_mfi_fastcharge,apple_gmux,sbs
```

On iMacs and the iMac Pro, `pcie_aspm=force` is left out, because their
Ethernet controllers do not work with forced ASPM.

`pcie_ports=compat` is no longer set and is removed from existing installs.
The PCIe port services stay on, so hotplug and PCIe tunnels over Thunderbolt
work and the Thunderbolt root ports can enter D3 at runtime.

On every T2 Mac, the installer enables HuC firmware loading for the Intel GPU:

```text
i915.enable_guc=2
```

The value is a bitmask: `2` selects. HuC is
used by Intel media workloads, including HEVC operations.

KAIT2EN does not install a custom kernel or a separate GRUB configuration file.

## Audio configuration

`install-alsa-ucm.sh` installs the ALSA UCM profiles for the T2 speaker,
microphone and headset paths from `modules/apple-t2-alsa-ucm-conf/ucm2/`:

```text
/usr/share/alsa/ucm2/AppleT2/HiFi-x2.conf
/usr/share/alsa/ucm2/AppleT2/HiFi-x4.conf
/usr/share/alsa/ucm2/AppleT2/HiFi-x6.conf
/usr/share/alsa/ucm2/conf.d/AppleT2x2/AppleT2x2.conf
/usr/share/alsa/ucm2/conf.d/AppleT2x4/AppleT2x4.conf
/usr/share/alsa/ucm2/conf.d/AppleT2x6/AppleT2x6.conf
```

It also backs up and resets the stored WirePlumber profile, node and route
defaults of the T2 card in `~/.local/state/wireplumber/`, with backups named
`*.kait2en.bak`.

The `t2-dsp` package and `install-dsp.sh` install all DSP profiles and the
runtime integration:

```text
/usr/share/t2-dsp/profiles/<profile>/
/usr/share/t2-dsp/pipewire/<profile>.conf
/usr/share/t2-dsp/models.json
/usr/share/wireplumber/wireplumber.conf.d/51-t2-dsp.conf
/usr/share/wireplumber/scripts/t2-default-output.lua
/usr/lib/udev/rules.d/89-t2-dsp.rules
/usr/libexec/t2-dsp/package-actions
/usr/libexec/t2-dsp/lifecycle.py
/usr/share/licenses/t2-dsp/
```

The package scripts and `install-dsp.sh` generate these files during
installation:

```text
/etc/pipewire/pipewire.conf.d/51-t2-dsp.conf
/var/lib/kait2en/ownership/t2-dsp.json
/var/lib/kait2en/migration/t2-dsp/
/var/log/t2-dsp-install.log
```

`51-t2-dsp.conf` is a copy of `/usr/share/t2-dsp/pipewire/<profile>.conf`,
selected from the DMI product name. `migration/t2-dsp/` holds backups of
retired files from earlier installs. See [Audio DSP](../post-install/audio-dsp.md)
for the supported-model table, audio behavior and diagnostics.

## System configuration and services

| Path | Purpose |
| --- | --- |
| `/etc/systemd/system/kait2en-suspend.service` | Calls the suspend helper before `sleep.target` and again after resume |
| `/usr/local/libexec/kait2en/kait2en-suspend.sh` | Handles the BCM4350 suspend workaround described below |
| `/etc/systemd/system/kait2en-macos-mount.service` | Mounts the readable macOS volumes read-only under `/media/macOS` at boot |
| `/usr/local/libexec/kait2en/kait2en-macos-mount` | Finds the readable volumes in the internal APFS container and mounts them as subdirectories by role |
| `/etc/udev/rules.d/90-kait2en-macos.rules` | Hides the internal APFS partition from file managers, the volumes are reached through `/media/macOS` |
| `/etc/systemd/system/t2-services-suspend.service` | Runs feature sleep/resume hooks around sleep |
| `/usr/local/libexec/t2-services/t2-ncm-sleep` | Runs installed feature hooks before sleep and after resume |
| `/usr/local/libexec/t2-services/sleep.d/t2-ave` | Closes/reopens sessions only when the AVE daemon is running |
| `/etc/systemd/system/kait2en-t2-remote.service` | Loads `t2-ave` and runs `t2remote`, which holds the bridgeOS services Linux uses, currently `com.apple.aveservice` for the video encoder |
| `/usr/local/bin/t2remote` | RemoteXPC service manager; `t2remote status` shows the live services. Listens on `/run/t2remote.sock` |
| `/etc/NetworkManager/conf.d/10-t2-services.conf` | Keeps NetworkManager away from the internal CDC-NCM interface to the T2, so it stays up until the suspend hooks have closed their T2 sessions. Replaces the former `Apple T2 Bridge` profile |
| `/usr/local/lib/udev/rules.d/90-t2-services-ncm.rules` | Brings the internal CDC-NCM interface up with an IPv6 link-local address |
| `/etc/modprobe.d/kait2en-silent-blacklist.conf` | Silently ignores attempts to load drivers replaced by KAIT2EN modules |
| `/usr/share/plymouth/themes/kait2en/` | Boot splash in the KaiT2en Vornehm style, the silver kanji above a slim progress bar |
| `/etc/plymouth/plymouthd.conf` | Selects the KAIT2EN theme, pins `DeviceScale=1` and sets `UseSimpledrm=0` so the splash does not resize when i915 replaces the 2880x1800 EFI framebuffer |
| `/usr/share/pixmaps/kait2en-gdm-logo.png` | Silver and red KAIT2EN logo shown by GDM |
| `/etc/dconf/db/gdm.d/00-kait2en` | Configures the GDM logo and solid black login background |
| `/usr/share/backgrounds/kait2en/gdm-black.png` | Black GDM background image |
| `/usr/share/gnome-shell/gnome-shell-theme.gresource` | GNOME Shell theme patched so the GDM and lock-screen shield render black and the login controls get the KaiT2en Vornehm glass |
| `/etc/dracut.conf.d/90-kait2en-input.conf` | Keeps the internal keyboard drivers, `t2smc` and `t2sbs` in initramfs images built during kernel updates |
| `/boot/initramfs-<running-kernel>.img` | Rebuilt by Dracut after modules and ACPI handling are complete |

`kait2en-suspend.service` is enabled on every installation. Before suspend, it
checks for the BCM4350 WLAN chip of the MacBookPro14,1 (vendor ID `0x14e4`,
device ID `0x43a3`). If it is present, it unloads `brcmfmac_wcc` and `brcmfmac`,
and after resume it loads them again.

The BCM4377 needs no unload. Its WLAN and Bluetooth drivers load the firmware
again after S3 themselves.

Without a BCM4350, the service logs that the fix is not needed and does not
unload a module. State files for modules successfully unloaded by
the helper exist only until resume below `/run/kait2en-suspend/`.

The installer checks the running kernel log for two known Apple ACPI firmware
errors. It only deploys an override when the error is present and the generated
table passes validation with `iasl`:

```text
/usr/local/lib/firmware/acpi/*.aml
/usr/local/lib/firmware/acpi/.kait2en-*.sha256
/etc/dracut.conf.d/t2-acpi-fix.conf
/var/backups/t2-acpi-fix/<timestamp>/
```

The backup contains every managed file that existed before deployment and a
manifest. KAIT2EN only replaces or removes an ACPI table when its ownership
marker contains the table's current SHA-256 checksum. Existing unmarked tables
and modified managed tables are left unchanged and reported as conflicts.

`kait2en-macos-mount.service` is enabled on every installation. At boot the
helper loads `apfs` and reads the volume list and the encryption flags from the
container superblock of every internal APFS partition. Each unencrypted volume
is probed read-only in turn. Every readable volume is mounted as a subdirectory of the
single `/media/macOS` directory, named by the role detected from its contents,
so the whole macOS install is browsed from one place:

| Mount point | Volume | Detected by |
| --- | --- | --- |
| `/media/macOS/System` | System | `System/Library/CoreServices/SystemVersion.plist` |
| `/media/macOS/Preboot` | Preboot | `*/restore/BuildManifest.plist` or `*/cryptex1` |
| `/media/macOS/iSCPreboot` | iSCPreboot | `nvram.plist` with a `Firmware/` directory |
| `/media/macOS/Recovery` | Recovery | signed boot objects `*/*.im4m` |

The probe runs on every boot because the volume order differs between Macs and
macOS versions. The macOS Data volume is encrypted and stays unmounted, and the
VM volume is left out. `/media/macOS` itself is a small tmpfs marked
`x-gvfs-show`, and the volume mounts are marked `x-gvfs-hide`, so file managers
list one macOS entry with the volumes as folders.

## Apple firmware from the installer USB drive

The guided installer copies Apple's own firmware for this Mac from the USB drive
into the installed system, renamed to the file names the Linux drivers ask for:

```text
/usr/lib/firmware/brcm/brcmfmac<chip>-pcie.apple,<board>*
```

Macs with the BCM4377 PCIe Bluetooth controller (`14e4:5fa0`) additionally get
the two Bluetooth blobs. Every other T2 Mac drives Bluetooth over UART and gets
nothing here:

```text
/usr/lib/firmware/brcm/brcmbt<chip><stepping>-apple,<board>[-<vendor>].bin
/usr/lib/firmware/brcm/brcmbt<chip><stepping>-apple,<board>[-<vendor>].ptb
```

The exact names are taken from what the driver asked for in the kernel log. The
outcome of the Bluetooth step is recorded in the installed system at:

```text
/var/log/kait2en/bluetooth-firmware.log
```

## Applications

`t2-fan-control`, `t2-smc-control`, `t2-power-explorer`, `t2-debug`, `t2-airshare`,
`t2-drop`, `t2-zone-power`, `t2-journal`, `t2-kbd-backlight`, `kait2en-touchbar`, `kernel-builder`,
`t2-power-tune`, `t2-truetone` and `kait2en-update` are installed system-wide under `/usr/local`. `kait2en-touchbar`
is optional and only installed when selected at the start of the installation.
`t2-truetone` is installed with GNOME or KDE Plasma (Wayland) on the T2
MacBooks, the iMac20,1 and the iMac Pro.

MacBookPro15,1, MacBookPro16,1 and MacBookPro16,4 get
`t2-hybrid-gpu-control`; other MacBook Pro models with Intel and AMD display
devices get `t2-dgpu-control`.
All KAIT2EN desktop applications use the shared header wordmark at
`/usr/local/share/kait2en/kait2en-wordmark.png` in the dark style and
`/usr/local/share/kait2en/kait2en-wordmark-light.png` in the light style.

| Application | Installed files |
| --- | --- |
| T2 Fan Control | `/usr/local/bin/t2-fancontrol-gtk`, `/usr/local/share/applications/org.t2fancontrol.gtk.desktop`, `/usr/local/share/icons/hicolor/scalable/apps/org.t2fancontrol.gtk.svg`, `/usr/local/lib/systemd/system/t2-fancontrol.service` |
| T2 SMC Control | `/usr/local/bin/t2-smc-control`, `/usr/local/share/applications/org.t2smccontrol.gtk.desktop`, `/usr/local/share/icons/hicolor/scalable/apps/org.t2smccontrol.gtk.svg`, `/usr/local/lib/systemd/system/t2-smc-gaugingd.service`, `/var/lib/t2-smc-control/gauging` |
| T2 Power Indicator | per user `~/.local/share/gnome-shell/extensions/t2-power-indicator@kait2en/`, installed with KaiT2en Vornehm |
| T2 Power Explorer | `/usr/local/bin/t2-power-explorer`, `/usr/local/libexec/t2-power-explorer-status`, `/usr/local/share/applications/org.t2powerexplorer.gtk.desktop`, `/usr/local/share/icons/hicolor/scalable/apps/org.t2powerexplorer.gtk.svg`, `/usr/share/polkit-1/actions/org.t2powerexplorer.policy` |
| T2 Journal | `/usr/local/bin/t2journal` |
| T2 Zone Power | `/usr/local/bin/t2-zonepower-gtk`, `/usr/local/share/applications/org.t2zonepower.gtk.desktop`, `/usr/local/share/icons/hicolor/scalable/apps/org.t2zonepower.gtk.svg`, `/usr/local/lib/systemd/system/t2-zonepowerd.service` |
| T2 Kernel Builder | `/usr/local/bin/t2-kernel-builder`, `/usr/local/libexec/t2-kernel-builder-cleanup`, `/usr/local/libexec/t2-kernel-builder/build.sh`, `/usr/local/libexec/t2-kernel-builder/configs/*.config`, `/usr/local/share/applications/org.t2kernelbuilder.gtk.desktop`, `/usr/local/share/icons/hicolor/scalable/apps/org.t2kernelbuilder.gtk.svg`, `/usr/local/share/polkit-1/actions/org.t2kernelbuilder.gtk.policy` |
| T2 Power Tune | `/usr/local/bin/t2-power-tune`, `/usr/local/libexec/t2-power-tune-helper`, `/usr/local/libexec/t2-power-tune-status`, `/usr/local/share/applications/org.t2powertune.gtk.desktop`, `/usr/local/share/icons/hicolor/scalable/apps/org.t2powertune.gtk.svg`, `/usr/share/polkit-1/actions/org.t2powertune.policy` |
| T2 Force Click | `/usr/local/bin/t2-force-click`, `/usr/local/share/applications/org.t2forceclick.gtk.desktop`, `/usr/local/share/icons/hicolor/scalable/apps/org.t2forceclick.gtk.svg`, `/usr/local/lib/systemd/system/t2-force-click.service` |
| KaiT2en Update | `/usr/local/bin/kait2en-update`, `/usr/local/libexec/kait2en-update-helper`, `/usr/local/share/applications/org.kait2enupdate.gtk.desktop`, `/usr/local/share/icons/hicolor/scalable/apps/org.kait2enupdate.gtk.svg`, `/usr/share/polkit-1/actions/org.kait2enupdate.policy` |
| T2 Debug | `/usr/local/bin/t2-debug`, `/usr/local/bin/t2debug`, `/usr/local/share/applications/org.t2debug.gtk.desktop`, `/usr/local/share/icons/hicolor/scalable/apps/org.t2debug.gtk.svg` |
| T2 AirShare | `/usr/local/bin/t2-airshare`, `/usr/local/bin/t2airshare`, `/usr/local/share/applications/org.t2airshare.gtk.desktop`, `/usr/local/share/icons/hicolor/scalable/apps/org.t2airshare.gtk.svg`, `/usr/local/lib/systemd/user/t2-airshare.service`, `/usr/local/share/applications/org.t2airshare.send.desktop`, `/usr/local/share/kio/servicemenus/t2-airshare-send.desktop`, `/usr/local/share/nemo/actions/t2-airshare-send.nemo_action`, `/usr/local/share/nautilus-python/extensions/t2-airshare-send.py`, `/usr/local/share/licenses/t2-airshare/`, per user `~/.config/t2-airshare/config.toml`. On systems with Nautilus the package `nautilus-python` |
| T2 Drop, the AirDrop service of T2 AirShare | `/usr/local/bin/t2drop`, `/usr/local/lib/systemd/system/t2-drop.service` (started by D-Bus activation), `/usr/share/dbus-1/system.d/org.t2drop.conf`, `/usr/local/share/dbus-1/system-services/org.t2drop.service` |
| T2 Keyboard Backlight | `/usr/local/bin/t2-kbd-backlight`, `/usr/local/lib/systemd/system/t2-kbd-backlight.service`, `/etc/kait2en/kbd-backlight.toml`. MacBooks only |
| T2 Touch Bar | `/usr/local/bin/kait2en-touchbar`, `/usr/local/lib/systemd/user/kait2en-touchbar.service`, `/usr/local/lib/systemd/system/kait2en-touchbar-attach.service`, `/usr/local/lib/udev/rules.d/99-zz-kait2en-touchbar.rules`, `/etc/kait2en/touchbar.toml`, `/usr/local/share/licenses/kait2en-touchbar/THIRD-PARTY-NOTICES.md` |
| T2 TrueTone | `/usr/local/bin/t2-truetone`, `/usr/local/bin/t2truetone`, `/usr/local/share/applications/org.t2truetone.gtk.desktop`, `/usr/local/share/icons/hicolor/scalable/apps/org.t2truetone.gtk.svg`, `/usr/local/lib/systemd/user/t2-truetone.service` (enabled per user by the app), `/usr/local/lib/udev/rules.d/70-t2-truetone.rules`, on GNOME `/usr/local/share/gnome-shell/extensions/kait2en-autobrightness@kait2en/`, on KDE Plasma `/usr/local/libexec/t2-truetone-kwin-rebuild`, `/usr/local/src/t2-truetone-kwin/`, `/usr/local/lib/systemd/system/t2-truetone-kwin-rebuild.path`, `/usr/local/lib/systemd/system/t2-truetone-kwin-rebuild.service`, `/usr/lib64/qt6/plugins/kwin/plugins/t2truetone_kwin.so` and `/var/lib/t2-truetone/kwin-plugin-version`, per user `~/.config/t2-truetone/config.toml`, `~/.local/state/t2-truetone/base-lut`, `~/.local/state/t2-truetone/brightness/curve` and, while the desktop features are off, `~/.local/state/t2-truetone/saved-night-light-enabled`, `~/.local/state/t2-truetone/brightness/gnome-settings` (GNOME) or `~/.local/state/t2-truetone/brightness/kde-autobrightness` (KDE Plasma) |
| T2 Hybrid GPU Control | `/usr/local/bin/t2-hybrid-gpu-control`, `/usr/local/libexec/t2-hybrid-gpu-control-helper`, `/usr/local/libexec/t2-hybrid-gpu-control-status`, `/usr/local/share/applications/org.t2hybridgpucontrol.gtk.desktop`, `/usr/local/share/icons/hicolor/scalable/apps/org.t2hybridgpucontrol.gtk.svg`, `/usr/share/polkit-1/actions/org.t2hybridgpucontrol.gtk.policy`, `/usr/share/polkit-1/actions/org.t2hybridgpucontrol.gtk.status.policy`, `/etc/environment.d/90-kait2en-gsk-renderer.conf`, `/boot/efi/EFI/kait2en/t2-gpu-preboot.efi`, the UEFI boot entry `KaiT2en GPU`, the EFI variable `boot-gpu-cf9aa22b-9505-4c88-aed0-5673e31b00c2` and the build package `rust-std-static-x86_64-unknown-uefi` |
| T2 GPU Control | `/usr/local/bin/t2-dgpu-control`, `/usr/local/libexec/t2-dgpu-control-helper`, `/usr/local/libexec/t2-dgpu-control-status`, `/usr/local/share/applications/org.t2dgpucontrol.gtk.desktop`, `/usr/local/share/icons/hicolor/scalable/apps/org.t2dgpucontrol.gtk.svg`, `/usr/local/lib/systemd/system/kait2en-dgpu-off.service`, `/usr/local/lib/systemd/system/kait2en-dgpu-suspend.service`, `/usr/local/lib/systemd/system/kait2en-amdgpu-profile.service`, `/usr/local/lib/systemd/system/kait2en-amdgpu-profile-resume.service`, `/usr/share/polkit-1/actions/org.t2dgpucontrol.gtk.policy`, `/usr/share/polkit-1/actions/org.t2dgpucontrol.gtk.status.policy` |

T2 Fan Control's service starts immediately and persists fan curves across
boot and resume. `t2-drop.service` is not enabled. D-Bus starts it when
T2 AirShare receives or sends over AirDrop, it runs as root because AWDL needs
CAP_NET_ADMIN, stays while T2 AirShare is visible and exits a minute after
the last caller. T2 Hybrid GPU Control does not install system services.
Enabling hybrid graphics puts its `KaiT2en GPU` boot entry first in
`BootOrder`, ahead of Fedora's shim entry. Uninstalling the app removes the
entry, the EFI image and the variable.
T2 GPU Control enables its units only when the corresponding options are
applied in the app. Both privileged helpers validate the GPU layout and accept
only the fixed operations exposed by their UI.

T2 Force Click persists its settings at `/etc/t2-force-click/config.txt`; its
root daemon listens at `/run/t2-force-click/daemon.sock`, which is runtime
state and disappears at shutdown. While the driver is loaded, its user-facing
controls are:

```text
/sys/module/t2_precision_trackpad/parameters/click_strength
/sys/module/t2_precision_trackpad/parameters/force_click_threshold_percent
/sys/module/t2_precision_trackpad/parameters/force_click_enabled
```

## T2 trackpad actuator playback

`t2_trackpad_actuator` exposes the DTrace-captured Taptic Engine click
waveforms to privileged local software. A third-party helper can play the
light or firm impulse by writing one of these values:

```sh
printf light | sudo tee /sys/module/t2_trackpad_actuator/parameters/play
printf firm | sudo tee /sys/module/t2_trackpad_actuator/parameters/play
```

The interface accepts no raw waveform bytes. `light` and `firm` select the
captured reports used by the precision trackpad driver. Callers should trigger
individual application events and rate-limit repeated playback themselves.
The parameter is write-only and requires the module to be loaded and bound to
the T2 actuator interface.

Each report takes about 6 ms over the T2 USB transport. While a waveform still
plays, the actuator stalls the next report. The module then resends it once,
as macOS does, so a stall only shows up in the kernel log when the retry
fails as well. Shorter waveforms allow denser sequences.

For diagnostics, root can compose a waveform through the `probe_*` parameters
and play it with `test_fire=9`. Every amplitude is capped at 70, the
`AmplitudeMax` the actuator reports to macOS. macOS itself sends plain
Gaussian clicks with amplitudes between 9 and 38.

T2 Power Tune reads package C-state residency and exposes PCIe ASPM, runtime
power management, LTR ignore, and additional power tunables. The optional
`/etc/systemd/system/kait2en-power-tune.service` is created by the app only when
the user chooses persistent settings. Its runtime selection cache is stored at
`/run/t2-power-tune/items.json` and disappears on reboot.

T2 Journal stores the last successfully parsed BridgeOS log snapshot and a
cache of recently discovered RemoteXPC ports for each desktop user:

```text
~/.local/state/t2-journal/bridgeos.jsonl
~/.local/state/t2-journal/remote-ports
```

`$XDG_STATE_HOME` replaces `~/.local/state` when it is set. The snapshot is
created on the first query or explicit refresh and is atomically replaced only
after a successful download and parse. See [T2 Journal](../post-install/applications/t2-journal.md)
for the required network setup.

T2 Kernel Builder keeps downloaded sources, build trees and completed-build
markers below `$XDG_CACHE_HOME/t2-kernel-builder/build` (normally
`~/.cache/t2-kernel-builder/build`) and its saved UI state below
`$XDG_CONFIG_HOME/t2-kernel-builder` (normally `~/.config/t2-kernel-builder`).
Kernels installed through the app add their normal files below `/boot` and
`/lib/modules/<kernel>/`; package-managed builds are installed through DNF.

The installer builds all KaiT2en Rust apps and services into one shared Cargo
target directory at `~/.cache/kait2en/cargo-target` of the user who invoked
`sudo`. The apps share their GTK dependencies there, and updates rebuild only
what changed. Deleting the directory is safe. The next installer run rebuilds
it. Similarly, the `CARGO_HOME` used for these builds lives in
`~/.cache/kait2en/cargo-home` to be isolated from the user's normal Cargo
installation, and it can also be safely deleted.
