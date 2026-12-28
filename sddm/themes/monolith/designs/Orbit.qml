// The clock at the centre of three slow rings: the outer one's bright arc is the minute going by.
import QtQuick

Item {
    id: o
    required property var ui
    readonly property real s: ui.s
    readonly property real cx: ui.across(0)
    readonly property real cy: height * 0.40
    // (its parts, each with a switch in Settings: shown unless switched off)
    function has(n) { return ui.cfg("part" + n, "true") !== "false"; }
    opacity: ui.part(0, 0.6)
    scale: 0.94 + 0.06 * ui.part(0, 0.7)
    transformOrigin: Item.Center

    component Ring: Item {
        id: r
        property real size
        property int dots
        property real dot: 4 * o.s
        property real turn: 90000
        property bool back: false
        property real first: 1
        x: o.cx - size / 2; y: o.cy - size / 2
        width: size; height: size
        Rectangle { anchors.fill: parent; radius: width / 2; color: "transparent"; border.width: Math.max(1, o.s); border.color: Qt.alpha(o.ui.colours.text, 0.14) }
        Item {
            anchors.fill: parent
            RotationAnimation on rotation { running: o.ui.moving; from: r.back ? 360 : 0; to: r.back ? 0 : 360; duration: r.turn; loops: Animation.Infinite }
            Repeater {
                model: r.dots
                Item {
                    required property int index
                    anchors.fill: parent
                    rotation: index * 360 / r.dots
                    Rectangle {
                        readonly property bool main: parent.index === 0
                        width: main ? r.dot * 3 : r.dot; height: width; radius: width / 2
                        x: (parent.width - width) / 2; y: -height / 2
                        color: main ? o.ui.colours.primary : Qt.alpha(o.ui.colours.text, 0.4)
                    }
                }
            }
        }
    }
    Ring { visible: o.has("Rings"); size: 420 * o.s; dots: 3; turn: 70000 }
    Ring { visible: o.has("Rings"); size: 540 * o.s; dots: 5; dot: 5 * o.s; turn: 130000; back: true }
    // (sixty marks, lit up to the second it is)
    Repeater {
        model: o.has("Seconds") ? 60 : 0
        Item {
            required property int index
            x: o.cx; y: o.cy
            rotation: index * 6
            Rectangle {
                readonly property bool on: parent.index <= o.ui.clock.getSeconds()
                x: -width / 2; y: -330 * o.s
                width: Math.max(2, 3 * o.s); height: (parent.index % 5 === 0 ? 20 : 12) * o.s; radius: width / 2
                color: on ? o.ui.colours.primary : Qt.alpha(o.ui.colours.text, 0.22)
                Behavior on color { ColorAnimation { duration: 400 } }
            }
        }
    }
}
