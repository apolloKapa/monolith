import QtQuick
import QtQuick.Window

// Monolith's login screen: the lock screen's quieter sibling. Your wallpaper (blurred) under a
// soft fade, a big clock and the date, the password pill with your picture in it, and in the
// corners the session and the power buttons. Your look comes from the desktop: the shell copies
// the wallpaper, picture, colours and font to /var/lib/monolith/login (scripts/login_sync.py),
// read here through theme.conf.user; without them it's Monolith's own dark look.
Rectangle {
    id: root
    width: Screen.width
    height: Screen.height
    color: c.surface

    // (Size: everything on it bigger or smaller than the screen alone would make it)
    readonly property real sizeK: { const n = Number(cfg("size", "100")); return isNaN(n) ? 1 : Math.max(60, Math.min(140, n)) / 100; }
    // (a design that lays the whole screen out fills it already: it says how much bigger it can get
    // and still be on the screen, `grows`, 1 when it says nothing; smaller, they all can)
    readonly property real s: Math.max(0.6, Math.min(width / 1920, height / 1080)) * (full ? Math.min(sizeK, Math.max(1, opt("grows", 1))) : sizeK)
    readonly property bool live: typeof sddm !== "undefined"

    // a setting from theme.conf(.user), or `d`
    function cfg(k, d) {
        if (typeof config === "undefined" || !config) return d;
        const v = config.stringValue ? config.stringValue(k) : config[k];
        return v !== undefined && v !== null && String(v) !== "" ? String(v) : d;
    }

    // the background you picked (the installer's login screen menu): your wallpaper, monochrome
    // (it in greys, and everything else in greys and white), your colours (soft light in them) or
    // black (a dim glow of your accent); moving (slowly drifting and zooming) or still
    readonly property string look: { const v = cfg("look", "wallpaper"); return ["wallpaper", "mono", "colours", "black"].indexOf(v) !== -1 ? v : "wallpaper"; }
    readonly property bool moving: cfg("animated", "true") !== "false"
    // ── how it's laid out (Settings → Lock & login → Login screen) ──
    // where the clock and the password sit across the screen: the middle, a third in from a side
    readonly property string layout: { const v = cfg("layout", "center"); return ["center", "left", "right"].indexOf(v) !== -1 ? v : "center"; }
    // ── its design (Settings → Lock & login → Login screen → Design) ──
    // each is a file of its own in designs/: one that can't be shown (a mistake in it, a file that's
    // gone) leaves the plain one, never a login screen with nothing on it
    readonly property var designs: ({ "orbit": "Orbit", "split": "Split", "poster": "Poster", "terminal": "Terminal", "card": "Card",
        "everyone": "Everyone", "whereto": "WhereTo", "monolith": "Monolith", "panels": "Panels", "ticket": "Ticket", "plan": "Plan", "slab": "Slab", "dunes": "Dunes" })
    readonly property string design: designs[cfg("design", "")] !== undefined && deco.status !== Loader.Error ? cfg("design", "") : "plain"
    // ── a design that lays the whole screen out itself says `full: true` in its file. It draws its
    // own clock, session button and power buttons; the password box, its arrow, your picture, the
    // line under the box and the list of sessions stay here, put where the design says:
    //   boxX boxTop boxW boxH                    the password box (all places are the screen's)
    //   boxFill boxLine boxLineOn boxLineBad boxLineW boxRadius boxPadL boxPadR boxNamed
    //   boxInk boxCaret boxHintInk dot dotGap    the dots, the caret, the word in the empty box
    //   goW goH goGap goRadius goFill goInk goSize goText goFont goAlways goOut goLine   the arrow
    //   faceX faceY faceSize faceFill faceInk    your picture (faceSize 0: none)
    //   noteX noteY noteInk noteBad noteSize     "Wrong password", Caps Lock (noteX its middle)
    //   menuX menuY menuW menuDown               the sessions' list (menuY the edge it opens from)
    //   covers                                   nothing of the background shows: it isn't drawn
    //   rests                                    left idle, it fades its own things by `ui.awake` and keeps its scene
    //   grows                                    how much bigger Size may make it (1.2: a fifth), room allowing
    //   cant                                     true: it can't be drawn on this PC, the Monolith design instead
    //   leave, function leaving()                the password was right: how long (ms) the window stays for its
    //                                            ending (two seconds at most), and the word to begin it
    //   function key(key, modifiers)             a key the password box got first: true = taken
    // What it doesn't say stays as the plain design has it ──
    readonly property bool full: design !== "plain" && deco.item !== null && deco.item.full === true
    function opt(k, d) { const v = deco.item ? deco.item[k] : undefined; return v !== undefined && v !== null ? v : d; }
    readonly property bool covered: full && opt("covers", false) === true
    // (what such a design reads and calls, beside what's here already)
    readonly property var userList: typeof userModel !== "undefined" ? userModel : null
    readonly property var sessionList: typeof sessionModel !== "undefined" ? sessionModel : null
    readonly property string lastLogin: live && typeof userModel !== "undefined" ? String(userModel.lastUser) : ""
    readonly property int typed: dotKind === "none" ? 0 : pwd.text.length
    readonly property bool canGo: pwd.text !== "" || busy || noPass
    readonly property bool hasFace: showFace && (ownFace ? faceImg.status === Image.Ready : faceRound.shown)
    readonly property real shakeBy: shakeX.x
    readonly property real goWidth: go.width
    readonly property string symFont: sym.name
    readonly property bool symReady: sym.status === FontLoader.Ready
    function glyph(n) { return glyphs[n] !== undefined ? String.fromCodePoint(glyphs[n]) : ""; }
    // (each power button: what the computer can do, and what's switched on in Settings)
    readonly property bool canSleep: (!live || sddm.canSuspend) && cfg("powersleep", "true") !== "false"
    readonly property bool canRestart: (!live || sddm.canReboot) && cfg("powerrestart", "true") !== "false"
    readonly property bool canOff: (!live || sddm.canPowerOff) && cfg("poweroff", "true") !== "false"
    // where the power buttons sit along the bottom: at the right, or in the middle (#109). A row of
    // them `rowW` wide, its buttons `btn` wide with `gap` between, `edge` in from the right: its left
    // (the words beside them come and go at its left, so it's the buttons that are centred)
    readonly property string powerPlace: cfg("powerplace", "right") === "center" ? "center" : "right"
    function powerX(rowW, btn, gap, edge) {
        const n = (canSleep ? 1 : 0) + (canRestart ? 1 : 0) + (canOff ? 1 : 0);
        return powerPlace === "center" ? width / 2 + (n * btn + Math.max(0, n - 1) * gap) / 2 - rowW : width - rowW - edge;
    }
    function sleep() { if (live) sddm.suspend(); }
    function restart() { if (live) sddm.reboot(); }
    function powerOff() { if (live) sddm.powerOff(); }
    function pickUser(i) { if (i < 0 || i >= userCount || i === userIndex) return; userIndex = i; pwd.text = ""; message = ""; autoRest = false; }
    function typeHere() { pwd.forceActiveFocus(); }
    // (the keyboard's layout, as SDDM knows it; else the one the desktop sent; "" when neither)
    readonly property var keyLayouts: typeof keyboard !== "undefined" && keyboard && keyboard.layouts ? keyboard.layouts : []
    readonly property string keys: {
        const l = keyLayouts.length > 0 ? keyLayouts[Math.max(0, Math.min(keyLayouts.length - 1, keyboard.currentLayout))] : null;
        return l && l.shortName ? String(l.shortName) : cfg("keymap", "");
    }
    function nextKeys() { if (keyLayouts.length > 1) keyboard.currentLayout = (keyboard.currentLayout + 1) % keyLayouts.length; }
    readonly property QtObject colours: c
    readonly property alias clock: now.date
    readonly property real sideW: Math.max(560 * s, width * 0.34)
    readonly property real termY: 80 * s + (32 * 4 + 12 * 4 + (greeting !== "" ? 44 : 0) - (clockSize === "off" ? 44 : 0) - (cfg("partHeader", "true") === "false" ? 44 : 0)) * s
    // where the password box's middle is, down the screen
    readonly property real boxY: design === "orbit" ? height * 0.80 : design === "split" ? height * 0.60 : design === "poster" ? height * 0.84
        : design === "terminal" ? termY : design === "card" ? height * 0.5 + (showFace ? 110 : 60) * s : height * 0.62
    readonly property bool faceInBox: showFace && design !== "card" && design !== "terminal" && !full
    function across(w) {
        if (design === "split") return (layout === "right" ? width - sideW : 0) + (sideW - w) / 2;
        return layout === "left" ? width * 0.27 - w / 2 : layout === "right" ? width * 0.73 - w / 2 : (width - w) / 2;
    }
    readonly property string clockSize: cfg("clock", "big")
    readonly property bool showDate: cfg("date", "true") !== "false"
    readonly property string greeting: cfg("greeting", "")
    // the date as Settings has it: written out (each design's own way of that), short, or in numbers
    readonly property string dateStyle: cfg("datestyle", "long")
    function dateText(d, full) {
        const l = Qt.locale(cfg("locale", ""));
        return dateStyle === "numbers" ? d.toLocaleDateString(l, Locale.ShortFormat) : d.toLocaleDateString(l, dateStyle === "short" ? "ddd d MMM" : full);
    }
    // what stands for a typed character: dots, stars, squares, or nothing at all (not even how many)
    readonly property string dotKind: { const v = cfg("dots", "dots"); return ["dots", "stars", "squares", "none"].indexOf(v) !== -1 ? v : "dots"; }
    // the name shown: the full one where the account has one, or always the one typed to log in
    readonly property bool loginNames: cfg("name", "full") === "login"
    // over the picture: darker edges, and the shade's colour (the theme's dark, your accent, black)
    readonly property real vignetteK: { const n = Number(cfg("vignette", "0")); return isNaN(n) ? 0 : Math.max(0, Math.min(100, n)) / 100; }
    readonly property real grainK: { const n = Number(cfg("grain", "0")); return isNaN(n) ? 0 : Math.max(0, Math.min(100, n)) / 100; }
    readonly property color shadeInk: cfg("tint", "theme") === "accent" ? Qt.tint(c.surface, Qt.alpha(c.primary, 0.42)) : cfg("tint", "theme") === "black" ? "#000000" : c.surface
    // left alone for this many seconds, everything but the background fades away; a key or the
    // mouse brings it back (0: never)
    readonly property int restAfter: { const n = Number(cfg("rest", "0")); return isNaN(n) ? 0 : Math.max(0, Math.min(3600, Math.round(n))); }
    property bool resting: false
    property real awake: resting ? 0 : 1
    Behavior on awake { NumberAnimation { duration: root.resting ? 1200 : 220; easing.type: Easing.OutCubic } }
    function stir() { if (resting) resting = false; if (restAfter > 0) restTimer.restart(); }
    Timer { id: restTimer; interval: Math.max(5, root.restAfter) * 1000; running: root.restAfter > 0 && !root.resting && !root.busy && !root.sessionsOpen && root.message === ""; onTriggered: root.resting = true }
    HoverHandler { enabled: root.restAfter > 0; onPointChanged: root.stir() }
    // how dark the shade over the picture is: 50 as it always was, 0 none, 100 twice as dark
    readonly property real dimK: { const n = Number(cfg("dim", "50")); return isNaN(n) ? 1 : Math.max(0, Math.min(100, n)) / 50; }
    readonly property string shape: cfg("shape", "pill")
    function rounded(h) { return shape === "square" ? 6 * s : shape === "rounded" ? Math.min(h / 2, 18 * s) : h / 2; }
    readonly property bool showFace: cfg("showface", "true") !== "false"
    readonly property bool showPower: cfg("power", "true") !== "false"
    readonly property bool showSession: cfg("session", "true") !== "false"
    // (the desktop's name beside its icon; off, the icon and the arrow alone (#96))
    readonly property bool showSessionName: cfg("sessionname", "true") !== "false"
    QtObject {
        id: c
        readonly property bool mono: root.look === "mono"
        readonly property bool black: root.look === "black"
        readonly property bool light: !mono && !black && root.cfg("mode", "dark") === "light"
        readonly property color primary: mono ? "#ececec" : root.cfg("primary", light ? "#5d5791" : "#c6bfff")
        readonly property color onPrimary: mono ? "#111111" : root.cfg("onPrimary", light ? "#ffffff" : "#2e295f")
        // (the colour that reads on the accent. QML takes a name like "onPrimary" for a signal's handler, so the one
        // above never gets its value and stays black: the designs that fill the screen read this one)
        readonly property color primaryInk: mono ? "#111111" : root.cfg("onPrimary", light ? "#ffffff" : "#2e295f")
        readonly property color surface: mono ? "#121212" : black ? "#000000" : root.cfg("surface", light ? "#fcf8ff" : "#131318")
        readonly property color text: mono ? "#f4f4f4" : root.cfg("onSurface", light ? "#1c1b20" : "#e5e1e9")
        readonly property color sub: mono ? "#b4b4b4" : root.cfg("onSurfaceVariant", light ? "#47464f" : "#c8c5d0")
        readonly property color container: mono ? "#262626" : black ? "#141414" : root.cfg("container", light ? "#eae7ef" : "#2a292f")
        readonly property color error: mono ? "#f2a1a1" : root.cfg("error", light ? "#ba1a1a" : "#ffb4ab")
        readonly property color outline: mono ? "#3c3c3c" : black ? "#2a2a2a" : root.cfg("outline", light ? "#c8c5d0" : "#47464f")
    }

    FontLoader { id: sans; source: "font/GoogleSans-VariableFont_GRAD,opsz,wght.ttf" }
    FontLoader { id: sym; source: "font/MonolithSymbols-Rounded.ttf" }
    // (a font of the login screen's own, by its name; else the desktop's; else the one that comes with the theme)
    readonly property string font: cfg("ownfont", "") || cfg("font", "") || (sans.status === FontLoader.Ready ? sans.name : "sans-serif")

    // (each icon by its place in the font, as the shell's glyphs.rs has them, not by its name:
    // drawn by name, an icon the font hadn't loaded yet (or couldn't) showed as its name in words,
    // "arrow_forward" across the password field. Hidden until the font is there)
    readonly property var glyphs: ({
        "arrow_forward": 0xe5c8, "progress_activity": 0xe9d0, "desktop_windows": 0xe30c, "bedtime": 0xe1f9,
        "restart_alt": 0xf053, "power_settings_new": 0xe8ac, "expand_more": 0xe5cf, "check": 0xe5ca,
        "keyboard_capslock": 0xe318, "keyboard": 0xe312
    })
    component Sym: Text {
        property string name
        property real size: 22 * root.s
        text: root.glyphs[name] !== undefined ? String.fromCodePoint(root.glyphs[name]) : name
        visible: sym.status === FontLoader.Ready
        font.family: sym.name
        font.pixelSize: size
        color: c.sub
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
        renderType: Text.CurveRendering
    }

    // ── who and which session (read through invisible lists: SDDM's models only give their
    // rows to delegates) ──
    property int userIndex: typeof userModel !== "undefined" && userModel.lastIndex >= 0 ? userModel.lastIndex : 0
    property int sessionIndex: typeof sessionModel !== "undefined" && sessionModel.lastIndex >= 0 ? sessionModel.lastIndex : 0
    readonly property int userCount: users.count
    readonly property int sessionCount: sessions.count
    ListView {
        id: users
        visible: false; width: 1; height: 1
        model: root.userList
        currentIndex: root.userIndex
        delegate: Item {
            required property string name
            required property string realName
            required property string icon
            readonly property string login: name
            readonly property string shown: realName !== "" && !root.loginNames ? realName : name
        }
    }
    ListView {
        id: sessions
        visible: false; width: 1; height: 1
        model: root.sessionList
        currentIndex: root.sessionIndex
        delegate: Item { required property string name; readonly property string label: name }
    }
    readonly property string login: users.currentItem ? users.currentItem.login : (typeof userModel !== "undefined" ? userModel.lastUser : "")
    readonly property string userName: users.currentItem ? users.currentItem.shown : login
    readonly property string sessionName: sessions.currentItem ? sessions.currentItem.label : ""
    // your picture (made round by the shell) for the user who set Monolith up; another user's
    // own (rounded here), else their initial. SDDM's stand-in for a user with no picture (a grey
    // figure, square to its edges: it stuck out of the circle as a dark square) counts as none
    readonly property bool ownFace: login !== "" && login === cfg("user", "") && cfg("face", "") !== ""
    readonly property string userIcon: {
        const i = users.currentItem ? String(users.currentItem.icon) : "";
        return i === "" || /\/faces\/\.face\.icon$/.test(i) ? "" : (i.indexOf("/") === 0 ? "file://" + i : i);
    }
    readonly property string face: ownFace ? "file://" + cfg("face", "") : userIcon

    // a desktop picked on the last one (Monolith's switch, where the login can't go on by itself):
    // it's the one chosen here. "Monolith" when that's on the list: it starts the one picked, and
    // goes from one to another by itself from then on
    readonly property string nextSession: cfg("nextSession", "")
    function pickNext() {
        if (nextSession === "" || typeof sessionModel === "undefined") return;
        let found = -1;
        for (let i = 0; i < sessionModel.rowCount(); i++) {
            const f = String(sessionModel.data(sessionModel.index(i, 0), Qt.UserRole + 2)).replace(/^.*\//, "").replace(/\.desktop$/, "");
            if (f === "monolith") { found = i; break; }
            if (f === nextSession) found = i;
        }
        if (found >= 0) sessionIndex = found;
    }

    // ── logging in ──
    property bool busy: false
    property string message: ""
    function tryLogin() {
        if (busy || (pwd.text === "" && !noPass) || !live) return;
        itself.stop();
        busy = true; message = "";
        sddm.login(login, pwd.text, sessionIndex);
    }
    Connections {
        target: root.live ? sddm : null
        // logged in: the greeter quits by itself (left to SDDM it didn't exit in the 5 s it
        // waits, "Process crashed" at every login, and stayed running all session, ~200 MB)
        // (SDDM closes the window at this word; a design with an ending has it stay a moment more. The
        // desktop is starting meanwhile and takes the screen when it's there: nothing waits for this)
        function onLoginSucceeded() {
            root.keepLength();
            const ms = root.full ? Math.max(0, Math.min(2000, Number(root.opt("leave", 0)) || 0)) : 0;
            if (ms === 0) { root.leave(); return; }
            root.goneBy = true; gone.interval = ms; gone.start();
            try { deco.item.leaving(); } catch (e) { gone.stop(); root.leave(); }
        }
        function onLoginFailed() {
            // (SDDM says it twice for one try: the second one changed what the first had said)
            if (!root.busy) return;
            root.busy = false;
            // (no password was needed, SDDM says otherwise: asked for from now on)
            const asked = pwd.text === "" && root.noPass;
            root.passAsked = root.passAsked || asked;
            root.message = asked ? root.cfg("t_type", "Type your password this time")
                : root.auto && root.known > 0 ? root.cfg("t_again", "Wrong password. Press Enter yourself this time")
                : root.cfg("t_wrong", "Wrong password");
            // (one try sent by itself at most: a password that's longer now would be sent cut short
            // each time, and three wrong ones lock the account for a while)
            root.autoRest = true;
            pwd.text = "";
            shake.restart();
            msgTimer.restart();
            pwd.forceActiveFocus();
        }
    }
    property bool goneBy: false
    // (closing the window is what ends the login screen: SDDM's doesn't listen to Qt.quit())
    function leave() { const w = root.Window.window; if (w) w.close(); Qt.quit(); }
    Timer { id: gone; onTriggered: root.leave() }
    Connections { target: root.Window.window; function onClosing(e) { if (root.goneBy && gone.running) e.accepted = false; } }
    Timer { id: msgTimer; interval: 4000; onTriggered: root.message = "" }

    // ── no password (Settings → Lock & login → Login screen): the accounts SDDM lets in without
    // one, written by login_sync.py from SDDM's own rules (install/login-password.sh) ──
    property bool passAsked: false
    readonly property bool noPass: !passAsked && login !== "" && cfg("nopass", "").split(" ").indexOf(login) !== -1

    // ── Enter by itself once the whole password is typed. How long it is, is learnt here, at a
    // login where you pressed Enter, and kept in SDDM's own folder that only it can read; the
    // password itself is kept nowhere. For the account whose settings these are ──
    readonly property bool auto: cfg("autoenter", "false") === "true" && login !== "" && login === cfg("user", "") && !noPass
    property bool autoRest: false
    property int known: 0
    property var memory: null
    // (made here and not in the imports: without Qt's QtCore part the whole screen didn't load)
    function remember() {
        if (memory) return memory;
        try {
            memory = Qt.createQmlObject('import QtCore; Settings { location: StandardPaths.writableLocation(StandardPaths.HomeLocation) + "/monolith-login.conf" }', root, "memory");
        } catch (e) { console.warn("Enter by itself needs Qt's QtCore module: " + e); }
        return memory;
    }
    function lengthKey() { return "length-" + encodeURIComponent(login).replace(/%/g, "_"); }
    function recall() {
        known = 0;
        if (!live || login === "" || login !== cfg("user", "")) return;
        const m = remember();
        if (!m) return;
        const n = Number(m.value(lengthKey(), 0));
        // (the setting itself, not `auto`: that one is still false while the screen is being put
        // together, and what was learnt was thrown away at each start)
        if (cfg("autoenter", "false") === "true") known = n > 0 ? n : 0;
        // (switched off: what was learnt goes too)
        else if (n > 0) { m.setValue(lengthKey(), 0); m.sync(); }
    }
    function keepLength() {
        if (!auto || pwd.text === "") return;
        const m = remember();
        if (!m || Number(m.value(lengthKey(), 0)) === pwd.text.length) return;
        m.setValue(lengthKey(), pwd.text.length);
        m.sync();
    }
    onLoginChanged: recall()
    onAutoChanged: recall()
    // (a moment after the last key, not at it: someone who types on has a longer password now)
    Timer { id: itself; interval: 180; onTriggered: if (pwd.text.length === root.known) root.tryLogin() }

    // ── the background: the picture for the look (blurred and made by the shell already: no
    // shader needed here, so it looks the same with software rendering), under a fade; a soft
    // gradient without one (black: black) ──
    Rectangle {
        anchors.fill: parent
        gradient: Gradient {
            GradientStop { position: 0; color: c.black ? "#060608" : Qt.lighter(c.container, c.light ? 1.0 : 1.15) }
            GradientStop { position: 1; color: c.surface }
        }
    }
    readonly property string bgFile: {
        const k = look === "mono" ? "backgroundMono" : look === "colours" ? "backdrop" : look === "black" ? "backdropBlack" : "background";
        return cfg(k, "") !== "" ? "file://" + cfg(k, "") : "";
    }
    // moving: drifting a little each way and zooming in and out, each on its own slow beat so it
    // never quite repeats; the colour looks also shimmer (a mirrored copy fading in and out)
    property real driftX: 0
    property real driftY: 0
    property real zoom: 0
    property real shimmer: 0
    SequentialAnimation on driftX {
        running: root.moving; loops: Animation.Infinite
        NumberAnimation { from: -1; to: 1; duration: 46000; easing.type: Easing.InOutSine }
        NumberAnimation { from: 1; to: -1; duration: 46000; easing.type: Easing.InOutSine }
    }
    SequentialAnimation on driftY {
        running: root.moving; loops: Animation.Infinite
        NumberAnimation { from: -1; to: 1; duration: 33000; easing.type: Easing.InOutSine }
        NumberAnimation { from: 1; to: -1; duration: 33000; easing.type: Easing.InOutSine }
    }
    SequentialAnimation on zoom {
        running: root.moving; loops: Animation.Infinite
        NumberAnimation { from: 0; to: 1; duration: 59000; easing.type: Easing.InOutSine }
        NumberAnimation { from: 1; to: 0; duration: 59000; easing.type: Easing.InOutSine }
    }
    SequentialAnimation on shimmer {
        running: root.moving && (root.look === "colours" || root.look === "black"); loops: Animation.Infinite
        NumberAnimation { from: 0; to: 1; duration: 17000; easing.type: Easing.InOutSine }
        NumberAnimation { from: 1; to: 0; duration: 17000; easing.type: Easing.InOutSine }
    }
    // (your wallpaper is shown whole, as the desktop shows it. Moving, it zooms in a little from
    // there and drifts no further than the zoom has hidden, so its edges never come into view.
    // It used to be 12% bigger than the screen and began pushed up and left: an eighth of the
    // picture was cut away. The colour looks have nothing to lose at their edges: those stay
    // bigger than the screen and drift freely)
    readonly property bool whole: look === "wallpaper" || look === "mono"
    Image {
        id: wall
        width: root.width * (root.whole ? 1 : 1.12); height: root.height * (root.whole ? 1 : 1.12)
        // (how far it may drift each way, as a part of the screen)
        readonly property real reach: root.whole ? (scale - 1) / 2 * 0.9 : 0.035
        x: (root.width - width) / 2 + root.driftX * root.width * reach
        y: (root.height - height) / 2 + root.driftY * root.height * reach
        scale: 1 + root.zoom * 0.06
        source: root.bgFile
        fillMode: Image.PreserveAspectCrop
        asynchronous: true
        smooth: true
        visible: !root.covered
        opacity: status === Image.Ready ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: 600; easing.type: Easing.OutCubic } }
    }
    Image {
        visible: (root.look === "colours" || root.look === "black") && root.moving && !root.covered
        width: wall.width; height: wall.height
        x: (root.width - width) / 2 - root.driftY * root.width * 0.05
        y: (root.height - height) / 2 + root.driftX * root.height * 0.04
        scale: 1.04 + (1 - root.zoom) * 0.06
        source: visible ? root.bgFile : ""
        mirror: true
        fillMode: Image.PreserveAspectCrop
        asynchronous: true
        smooth: true
        opacity: status === Image.Ready ? root.shimmer * 0.55 : 0
    }
    Rectangle {
        anchors.fill: parent
        visible: !root.covered
        gradient: Gradient {
            GradientStop { position: 0.0; color: Qt.alpha(root.shadeInk, Math.min(1, 0.18 * root.dimK)) }
            GradientStop { position: 0.55; color: Qt.alpha(root.shadeInk, Math.min(1, 0.32 * root.dimK)) }
            GradientStop { position: 1.0; color: Qt.alpha(root.shadeInk, Math.min(1, 0.72 * root.dimK)) }
        }
    }
    // darker towards the edges (painted small, once, and stretched: it's all soft)
    Canvas {
        id: vig
        width: 320; height: 180
        visible: root.vignetteK > 0 && !root.covered
        opacity: root.vignetteK
        smooth: true
        transform: Scale { xScale: root.width / 320; yScale: root.height / 180 }
        onPaint: {
            const ctx = getContext("2d");
            ctx.reset();
            const g = ctx.createRadialGradient(160, 90, 60, 160, 90, 190);
            g.addColorStop(0, "rgba(0,0,0,0)");
            g.addColorStop(0.55, "rgba(0,0,0,0.28)");
            g.addColorStop(1, "rgba(0,0,0,0.9)");
            ctx.fillStyle = g;
            ctx.fillRect(0, 0, 320, 180);
        }
    }

    // clicks anywhere bring the typing back to the password (under the design: its buttons get theirs)
    MouseArea { anchors.fill: parent; onClicked: pwd.forceActiveFocus() }

    Loader {
        id: deco
        anchors.fill: parent
        // (a design with a scene of its own keeps that and fades the rest itself: `rests`)
        opacity: root.full && root.opt("rests", false) === true ? 1 : root.awake
        Component.onCompleted: { const f = root.designs[root.cfg("design", "")]; if (f !== undefined) setSource("designs/" + f + ".qml", { "ui": root }); }
    }

    // (drawn on the graphics card, and it can't here: the picture of a slab instead)
    readonly property bool cantDraw: deco.item !== null && deco.item.cant === true
    onCantDrawChanged: if (cantDraw) Qt.callLater(() => deco.setSource("designs/Monolith.qml", { "ui": root }))

    // fine grain over all of it, the design too (a small picture, repeated at the screen's own pixels)
    Image {
        z: 20
        anchors.fill: parent
        visible: root.grainK > 0
        opacity: 0.1 + 0.5 * root.grainK
        source: visible ? "grain.png" : ""
        fillMode: Image.Tile
        smooth: false
    }

    // ── coming in: the clock first, then the password, then the corners ──
    // (started once the picture is on the screen: at boot the first frame comes a second or two
    // after this is made (the GPU, the screen's mode), and the coming in was over before anything
    // showed. Now: frames reaching the screen, the wallpaper in (or none coming), then a short
    // wait for the monitor to wake to the new mode; never more than 4 s from the start)
    // (Settings can have it there at once: k starts at its end)
    property real k: cfg("intro", "true") === "false" ? 1 : 0
    property bool drawn: false
    NumberAnimation on k { id: intro; running: false; from: 0; to: 1; duration: 1100; easing.type: Easing.Linear }
    function comeIn() { if (!intro.running && root.k === 0) intro.start(); }
    Connections {
        target: root.Window.window
        function onFrameSwapped() { if (!root.drawn) { root.drawn = true; settle.start(); } }
    }
    Timer { id: settle; interval: 700; onTriggered: if (wall.status !== Image.Loading) root.comeIn(); else wallWait.start() }
    Timer { id: wallWait; interval: 100; repeat: true; onTriggered: if (wall.status !== Image.Loading) { stop(); root.comeIn(); } }
    Timer { interval: 4000; running: true; onTriggered: root.comeIn() }
    function part(from, len) { const t = Math.max(0, Math.min(1, (k - from) / len)); return 1 - Math.pow(1 - t, 3); }

    QtObject { id: now; property date date: new Date() }
    Timer { interval: 1000; running: true; repeat: true; onTriggered: now.date = new Date() }

    Column {
        id: clockCol
        x: root.across(width)
        visible: (root.clockSize !== "off" || root.showDate || root.greeting !== "") && root.design !== "terminal" && root.design !== "card" && !root.full
        y: (root.design === "orbit" ? root.height * 0.40 : root.design === "split" ? root.height * 0.34 : root.design === "poster" ? root.height * 0.745 : root.height * 0.36) - height / 2 + (1 - root.part(0, 0.6)) * 24 * root.s
        opacity: root.part(0, 0.6) * root.awake
        spacing: 2 * root.s
        Text {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: root.clockSize !== "off" && root.design !== "poster"
            text: root.cfg("hour12", "false") === "true" ? Qt.formatTime(now.date, "h:mm AP") : Qt.formatTime(now.date, "hh:mm")
            font.family: root.font
            font.pixelSize: (root.clockSize === "small" ? 76 : root.design === "orbit" ? 112 : root.design === "split" ? 120 : 132) * root.s
            font.weight: Font.DemiBold
            font.letterSpacing: -2 * root.s
            color: c.text
            renderType: Text.CurveRendering
        }
        Text {
            anchors.horizontalCenter: parent.horizontalCenter
            // (in your language: Monolith's, sent with the rest (login_sync.py); the greeter's
            // own is the system's, English on most installs (#53))
            visible: root.showDate
            text: root.dateText(now.date, "dddd d MMMM")
            font.family: root.font
            font.pixelSize: 22 * root.s
            font.weight: Font.Medium
            color: c.sub
        }
        // (a line of your own under it: Settings → Login screen → Greeting)
        Text {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: root.greeting !== ""
            topPadding: 6 * root.s
            text: root.greeting
            font.family: root.font
            font.pixelSize: 18 * root.s
            color: c.text
            opacity: 0.85
        }
    }

    // ── the password pill ──
    Item {
        id: who
        width: root.opt("boxW", 420 * root.s)
        height: pill.height + 40 * root.s
        x: root.full ? root.opt("boxX", root.across(width)) : root.design === "terminal" ? 80 * root.s + 150 * root.s : root.across(width)
        y: root.full ? root.opt("boxTop", root.boxY - pill.height / 2) : root.boxY - pill.height / 2 + (1 - root.part(0.25, 0.6)) * 24 * root.s
        opacity: root.part(0.25, 0.6) * root.awake * staying
        property real staying: root.goneBy ? 0 : 1
        Behavior on staying { NumberAnimation { duration: 250 } }
        transform: Translate { id: shakeX }

        Rectangle {
            id: pill
            width: parent.width
            height: root.opt("boxH", 64 * root.s)
            radius: root.opt("boxRadius", root.rounded(height))
            readonly property bool bare: root.design === "terminal"
            color: bare ? "transparent" : root.opt("boxFill", Qt.alpha(c.container, 0.78))
            border.width: bare ? 0 : root.opt("boxLineW", Math.max(1, root.s))
            border.color: root.message !== "" ? root.opt("boxLineBad", Qt.alpha(c.error, 0.9)) : (pwd.activeFocus ? root.opt("boxLineOn", Qt.alpha(c.primary, 0.55)) : root.opt("boxLine", Qt.alpha(c.outline, 0.5)))
            Behavior on border.color { ColorAnimation { duration: 200 } }

            // your picture; a click (or ↑ ↓) goes to the next user when there are more
            Rectangle {
                id: avatar
                // (on the card it's big, over your name)
                readonly property bool big: root.design === "card"
                // (a full design's: where it says, in the screen's own places)
                readonly property real own: root.full ? root.opt("faceSize", 0) : -1
                x: own >= 0 ? root.opt("faceX", 0) - who.x : big ? (pill.width - width) / 2 : 10 * root.s
                y: own >= 0 ? root.opt("faceY", 0) - who.y : big ? -((root.showFace ? 110 : 60) + 220 - 48) * root.s + pill.height / 2 : (pill.height - height) / 2
                visible: root.showFace && !pill.bare && own !== 0
                width: own >= 0 ? own : big ? 132 * root.s : root.faceInBox ? 44 * root.s : 0; height: own >= 0 ? own : big ? width : 44 * root.s; radius: height / 2
                color: root.opt("faceFill", c.primary)
                // (another account: its picture pops in)
                NumberAnimation { id: facePop; target: avatar; property: "scale"; from: 0.82; to: 1; duration: 320; easing.type: Easing.OutBack; easing.overshoot: 1.6 }
                Connections { target: root; function onUserIndexChanged() { if (root.k >= 1) facePop.restart(); } }
                Text {
                    anchors.centerIn: parent
                    visible: !(root.ownFace ? faceImg.status === Image.Ready : faceRound.shown)
                    text: root.userName.length > 0 ? root.userName[0].toUpperCase() : "?"
                    font.family: root.font
                    font.pixelSize: avatar.height * 0.45
                    font.weight: Font.Bold
                    color: root.opt("faceInk", root.full ? c.primaryInk : c.onPrimary)
                }
                // (yours: round already)
                Image {
                    id: faceImg
                    anchors.fill: parent
                    visible: root.ownFace
                    source: root.ownFace ? root.face : ""
                    sourceSize: Qt.size(width * 2, height * 2)
                    fillMode: Image.PreserveAspectCrop
                    smooth: true
                    mipmap: true
                    asynchronous: true
                }
                // (anyone else's: a square picture, cut to the circle as it's painted; the greeter
                // has no mask to do it with, and a picture left square showed its corners)
                Image {
                    id: faceRaw
                    visible: false
                    source: root.ownFace ? "" : root.face
                    sourceSize: Qt.size(avatar.width * 2, avatar.height * 2)
                    fillMode: Image.PreserveAspectCrop
                    asynchronous: true
                    onStatusChanged: faceRound.load()
                }
                Canvas {
                    id: faceRound
                    anchors.fill: parent
                    property bool shown: false
                    visible: !root.ownFace && shown
                    renderStrategy: Canvas.Immediate
                    function load() {
                        shown = false;
                        if (root.ownFace || root.face === "" || faceRaw.status !== Image.Ready) { requestPaint(); return; }
                        if (isImageLoaded(root.face)) { shown = true; requestPaint(); } else loadImage(root.face);
                    }
                    onImageLoaded: if (!root.ownFace && root.face !== "" && isImageLoaded(root.face)) { shown = true; requestPaint(); }
                    onWidthChanged: requestPaint()
                    onPaint: {
                        const ctx = getContext("2d");
                        ctx.reset();
                        if (!shown) return;
                        const w = width, h = height, iw = faceRaw.implicitWidth, ih = faceRaw.implicitHeight;
                        if (iw <= 0 || ih <= 0) return;
                        ctx.beginPath();
                        ctx.arc(w / 2, h / 2, Math.min(w, h) / 2, 0, 2 * Math.PI);
                        ctx.closePath();
                        ctx.clip();
                        // (filling the circle, its middle kept)
                        const k = Math.max(w / iw, h / ih);
                        ctx.drawImage(root.face, (w - iw * k) / 2, (h - ih * k) / 2, iw * k, ih * k);
                    }
                }
                MouseArea {
                    anchors.fill: parent
                    enabled: root.userCount > 1
                    cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                    onClicked: root.nextUser(1)
                }
            }

            TextInput {
                id: pwd
                anchors.left: parent.left; anchors.leftMargin: pill.bare ? 0 : root.opt("boxPadL", (root.faceInBox ? 70 : 24) * root.s)
                // (an arrow outside the box: the typing goes to the box's own edge)
                anchors.right: root.opt("goOut", false) ? parent.right : go.left; anchors.rightMargin: root.opt("boxPadR", 12 * root.s)
                anchors.verticalCenter: parent.verticalCenter
                // (what's typed is kept here and never drawn: the dots below stand for it, so each
                // one can move; the text's own dots just appeared)
                echoMode: TextInput.Password
                passwordCharacter: "●"
                passwordMaskDelay: 0
                font.family: root.font
                font.pixelSize: 18 * root.s
                color: "transparent"
                selectionColor: "transparent"
                selectedTextColor: "transparent"
                cursorDelegate: Item {}
                clip: true
                focus: true
                enabled: !root.busy
                opacity: root.busy ? 0.5 : 1
                inputMethodHints: Qt.ImhHiddenText | Qt.ImhSensitiveData | Qt.ImhNoPredictiveText | Qt.ImhNoAutoUppercase
                onAccepted: root.tryLogin()
                property int before: 0
                onTextChanged: {
                    if (text !== "") root.message = "";
                    root.stir();
                    // (typed up to its length, not deleted down to it; Caps Lock on: yours to send)
                    if (root.auto && !root.autoRest && root.known > 0 && text.length === root.known && before < text.length && !caps.on) itself.restart();
                    else itself.stop();
                    before = text.length;
                    // (one dot a character: the new ones added at the end, the deleted ones taken from it)
                    while (dotModel.count < text.length) dotModel.append({});
                    while (dotModel.count > text.length) dotModel.remove(dotModel.count - 1);
                }
                // (always typed at the end: a caret moved back with the arrows couldn't be seen)
                onCursorPositionChanged: if (cursorPosition !== text.length) cursorPosition = text.length
                Keys.onEscapePressed: text = ""
                Keys.onUpPressed: root.nextUser(-1)
                Keys.onDownPressed: root.nextUser(1)
                // (a full design's own keys: Tab and the arrows sideways, for its sessions and accounts)
                Keys.onPressed: (e) => { root.stir(); if (root.full && typeof deco.item.key === "function" && deco.item.key(e.key, e.modifiers) === true) e.accepted = true; }
                Text {
                    anchors.verticalCenter: parent.verticalCenter
                    visible: pwd.text === "" && !pill.bare
                    // (a full design shows your name itself)
                    text: (root.opt("boxNamed", !root.full) ? root.userName + "  ·  " : "") + (root.noPass ? root.cfg("t_enter", "press Enter") : root.cfg("t_password", "password"))
                    font.family: root.font
                    font.pixelSize: 17 * root.s
                    color: root.opt("boxHintInk", c.sub)
                    opacity: 0.8
                    elide: Text.ElideRight
                    width: parent.width
                }

                // the password as dots: each one pops in as it's typed (growing past its size and
                // settling, rising a little), shrinks away when deleted, and all of them fall out
                // together when the password is cleared; the caret glides after the last one
                ListModel { id: dotModel }
                ListView {
                    id: dots
                    readonly property real dot: root.opt("dot", 10 * root.s)
                    readonly property real gap: root.opt("dotGap", 7 * root.s)
                    readonly property real run: count * (dot + gap)
                    anchors.left: parent.left
                    anchors.verticalCenter: parent.verticalCenter
                    width: parent.width - 6 * root.s
                    height: Math.max(28 * root.s, dot * 2.4)
                    visible: root.dotKind !== "none"
                    orientation: ListView.Horizontal
                    interactive: false
                    spacing: gap
                    model: dotModel
                    // (more dots than fit: the newest stay in sight)
                    contentX: Math.max(0, run - width)
                    Behavior on contentX { NumberAnimation { duration: 160; easing.type: Easing.OutCubic } }
                    delegate: Item {
                        id: dotItem
                        width: dots.dot; height: dots.height
                        property real grow: 1
                        property real rise: 0
                        Rectangle {
                            visible: root.dotKind !== "stars"
                            anchors.centerIn: parent
                            anchors.verticalCenterOffset: dotItem.rise
                            width: dots.dot; height: width; radius: root.dotKind === "squares" ? width * 0.16 : width / 2
                            color: root.opt("boxInk", c.text)
                            scale: dotItem.grow
                        }
                        // (a star: three strokes across one another, no font needed)
                        Item {
                            visible: root.dotKind === "stars"
                            anchors.centerIn: parent
                            anchors.verticalCenterOffset: dotItem.rise
                            width: dots.dot; height: width
                            scale: dotItem.grow
                            Repeater {
                                model: 3
                                Rectangle {
                                    required property int index
                                    anchors.centerIn: parent
                                    width: dots.dot * 0.26; height: dots.dot * 1.24; radius: width / 2
                                    rotation: index * 60
                                    color: root.opt("boxInk", c.text)
                                }
                            }
                        }
                    }
                    add: Transition {
                        ParallelAnimation {
                            NumberAnimation { property: "opacity"; from: 0; to: 1; duration: 140; easing.type: Easing.OutCubic }
                            NumberAnimation { property: "grow"; from: 0.2; to: 1; duration: 320; easing.type: Easing.OutBack; easing.overshoot: 2.4 }
                            NumberAnimation { property: "rise"; from: 7 * root.s; to: 0; duration: 320; easing.type: Easing.OutCubic }
                        }
                    }
                    remove: Transition {
                        ParallelAnimation {
                            NumberAnimation { property: "opacity"; to: 0; duration: 170; easing.type: Easing.InCubic }
                            NumberAnimation { property: "grow"; to: 0.2; duration: 170; easing.type: Easing.InCubic }
                            NumberAnimation { property: "rise"; to: 5 * root.s; duration: 170; easing.type: Easing.InCubic }
                        }
                    }
                }
                Rectangle {
                    id: caret
                    width: Math.max(2, 2 * root.s); height: Math.max(22 * root.s, dots.dot * 2); radius: width / 2
                    anchors.verticalCenter: parent.verticalCenter
                    x: root.dotKind === "none" ? 0 : Math.min(dots.run, dots.width) + (pwd.text === "" ? 0 : 1 * root.s)
                    color: root.opt("boxCaret", c.primary)
                    visible: pwd.activeFocus && !root.busy && (pwd.text !== "" || pill.bare)
                    Behavior on x { NumberAnimation { duration: 160; easing.type: Easing.OutCubic } }
                    SequentialAnimation on opacity {
                        running: caret.visible; loops: Animation.Infinite
                        NumberAnimation { from: 1; to: 1; duration: 520 }
                        NumberAnimation { from: 1; to: 0; duration: 180 }
                        NumberAnimation { from: 0; to: 0; duration: 320 }
                        NumberAnimation { from: 0; to: 1; duration: 180 }
                    }
                }
            }

            // the arrow, once there's something to send; turning while it logs in
            Rectangle {
                id: go
                // (a full design's: with a word before the arrow, always there, or outside the box)
                readonly property string word: root.opt("goText", "")
                readonly property bool stays: root.opt("goAlways", false)
                readonly property color ink: root.opt("goInk", root.full ? c.primaryInk : c.onPrimary)
                readonly property color fill: root.opt("goFill", c.primary)
                anchors.right: parent.right; anchors.rightMargin: root.opt("goOut", false) ? -width - root.opt("goGap", 10 * root.s) : root.opt("goGap", 10 * root.s)
                anchors.verticalCenter: parent.verticalCenter
                width: word !== "" ? goWord.implicitWidth + goSym.width + 3.4 * goWord.font.pixelSize : root.opt("goW", 44 * root.s); height: root.opt("goH", word !== "" ? 44 * root.s : width)
                radius: root.opt("goRadius", root.shape === "pill" ? width / 2 : root.rounded(64 * root.s) * 0.7)
                color: goMouse.containsMouse && fill.a > 0 ? Qt.lighter(fill, 1.08) : fill
                visible: !pill.bare
                readonly property bool on: pwd.text !== "" || root.busy || root.noPass
                opacity: on ? 1 : stays ? 0.55 : 0
                scale: (on || stays ? 1 : 0.6) * (goMouse.pressed ? 0.93 : 1)
                Behavior on opacity { NumberAnimation { duration: 180 } }
                Behavior on scale { NumberAnimation { duration: 220; easing.type: Easing.OutBack } }
                Rectangle { visible: root.opt("goLine", "") !== ""; width: root.opt("boxLineW", 1); height: parent.height; color: root.opt("goLine", "transparent") }
                Text {
                    id: goWord
                    visible: go.word !== ""
                    x: 1.3 * font.pixelSize
                    anchors.verticalCenter: parent.verticalCenter
                    text: go.word
                    font.family: root.font
                    font.pixelSize: root.opt("goFont", 15 * root.s)
                    font.weight: Font.Bold
                    color: go.ink
                }
                Sym {
                    id: goSym
                    anchors.centerIn: parent
                    anchors.horizontalCenterOffset: go.word !== "" ? goWord.implicitWidth / 2 + 0.4 * goWord.font.pixelSize : 0
                    name: root.busy ? "progress_activity" : "arrow_forward"
                    color: go.ink
                    size: root.opt("goSize", 22 * root.s)
                    // (upright again once the wait is over: the arrow used to stay at the angle the spinner stopped at)
                    RotationAnimation on rotation { running: root.busy; from: 0; to: 360; duration: 900; loops: Animation.Infinite; onRunningChanged: if (!running) goSym.rotation = 0 }
                    rotation: 0
                }
                MouseArea { id: goMouse; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: root.tryLogin() }
            }
        }

        // a wrong password, or Caps Lock on, or (Enter by itself, not learnt yet) that it's yours once more
        Text {
            id: caps
            readonly property bool on: typeof keyboard !== "undefined" && !!keyboard && !!keyboard.capsLock
            readonly property bool learning: root.auto && root.known === 0 && pwd.text !== "" && root.memory !== null
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.horizontalCenterOffset: root.full && root.opt("noteX", -1) >= 0 ? root.opt("noteX", 0) - who.x - who.width / 2 : 0
            anchors.top: pill.bottom; anchors.topMargin: root.full && root.opt("noteY", -1) >= 0 ? root.opt("noteY", 0) - who.y - pill.height : 14 * root.s
            text: root.message !== "" ? root.message : on ? root.cfg("t_caps", "Caps Lock is on")
                : learning ? root.cfg("t_learn", "Press Enter this once, it's done for you from then on") : ""
            color: root.message !== "" ? root.opt("noteBad", c.error) : root.opt("noteInk", c.sub)
            font.family: root.font
            font.pixelSize: root.opt("noteSize", 14 * root.s)
            font.weight: Font.Medium
            opacity: text !== "" ? 1 : 0
            Behavior on opacity { NumberAnimation { duration: 200 } }
        }
    }
    SequentialAnimation {
        id: shake
        NumberAnimation { target: shakeX; property: "x"; to: 14 * root.s; duration: 45 }
        NumberAnimation { target: shakeX; property: "x"; to: -12 * root.s; duration: 70 }
        NumberAnimation { target: shakeX; property: "x"; to: 8 * root.s; duration: 70 }
        NumberAnimation { target: shakeX; property: "x"; to: -4 * root.s; duration: 70 }
        NumberAnimation { target: shakeX; property: "x"; to: 0; duration: 60 }
    }
    function nextUser(d) {
        if (userCount < 2) return;
        userIndex = (userIndex + d + userCount) % userCount;
        pwd.text = ""; message = ""; autoRest = false;
    }

    // ── the corners: the session (a click opens the list of them above it), the power buttons ──
    component Corner: Rectangle {
        id: cb
        property string icon
        property string label
        property bool wide: false
        property bool lit: false          // held highlighted (its menu is open)
        property bool named: true         // the label written out (else the icons alone)
        property string trail: ""         // an icon after the label
        property real trailTurn: 0
        signal clicked
        height: 44 * root.s
        width: wide ? row.implicitWidth + 32 * root.s : height
        radius: height / 2
        color: ma.containsMouse || lit ? Qt.alpha(c.container, 0.85) : "transparent"
        Behavior on color { ColorAnimation { duration: 150 } }
        // (pressed: it gives a little)
        scale: ma.pressed ? 0.92 : 1
        Behavior on scale { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
        Row {
            id: row
            anchors.centerIn: parent
            spacing: 10 * root.s
            Sym { name: cb.icon; size: 22 * root.s; color: ma.containsMouse ? c.text : c.sub; anchors.verticalCenter: parent.verticalCenter }
            Text {
                visible: cb.wide && cb.named
                text: cb.label
                font.family: root.font
                font.pixelSize: 15 * root.s
                font.weight: Font.Medium
                color: ma.containsMouse || cb.lit ? c.text : c.sub
                anchors.verticalCenter: parent.verticalCenter
            }
            Sym {
                visible: cb.trail !== "" && sym.status === FontLoader.Ready
                name: cb.trail
                size: 20 * root.s
                color: ma.containsMouse || cb.lit ? c.text : c.sub
                anchors.verticalCenter: parent.verticalCenter
                rotation: cb.trailTurn
                Behavior on rotation { NumberAnimation { duration: 260; easing.type: Easing.OutCubic } }
            }
        }
        MouseArea { id: ma; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: cb.clicked() }
        readonly property bool hovered: ma.containsMouse
    }

    Corner {
        id: sessionChip
        x: 28 * root.s
        y: root.height - height - 28 * root.s
        opacity: root.part(0.5, 0.5) * root.awake
        visible: root.showSession && (root.sessionCount > 1 || root.sessionName !== "") && !root.full
        wide: true
        // (without the icons' font there would be nothing left to click)
        named: root.showSessionName || sym.status !== FontLoader.Ready
        icon: "desktop_windows"
        label: root.sessionName
        trail: root.sessionCount > 1 ? "expand_more" : ""
        trailTurn: root.sessionsOpen ? 0 : 180
        lit: root.sessionsOpen
        onClicked: if (root.sessionCount > 1) root.openSessions()
    }

    // ── the sessions, in a menu rising out of the chip: the one picked ticked, ↑ ↓ and Enter
    // work, Esc or a click anywhere else closes it ──
    property bool sessionsOpen: false
    property int menuIndex: 0
    function openSessions() { menuIndex = sessionIndex; sessionsOpen = true; sessMenu.forceActiveFocus(); }
    function closeSessions() { sessionsOpen = false; pwd.forceActiveFocus(); }
    function pickSession(i) { sessionIndex = i; closeSessions(); }

    MouseArea {
        anchors.fill: parent
        z: 5
        visible: root.sessionsOpen
        onClicked: root.closeSessions()
    }
    Rectangle {
        id: sessMenu
        z: 6
        readonly property real pad: 6 * root.s
        // (a full design's: opening up or down from where its own button is, kept on the screen)
        readonly property bool down: root.full && root.opt("menuDown", false) === true
        x: root.full ? Math.max(8 * root.s, Math.min(root.width - width - 8 * root.s, root.opt("menuX", 28 * root.s))) : sessionChip.x
        y: root.full ? root.opt("menuY", root.height - 82 * root.s) - (down ? 0 : height) : sessionChip.y - height - 10 * root.s
        width: root.full ? root.opt("menuW", 260 * root.s) : Math.max(sessionChip.width, 260 * root.s)
        height: sessList.implicitHeight + 2 * pad
        radius: 22 * root.s + pad
        color: Qt.alpha(c.container, 0.94)
        border.width: Math.max(1, root.s)
        border.color: Qt.alpha(c.outline, 0.6)
        // rising out of the chip: grows from its corner and slides up into place, a touch of
        // bounce coming in, straight going out
        transformOrigin: down ? Item.TopLeft : Item.BottomLeft
        opacity: root.sessionsOpen ? 1 : 0
        scale: root.sessionsOpen ? 1 : 0.9
        visible: opacity > 0.01
        transform: Translate { id: sessSlide; y: root.sessionsOpen ? 0 : (sessMenu.down ? -10 : 10) * root.s }
        Behavior on opacity { NumberAnimation { duration: root.sessionsOpen ? 200 : 150; easing.type: Easing.OutCubic } }
        Behavior on scale { NumberAnimation { duration: root.sessionsOpen ? 320 : 160; easing.type: root.sessionsOpen ? Easing.OutBack : Easing.InCubic; easing.overshoot: 1.3 } }
        Behavior on height { NumberAnimation { duration: 200; easing.type: Easing.OutCubic } }

        Keys.onUpPressed: root.menuIndex = (root.menuIndex - 1 + root.sessionCount) % root.sessionCount
        Keys.onDownPressed: root.menuIndex = (root.menuIndex + 1) % root.sessionCount
        Keys.onReturnPressed: root.pickSession(root.menuIndex)
        Keys.onEnterPressed: root.pickSession(root.menuIndex)
        Keys.onSpacePressed: root.pickSession(root.menuIndex)
        Keys.onEscapePressed: root.closeSessions()
        MouseArea { anchors.fill: parent }   // (clicks between the rows don't close it)

        Column {
            id: sessList
            x: sessMenu.pad; y: sessMenu.pad
            spacing: 2 * root.s
            Repeater {
                model: root.sessionList
                delegate: Rectangle {
                    id: row
                    required property string name
                    required property int index
                    readonly property bool current: index === root.sessionIndex
                    readonly property bool lit: index === root.menuIndex
                    width: sessMenu.width - 2 * sessMenu.pad
                    height: 44 * root.s
                    radius: height / 2
                    color: lit ? Qt.alpha(c.primary, rowMouse.pressed ? 0.26 : 0.16) : "transparent"
                    Behavior on color { ColorAnimation { duration: 140 } }
                    // each row in a moment after the one above it
                    opacity: 0
                    property real slide: 6 * root.s
                    transform: Translate { y: row.slide }
                    states: State {
                        name: "open"
                        when: root.sessionsOpen
                        PropertyChanges { target: row; opacity: 1; slide: 0 }
                    }
                    transitions: [
                        Transition {
                            from: ""; to: "open"
                            SequentialAnimation {
                                PauseAnimation { duration: 40 + row.index * 35 }
                                ParallelAnimation {
                                    NumberAnimation { target: row; property: "opacity"; duration: 200; easing.type: Easing.OutCubic }
                                    NumberAnimation { target: row; property: "slide"; duration: 260; easing.type: Easing.OutCubic }
                                }
                            }
                        },
                        Transition {
                            from: "open"; to: ""
                            NumberAnimation { target: row; properties: "opacity,slide"; duration: 120; easing.type: Easing.InCubic }
                        }
                    ]
                    Sym {
                        id: rowIcon
                        x: 14 * root.s
                        anchors.verticalCenter: parent.verticalCenter
                        name: "desktop_windows"
                        size: 20 * root.s
                        color: row.current ? c.primary : c.sub
                    }
                    Text {
                        id: label
                        anchors.left: rowIcon.right; anchors.leftMargin: 12 * root.s
                        anchors.right: tick.left; anchors.rightMargin: 8 * root.s
                        anchors.verticalCenter: parent.verticalCenter
                        text: row.name
                        elide: Text.ElideRight
                        font.family: root.font
                        font.pixelSize: 15 * root.s
                        font.weight: row.current ? Font.DemiBold : Font.Medium
                        color: c.text
                    }
                    Sym {
                        id: tick
                        anchors.right: parent.right; anchors.rightMargin: 14 * root.s
                        anchors.verticalCenter: parent.verticalCenter
                        name: "check"
                        size: 20 * root.s
                        color: c.primary
                        opacity: row.current ? 1 : 0
                        scale: row.current ? 1 : 0.4
                        Behavior on opacity { NumberAnimation { duration: 160 } }
                        Behavior on scale { NumberAnimation { duration: 240; easing.type: Easing.OutBack } }
                    }
                    MouseArea {
                        id: rowMouse
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onEntered: root.menuIndex = row.index
                        onClicked: root.pickSession(row.index)
                    }
                }
            }
        }
    }

    Row {
        id: power
        visible: root.showPower && !root.full && (root.canSleep || root.canRestart || root.canOff)
        x: root.powerX(width, 44 * root.s, 6 * root.s, 28 * root.s)
        y: root.height - height - 28 * root.s
        opacity: root.part(0.5, 0.5) * root.awake
        spacing: 6 * root.s
        // what the button under the pointer does, beside them
        Text {
            anchors.verticalCenter: parent.verticalCenter
            text: sleepB.hovered ? root.cfg("t_sleep", "Sleep") : rebootB.hovered ? root.cfg("t_restart", "Restart") : offB.hovered ? root.cfg("t_off", "Power off") : ""
            font.family: root.font
            font.pixelSize: 15 * root.s
            font.weight: Font.Medium
            color: c.text
            rightPadding: 6 * root.s
        }
        Corner { id: sleepB; icon: "bedtime"; visible: root.canSleep; onClicked: root.sleep() }
        Corner { id: rebootB; icon: "restart_alt"; visible: root.canRestart; onClicked: root.restart() }
        Corner { id: offB; icon: "power_settings_new"; visible: root.canOff; onClicked: root.powerOff() }
    }

    Component.onCompleted: {
        recall();
        pickNext();
        pwd.forceActiveFocus();
        if (typeof keyboard !== "undefined" && keyboard) keyboard.numLock = true;
    }
    Timer { interval: 300; running: true; onTriggered: pwd.forceActiveFocus() }

    // The pointer, on Wayland. weston only says there's a mouse once it has moved. The login window
    // is under it already, and is then told "the pointer is over you" with the number 0, which Qt
    // reads as "it isn't": it never asked for a pointer picture, and none showed for as long as the
    // login screen stood (unless the mouse happened to move while it started). A see-through window
    // a few pixels wide, put under the pointer at its first movement and taken away again, has the
    // pointer come in once more, with a number Qt takes.
    property bool nudged: false
    HoverHandler {
        enabled: !root.nudged && Qt.platform.pluginName.indexOf("wayland") === 0
        onPointChanged: {
            if (root.nudged) return;
            root.nudged = true;
            const w = root.Window.window;
            nudge.x = (w ? w.x : 0) + Math.round(point.position.x) - 4;
            nudge.y = (w ? w.y : 0) + Math.round(point.position.y) - 4;
            nudge.visible = true;
            nudgeGone.start();
        }
    }
    Window {
        id: nudge
        flags: Qt.ToolTip | Qt.FramelessWindowHint
        color: "transparent"; width: 8; height: 8; visible: false
        // (taken away a moment after it's really on the screen, however slow the PC is)
        onFrameSwapped: if (visible && !nudgeOff.running) nudgeOff.start()
    }
    Timer { id: nudgeOff; interval: 150; onTriggered: nudge.visible = false }
    // (never left there, whatever happens)
    Timer { id: nudgeGone; interval: 2000; onTriggered: nudge.visible = false }
}
