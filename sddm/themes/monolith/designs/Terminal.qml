// The text console's login, as it is at a computer without a desktop.
import QtQuick

Rectangle {
    id: o
    required property var ui
    readonly property real s: ui.s
    readonly property string mono: "monospace"
    color: Qt.darker(ui.colours.surface, ui.colours.light ? 1.0 : 1.6)
    // (the screen's lines)
    Column {
        visible: !o.ui.colours.light && o.ui.cfg("partLines", "true") !== "false"
        Repeater { model: Math.ceil(o.height / (4 * o.s)); Rectangle { width: o.width; height: 4 * o.s; color: "transparent"; Rectangle { width: parent.width; height: Math.max(1, o.s); color: Qt.rgba(0, 0, 0, 0.22) } } }
    }
    Column {
        x: 80 * o.s; y: 80 * o.s
        spacing: 12 * o.s
        opacity: o.ui.part(0, 0.3)
        Text { visible: o.ui.cfg("partHeader", "true") !== "false"; text: "Monolith " + (o.ui.cfg("version", "")) + "  (tty1)"; font.family: o.mono; font.pixelSize: 24 * o.s; color: o.ui.colours.text }
        Text { text: Qt.formatDate(o.ui.clock, "ddd MMM d") + " " + Qt.formatTime(o.ui.clock, o.ui.cfg("hour12", "false") === "true" ? "h:mm:ss AP" : "hh:mm:ss"); font.family: o.mono; font.pixelSize: 24 * o.s; color: o.ui.colours.sub; visible: o.ui.clockSize !== "off" }
        Text { text: o.ui.greeting; visible: text !== ""; font.family: o.mono; font.pixelSize: 24 * o.s; color: o.ui.colours.sub }
        Item { width: 1; height: 16 * o.s }
        Text { text: "login: " + o.ui.login; font.family: o.mono; font.pixelSize: 24 * o.s; color: o.ui.colours.text }
    }
    Text {
        x: 80 * o.s; y: o.ui.termY - height / 2
        opacity: o.ui.part(0.2, 0.3)
        text: "Password:"; font.family: o.mono; font.pixelSize: 24 * o.s; color: o.ui.colours.primary
    }
}
