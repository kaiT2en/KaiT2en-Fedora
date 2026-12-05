# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 mordu646 <dwaldecker@pm.me>
"""Einfache Übersetzung DE -> EN für DFR Creator."""
import json
import locale
import os
from pathlib import Path

SETTINGS = Path.home() / ".config/dfr-creator/settings.json"

EN = {
    "Bild → SVG": "Image → SVG",
    "Text/Glyph → SVG": "Text/Glyph → SVG",
    "Glyphen suchen…": "Search glyphs…",
    "Schriften verwalten…": "Manage fonts…",
    "Über T2 DFR Creator": "About T2 DFR Creator",
    "Sprache": "Language",
    "Menü": "Menu",
    "In Touch Bar übernehmen": "Add to Touch Bar",
    "SVG größer als 256 KiB": "SVG larger than 256 KiB",
    "keys.toml bearbeiten": "Edit keys.toml",
    "Touch Bar neu starten": "Restart Touch Bar",
    "Bild vektorisieren": "Vectorize image",
    "PNG, JPG, … – dunkles Motiv auf hellem Grund": "PNG, JPG, … – dark motif on light background",
    "Öffnen…": "Open…",
    "Datei": "File",
    "keine Datei gewählt": "no file selected",
    "Schwellwert": "Threshold",
    "Invertieren": "Invert",
    "Motiv ist hell auf dunklem Grund": "Motif is light on dark background",
    "Rand": "Padding",
    "Größe": "Size",
    "Kantenlänge des SVG": "Edge length of the SVG",
    "Flecken-Filter": "Speckle filter",
    "Text, Symbol oder Nerd-Font-Glyph": "Text, symbol or Nerd Font glyph",
    "z. B. „A“, „⏻“, ein Nerd-Font-Zeichen oder Code wie f4bc":
        "e.g. “A”, “⏻”, a Nerd Font character or code like f4bc",
    "Text / Glyph": "Text / Glyph",
    "Schrift": "Font",
    "{} installieren": "Install {}",
    "Schriften vom System hinzufügen/entfernen": "Add/remove system fonts",
    "Fett": "Bold",
    "Glyphen suchen": "Search glyphs",
    "Nerd-Font-Glyphen": "Nerd Font glyphs",
    "Suchen, anklicken, fertig (Strg+G)": "Search, click, done (Ctrl+G)",
    "Touch-Bar-Größe": "Touch Bar size",
    "Icon-Name": "Icon name",
    "Speichern unter…": "Save as…",
    "Schriften verwalten": "Manage fonts",
    "Schrift suchen…": "Search font…",
    "Aktivierte Schriften erscheinen im Dropdown.": "Enabled fonts appear in the dropdown.",
    "Mindestens eine Schrift muss bleiben": "At least one font must remain",
    "Lade {} …": "Downloading {} …",
    "Download fehlgeschlagen: ": "Download failed: ",
    "{} installiert": "{} installed",
    "Lade Glyph-Liste …": "Downloading glyph list …",
    "z. B. cpu, wifi, volume, f4bc …": "e.g. cpu, wifi, volume, f4bc …",
    "{} fehlt – über ⬇ installieren": "{} missing – install via ⬇",
    "{} Glyphen – mind. 2 Zeichen eingeben": "{} glyphs – type at least 2 characters",
    "{} Treffer": "{} matches",
    " (erste 200)": " (first 200)",
    "Fehler: ": "Error: ",
    "Noch kein SVG erzeugt": "No SVG created yet",
    "Bilder": "Images",
    "Bild öffnen": "Open image",
    "SVG speichern": "Save SVG",
    "Gespeichert: ": "Saved: ",
    "Touch Bar neu gestartet": "Touch Bar restarted",
    "kait2en-touchbar ist nicht installiert": "kait2en-touchbar is not installed",
    "Installiert: ": "Installed: ",
    "Anleitung": "Guide",
    "config.toml-Zeile kopieren": "Copy config.toml line",
    "Kopiert: {}": "Copied: {}",
}


def _system_lang() -> str:
    loc = os.environ.get("LANG") or (locale.getlocale()[0] or "")
    return "de" if loc.lower().startswith("de") else "en"


def _load() -> str:
    try:
        lang = json.loads(SETTINGS.read_text()).get("lang")
        if lang in ("de", "en"):
            return lang
    except Exception:
        pass
    return _system_lang()


LANG = _load()


def set_lang(lang: str):
    global LANG
    LANG = lang
    SETTINGS.parent.mkdir(parents=True, exist_ok=True)
    try:
        data = json.loads(SETTINGS.read_text())
    except Exception:
        data = {}
    data["lang"] = lang
    SETTINGS.write_text(json.dumps(data, indent=2))


def tr(s: str) -> str:
    return EN.get(s, s) if LANG == "en" else s
