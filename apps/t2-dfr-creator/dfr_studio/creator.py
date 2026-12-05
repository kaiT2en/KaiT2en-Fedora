# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 mordu646 <dwaldecker@pm.me>
"""T2 DFR Creator – Bild/Text -> Touch-Bar-SVG für kait2en-touchbar (GTK4/Libadwaita)."""
import json
import platform
import re
import subprocess
import sys
import tempfile
import threading
import urllib.request
import zipfile
from pathlib import Path

import gi
gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, Gdk, Gio, GLib, Gtk
from PIL import Image, ImageDraw, ImageFont

from .vectorize import raster_to_svg
from . import i18n
from .i18n import tr
from . import help as helptext

VERSION = "0.3.0"
WIKI = "https://wiki.mordulab.bid"
CONFIG_DIR = Path(GLib.get_user_config_dir()) / "kait2en-touchbar"
MAX_SVG = 256 * 1024
NERD = "JetBrainsMono Nerd Font"
NERD_URL = "https://github.com/ryanoasis/nerd-fonts/releases/latest/download/JetBrainsMono.zip"
CFG = Path.home() / ".config/dfr-creator/fonts.json"
GLYPH_URL = "https://raw.githubusercontent.com/ryanoasis/nerd-fonts/master/glyphnames.json"
GLYPH_CACHE = Path.home() / ".cache/dfr-creator/glyphnames.json"


# ---------- Hilfsfunktionen ----------
def svg_to_texture(svg: str, size: int) -> Gdk.Texture:
    png = subprocess.run(
        ["rsvg-convert", "-b", "black", "-w", str(size), "-h", str(size)],
        input=svg.encode(), capture_output=True, check=True,
    ).stdout
    return Gdk.Texture.new_from_bytes(GLib.Bytes.new(png))


def font_path(name: str) -> str:
    r = subprocess.run(["fc-match", "-f", "%{file}", name],
                       capture_output=True, text=True)
    return r.stdout.strip()


def system_fonts() -> list[str]:
    r = subprocess.run(["fc-list", ":", "family"], capture_output=True, text=True)
    fams = {l.split(",")[0].strip() for l in r.stdout.splitlines() if l.strip()}
    return sorted(fams, key=str.lower)


def nerd_installed() -> bool:
    return NERD in system_fonts()


def load_favs() -> list[str]:
    try:
        favs = json.loads(CFG.read_text())
        if isinstance(favs, list) and favs:
            return favs
    except Exception:
        pass
    favs = ["Sans", "Serif", "Monospace"]
    if nerd_installed():
        favs.append(NERD)
    return favs


def save_favs(favs):
    CFG.parent.mkdir(parents=True, exist_ok=True)
    CFG.write_text(json.dumps(favs, indent=2, ensure_ascii=False))


def text_to_png(text: str, font: str, out: Path):
    f = ImageFont.truetype(font_path(font), 600)
    x0, y0, x1, y1 = ImageDraw.Draw(Image.new("L", (1, 1))).textbbox((0, 0), text, font=f)
    img = Image.new("L", (x1 - x0 + 100, y1 - y0 + 100), 255)
    ImageDraw.Draw(img).text((50 - x0, 50 - y0), text, font=f, fill=0)
    img.save(out)


def _is_pua(c: int) -> bool:
    return 0xE000 <= c <= 0xF8FF or 0xF0000 <= c <= 0x10FFFD


def parse_glyph(s: str) -> str:
    """f4bc / f0edf / U+f4bc / 0xf4bc / \\uf4bc -> Glyph."""
    s = s.strip().strip("\"'„“”")
    s = re.sub(r"(?:U\+|u\+|0x|\\u|\\U)([0-9A-Fa-f]{4,6})",
               lambda m: chr(int(m.group(1), 16)), s)

    def bare(m):
        c = int(m.group(0), 16)
        return chr(c) if _is_pua(c) else m.group(0)

    return re.sub(r"\b[0-9A-Fa-f]{4,6}\b", bare, s)



