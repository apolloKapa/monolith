pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io

// The new shell's own settings and state, in ~/.config/monolith/next.json. get(path, fallback)
// reads ("idle.lockAfter"), set(path, value) writes (saved half a second later).
Singleton {
    id: store
    readonly property string file: (Quickshell.env("XDG_CONFIG_HOME") || (Quickshell.env("HOME") + "/.config")) + "/monolith/next.json"
    property var data: ({})
    property int revision: 0
    property bool loaded: false

    // settings something else stands in for while it's on (Desktop mode, core/Desk.qml: the bar
    // at the taskbar's edge, across the screen…): read through get(), never saved; your own
    // values stay in the file and come back the moment it's off. raw() reads past them.
    property var over: ({})
    // the file has been read, before anything reads it (Desktop mode puts what it needs in first,
    // so the bar starts out at the taskbar's edge instead of moving there)
    signal loading()
    // (as the native shell's helper, the native shell writes the file too: it's followed as it
    // changes, and a save puts only the changes made here into what's on disk now, so neither
    // undoes the other's)
    property var pending: []
    property bool replaced: false
    function note(op) { if (Helper.on && !replaced) pending = pending.concat([op]); }
    function applyOps(base, ops) {
        const copy = JSON.parse(JSON.stringify(base || {}));
        for (const op of ops) {
            const keys = op.path.split(".");
            let cur = copy;
            let ok = true;
            for (let i = 0; i < keys.length - 1; i++) {
                if (typeof cur[keys[i]] !== "object" || cur[keys[i]] === null) { if (op.unset) { ok = false; break; } cur[keys[i]] = {}; }
                cur = cur[keys[i]];
            }
            if (!ok) continue;
            if (op.unset) delete cur[keys[keys.length - 1]]; else cur[keys[keys.length - 1]] = JSON.parse(JSON.stringify(op.value));
        }
        return copy;
    }
    function save() {
        let out = data;
        if (Helper.on && !replaced) {
            disk.reload();
            disk.waitForJob();
            let now = null;
            try { now = JSON.parse(disk.text()); } catch (e) { now = null; }
            if (now && typeof now === "object") { out = applyOps(now, pending); data = out; revision++; }
        }
        pending = [];
        replaced = false;
        fv.setText(JSON.stringify(out, null, 2) + "\n");
    }
    function get(path, fallback) {
        const o = over;
        if (o[path] !== undefined) return o[path];
        return raw(path, fallback);
    }
    function raw(path, fallback) {
        let _ = revision;
        let cur = data;
        for (const k of path.split(".")) {
            if (cur === null || typeof cur !== "object" || !(k in cur)) return fallback;
            cur = cur[k];
        }
        return cur;
    }
    // whether a setting has been changed from its default (it's in the file at all)
    function has(path) {
        let _ = revision;
        let cur = data;
        for (const k of path.split(".")) {
            if (cur === null || typeof cur !== "object" || !(k in cur)) return false;
            cur = cur[k];
        }
        return true;
    }
    // back to the default: the setting leaves the file
    function unset(path) {
        if (!has(path)) return;
        const copy = JSON.parse(JSON.stringify(data));
        const keys = path.split(".");
        let cur = copy;
        for (let i = 0; i < keys.length - 1; i++) cur = cur[keys[i]];
        delete cur[keys[keys.length - 1]];
        note({ path: path, unset: true });
        data = copy;
        revision++;
        saveLater.restart();
    }
    function set(path, value) {
        const copy = JSON.parse(JSON.stringify(data));
        let cur = copy;
        const keys = path.split(".");
        for (let i = 0; i < keys.length - 1; i++) {
            if (typeof cur[keys[i]] !== "object" || cur[keys[i]] === null) cur[keys[i]] = {};
            cur = cur[keys[i]];
        }
        cur[keys[keys.length - 1]] = value;
        note({ path: path, value: value });
        data = copy;
        revision++;
        saveLater.restart();
    }

    // everything at once (a profile, an import): `keep` paths stay as they are now
    function replace(next, keep) {
        const copy = JSON.parse(JSON.stringify(next || {}));
        for (const path of keep || []) {
            const v = get(path, undefined);
            const keys = path.split(".");
            let cur = copy;
            for (let i = 0; i < keys.length - 1; i++) {
                if (typeof cur[keys[i]] !== "object" || cur[keys[i]] === null) cur[keys[i]] = {};
                cur = cur[keys[i]];
            }
            if (v === undefined) delete cur[keys[keys.length - 1]]; else cur[keys[keys.length - 1]] = v;
        }
        // (everything at once: the whole file is this)
        replaced = true;
        pending = [];
        data = copy;
        revision++;
        saveLater.restart();
    }
    Timer { id: saveLater; interval: 500; onTriggered: store.save() }
    // (the shell going away, a reload or a restart, with a change not saved yet: saved now. A
    // setting changed in the last half second before it was lost)
    Component.onDestruction: if (saveLater.running) { saveLater.stop(); fv.blockWrites = true; store.save(); }

    // (the file as it is right now, read when a helper saves)
    FileView { id: disk; path: Helper.on ? store.file : ""; blockLoading: true; printErrors: false }
    FileView {
        id: fv
        path: store.file
        atomicWrites: true
        printErrors: false
        watchChanges: Helper.on
        onFileChanged: reload()
        onLoaded: {
            let d = {};
            try { d = JSON.parse(text()); } catch (e) { if (store.loaded) return; d = {}; }
            // (read again after the native shell wrote it: the changes not saved yet stay on top)
            store.data = store.loaded && store.pending.length ? store.applyOps(d, store.pending) : d;
            if (!store.loaded) store.loading();
            store.revision++; store.loaded = true;
        }
        onLoadFailed: { store.data = {}; store.loaded = true; }
    }

    // `monolith set status.position '"bottom"'` (the value is JSON)
    IpcHandler {
        target: "store"
        function set(path: string, json: string): void { try { store.set(path, JSON.parse(json)); } catch (e) { store.set(path, json); } }
        // (your saved value, as `set` writes it: not what Desktop mode stands in for meanwhile,
        // which read back and set again would have saved as yours)
        function get(path: string): string { return JSON.stringify(store.raw(path, null)); }
    }
}
