# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 mordu646 <dwaldecker@pm.me>
"""Startpunkt: setzt den stabilen Renderer und startet die GUI."""
import os
import sys


def main():
    os.environ.setdefault("GSK_RENDERER", "cairo")
    from .creator import main as run
    return run()


if __name__ == "__main__":
    sys.exit(main())
