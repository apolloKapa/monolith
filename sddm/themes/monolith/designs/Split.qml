// A panel down one side with everything on it, and your picture left alone beside it.
import QtQuick

Item {
    id: o
    required property var ui
    readonly property real s: ui.s
    Rectangle {
        width: o.ui.sideW; height: parent.height
        x: (o.ui.layout === "right" ? parent.width - width : 0) + (o.ui.layout === "right" ? 1 : -1) * (1 - o.ui.part(0, 0.7)) * width
        color: o.ui.colours.surface
        Rectangle {
            visible: o.ui.cfg("partEdge", "true") !== "false"
            width: Math.max(2, 3 * o.s); height: parent.height
            x: o.ui.layout === "right" ? 0 : parent.width - width
            color: o.ui.colours.primary
        }
        Text {
            x: 56 * o.s; y: 52 * o.s
            visible: o.ui.cfg("partBrand", "true") !== "false"
            text: "Monolith"
            font.family: o.ui.font; font.pixelSize: 20 * o.s; font.weight: Font.DemiBold; font.letterSpacing: 1 * o.s
            color: o.ui.colours.sub
        }
    }
}
