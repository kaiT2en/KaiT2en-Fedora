# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 mordu646 <dwaldecker@pm.me>
"""Anleitung für T2 DFR Creator (DE/EN)."""

DE = [
("Wofür ist T2 DFR Creator?",
"Unter KAIT2EN steuert kait2en-touchbar die Touch Bar. Persönliche Tasten "
"können ein eigenes Icon haben. Das Icon ist eine SVG-Datei in "
"~/.config/kait2en-touchbar/icons/.\n\n"
"T2 DFR Creator erstellt solche Icons aus Bildern (PNG, JPG, …) oder aus "
"Text, Symbolen und Nerd-Font-Glyphen. Die Icons sind einfarbig weiß und 24×24 groß. "
"Die Touch Bar färbt sie in der eingestellten Tastenfarbe ein."),
("Warum gibt es das?",
"Eigene Touch-Bar-Icons hieß bisher: SVG suchen, per Hand anpassen, "
"an die richtige Stelle kopieren, keys.toml bearbeiten, Dienst neu starten. "
"Oder man zahlt für Online-SVG-Generatoren.\n\n"
"T2 DFR Creator erledigt alles in einem Fenster, lokal, kostenlos und ohne Root-Rechte."),
("Schnellstart",
"1. Tab wählen: Bild → SVG oder Text/Glyph → SVG\n"
"2. Motiv laden bzw. Text/Glyph eingeben – die Vorschau aktualisiert sich live\n"
"3. Icon-Name vergeben (z. B. terminal)\n"
"4. Unten: In Touch Bar übernehmen – die Zeile icon = \"<name>.svg\" "
"liegt danach in der Zwischenablage\n"
"5. Unten: keys.toml bearbeiten → Zeile bei der Taste einfügen\n"
"6. Unten: Touch Bar neu starten → fertig"),
("Bild → SVG",
"Am besten eignen sich kontrastreiche Motive, z. B. schwarz auf weiß.\n\n"
"Bild laden: Öffnen…, aus dem Dateimanager ins Fenster ziehen oder mit Strg+V einfügen.\n\n"
"Mehrere Bilder auf einmal: Zielordner wählen, jedes Bild wird mit den aktuellen "
"Einstellungen ein eigenes SVG. Vorhandene Dateien werden nicht überschrieben.\n\n"
"• Schwellwert: ab welcher Helligkeit ein Pixel zum Motiv zählt\n"
"• Invertieren: für helle Motive auf dunklem Grund\n"
"• Rand: Abstand des Motivs zum Rand\n"
"• Größe: Kantenlänge des SVG (24 px ist Standard)\n"
"• Flecken-Filter: entfernt kleine Störpixel"),
("Text/Glyph → SVG",
"Erlaubt sind Buchstaben, Zahlen, Unicode-Symbole wie ⏻ und Nerd-Font-Glyphen.\n\n"
"Glyph-Codes kannst du direkt eingeben: f4bc, U+f4bc, 0xf4bc oder \\uf4bc.\n\n"
"Mit „Glyphen suchen“ (Strg+G) durchsuchst du alle Nerd-Font-Symbole nach Namen. "
"Ein Klick übernimmt das Symbol. Über ⬇ lädt die App bei Bedarf "
"JetBrainsMono Nerd Font herunter.\n\n"
"Mit + (Strg+F) legst du fest, welche Systemschriften im Dropdown erscheinen."),
("Galerie",
"Zeigt alle Icons aus ~/.config/kait2en-touchbar/icons/. "
"Mit Suche und Filter findest du, was in keys.toml steht und was unbenutzt ist.\n\n"
"• Umbenennen: passt keys.toml automatisch mit an\n"
"• Exportieren: speichert eine Kopie der Datei\n"
"• Löschen: verschiebt das Icon in den Papierkorb, Tasten zeigen danach ihre Beschriftung\n\n"
"Änderungen erscheinen nach „Touch Bar neu starten“."),
("Icon einer Taste zuweisen",
"In ~/.config/kait2en-touchbar/keys.toml steht das Icon mit .svg, z. B.:\n\n"
"[[key]]\n"
"label = \"term\"\n"
"run = \"kgx\"\n"
"icon = \"terminal.svg\"\n\n"
"Fehlt keys.toml, legt T2 DFR Creator die Datei an. Das Icon darf "
"höchstens 256 KiB groß sein."),
("Tipps und Fehlerbehebung",
"• Icon erscheint nicht: Stimmt der Dateiname inklusive .svg? Wurde die Touch Bar neu gestartet?\n"
"• „kait2en-touchbar ist nicht installiert“: Touch Bar über das KAIT2EN-Setup installieren\n"
"• Icon ist verpixelt oder hat Flecken: Schwellwert und Flecken-Filter anpassen\n"
"• Icon ist zu klein: Rand verringern\n"
"• Grafikfehler beim Start: mit GSK_RENDERER=cairo starten"),
("Dateien und Pfade",
"~/.config/kait2en-touchbar/icons/<name>.svg – eigene Icons\n"
"~/.config/kait2en-touchbar/keys.toml – persönliche Tasten\n"
"~/.config/dfr-creator/ – Schriften und Sprache\n"
"~/.cache/dfr-creator/ – Glyph-Liste"),
]

