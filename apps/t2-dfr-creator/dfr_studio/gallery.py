# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 mordu646 <dwaldecker@pm.me>
"""Icon-Galerie: eigene Icons ansehen, umbenennen, exportieren, löschen."""
import subprocess
import threading
from pathlib import Path

import gi
gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, Gdk, Gio, GLib, Gtk, Pango

from . import keys
from .i18n import tr

CSS = """
.icon-tile { background: #000; border-radius: 10px; padding: 14px; }
.icon-preview { background: #000; border-radius: 12px; padding: 24px; }
"""
TILE, PREVIEW = 48, 192     # Kantenlänge in px, gerendert wird doppelt (HiDPI)


def texture(path, size):
    """Icon auf der Touch Bar: weiß auf schwarz. None, wenn die Datei defekt ist."""
    try:
        png = subprocess.run(
            ["rsvg-convert", "-a", "-w", str(size), "-h", str(size), str(path)],
            capture_output=True, check=True).stdout
        return Gdk.Texture.new_from_bytes(GLib.Bytes.new(png))
    except (GLib.Error, OSError, subprocess.CalledProcessError):
        return None


def _picture(size, css):
    pic = Gtk.Picture(content_fit=Gtk.ContentFit.CONTAIN)
    pic.set_size_request(size, size)
    box = Gtk.Box(halign=Gtk.Align.CENTER, css_classes=[css])
    box.append(pic)
    return pic, box


# ---------- Reiter ----------

