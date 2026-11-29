// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 André Eikmeyer <andre.eikmeyer@kait2en.org>

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';

const HWMON_DIR = '/sys/class/hwmon';
const DRIVER = 't2smc';
const KEY = 'PSTR';
const INTERVAL_S = 2;

function readText(path: string): string | null {
    try {
        const [ok, bytes] = GLib.file_get_contents(path);
        return ok ? new TextDecoder().decode(bytes).trim() : null;
    } catch {
        return null;
    }
}

function listDir(path: string): string[] {
    const names: string[] = [];
    try {
        const children = Gio.File.new_for_path(path).enumerate_children(
            'standard::name', Gio.FileQueryInfoFlags.NONE, null);
        let info: Gio.FileInfo | null;
        while ((info = children.next_file(null)) !== null)
            names.push(info.get_name());
        children.close(null);
    } catch {
        // missing directory, nothing to list
    }
    return names;
}

function findPstrInput(): string | null {
    for (const hwmon of listDir(HWMON_DIR)) {
        const dir = `${HWMON_DIR}/${hwmon}`;
        if (readText(`${dir}/name`) !== DRIVER)
            continue;
        for (const file of listDir(dir)) {
            const match = /^(power\d+)_label$/.exec(file);
            if (match && readText(`${dir}/${file}`) === KEY)
                return `${dir}/${match[1]}_input`;
        }
    }
    return null;
}

export default class PowerIndicatorExtension extends Extension {
    private button: PanelMenu.Button | null = null;
    private label: St.Label | null = null;
    private sourceId = 0;
    private cancellable: Gio.Cancellable | null = null;
    private busy = false;

    enable(): void {
        const input = findPstrInput();
        if (!input) {
            console.warn(`${this.uuid}: no ${DRIVER} ${KEY} channel`);
            return;
        }

        this.button = new PanelMenu.Button(0.0, this.metadata.name, true);
        this.label = new St.Label({text: '– W', y_align: Clutter.ActorAlign.CENTER});
        this.button.add_child(this.label);
        Main.panel.addToStatusArea(this.uuid, this.button);

        const file = Gio.File.new_for_path(input);
        this.cancellable = new Gio.Cancellable();
        this.update(file);
        this.sourceId = GLib.timeout_add_seconds(GLib.PRIORITY_LOW, INTERVAL_S, () => {
            this.update(file);
            return GLib.SOURCE_CONTINUE;
        });
    }

    disable(): void {
        if (this.sourceId) {
            GLib.source_remove(this.sourceId);
            this.sourceId = 0;
        }
        this.cancellable?.cancel();
        this.cancellable = null;
        this.button?.destroy();
        this.button = null;
        this.label = null;
        this.busy = false;
    }

    // Asynchronous, let's not stall the shell
    private update(file: Gio.File): void {
        if (this.busy || !this.cancellable)
            return;
        this.busy = true;
        file.load_contents_async(this.cancellable, (_source, result) => {
            this.busy = false;
            let text: string;
            try {
                const [, bytes] = file.load_contents_finish(result);
                text = new TextDecoder().decode(bytes).trim();
            } catch (e) {
                if (e instanceof GLib.Error && e.matches(Gio.IOErrorEnum, Gio.IOErrorEnum.CANCELLED))
                    return;
                text = '';
            }
            const microwatts = Number.parseInt(text, 10);
            this.label?.set_text(Number.isFinite(microwatts)
                ? `${(microwatts / 1e6).toFixed(1)} W` : '– W');
        });
    }
}
