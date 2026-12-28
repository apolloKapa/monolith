// A boarding pass on your wallpaper: from Login to the desktop you pick, the password to board, a stub with you on it.
import QtQuick

Item {
    id: o
    required property var ui
    // (drawn at 1440 × 810)
    readonly property real u: ui.s * 4 / 3
    // (there's room round it: Size can make it this much bigger)
    readonly property real grows: 1.2
    readonly property var c: ui.colours
    function has(n) { return ui.cfg("part" + n, "true") !== "false"; }
    function r(px, h) { return ui.shape === "square" ? Math.min(px, 6) * u : ui.shape === "pill" && h > 0 ? h * u / 2 : px * u; }
    readonly property color paper: c.primary
    readonly property color ink: c.primaryInk
    readonly property color faint: Qt.alpha(ink, 0.68)
    // (red that reads on the paper, light or dark)
    readonly property color bad: 0.299 * paper.r + 0.587 * paper.g + 0.114 * paper.b > 0.5 ? "#ba1a1a" : c.error
    readonly property color pad: Qt.alpha(c.surface, 0.9)
    // (its parts, and the rows closing up when one is switched off)
    readonly property bool stubOn: has("Stub")
    readonly property bool bandOn: has("Band")
    readonly property bool fieldsOn: has("Fields")
    readonly property real band: bandOn ? 64 * u : 0
    readonly property real row1: band + 28 * u
    readonly property real row2: row1 + 151 * u
    readonly property real row3: fieldsOn ? row2 + 118 * u : row2
    readonly property real th: row3 + 109 * u
    readonly property real tw: (stubOn ? 1140 : 830) * u
    readonly property real tx: ui.layout === "left" ? Math.min(60 * u, (width - tw) / 2) : ui.layout === "right" ? Math.max(width - 60 * u - tw, (width - tw) / 2) : (width - tw) / 2
    readonly property real ty: (height - th) / 2
    readonly property real sx: tx + 834 * u
    readonly property bool twelve: ui.cfg("hour12", "false") === "true"
    opacity: ui.part(0, 0.6)

    // ── what Main.qml reads ──
    readonly property bool full: true
    readonly property real boxX: tx + 34 * u
    readonly property real boxTop: ty + row3 + 21 * u
    readonly property real boxW: 748 * u - ui.goWidth
    readonly property real boxH: 58 * u
    readonly property real boxRadius: r(12, 58)
    readonly property color boxFill: "transparent"
    readonly property color boxLine: ink
    readonly property color boxLineOn: ink
    readonly property color boxLineBad: bad
    readonly property real boxLineW: Math.max(2, 2 * u)
    readonly property real boxPadL: 22 * u
    readonly property real boxPadR: 16 * u
    readonly property color boxInk: ink
    readonly property color boxCaret: ink
    readonly property color boxHintInk: Qt.alpha(ink, 0.5)
    readonly property real dot: 12 * u
    readonly property real dotGap: 11 * u
    readonly property bool goOut: true
    readonly property bool goAlways: true
    readonly property string goText: ui.cfg("t_board", "Board")
    readonly property real goGap: 14 * u
    readonly property real goH: 58 * u
    readonly property real goRadius: r(12, 58)
    readonly property real goFont: 17 * u
    readonly property real goSize: 20 * u
    readonly property color goFill: ink
    readonly property color goInk: paper
    // (your picture is on the stub)
    // (a shorter ticket, with its fields switched off, has a smaller one)
    readonly property real faceD: (fieldsOn ? 110 : 72) * u
    readonly property real faceSize: stubOn ? faceD : 0
    readonly property real faceX: sx + 153 * u - faceD / 2
    readonly property real faceY: ty + band + 26 * u
    readonly property color faceFill: ink
    readonly property color faceInk: paper
    readonly property real noteX: boxX + boxW / 2
    readonly property real noteY: boxTop + 64 * u
    readonly property color noteInk: faint
    readonly property color noteBad: bad
    readonly property real menuX: tx + 796 * u - to.width
    readonly property real menuY: ty + row1 + 86 * u
    readonly property bool menuDown: true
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
    // the paper: round corners on its outer side; on the side of the tear a round notch is cut out of each
    // corner, so the wallpaper shows there (painted once: a piece of paper with a dark band along its top)
    component Paper: Canvas {
        id: pp
        property bool flip: false       // (the stub: the notches on its left)
        property bool notch: true
        readonly property real rr: o.r(26)
        readonly property color a: o.paper
        readonly property color b: o.ink
        readonly property real bandH: o.band
        onRrChanged: requestPaint()
        onAChanged: requestPaint()
        onBChanged: requestPaint()
        onBandHChanged: requestPaint()
        onNotchChanged: requestPaint()
        onWidthChanged: requestPaint()
        onHeightChanged: requestPaint()
        onPaint: {
            const ctx = getContext("2d"), w = width, h = height, R = rr, n = 16 * o.u, g = 2 * o.u;
            ctx.reset();
            if (w <= 0 || h <= 0) return;
            if (flip) { ctx.translate(w, 0); ctx.scale(-1, 1); }
            ctx.beginPath();
            ctx.moveTo(R, 0);
            if (notch) {
                const t = Math.acos(-g / n);
                ctx.lineTo(w + g - n, 0);
                ctx.arc(w + g, 0, n, Math.PI, t, true);
                ctx.lineTo(w, h - n * Math.sin(t));
                ctx.arc(w + g, h, n, -t, -Math.PI, true);
            } else {
                ctx.lineTo(w - R, 0);
                ctx.arc(w - R, R, R, -Math.PI / 2, 0, false);
                ctx.lineTo(w, h - R);
                ctx.arc(w - R, h - R, R, 0, Math.PI / 2, false);
            }
            ctx.lineTo(R, h);
            ctx.arc(R, h - R, R, Math.PI / 2, Math.PI, false);
            ctx.lineTo(0, R);
            ctx.arc(R, R, R, Math.PI, Math.PI * 1.5, false);
            ctx.closePath();
            ctx.fillStyle = bandH > 0 ? b : a;
            ctx.fill();
            if (bandH <= 0) return;
            // (the paper under the band: the same shape from the band's foot down)
            ctx.beginPath();
            ctx.moveTo(0, bandH);
            ctx.lineTo(w, bandH);
            if (notch) {
                const t = Math.acos(-g / n);
                ctx.lineTo(w, h - n * Math.sin(t));
                ctx.arc(w + g, h, n, -t, -Math.PI, true);
            } else {
                ctx.lineTo(w, h - R);
                ctx.arc(w - R, h - R, R, 0, Math.PI / 2, false);
            }
            ctx.lineTo(R, h);
            ctx.arc(R, h - R, R, Math.PI / 2, Math.PI, false);
            ctx.closePath();
            ctx.fillStyle = a;
            ctx.fill();
        }
    }
    component Field: Item {
        id: fd
        property string label
        property string value
        property bool hot: false        // (a click does something)
        signal clicked
        width: fdCol.width; height: fdCol.height
        Column {
            id: fdCol
            Text { text: fd.label; height: 17 * o.u; verticalAlignment: Text.AlignVCenter; font.family: o.ui.font; font.pixelSize: 13 * o.u; color: o.faint }
            Text { text: fd.value; height: 31 * o.u; verticalAlignment: Text.AlignVCenter; font.family: o.ui.font; font.pixelSize: 24 * o.u; font.weight: Font.Bold; color: o.ink }
        }
        MouseArea { anchors.fill: parent; enabled: fd.hot; cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor; onClicked: fd.clicked() }
    }
    component Dots: Row {
        property int count: 0
        spacing: 6 * o.u
        Repeater { model: parent.count; Rectangle { width: 4 * o.u; height: width; radius: width / 2; color: Qt.alpha(o.ink, 0.45) } }
    }

    // your own line over the ticket, when its band (where it's written else) is switched off
    Text {
        visible: !o.bandOn && o.ui.greeting !== ""
        x: o.tx + (o.tw - width) / 2; y: o.ty - 40 * o.u
        text: o.ui.greeting
        font.family: o.ui.font; font.pixelSize: 16 * o.u
        color: o.c.text
    }

    // ── the pass ──
    Item {
        x: o.tx; y: o.ty
        width: 830 * o.u; height: o.th
        Paper { anchors.fill: parent; notch: o.stubOn }
        Text {
            visible: o.bandOn
            x: 34 * o.u; height: 64 * o.u
            verticalAlignment: Text.AlignVCenter
            text: "Monolith"
            font.family: o.ui.font; font.pixelSize: 20 * o.u; font.weight: Font.Bold
            color: o.paper
        }
        Text {
            visible: o.bandOn
            x: 796 * o.u - width; height: 64 * o.u
            width: Math.min(implicitWidth, 560 * o.u)
            elide: Text.ElideRight
            verticalAlignment: Text.AlignVCenter
            // (your own line; else one way, tonight or today)
            text: o.ui.greeting !== "" ? o.ui.greeting
                : o.ui.clock.getHours() >= 18 || o.ui.clock.getHours() < 5 ? o.ui.cfg("t_oneway_night", "One way, tonight") : o.ui.cfg("t_oneway_day", "One way, today")
            font.family: o.ui.font; font.pixelSize: 15 * o.u
            color: o.paper
        }

        // from Login to the desktop (a click on it opens the list)
        Column {
            id: from
            x: 34 * o.u; y: o.row1
            Text { text: o.ui.cfg("t_from", "From"); height: 17 * o.u; verticalAlignment: Text.AlignVCenter; font.family: o.ui.font; font.pixelSize: 13 * o.u; color: o.faint }
            Text {
                text: o.ui.cfg("t_login", "Login")
                height: 64 * o.u
                verticalAlignment: Text.AlignVCenter
                font.family: o.ui.font; font.pixelSize: 58 * o.u; font.weight: Font.ExtraBold; font.letterSpacing: -2 * o.u
                color: o.ink
                renderType: Text.NativeRendering
            }
        }
        Item {
            id: to
            visible: o.ui.showSession && (o.ui.sessionCount > 1 || o.ui.sessionName !== "")
            x: 796 * o.u - width; y: o.row1
            width: toCol.width; height: toCol.height
            Column {
            id: toCol
            Text { text: o.ui.cfg("t_to", "To"); height: 17 * o.u; verticalAlignment: Text.AlignVCenter; font.family: o.ui.font; font.pixelSize: 13 * o.u; color: o.faint }
            Row {
                height: 64 * o.u
                spacing: 8 * o.u
                Ico { visible: !o.ui.showSessionName && o.ui.symReady; name: "desktop_windows"; font.pixelSize: 54 * o.u; color: o.ink; anchors.verticalCenter: parent.verticalCenter }
                Text {
                    visible: o.ui.showSessionName || !o.ui.symReady
                    anchors.verticalCenter: parent.verticalCenter
                    // (a long name is written smaller, down to a point, then cut)
                    width: Math.min(implicitWidth, 400 * o.u)
                    fontSizeMode: Text.HorizontalFit
                    minimumPixelSize: 26 * o.u
                    elide: Text.ElideRight
                    text: o.ui.sessionName
                    font.family: o.ui.font; font.pixelSize: 58 * o.u; font.weight: Font.ExtraBold; font.letterSpacing: -2 * o.u
                    color: o.ink
                    renderType: Text.NativeRendering
                }
                Ico {
                    visible: o.ui.sessionCount > 1 && o.ui.symReady
                    name: "expand_more"; font.pixelSize: 30 * o.u; color: o.ink
                    anchors.verticalCenter: parent.verticalCenter
                    rotation: o.ui.sessionsOpen ? 180 : 0
                    Behavior on rotation { NumberAnimation { duration: 260; easing.type: Easing.OutCubic } }
                }
            }
            }
            MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: if (o.ui.sessionCount > 1) o.ui.openSessions() }
        }
        Item {
            id: way
            visible: to.visible
            x: from.x + from.width + 26 * o.u; y: o.row1 + 17 * o.u
            width: to.x - 26 * o.u - x; height: 64 * o.u
            readonly property int each: Math.max(0, Math.floor((width / 2 - 44 * o.u) / (10 * o.u)))
            Dots { count: way.each; anchors.verticalCenter: parent.verticalCenter; x: (parent.width / 2 - 30 * o.u - width) / 2 }
            Ico { anchors.centerIn: parent; name: "arrow_forward"; font.pixelSize: 34 * o.u; color: o.ink; visible: way.width > 60 * o.u && o.ui.symReady }
            Dots { count: way.each; anchors.verticalCenter: parent.verticalCenter; x: parent.width / 2 + 30 * o.u + (parent.width / 2 - 30 * o.u - width) / 2 }
        }

        // who, when, and the keyboard
        Row {
            visible: o.fieldsOn
            x: 34 * o.u; y: o.row2
            spacing: 58 * o.u
            Field { label: o.ui.cfg("t_passenger", "Passenger"); value: o.ui.userName; hot: o.ui.userCount > 1; onClicked: { o.ui.nextUser(1); o.ui.typeHere(); } }
            Field { visible: o.ui.showDate; label: o.ui.cfg("t_date", "Date"); value: o.ui.dateText(o.ui.clock, "ddd d MMM") }
            Field { visible: o.ui.clockSize !== "off"; label: o.ui.cfg("t_leaves", "Leaves"); value: o.twelve ? Qt.formatTime(o.ui.clock, "h:mm AP") : Qt.formatTime(o.ui.clock, "hh:mm") }
            Field { visible: o.ui.keys !== ""; label: o.ui.cfg("t_keys", "Keys"); value: o.ui.keys; hot: o.ui.keyLayouts.length > 1; onClicked: o.ui.nextKeys() }
        }
        Text {
            x: 34 * o.u; y: o.row3
            height: 17 * o.u
            verticalAlignment: Text.AlignVCenter
            // (the fields switched off: who is boarding is said here)
            text: o.ui.cfg("t_passw", "Password") + (o.fieldsOn ? "" : "  ·  " + o.ui.userName)
            font.family: o.ui.font; font.pixelSize: 13 * o.u
            color: o.faint
            MouseArea { anchors.fill: parent; enabled: !o.fieldsOn && o.ui.userCount > 1; cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor; onClicked: { o.ui.nextUser(1); o.ui.typeHere(); } }
        }
    }

    // the tear line, in the gap between the pass and its stub
    Column {
        visible: o.stubOn
        x: o.tx + 830 * o.u; y: o.ty + 18 * o.u
        spacing: 4 * o.u
        Repeater { model: Math.max(0, Math.floor((o.th - 36 * o.u) / (8 * o.u))); Rectangle { width: 4 * o.u; height: width; radius: width / 2; color: o.paper } }
    }

    // the stub: you, your seat, a barcode. (No tearing off on a right password: SDDM closes the
    // login window itself that very moment, nothing more of the theme gets drawn)
    Item {
        id: stub
        visible: o.stubOn
        x: o.sx; y: o.ty
        width: 306 * o.u; height: o.th
        readonly property bool codeOn: o.has("Barcode")
        // (between your picture and the barcode, whichever of them is there)
        readonly property real nameTop: o.ui.showFace ? o.band + 26 * o.u + o.faceD : o.band + 26 * o.u
        readonly property real nameFoot: codeOn ? o.th - 104 * o.u : o.th - 30 * o.u
        Paper { anchors.fill: parent; flip: true }
        Rectangle {
            visible: o.ui.showFace
            x: 153 * o.u - o.faceD / 2; y: o.band + 26 * o.u
            width: o.faceD; height: width; radius: width / 2
            color: o.ink
            Text {
                anchors.centerIn: parent
                text: o.ui.userName.length > 0 ? o.ui.userName[0].toUpperCase() : "?"
                font.family: o.ui.font; font.pixelSize: parent.height * 0.45; font.weight: Font.Bold
                color: o.paper
            }
        }
        Column {
            x: (parent.width - width) / 2
            y: stub.nameTop + (stub.nameFoot - stub.nameTop - height) / 2
            Text {
                anchors.horizontalCenter: parent.horizontalCenter
                width: Math.min(implicitWidth, 266 * o.u); height: 36 * o.u
                elide: Text.ElideRight
                verticalAlignment: Text.AlignVCenter
                text: o.ui.userName
                font.family: o.ui.font; font.pixelSize: 28 * o.u; font.weight: Font.Bold
                color: o.ink
            }
            Text {
                anchors.horizontalCenter: parent.horizontalCenter
                width: Math.min(implicitWidth, 266 * o.u); height: 20 * o.u
                elide: Text.ElideRight
                verticalAlignment: Text.AlignVCenter
                // (the seat, and the computer's name when SDDM tells it)
                text: o.ui.cfg("t_seat", "Seat 1") + (o.ui.live && sddm.hostName ? ", " + sddm.hostName : "")
                font.family: o.ui.font; font.pixelSize: 15 * o.u
                color: o.faint
            }
        }
        // (the barcode: decoration, always the same bars)
        Item {
            visible: stub.codeOn
            x: 28 * o.u; y: o.th - 104 * o.u
            width: 250 * o.u; height: 74 * o.u
            Repeater {
                model: [0,2,5,2,11,4,18,2,22,2,26,4,34,3,39,2,45,6,54,3,59,2,64,2,68,3,74,2,78,3,84,3,89,6,98,4,106,2,110,2,115,3,120,6,129,2,134,6,144,3,151,2,156,4,164,3,170,4,176,2,181,3,186,2,190,4,198,3,205,6,215,4,223,3,228,2,232,4,238,4,245,2].length / 2
                Rectangle {
                    required property int index
                    readonly property var bars: [0,2,5,2,11,4,18,2,22,2,26,4,34,3,39,2,45,6,54,3,59,2,64,2,68,3,74,2,78,3,84,3,89,6,98,4,106,2,110,2,115,3,120,6,129,2,134,6,144,3,151,2,156,4,164,3,170,4,176,2,181,3,186,2,190,4,198,3,205,6,215,4,223,3,228,2,232,4,238,4,245,2]
                    x: bars[index * 2] * o.u; width: bars[index * 2 + 1] * o.u; height: parent.height
                    color: o.ink
                }
            }
        }
    }

    // the keyboard's layout, bottom left (a click goes to the next one when there are more)
    Rectangle {
        visible: o.ui.keys !== ""
        x: 40 * o.u; y: o.height - 84 * o.u
        width: keysRow.implicitWidth + 36 * o.u; height: 44 * o.u; radius: o.r(22, 44)
        color: keysMouse.containsMouse ? Qt.alpha(o.c.container, 0.95) : o.pad
        Behavior on color { ColorAnimation { duration: 150 } }
        Row {
            id: keysRow
            anchors.centerIn: parent
            spacing: 10 * o.u
            Ico { name: "keyboard"; font.pixelSize: 20 * o.u; color: o.c.text; anchors.verticalCenter: parent.verticalCenter }
            Text { text: o.ui.keys; font.family: o.ui.font; font.pixelSize: 14 * o.u; color: o.c.text; anchors.verticalCenter: parent.verticalCenter }
        }
        MouseArea { id: keysMouse; anchors.fill: parent; hoverEnabled: true; cursorShape: o.ui.keyLayouts.length > 1 ? Qt.PointingHandCursor : Qt.ArrowCursor; onClicked: o.ui.nextKeys() }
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