EN = [
("What is T2 DFR Creator for?",
"On KAIT2EN, the Touch Bar is driven by kait2en-touchbar. Personal keys can "
"have their own icon. The icon is an SVG file in "
"~/.config/kait2en-touchbar/icons/.\n\n"
"T2 DFR Creator turns images (PNG, JPG, …) or text, symbols and Nerd Font glyphs "
"into such icons. The icons are monochrome white and 24×24. "
"The Touch Bar tints them with the configured key color."),
("Why does it exist?",
"Custom Touch Bar icons used to mean: hunting SVGs, editing them by hand, "
"copying them to the right place, editing keys.toml, restarting the service. "
"The alternative was paying for online SVG generators.\n\n"
"T2 DFR Creator does everything in one window: local, free, no root needed."),
("Quick start",
"1. Pick a tab: Image → SVG or Text/Glyph → SVG\n"
"2. Load an image or type text/glyph – the preview updates live\n"
"3. Enter an icon name (e.g. terminal)\n"
"4. Bottom: Add to Touch Bar – the line icon = \"<name>.svg\" "
"is then on the clipboard\n"
"5. Bottom: Edit keys.toml → paste the line into the key\n"
"6. Bottom: Restart Touch Bar → done"),
("Image → SVG",
"High-contrast motifs work best, e.g. black on white.\n\n"
"Load an image: Open…, drag it from the file manager into the window, or paste with Ctrl+V.\n\n"
"Several images at once: choose a target folder, each image becomes its own SVG "
"using the current settings. Existing files are never overwritten.\n\n"
"• Threshold: brightness at which a pixel counts as motif\n"
"• Invert: for light motifs on dark background\n"
"• Padding: space around the motif\n"
"• Size: edge length of the SVG (24 px is default)\n"
"• Speckle filter: removes small noise"),
("Text/Glyph → SVG",
"Letters, numbers, Unicode symbols like ⏻ and Nerd Font glyphs all work.\n\n"
"You can type glyph codes directly: f4bc, U+f4bc, 0xf4bc or \\uf4bc.\n\n"
"“Search glyphs” (Ctrl+G) searches all Nerd Font symbols by name. "
"One click picks a symbol. If needed, ⬇ downloads JetBrainsMono Nerd Font.\n\n"
"+ (Ctrl+F) chooses which system fonts appear in the dropdown."),
("Gallery",
"Shows every icon in ~/.config/kait2en-touchbar/icons/. "
"Search and filters show what keys.toml uses and what is unused.\n\n"
"• Rename: updates keys.toml automatically\n"
"• Export: saves a copy of the file\n"
"• Delete: moves the icon to the trash, keys then show their label\n\n"
"Changes appear after “Restart Touch Bar”."),
("Assigning the icon to a key",
"In ~/.config/kait2en-touchbar/keys.toml the icon is referenced with .svg, e.g.:\n\n"
"[[key]]\n"
"label = \"term\"\n"
"run = \"kgx\"\n"
"icon = \"terminal.svg\"\n\n"
"If keys.toml is missing, T2 DFR Creator creates it. Icons may be "
"at most 256 KiB."),
("Tips and troubleshooting",
"• Icon not shown: is the file name exact, including .svg? Did you restart the Touch Bar?\n"
"• “kait2en-touchbar is not installed”: install the Touch Bar via the KAIT2EN setup\n"
"• Icon is pixelated or speckled: adjust threshold and speckle filter\n"
"• Icon is too small: reduce padding\n"
"• Rendering glitches: start with GSK_RENDERER=cairo"),
("Files and paths",
"~/.config/kait2en-touchbar/icons/<name>.svg – custom icons\n"
"~/.config/kait2en-touchbar/keys.toml – personal keys\n"
"~/.config/dfr-creator/ – fonts and language\n"
"~/.cache/dfr-creator/ – glyph list"),
]


def sections(lang: str):
    return EN if lang == "en" else DE
