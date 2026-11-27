pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io

// Apps in the shell's colours (Settings → App colours: kitty, GTK, Qt), and fastfetch's preset
// coloured to match. Written again whenever the shell's colours change: the wallpaper, a colour
// theme or style, dark/light.
Singleton {
    id: ac
    readonly property var targets: ["kitty", "gtk", "qt"].filter(t => Store.get("apps." + t, false) === true)
    readonly property string script: Qt.resolvedUrl("../scripts/app_colours.py").toString().replace("file://", "")
    readonly property string ffScript: Qt.resolvedUrl("../scripts/fastfetch.py").toString().replace("file://", "")

    function apply() { later.restart(); }
    // (Qt switched off: it goes back to the plain dark or light palette, not to qt6ct's default)
    function switchOff(t) { Quickshell.execDetached(["python3", script, "off", t]); if (t === "qt") backToMode.restart(); }
    Timer { id: backToMode; interval: 600; onTriggered: Wall.followApps() }
    Timer {
        id: later
        interval: 800
        onTriggered: {
            if (ac.targets.length > 0) Quickshell.execDetached(["python3", ac.script, "apply"].concat(ac.targets));
            Quickshell.execDetached(["python3", ac.ffScript, "render"]);
        }
    }
    // the colours the shell is really using, as Material roles in matugen's format, for the apps
    // and fastfetch: the wallpaper's own roles, or, with a colour theme or a style's colours
    // picked (Theme → Style & colours), roles made from those. Written to shell-palette.json.
    // the third colour (the second one in fastfetch's logo, …): the theme's teal, unless it's
    // Catppuccin's stock teal that many themes never changed (then it stayed mint whatever theme
    // you picked): a light shade of the theme's accent instead, so it follows the theme
    readonly property color tertiary: {
        const t = Theme.c("teal", "");
        const stock = !t || hex(Qt.color(t)) === "#94e2d5";
        const catppuccin = String(Store.get("theme.palette", "")).toLowerCase().indexOf("catppuccin") !== -1;
        return stock && !catppuccin ? Qt.tint(Theme.accent, Qt.rgba(1, 1, 1, Theme.dark ? 0.45 : 0.25)) : Qt.color(t);
    }
    function hex(c) { const h = v => ("0" + Math.round(v * 255).toString(16)).slice(-2); return "#" + h(c.r) + h(c.g) + h(c.b); }
    // Material roles from a palette of the apps' own (a colour theme's `apps`, e.g. Twilight's light
    // windows under its dark shell), made the way Theme makes the shell's from a palette
    function lumOf(col) { return 0.2126 * col.r + 0.7152 * col.g + 0.0722 * col.b; }
    function rolesFrom(p) {
        const q = (n, f) => Qt.color(p[n] || f);
        const base = q("base", "#f2f1f7"), s0 = q("surface0", base), s1 = q("surface1", s0), text = q("text", "#1c1d30");
        const accent = q("mauve", "#5558d4");
        const onAccent = lumOf(accent) > 0.5 ? Theme.mix(accent, Qt.color("#000000"), 0.78) : Qt.color("#ffffff");
        const map = {
            primary: accent, on_primary: onAccent, primary_container: Theme.mix(s1, accent, 0.35), on_primary_container: text,
            secondary: q("blue", accent), on_secondary: q("crust", "#000000"), secondary_container: Theme.mix(s1, accent, 0.22), on_secondary_container: text,
            tertiary: q("teal", accent), on_tertiary: q("crust", "#000000"), tertiary_container: s1, on_tertiary_container: text,
            error: q("red", "#ba1a1a"), on_error: q("crust", "#000000"),
            background: base, on_background: text, surface: base, on_surface: text,
            surface_variant: s1, on_surface_variant: q("subtext0", text),
            surface_container_lowest: q("crust", base), surface_container_low: q("mantle", base), surface_container: q("mantle", base),
            surface_container_high: s0, surface_container_highest: s1,
            outline: q("overlay0", text), outline_variant: q("surface2", s1),
            inverse_surface: text, inverse_on_surface: base, inverse_primary: Theme.mix(s1, accent, 0.35),
            shadow: "#000000", scrim: "#000000", source_color: accent
        };
        const out = {};
        for (const k in map) out[k] = hex(Qt.color(map[k]));
        return out;
    }
    readonly property var shellRoles: {
        if (Look.appColors) return rolesFrom(Look.appColors);
        const out = {};
        if (!Look.colors) {
            for (const k in Theme.roles) { const r = Theme.roles[k]; out[k] = r.color || (r.default && r.default.color) || r; }
            if (Object.keys(out).length > 0) return out;
        }
        const c = (n, f) => Theme.c(n, f);
        const map = {
            primary: Theme.accent, on_primary: Theme.onAccent, primary_container: Theme.accentContainer, on_primary_container: Theme.onAccentContainer,
            secondary: c("blue", Theme.accent), on_secondary: c("crust", "#000000"), secondary_container: Theme.selected, on_secondary_container: Theme.text,
            tertiary: ac.tertiary, on_tertiary: c("crust", "#000000"), tertiary_container: Theme.control, on_tertiary_container: Theme.text,
            error: Theme.danger, on_error: c("crust", "#000000"),
            background: c("base", Theme.card), on_background: Theme.text, surface: c("base", Theme.card), on_surface: Theme.text,
            surface_variant: c("surface1", Theme.control), on_surface_variant: Theme.subtext,
            surface_container_lowest: c("crust", Theme.card), surface_container_low: c("mantle", Theme.card), surface_container: Theme.container,
            surface_container_high: Theme.containerHigh, surface_container_highest: Theme.control,
            outline: c("overlay0", Theme.subtext), outline_variant: c("surface2", Theme.control),
            inverse_surface: Theme.text, inverse_on_surface: c("base", Theme.card), inverse_primary: Theme.accentContainer,
            shadow: "#000000", scrim: "#000000", source_color: Theme.accent
        };
        for (const k in map) out[k] = hex(Qt.color(map[k]));
        return out;
    }
    // the shell's own fills as it draws them (opaque, and how see-through panels are), for the
    // native shell to match: a picked palette mixes these from its colours, not from the roles
    readonly property var shellFills: {
        const hex = c => { const q = Qt.color(c); const h = v => ("0" + Math.round(v * 255).toString(16)).slice(-2); return "#" + h(q.r) + h(q.g) + h(q.b); };
        return { frame: hex(Theme.frame), card: hex(Theme.card), container: hex(Theme.container), containerHigh: hex(Theme.containerHigh),
                 control: hex(Theme.control), selected: hex(Theme.selected), accentContainer: hex(Theme.accentContainer), see: Theme.see };
    }
    readonly property string shellPalette: {
        // the wallpaper's roles go through as they are (with their dark and light variants)
        if (!Look.colors && Object.keys(Theme.roles).length > 0) return JSON.stringify({ colors: Theme.roles, shell: shellFills }, null, 1);
        const colors = {};
        for (const k in shellRoles) { const v = { color: shellRoles[k] }; colors[k] = { default: v, dark: v, light: v }; }
        // (mode: whether these colours are dark or light, for the terminal's bright colours)
        return JSON.stringify({ mode: Look.appsMode, colors: colors, shell: shellFills }, null, 1);
    }
    readonly property string paletteFile: Quickshell.env("HOME") + "/.local/state/monolith/shell-palette.json"
    onShellPaletteChanged: writeLater.restart()
    // (Settings opened from the native shell: the native shell makes the colours itself, makepal.rs)
    Timer { id: writeLater; interval: 400; onTriggered: { if (Helper.hub) return; palFile.setText(ac.shellPalette + "\n"); ac.apply(); } }
    FileView { id: palFile; path: ac.paletteFile; printErrors: false }
    Component.onCompleted: writeLater.restart()
    onTargetsChanged: apply()

    // GTK colours on: the GTK theme has to stay ours (Monolith-a/-b, scripts/app_colours.py). If
    // anything else switches it (nwg-look, a GTK settings app, a session's startup script, niri's or
    // Hyprland's), the colours are put back a moment later. Same on either compositor: it's
    // GSettings, watched from here.
    readonly property bool gtkOn: targets.indexOf("gtk") !== -1
    Process {
        id: gtkWatch
        running: ac.gtkOn
        // (ended with the shell: on its own it outlived every restart, and one more was left
        // running each time; it watches for the shell, $PPID, and goes once that has)
        command: ["sh", "-c", "gsettings monitor org.gnome.desktop.interface gtk-theme & w=$!; trap 'kill $w 2>/dev/null; exit' TERM INT HUP; while kill -0 $PPID 2>/dev/null && kill -0 $w 2>/dev/null; do sleep 4; done; kill $w 2>/dev/null"]
        stdout: SplitParser {
            onRead: line => {
                const m = /'([^']*)'/.exec(line);
                const name = m ? m[1] : "";
                if (ac.gtkOn && name !== "Monolith-a" && name !== "Monolith-b") reclaim.restart();
            }
        }
        // (gsettings gone or the monitor ended: try again in a while, not in a tight loop)
        onExited: if (ac.gtkOn) gtkWatchAgain.restart()
    }
    Timer { id: gtkWatchAgain; interval: 30000; onTriggered: if (ac.gtkOn) gtkWatch.running = true }
    // (a little later: whatever changed it may change it twice, and Settings → off needs to win)
    Timer { id: reclaim; interval: 1500; onTriggered: if (ac.gtkOn) ac.apply() }
}
