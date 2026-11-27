//@ pragma UseQApplication
import QtQuick
import Quickshell
import Quickshell.Io
import "core"
import "status"
import "island"
import "hub"
import "dock"
import "wall"
import "lock"
import "capture"
import "apps"

// Monolith: the island on every screen (bar + every page), the dock, notification popups, the OSD.
ShellRoot {
    // windows that are rarely up (the capture overlay, the wallpaper picker, the widget editor,
    // the welcome…) exist only while they're used, plus a moment to animate away: hidden windows
    // still cost memory on every screen
    component Lazy: Item {
        property bool when: false
        property int linger: 800
        readonly property bool on: when || after.running
        Timer { id: after; interval: parent.linger; onTriggered: tidy.restart() }
        onWhenChanged: if (!when) after.restart()
    }
    // once something big has gone (a window above, a menu): a garbage collection a moment later,
    // so what it held (its objects, the pictures they kept) is let go instead of waiting
    Timer { id: tidy; interval: 1500; onTriggered: gc() }
    Connections { target: HubState; function onOpenChanged() { if (!HubState.open) tidy.restart(); } }
    Variants { model: Helper.full ? (Quickshell.screens) : []; Background {} }
    Variants { model: Helper.full ? (Quickshell.screens) : []; Reserve {} }
    Variants { model: Helper.full ? (Quickshell.screens) : []; Frame {} }
    Variants { model: (Helper.full || Helper.hub) ? (Quickshell.screens) : []; Island {} }
    Variants { model: Helper.full ? (Quickshell.screens) : []; SideBar {} }
    Variants { model: Helper.full ? (Quickshell.screens) : []; MiniBars {} }
    Variants { model: Helper.full ? (Quickshell.screens) : []; Dock {} }
    Variants { model: Helper.full ? (Quickshell.screens) : []; Popups {} }
    Variants { model: Helper.full ? (Quickshell.screens) : []; Thrown {} }
    Lazy { id: peekL; when: HubState.peekScreen !== "" }
    Variants { model: Helper.full ? (peekL.on ? Quickshell.screens : []) : []; MediaPeek {} }
    Lazy { id: notifL; when: HubState.dropScreen !== "" && HubState.dropKind === "notifications"; linger: 400 }
    Variants { model: Helper.full ? (notifL.on ? Quickshell.screens : []) : []; NotifDrop {} }
    Lazy { id: soundL; when: HubState.dropScreen !== "" && HubState.dropKind === "sound"; linger: 400 }
    Variants { model: Helper.full ? (soundL.on ? Quickshell.screens : []) : []; SoundDrop {} }
    Lazy { id: trayL; when: HubState.dropScreen !== "" && HubState.dropKind === "tray"; linger: 400 }
    Variants { model: Helper.full ? (trayL.on ? Quickshell.screens : []) : []; TrayMenu {} }
    Lazy { id: taskL; when: HubState.dropScreen !== "" && HubState.dropKind === "task"; linger: 400 }
    Variants { model: Helper.full ? (taskL.on ? Quickshell.screens : []) : []; TaskMenu {} }
    // (the start button's logo, picked: holding it, island/TaskStrip.qml)
    Lazy { id: logoL; when: HubState.dropScreen !== "" && HubState.dropKind === "logo"; linger: 400 }
    Variants { model: Helper.full ? (logoL.on ? Quickshell.screens : []) : []; LogoMenu {} }
    Lazy { id: pinL; when: HubState.dropScreen !== "" && HubState.dropKind === "pinapps"; linger: 400 }
    Variants { model: Helper.full ? (pinL.on ? Quickshell.screens : []) : []; PinMenu {} }
    Lazy { id: sysL; when: HubState.dropScreen !== "" && HubState.dropKind === "system"; linger: 400 }
    Variants { model: Helper.full ? (sysL.on ? Quickshell.screens : []) : []; SysDrop {} }
    Variants { model: Helper.full ? (Quickshell.screens) : []; Osd {} }
    Lazy { id: capL; when: Capture.active || Capture.freezing; linger: 300 }
    Variants { model: Helper.full ? (capL.on ? Quickshell.screens : []) : []; CaptureOverlay {} }
    // (kept until the Blackwall has taken it, with the Cyberpunk style)
    Lazy { id: prevL; when: Capture.previewFile !== ""; linger: Math.max(600, Theme.fxOutMs + 150) }
    Variants { model: Helper.full ? (prevL.on ? Quickshell.screens : []) : []; ShotPreview {} }
    Variants { model: Helper.full ? (Capture.pins.map(p => p.id)) : []; Pin {} }
    Variants { model: Helper.full ? (Capture.countdown > 0 ? Quickshell.screens : []) : []; Countdown {} }
    LazyLoader { active: Helper.full && (Capture.editFile !== ""); ShotEditor {} }
    Variants { model: Helper.full ? (GameMode.overlay ? Quickshell.screens : []) : []; PerfOverlay {} }
    Lazy { id: dimL; when: Idle.dimming }
    Variants { model: Helper.full ? (dimL.on ? Quickshell.screens : []) : []; Dim {} }
    // shutting down, restarting, logging out, sleeping: the screens blur and say so
    Variants { model: Helper.full ? (Power.going !== "" ? Quickshell.screens : []) : []; Goodbye {} }
    Lazy { id: wallL; when: HubState.wallOpen; linger: 1200 }
    Variants { model: (Helper.full || Helper.hub) ? (wallL.on ? Quickshell.screens : []) : []; WallpaperPicker {} }
    // (the bar's menu: a click on an empty part of it, status/BarMenu.qml)
    Lazy { id: barMenuL; when: HubState.barMenu.screen !== ""; linger: 400 }
    Variants { model: Helper.full ? (barMenuL.on ? Quickshell.screens : []) : []; BarMenu {} }
    // (Desktop mode on Hyprland: where a dragged window will go, and a window's menu from its
    // title bar: status/TilePreview.qml, status/WindowMenu.qml)
    Lazy { id: tileL; when: Desk.preview.on; linger: 700 }
    Variants { model: (Helper.full || Helper.services) ? (tileL.on ? Quickshell.screens : []) : []; TilePreview {} }
    Lazy { id: winMenuL; when: Desk.winMenu !== null; linger: 400 }
    Variants { model: (Helper.full || Helper.services) ? (winMenuL.on ? Quickshell.screens : []) : []; WindowMenu {} }
    Lazy { id: menuL; when: HubState.deskMenu.screen !== ""; linger: 400 }
    Variants { model: Helper.full ? (menuL.on ? Quickshell.screens : []) : []; DesktopMenu {} }
    LazyLoader { active: (Helper.full || Helper.hub) && (AppImages.opened); AppImagesWindow {} }
    Lazy { id: welcomeL; when: HubState.welcomeOpen; linger: 1500 }
    Variants { model: Helper.full ? (welcomeL.on ? Quickshell.screens : []) : []; Welcome {} }
    Variants { model: Helper.full ? (Quickshell.screens) : []; QuickAccess {} }
    // Alt+Tab on Hyprland (niri has its own): there while you cycle
    Variants { model: (Helper.full || Helper.services) ? (HyprSwitch.active ? Quickshell.screens : []) : []; WindowSwitcher {} }
    Lazy { id: editL; when: HubState.editWidgets !== ""; linger: 400 }
    Variants { model: (Helper.full || Helper.hub) ? (editL.on ? Quickshell.screens : []) : []; WidgetEditor {} }
    LazyLoader { active: Helper.full; LockScreen {} }
    LazyLoader { active: Helper.full; PolkitDialog {} }
    // start the services that run on their own
    // the native shell's helper: only what it asked for (see core/Helper.qml)
    Timer { id: helperQuit; interval: 1500; onTriggered: Qt.quit() }
    Connections { target: HubState; enabled: Helper.hub; function onOpenChanged() { if (!HubState.open) helperQuit.restart(); else helperQuit.stop(); } }
    // ("palette": the colours made, the apps' written, then gone)
    property real helperT0: 0
    Timer {
        running: Helper.mode === "palette"; interval: 500; repeat: true
        onTriggered: { const t = Date.now() - helperT0; if ((!Wall.paletteBusy && t > 4000) || t > 30000) Qt.quit(); }
    }
    Component.onCompleted: {
        if (Helper.mode === "palette") { helperT0 = Date.now(); AppColours.targets; Wall.makePalette(Wall.path); return; }
        // ("services": Desktop mode's window handling and the rest the native shell has no part of yet)
        if (Helper.services) { HyprMouse.held; NiriShell.passes; AltTab.follow; HyprSwitch.on; Profiles.current; Eq.enabled; Desk.on; LoginSync.key; return; }
        if (Helper.hub) { AppColours.targets; Qt.callLater(() => { if (Helper.page === "settings") HubState.openSettings(Helper.section); else HubState.show(Helper.page); }); return; }
        Notifs.dnd; AudioBalance.value; HyprMouse.held; Idle.enabled; Wall.path; Wellbeing.loaded; Updates.available; NightLight.enabled; AppColours.targets; NiriShell.passes; AltTab.follow; HyprSwitch.on; Profiles.current; Eq.enabled; Desk.on; LoginSync.key; if (Store.loaded && Store.get("welcome.done", false) !== true) welcome.start(); }
    // the icon font (Material Symbols Rounded): every icon is drawn with it. Not there (a fresh
    // install, a distro without it): fetch it, then restart so the shell can use it
    Process {
        id: iconFont
        running: Helper.full && Qt.fontFamilies().indexOf("Material Symbols Rounded") === -1
        command: ["sh", Qt.resolvedUrl("scripts/icon-font.sh").toString().replace("file://", "")]
        onExited: code => { if (code === 10) Quickshell.execDetached([Quickshell.env("HOME") + "/.local/bin/monolith", "restart"]); }
    }
    // the Cyberpunk style's icons (Material Symbols Sharp), fetched the same way once it's picked
    Process {
        running: Helper.full && Theme.chamfer && !Theme.sharpIcons && !iconFont.running
        command: ["sh", Qt.resolvedUrl("scripts/icon-font.sh").toString().replace("file://", ""), "Sharp"]
        onExited: code => { if (code === 10) Quickshell.execDetached([Quickshell.env("HOME") + "/.local/bin/monolith", "restart"]); }
    }
    // first launch: the welcome tour
    Connections {
        target: Store
        function onLoadedChanged() { if (Helper.full && Store.loaded && Store.get("welcome.done", false) !== true) welcome.start(); }
    }
    Timer { id: welcome; interval: 1800; onTriggered: HubState.openWelcome() }
}
