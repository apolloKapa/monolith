import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Io
import "../../core"
import "../../ui"

// About: what this is, updates, and the first-launch tour again.
ColumnLayout {
    id: sec
    spacing: 8
    property var info: ({})
    Process {
        running: true
        command: ["sh", "-c", ". /etc/os-release; echo \"os=$PRETTY_NAME\"; echo \"kernel=$(uname -r)\"; echo \"cpu=$(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2 | sed 's/^ *//')\"; echo \"gpu=$(lspci 2>/dev/null | grep -i -m1 -E 'vga|3d|display' | sed 's/.*: //; s/ (rev.*//')\"; echo \"mem=$(awk '/MemTotal/{printf \"%.0f GB\", $2/1048576}' /proc/meminfo)\"; echo \"niri=$(if [ -n \"$HYPRLAND_INSTANCE_SIGNATURE\" ]; then hyprctl version 2>/dev/null | head -1 | cut -d' ' -f1-2; else niri --version 2>/dev/null | cut -d' ' -f1-2; fi)\"; echo \"qs=$(quickshell --version 2>/dev/null | head -1 | cut -d' ' -f2)\""]
        stdout: StdioCollector { onStreamFinished: { const o = {}; for (const l of text.split("\n")) { const i = l.indexOf("="); if (i > 0) o[l.substring(0, i)] = l.substring(i + 1); } sec.info = o; } }
    }
    SettingRow {
        icon: "deployed_code"; title: "Monolith " + Updates.version; desc: "A desktop shell for niri and Hyprland. GPL-3.0. Its settings are in ~/.config/monolith/next.json"
        Button { text: "GitHub"; icon: "open_in_new"; onClicked: Quickshell.execDetached(["xdg-open", "https://github.com/apolloKapa/monolith"]) }
    }
    Card {
        Layout.fillWidth: true
        Layout.preferredHeight: 214
        icon: "computer"; title: "This PC"
        Column {
            width: parent.width
            spacing: 6
            Repeater {
                model: [["System", "os"], ["Kernel", "kernel"], ["CPU", "cpu"], ["GPU", "gpu"], ["Memory", "mem"], ["Compositor", "niri"], ["Quickshell", "qs"]]
                Row {
                    required property var modelData
                    width: parent.width
                    Label { width: 140; text: modelData[0]; muted: true; font.pixelSize: Theme.sizeSmall + 1 }
                    Label { width: parent.width - 140; text: sec.info[modelData[1]] || "…"; font.pixelSize: Theme.sizeSmall + 1 }
                }
            }
        }
    }
    // ── updates ──
    SmoothRect {
        smoothing: 0   // (plain corners in other styles; the Cyberpunk style cuts one)
        id: upd
        Layout.fillWidth: true
        implicitHeight: ucol.implicitHeight + 36
        radius: Theme.corner(96, 8)
        color: Updates.newer ? Theme.accentContainer : Theme.containerHigh
        border.width: Theme.outlineW; border.color: Theme.outlineColor
        readonly property color ink: Updates.newer ? Theme.onAccentContainer : Theme.text
        Column {
            id: ucol
            x: 18; y: 18; width: parent.width - 36
            spacing: 12
            RowLayout {
                width: parent.width
                spacing: 14
                SmoothRect {
                    smoothing: 0
                    width: 52; height: 52; radius: Theme.corner(52)
                    color: Updates.newer ? Theme.accent : Theme.control
                    Icon {
                        id: updIcon
                        anchors.centerIn: parent
                        name: Updates.state === "checking" || Updates.state === "updating" ? "progress_activity" : (Updates.newer ? "upgrade" : (Updates.state === "offline" ? "cloud_off" : "verified"))
                        filled: true; size: 28
                        color: Updates.newer ? Theme.onAccent : Theme.accent
                        RotationAnimation on rotation { running: Updates.state === "checking" || Updates.state === "updating"; from: 0; to: 360; duration: 900; loops: Animation.Infinite; onRunningChanged: if (!running) updIcon.rotation = 0 }
                    }
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 2
                    Text {
                        Layout.fillWidth: true
                        text: Updates.state === "updating" ? "Updating…"
                            : Updates.state === "checking" ? "Looking for updates…"
                            : Updates.newer ? "A new version is here" + (Updates.newVersion && ["new", "git", Updates.version].indexOf(Updates.newVersion) === -1 ? ": " + Updates.newVersion : "")
                            : Updates.state === "offline" ? "Couldn't reach GitHub"
                            : "Monolith is up to date"
                        color: upd.ink; font.family: Theme.fontFamily; font.pixelSize: 19; font.weight: Font.Bold
                        elide: Text.ElideRight
                    }
                    Text {
                        Layout.fillWidth: true
                        wrapMode: Text.Wrap
                        text: Updates.state === "updating" ? "It's running in the terminal that opened; Monolith restarts when it's done."
                            : "You have " + (Updates.version || "?") + (Updates.newer ? (Updates.available > 1 || Updates.log.length ? "  ·  " + Updates.log.length + (Updates.log.length === 1 ? " change" : " changes") + " since" : "") : "")
                              + (Updates.checkedAt.getTime() > 0 ? "  ·  checked " + Qt.formatTime(Updates.checkedAt, "HH:mm") : "")
                              + (Updates.state === "offline" ? "  ·  check your connection" : "")
                        color: Qt.alpha(upd.ink, 0.75); font.family: Theme.fontFamily; font.pixelSize: Theme.sizeSmall + 1
                    }
                }
                Button {
                    // (also next to "Update now": a newer one may be out since this check)
                    text: Updates.state === "checking" ? "Checking…" : (Updates.newer ? "Check again" : "Check for updates"); icon: "refresh"
                    enabled: Updates.state !== "checking" && Updates.state !== "updating"
                    onClicked: Updates.check()
                }
                Button {
                    visible: Updates.newer
                    text: Updates.state === "updating" ? "Updating…" : "Update now"; icon: "download"; primary: true
                    enabled: Updates.state !== "updating"
                    // (the menu gets out of the way: the update runs in a terminal that opens)
                    onClicked: { Updates.update(); HubState.close(); }
                }
            }
            // what changed, newest first
            SmoothRect {
                smoothing: 0   // (plain corners in other styles; the Cyberpunk style cuts one)
                visible: Updates.newer && Updates.log.length > 0
                width: parent.width
                height: Math.min(changes.implicitHeight + 20, 220)
                radius: Theme.corner(60, 6)
                color: Qt.alpha(Theme.frame, 0.55)
                Flickable {
                    anchors.fill: parent; anchors.margins: 10
                    contentHeight: changes.implicitHeight
                    clip: true
                    SmoothWheel {}
                    Column {
                        id: changes
                        width: parent.width
                        spacing: 6
                        Label { text: "What's new"; strong: true; font.pixelSize: Theme.sizeSmall; color: upd.ink }
                        Repeater {
                            model: Updates.log.slice().reverse()
                            Row {
                                required property string modelData
                                width: changes.width
                                spacing: 8
                                Rectangle { width: 6; height: 6; radius: (Theme.chamfer || Theme.square) ? 0 : 3; color: Theme.accent; y: 7 }
                                Text { width: parent.width - 14; text: modelData; wrapMode: Text.Wrap; color: upd.ink; font.family: Theme.fontFamily; font.pixelSize: Theme.sizeSmall }
                            }
                        }
                    }
                }
            }
        }
    }
    SettingRow {
        key: "updates.check"; def: true;
        icon: "autorenew"; title: "Check automatically"; desc: "In the background, every " + Updates.everyMin + (Updates.everyMin === 1 ? " minute" : " minutes")
        Toggle { checked: Store.get("updates.check", true) !== false; onToggled: on => Store.set("updates.check", on) }
    }
    SettingRow {
        key: "updates.interval"; def: 60;
        show: Store.get("updates.check", true) !== false
        icon: "schedule"; title: "Check every"; desc: "How often Monolith looks for a new version"
        NumberBox { from: 1; to: 60; step: 1; unit: "min"; value: Updates.everyMin; onMoved: v => Store.set("updates.interval", v) }
    }
    // experimental features: Desktop mode for now. Switching them on asks first
    property bool askingExperimental: false
    SettingRow {
        key: "experimental.enabled"; def: false;
        icon: "science"; title: "Experimental features"
        desc: Desk.experimental ? "On: Desktop mode is in Settings → Desktop. Turning this off turns Desktop mode off too"
                                : "Things still being made, like Desktop mode (a taskbar, a start menu and floating windows)"
        Toggle {
            checked: Desk.experimental || sec.askingExperimental
            onToggled: on => { if (on) sec.askingExperimental = true; else { sec.askingExperimental = false; Store.set("experimental.enabled", false); } }
        }
    }
    // (the warning, before they're on)
    SmoothRect {
        visible: sec.askingExperimental && !Desk.experimental
        Layout.fillWidth: true
        implicitHeight: warnCol.implicitHeight + 32
        readonly property color warn: "#e8a33d"
        radius: Theme.corner(80, 12)
        color: Qt.alpha(warn, 0.12)
        border.width: 1; border.color: Qt.alpha(warn, 0.5)
        Column {
            id: warnCol
            x: 16; y: 16
            width: parent.width - 32
            spacing: 12
            Row {
                spacing: 10
                Icon { anchors.verticalCenter: parent.verticalCenter; name: "warning"; size: 20; filled: true; color: parent.parent.parent.warn }
                Label { anchors.verticalCenter: parent.verticalCenter; text: "Expect bugs and unfinished things"; strong: true }
            }
            Label {
                width: warnCol.width
                wrapMode: Text.WordWrap
                text: "Experimental features are still being worked on. Some parts may not work, may look unfinished, or may change or go away in an update. If something goes wrong, turning them off here puts everything back."
                muted: true
            }
            Row {
                spacing: 8
                Button { text: "Turn on anyway"; icon: "science"; primary: true; onClicked: { Store.set("experimental.enabled", true); sec.askingExperimental = false; } }
                Button { text: "Cancel"; onClicked: sec.askingExperimental = false }
            }
        }
    }
    // ── the native shell (beta): one program instead of Quickshell (monolith/native/bar). Your
    // settings are checked first (`monolith native check`): what it doesn't draw yet is listed,
    // and switching anyway is up to you. Switching restarts the shell
    readonly property string monolithCmd: Quickshell.env("HOME") + "/.local/bin/monolith"
    property var nativeCheck: null           // { ok, issues } once checked; null: not yet / not installed
    property bool nativeAsking: false
    FileView { id: nativeFlag; path: Quickshell.env("HOME") + "/.config/monolith/native"; watchChanges: true; onFileChanged: reload(); printErrors: false }
    readonly property bool nativeOn: Helper.on || nativeFlag.text().trim() === "on"
    Process {
        id: nativeChecker
        running: Desk.experimental
        command: ["sh", "-c", "b=$HOME/.local/bin/monolith-bar; [ -x \"$b\" ] || exit 3; exec \"$b\" check --json"]
        stdout: StdioCollector { onStreamFinished: { try { sec.nativeCheck = JSON.parse(text); } catch (e) { sec.nativeCheck = null; } } }
    }
    function nativeSwitch(args) { Quickshell.execDetached(["sh", "-c", "\"$0\" native \"$@\" > ${XDG_RUNTIME_DIR:-/tmp}/monolith-native.log 2>&1 || notify-send -a Monolith \"The native shell\" \"$(tail -n 4 ${XDG_RUNTIME_DIR:-/tmp}/monolith-native.log)\"", sec.monolithCmd].concat(args)); }
    SettingRow {
        show: Desk.experimental || sec.nativeOn
        icon: "memory"; title: "Native shell (beta)"
        desc: sec.nativeOn ? (Helper.on ? "On: this Settings opens from it. Off goes back to the Quickshell shell" : "On")
            : sec.nativeCheck === null ? "One program instead of Quickshell, a fraction of the memory. Switching on downloads it"
            : sec.nativeCheck.ok ? "One program instead of Quickshell, a fraction of the memory. Everything you use is in it"
            : "One program instead of Quickshell. Not everything you use is in it yet"
        Toggle {
            checked: sec.nativeOn || sec.nativeAsking
            onToggled: on => {
                if (!on) { sec.nativeAsking = false; if (sec.nativeOn) sec.nativeSwitch(["off"]); return; }
                if (sec.nativeCheck && sec.nativeCheck.ok) sec.nativeSwitch(["on"]);
                else sec.nativeAsking = true;
            }
        }
    }
    // (what it doesn't draw yet, before it's on)
    SmoothRect {
        visible: sec.nativeAsking && !sec.nativeOn
        Layout.fillWidth: true
        implicitHeight: nativeCol.implicitHeight + 32
        readonly property color warn: "#e8a33d"
        radius: Theme.corner(80, 12)
        color: Qt.alpha(warn, 0.12)
        border.width: 1; border.color: Qt.alpha(warn, 0.5)
        Column {
            id: nativeCol
            x: 16; y: 16
            width: parent.width - 32
            spacing: 10
            Row {
                spacing: 10
                Icon { anchors.verticalCenter: parent.verticalCenter; name: "warning"; size: 20; filled: true; color: parent.parent.parent.warn }
                Label { anchors.verticalCenter: parent.verticalCenter; text: sec.nativeCheck ? "Not in the native shell yet" : "It isn't installed yet"; strong: true }
            }
            Repeater {
                model: sec.nativeCheck ? sec.nativeCheck.issues : []
                Label { required property var modelData; width: nativeCol.width; wrapMode: Text.WordWrap; text: "• " + modelData; muted: true }
            }
            Label {
                width: nativeCol.width
                wrapMode: Text.WordWrap
                muted: true
                text: sec.nativeCheck ? "Those look different or aren't there while it runs. Settings, the colours and a few others still come from the Quickshell shell, which it opens when they're needed. Turning it off brings everything back."
                    : "Switching on downloads it for this version of Monolith, checks your settings, and restarts into it."
            }
            Row {
                spacing: 8
                Button { text: sec.nativeCheck ? "Switch anyway" : "Download and switch"; icon: "memory"; primary: true; onClicked: { sec.nativeAsking = false; sec.nativeSwitch(sec.nativeCheck ? ["on", "--force"] : ["on"]); } }
                Button { text: "Cancel"; onClicked: sec.nativeAsking = false }
            }
        }
    }
    SettingRow {
        icon: "waving_hand"; title: "Welcome tour"; desc: "The first-launch setup again"
        Button { text: "Show it"; onClicked: HubState.openWelcome() }
    }
    SettingRow {
        icon: "keyboard_command_key"; title: "Keybinds"; desc: "Every keybind is on the Keys page"
        Button { text: "Open"; onClicked: HubState.go("keys") }
    }

    // ── cleanup: what can go (Portage, pacman, AUR, Flatpak, whichever are here) ──
    readonly property string cleanScript: Qt.resolvedUrl("../../scripts/cleanup.sh").toString().replace("file://", "")
    property var checks: []
    Process {
        id: checkProc
        running: true
        command: ["sh", sec.cleanScript, "status"]
        stdout: StdioCollector { onStreamFinished: sec.checks = text.split("\n").filter(l => l).map(l => l.split("\t")) }
    }
    Label { text: "Clean up"; muted: true; font.pixelSize: Theme.sizeSmall; Layout.leftMargin: 6; Layout.topMargin: 8 }
    Repeater {
        model: sec.checks
        SettingRow {
            required property var modelData
            icon: ({ world: "list_alt", depclean: "account_tree", distfiles: "download", orphans: "account_tree", pkgcache: "inventory_2", aurcache: "build", flatunused: "deployed_code", flatdata: "folder_delete" })[modelData[0]] || "cleaning_services"
            title: modelData[1]; desc: modelData[2]
            // the cleaning runs in a terminal and asks before removing anything
            Button {
                text: modelData[0] === "world" ? "Show" : "Clean…"
                // start the terminal before closing the hub: closing unloads this page, and its
                // properties (the script path, the check's id) are gone after that
                onClicked: {
                    const cmd = ["sh", "-c", Prefs.terminal + " sh \"$1\" run \"$2\"", "_", sec.cleanScript, modelData[0]];
                    Quickshell.execDetached(cmd);
                    HubState.close();
                }
            }
        }
    }
    Button { text: "Check again"; icon: "refresh"; onClicked: checkProc.running = true }
}
