# T2 DFR Creator

GTK4/Libadwaita tool that creates icons for personal keys of
[kait2en-touchbar](../t2-touchbar/README.md).

- **Image → SVG**: convert PNG/JPG/… into a white SVG via potrace;
  open it, drop it into the window or paste it with Ctrl+V
- **Several images at once**: each becomes its own SVG in a folder you choose
- **Text/Glyph → SVG**: letters, symbols and Nerd Font glyphs (search or code)
- **Gallery**: search, rename, export and delete your icons and see which keys
  use them. Renaming also updates keys.toml, deleting moves to the trash
- Adjustable output size (24–128 px), default 24×24
- Live preview at Touch Bar size
- One click: save the icon to ~/.config/kait2en-touchbar/icons/ and copy
  icon = "<name>.svg" to the clipboard
- Opens keys.toml and restarts the user service
- German and English UI, built-in help (F1)

No root rights are needed at runtime. Everything stays in the user's config.

Version 0.3.0 was tested on Fedora 45, MacBook Pro 13" 2020 (A2251). The
0.5.0 changes have not been tested with kait2en-touchbar on hardware yet.

## Usage

1. Create an icon and click **Add to Touch Bar**.
2. Click **Edit keys.toml** and paste the line into a key (example below).
3. Click **Restart Touch Bar** (systemctl --user restart kait2en-touchbar).

Icons are limited to 256 KiB. The label stays required and is shown if the
icon is missing or invalid. Restart the Touch Bar after renaming or deleting
an icon.

## Installation

Part of the KAIT2EN app setup. Manually:

    sudo apps/t2-dfr-creator/install.sh

## Files

- ~/.config/kait2en-touchbar/icons/<name>.svg – icons
- ~/.config/kait2en-touchbar/keys.toml – personal keys
- ~/.config/dfr-creator/ – fonts and language
- ~/.cache/dfr-creator/ – glyph list

## Example key

    [[key]]
    label = "term"
    run = "kgx"
    icon = "terminal.svg"

## License

GPL-3.0-or-later, see LICENSE. Based on KAIT2EN
(https://github.com/kaiT2en/KaiT2en-Fedora).
