// The time as big as the screen lets it be, the hours over the minutes.
import QtQuick

Item {
    id: o
    required property var ui
    readonly property real s: ui.s
    readonly property bool twelve: ui.cfg("hour12", "false") === "true"
    Column {
        id: big
        visible: o.ui.clockSize !== "off"
        x: o.ui.across(width) + (1 - o.ui.part(0, 0.7)) * -40 * o.s
        y: o.height * 0.375 - height / 2
        opacity: o.ui.part(0, 0.6)
        Repeater {
            model: [o.twelve ? String((o.ui.clock.getHours() + 11) % 12 + 1).padStart(2, "0") : Qt.formatTime(o.ui.clock, "hh"), Qt.formatTime(o.ui.clock, "mm")]
            Text {
                required property int index
                required property string modelData
                text: modelData
                font.family: o.ui.font
                // (as tall as its digits, whatever room the font keeps over and under them)
                height: font.pixelSize * 0.84
                verticalAlignment: Text.AlignVCenter
                font.pixelSize: (o.ui.clockSize === "small" ? 260 : 390) * o.s
                font.weight: Font.Black
                font.letterSpacing: -12 * o.s
                color: index === 0 ? o.ui.colours.text : o.ui.colours.primary
                renderType: Text.CurveRendering
            }
        }
    }
}
