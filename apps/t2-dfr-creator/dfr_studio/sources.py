# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 mordu646 <dwaldecker@pm.me>
import json
import os
import urllib.request
from pathlib import Path

SOURCES = {
    "material": ("@material-symbols/svg-400", "/outlined/"),
    "lucide": ("lucide-static", "/icons/"),
}
API = "https://data.jsdelivr.com/v1/packages/npm"
CDN = "https://cdn.jsdelivr.net/npm"
CACHE = Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) / "dfr-studio"


def _get(url: str) -> bytes:
    req = urllib.request.Request(url, headers={"User-Agent": "dfr-studio"})
    with urllib.request.urlopen(req, timeout=20) as r:
        return r.read()


def _index(source: str) -> dict:
    f = CACHE / f"{source}.json"
    if f.exists():
        return json.loads(f.read_text())
    pkg, prefix = SOURCES[source]
    ver = json.loads(_get(f"{API}/{pkg}/resolved"))["version"]
    files = json.loads(_get(f"{API}/{pkg}@{ver}?structure=flat"))["files"]
    names = sorted(
        e["name"][len(prefix):-4]
        for e in files
        if e["name"].startswith(prefix) and e["name"].endswith(".svg")
    )
    data = {"version": ver, "names": names}
    CACHE.mkdir(parents=True, exist_ok=True)
    f.write_text(json.dumps(data))
    return data


def search(query: str, limit: int = 300) -> list[tuple[str, str]]:
    q = query.lower().strip().replace(" ", "_")
    hits = []
    for source in SOURCES:
        for name in _index(source)["names"]:
            n = name.replace("-", "_")
            if q in n:
                rank = 0 if n == q else 1 if n.startswith(q) else 2
                hits.append((rank, len(name), source, name))
    hits.sort()
    return [(s, n) for _, _, s, n in hits[:limit]]


def fetch(source: str, name: str) -> str:
    f = CACHE / source / f"{name}.svg"
    if f.exists():
        return f.read_text()
    pkg, prefix = SOURCES[source]
    ver = _index(source)["version"]
    svg = _get(f"{CDN}/{pkg}@{ver}{prefix}{name}.svg").decode()
    f.parent.mkdir(parents=True, exist_ok=True)
    f.write_text(svg)
    return svg