class Gallery:
    """`page` ist der Inhalt des Reiters, `details` steht rechts daneben."""

    def __init__(self, win):
        self.win = win
        self.icons = []
        self.keys = None        # None: keys.toml nicht lesbar
        self.used = set()
        self.filter = "all"
        self.icon = None
        self._run = 0           # verwirft Vorschaubilder eines älteren refresh()

        css = Gtk.CssProvider()
        css.load_from_data(CSS, -1)
        Gtk.StyleContext.add_provider_for_display(
            Gdk.Display.get_default(), css, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
        self.page = self._page()
        self.details = self._details()

    def _page(self):
        self.search = Gtk.SearchEntry(placeholder_text=tr("Icon suchen…"), hexpand=True)
        self.search.connect("search-changed", self._filter_changed)
        new = Gtk.Button(label=tr("+ Neues Icon"))
        new.connect("clicked", lambda *_: self.win.stack.set_visible_child_name("image"))
        top = Gtk.Box(spacing=12)
        top.append(self.search)
        top.append(new)

        filters = Gtk.Box(css_classes=["linked"])
        first = None
        self.filter_btns = {}
        for key in ("all", "used", "unused"):
            b = Gtk.ToggleButton(group=first, active=first is None)
            first = first or b
            b.connect("toggled", self._filter_toggled, key)
            filters.append(b)
            self.filter_btns[key] = b

        self.flow = Gtk.FlowBox(homogeneous=True, valign=Gtk.Align.START,
                                min_children_per_line=4, max_children_per_line=12,
                                row_spacing=6, column_spacing=6)
        self.flow.set_filter_func(lambda c: self._visible(c.icon))
        self.flow.connect("selected-children-changed", self._selected)
        self.empty = Adw.StatusPage(icon_name="image-x-generic-symbolic",
                                    title=tr("Keine Icons gefunden"))
        self.results = Gtk.Stack(vexpand=True)
        self.results.add_named(Gtk.ScrolledWindow(
            child=self.flow, hscrollbar_policy=Gtk.PolicyType.NEVER), "grid")
        self.results.add_named(self.empty, "empty")

        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12,
                      margin_start=12, margin_end=12)
        for w in (top, filters, self.results):
            box.append(w)
        return box

    def _details(self):
        self.big, preview = _picture(PREVIEW, "icon-preview")
        self.title = Gtk.Label(css_classes=["title-3"], wrap=True, max_width_chars=22,
                               wrap_mode=Pango.WrapMode.WORD_CHAR)
        self.info = Gtk.Label(css_classes=["dim-label"], wrap=True, max_width_chars=26,
                              justify=Gtk.Justification.CENTER,
                              wrap_mode=Pango.WrapMode.WORD_CHAR)
        self.rename_btn = Gtk.Button(label=tr("Umbenennen…"))
        self.rename_btn.connect("clicked", self.on_rename)
        self.export_btn = Gtk.Button(label=tr("Exportieren…"))
        self.export_btn.connect("clicked", self.on_export)
        self.delete_btn = Gtk.Button(label=tr("Löschen…"), css_classes=["destructive-action"])
        self.delete_btn.connect("clicked", self.on_delete)
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12,
                      valign=Gtk.Align.START, hexpand=True)
        for w in (preview, self.title, self.info,
                  self.rename_btn, self.export_btn, self.delete_btn):
            box.append(w)
        self.content = box
        # Eigene Hülle: ein unsichtbares Kind würde der Gtk.Stack rechts abwählen
        outer = Gtk.Box()
        outer.append(box)
        return outer

    # ---------- Laden ----------
    def refresh(self, select=None):
        """Ordner und keys.toml neu einlesen; select: Name, der ausgewählt werden soll."""
        select = select or (self.icon.stem if self.icon else None)
        try:
            self.keys = keys.load()[1]
        except (OSError, ValueError):   # auch TOML- und UTF-8-Fehler
            self.keys = None
        self.icons = keys.scan()
        self.used = {i.stem for i in self.icons if self.keys and keys.users(self.keys, i.stem)}
        n, used = len(self.icons), len(self.used)
        for key, label, count in (("all", "Alle", n), ("used", "In Benutzung", used),
                                  ("unused", "Unbenutzt", n - used)):
            self.filter_btns[key].set_label(f"{tr(label)} ({count})")
            self.filter_btns[key].set_sensitive(key == "all" or self.keys is not None)
        if self.keys is None:
            self.filter_btns["all"].set_active(True)

        self.icon = None
        self.flow.remove_all()
        tiles = []
        for icon in self.icons:
            pic, frame = _picture(TILE, "icon-tile")
            box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6,
                          margin_top=6, margin_bottom=6)
            box.append(frame)
            box.append(Gtk.Label(label=icon.stem, ellipsize=Pango.EllipsizeMode.MIDDLE,
                                 max_width_chars=11, css_classes=["caption"]))
            child = Gtk.FlowBoxChild(child=box, tooltip_text=icon.name)
            child.icon = icon
            self.flow.append(child)
            tiles.append((icon, pic))
        self._update_empty()
        self._select(select)

        self._run += 1
        threading.Thread(target=self._load_tiles, args=(self._run, tiles), daemon=True).start()

    def _load_tiles(self, run, tiles):
        def show(pic, tex):
            if run == self._run:
                pic.set_paintable(tex)
            return False

        for path, pic in tiles:
            if run != self._run:
                return
            GLib.idle_add(show, pic, texture(path, TILE * 2))

    # ---------- Filter und Auswahl ----------
    def _visible(self, icon):
        if self.search.get_text().strip().lower() not in icon.stem.lower():
            return False
        return self.filter == "all" or (icon.stem in self.used) == (self.filter == "used")

    def _filter_toggled(self, btn, key):
        if btn.get_active():
            self.filter = key
            self._filter_changed()

    def _filter_changed(self, *_):
        self.flow.invalidate_filter()
        self._update_empty()
        self._select(self.icon.stem if self.icon else None)

    def _update_empty(self):
        any_visible = any(map(self._visible, self.icons))
        self.results.set_visible_child_name("grid" if any_visible else "empty")

    def _select(self, name):
        """Icon `name` auswählen, sonst das erste sichtbare."""
        children = []
        i = 0
        while (c := self.flow.get_child_at_index(i)):
            if self._visible(c.icon):
                children.append(c)
            i += 1
        child = next((c for c in children if c.icon.stem == name),
                     children[0] if children else None)
        if child:
            self.flow.select_child(child)
        else:
            self.flow.unselect_all()
        self._selected()

    def _selected(self, *_):
        sel = self.flow.get_selected_children()
        icon = sel[0].icon if sel else None
        if icon and icon == self.icon:
            return
        self.icon = icon
        self.content.set_visible(icon is not None)
        if not icon:
            return
        tex = texture(icon, PREVIEW * 2)
        self.big.set_paintable(tex)
        self.title.set_label(icon.name)

        lines = []
        if tex is None:
            lines.append(tr("⚠ Datei nicht lesbar"))
        elif icon.stat().st_size > keys.MAX_SVG:
            lines.append(tr("⚠ Größer als 256 KiB, wird nicht angezeigt"))
        if self.keys is None:
            lines.append(tr("keys.toml nicht lesbar"))
        else:
            used = self._users(icon)
            lines += [tr("Genutzt von:"), *used] if used else [tr("Von keiner Taste genutzt")]
        valid = keys.ICON_RE.fullmatch(icon.stem) is not None
        if not valid:
            lines.append(tr("Name enthält Sonderzeichen, bitte umbenennen"))
        self.info.set_label("\n".join(lines))
        self.rename_btn.set_sensitive(self.keys is not None)

    def _users(self, icon):
        return [tr("Taste {} ({})").format(i, label)
                for i, label in keys.users(self.keys or [], icon.stem)]

    # ---------- Aktionen ----------
    def on_rename(self, _b):
        icon = self.icon
        entry = Adw.EntryRow(title=tr("Neuer Name"), text=icon.stem, activates_default=True)
        lst = Gtk.ListBox(css_classes=["boxed-list"], selection_mode=Gtk.SelectionMode.NONE)
        lst.append(entry)
        hint = Gtk.Label(css_classes=["error"], wrap=True, visible=False)
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
        box.append(lst)
        box.append(hint)

        body = tr("keys.toml wird mit angepasst.") if icon.stem in self.used else ""
        dlg = Adw.AlertDialog(heading=tr("{} umbenennen").format(icon.name),
                              body=body, extra_child=box)
        dlg.add_response("cancel", tr("Abbrechen"))
        dlg.add_response("ok", tr("Umbenennen"))
        dlg.set_response_appearance("ok", Adw.ResponseAppearance.SUGGESTED)
        dlg.set_default_response("ok")

        def new_name():
            return entry.get_text().strip().removesuffix(".svg")

        def check(*_):
            new = new_name()
            msg = ""
            if new and not keys.ICON_RE.fullmatch(new):
                msg = tr("Erlaubt sind Buchstaben ohne Umlaute, Ziffern, . _ und -")
            elif new != icon.stem and icon.with_name(new + ".svg").exists():
                msg = tr("Den Namen gibt es schon")
            hint.set_label(msg)
            hint.set_visible(bool(msg))
            dlg.set_response_enabled("ok", bool(new) and new != icon.stem and not msg)

        def answer(_d, response):
            if response != "ok":
                return
            new = new_name()
            try:
                keys.rename(icon.stem, new)
            except FileExistsError:
                return self.win.notify(tr("Den Namen gibt es schon"))
            except OSError as e:
                self.win.notify(tr("Fehler: ") + str(e)[:160])
            except ValueError:
                self.win.notify(tr("keys.toml konnte nicht angepasst werden, nichts geändert"))
            else:
                self.win.notify(tr("Umbenannt: {} → {}").format(icon.stem, new))
                return self.refresh(select=new)
            self.refresh()

        entry.connect("changed", check)
        dlg.connect("response", answer)
        check()
        dlg.present(self.win)
        entry.grab_focus()

    def on_delete(self, _b):
        icon = self.icon
        used = self._users(icon)
        body = []
        if used:
            body += [tr("Das Icon wird noch genutzt von:"), *used, "",
                     tr("Dort steht danach die Beschriftung der Taste.")]
        body.append(tr("Das Icon kommt in den Papierkorb."))
        dlg = Adw.AlertDialog(heading=tr("{} löschen?").format(icon.name),
                              body="\n".join(body))
        dlg.add_response("cancel", tr("Abbrechen"))
        dlg.add_response("ok", tr("Trotzdem löschen") if used else tr("Löschen"))
        dlg.set_response_appearance("ok", Adw.ResponseAppearance.DESTRUCTIVE)
        dlg.set_default_response("cancel")

        def answer(_d, response):
            if response != "ok":
                return
            try:
                Gio.File.new_for_path(str(icon)).trash(None)
            except GLib.Error as e:
                self.win.notify(tr("Fehler: ") + e.message[:160])
            else:
                self.win.notify(tr("In den Papierkorb verschoben: ") + icon.name)
            self.refresh()

        dlg.connect("response", answer)
        dlg.present(self.win)

    def on_export(self, _b):
        icon = self.icon

        def saved(dlg, res):
            try:
                target = dlg.save_finish(res).get_path()
            except GLib.Error:
                return
            try:
                Path(target).write_bytes(icon.read_bytes())
            except (OSError, TypeError) as e:
                return self.win.notify(tr("Fehler: ") + str(e)[:160])
            self.win.notify(tr("Gespeichert: ") + target)

        Gtk.FileDialog(title=tr("Icon exportieren"),
                       initial_name=icon.name).save(self.win, None, saved)
