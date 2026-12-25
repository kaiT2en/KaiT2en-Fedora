# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 mordu646 <dwaldecker@pm.me>
"""Mehrere Bilder nacheinander in einzelne SVG-Dateien umwandeln (ohne GTK)."""
import re
from pathlib import Path

from PIL import Image, UnidentifiedImageError

from .vectorize import raster_to_svg


def safe_name(name: str) -> str:
    """Name, den kait2en-touchbar akzeptiert (ohne .svg)."""
    return re.sub(r"[^A-Za-z0-9_-]", "_", name.strip()) or "icon"


def is_image(path) -> bool:
    """False, wenn Pillow das Format nicht kennt oder es keine Datei ist."""
    try:
        with Image.open(path):
            return True
    except (UnidentifiedImageError, IsADirectoryError):
        return False
    except Exception:
        return True  # Bild erkannt, aber defekt/unlesbar: Fehler kommt beim Umwandeln


def write_new(folder: Path, stem: str, svg: str) -> Path:
    """Schreibt <stem>.svg, bei Namensgleichheit <stem>-2.svg usw."""
    n = 1
    while True:
        out = folder / (f"{stem}.svg" if n == 1 else f"{stem}-{n}.svg")
        try:
            with open(out, "x", encoding="utf-8") as f:
                f.write(svg)
            return out
        except FileExistsError:
            n += 1


def convert_all(paths, folder, *opts):
    """opts wie bei raster_to_svg. Gibt (geschriebene Pfade, [(Dateiname, Fehler)]) zurück."""
    done, failed = [], []
    for p in map(Path, paths):
        try:
            svg = raster_to_svg(p, *opts)
            done.append(write_new(Path(folder), safe_name(p.stem), svg))
        except Exception as e:
            failed.append((p.name, str(e)))
    return done, failed
