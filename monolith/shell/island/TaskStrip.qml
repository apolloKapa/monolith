import QtQuick
import Quickshell
import "../core"
import "../ui"
import "../dock"

// Desktop mode's taskbar (core/Desk.qml): the bar's module where the dock went. A start button
// (the launcher, with its rail of buttons), then your pinned apps and every other open one, each
// with a line along the screen's edge per open window. A click opens an app, brings its window
// back if it's minimised, minimises it if it's the one you're in, and goes through its windows if
// it has several; a right click opens its menu (status/TaskMenu.qml). The apps are the dock's own
// (Settings → Dock: pinned apps, the icons' look), so the two stay one list.
Grid {
    id: strip
    required property var host
    readonly property bool vertical: !!host && host.vertical
    columns: vertical ? 1 : 0
    rows: vertical ? 0 : 1
    spacing: 4
    horizontalItemAlignment: Grid.AlignHCenter
    verticalItemAlignment: Grid.AlignVCenter
    // (comes in as the dock sinks into the bar, and goes as it rises out)
    // two modules out of one: the start button ("start") and the apps ("taskbar"), each placed where
    // you like (Bar → Layout & modules, or a mini bar); Desktop mode puts them in the middle unless
    // you have
    property bool withStart: true
    property bool withApps: true
    // (in the bar of Desktop mode: in as the dock sinks into it, out as it rises. Anywhere else,
    // a mini bar or a bar without Desktop mode, simply there)
    opacity: !host || host.still || host.only || !Desk.on ? 1 : Math.max(0, Math.min(1, (Desk.fuse - 0.45) / 0.55))
    // its buttons: the bar's height, smaller when there are more apps than room (they'd run under
    // the bar's other modules)
    readonly property real fullCell: Math.max(28, Theme.islandH - 6)
    readonly property real wantCell: { const n = Math.max(1, (withApps ? apps.length : 0) + (withStart ? 1 : 0) + (editing ? 2 : 0)); return Math.floor(Math.max(24, Math.min(fullCell, ((host ? host.taskRoom : 1e6) - spacing * (n - 1)) / n))); }
    // (smaller at once when there's no room, bigger only once there's clearly more: the room
    // changes by a pixel or two whenever a module's text does, the CPU's, the clock's, and the
    // icons resized with it)
    property real cell: wantCell
    onWantCellChanged: if (wantCell < cell || wantCell >= cell + 4 || wantCell === fullCell) cell = wantCell
    readonly property string edge: Theme.barEdge
    // (the start menu comes out of the start button: IslandBar.moduleBox)
    readonly property Item menuFrom: withStart ? start : null

    // the dock's pinned apps, then the open ones that aren't
    readonly property var pinned: Store.get("dock.pinned", null) || Prefs.dockApps.map(a => ({ id: a.desktop_id, name: a.name, icon: a.icon }))

    // ── arranging (hold an app a second): drag the pinned ones into another order, the cross takes
    // one off, the pin keeps an open one, + adds apps (status/PinMenu.qml), the tick is done. (The
    // dock's own editor can't be used here: the dock is inside the taskbar, with no input of its own)
    readonly property bool editing: withApps && !!host && HubState.taskEdit !== "" && HubState.taskEdit === host.screenName
    property int dragIndex: -1
    property real dragD: 0
    readonly property real step: cell + spacing
    readonly property int dropIndex: dragIndex < 0 ? -1 : Math.max(0, Math.min(pinned.length - 1, Math.round(dragIndex + dragD / step)))
    function shiftOf(i) {
        const f = dragIndex, t = dropIndex;
        if (f < 0 || i === f || i >= pinned.length) return 0;
        if (f < t && i > f && i <= t) return -1;
        if (f > t && i >= t && i < f) return 1;
        return 0;
    }
    function savePinned(l) { Store.set("dock.pinned", l.map(a => ({ id: a.id, name: a.name, icon: a.icon }))); }
    function movePinned(from, to) {
        if (from < 0 || to < 0 || from === to) return;
        const l = pinned.slice();
        const it = l.splice(from, 1)[0];
        l.splice(to, 0, it);
        savePinned(l);
    }
    function unpin(app) { savePinned(pinned.filter(p => p.id !== app.id)); }
    function pinApp(app) { if (!pinned.some(p => p.id === app.id)) savePinned(pinned.concat([app])); }
    function startEdit() { HubState.closeDrop(); HubState.taskEdit = host.screenName; }
    function endEdit() { dragIndex = -1; if (HubState.dropKind === "pinapps") HubState.closeDrop(); HubState.taskEdit = ""; }
    // (Desktop mode going off, or the hub opening: done)
    Connections { target: HubState; function onOpenChanged() { if (HubState.open && strip.editing) strip.endEdit(); } }
    Connections { target: Desk; function onOnChanged() { if (!Desk.on && strip.editing) strip.endEdit(); } }
    readonly property var apps: {
        const out = pinned.map(a => ({ id: a.id, name: a.name, icon: a.icon, pinned: true }));
        const known = out.map(a => Desk.appKey(a.id));
        const ids = Object.keys(Niri.windows).sort((a, b) => String(a).localeCompare(String(b), undefined, { numeric: true }));
        for (const k of ids) {
            const w = Niri.windows[k];
            if (!w.app_id) continue;
            // (its app: by its id, or its launcher's: a pinned app's window isn't an app of its own)
            const app = Desk.windowApp(w);
            if (known.indexOf(app) !== -1 || known.indexOf(Desk.appKey(w.app_id)) !== -1) continue;
            known.push(app);
            const e = DesktopEntries.heuristicLookup(w.app_id);
            out.push({ id: e ? e.id : w.app_id, name: e ? e.name : w.app_id, icon: e ? e.icon : w.app_id, pinned: false });
        }
        return out;
    }
    function windowsOf(appId) {
        const out = [];
        for (const k in Niri.windows) if (Desk.isAppWindow(appId, Niri.windows[k])) out.push(Niri.windows[k]);
        // the one used last first (Hyprland keeps that order; niri: as they are)
        return out.sort((a, b) => (a.focus_history !== undefined ? a.focus_history : 0) - (b.focus_history !== undefined ? b.focus_history : 0));
    }
    function iconFor(icon) {
        if (!icon) return Quickshell.iconPath("application-x-executable");
        return String(icon).startsWith("/") ? "file://" + icon : Quickshell.iconPath(icon, "application-x-executable");
    }
    readonly property string iconLook: { const v = String(Store.get("dock.iconStyle", "normal")); return ["tinted", "clear", "dark"].indexOf(v) !== -1 ? v : "normal"; }
    readonly property color iconTint: { const v = String(Store.get("dock.iconTint", "") || ""); return /^#[0-9a-fA-F]{6}$/.test(v) ? v : Theme.accent; }

    function activate(app) {
        const wins = windowsOf(app.id);
        if (wins.length === 0) {
            const e = DesktopEntries.byId(app.id) || DesktopEntries.byId(app.id + ".desktop");
            if (e) { Sounds.play("launch"); e.execute(); }
            return;
        }
        const i = wins.findIndex(w => w.id === Niri.focusedWindowId);
        if (i === -1) { Desk.focus(wins[0]); return; }
        // the one you're in: down it goes (only one), or on to the next
        if (wins.length === 1) Desk.minimize(wins[0]);
        else Desk.focus(wins[(i + 1) % wins.length]);
    }

    // the start button: the launcher (Desktop mode gives it its rail)
    Pressable {
        id: start
        visible: strip.withStart
        readonly property bool on: HubState.open && HubState.page === "search"
        readonly property bool logo: Store.get("desktop.startIcon", "distro") !== "grid"
        width: strip.cell; height: strip.cell
        radius: Theme.corner(height, 4)
        color: on ? Theme.selected : (hovered ? Theme.containerHigh : "transparent")
        onPressedChanged: {
            if (pressed) { held = false; holdTimer.restart(); const p = start.mapToItem(null, 0, 0); strip.host.pressedAt = { screen: strip.host.screenName, x: p.x, y: p.y, w: start.width, h: start.height, t: Date.now() }; }
            else holdTimer.stop();
        }
        // held a second: pick its logo (status/LogoMenu.qml) instead of opening the start menu
        property bool held: false
        Timer {
            id: holdTimer; interval: 1000
            onTriggered: {
                if (!start.pressed) return;
                start.held = true;
                const p = strip.host.edgePoint(start);
                HubState.toggleDrop("logo", strip.host.screenName, p.x, p.y);
            }
        }
        onClicked: { if (held) { held = false; return; } strip.host.open("search"); }
        // the grid: on a tile of the accent
        SmoothRect {
            visible: !start.logo
            smoothing: 0
            anchors.centerIn: parent
            width: Math.round(strip.cell * 0.66); height: width
            radius: Theme.corner(width, 5)
            color: start.on ? Theme.accent : Theme.accentContainer
            scale: start.pressed ? 0.88 : 1
            Behavior on scale { NumberAnimation { duration: Theme.ms(160); easing.type: Easing.OutCubic } }
            Icon { anchors.centerIn: parent; name: "grid_view"; size: Math.round(strip.cell * 0.4); filled: true; color: start.on ? Theme.onAccent : Theme.onAccentContainer }
        }
        // your distribution's logo (core/Distro.qml): the logo itself, as big as the apps' icons
        // beside it, in the accent (squeezed into a tile of its own it was small and grey)
        Text {
            visible: start.logo
            anchors.centerIn: parent
            text: Distro.glyph
            font.family: Distro.fontFamily
            font.pixelSize: Math.round(strip.cell * 0.6)
            color: Theme.accent
            scale: start.pressed ? 0.86 : (start.hovered ? 1.06 : 1)
            Behavior on scale { NumberAnimation { duration: Theme.ms(200); easing.type: Easing.OutCubic } }
        }
    }

    Repeater {
        model: strip.withApps ? strip.apps : []
        Pressable {
            id: app
            required property var modelData
            readonly property var wins: strip.windowsOf(modelData.id)
            readonly property bool focused: wins.some(w => w.id === Niri.focusedWindowId)
            readonly property bool allMin: wins.length > 0 && wins.every(w => Desk.isMin(w))
            required property int index
            readonly property bool isPinned: modelData.pinned === true
            width: strip.cell; height: strip.cell
            radius: Theme.corner(height, 4)
            color: strip.editing && strip.dragIndex === index ? Theme.containerHigh : (focused && !strip.editing ? Theme.selected : (hovered ? Theme.containerHigh : "transparent"))
            Behavior on color { ColorAnimation { duration: Theme.fastMs } }
            z: strip.dragIndex === index ? 10 : 0
            // (while arranging: the one dragged follows the pointer, the others make room)
            transform: Translate {
                readonly property real d: strip.dragIndex === app.index ? strip.dragD : strip.shiftOf(app.index) * strip.step
                x: strip.vertical ? 0 : d
                y: strip.vertical ? d : 0
                Behavior on x { enabled: strip.dragIndex !== app.index; NumberAnimation { duration: Theme.ms(160); easing.type: Easing.OutCubic } }
                Behavior on y { enabled: strip.dragIndex !== app.index; NumberAnimation { duration: Theme.ms(160); easing.type: Easing.OutCubic } }
            }
            // held a second: arranging (the press that did it isn't a click as well)
            property bool held: false
            Timer { id: appHold; interval: 1000; onTriggered: { if (!app.pressed) return; app.held = true; strip.startEdit(); } }
            onPressedChanged: { if (pressed && !strip.editing) { held = false; appHold.restart(); } else appHold.stop(); }
            onClicked: { if (held) { held = false; return; } if (!strip.editing) strip.activate(modelData); }
            // arranging: drag a pinned one along the bar
            MouseArea {
                z: 4
                anchors.fill: parent
                enabled: strip.editing && app.isPinned
                preventStealing: true
                cursorShape: strip.dragIndex === app.index ? Qt.ClosedHandCursor : Qt.OpenHandCursor
                property real from: 0
                onPressed: mouse => { const p = mapToItem(strip, mouse.x, mouse.y); from = strip.vertical ? p.y : p.x; strip.dragD = 0; strip.dragIndex = app.index; }
                onPositionChanged: mouse => { if (!pressed) return; const p = mapToItem(strip, mouse.x, mouse.y); strip.dragD = (strip.vertical ? p.y : p.x) - from; }
                onReleased: { const f = strip.dragIndex, t = strip.dropIndex; strip.dragIndex = -1; strip.dragD = 0; strip.movePinned(f, t); }
                onCanceled: { strip.dragIndex = -1; strip.dragD = 0; }
            }
            // arranging: the cross (a pinned one off the bar) or the pin (an open one kept)
            SmoothRect {
                smoothing: 0
                z: 6
                visible: scale > 0.01
                scale: strip.editing && strip.dragIndex !== app.index ? 1 : 0
                Behavior on scale { NumberAnimation { duration: Theme.shortMs; easing.type: Easing.OutBack; easing.overshoot: 2 } }
                width: Math.round(strip.cell * 0.4); height: width
                x: app.width - width + 2; y: -2
                radius: Theme.rnd(width / 2)
                color: app.isPinned ? Theme.danger : Theme.accent
                Icon { anchors.centerIn: parent; name: app.isPinned ? "close" : "push_pin"; size: Math.round(parent.width * 0.7); filled: true; color: app.isPinned ? Theme.card : Theme.onAccent }
                MouseArea { anchors.fill: parent; anchors.margins: -3; cursorShape: Qt.PointingHandCursor; onClicked: app.isPinned ? strip.unpin(app.modelData) : strip.pinApp({ id: app.modelData.id, name: app.modelData.name, icon: app.modelData.icon }) }
            }
            onRightClicked: {
                if (strip.editing) return;
                const p = strip.host.edgePoint(app);
                HubState.toggleTask(modelData, strip.host.screenName, p.x, p.y);
            }
            DockIcon {
                anchors.centerIn: parent
                size: Math.round(strip.cell * (strip.iconLook === "normal" ? 0.62 : 0.74))
                source: strip.iconFor(app.modelData.icon)
                look: strip.iconLook
                tint: strip.iconTint
                opacity: app.allMin ? 0.75 : 1
                scale: app.pressed ? 0.86 : (app.hovered ? 1.06 : 1)
                Behavior on scale { NumberAnimation { duration: Theme.ms(200); easing.type: Easing.OutCubic } }
            }
            // a mark along the screen's edge per open window (up to three, like the dock's dots):
            // long for the one you're in, short for the rest, faint when they're all minimised.
            // (It was one line however many windows: two terminals looked like one)
            Grid {
                id: marks
                visible: app.wins.length > 0 && Store.get("dock.dots", true) !== false
                rows: strip.vertical ? 0 : 1
                columns: strip.vertical ? 1 : 0
                spacing: 3
                x: strip.edge === "left" ? 1 : (strip.edge === "right" ? app.width - width - 1 : Math.round((app.width - width) / 2))
                y: strip.edge === "bottom" ? app.height - height - 1 : (strip.edge === "top" ? 1 : Math.round((app.height - height) / 2))
                Repeater {
                    model: Math.min(3, app.wins.length)
                    Rectangle {
                        required property int index
                        // (the one you're in; past three, the first stands for it)
                        readonly property bool current: app.focused && (index < app.wins.length && app.wins[index].id === Niri.focusedWindowId
                            || index === 0 && app.wins.slice(0, 3).every(w => w.id !== Niri.focusedWindowId))
                        property real along: current ? strip.cell * 0.32 : strip.cell * 0.1
                        Behavior on along { NumberAnimation { duration: Theme.ms(220); easing.type: Easing.OutCubic } }
                        width: strip.vertical ? 3 : along
                        height: strip.vertical ? along : 3
                        radius: (Theme.chamfer || Theme.square) ? 0 : 1.5
                        color: current ? Theme.accent : (app.allMin ? Qt.alpha(Theme.subtext, 0.6) : Theme.subtext)
                    }
                }
            }
        }
    }

    // arranging: add apps, and done
    Pressable {
        id: addBtn
        visible: strip.editing
        width: strip.cell; height: strip.cell
        radius: Theme.corner(height, 4)
        color: HubState.dropKind === "pinapps" && HubState.dropScreen !== "" ? Theme.accentContainer : (hovered ? Theme.containerHigh : "transparent")
        onClicked: { const p = strip.host.edgePoint(addBtn); HubState.toggleDrop("pinapps", strip.host.screenName, p.x, p.y); }
        Icon { anchors.centerIn: parent; name: "add"; size: Math.round(strip.cell * 0.5); color: Theme.text }
    }
    Pressable {
        visible: strip.editing
        width: strip.cell; height: strip.cell
        radius: Theme.corner(height, 4)
        color: Theme.accent; ink: Theme.onAccent
        onClicked: strip.endEdit()
        Icon { anchors.centerIn: parent; name: "check"; size: Math.round(strip.cell * 0.5); color: Theme.onAccent }
    }
}
