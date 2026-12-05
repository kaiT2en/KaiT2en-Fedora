# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 mordu646 <dwaldecker@pm.me>
"""Rasterbild (PNG/JPG/...) -> normiertes weißes 24x24-SVG für kait2en-touchbar."""
import argparse
import re
import subprocess
import tempfile
from pathlib import Path

from PIL import Image, ImageOps

VIEW = 24.0


def _f(x: float) -> str:
    return f"{x:.4f}".rstrip("0").rstrip(".")


def raster_to_svg(src, threshold=128, invert=False, padding=2.0, turdsize=2,
                  size=24) -> str:
    img = Image.open(src)

    # Transparenz auf Weiß legen
    if img.mode in ("RGBA", "LA", "P"):
        img = img.convert("RGBA")
        bg = Image.new("RGBA", img.size, (255, 255, 255, 255))
        img = Image.alpha_composite(bg, img)

    gray = img.convert("L")
    if invert:
        gray = ImageOps.invert(gray)

    # potrace vektorisiert SCHWARZE Pixel = Motiv
    bw = gray.point(lambda p: 0 if p < threshold else 255).convert("1")

    # Auf Motiv zuschneiden
    bbox = ImageOps.invert(bw.convert("L")).getbbox()
    if not bbox:
        raise ValueError("Kein Motiv gefunden – Schwellwert ändern oder --invert nutzen.")
    bw = bw.crop(bbox)
    w, h = bw.size

    with tempfile.TemporaryDirectory() as td:
        pbm, out = Path(td) / "in.pbm", Path(td) / "out.svg"
        bw.save(pbm)
        subprocess.run(
            ["potrace", "-b", "svg", "--flat", "-r", "72", "-u", "1",
             "-t", str(turdsize), "-o", str(out), str(pbm)],
            check=True,
        )
        raw = out.read_text()

    inner = re.search(r'<g transform="([^"]+)"', raw)
    paths = re.findall(r'<path[^>]*?\bd="([^"]+)"', raw, re.S)
    if not inner or not paths:
        raise RuntimeError("potrace-Ausgabe konnte nicht gelesen werden.")
    d = " ".join(" ".join(p.split()) for p in paths)

    # Motiv (w x h Pixel) mittig in 24x24 mit Rand einpassen
    size = int(size)
    pad = padding * size / VIEW  # Rand skaliert mit der Größe
    avail = size - 2 * pad
    s = avail / max(w, h)
    ox = (size - w * s) / 2
    oy = (size - h * s) / 2

    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size} {size}" '
        f'width="{size}" height="{size}" fill="#ffffff">\n'
        f'  <g transform="translate({_f(ox)} {_f(oy)}) scale({_f(s)})">\n'
        f'    <g transform="{inner.group(1)}">\n'
        f'      <path d="{d}"/>\n'
        '    </g>\n  </g>\n</svg>\n'
    )


def main():
    ap = argparse.ArgumentParser(description="Bild -> Touch-Bar-SVG")
    ap.add_argument("input")
    ap.add_argument("output")
    ap.add_argument("-t", "--threshold", type=int, default=128)
    ap.add_argument("-i", "--invert", action="store_true",
                    help="wenn das Motiv HELL auf dunklem Grund ist")
    ap.add_argument("-p", "--padding", type=float, default=2.0)
    ap.add_argument("-s", "--size", type=int, default=24,
                    help="Kantenlänge in px (24, 32, 48, 64, 96, 128)")
    ap.add_argument("--turd", type=int, default=2, help="Flecken-Filter (Pixel)")
    a = ap.parse_args()
    svg = raster_to_svg(a.input, a.threshold, a.invert, a.padding, a.turd, a.size)
    Path(a.output).write_text(svg)
    print(f"geschrieben: {a.output}")


if __name__ == "__main__":
    main()