def scale(lo, hi, step, val, cb):
    s = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, lo, hi, step)
    s.set_value(val)
    s.set_draw_value(True)
    s.set_size_request(220, -1)
    s.set_valign(Gtk.Align.CENTER)
    s.connect("value-changed", cb)
    return s


SIZES = [24, 32, 48, 64, 96, 128]


def size_scale(cb):
    s = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, 0, len(SIZES) - 1, 1)
    s.set_digits(0)
    s.set_draw_value(True)
    s.set_value_pos(Gtk.PositionType.TOP)
    s.set_size_request(220, -1)
    s.set_valign(Gtk.Align.CENTER)
    for i, v in enumerate(SIZES):
        s.add_mark(i, Gtk.PositionType.BOTTOM, None)
    s.set_format_value_func(lambda _s, v: f"{SIZES[int(round(v))]} px")
    s.set_value(0)
    s.connect("value-changed", cb)
    return s


def size_of(s) -> int:
    return SIZES[int(round(s.get_value()))]


def row(title, widget, subtitle=None):
    r = Adw.ActionRow(title=title)
    if subtitle:
        r.set_subtitle(subtitle)
    r.add_suffix(widget)
    return r


# ---------- Fenster ----------

# Keep identical to TEMPLATE in apps/t2-touchbar/src/keys.rs
KEYS_TEMPLATE = """# Personal keys for the free space of the third Touch Bar row (swipe with
# two fingers to reach it). Up to four keys fit. Further entries are ignored.
# Restart after editing:  systemctl --user restart kait2en-touchbar
#
# Every key has a text label (1-12 characters) and exactly one action:
#   send = "<combination>"   modifiers ctrl, shift, alt (option), altgr, super
#                            plus one key, named by its US key position:
#                            a-z, 0-9, f1-f12, - = [ ] ; ' ` \\ , . /,
#                            iso (extra key next to left shift), space, tab,
#                            enter, backspace, esc, left, right, up, down,
#                            home, end, pageup, pagedown, insert, delete, print
#   run = "<command>"        started through systemd-run --user
# Optional: icon = "<file.svg>" loads that SVG from the sibling icons/ folder.
# The label remains required and is used if the icon is missing or invalid.
#
# The combination types whatever your keyboard layout puts there, so pick the
# one that produces the character on your layout. Examples for the German
# layout (de), where AltGr is the right Alt key:
#
# [[key]]
# label = "~"
# send = "altgr+]"
#
# [[key]]
# label = "|"
# send = "altgr+iso"
#
# [[key]]
# label = '\\'          # single quotes keep the backslash literal
# send = "altgr+-"
#
# [[key]]
# label = "term"
# run = "kgx"
"""


