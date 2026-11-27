pragma Singleton
import QtQuick
import Quickshell

// The shell run as the native shell's helper (MONOLITH_HELPER): "hub" shows a hub page (Settings,
// mostly) and quits when it closes; "palette" makes the colours for the wallpaper (matugen, the
// palette file, the apps' colours) and quits; "services" stays and runs only what the native shell
// can't do yet (Desktop mode's window handling, Hyprland's Alt+Tab). Either way none of its bars, wallpaper, lock or
// background services: the native shell has those.
Singleton {
    readonly property string mode: Quickshell.env("MONOLITH_HELPER") || ""
    readonly property bool on: mode !== ""
    readonly property bool full: mode === ""
    readonly property bool hub: mode === "hub"
    // running for as long as the native shell runs: Desktop mode's windows (sizes, minimising,
    // snapping), Alt+Tab on Hyprland, the equaliser at login…
    readonly property bool services: mode === "services"
    // the page to open ("settings" by default) and Settings' section
    readonly property string page: Quickshell.env("MONOLITH_HELPER_PAGE") || "settings"
    readonly property string section: Quickshell.env("MONOLITH_HELPER_SECTION") || ""
}
