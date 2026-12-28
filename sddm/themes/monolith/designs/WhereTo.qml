// "Where to?": a card for each desktop that's installed, with a small picture of how it lays windows out.
import QtQuick

Item {
    id: o
    required property var ui
    // (drawn at 1440 × 810)
    readonly property real u: ui.s * 4 / 3
    // (there's room round it: Size can make it this much bigger)
    readonly property real grows: 1.1
    readonly property var c: ui.colours
    function has(n) { return ui.cfg("part" + n, "true") !== "false"; }
    function r(px, h) { return ui.shape === "square" ? Math.min(px, 6) * u : ui.shape === "pill" && h > 0 ? h * u / 2 : px * u; }
    readonly property color pad: Qt.alpha(c.surface, 0.94)
    // (to one side: everything lines up along a margin there)
    readonly property real edge: 80 * u
    function along(w) { return ui.layout === "left" ? edge : ui.layout === "right" ? width - edge - w : (width - w) / 2; }
    // (the parts that are there, one under the other, around the middle the drawing has)
    readonly property bool cards: ui.showSession && ui.sessionCount > 0
    readonly property bool pictures: has("Pictures")
    readonly property bool names: ui.showSessionName || !pictures
    readonly property bool says: has("Says") && names
    readonly property real headH: (title.visible ? 60 * u : 0) + (sub.visible ? 30 * u : 0)
    readonly property real cardH: (14 + (pictures ? 154 : 0) + (names ? 26 : 0) + (says ? 17 : 0) + (names ? 16 : 0)) * u
    readonly property real gap1: headH > 0 && cards ? 62 * u : 0
    readonly property real gap2: cards ? (pictures ? 117 : 84) * u : headH > 0 ? 62 * u : 0
    readonly property real ty: (height - 810 * u) / 2 + 356 * u - (headH + gap1 + (cards ? cardH : 0) + gap2 + 68 * u) / 2
    opacity: ui.part(0, 0.6)

    // ── what Main.qml reads ──
    readonly property bool full: true
    readonly property real boxW: Math.max(480 * u, boxPadL + 150 * u + ui.goWidth + goGap)
    readonly property real boxX: along(boxW)
    readonly property real boxTop: ty + headH + gap1 + (cards ? cardH : 0) + gap2
    readonly property real boxH: 68 * u
    readonly property real boxRadius: r(22, 68)
    readonly property color boxFill: pad
    readonly property color boxLine: "transparent"
    readonly property color boxLineOn: "transparent"
    readonly property real boxLineW: Math.max(2, 2 * u)
    readonly property real boxPadL: (ui.showFace ? 78 : 26) * u
    readonly property real dot: 11 * u
    readonly property real dotGap: 10 * u
    readonly property string goText: ui.showSessionName && ui.sessionName !== "" ? ui.cfg("t_start", "Start %1").replace("%1", ui.sessionName) : ui.cfg("t_start0", "Start")
    readonly property bool goAlways: true
    readonly property real goH: 48 * u
    readonly property real goGap: 10 * u
    readonly property real goRadius: r(14, 48)
    readonly property real goFont: 15 * u
    readonly property real goSize: 20 * u
    readonly property real faceSize: 48 * u
    readonly property real faceX: boxX + 10 * u
    readonly property real faceY: boxTop + 10 * u
    readonly property color faceFill: Qt.lighter(c.container, 1.35)
    readonly property color faceInk: c.text
    readonly property color noteInk: c.text
    function step(d) { const n = ui.sessionCount; if (cards && n > 1) ui.sessionIndex = (ui.sessionIndex + d + n) % n; }
    function key(k, m) {
        if (k === Qt.Key_Left || k === Qt.Key_Backtab) { step(-1); return true; }
        if (k === Qt.Key_Right || k === Qt.Key_Tab) { step(1); return true; }
        return false;
    }

    // which desktop a session is, by its file's name
    function kind(file) {
        const f = String(file).replace(/^.*\//, "").replace(/\.desktop$/, "").toLowerCase();
        const all = ["bedrock", "niri", "hyprland", "sway", "mango", "driftwm", "umbriel", "monolith"];
        for (let i = 0; i < all.length; i++) if (f.indexOf(all[i]) === 0) return all[i];
        return "other";
    }
    // (their windows on a 240 × 140 screen: x, y, width, height, and 1 = the one in use, 2 = floating over the rest)
    readonly property var layouts: ({
        "bedrock": [[12, 12, 118, 116, 0], [136, 12, 92, 55, 0], [136, 73, 92, 55, 0], [70, 42, 104, 66, 2]],
        "niri": [[-40, 12, 72, 116, 0], [38, 12, 104, 116, 1], [148, 12, 66, 55, 0], [148, 73, 66, 55, 0], [220, 12, 60, 116, 0]],
        "hyprland": [[12, 12, 105, 116, 1], [123, 12, 105, 55, 0], [123, 73, 50, 55, 0], [178, 73, 50, 25, 0], [178, 103, 50, 25, 0]],
        "sway": [[12, 12, 70, 14, 1], [85, 12, 70, 14, 0], [158, 12, 70, 14, 0], [12, 30, 216, 98, 1]],
        "mango": [[12, 12, 128, 116, 1], [146, 12, 82, 35, 0], [146, 53, 82, 34, 0], [146, 93, 82, 35, 0]],
        "driftwm": [[-22, 28, 78, 52, 0], [70, 14, 96, 62, 1], [150, 88, 104, 62, 0], [36, 94, 88, 58, 0], [196, -14, 72, 50, 0]],
        "umbriel": [[12, 12, 100, 116, 1], [118, 12, 100, 55, 0], [118, 73, 100, 55, 0], [224, 12, 60, 116, 0]],
        "monolith": [[12, 12, 216, 10, 0], [28, 34, 120, 70, 0], [92, 54, 124, 66, 2]],
        "other": [[12, 12, 216, 10, 0], [28, 34, 120, 70, 0], [92, 54, 124, 66, 2]]
    })
    readonly property var lines: ({
        "bedrock": ui.cfg("t_lay_bedrock", "Tiles and floats"), "niri": ui.cfg("t_lay_niri", "One long strip"),
        "hyprland": ui.cfg("t_lay_hyprland", "Splits and splits"), "sway": ui.cfg("t_lay_sway", "Tabs and rows"),
        "mango": ui.cfg("t_lay_mango", "A main one and a stack"), "driftwm": ui.cfg("t_lay_driftwm", "An endless canvas"),
        "umbriel": ui.cfg("t_lay_umbriel", "Scrolls or stacks"), "monolith": ui.cfg("t_lay_monolith", "The one you picked last"),
        "other": ui.cfg("t_lay_other", "Its own desktop")
    })
    // (the desktops Monolith is set up on, as the shell sent them: file names, a space between)
    readonly property var ours: ui.cfg("ours", "").toLowerCase().split(" ")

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
        width: 44 * o.u; height: width; radius: o.r(14, 44)
        color: hovered ? Qt.alpha(o.c.container, 0.95) : o.pad
        Behavior on color { ColorAnimation { duration: 150 } }
        // (pressed: it gives a little)
        scale: bm.pressed ? 0.92 : 1
        Behavior on scale { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
        Ico { anchors.centerIn: parent; name: b.icon; font.pixelSize: 19 * o.u; color: b.hovered ? o.c.text : o.c.sub }
        MouseArea { id: bm; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: b.clicked() }
    }

    // (a little more shade than the other designs have: the cards go right across the picture)
    Rectangle { anchors.fill: parent; color: Qt.alpha(o.c.surface, Math.min(1, 0.22 * o.ui.dimK)) }

    Text {
        id: title
        visible: o.has("Title")
        x: o.along(width); y: o.ty
        height: 60 * o.u
        verticalAlignment: Text.AlignVCenter
        text: o.ui.cfg("t_where", "Where to, %1?").replace("%1", o.ui.userName)
        font.family: o.ui.font; font.pixelSize: 46 * o.u; font.weight: Font.Bold
        color: o.c.text
        renderType: Text.CurveRendering
    }
    // your own line; else, when every desktop listed is one Monolith is set up on, that they're alike
    Text {
        id: sub
        visible: text !== ""
        x: o.along(width); y: o.ty + (title.visible ? 68 * o.u : 0)
        text: o.ui.greeting !== "" ? o.ui.greeting
            : o.has("SameKeys") && o.cards && o.ui.sessionCount > 1 && row.strangers === 0 && row.known ? o.ui.cfg("t_same", "Your keys and your desktop are the same in all of them") : ""
        font.family: o.ui.font; font.pixelSize: 17 * o.u
        color: o.c.text
    }

    // the desktops: more than fit slide, the chosen one kept in sight
    Row {
        id: row
        visible: o.cards
        property int strangers: 0
        property bool known: false
        readonly property real fits: o.width - 2 * o.edge
        x: width <= fits ? o.along(width) : Math.max(o.width - 40 * o.u - width, Math.min(40 * o.u, o.width / 2 - (o.ui.sessionIndex * 290 + 134) * o.u))
        y: o.ty + o.headH + o.gap1
        spacing: 22 * o.u
        Behavior on x { NumberAnimation { duration: 340; easing.type: Easing.OutCubic } }
        Repeater {
            model: o.cards ? o.ui.sessionList : null
            delegate: Rectangle {
                id: card
                required property string name
                required property string file
                required property int index
                readonly property bool chosen: index === o.ui.sessionIndex
                readonly property string what: o.kind(file)
                readonly property bool mine: what === "monolith" || o.ours.indexOf(String(file).replace(/^.*\//, "").replace(/\.desktop$/, "").toLowerCase()) !== -1
                Component.onCompleted: { if (!mine) row.strangers++; row.known = true; }
                Component.onDestruction: if (!mine) row.strangers--
                width: 268 * o.u; height: o.cardH; radius: o.r(24)
                color: chosen ? Qt.tint(o.c.surface, Qt.alpha(o.c.container, 0.6)) : cm.containsMouse ? Qt.tint(o.c.surface, Qt.alpha(o.c.container, 0.35)) : o.pad
                Behavior on color { ColorAnimation { duration: 200 } }
                // (the ring around the chosen one)
                Rectangle {
                    anchors.fill: parent; anchors.margins: -3 * o.u
                    radius: parent.radius + 3 * o.u
                    color: "transparent"
                    border.width: 3 * o.u; border.color: o.c.primary
                    opacity: card.chosen ? 1 : 0
                    Behavior on opacity { NumberAnimation { duration: 200 } }
                }
                Rectangle {
                    id: mini
                    visible: o.pictures
                    x: 14 * o.u; y: 14 * o.u
                    width: 240 * o.u; height: 140 * o.u; radius: o.r(14)
                    color: card.chosen ? Qt.lighter(o.c.container, 1.35) : o.c.container
                    Item {
                        anchors.fill: parent
                        clip: true
                        Repeater {
                            model: o.layouts[card.what]
                            Rectangle {
                                required property var modelData
                                x: modelData[0] * o.u; y: modelData[1] * o.u
                                width: modelData[2] * o.u; height: modelData[3] * o.u
                                radius: Math.min(o.r(modelData[4] === 2 ? 8 : 6), height / 2)
                                color: modelData[4] === 2 ? o.c.primary : modelData[4] === 1 ? Qt.alpha(o.c.text, 0.95) : Qt.alpha(o.c.text, 0.3)
                                border.width: modelData[4] === 2 ? 4 * o.u : 0
                                border.color: mini.color
                            }
                        }
                    }
                }
                Column {
                    visible: o.names
                    x: 18 * o.u; y: (14 + (o.pictures ? 154 : 0)) * o.u
                    Text {
                        width: 232 * o.u; height: 26 * o.u
                        elide: Text.ElideRight
                        verticalAlignment: Text.AlignVCenter
                        text: card.name
                        font.family: o.ui.font; font.pixelSize: 20 * o.u; font.weight: Font.Bold
                        color: o.c.text
                    }
                    Text {
                        visible: o.says
                        width: 232 * o.u; height: 17 * o.u
                        elide: Text.ElideRight
                        verticalAlignment: Text.AlignVCenter
                        text: o.lines[card.what]
                        font.family: o.ui.font; font.pixelSize: 13 * o.u
                        color: o.c.sub
                    }
                }
                MouseArea {
                    id: cm
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: { o.ui.sessionIndex = card.index; o.ui.typeHere(); }
                }
            }
        }
    }

    // the time, bottom left
    Row {
        x: 48 * o.u; y: o.height - 88 * o.u
        height: 44 * o.u
        spacing: 16 * o.u
        Text {
            anchors.verticalCenter: parent.verticalCenter
            visible: o.ui.clockSize !== "off"
            text: o.ui.cfg("hour12", "false") === "true" ? Qt.formatTime(o.ui.clock, "h:mm AP") : Qt.formatTime(o.ui.clock, "hh:mm")
            font.family: o.ui.font; font.pixelSize: (o.ui.clockSize === "small" ? 20 : 28) * o.u; font.weight: Font.Bold
            color: o.c.text
        }
        Text {
            anchors.verticalCenter: parent.verticalCenter
            visible: o.ui.showDate
            text: o.ui.dateText(o.ui.clock, "dddd, d MMMM")
            font.family: o.ui.font; font.pixelSize: 15 * o.u
            color: o.c.text
        }
    }

    // sleep, restart, power off, bottom right
    Row {
        visible: o.ui.showPower
        x: o.ui.powerX(width, 44 * o.u, 8 * o.u, 40 * o.u); y: o.height - 88 * o.u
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