class Win(Adw.ApplicationWindow):
    def __init__(self, app):
        super().__init__(application=app, title="T2 DFR Creator")
        self.set_default_size(900, -1)
        self.svg = None
        self.src = None
        self._pending = 0
        self.favs = load_favs()

        for name, cb in (("fonts", self.on_fonts), ("about", self.on_about), ("glyphs", self.on_glyphs), ("help", self.on_help)):
            a = Gio.SimpleAction.new(name, None)
            a.connect("activate", cb)
            self.add_action(a)
        la = Gio.SimpleAction.new_stateful(
            "lang", GLib.VariantType.new("s"), GLib.Variant("s", i18n.LANG))
        la.connect("activate", self.on_lang)
        self.add_action(la)

        self.stack = Adw.ViewStack(hexpand=True)
        self.stack.add_titled_with_icon(self._image_page(), "image",
                                        tr("Bild → SVG"), "image-x-generic-symbolic")
        self.stack.add_titled_with_icon(self._text_page(), "text",
                                        tr("Text/Glyph → SVG"), "insert-text-symbolic")
        self.stack.connect("notify::visible-child", self.schedule)

        menu = Gio.Menu()
        menu.append(tr("Glyphen suchen…"), "win.glyphs")
        menu.append(tr("Schriften verwalten…"), "win.fonts")
        lm = Gio.Menu()
        lm.append("Deutsch", "win.lang::de")
        lm.append("English", "win.lang::en")
        menu.append_submenu(tr("Sprache"), lm)
        menu.append(tr("Anleitung"), "win.help")
        menu.append(tr("Über T2 DFR Creator"), "win.about")
        header = Adw.HeaderBar()
        header.set_title_widget(Adw.ViewSwitcher(
            stack=self.stack, policy=Adw.ViewSwitcherPolicy.WIDE))
        header.pack_end(Gtk.MenuButton(icon_name="open-menu-symbolic",
                                       menu_model=menu, tooltip_text=tr("Menü")))
        hb = Gtk.Button(icon_name="help-about-symbolic",
                        tooltip_text=tr("Anleitung") + " (F1)")
        hb.connect("clicked", self.on_help)
        header.pack_end(hb)

        body = Gtk.Box(spacing=24, margin_top=18, margin_bottom=18,
                       margin_start=18, margin_end=18)
        body.append(self.stack)
        body.append(self._preview_box())

        self.toast = Adw.ToastOverlay(child=body)
        tv = Adw.ToolbarView(content=self.toast)
        tv.add_top_bar(header)
        bar = Gtk.Box(spacing=12, margin_top=8, margin_bottom=8,
                      margin_start=18, margin_end=18)
        bar.append(Gtk.Label(label="Touch Bar", xalign=0, hexpand=True,
                             css_classes=["heading"]))
        for label, cb in ((tr("In Touch Bar übernehmen"), self.on_install),
                          (tr("keys.toml bearbeiten"), self.on_edit_config),
                          (tr("Touch Bar neu starten"), self.on_restart)):
            b = Gtk.Button(label=label)
            b.connect("clicked", cb)
            bar.append(b)
        tv.add_bottom_bar(bar)
        tv.set_bottom_bar_style(Adw.ToolbarStyle.RAISED)
        self.set_content(tv)

    # ---------- Seiten ----------
    def _image_page(self):
        g = Adw.PreferencesGroup(title=tr("Bild vektorisieren"),
                                 description=tr("PNG, JPG, … – dunkles Motiv auf hellem Grund"))
        btn = Gtk.Button(label=tr("Öffnen…"), valign=Gtk.Align.CENTER)
        btn.connect("clicked", self.on_open)
        self.file_row = row(tr("Datei"), btn, tr("keine Datei gewählt"))
        g.add(self.file_row)
        self.thr = scale(1, 254, 1, 128, self.schedule)
        g.add(row(tr("Schwellwert"), self.thr))
        self.inv = Adw.SwitchRow(title=tr("Invertieren"),
                                 subtitle=tr("Motiv ist hell auf dunklem Grund"))
        self.inv.connect("notify::active", self.schedule)
        g.add(self.inv)
        self.pad = scale(0, 6, 0.5, 2, self.schedule)
        g.add(row(tr("Rand"), self.pad))
        self.isize = size_scale(self.schedule)
        g.add(row(tr("Größe"), self.isize, tr("Kantenlänge des SVG")))
        self.turd = scale(0, 50, 1, 2, self.schedule)
        g.add(row(tr("Flecken-Filter"), self.turd))
        return self._wrap(g)

    def _text_page(self):
        g = Adw.PreferencesGroup(title=tr("Text, Symbol oder Nerd-Font-Glyph"),
                                 description=tr("z. B. „A“, „⏻“, ein Nerd-Font-Zeichen oder Code wie f4bc"))
        self.text = Adw.EntryRow(title=tr("Text / Glyph"))
        self.text.connect("changed", self.schedule)
        g.add(self.text)

        # Schrift-Dropdown
        self.font = Adw.ComboRow(title=tr("Schrift"), enable_search=True)
        self.font.connect("notify::selected", self.schedule)
        self.nerd_btn = Gtk.Button(icon_name="folder-download-symbolic",
                                   valign=Gtk.Align.CENTER,
                                   tooltip_text=tr("{} installieren").format(NERD),
                                   css_classes=["flat"])
        self.nerd_btn.connect("clicked", self.on_install_nerd)
        self.nerd_btn.set_visible(not nerd_installed())
        add_btn = Gtk.Button(icon_name="list-add-symbolic", valign=Gtk.Align.CENTER,
                             tooltip_text=tr("Schriften vom System hinzufügen/entfernen"),
                             css_classes=["flat"])
        add_btn.connect("clicked", self.on_fonts)
        self.font.add_suffix(self.nerd_btn)
        self.font.add_suffix(add_btn)
        self.refresh_fonts()
        g.add(self.font)

        self.bold = Adw.SwitchRow(title=tr("Fett"), active=True)
        self.bold.connect("notify::active", self.schedule)
        g.add(self.bold)
        self.tpad = scale(0, 6, 0.5, 2, self.schedule)
        g.add(row(tr("Rand"), self.tpad))
        self.tsize = size_scale(self.schedule)
        g.add(row(tr("Größe"), self.tsize, tr("Kantenlänge des SVG")))

        gbtn = Gtk.Button(label=tr("Glyphen suchen"), valign=Gtk.Align.CENTER,
                          css_classes=["suggested-action"])
        gbtn.connect("clicked", self.on_glyphs)
        link = Gtk.LinkButton(uri="https://www.nerdfonts.com/cheat-sheet",
                              label="Web", valign=Gtk.Align.CENTER)
        grow = row(tr("Nerd-Font-Glyphen"), gbtn, tr("Suchen, anklicken, fertig (Strg+G)"))
        grow.add_suffix(link)
        g.add(grow)
        return self._wrap(g)

    def _wrap(self, w):
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL,
                      valign=Gtk.Align.START, margin_start=12, margin_end=12)
        box.append(w)
        return box

    def _preview_box(self):
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12,
                      valign=Gtk.Align.START)
        self.big = Gtk.Picture(content_fit=Gtk.ContentFit.CONTAIN)
        self.big.set_size_request(240, 240)
        box.append(Gtk.Frame(child=self.big))
        small_box = Gtk.Box(spacing=8)
        self.small = Gtk.Picture(content_fit=Gtk.ContentFit.CONTAIN)
        self.small.set_size_request(48, 48)
        small_box.append(self.small)
        small_box.append(Gtk.Label(label=tr("Touch-Bar-Größe"), css_classes=["dim-label"]))
        box.append(small_box)

        lst = Gtk.ListBox(css_classes=["boxed-list"])
        self.name = Adw.EntryRow(title=tr("Icon-Name"))
        cp = Gtk.Button(icon_name="edit-copy-symbolic", valign=Gtk.Align.CENTER,
                        tooltip_text=tr("config.toml-Zeile kopieren"),
                        css_classes=["flat"])
        cp.connect("clicked", self.on_copy_line)
        self.name.add_suffix(cp)
        lst.append(self.name)
        box.append(lst)

        save = Gtk.Button(label=tr("Speichern unter…"), css_classes=["suggested-action"])
        save.connect("clicked", self.on_save)
        box.append(save)
        return box

    # ---------- Schriften ----------
    def refresh_fonts(self, select=None):
        cur = select or self.current_family()
        self.font.set_model(Gtk.StringList.new(self.favs))
        if cur in self.favs:
            self.font.set_selected(self.favs.index(cur))

    def current_family(self):
        if not hasattr(self, "font") or not self.favs:
            return "Sans"
        i = self.font.get_selected()
        return self.favs[i] if 0 <= i < len(self.favs) else "Sans"

    def current_font(self):
        return self.current_family() + (":bold" if self.bold.get_active() else "")

    def on_fonts(self, *_):
        dlg = Adw.Dialog(title=tr("Schriften verwalten"), content_width=440, content_height=560)
        search = Gtk.SearchEntry(placeholder_text=tr("Schrift suchen…"))
        lb = Gtk.ListBox(css_classes=["boxed-list"], selection_mode=Gtk.SelectionMode.NONE)
        for fam in system_fonts():
            r = Adw.SwitchRow(title=GLib.markup_escape_text(fam), active=fam in self.favs)
            r.fam = fam
            r.connect("notify::active", self._fav_toggled)
            lb.append(r)
        lb.set_filter_func(lambda r: search.get_text().lower() in r.fam.lower())
        search.connect("search-changed", lambda *_: lb.invalidate_filter())

        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12,
                      margin_top=12, margin_bottom=12, margin_start=12, margin_end=12)
        box.append(Gtk.Label(label=tr("Aktivierte Schriften erscheinen im Dropdown."),
                             css_classes=["dim-label"], xalign=0))
        box.append(search)
        box.append(Gtk.ScrolledWindow(child=lb, vexpand=True))

        tv = Adw.ToolbarView(content=box)
        tv.add_top_bar(Adw.HeaderBar())
        dlg.set_child(tv)
        dlg.present(self)

    def _fav_toggled(self, r, _p):
        cur = self.current_family()
        if r.get_active() and r.fam not in self.favs:
            self.favs.append(r.fam)
        elif not r.get_active() and r.fam in self.favs:
            if len(self.favs) == 1:
                r.set_active(True)
                return self.notify(tr("Mindestens eine Schrift muss bleiben"))
            self.favs.remove(r.fam)
        save_favs(self.favs)
        self.refresh_fonts(cur)

    def on_install_nerd(self, btn):
        btn.set_sensitive(False)
        self.notify(tr("Lade {} …").format(NERD))

        def work():
            err = None
            try:
                dest = Path.home() / ".local/share/fonts/JetBrainsMonoNF"
                dest.mkdir(parents=True, exist_ok=True)
                with tempfile.TemporaryDirectory() as td:
                    z = Path(td) / "font.zip"
                    urllib.request.urlretrieve(NERD_URL, z)
                    zipfile.ZipFile(z).extractall(dest)
                subprocess.run(["fc-cache", "-f"], check=True)
            except Exception as e:
                err = str(e)
            GLib.idle_add(self._nerd_done, err)

        threading.Thread(target=work, daemon=True).start()

    def _nerd_done(self, err):
        if err:
            self.nerd_btn.set_sensitive(True)
            self.notify(tr("Download fehlgeschlagen: ") + f"{err[:100]}")
        else:
            self.nerd_btn.set_visible(False)
            if NERD not in self.favs:
                self.favs.append(NERD)
                save_favs(self.favs)
            self.refresh_fonts(NERD)
            self.bold.set_active(False)
            self.notify(tr("{} installiert").format(NERD))
        return False

    # ---------- Glyph-Suche ----------
    def on_glyphs(self, *_):
        if GLYPH_CACHE.exists():
            return self._glyphs_ready(None)
        self.notify(tr("Lade Glyph-Liste …"))

        def work():
            err = None
            try:
                GLYPH_CACHE.parent.mkdir(parents=True, exist_ok=True)
                urllib.request.urlretrieve(GLYPH_URL, GLYPH_CACHE)
            except Exception as e:
                err = str(e)
                GLYPH_CACHE.unlink(missing_ok=True)
            GLib.idle_add(self._glyphs_ready, err)

        threading.Thread(target=work, daemon=True).start()

    def _glyphs_ready(self, err):
        if err:
            self.notify(tr("Download fehlgeschlagen: ") + f"{err[:100]}")
            return False
        if not hasattr(self, "glyphs"):
            data = json.loads(GLYPH_CACHE.read_text())
            data.pop("METADATA", None)
            self.glyphs = sorted((k, v["code"].lower()) for k, v in data.items()
                                 if isinstance(v, dict) and "code" in v)
        self._glyph_dialog()
        return False

    def _glyph_dialog(self):
        dlg = Adw.Dialog(title=tr("Nerd-Font-Glyphen"), content_width=460, content_height=620)
        search = Gtk.SearchEntry(placeholder_text=tr("z. B. cpu, wifi, volume, f4bc …"))
        info = Gtk.Label(css_classes=["dim-label"], xalign=0)
        lb = Gtk.ListBox(css_classes=["boxed-list"], valign=Gtk.Align.START,
                         selection_mode=Gtk.SelectionMode.NONE)

        def pick(name, ch):
            self.text.set_text(ch)
            if NERD in self.favs:
                self.font.set_selected(self.favs.index(NERD))
            else:
                self.notify(tr("{} fehlt – über ⬇ installieren").format(NERD))
            self.bold.set_active(False)
            if not self.name.get_text():
                self.name.set_text(name.replace("-", "_"))
            dlg.close()

        def fill(*_):
            while (c := lb.get_first_child()):
                lb.remove(c)
            q = search.get_text().strip().lower()
            if len(q) < 2:
                info.set_text(tr("{} Glyphen – mind. 2 Zeichen eingeben").format(len(self.glyphs)))
                return
            hits = [g for g in self.glyphs if q in g[0] or q == g[1]]
            info.set_text(tr("{} Treffer").format(len(hits)) + (tr(" (erste 200)") if len(hits) > 200 else ""))
            for name, code in hits[:200]:
                ch = chr(int(code, 16))
                r = Adw.ActionRow(title=name, subtitle=code, activatable=True,
                                  use_markup=False)
                lbl = Gtk.Label(width_chars=2)
                lbl.set_markup(f'<span font_family="{NERD}" size="24pt">'
                               f'{GLib.markup_escape_text(ch)}</span>')
                r.add_prefix(lbl)
                r.connect("activated", lambda _r, n=name, c=ch: pick(n, c))
                lb.append(r)

        search.connect("search-changed", fill)
        fill()

        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12,
                      margin_top=12, margin_bottom=12, margin_start=12, margin_end=12)
        box.append(search)
        box.append(info)
        box.append(Gtk.ScrolledWindow(child=lb, vexpand=True))
        tv = Adw.ToolbarView(content=box)
        tv.add_top_bar(Adw.HeaderBar())
        dlg.set_child(tv)
        dlg.present(self)
        search.grab_focus()

    def on_copy_line(self, *_):
        line = f'icon = "{self.icon_name()}.svg"'
        self.get_clipboard().set_content(Gdk.ContentProvider.new_for_value(line))
        self.notify(tr("Kopiert: {}").format(line))

    # ---------- Anleitung ----------
    def on_help(self, *_):
        dlg = Adw.Dialog(title=tr("Anleitung"), content_width=520, content_height=640)
        lst = Gtk.ListBox(css_classes=["boxed-list"], valign=Gtk.Align.START,
                          selection_mode=Gtk.SelectionMode.NONE)
        for i, (title, text) in enumerate(helptext.sections(i18n.LANG)):
            exp = Adw.ExpanderRow(title=title, use_markup=False, expanded=(i == 0))
            lbl = Gtk.Label(label=text, wrap=True, xalign=0, selectable=True,
                            margin_top=10, margin_bottom=10,
                            margin_start=12, margin_end=12)
            r = Adw.ActionRow()
            r.set_child(lbl)
            exp.add_row(r)
            lst.append(exp)
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, margin_top=12,
                      margin_bottom=12, margin_start=12, margin_end=12)
        box.append(lst)
        tv = Adw.ToolbarView(content=Gtk.ScrolledWindow(child=box, vexpand=True))
        tv.add_top_bar(Adw.HeaderBar())
        dlg.set_child(tv)
        dlg.present(self)

    # ---------- Über ----------
    def on_about(self, *_):
        dlg = Adw.Dialog(title="About", content_width=420, content_height=560)

        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6,
                      margin_top=24, margin_bottom=24, margin_start=18, margin_end=18)

        box.append(Gtk.Image(icon_name="applications-graphics", pixel_size=96,
                             margin_bottom=6))
        box.append(Gtk.Label(label="T2 DFR Creator", css_classes=["title-1"]))
        box.append(Gtk.Label(label=f"v{VERSION}", css_classes=["dim-label"]))
        box.append(Gtk.Label(label="by mordu"))
        box.append(Gtk.LinkButton(uri=WIKI, label="wiki.mordulab.bid",
                                  halign=Gtk.Align.CENTER, margin_bottom=12))

        def item(title, text):
            exp = Adw.ExpanderRow(title=title)
            lbl = Gtk.Label(label=text, wrap=True, xalign=0, selectable=True,
                            margin_top=10, margin_bottom=10,
                            margin_start=12, margin_end=12)
            r = Adw.ActionRow()
            r.set_child(lbl)
            exp.add_row(r)
            return exp

        lst = Gtk.ListBox(css_classes=["boxed-list"],
                          selection_mode=Gtk.SelectionMode.NONE)
        lst.append(item("What is it for?",
            "I wanted to customize the Touch Bar of my MacBook Pro A2251 "
            "(KAIT2EN on Fedora) without relying on websites that charge "
            "money for SVG creator services.\n\n"
            "T2 DFR Creator turns images (PNG, JPG, ...) or text, symbols and "
            "Nerd Font glyphs into minimal, white 24x24 SVG icons for "
            "kait2en-touchbar."))
        lst.append(item("Built with",
            "Python 3\nGTK 4 / Libadwaita (PyGObject)\nPillow\n"
            "potrace (bitmap tracing)\nlibrsvg (preview)\n"
            "Nerd Fonts glyph database"))
        lst.append(item("License",
            "GPL-3.0-or-later\n(C) 2026 mordu646\n"
            "Based on KAIT2EN (https://github.com/kaiT2en/KaiT2en-Fedora)\n\n"
            "potrace (c) Peter Selinger, GPL-2.0"))
        lst.append(item("Imprint",
            "mordu\nhttps://wiki.mordulab.bid"))
        lst.append(item("System info",
            f"DFR Creator {VERSION}\n"
            f"Python {platform.python_version()}\n"
            f"GTK {Gtk.get_major_version()}.{Gtk.get_minor_version()}.{Gtk.get_micro_version()}\n"
            f"Libadwaita {Adw.get_major_version()}.{Adw.get_minor_version()}.{Adw.get_micro_version()}\n"
            f"Kernel {platform.release()}"))
        box.append(lst)

        sc = Gtk.ScrolledWindow(vexpand=True)
        sc.set_child(box)
        tv = Adw.ToolbarView()
        tv.add_top_bar(Adw.HeaderBar())
        tv.set_content(sc)
        dlg.set_child(tv)
        dlg.present(self)

    def on_lang(self, action, param):
        lang = param.get_string()
        if lang == i18n.LANG:
            return
        i18n.set_lang(lang)
        Win(self.get_application()).present()
        self.destroy()

    # ---------- Logik ----------
    def notify(self, msg):
        self.toast.add_toast(Adw.Toast(title=GLib.markup_escape_text(msg), timeout=3))

    def icon_name(self):
        n = re.sub(r"[^A-Za-z0-9_-]", "_", self.name.get_text().strip())
        return n or "icon"

    def schedule(self, *_):
        if self._pending:
            GLib.source_remove(self._pending)
        self._pending = GLib.timeout_add(200, self.render)

    def render(self):
        self._pending = 0
        try:
            if self.stack.get_visible_child_name() == "image":
                if not self.src:
                    return False
                svg = raster_to_svg(self.src, int(self.thr.get_value()),
                                    self.inv.get_active(), self.pad.get_value(),
                                    int(self.turd.get_value()),
                                    size_of(self.isize))
            else:
                txt = parse_glyph(self.text.get_text())
                if not txt:
                    return False
                with tempfile.TemporaryDirectory() as td:
                    p = Path(td) / "t.png"
                    text_to_png(txt, self.current_font(), p)
                    svg = raster_to_svg(p, 128, False, self.tpad.get_value(), 2,
                                        size_of(self.tsize))
            self.svg = svg
            self.big.set_paintable(svg_to_texture(svg, 240))
            self.small.set_paintable(svg_to_texture(svg, 48))
        except Exception as e:
            self.notify(tr("Fehler: ") + f"{e}")
        return False

    def on_open(self, _b):
        f = Gtk.FileFilter(name=tr("Bilder"))
        f.add_mime_type("image/*")
        filters = Gio.ListStore.new(Gtk.FileFilter)
        filters.append(f)
        Gtk.FileDialog(title=tr("Bild öffnen"), filters=filters).open(self, None, self._opened)

    def _opened(self, dlg, res):
        try:
            file = dlg.open_finish(res)
        except GLib.Error:
            return
        self.src = file.get_path()
        self.file_row.set_subtitle(Path(self.src).name)
        if not self.name.get_text():
            self.name.set_text(Path(self.src).stem)
        self.schedule()

    def on_save(self, _b):
        if not self.svg:
            return self.notify(tr("Noch kein SVG erzeugt"))
        Gtk.FileDialog(title=tr("SVG speichern"),
                       initial_name=f"{self.icon_name()}.svg").save(self, None, self._saved)

    def _saved(self, dlg, res):
        try:
            f = dlg.save_finish(res)
        except GLib.Error:
            return
        Path(f.get_path()).write_text(self.svg)
        self.notify(tr("Gespeichert: ") + f"{f.get_path()}")

    def on_edit_config(self, _b):
        cfg = CONFIG_DIR / "keys.toml"
        try:
            if not cfg.exists():
                cfg.parent.mkdir(parents=True, exist_ok=True)
                cfg.write_text(KEYS_TEMPLATE)
            Gio.AppInfo.launch_default_for_uri(cfg.as_uri(), None)
        except (OSError, GLib.Error) as e:
            self.notify(tr("Fehler: ") + f"{e}")

    def on_restart(self, _b):
        r = subprocess.run(["systemctl", "--user", "restart", "kait2en-touchbar"],
                           capture_output=True, text=True)
        if r.returncode == 0:
            return self.notify(tr("Touch Bar neu gestartet"))
        if "not found" in r.stderr:
            return self.notify(tr("kait2en-touchbar ist nicht installiert"))
        self.notify(tr("Fehler: ") + f"{r.stderr.strip()[:120]}")

    def on_install(self, _b):
        if not self.svg:
            return self.notify(tr("Noch kein SVG erzeugt"))
        data = self.svg.encode()
        if len(data) > MAX_SVG:
            return self.notify(tr("SVG größer als 256 KiB"))
        name = f"{self.icon_name()}.svg"
        dest = CONFIG_DIR / "icons" / name
        try:
            dest.parent.mkdir(parents=True, exist_ok=True)
            tmp = dest.with_name(name + ".tmp")
            tmp.write_bytes(data)
            tmp.replace(dest)
        except OSError as e:
            return self.notify(tr("Fehler: ") + f"{e}")
        Gdk.Display.get_default().get_clipboard().set(f'icon = "{name}"')
        self.notify(tr("Installiert: ") + name)


class App(Adw.Application):
    def __init__(self):
        super().__init__(application_id="org.t2dfrcreator.gtk")

    def do_startup(self):
        Adw.Application.do_startup(self)
        self.set_accels_for_action("win.help", ["F1"])
        self.set_accels_for_action("win.fonts", ["<Ctrl>f"])
        self.set_accels_for_action("win.glyphs", ["<Ctrl>g"])

    def do_activate(self):
        (self.props.active_window or Win(self)).present()


def main():
    return App().run(None)


if __name__ == "__main__":
    sys.exit(main())
