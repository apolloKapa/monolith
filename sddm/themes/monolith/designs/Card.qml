// A window in the middle with you on it, the time in a line along the top.
import QtQuick

Item {
    id: o
    required property var ui
    readonly property real s: ui.s
    Rectangle {
        width: 520 * o.s; height: 440 * o.s
        x: o.ui.across(width); y: o.height * 0.5 - height / 2 + (1 - o.ui.part(0.1, 0.6)) * 30 * o.s
        opacity: o.ui.part(0.1, 0.6)
        radius: o.ui.shape === "square" ? 8 * o.s : 32 * o.s
        color: Qt.alpha(o.ui.colours.surface, 0.86)
        border.width: Math.max(1, o.s); border.color: Qt.alpha(o.ui.colours.outline, 0.6)
        Text {
            anchors.horizontalCenter: parent.horizontalCenter
            y: (o.ui.showFace ? 206 : 120) * o.s
            text: o.ui.userName
            font.family: o.ui.font; font.pixelSize: 28 * o.s; font.weight: Font.DemiBold
            color: o.ui.colours.text
        }
        Text {
            anchors.horizontalCenter: parent.horizontalCenter
            y: (o.ui.showFace ? 246 : 160) * o.s
            visible: o.ui.greeting !== ""
            text: o.ui.greeting
            font.family: o.ui.font; font.pixelSize: 16 * o.s
            color: o.ui.colours.sub
        }
    }
    Rectangle {
        width: parent.width; height: 44 * o.s
        y: -(1 - o.ui.part(0, 0.5)) * height
        visible: line.text !== "" && o.ui.cfg("partTopBar", "true") !== "false"
        color: Qt.alpha(o.ui.colours.surface, 0.72)
        Text {
            id: line
            anchors.centerIn: parent
            text: (o.ui.showDate ? o.ui.dateText(o.ui.clock, "dddd d MMMM") : "") + (o.ui.showDate && o.ui.clockSize !== "off" ? "   " : "")
                + (o.ui.clockSize === "off" ? "" : o.ui.cfg("hour12", "false") === "true" ? Qt.formatTime(o.ui.clock, "h:mm AP") : Qt.formatTime(o.ui.clock, "hh:mm"))
            font.family: o.ui.font; font.pixelSize: 18 * o.s; font.weight: Font.DemiBold
            color: o.ui.colours.text
        }
    }
}
