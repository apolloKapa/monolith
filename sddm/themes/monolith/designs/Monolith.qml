// A black slab standing in a desert at night, the full moon behind it: the time, you and the password on the slab.
import QtQuick
import QtQuick.Window

Item {
    id: o
    required property var ui
    // (the scene is drawn 810 high and always fills the screen's height; the corners keep the usual size)
    readonly property real m: height / 810
    readonly property real u: ui.s * 4 / 3
    readonly property var c: ui.colours
    function has(n) { return ui.cfg("part" + n, "true") !== "false"; }
    function r(px, h) { return ui.shape === "square" ? Math.min(px, 6) * u : ui.shape === "pill" && h > 0 ? h * u / 2 : px * u; }
    // (the desert: a picture in the theme. Switched off, or not there, your own background shows)
    readonly property bool sceneOn: has("Scene") && scene.status !== Image.Error
    readonly property bool slabOn: has("Slab")
    // (the slab's middle: where Layout says, as far as the picture reaches)
    readonly property real cx: sceneOn ? (width >= 2120 * m ? width / 2 : Math.max(width - 1060 * m, Math.min(1060 * m, ui.across(0)))) : Math.max(200 * m, Math.min(width - 200 * m, ui.across(0)))
    readonly property real sy: 92 * m
    // (the session's line gone: you and the password stand lower)
    readonly property real low: session.visible ? 0 : 40 * m
    readonly property bool dark: slabOn || sceneOn
    readonly property color ink: dark && c.light ? "#f4f4f4" : c.text
    readonly property color dim: dark && c.light ? "#c4c4c4" : c.sub
    readonly property color lit: dark && c.light ? "#ffffff" : c.primary
    // (no slab: the time is on the moon)
    readonly property color timeInk: !slabOn && sceneOn ? "#141414" : ink
    readonly property color pad: Qt.alpha(c.surface, 0.9)
    opacity: ui.part(0, 0.6)

    // ── what Main.qml reads ──
    readonly property bool full: true
    readonly property bool rests: true
    readonly property bool covers: sceneOn
    readonly property real boxX: cx - 116 * m
    readonly property real boxTop: sy + 480 * m + low
    readonly property real boxW: 232 * m
    readonly property real boxH: 52 * m
    readonly property real boxRadius: 0
    readonly property color boxFill: "transparent"
    readonly property real boxLineW: 0
    readonly property real boxPadL: 0
    readonly property real boxPadR: 6 * m
    readonly property color boxInk: ink
    readonly property color boxCaret: lit
    readonly property color boxHintInk: Qt.alpha(ink, 0.55)
    readonly property real dot: 10 * m
    readonly property real dotGap: 9 * m
    readonly property real goW: 36 * m
    readonly property real goH: 44 * m
    readonly property real goGap: 0
    readonly property real goRadius: 0
    readonly property color goFill: "transparent"
    readonly property color goInk: ink
    readonly property real goSize: 22 * m
    readonly property real faceSize: 56 * m
    readonly property real faceX: cx - 28 * m
    readonly property real faceY: sy + 384 * m + low
    readonly property color faceFill: lit
    readonly property color faceInk: dark && c.light ? "#141414" : c.primaryInk
    readonly property real noteX: cx
    readonly property real noteY: sy + 624 * m
    readonly property color noteInk: ink
    readonly property real menuX: cx - 130 * ui.s
    readonly property real menuY: sy + 540 * m
    function key(k, m) {
        if (k === Qt.Key_Tab || k === Qt.Key_Backtab) { if (ui.showSession && ui.sessionCount > 1) ui.openSessions(); return true; }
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
    component Btn: Rectangle {
        id: b
        property string icon
        signal clicked
        readonly property bool hovered: bm.containsMouse
        width: 44 * o.u; height: width; radius: o.r(22, 44)
        color: hovered ? Qt.alpha(o.c.container, 0.95) : o.pad
        Behavior on color { ColorAnimation { duration: 150 } }
        // (pressed: it gives a little)
        scale: bm.pressed ? 0.92 : 1
        Behavior on scale { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
        Ico { anchors.centerIn: parent; name: b.icon; font.pixelSize: 19 * o.u; color: b.hovered ? o.c.text : o.c.sub }
        MouseArea { id: bm; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: b.clicked() }
    }

    // the desert and the moon (black beyond its ends, on a screen wider than the picture)
    Rectangle { anchors.fill: parent; visible: o.sceneOn; color: "#050505" }
    Image {
        id: scene
        visible: o.sceneOn
        // (moving: it drifts a little behind the slab, no further than the picture reaches)
        readonly property real spare: Math.max(0, Math.min(1060 * o.m - o.cx, o.cx + 1060 * o.m - o.width, 10 * o.m))
        x: o.cx - 1060 * o.m + (o.ui.moving ? o.ui.driftX * spare : 0)
        width: 2120 * o.m; height: 810 * o.m
        source: o.has("Scene") ? "Monolith.png" : ""
        sourceSize.height: Math.min(2160, Math.ceil(o.height * Screen.devicePixelRatio))
        asynchronous: true
        smooth: true
        opacity: status === Image.Ready ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: 500; easing.type: Easing.OutCubic } }
    }
    // (Shade past its middle darkens the scene too)
    Rectangle { anchors.fill: parent; visible: o.sceneOn && o.ui.dimK > 1; color: Qt.rgba(0, 0, 0, Math.min(0.6, (o.ui.dimK - 1) * 0.5)) }

    // the slab with its lit edges and its shadow: a picture too; drawn plainly if that isn't there
    Image {
        id: slab
        visible: o.slabOn
        x: o.cx - 224 * o.m; y: 88 * o.m
        width: 448 * o.m; height: 722 * o.m
        source: o.slabOn ? "MonolithSlab.png" : ""
        sourceSize.height: Math.min(1925, Math.ceil(height * Screen.devicePixelRatio))
        smooth: true
    }
    Rectangle {
        visible: o.slabOn && slab.status === Image.Error
        x: o.cx - 160 * o.m; y: o.sy
        width: 320 * o.m; height: 610 * o.m
        gradient: Gradient {
            orientation: Gradient.Horizontal
            GradientStop { position: 0; color: "#262626" }
            GradientStop { position: 1; color: "#0a0a0a" }
        }
        Rectangle { width: Math.max(1, 2 * o.m); height: parent.height; color: Qt.rgba(1, 1, 1, 0.55) }
        Rectangle { width: parent.width; height: Math.max(1, 2 * o.m); color: Qt.rgba(1, 1, 1, 0.55) }
    }

    // (left idle, these fade and the desert with its slab stays: Clear when idle)
    Item {
        anchors.fill: parent
        opacity: o.ui.awake
        // the hours over the minutes, the date, your own line
        Column {
            x: o.cx - width / 2
            y: o.sy + 40 * o.m
            Repeater {
                model: o.ui.clockSize === "off" ? [] : [o.ui.cfg("hour12", "false") === "true" ? String((o.ui.clock.getHours() + 11) % 12 + 1).padStart(2, "0") : Qt.formatTime(o.ui.clock, "hh"), Qt.formatTime(o.ui.clock, "mm")]
                Text {
                    required property string modelData
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: modelData
                    // (as tall as its digits, whatever room the font keeps over and under them)
                    height: (o.ui.clockSize === "small" ? 92 : 122) * o.m
                    verticalAlignment: Text.AlignVCenter
                    font.family: o.ui.font; font.pixelSize: (o.ui.clockSize === "small" ? 96 : 128) * o.m; font.weight: Font.ExtraLight
                    font.letterSpacing: -4 * o.m
                    color: o.timeInk
                    renderType: Text.CurveRendering
                }
            }
            Text {
                anchors.horizontalCenter: parent.horizontalCenter
                visible: o.ui.clockSize !== "off" && o.ui.cfg("hour12", "false") === "true"
                text: Qt.formatTime(o.ui.clock, "AP")
                font.family: o.ui.font; font.pixelSize: 14 * o.m; font.weight: Font.Bold; font.letterSpacing: 3 * o.m
                color: o.timeInk
            }
            Text {
                anchors.horizontalCenter: parent.horizontalCenter
                visible: o.ui.showDate
                topPadding: 10 * o.m
                text: o.ui.dateText(o.ui.clock, "dddd, d MMMM")
                font.family: o.ui.font; font.pixelSize: 14 * o.m
                color: !o.slabOn && o.sceneOn ? "#3a3a3a" : o.dim
            }
            Text {
                anchors.horizontalCenter: parent.horizontalCenter
                visible: o.ui.greeting !== ""
                topPadding: 6 * o.m
                width: Math.min(implicitWidth, 288 * o.m)
                elide: Text.ElideRight
                text: o.ui.greeting
                font.family: o.ui.font; font.pixelSize: 13 * o.m
                color: !o.slabOn && o.sceneOn ? "#3a3a3a" : o.dim
            }
        }

        // (no slab: a dark pad keeps you, the password and the session readable on the sand)
        Rectangle {
            visible: !o.slabOn
            x: o.cx - 176 * o.m
            y: o.sy + (o.ui.showFace ? 366 : 436) * o.m + o.low
            width: 352 * o.m
            height: o.sy + (session.visible ? 602 : 562) * o.m - y
            radius: o.r(18, 0)
            color: Qt.rgba(0.04, 0.04, 0.04, 0.62)
        }
        // you (a click goes to the next account), the line the password is typed over, the session
        Text {
            x: o.cx - width / 2
            y: o.sy + 454 * o.m + o.low
            width: Math.min(implicitWidth, 288 * o.m)
            elide: Text.ElideRight
            text: o.ui.userName
            font.family: o.ui.font; font.pixelSize: 20 * o.m; font.weight: Font.Bold
            color: o.ink
            MouseArea { anchors.fill: parent; enabled: o.ui.userCount > 1; cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor; onClicked: { o.ui.nextUser(1); o.ui.typeHere(); } }
        }
        Rectangle {
            visible: o.has("Line")
            x: o.boxX + o.ui.shakeBy; y: o.boxTop + 50 * o.m
            width: o.boxW; height: Math.max(1, 2 * o.m)
            color: o.ui.message !== "" ? o.c.error : o.lit
            Behavior on color { ColorAnimation { duration: 200 } }
        }
        Rectangle {
            id: session
            visible: o.ui.showSession && (o.ui.sessionCount > 1 || o.ui.sessionName !== "")
            x: o.cx - width / 2; y: o.sy + 544 * o.m
            width: sessRow.implicitWidth + 28 * o.m; height: 44 * o.m; radius: o.r(12, 44)
            color: sessMouse.containsMouse || o.ui.sessionsOpen ? Qt.rgba(1, 1, 1, 0.08) : "transparent"
            Behavior on color { ColorAnimation { duration: 150 } }
            Row {
                id: sessRow
                anchors.centerIn: parent
                spacing: 8 * o.m
                Ico { visible: !o.ui.showSessionName && o.ui.symReady; name: "desktop_windows"; font.pixelSize: 18 * o.m; color: o.dim; anchors.verticalCenter: parent.verticalCenter }
                Text {
                    visible: o.ui.showSessionName || !o.ui.symReady
                    text: o.ui.sessionName
                    font.family: o.ui.font; font.pixelSize: 14 * o.m
                    color: o.dim
                    anchors.verticalCenter: parent.verticalCenter
                }
                Ico {
                    visible: o.ui.sessionCount > 1 && o.ui.symReady
                    name: "expand_more"; font.pixelSize: 16 * o.m; color: o.dim
                    anchors.verticalCenter: parent.verticalCenter
                    rotation: o.ui.sessionsOpen ? 180 : 0
                    Behavior on rotation { NumberAnimation { duration: 260; easing.type: Easing.OutCubic } }
                }
            }
            MouseArea { id: sessMouse; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: if (o.ui.sessionCount > 1) o.ui.openSessions() }
        }

        // sleep, restart, power off, bottom right
        Row {
            visible: o.ui.showPower
            x: o.ui.powerX(width, 44 * o.u, 8 * o.u, 40 * o.u); y: o.height - 84 * o.u
            spacing: 8 * o.u
            Text {
                anchors.verticalCenter: parent.verticalCenter
                text: sleepB.hovered ? o.ui.cfg("t_sleep", "Sleep") : restartB.hovered ? o.ui.cfg("t_restart", "Restart") : offB.hovered ? o.ui.cfg("t_off", "Power off") : ""
                font.family: o.ui.font; font.pixelSize: 14 * o.u
                color: o.sceneOn ? "#e2e2e2" : o.c.text
                rightPadding: 6 * o.u
            }
            Btn { id: sleepB; icon: "bedtime"; visible: o.ui.canSleep; onClicked: o.ui.sleep() }
            Btn { id: restartB; icon: "restart_alt"; visible: o.ui.canRestart; onClicked: o.ui.restart() }
            Btn { id: offB; icon: "power_settings_new"; visible: o.ui.canOff; onClicked: o.ui.powerOff() }
        }
    }
}
