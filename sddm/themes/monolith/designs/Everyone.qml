// Everyone with an account here, a tall card each: the one logging in is the big light one.
import QtQuick

Item {
    id: o
    required property var ui
    // (drawn at 1440 × 810)
    readonly property real u: ui.s * 4 / 3
    readonly property var c: ui.colours
    function has(n) { return ui.cfg("part" + n, "true") !== "false"; }
    // (corners: as drawn, all the way round under Pill where h is given, small under Square)
    function r(px, h) { return ui.shape === "square" ? Math.min(px, 6) * u : ui.shape === "pill" && h > 0 ? h * u / 2 : px * u; }
    readonly property real cx: Math.max(240 * u, Math.min(width - 240 * u, ui.across(0)))
    readonly property real ty: (height - 810 * u) / 2 + 140 * u
    readonly property color pad: Qt.alpha(c.surface, 0.9)
    opacity: ui.part(0, 0.6)

    // ── what Main.qml reads ──
    readonly property bool full: true
    readonly property real boxX: cx - 172 * u
    readonly property real boxTop: ty + 394 * u
    readonly property real boxW: 344 * u
    readonly property real boxH: 60 * u
    readonly property real boxRadius: r(18, 60)
    readonly property color boxFill: c.primaryInk
    readonly property color boxLine: "transparent"
    readonly property color boxLineOn: "transparent"
    readonly property color boxLineBad: c.error
    readonly property real boxLineW: Math.max(2, 2 * u)
    readonly property real boxPadL: 22 * u
    readonly property color boxInk: c.primary
    readonly property color boxCaret: c.primary
    readonly property color boxHintInk: Qt.alpha(c.primary, 0.6)
    readonly property real dot: 11 * u
    readonly property real dotGap: 10 * u
    readonly property real goW: 44 * u
    readonly property real goGap: 8 * u
    readonly property real goRadius: r(12, 44)
    readonly property real goSize: 22 * u
    readonly property real faceSize: 190 * u
    // (no picture: the card's own big letter stands there, so Main's little one stays unseen)
    readonly property color faceFill: "transparent"
    readonly property color faceInk: "transparent"
    readonly property real faceX: cx - 95 * u
    readonly property real faceY: ty + 40 * u
    readonly property real noteX: cx
    readonly property real noteY: ty + 494 * u
    readonly property color noteInk: c.text
    readonly property real menuX: 40 * u
    readonly property real menuY: height - 94 * u
    function key(k, m) {
        if (k === Qt.Key_Left) { ui.nextUser(-1); return true; }
        if (k === Qt.Key_Right) { ui.nextUser(1); return true; }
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

    // the time and the date on one line, your own line under it
    Column {
        x: o.cx - width / 2
        y: o.ty - 100 * o.u
        spacing: 4 * o.u
        Row {
            anchors.horizontalCenter: parent.horizontalCenter
            spacing: 22 * o.u
            Text {
                anchors.verticalCenter: parent.verticalCenter
                visible: o.ui.clockSize !== "off"
                text: o.ui.cfg("hour12", "false") === "true" ? Qt.formatTime(o.ui.clock, "h:mm AP") : Qt.formatTime(o.ui.clock, "hh:mm")
                font.family: o.ui.font; font.pixelSize: (o.ui.clockSize === "small" ? 30 : 44) * o.u; font.weight: Font.Bold
                color: o.c.text
            }
            Text {
                anchors.verticalCenter: parent.verticalCenter
                visible: o.ui.showDate
                text: o.ui.dateText(o.ui.clock, "dddd, d MMMM")
                font.family: o.ui.font; font.pixelSize: 17 * o.u
                color: o.c.text
            }
        }
        Text {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: o.ui.greeting !== ""
            text: o.ui.greeting
            font.family: o.ui.font; font.pixelSize: 15 * o.u
            color: o.c.sub
        }
    }

    // the cards: the chosen one in the middle, the others each side (more than fit slide by)
    Repeater {
        model: o.ui.userList
        delegate: Rectangle {
            id: card
            required property string name
            required property string realName
            required property int index
            // (how many places from the chosen one, counted round the nearer way: the row has no end)
            readonly property int d: { const n = Math.max(1, o.ui.userCount), h = Math.floor(n / 2); return ((index - o.ui.userIndex + n + h) % n) - h; }
            readonly property int far: Math.abs(d)
            readonly property bool chosen: d === 0
            readonly property string shown: realName !== "" && !o.ui.loginNames ? realName : name
            visible: (chosen || o.has("Others")) && opacity > 0.01
            z: chosen ? 2 : 1
            width: (chosen ? 400 : 250) * o.u
            height: (chosen ? 480 : 380) * o.u
            x: o.cx - width / 2 + (chosen ? 0 : (d > 0 ? 1 : -1) * (347 + (far - 1) * 272) * o.u)
            y: o.ty + 240 * o.u - height / 2
            radius: o.r(chosen ? 32 : 26)
            color: chosen ? o.c.primary : cm.containsMouse ? Qt.alpha(Qt.lighter(o.c.container, 1.15), 0.95) : Qt.alpha(o.c.container, 0.92)
            opacity: far <= 1 ? 1 : far === 2 ? 0.5 : 0
            Behavior on x { NumberAnimation { duration: 340; easing.type: Easing.OutCubic } }
            Behavior on width { NumberAnimation { duration: 340; easing.type: Easing.OutCubic } }
            Behavior on height { NumberAnimation { duration: 340; easing.type: Easing.OutCubic } }
            Behavior on opacity { NumberAnimation { duration: 240 } }
            Behavior on color { ColorAnimation { duration: 240 } }
            // (their letter; the chosen one's picture, when they have one, is put over it by Main.qml)
            Text {
                anchors.horizontalCenter: parent.horizontalCenter
                y: (card.chosen ? 30 : 24) * o.u
                height: (card.chosen ? 210 : 289) * o.u
                verticalAlignment: Text.AlignVCenter
                visible: !(card.chosen && o.ui.hasFace)
                text: card.shown.length > 0 ? card.shown[0].toUpperCase() : "?"
                font.family: o.ui.font; font.pixelSize: (card.chosen ? 210 : 170) * o.u; font.weight: card.chosen ? Font.ExtraBold : Font.Bold
                color: card.chosen ? o.c.primaryInk : Qt.alpha(o.c.text, 0.42)
                renderType: Text.NativeRendering
            }
            Column {
                anchors.horizontalCenter: parent.horizontalCenter
                // (the chosen one's: halfway between the letter and the password; the others': at the foot)
                y: card.chosen ? (317 - height / o.u / 2) * o.u : parent.height - 24 * o.u - height
                Text {
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: Math.min(implicitWidth, card.width - 32 * o.u)
                    elide: Text.ElideRight
                    text: card.shown
                    font.family: o.ui.font; font.pixelSize: (card.chosen ? 30 : 20) * o.u; font.weight: card.chosen ? Font.Bold : Font.Normal
                    color: card.chosen ? o.c.primaryInk : o.c.text
                }
                Text {
                    anchors.horizontalCenter: parent.horizontalCenter
                    visible: o.has("Hint") && text !== ""
                    text: !card.chosen ? o.ui.cfg("t_switch", "Click to switch")
                        : card.name === o.ui.lastLogin ? o.ui.cfg("t_last", "Last to log in") : card.shown !== card.name ? card.name : ""
                    font.family: o.ui.font; font.pixelSize: (card.chosen ? 14 : 13) * o.u
                    color: card.chosen ? Qt.alpha(o.c.primaryInk, 0.72) : o.c.sub
                }
            }
            MouseArea {
                id: cm
                anchors.fill: parent
                enabled: !card.chosen
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: { o.ui.pickUser(card.index); o.ui.typeHere(); }
            }
        }
    }

    // the session, bottom left
    Rectangle {
        id: chip
        visible: o.ui.showSession && (o.ui.sessionCount > 1 || o.ui.sessionName !== "")
        x: 40 * o.u; y: o.height - 84 * o.u
        width: chipRow.implicitWidth + 36 * o.u; height: 44 * o.u; radius: o.r(22, 44)
        color: chipMouse.containsMouse || o.ui.sessionsOpen ? Qt.alpha(o.c.container, 0.95) : o.pad
        Behavior on color { ColorAnimation { duration: 150 } }
        Row {
            id: chipRow
            anchors.centerIn: parent
            spacing: 10 * o.u
            Ico { name: "desktop_windows"; font.pixelSize: 19 * o.u; color: o.c.text; anchors.verticalCenter: parent.verticalCenter }
            Text {
                visible: o.ui.showSessionName || !o.ui.symReady
                text: o.ui.sessionName
                font.family: o.ui.font; font.pixelSize: 14 * o.u
                color: o.c.text
                anchors.verticalCenter: parent.verticalCenter
            }
            Ico {
                visible: o.ui.sessionCount > 1 && o.ui.symReady
                name: "expand_more"; font.pixelSize: 17 * o.u; color: o.c.text
                anchors.verticalCenter: parent.verticalCenter
                rotation: o.ui.sessionsOpen ? 180 : 0
                Behavior on rotation { NumberAnimation { duration: 260; easing.type: Easing.OutCubic } }
            }
        }
        MouseArea { id: chipMouse; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: if (o.ui.sessionCount > 1) o.ui.openSessions() }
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
            color: o.c.text
            rightPadding: 6 * o.u
        }
        Btn { id: sleepB; icon: "bedtime"; visible: o.ui.canSleep; onClicked: o.ui.sleep() }
        Btn { id: restartB; icon: "restart_alt"; visible: o.ui.canRestart; onClicked: o.ui.restart() }
        Btn { id: offB; icon: "power_settings_new"; visible: o.ui.canOff; onClicked: o.ui.powerOff() }
    }
}
