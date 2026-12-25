# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 mordu646 <dwaldecker@pm.me>
"""Icons und keys.toml von kait2en-touchbar (ohne GUI, ohne Root)."""
import os
import re
import tempfile
import tomllib
from pathlib import Path

CONFIG_DIR = Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "kait2en-touchbar"
KEYS_FILE = CONFIG_DIR / "keys.toml"
ICON_DIR = CONFIG_DIR / "icons"
MAX_SVG = 256 * 1024
# Gleiche Regel wie icon_name() in apps/t2-touchbar/src/keys.rs
ICON_RE = re.compile(r"[A-Za-z0-9_-][A-Za-z0-9._-]*")


def write_atomic(path: Path, data: bytes):
    """Ersetzt path in einem Schritt; ein Symlink (Dotfiles) bleibt erhalten."""
    path = path.resolve()
    fd, tmp = tempfile.mkstemp(prefix=f".{path.name}.", dir=path.parent)
    try:
        with open(fd, "wb") as f:
            f.write(data)
        os.chmod(tmp, path.stat().st_mode & 0o777 if path.exists() else 0o644)
        os.replace(tmp, path)
    except BaseException:
        Path(tmp).unlink(missing_ok=True)
        raise


def scan():
    """Alle Icons im Ordner, alphabetisch."""
    return sorted(ICON_DIR.glob("[!.]*.svg"), key=lambda p: p.name.lower())


def load():
    """(Text, Tasten) aus keys.toml. Fehlt die Datei, gibt es keine Tasten."""
    try:
        text = KEYS_FILE.read_bytes().decode()
    except FileNotFoundError:
        return "", []
    keys = tomllib.loads(text).get("key", [])
    if not isinstance(keys, list) or not all(isinstance(k, dict) for k in keys):
        raise ValueError("key: [[key]] expected")
    return text, keys


def _stem(value):
    return value.strip().removesuffix(".svg") if isinstance(value, str) else None


def users(keys, name):
    """[(Nummer, Label)] der Tasten, die das Icon nutzen."""
    return [(i, str(k.get("label", ""))) for i, k in enumerate(keys, 1)
            if _stem(k.get("icon")) == name]


def replace_icon(text, old, new):
    """keys.toml-Text mit umbenanntem Icon; Kommentare und Rest bleiben unverändert."""
    want = tomllib.loads(text)
    for k in want.get("key", []):
        if _stem(k.get("icon")) == old:
            k["icon"] = f"{new}.svg"
    pattern = re.compile(
        rf"""^([^#\n]*?\bicon["']?[ \t]*=[ \t]*)(["'])[ \t]*{re.escape(old)}(?:\.svg)?[ \t]*\2""",
        re.M)
    out = pattern.sub(rf"\g<1>\g<2>{new}.svg\g<2>", text)
    # Ungewöhnliche Schreibweise: lieber nichts ändern als etwas Falsches
    if tomllib.loads(out) != want:
        raise ValueError("keys.toml")
    return out


def rename(old, new):
    """Icon umbenennen und keys.toml anpassen. Überschreibt kein vorhandenes Icon."""
    src, dst = ICON_DIR / f"{old}.svg", ICON_DIR / f"{new}.svg"
    text, keys = load()
    changed = replace_icon(text, old, new) if users(keys, old) else None
    if os.path.lexists(dst):
        raise FileExistsError(dst.name)
    src.rename(dst)
    if changed is not None:
        try:
            write_atomic(KEYS_FILE, changed.encode())
        except OSError:
            dst.rename(src)
            raise
