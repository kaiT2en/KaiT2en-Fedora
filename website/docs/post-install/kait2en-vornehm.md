# KaiT2en Vornehm

KaiT2en Vornehm is an optional look for GNOME with a light and a dark
style. The installer offers it on GNOME.

- GNOME Shell: fine chrome rims, frosted glass behind menus, dialogs and
  notifications, a blurred top bar and a blurred wallpaper in the overview
- A dock whose icons lift and grow on hover
- App icons on rounded tiles, folders in graphite
- GTK 4 and libadwaita apps, Flatpak apps included
- Firefox, through `userChrome.css` in each profile
- Ptyxis, the Fedora terminal, with its own palette
- Wallpapers from the BLACK collection by Jean-Marc Denis, listed in
  Settings > Appearance
- [T2 Power Indicator](applications/t2-power-indicator.md) in the top bar

## Install and remove

Install or update it as your user, not with `sudo`:

```sh
scripts/fedora/install-vornehm.sh
```

Remove it with:

```sh
scripts/fedora/install-vornehm.sh --remove
```

Removing brings back the previous wallpaper, style, icon theme, `gtk.css`,
Firefox `userChrome.css` and Ptyxis settings. KaiT2en Update can add or
remove it in its Optional section.
