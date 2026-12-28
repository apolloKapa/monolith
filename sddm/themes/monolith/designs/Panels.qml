// Three tall panels on a dark ground, one picture running through all three: the time, you, the desktops.
import QtQuick

Item {
    id: o
    required property var ui
    // (drawn at 1440 × 810)
    readonly property real u: ui.s * 4 / 3
    readonly property var c: ui.colours
    function has(n) { return ui.cfg("part" + n, "true") !== "false"; }
    function r(px, h) { return ui.shape === "square" ? Math.min(px, 6) * u : ui.shape === "pill" && h > 0 ? h * u / 2 : px * u; }
    // (the ground between the panels; switched off, your background is there too and the panels are shaded glass)
    readonly property bool ground: has("Ground")
    readonly property color groundInk: c.light ? c.surface : Qt.darker(c.surface, 1.9)
    readonly property color pad: Qt.alpha(c.surface, 0.88)
    // (the panels that have something on them, in the order Layout gives: you to that side)
    readonly property bool clockOn: ui.clockSize !== "off" || ui.showDate || ui.greeting !== ""
    readonly property bool listOn: ui.showSession || ui.showPower
    readonly property var order: (ui.layout === "left" ? ["you", "clock", "list"] : ui.layout === "right" ? ["list", "clock", "you"] : ["clock", "you", "list"])
        .filter(k => k === "you" || (k === "clock" ? clockOn : listOn))
    function px(k) { return width / 2 - (order.length * 460 - 20) * u / 2 + Math.max(0, order.indexOf(k)) * 460 * u; }
    readonly property real py: (height - 730 * u) / 2
    readonly property bool twelve: ui.cfg("hour12", "false") === "true"
    opacity: ui.part(0, 0.6)

    // ── what Main.qml reads ──
    readonly property bool full: true
    readonly property bool rests: true
    readonly property bool covers: ground
    readonly property real boxX: px("you") + 36 * u
    readonly property real boxTop: py + 604 * u
    readonly property real boxW: 368 * u
    readonly property real boxH: 60 * u
    readonly property real boxRadius: r(18, 60)
    readonly property color boxFill: Qt.alpha(c.surface, 0.94)
    readonly property color boxLine: "transparent"
    readonly property color boxLineOn: "transparent"
    readonly property real boxLineW: Math.max(2, 2 * u)
    readonly property real boxPadL: 22 * u
    readonly property real dot: 11 * u
    readonly property real dotGap: 10 * u
    readonly property real goW: 44 * u
    readonly property real goGap: 8 * u
    readonly property real goRadius: r(12, 44)
    readonly property real goSize: 22 * u
    readonly property real faceSize: 72 * u
    readonly property real faceX: boxX
    readonly property real faceY: py + 474 * u
    readonly property color noteInk: c.text
    function step(d) { const n = ui.sessionCount; if (ui.showSession && n > 1) ui.sessionIndex = (ui.sessionIndex + d + n) % n; }
    function key(k, m) {
        if (k === Qt.Key_Backtab) { step(-1); return true; }
        if (k === Qt.Key_Tab) { step(1); return true; }
        return false;
    }

    component Ico: Text {
        property string name
        text: o.ui.glyph(name)
        visible: o.ui.symReady
        font.family: o.ui.symFont
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
        renderType: Text.CurveRendering
    }
    // a panel: its part of the picture (the same one in all three, so it runs through), then its shade
    component Pane: Item {
        id: p
        property string kind
        property real shade: 0.25
        property real foot: -1          // (a shade that grows towards the foot instead: how dark there)
        visible: o.order.indexOf(kind) !== -1
        x: o.px(kind); y: o.py
        width: 440 * o.u; height: 730 * o.u
        Item {
            anchors.fill: parent
            visible: o.ground
            clip: true
            Rectangle {
                anchors.fill: parent
                gradient: Gradient {
                    GradientStop { position: 0; color: Qt.lighter(o.c.container, o.c.light ? 1.0 : 1.15) }
                    GradientStop { position: 1; color: o.c.surface }
                }
            }
            Image {
                x: -p.x; y: -p.y
                width: o.width; height: o.height
                source: o.ground ? o.ui.bgFile : ""
                fillMode: Image.PreserveAspectCrop
                asynchronous: true
                smooth: true
            }
        }
        Rectangle {
            anchors.fill: parent
            radius: o.ground ? 0 : o.r(28)
            visible: p.foot < 0
            color: Qt.alpha(o.c.surface, Math.min(1, (o.ground ? p.shade : p.shade + 0.2) * o.ui.dimK))
        }
        Rectangle {
            anchors.fill: parent
            radius: o.ground ? 0 : o.r(28)
            visible: p.foot >= 0
            gradient: Gradient {
                GradientStop { position: 0; color: Qt.alpha(o.c.surface, o.ground ? 0 : Math.min(1, 0.2 * o.ui.dimK)) }
                GradientStop { position: 0.45; color: Qt.alpha(o.c.surface, o.ground ? 0 : Math.min(1, 0.2 * o.ui.dimK)) }
                GradientStop { position: 1; color: Qt.alpha(o.c.surface, Math.min(1, p.foot * o.ui.dimK)) }
            }
        }
        // (its round corners: the ground's colour over the picture's square ones)
        Rectangle {
            visible: o.ground
            anchors.fill: parent; anchors.margins: -12 * o.u
            radius: o.r(28) + 12 * o.u
            color: "transparent"
            border.width: 12 * o.u; border.color: o.groundInk
        }
    }

    Rectangle { anchors.fill: parent; visible: o.ground; color: o.groundInk }
    Pane { kind: "clock"; shade: 0.25 }
    Pane { kind: "you"; foot: 0.6 }
    Pane { kind: "list"; shade: 0.2 }

    // (left idle, these fade and the three panels stays: Clear when idle)
    Item {
        anchors.fill: parent
        opacity: o.ui.awake
        // the hours over the minutes, the date, your own line
        Column {
            visible: o.order.indexOf("clock") !== -1
            x: o.px("clock") + 36 * o.u; y: o.py + 30 * o.u
            Repeater {
                model: o.ui.clockSize === "off" ? [] : [o.twelve ? String((o.ui.clock.getHours() + 11) % 12 + 1).padStart(2, "0") : Qt.formatTime(o.ui.clock, "hh"), Qt.formatTime(o.ui.clock, "mm")]
                Text {
                    required property string modelData
                    text: modelData
                    // (as tall as its digits, whatever room the font keeps over and under them)
                    height: (o.ui.clockSize === "small" ? 158 : 230) * o.u
                    verticalAlignment: Text.AlignVCenter
                    font.family: o.ui.font; font.pixelSize: (o.ui.clockSize === "small" ? 170 : 250) * o.u; font.weight: Font.ExtraBold
                    font.letterSpacing: (o.ui.clockSize === "small" ? -9 : -14) * o.u
                    color: o.c.text
                    renderType: Text.NativeRendering
                }
            }
            Text {
                visible: o.ui.clockSize !== "off" && o.twelve
                topPadding: 8 * o.u
                text: Qt.formatTime(o.ui.clock, "AP")
                font.family: o.ui.font; font.pixelSize: 18 * o.u; font.weight: Font.Bold; font.letterSpacing: 3 * o.u
                color: o.c.text
            }
            Text {
                visible: o.ui.showDate
                topPadding: 14 * o.u
                text: o.ui.dateText(o.ui.clock, "dddd, d MMMM")
                font.family: o.ui.font; font.pixelSize: 18 * o.u
                color: o.c.text
            }
            Text {
                visible: o.ui.greeting !== ""
                topPadding: 8 * o.u
                width: 368 * o.u
                wrapMode: Text.Wrap
                maximumLineCount: 3
                elide: Text.ElideRight
                text: o.ui.greeting
                font.family: o.ui.font; font.pixelSize: 15 * o.u
                color: o.c.sub
            }
        }

        // you (a click goes to the next account); your picture and the password box are Main.qml's
        Text {
            x: o.boxX; y: o.py + 554 * o.u
            width: Math.min(implicitWidth, 368 * o.u); height: 36 * o.u
            elide: Text.ElideRight
            verticalAlignment: Text.AlignVCenter
            text: o.ui.userName
            font.family: o.ui.font; font.pixelSize: 28 * o.u; font.weight: Font.Bold
            color: o.c.text
            MouseArea { anchors.fill: parent; enabled: o.ui.userCount > 1; cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor; onClicked: { o.ui.nextUser(1); o.ui.typeHere(); } }
        }

        // the desktops, the chosen one lit (more than fit: the list scrolls)
        ListView {
            id: list
            visible: o.ui.showSession && o.order.indexOf("list") !== -1
            x: o.px("list") + 24 * o.u; y: o.py + 24 * o.u
            width: 392 * o.u
            height: Math.min(contentHeight, ((o.ui.showPower ? 634 : 706) - 24) * o.u)
            clip: true
            interactive: contentHeight > height
            boundsBehavior: Flickable.StopAtBounds
            spacing: 8 * o.u
            model: visible ? o.ui.sessionList : null
            currentIndex: o.ui.sessionIndex
            onCurrentIndexChanged: positionViewAtIndex(currentIndex, ListView.Contain)
            delegate: Rectangle {
                id: row
                required property string name
                required property int index
                readonly property bool chosen: index === o.ui.sessionIndex
                width: list.width; height: 58 * o.u; radius: o.r(16, 58)
                color: chosen ? o.c.primary : rm.containsMouse ? Qt.alpha(o.c.container, 0.95) : o.pad
                Behavior on color { ColorAnimation { duration: 160 } }
                Text {
                    x: 22 * o.u
                    width: parent.width - 66 * o.u
                    anchors.verticalCenter: parent.verticalCenter
                    elide: Text.ElideRight
                    text: row.name
                    font.family: o.ui.font; font.pixelSize: 17 * o.u; font.weight: row.chosen ? Font.Bold : Font.Normal
                    color: row.chosen ? o.c.primaryInk : o.c.text
                }
                Ico {
                    anchors.right: parent.right; anchors.rightMargin: 20 * o.u
                    anchors.verticalCenter: parent.verticalCenter
                    name: "check"; font.pixelSize: 20 * o.u; color: o.c.primaryInk
                    opacity: row.chosen ? 1 : 0
                    Behavior on opacity { NumberAnimation { duration: 160 } }
                }
                MouseArea { id: rm; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: { o.ui.sessionIndex = row.index; o.ui.typeHere(); } }
            }
        }

        // sleep, restart, power off at the foot, each with its word
    }

    component Foot: Rectangle {
        id: b
        property string icon
        property string word
        signal clicked
        width: (392 * o.u - (parent.shown - 1) * 8 * o.u) / Math.max(1, parent.shown); height: 56 * o.u; radius: o.r(16, 56)
        color: fm.containsMouse ? Qt.alpha(o.c.container, 0.95) : o.pad
        Behavior on color { ColorAnimation { duration: 150 } }
        // (pressed: it gives a little)
        scale: fm.pressed ? 0.96 : 1
        Behavior on scale { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
        Row {
            anchors.centerIn: parent
            spacing: 8 * o.u
            Ico { name: b.icon; font.pixelSize: 20 * o.u; color: o.c.text; anchors.verticalCenter: parent.verticalCenter }
            Text {
                visible: o.has("Labels") || !o.ui.symReady
                text: b.word
                font.family: o.ui.font; font.pixelSize: 13 * o.u
                color: o.c.text
                anchors.verticalCenter: parent.verticalCenter
            }
        }
        MouseArea { id: fm; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: b.clicked() }
    }
    // (left idle, these fade and the three panels stays: Clear when idle)
    Item {
        anchors.fill: parent
        opacity: o.ui.awake
        Row {
            visible: o.ui.showPower && o.order.indexOf("list") !== -1
            readonly property int shown: (o.ui.canSleep ? 1 : 0) + (o.ui.canRestart ? 1 : 0) + (o.ui.canOff ? 1 : 0)
            x: o.px("list") + 24 * o.u; y: o.py + 650 * o.u
            spacing: 8 * o.u
            Foot { icon: "bedtime"; word: o.ui.cfg("t_sleep", "Sleep"); visible: o.ui.canSleep; onClicked: o.ui.sleep() }
            Foot { icon: "restart_alt"; word: o.ui.cfg("t_restart", "Restart"); visible: o.ui.canRestart; onClicked: o.ui.restart() }
            Foot { icon: "power_settings_new"; word: o.ui.cfg("t_off", "Power off"); visible: o.ui.canOff; onClicked: o.ui.powerOff() }
        }
    }
}
