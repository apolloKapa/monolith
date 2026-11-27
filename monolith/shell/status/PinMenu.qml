import QtQuick
import Quickshell
import Quickshell.Wayland
import "../core"
import "../ui"

// Apps to add to Desktop mode's taskbar (its + while you arrange it, island/TaskStrip.qml): a card
// out of the taskbar like an app's menu, every app that isn't pinned yet, with a search. A click
// pins it at the end and the card stays, for another
PanelWindow {
    id: dd
    required property var modelData
    screen: modelData
    readonly property bool shown: HubState.dropScreen === modelData.name && HubState.dropKind === "pinapps" && !HubState.open

    visible: shown || card.opacity > 0.01
    WlrLayershell.namespace: "monolith-pinmenu"
    WlrLayershell.layer: WlrLayer.Overlay
    WlrLayershell.keyboardFocus: shown ? WlrKeyboardFocus.OnDemand : WlrKeyboardFocus.None
    exclusionMode: ExclusionMode.Ignore
    anchors { top: true; bottom: true; left: true; right: true }
    color: "transparent"
    mask: Region { item: dd.shown ? full : null }
    BackgroundEffect.blurRegion: Theme.blur && dd.shown && card.opacity > 0.99 ? blurShape : null
    Region { id: blurShape; item: card; radius: card.radius }
    Item { id: full; anchors.fill: parent }
    MouseArea { anchors.fill: parent; onClicked: HubState.closeDrop() }
    onShownChanged: if (shown) { query = ""; field.text = ""; field.forceInput(); }

    property string query: ""
    readonly property var pinned: Store.get("dock.pinned", null) || Prefs.dockApps.map(a => ({ id: a.desktop_id, name: a.name, icon: a.icon }))
    readonly property var apps: !shown ? [] : DesktopEntries.applications.values
        .filter(a => !a.noDisplay && !pinned.some(p => p.id === a.id || p.id + ".desktop" === a.id || p.id === a.id + ".desktop"))
        .filter(a => query === "" || a.name.toLowerCase().includes(query.toLowerCase()))
        .sort((a, b) => a.name.localeCompare(b.name))
    function pin(a) { Store.set("dock.pinned", pinned.map(p => ({ id: p.id, name: p.name, icon: p.icon })).concat([{ id: a.id, name: a.name, icon: a.icon }])); }
    function iconFor(icon) {
        if (!icon) return Quickshell.iconPath("application-x-executable");
        return String(icon).startsWith("/") ? "file://" + icon : Quickshell.iconPath(icon, "application-x-executable");
    }

    SmoothRect {
        id: card
        width: 520
        height: 440
        readonly property point at: Theme.dropPos(HubState.dropX, HubState.dropY, width, height, dd.width, dd.height)
        x: at.x
        y: at.y
        radius: Theme.corner(80, 14)
        readonly property real pad: Theme.inset(radius, 12)
        color: Theme.frame
        border.width: Theme.outlineW; border.color: Theme.outlineColor
        opacity: dd.shown ? 1 : 0
        scale: dd.shown ? 1 : Theme.popScale
        transformOrigin: Theme.dropOrigin
        Behavior on opacity { Anim { kind: dd.shown ? "enter" : "exit" } }
        Behavior on scale { Anim { kind: dd.shown ? "enter" : "exit" } }
        CardShadow {}
        MouseArea { anchors.fill: parent }
        Label { x: card.pad + 4; y: card.pad + 2; text: "Add to the taskbar"; strong: true; font.pixelSize: Theme.sizeTitle }
        Field {
            id: field
            x: card.pad; y: card.pad + 34
            width: card.width - 2 * card.pad
            placeholder: "Search apps"
            onTextChanged: dd.query = text
            onAccepted: v => { if (dd.apps.length) dd.pin(dd.apps[0]); }
            Keys.onEscapePressed: HubState.closeDrop()
        }
        GridView {
            id: grid
            x: card.pad - 4; y: field.y + field.height + 10
            width: card.width - 2 * card.pad + 8
            height: card.height - y - card.pad
            clip: true
            cellWidth: width / 5
            cellHeight: 88
            model: dd.apps
            SmoothWheel {}
            Label { anchors.centerIn: parent; visible: grid.count === 0; text: dd.query === "" ? "Every app is on the taskbar" : "No app called that"; muted: true }
            delegate: Pressable {
                required property var modelData
                width: GridView.view.cellWidth - 4
                height: 84
                color: hovered ? Theme.containerHigh : "transparent"
                radius: Theme.corner(height, 8)
                onClicked: dd.pin(modelData)
                Column {
                    anchors.centerIn: parent
                    width: parent.width - 8
                    spacing: 6
                    Image { anchors.horizontalCenter: parent.horizontalCenter; width: 38; height: 38; sourceSize: Qt.size(76, 76); source: dd.iconFor(parent.parent.modelData.icon); asynchronous: true; smooth: true; mipmap: true }
                    Label { width: parent.width; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: parent.parent.modelData.name; font.pixelSize: Theme.sizeSmall }
                }
            }
        }
    }
}
