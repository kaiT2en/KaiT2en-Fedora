# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 mordu646 <dwaldecker@pm.me>
import re
import xml.etree.ElementTree as ET

SVG_NS = "http://www.w3.org/2000/svg"
ET.register_namespace("", SVG_NS)
WHITE = "#ffffff"
ROOT_ATTRS = ("fill", "stroke", "stroke-width", "stroke-linecap", "stroke-linejoin")
SKIP_TAGS = ("title", "desc", "metadata")


def _viewbox(root):
    vb = root.get("viewBox")
    if vb:
        return tuple(float(v) for v in re.split(r"[\s,]+", vb.strip()))
    num = lambda v: float(re.sub(r"[^\d.]", "", v or "24") or 24)
    return 0.0, 0.0, num(root.get("width")), num(root.get("height"))


def _recolor(el):
    for attr in ("fill", "stroke"):
        val = el.get(attr)
        if val is not None and val.lower() not in ("none", "transparent"):
            el.set(attr, WHITE)
    style = el.get("style")
    if style:
        el.set("style", re.sub(r"(fill|stroke)\s*:\s*(?!none)[^;]+", rf"\1:{WHITE}", style))


def normalize(svg_text: str) -> str:
    src = ET.fromstring(svg_text)
    x, y, w, h = _viewbox(src)
    s = 24 / max(w, h)
    dx, dy = (24 - w * s) / 2, (24 - h * s) / 2

    out = ET.Element(f"{{{SVG_NS}}}svg",
                     {"viewBox": "0 0 24 24", "width": "48", "height": "48"})
    for attr in ROOT_ATTRS:
        if attr in src.attrib:
            out.set(attr, src.get(attr))
    if out.get("fill", "").lower() != "none":
        out.set("fill", WHITE)          # Fill-Icon (Material)
    _recolor(out)                        # Stroke-Icon (Lucide): currentColor → weiß

    g = ET.SubElement(out, f"{{{SVG_NS}}}g")
    if (x, y, w, h) != (0, 0, 24, 24):
        g.set("transform",
              f"translate({dx:g} {dy:g}) scale({s:g}) translate({-x:g} {-y:g})")

    for child in list(src):
        if child.tag.split("}")[-1] in SKIP_TAGS:
            continue
        for el in child.iter():
            _recolor(el)
        g.append(child)

    return ET.tostring(out, encoding="unicode")
