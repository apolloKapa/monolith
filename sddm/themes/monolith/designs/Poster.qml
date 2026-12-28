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
                // (never taller than the screen has room for, whatever Size is set to)
                font.pixelSize: Math.min((o.ui.clockSize === "small" ? 260 : 390) * o.s, o.height * 0.362)
                font.weight: Font.Black
                font.letterSpacing: -12 * o.s
                // (the minutes in your accent, unless that's switched off)
                color: index === 0 || o.ui.cfg("partTwoTone", "true") === "false" ? o.ui.colours.text : o.ui.colours.primary
                renderType: Text.CurveRendering
            }
        }
    }
}
