// A technical drawing of the login: the time in outline with its construction lines, the password box with its measures.
import QtQuick

Item {
    id: o
    required property var ui
    // (drawn at 1440 × 810)
    readonly property real u: ui.s * 4 / 3
    readonly property var c: ui.colours
    function has(n) { return ui.cfg("part" + n, "true") !== "false"; }
    // (the sheet: a flat ground of its own, dark or light with your theme; switched off, your background shows)
    readonly property bool sheetOn: has("Sheet")
    readonly property bool measures: has("Measures")
    readonly property color sheet: c.light ? c.surface : Qt.lighter(c.surface, 1.3)
    readonly property color line: Qt.alpha(c.text, 0.5)
    readonly property color bright: Qt.alpha(c.text, 0.9)
    readonly property real thin: Math.max(1, 1.5 * u)
    // (the drawing's own corner: its middle where Layout says, all of it kept inside the frame)
    readonly property real x0: Math.max(Math.min(530 * u, width / 2), Math.min(Math.max(width - 500 * u, width / 2), ui.across(0))) - 720 * u
    readonly property real y0: (height - 810 * u) / 2
    readonly property bool clockOn: ui.clockSize !== "off"
    readonly property bool twelve: ui.cfg("hour12", "false") === "true"
    readonly property string time: twelve ? Qt.formatTime(ui.clock, "h:mm") : Qt.formatTime(ui.clock, "hh:mm")
    // (the box's corners follow Shape; the drawing's own lines stay square)
    readonly property real round: ui.shape === "pill" ? 40 * u : ui.shape === "square" ? 0 : 12 * u
    opacity: ui.part(0, 0.6)

    // ── what Main.qml reads ──
    readonly property bool full: true
    readonly property bool rests: true
    readonly property bool covers: sheetOn
    readonly property real boxX: x0 + 400 * u
    readonly property real boxTop: y0 + 470 * u
    readonly property real boxW: 640 * u
    readonly property real boxH: 80 * u
    readonly property real boxRadius: round
    readonly property color boxFill: sheetOn ? sheet : Qt.alpha(sheet, 0.72)
    readonly property color boxLine: c.text
    readonly property color boxLineOn: c.text
    readonly property real boxLineW: Math.max(2, 2 * u)
    readonly property real boxPadL: 30 * u
    readonly property color boxInk: bright
    readonly property real dot: 14 * u
    readonly property real dotGap: 14 * u
    readonly property bool goAlways: true
    readonly property real goW: 78 * u
    readonly property real goH: 76 * u
    readonly property real goGap: boxLineW
    readonly property real goRadius: Math.max(0, round - boxLineW)
    readonly property real goSize: 28 * u
    readonly property color goFill: "transparent"
    readonly property color goInk: c.text
    readonly property color goLine: c.text
    readonly property real faceSize: 44 * u
    readonly property real faceX: x0 + 236 * u
    readonly property real faceY: y0 + 404 * u
    readonly property color faceFill: bright
    readonly property color faceInk: sheet
    readonly property real noteX: boxX + boxW / 2
    readonly property real noteY: boxTop + (measures ? 150 : 94) * u
    readonly property color noteInk: c.text
    readonly property real menuX: block.x + desk.x
    readonly property real menuY: block.y - 8 * u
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
    // a centre line: long dash, short dash
    component Dash: Item {
        id: d
        property bool down: false
        property real len: 0
        width: down ? Math.max(1, o.u) : len; height: down ? len : Math.max(1, o.u)
        clip: true
        Repeater {
            model: Math.ceil(d.len / (29 * o.u))
            Item {
                required property int index
                x: d.down ? 0 : index * 29 * o.u; y: d.down ? index * 29 * o.u : 0
                Rectangle { width: d.down ? d.width : 14 * o.u; height: d.down ? 14 * o.u : d.height; color: o.line }
                Rectangle { x: d.down ? 0 : 20 * o.u; y: d.down ? 20 * o.u : 0; width: d.down ? d.width : 3 * o.u; height: d.down ? 3 * o.u : d.height; color: o.line }
            }
        }
    }
    // (the little stroke across the end of a measuring line)
    component Tick: Rectangle {
        property real px
        property real py
        x: o.x0 + px * o.u - width / 2; y: o.y0 + py * o.u - height / 2
        width: 17 * o.u; height: Math.max(1.5, 2 * o.u)
        rotation: -45
        color: o.bright
        antialiasing: true
    }
    component Rule: Rectangle {
        property real px
        property real py
        property real w: 0
        property real h: 0
        x: o.x0 + px * o.u; y: o.y0 + py * o.u
        width: w > 0 ? w * o.u : o.thin; height: h > 0 ? h * o.u : o.thin
        color: o.line
    }
    component Word: Text {
        font.family: o.ui.font; font.pixelSize: 14 * o.u
        color: o.bright
    }

    // the sheet, its grid (a fine one, every fifth line stronger) and its frame
    Rectangle { anchors.fill: parent; visible: o.sheetOn; color: o.sheet }
    Item {
        anchors.fill: parent
        visible: o.has("Grid")
        Repeater {
            model: o.has("Grid") ? Math.ceil(o.width / (24 * o.u)) : 0
            Rectangle { required property int index; x: Math.round(index * 24 * o.u); width: 1; height: o.height; color: Qt.alpha(o.c.text, index % 5 === 0 ? 0.1 : 0.045) }
        }
        Repeater {
            model: o.has("Grid") ? Math.ceil(o.height / (24 * o.u)) : 0
            Rectangle { required property int index; y: Math.round(index * 24 * o.u); width: o.width; height: 1; color: Qt.alpha(o.c.text, index % 5 === 0 ? 0.1 : 0.045) }
        }
    }
    Rectangle {
        visible: o.has("Frame")
        anchors.fill: parent; anchors.margins: 24 * o.u
        color: "transparent"
        border.width: Math.max(2, 2 * o.u); border.color: o.bright
    }
    // (left idle, these fade and the sheet stays: Clear when idle)
    Item {
        anchors.fill: parent
        opacity: o.ui.awake
        // (your own line, as a note in the sheet's corner)
        Word { visible: o.ui.greeting !== ""; x: 48 * o.u; y: 44 * o.u; width: Math.min(implicitWidth, o.width - 96 * o.u); elide: Text.ElideRight; text: o.ui.greeting; color: o.c.sub }

        // ── the construction: centre lines, and the height of the time measured ──
        Dash { visible: o.measures && o.clockOn; x: o.x0 + 300 * o.u; y: o.y0 + 146 * o.u; len: 840 * o.u }
        Dash { visible: o.measures && o.clockOn; x: o.x0 + 300 * o.u; y: o.y0 + 366 * o.u; len: 840 * o.u }
        Dash { visible: o.measures; down: true; x: o.x0 + 720 * o.u; y: o.y0 + (o.clockOn ? 90 : 400) * o.u; len: (o.clockOn ? 550 : 240) * o.u }
        Item {
            visible: o.measures && o.clockOn
            Rule { px: 330; py: 146; h: 220 }
            Tick { px: 330; py: 146 }
            Tick { px: 330; py: 366 }
            Word {
                x: o.x0 + 316 * o.u - width / 2; y: o.y0 + 256 * o.u - height / 2
                rotation: -90
                font.pixelSize: 15 * o.u
                text: o.ui.cfg("t_thetime", "the time") + (o.twelve ? ", " + Qt.formatTime(o.ui.clock, "AP") : "")
            }
        }
        // the time in outline, a circle around each digit (painted again when the minute changes)
        Canvas {
            id: digits
            visible: o.clockOn
            x: o.x0 + 240 * o.u; y: o.y0 + 96 * o.u
            width: 960 * o.u; height: 320 * o.u
            readonly property string txt: o.time
            readonly property string fam: o.ui.font
            readonly property color a: o.bright
            readonly property bool rings: o.measures
            readonly property bool small: o.ui.clockSize === "small"
            readonly property real px: (small ? 180 : 250) * o.u
            // (how tall the font's digits are: they're set on the middle line by it)
            FontMetrics { id: tall; font.family: digits.fam; font.pixelSize: Math.round(digits.px); font.weight: Font.ExtraBold }
            readonly property real cap: tall.tightBoundingRect("0").height
            onCapChanged: requestPaint()
            onTxtChanged: requestPaint()
            onFamChanged: requestPaint()
            onAChanged: requestPaint()
            onRingsChanged: requestPaint()
            onSmallChanged: requestPaint()
            onWidthChanged: requestPaint()
            onPaint: {
                const ctx = getContext("2d");
                ctx.reset();
                if (!visible || width <= 0) return;
                const sp = (small ? -10 : -14) * o.u, mid = height / 2;
                ctx.font = "800 " + Math.round(px) + "px '" + fam + "'";
                ctx.textBaseline = "alphabetic";
                let total = 0; const ws = [];
                for (let i = 0; i < txt.length; i++) { ws.push(ctx.measureText(txt[i]).width); total += ws[i] + (i > 0 ? sp : 0); }
                let x = (width - total) / 2;
                const at = [];
                for (let i = 0; i < txt.length; i++) { at.push(x); x += ws[i] + sp; }
                if (rings) {
                    ctx.lineWidth = Math.max(1, o.u);
                    ctx.strokeStyle = Qt.rgba(a.r, a.g, a.b, 0.32);
                    for (let i = 0; i < txt.length; i++) {
                        if (txt[i] < "0" || txt[i] > "9") continue;
                        ctx.beginPath();
                        ctx.arc(at[i] + ws[i] / 2, mid, px * 0.416, 0, 2 * Math.PI);
                        ctx.stroke();
                    }
                }
                ctx.lineWidth = Math.max(1.5, 1.5 * o.u);
                ctx.lineJoin = "round";
                ctx.strokeStyle = a;
                for (let i = 0; i < txt.length; i++) ctx.strokeText(txt[i], at[i], mid + cap / 2);
            }
        }

        // ── you, on a pointer line to the box (a click goes to the next account) ──
        Rectangle {
            x: o.x0 + 405 * o.u - width / 2; y: o.y0 + 446 * o.u - height / 2
            width: 80.6 * o.u; height: o.thin
            rotation: 29.74
            color: o.line
            antialiasing: true
        }
        Rule { px: 280; py: 426; w: 90 }
        Text {
            x: o.x0 + (o.ui.showFace ? 290 : 280) * o.u; y: o.y0 + 398 * o.u
            width: Math.min(implicitWidth, 420 * o.u)
            elide: Text.ElideRight
            text: o.ui.userName
            font.family: o.ui.font; font.pixelSize: 17 * o.u
            color: o.c.text
            MouseArea { anchors.fill: parent; enabled: o.ui.userCount > 1; cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor; onClicked: { o.ui.nextUser(1); o.ui.typeHere(); } }
        }

        // ── the box's own measures: how long, and what its end does ──
        Item {
            visible: o.measures
            Rule { px: 400; py: 566; h: 44 }
            Rule { px: 1040; py: 566; h: 44 }
            Rule { px: 400; py: 594; w: 640 }
            Tick { px: 400; py: 594 }
            Tick { px: 1040; py: 594 }
            Word { x: o.x0 + 560 * o.u - width / 2; y: o.y0 + 573 * o.u; text: o.ui.cfg("t_aslong", "as long as your password") }
            Rule { px: 1056; py: 470; w: 44 }
            Rule { px: 1056; py: 550; w: 44 }
            Rule { px: 1084; py: 470; h: 80 }
            Tick { px: 1084; py: 470 }
            Tick { px: 1084; py: 550 }
            Word { x: o.x0 + 1102 * o.u; y: o.y0 + 510 * o.u - height / 2; text: o.ui.cfg("t_enterkey", "Enter") }
        }

        // ── the title block, in the sheet's bottom right corner: the day, the desktop, the keyboard, the power buttons ──
    }

    component Cell: Item {
        id: cl
        property string label
        property string value
        property string icon: ""        // (in place of the value)
        property bool more: false       // (an arrow after it: it opens a list)
        property bool hot: false
        signal clicked
        width: Math.max(190 * o.u, clRow.implicitWidth + 40 * o.u); height: parent.height
        Rectangle { anchors.fill: parent; color: Qt.alpha(o.c.text, 0.08); visible: clm.containsMouse && cl.hot }
        Text { x: 16 * o.u; y: 12 * o.u; text: cl.label; font.family: o.ui.font; font.pixelSize: 12 * o.u; color: Qt.alpha(o.c.text, 0.7) }
        Row {
            id: clRow
            x: 16 * o.u; y: 32 * o.u
            height: 24 * o.u
            spacing: 8 * o.u
            Ico { visible: cl.icon !== "" && o.ui.symReady; name: cl.icon; font.pixelSize: 18 * o.u; color: o.c.text; anchors.verticalCenter: parent.verticalCenter }
            Text { visible: cl.icon === "" || !o.ui.symReady; text: cl.value; font.family: o.ui.font; font.pixelSize: 15 * o.u; color: o.c.text; anchors.verticalCenter: parent.verticalCenter }
            Ico { visible: cl.more && o.ui.symReady; name: "expand_more"; rotation: o.ui.sessionsOpen ? 180 : 0; font.pixelSize: 16 * o.u; color: o.c.text; anchors.verticalCenter: parent.verticalCenter }
        }
        Rectangle { x: parent.width - width; width: Math.max(1, o.u); height: parent.height; color: o.bright }
        MouseArea { id: clm; anchors.fill: parent; hoverEnabled: true; enabled: cl.hot; cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor; onClicked: cl.clicked() }
    }
    component Pw: Rectangle {
        id: b
        property string icon
        signal clicked
        width: 44 * o.u; height: width; radius: o.ui.shape === "pill" ? width / 2 : 0
        anchors.verticalCenter: parent.verticalCenter
        color: bm.containsMouse ? Qt.alpha(o.c.text, 0.12) : "transparent"
        Behavior on color { ColorAnimation { duration: 150 } }
        // (pressed: it gives a little)
        scale: bm.pressed ? 0.92 : 1
        Behavior on scale { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
        Ico { anchors.centerIn: parent; name: b.icon; font.pixelSize: 19 * o.u; color: o.c.text }
        MouseArea { id: bm; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: b.clicked() }
    }
    // (left idle, these fade and the sheet stays: Clear when idle)
    Item {
        anchors.fill: parent
        opacity: o.ui.awake
        Rectangle {
            id: block
            visible: cells.width > 0
            x: o.width - 24 * o.u - width; y: o.height - 24 * o.u - height
            width: cells.width + 2 * border.width; height: 80 * o.u
            color: o.boxFill
            border.width: Math.max(2, 2 * o.u); border.color: o.bright
            Row {
                id: cells
                x: block.border.width
                height: parent.height
                Cell { visible: o.ui.showDate; label: o.ui.cfg("t_day", "Day"); value: o.ui.dateText(o.ui.clock, "ddd d MMMM") }
                Cell {
                    id: desk
                    visible: o.ui.showSession && (o.ui.sessionCount > 1 || o.ui.sessionName !== "")
                    label: o.ui.cfg("t_desktop", "Desktop"); value: o.ui.sessionName
                    icon: o.ui.showSessionName ? "" : "desktop_windows"
                    more: o.ui.sessionCount > 1; hot: o.ui.sessionCount > 1
                    onClicked: o.ui.openSessions()
                }
                Cell { visible: o.ui.keys !== ""; label: o.ui.cfg("t_keys", "Keys"); value: o.ui.keys; hot: o.ui.keyLayouts.length > 1; onClicked: o.ui.nextKeys() }
                Row {
                    visible: o.ui.showPower && (o.ui.canSleep || o.ui.canRestart || o.ui.canOff)
                    height: parent.height
                    leftPadding: 10 * o.u; rightPadding: 10 * o.u
                    spacing: 2 * o.u
                    Pw { icon: "bedtime"; visible: o.ui.canSleep; onClicked: o.ui.sleep() }
                    Pw { icon: "restart_alt"; visible: o.ui.canRestart; onClicked: o.ui.restart() }
                    Pw { icon: "power_settings_new"; visible: o.ui.canOff; onClicked: o.ui.powerOff() }
                }
            }
        }
    }
}
