// Your wallpaper crumbles to sand and blows off over a desert at night: dunes and far hills, a ringed
// planet, falling stars. The time stands in the sand as numbers of glass that fill with the minute, the date
// is written in the sand. Each character you type is a star that strikes the sand, a wrong password is a red
// storm, while it's checked the sky turns, and the right one blows it all away.
// Drawn on the graphics card: the shaders are in sddm/dunes (make.sh makes the .qsb files here; the glow
// is the Slab's, sddm/slab). Where they can't be drawn (no graphics card, an old one),
// or far too slowly, `cant` says so and the login screen takes the Monolith design, which is a picture.
import QtQuick
import QtQuick.Window

Item {
    id: o
    required property var ui
    readonly property real u: ui.s * 4 / 3
    readonly property var c: ui.colours
    // what stands in the sand: the time in numbers, or the Slab's slab with the time cut into it
    readonly property bool mono: ui.cfg("dunes", "clock") === "monolith"
    readonly property int parts: mono ? 9 : 4
    function has(n) { return ui.cfg("part" + n, "true") !== "false"; }
    function r(px, h) { return ui.shape === "square" ? Math.min(px, 6) * u : ui.shape === "pill" && h > 0 ? h * u / 2 : px * u; }

    // ── can it be drawn here ──
    readonly property bool gpu: GraphicsInfo.api !== GraphicsInfo.Software && GraphicsInfo.api !== GraphicsInfo.Null
    // (asked for its version, Qt says the one it wanted, not the one it got. So: two points drawn by a
    // shader of the same kind, and read back)
    property bool broken: false
    property var grab: null
    ShaderEffect {
        id: probe
        width: 2; height: 2
        property matrix4x4 m: Qt.matrix4x4(0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0)
        fragmentShader: "slab-probe.frag.qsb"
    }
    Canvas {
        id: read
        width: 2; height: 2
        renderStrategy: Canvas.Immediate
        onImageLoaded: requestPaint()
        onPaint: {
            if (!o.grab || !isImageLoaded(o.grab.url)) return;
            const g = getContext("2d"); g.clearRect(0, 0, 2, 2); g.drawImage(o.grab.url, 0, 0, 2, 2);
            const p = g.getImageData(0, 0, 1, 1).data;
            o.broken = !(p[0] > 200 && p[1] > 90 && p[1] < 170 && p[2] < 60);
            if (o.broken) console.warn("dunes: this graphics card can't draw it, the picture design instead");
            unloadImage(o.grab.url); o.grab = null;
        }
    }
    Timer { interval: 120; running: true; onTriggered: if (o.gpu) probe.grabToImage(r => { o.grab = r; read.loadImage(r.url); }, Qt.size(2, 2)) }
    property bool slow: false
    readonly property bool cant: !gpu || broken || slow || look.status === ShaderEffect.Error || stone.status === ShaderEffect.Error
    // moving: everything; still: the time stands there, and a new picture is only drawn when something changes
    readonly property bool calm: !ui.moving

    // ── what Main.qml reads ──
    readonly property bool full: true
    readonly property bool rests: true
    readonly property bool covers: true
    readonly property real grows: 1.15
    // (the time is wide: at a side it stands as far over as it can without running off the screen)
    readonly property real reach: Math.max(0, 1 - (mono ? 0.14 : 0.36) / (0.36 * Math.max(1, (mono ? 0.64 : 1.42) / (width / Math.max(1, height))) / Math.min(1.15, Math.max(0.6, ui.sizeK)) * width / Math.max(1, height)) - 0.05)
    readonly property real cx: Math.min(width * (1 + reach) / 2, Math.max(width * (1 - reach) / 2, ui.across(0)))
    // (what's typed is in the sand: the box itself is only the arrow, under it)
    readonly property real boxW: 48 * u
    readonly property real boxH: 48 * u
    // (the power buttons in the middle: they have that place, and the arrow stands at the right)
    readonly property bool mid: ui.powerPlace === "center" && ui.showPower
    readonly property real boxX: mid ? width - 88 * u : cx - 24 * u
    readonly property real boxTop: height - 84 * u
    readonly property real boxRadius: 0
    readonly property color boxFill: "transparent"
    readonly property real boxLineW: 0
    readonly property color boxInk: "transparent"
    readonly property color boxCaret: "transparent"
    readonly property color boxHintInk: "transparent"
    readonly property real boxPadL: 0
    readonly property real boxPadR: 0
    readonly property real goW: 48 * u
    readonly property real goH: 48 * u
    readonly property real goGap: 0
    readonly property real goRadius: r(24, 48)
    readonly property color goFill: pad
    readonly property color goInk: ink
    readonly property real goSize: 22 * u
    readonly property real faceSize: who.visible ? 44 * u : 0
    readonly property real faceX: 40 * u
    readonly property real faceY: height - 82 * u
    readonly property color faceFill: ui.colours.mono ? "#ececec" : has("Sunset") ? "#ffb3d1" : c.primary
    readonly property color faceInk: has("Sunset") || c.mono ? "#160f38" : c.primaryInk
    readonly property real noteX: cx
    // (under the arrow: over it is what is typed)
    readonly property real noteY: height - 30 * u
    readonly property color noteInk: ink
    readonly property real noteSize: 15 * u
    readonly property color noteBad: "#ffd6cf"
    readonly property real menuX: session.x
    readonly property real menuY: session.y - 8 * u
    // (the right password: how long the login window stays, in ms, for it all to blow away)
    readonly property int leave: calm ? 0 : 1300
    function key(k, m) {
        if (k === Qt.Key_Tab || k === Qt.Key_Backtab) { if (ui.showSession && ui.sessionCount > 1) ui.openSessions(); return true; }
        return false;
    }

    // ── its colours: an odd sunset (pink, violet, deep blue), or the ones your desktop has ──
    readonly property bool sunset: has("Sunset") && !c.mono
    readonly property color ink: "#f0eaff"
    readonly property color dim: "#b9addf"
    readonly property color pad: sunset ? Qt.rgba(0.06, 0.047, 0.17, 0.78) : Qt.rgba(0.05, 0.05, 0.06, 0.78)
    function lin(k) { return Qt.vector3d(Math.pow(k.r, 2.2), Math.pow(k.g, 2.2), Math.pow(k.b, 2.2)); }
    // (the accent, turned round the colour wheel a little and made strong enough to be light)
    function near(k, turn, s, l) { return k.hslHue < 0 || k.hslSaturation < 0.08 ? lin(Qt.hsla(0, 0, l, 1)) : lin(Qt.hsla((k.hslHue + turn + 1) % 1, s, l, 1)); }
    readonly property vector3d c1: c.mono ? lin(Qt.color("#dcdcdc")) : sunset ? lin(Qt.hsla(0.915, 0.95, 0.70, 1)) : near(c.primary, 0, 0.82, 0.68)
    readonly property vector3d c2: c.mono ? lin(Qt.color("#9a9a9a")) : sunset ? lin(Qt.hsla(0.745, 0.92, 0.63, 1)) : near(c.primary, -0.12, 0.8, 0.60)
    readonly property vector3d c3: c.mono ? lin(Qt.color("#5a5a5a")) : sunset ? lin(Qt.hsla(0.655, 0.78, 0.44, 1)) : near(c.primary, -0.22, 0.6, 0.44)

    // ── what happens ──
    property string mode: "wait"          // wait (the wallpaper as it is), stand, open
    property real t: 0                    // since this mode began
    property real clock: 0
    property real lastTouch: 0
    property var turns: []                // what turns: the four numbers, or the slab's nine layers
    property var rings: []                // the stars that fall on the sand: where, when they strike, how hard
    property var later: []
    property real eyeX: 0
    property real eyeY: 0
    property real eyeTX: 0
    property real eyeTY: 0
    property real sRed: 0
    property real sPulse: 0
    property real sCa: 0
    property real sFlash: 0
    property real sShake: 0
    property real sBurst: 0
    property real spin: 0
    property real sSky: 0                  // how far the sky has turned
    property real sStorm: 0
    property real nextStar: 0
    property string landView: ""
    property real landAt: -1
    property real skyAt: -1
    property int minute: Math.floor(Date.now() / 60000)
    property bool opening: false
    readonly property bool withTiles: has("Grains") && !calm && ui.cfg("intro", "true") !== "false"

    function clamp(v) { return Math.min(1, Math.max(0, v)); }
    function soft(v) { v = clamp(v); return v * v * (3 - 2 * v); }
    function after(s, f) { later.push({ at: clock + s, f: f }); }
    // a star that strikes at (x, z), `s` seconds from now (eight at a time: the one that struck longest ago makes way)
    function fall(x, z, a, s) { if (rings.length >= 8) { let old = 0; rings.forEach((r, i) => { if (r.t < rings[old].t) old = i; }); rings.splice(old, 1); } rings.push({ x: x, z: z, t: clock + s, a: a }); }
    function stand() {
        if (mode !== "wait") return;
        mode = "stand"; t = 0;
        if (!withTiles) { t = 3.2; }
        if (calm) return;
        after(3.55 - t, () => {
            sPulse = 1.5; sFlash = 0.22; sShake = 1.1; sCa = 0.04; sBurst = 0.9;
            [[0, -2.6, 2.6, 0.02], [-7.5, -6, 1.6, 0.16], [7, -8, 1.8, 0.27], [2.5, -15, 2.2, 0.42]].forEach(q => fall(q[0], q[1], q[2], q[3]));
            turns.forEach((k, i) => after(i * 0.05, () => { k.v += i % 2 ? 2 : -2; }));
        });
    }
    property int had: 0
    readonly property int typed: ui.typed
    onTypedChanged: {
        const more = typed > had, none = typed === 0; had = typed; touch();
        if (calm || mode !== "stand") return;
        if (more) {
            // (where its mark appears: the last of the row)
            const n = Math.min(16, typed), i = Math.floor(Math.random() * (parts - 0.01)), d = Math.random() < 0.5 ? -1 : 1;
            fall((n - 1) / 2 * Math.min(44, 600 / n) / (mono ? 192 : 85.3), mono ? 1.7 : 3.85, 0.58, 0.15);
            turns[i].v += d * 3; turns[(i + Math.floor(parts / 3)) % parts].v -= d * 1.2;
            sPulse = Math.max(sPulse, 0.8); sCa = Math.max(sCa, 0.008); sBurst = Math.max(sBurst, 0.2);
        } else if (!(none && sRed > 0.3)) { turns[0].v += 0.8; sBurst = Math.max(sBurst, 0.35); }
    }
    Connections {
        target: o.ui
        function onMessageChanged() {
            if (o.ui.message === "" || o.mode !== "stand") return;
            o.touch(); o.sRed = 1.25;
            if (o.calm) return;
            o.sShake = 1.6; o.sCa = 0.08; o.sPulse = 1.2; o.sBurst = 1; o.sStorm = 1;
            for (let i = 0; i < 5; i++) o.fall((Math.random() - 0.5) * 15, -3 - Math.random() * 9, 1.3 + Math.random(), 0.16 + i * 0.12);
            o.turns.forEach((k, i) => { k.v += (i % 2 ? 1 : -1) * (5 + Math.random() * 4); });
        }
        function onUserIndexChanged() { if (!o.calm && o.mode === "stand") { o.touch(); o.turns.forEach((k, i) => o.after(i * 0.05, () => { k.to += Math.PI * 2; k.v += 3; })); o.sPulse = Math.max(o.sPulse, 0.8); } }
    }
    // (Main.qml, when the password was right)
    function leaving() {
        if (calm) return;
        opening = true; mode = "open"; t = 0; later = []; touch();
        sPulse = 1.6; sBurst = 0.4;
        turns.forEach((k, i) => after(i * 0.02, () => { k.to += Math.PI * 2; k.v += 9; }));
        after(0.34, () => { sFlash = 0.16; sCa = 0.05; sBurst = 1.6; fall(0, -1.2, 3, 0); });
    }
    function touch() { lastTouch = clock; still.ask(); }

    // one step on: the springs of the four numbers, what's fading, where the eye is
    function step(dt) {
        clock += dt;
        // (typing already: no waiting for it)
        t += dt * (mode === "stand" && t < 3.6 && (typed > 0 || ui.busy) ? 2.6 : 1);
        for (let i = later.length; i--;) if (later[i].at <= clock) { const f = later.splice(i, 1)[0].f; f(); }
        const open = mode === "open";
        spin += ((ui.busy && !open && sRed < 0.2 ? 1 : 0) - spin) * (1 - Math.exp(-dt * 5));
        sSky = (sSky + dt * (0.0035 + 1.5 * spin)) % (Math.PI * 2); sStorm *= Math.exp(-dt * 0.9);
        // (by itself: a star on the sand now and then, and the numbers turning once for a new minute)
        if (mode === "stand" && t > 4.2 && has("Stars") && clock >= nextStar) {
            const q = Math.random(), z = -7 - q * q * 34;
            fall((Math.random() - 0.5) * (10 - z * 1.1), z, 1.1 + Math.random() * 1.2 - z * 0.035, 0.5); nextStar = clock + 0.9 + Math.random() * 2.4;
        }
        const now = Math.floor(Date.now() / 60000);
        if (now !== minute) { minute = now; if (mode === "stand" && t > 4 && !ui.busy) { turns.forEach((k, i) => after(i * 0.09, () => { k.to += Math.PI * 2; k.v += 5; })); sPulse = 1.2; sBurst = Math.max(sBurst, 0.5); } }
        for (let n = 0; n < parts; n++) {
            const k = turns[n], h = dt / 4;
            if (spin > 0.02) k.v += (n % 2 ? 1 : -1) * 60 * spin * dt * Math.sin(clock * 5 + n * 0.7);
            for (let i = 0; i < 4; i++) { k.v += ((k.to - k.a) * (open ? 150 : 46) - k.v * (open ? 18 : 5.2)) * h; k.a += k.v * h; }
            if (!open && k.to > 6 && Math.abs(k.a - k.to) < 0.002) { k.a -= k.to; k.to = 0; }
        }
        sRed *= Math.exp(-dt * 1.5); sPulse *= Math.exp(-dt * 2.6); sCa *= Math.exp(-dt * 5); sFlash *= Math.exp(-dt * 4.5); sShake *= Math.exp(-dt * 5); sBurst *= Math.exp(-dt * 1.6);
        eyeX += (eyeTX - eyeX) * (1 - Math.exp(-dt * 3)); eyeY += (eyeTY - eyeY) * (1 - Math.exp(-dt * 3));
    }
    function cross(a, b) { return [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]; }
    function dot3(a, b) { return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]; }
    function unit(a) { const l = Math.hypot(a[0], a[1], a[2]); return [a[0] / l, a[1] / l, a[2] / l]; }
    function v3(a) { return Qt.vector3d(a[0], a[1], a[2]); }
    function columns(f) { const m = []; for (let r = 0; r < 4; r++) for (let q = 0; q < 4; q++) m.push(f(q, r)); return Qt.matrix4x4(m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7], m[8], m[9], m[10], m[11], m[12], m[13], m[14], m[15]); }
    // what the shaders are told
    function tell() {
        const asp = width / Math.max(1, height), el = t, open = mode === "open";
        let build = 0, lit = 0, split = 0, through = 0, scan = 0, dz = 0, free = 1;
        if (mode === "wait") through = 1;
        if (mode === "stand") {
            build = clamp((el - 1.75) / 1.75); lit = soft((el - 3.5) / 1.1); scan = clamp((el - 3.45) / 1.1); free = soft((el - 2.2) / 2); dz = (1 - soft((el - 0.4) / 3.8)) * -2.2;
            if (!withTiles) { build = 1; dz = 0; free = 1; if (calm) { lit = 1; scan = 0; } }
        }
        if (open) {
            build = lit = 1; const q = clamp((el - 0.36) / 0.86), k = clamp((el - 0.10) / 1.1);
            split = q * q * (1.6 - 0.6 * q); free = 1 - soft(el / 0.6); dz = k * k * 6.5; through = soft((el - 1.12) / 0.14);
        }
        // (the numbers are wide: on a narrow screen it's seen from further off)
        // (the slab is high: from a little further off, looking up at it)
        const tanf = (mono ? 0.37 * Math.max(1, 0.64 / asp) : 0.36 * Math.max(1, 1.42 / asp)) / Math.min(1.15, Math.max(0.6, ui.sizeK));
        const ex = eyeX * free, ey = eyeY * free, sway = calm ? 0 : Math.sin(clock * 0.19) * 0.55 * free;
        let ro = [ex * 1.5 + sway, 3.45 + ey * 0.55 + (calm ? 0 : Math.sin(clock * 0.13) * 0.10), 16 - Math.abs(ex) * 0.3 - dz], at = mono ? [ex * 0.1, 4.45, -0.5] : [ex * 0.25, 3.05, -4];
        if (mono) ro = [ro[0] * 1.5, ro[1] - 0.45 + ey * 0.4, ro[2] + 1.6];
        v.yaw = (calm ? 0.17 : 0.30 * Math.sin(clock * 0.17 + 0.6)) * free + ex * 0.28 * free; v.scan = scan;
        const cF = unit([at[0] - ro[0], at[1] - ro[1], at[2] - ro[2]]), cR = unit(cross(cF, [0, 1, 0])), cU = cross(cR, cF);
        const off = (cx / Math.max(1, width) * 2 - 1) * (open ? 1 - soft(el / 0.9) : 1);
        // (what its light streams from: the glow under the sky, behind the time)
        const a = [-2 - ro[0], 4.4 - ro[1], -14 - ro[2]], az = Math.max(0.1, dot3(a, cF));
        v.size = Qt.vector2d(width, height); v.tm = calm ? 20 : clock % 4000; v.uT = el; v.asp = asp; v.tanf = tanf; v.off = off;
        v.build = build; v.lit = lit; v.split = split; v.through = through; v.red = clamp(sRed); v.pulse = sPulse; v.burst = sBurst; v.ca = calm ? 0 : sCa; v.flash = calm ? 0 : sFlash;
        v.ro = v3(ro); v.cR = v3(cR); v.cU = v3(cU); v.cF = v3(cF);
        v.sec = calm ? 0.62 : (Date.now() / 1000 % 60) / 60; v.turnS = calm ? 0 : sSky; v.trail = calm ? 0 : clamp(spin);
        v.storm = calm || !has("Stars") ? 0 : (0.74 + 0.4 * sStorm + 0.4 * spin + 0.5 * sBurst) * Math.max(0.25, lit) * (open ? 1 - soft(el / 0.25) : 1);
        v.wind = !has("Wind") ? 0 : calm ? 0.45 : 0.50 + 0.14 * Math.sin(clock * 0.31) + 1.7 * sStorm + 0.55 * sBurst + (open ? 1.4 * soft(el / 0.5) : withTiles ? 1.1 * (1 - soft((el - 1.8) / 2.2)) : 0);
        v.tw = columns((q, r) => q * 4 + r < parts ? turns[q * 4 + r].a : 0);
        const star = i => { const k = rings[i]; if (calm || !k) return [0, 0, 0, 0]; const e = clock - k.t; return e < 3.4 ? [k.x, k.z, e, k.a] : [0, 0, 0, 0]; };
        v.stA = columns((q, r) => star(q)[r]); v.stB = columns((q, r) => star(q + 4)[r]);
        v.at = Qt.vector2d(dot3(a, cR) / (az * tanf * asp) * 0.5 + 0.5 + off * 0.5, dot3(a, cU) / (az * tanf) * 0.5 + 0.5);
        const q = calm ? 0 : sShake * 0.006; v.shake = Qt.vector2d(Math.sin(clock * 71) * q, Math.cos(clock * 83) * q);
        // (the dunes crawl and the night drifts: these two are drawn again only once it could be seen)
        const view = tanf + "," + asp + "," + off;
        if (calm || view !== landView || clock - landAt >= 0.064) { landView = view; landAt = clock; landB.scheduleUpdate(); }
        if (calm || spin > 0.004 || sRed > 0.01 || lit < 1 || open || clock - skyAt >= 0.045) { skyAt = clock; skyT.scheduleUpdate(); }
    }
    QtObject {
        id: v
        property vector2d size: Qt.vector2d(1, 1)
        property vector2d at: Qt.vector2d(0.5, 0.5)
        property vector2d shake: Qt.vector2d(0, 0)
        property vector3d ro
        property vector3d cR
        property vector3d cU
        property vector3d cF
        property matrix4x4 tw
        property matrix4x4 stA
        property matrix4x4 stB
        property real tm: 0
        property real uT: 0
        property real asp: 1.7
        property real tanf: 0.36
        property real off: 0
        property real build: 0
        property real lit: 0
        property real split: 0
        property real through: 1
        property real sec: 0
        property real storm: 0
        property real wind: 0
        property real trail: 0
        property real turnS: 0
        property real yaw: 0
        property real scan: 0
        property real red: 0
        property real pulse: 0
        property real burst: 0
        property real ca: 0
        property real flash: 0
    }

    // ── its frames: every one the screen shows while something happens, 60 a second while it only
    // floats there, 30 once nobody has touched anything for a minute. Too slow: a smaller picture;
    // still far too slow: the picture design instead ──
    property real quality: 1
    property real behind: 0
    property int seen: 0
    // (measured a second or 30 frames at a time. A smaller picture that isn't faster: it was the screen
    // that is slow, or the PC that was busy, not the graphics card. Back to the sharp one, and left at that)
    property int count: 0
    property real sum: 0
    property real was: 0
    property real wasAt: 1
    property bool settled: false
    function pace(dt) {
        if (++seen < 12 && dt < 0.25 || seen < 3) return;      // (the first ones: everything is being made)
        count++; sum += dt;
        if (count < 30 && sum < 1 || count < 3) return;
        const avg = sum / count; count = 0; sum = 0;
        if (avg > 0.35 || avg > 0.12 && quality < 0.4) { console.warn("dunes: too slow here, the picture design instead"); slow = true; return; }
        if (settled) { if (avg > 0.1) settled = false; return; }
        if (was > 0 && avg > was * 0.85) { quality = wasAt; settled = true; was = 0; return; }
        was = 0;
        if (avg > 0.024 && quality > (avg > 0.05 ? 0.35 : 0.55)) { was = avg; wasAt = quality; quality *= 0.75; seen = 6; }
    }
    FrameAnimation {
        running: !o.calm && !o.cant && o.turns.length > 0
        onTriggered: {
            const dt = frameTime; o.behind += dt;
            const idle = o.clock - o.lastTouch, busy = o.mode === "open" || o.mode === "stand" && o.t < 6 || idle < 2.5 || o.sRed > 0.05 || o.ui.busy;
            if (!busy && o.behind < (idle > 60 ? 1 / 30 : 1 / 60) - 0.002) return;
            const d = Math.min(0.05, o.behind); o.behind = 0;
            o.step(d); o.tell();
            if (busy && o.mode !== "open") o.pace(dt);
        }
    }
    // (still: a few steps after something changed, for what has to fade, then nothing at all)
    FrameAnimation {
        id: still
        property real left: 0
        function ask() { if (o.calm) left = 1.6; }
        running: o.calm && !o.cant && left > 0 && o.turns.length > 0
        onTriggered: { const d = Math.min(0.05, frameTime); left -= d; o.sRed *= Math.exp(-d * 1.5); if (left <= 0) o.sRed = 0; o.tell(); }
    }
    onWidthChanged: if (turns.length) { tell(); still.ask(); }
    onHeightChanged: if (turns.length) { tell(); still.ask(); }
    onC1Changed: still.ask()

    Component.onCompleted: {
        const a = []; for (let i = 0; i < parts; i++) a.push({ a: 0, v: 0, to: 0 });
        turns = a; had = typed; tell();
        if (ui.k > 0) begin();
    }
    // (it starts when the login screen comes in: the screen is on, the wallpaper there)
    property bool begun: false
    function begin() { if (begun || turns.length === 0) return; begun = true; if (withTiles) hold.start(); else { stand(); tell(); still.ask(); } }
    Timer { id: hold; interval: o.typed > 0 ? 1 : 900; onTriggered: o.stand() }
    Connections { target: o.ui; function onKChanged() { if (o.ui.k > 0) o.begin(); } }
    property real shown: 0
    NumberAnimation on shown { running: o.begun; to: 1; duration: o.calm || !o.withTiles ? 700 : 500; easing.type: Easing.OutCubic }

    // ── the pictures it's made from, one after the other ──
    // (what they're taken from is hidden by them, not by `visible: false`: in a hidden thing, a piece
    // switched off never comes back on)
    component Shot: ShaderEffectSource { visible: false; hideSource: true; smooth: true }
    component Pass: ShaderEffect { blending: false }
    readonly property real dpr: Screen.devicePixelRatio
    readonly property real k: Math.min(1, Math.sqrt(3.8e6 / Math.max(1, width * height * dpr * dpr))) * quality
    readonly property int pw: Math.max(2, Math.round(width * dpr * k))
    readonly property int ph: Math.max(2, Math.round(height * dpr * k))

    // the wallpaper, as the other designs show it (your look, Shade); a sunset of its own without one
    Item {
        id: desk
        width: o.width; height: o.height
        Canvas {
            id: dusk
            visible: pic.status !== Image.Ready
            anchors.fill: parent
            canvasSize: Qt.size(width, height)
            renderStrategy: Canvas.Immediate
            onVisibleChanged: requestPaint()
            onWidthChanged: requestPaint()
            onPaint: {
                const D = getContext("2d"), w = width, h = height;
                if (!visible || w < 2 || h < 2) return;
                const fill = (g, l) => { l.forEach(p => g.addColorStop(p[0], p[1])); D.fillStyle = g; };
                fill(D.createLinearGradient(0, 0, 0, h * 0.75), [[0, "#070b2a"], [0.24, "#171650"], [0.44, "#3c2080"], [0.60, "#7d2f92"], [0.74, "#c94d8c"], [0.86, "#ee7f86"], [1, "#f7a582"]]);
                D.fillRect(0, 0, w, h);
                fill(D.createRadialGradient(w * 0.63, h * 0.5, 0, w * 0.63, h * 0.5, h * 0.5), [[0, "#ccffd0d8"], [0.16, "#66ff7fb0"], [0.5, "#2e8a4bff"], [1, "#008a4bff"]]);
                D.fillRect(0, 0, w, h);
                for (let i = 0; i < 90; i++) { const a = Math.sin(i * 91.7) * 43758.5, b = Math.sin(i * 37.3) * 24634.6, k = a - Math.floor(a), l = b - Math.floor(b); D.fillStyle = Qt.rgba(0.94, 0.9, 1, 0.25 + 0.6 * l); D.beginPath(); D.arc(k * w, l * l * h * 0.38, h * (0.0008 + 0.0012 * k * l), 0, 7); D.fill(); }
                const R = h * 0.105;
                D.save(); D.beginPath(); D.rect(0, 0, w, h * 0.5);
                for (let i = 0; i < 6; i++) D.rect(0, h * 0.5 + R * (i * 0.17 + 0.018 * i), w, R * (0.15 - i * 0.014));
                D.clip(); fill(D.createLinearGradient(0, h * 0.5 - R, 0, h * 0.5 + R), [[0, "#ffe0d2"], [0.5, "#ff8fb8"], [1, "#a13fb0"]]);
                D.beginPath(); D.arc(w * 0.63, h * 0.5, R, 0, 7); D.fill(); D.restore();
                [["#b4508f", "#7d3a8c", 0.60, 0.05, 1.1], ["#7a3a90", "#4a2a7c", 0.67, 0.07, 1.7], ["#43297c", "#2a1e62", 0.75, 0.08, 2.3], ["#211a58", "#131243", 0.84, 0.07, 2.9], ["#0f0f38", "#06071e", 0.93, 0.05, 4.1]].forEach((q, i) => {
                    fill(D.createLinearGradient(0, h * (q[2] - q[3]), 0, h), [[0, q[0]], [1, q[1]]]); D.beginPath(); D.moveTo(0, h);
                    for (let x = 0; x <= w + 6; x += 6) { const n = x / w * q[4] + i * 1.7; D.lineTo(x, h * (q[2] + q[3] * (Math.sin(n * 3.1) * 0.55 + Math.sin(n * 7.3 + i) * 0.25 - Math.abs(Math.sin(n * 5.1 + i * 2)) * 0.35))); }
                    D.lineTo(w, h); D.fill();
                });
            }
        }
        Image { id: pic; anchors.fill: parent; source: o.ui.bgFile; fillMode: Image.PreserveAspectCrop; asynchronous: true; smooth: true }
        Rectangle { anchors.fill: parent; visible: pic.status === Image.Ready; color: Qt.alpha(o.ui.shadeInk, Math.min(0.9, 0.22 * o.ui.dimK)) }
    }
    Shot { id: deskT; sourceItem: desk; textureSize: Qt.size(Math.min(o.width * o.dpr, 2560), Math.min(o.width * o.dpr, 2560) * o.height / Math.max(1, o.width)) }

    // the numbers, a place each, two by two over each other; then the strip of sand before them, seen from
    // above (the date, and what's typed), written long: it's looked at from low down. Red: cut, green: lit
    Component { id: numbersF; Item {
        id: cut
        width: 768; height: 1728
        readonly property bool twelve: o.ui.cfg("hour12", "false") === "true"
        readonly property bool timed: o.ui.clockSize !== "off"
        readonly property real room: o.ui.clockSize === "small" ? 0.74 : 1
        readonly property string four: (twelve ? String((o.ui.clock.getHours() + 11) % 12 + 1).padStart(2, "0") : Qt.formatTime(o.ui.clock, "hh")) + Qt.formatTime(o.ui.clock, "mm")
        Rectangle { anchors.fill: parent; color: "black" }
        TextMetrics { id: wide; font.family: o.ui.font; font.pixelSize: 400; font.weight: Font.DemiBold; text: "0" }
        Repeater {
            model: cut.timed ? 4 : 0
            // (its own shape stretched to its place, whatever the font)
            Text {
                id: d
                required property int index
                readonly property rect ink: m.tightBoundingRect
                readonly property real sy: 600 * cut.room / Math.max(1, ink.height)
                readonly property real sx: Math.min(sy * 1.06, 336 * cut.room / Math.max(1, wide.tightBoundingRect.width))
                TextMetrics { id: m; font: d.font; text: d.text }
                x: (index % 2) * 384 + 192 - (ink.x + ink.width / 2) * sx
                y: Math.floor(index / 2) * 640 + 620 - (baselineOffset + ink.y + ink.height) * sy
                text: cut.four[index]
                font.family: o.ui.font; font.pixelSize: 400; font.weight: Font.DemiBold
                color: "#ff0000"
                renderType: Text.CurveRendering
                transform: Scale { xScale: d.sx; yScale: d.sy }
            }
        }
        component Line: Text {
            property real mid
            x: 384 - width / 2; y: mid - height / 2
            font.family: o.ui.font; font.pixelSize: 42; font.weight: Font.DemiBold; color: "#ff0000"
            renderType: Text.CurveRendering
            transform: Scale { origin.x: width / 2; origin.y: height / 2; xScale: Math.min(1, 690 / Math.max(1, width)); yScale: 2.5 * xScale }
        }
        readonly property string day: !o.ui.showDate ? "" : o.ui.dateStyle === "long" ? o.ui.clock.toLocaleDateString(Qt.locale(o.ui.cfg("locale", "")), "dddd d MMMM") : o.ui.dateText(o.ui.clock, "dddd d MMMM")
        Line { mid: o.ui.greeting !== "" ? 1350 : 1392; text: [cut.day, cut.timed && cut.twelve ? Qt.formatTime(o.ui.clock, "AP") : ""].filter(t => t !== "").join(" · ") }
        Line { visible: o.ui.greeting !== ""; mid: 1488; text: o.ui.greeting; font.pixelSize: 30; color: "#00a000" }
        // the password: a mark a character (stars, squares, or nothing, as Settings has it)
        Row {
            id: strokes
            readonly property int n: Math.min(16, o.ui.typed)
            readonly property real step: Math.min(44, 600 / Math.max(1, n))
            x: 384 - width / 2; y: 1562
            Repeater {
                model: strokes.n
                Item {
                    width: strokes.step; height: 56
                    Rectangle { visible: o.ui.dotKind === "dots"; anchors.centerIn: parent; width: 20; height: 56; radius: 10; color: "#00ff00" }
                    Rectangle { visible: o.ui.dotKind === "squares"; anchors.centerIn: parent; width: 24; height: 58; radius: 2; color: "#00ff00" }
                    Item { visible: o.ui.dotKind === "stars"; anchors.centerIn: parent; width: 34; height: 34; transform: Scale { origin.y: 17; yScale: 2.4 }
                        Repeater { model: 3; Rectangle { required property int index; anchors.centerIn: parent; width: 8; height: 34; radius: 4; rotation: index * 60; color: "#00ff00" } } }
                }
            }
        }
        Rectangle { visible: strokes.n === 0 && !o.ui.noPass; x: 304; y: 1584; width: 160; height: 12; radius: 6; color: "#006900" }
        Line { visible: strokes.n === 0 && o.ui.noPass; mid: 1590; text: o.ui.cfg("t_enter", "press Enter"); font.pixelSize: 32; color: "#00a000" }
    } }
    // the slab's face, as the Slab has it: the hours over the minutes, the date, what's typed
    Component { id: carvedF; Item {
        id: cut
        width: 768; height: 1728
        readonly property bool twelve: o.ui.cfg("hour12", "false") === "true"
        readonly property real room: o.ui.clockSize === "small" ? 0.74 : 1
        Rectangle { anchors.fill: parent; color: "black" }
        component Digits: Text {
            property real mid
            // (as wide as the slab lets them be, whatever the font)
            readonly property real fit: Math.min(1.3, 620 / Math.max(1, wide.advanceWidth)) * cut.room
            x: 384 - width / 2; y: mid - height / 2
            visible: o.ui.clockSize !== "off"
            font.family: o.ui.font; font.pixelSize: 440; font.weight: Font.Normal
            color: "#ff0000"
            renderType: Text.CurveRendering
            transform: Scale { origin.x: width / 2; origin.y: height / 2; xScale: fit; yScale: fit * 1.16 }
        }
        TextMetrics { id: wide; font.family: o.ui.font; font.pixelSize: 440; font.weight: Font.Normal; text: "00" }
        Digits { mid: 420; text: cut.twelve ? String((o.ui.clock.getHours() + 11) % 12 + 1).padStart(2, "0") : Qt.formatTime(o.ui.clock, "hh") }
        Digits { mid: 900; text: Qt.formatTime(o.ui.clock, "mm") }
        component Word: Text {
            property real mid
            x: 384 - width / 2; y: mid - height / 2
            width: Math.min(implicitWidth, 660); elide: Text.ElideRight
            font.family: o.ui.font; font.pixelSize: 42; color: "#ff0000"
            renderType: Text.CurveRendering
        }
        readonly property bool two: o.ui.dateStyle === "long"
        Word { visible: o.ui.clockSize !== "off" && cut.twelve; mid: 1168; text: Qt.formatTime(o.ui.clock, "AP"); font.weight: Font.Bold; font.letterSpacing: 8; font.pixelSize: 34; color: "#00b400" }
        Word { visible: o.ui.showDate; mid: 1228; text: cut.two ? o.ui.clock.toLocaleDateString(Qt.locale(o.ui.cfg("locale", "")), "dddd") : o.ui.dateText(o.ui.clock, "dddd"); font.pixelSize: 50; font.weight: Font.DemiBold }
        Word { visible: o.ui.showDate && cut.two; mid: 1290; text: o.ui.clock.toLocaleDateString(Qt.locale(o.ui.cfg("locale", "")), "d MMMM") }
        Word { visible: o.ui.greeting !== ""; mid: 1364; text: o.ui.greeting; font.pixelSize: 34; color: "#00a000" }
        // the password: a stroke a character (stars, squares, or nothing, as Settings has it)
        Row {
            id: marks
            readonly property int n: Math.min(16, o.ui.typed)
            readonly property real step: Math.min(44, 600 / Math.max(1, n))
            x: 384 - width / 2; y: 1448
            Repeater {
                model: marks.n
                Item {
                    width: marks.step; height: 76
                    Rectangle { visible: o.ui.dotKind === "dots"; anchors.centerIn: parent; width: 10; height: 76; radius: 5; color: "#00ff00" }
                    Rectangle { visible: o.ui.dotKind === "squares"; anchors.centerIn: parent; width: 22; height: 22; radius: 3; color: "#00ff00" }
                    Repeater { model: o.ui.dotKind === "stars" ? 3 : 0; Rectangle { required property int index; anchors.centerIn: parent; width: 7; height: 32; radius: 3.5; rotation: index * 60; color: "#00ff00" } }
                }
            }
        }
        Rectangle { visible: marks.n === 0 && !o.ui.noPass; x: 304; y: 1484; width: 160; height: 5; radius: 2.5; color: "#006000" }
        Word { visible: marks.n === 0 && o.ui.noPass; mid: 1486; text: o.ui.cfg("t_enter", "press Enter"); font.pixelSize: 34; color: "#00a000" }
    } }
    Item { id: face; width: 768; height: 1728
        Loader { active: !o.mono; sourceComponent: numbersF }
        Loader { active: o.mono; sourceComponent: carvedF }
    }
    Shot { id: cutT; sourceItem: face; textureSize: Qt.size(768, 1728) }
    Shot { id: cutS; sourceItem: face; textureSize: Qt.size(96, 216) }
    Pass { id: softF; width: 96; height: 216; property variant t: cutS; property vector2d d: Qt.vector2d(1 / 96, 1 / 216); fragmentShader: "slab-soft.frag.qsb" }
    Shot { id: softT; sourceItem: softF }
    Pass { id: faceF; width: 768; height: 1728; property variant raw: cutT; property variant soft: softT; fragmentShader: "slab-face.frag.qsb" }
    Shot { id: faceT; sourceItem: faceF; textureSize: Qt.size(768, 1728); mipmap: true }

    Pass { id: skyF; width: 640; height: 256; property real tm: v.tm; property real uLit: v.lit; property real uRed: v.red; property real turnS: v.turnS; property vector3d c1: o.c1; property vector3d c2: o.c2; property vector3d c3: o.c3; fragmentShader: "dunes-sky.frag.qsb" }
    Shot { id: skyT; sourceItem: skyF; live: false; format: ShaderEffectSource.RGBA16F; wrapMode: ShaderEffectSource.RepeatHorizontally }
    // the lie of the land: it hardly changes, so it's drawn now and then (tell); then what the stars did to it, every time
    Pass { id: landF; width: 1664; height: 1152; property real tm: v.tm; property real asp: v.asp; property real tanf: v.tanf; property real off: v.off; property real mono: o.mono ? 1 : 0; fragmentShader: "dunes-land.frag.qsb" }
    Shot { id: landB; sourceItem: landF; live: false; format: ShaderEffectSource.RGBA16F; textureSize: Qt.size(1664, 1152) }
    Pass { id: waveF; width: 1664; height: 1152; property variant base: landB; property matrix4x4 stA: v.stA; property matrix4x4 stB: v.stB; property real asp: v.asp; property real tanf: v.tanf; property real off: v.off; fragmentShader: "dunes-wave.frag.qsb" }
    Shot { id: landT; sourceItem: waveF; format: ShaderEffectSource.RGBA16F; textureSize: Qt.size(1664, 1152) }

    // the grains it crumbles into (only while they fly)
    readonly property bool flying: withTiles && (mode === "wait" || mode === "stand" && t < 4)
    component Grains: ShaderEffect {
        width: o.width; height: o.height
        property variant desk: deskT
        property vector3d ro: v.ro; property vector3d cR: v.cR; property vector3d cU: v.cU; property vector3d cF: v.cF; property vector3d c1: o.c1; property vector3d c2: o.c2
        property vector2d size: v.size; property vector2d grid: Qt.vector2d(120, 68)
        property real uT: v.uT; property real asp: v.asp; property real tanf: v.tanf; property real off: v.off
        property real lay: 0
        // (as many points as a shape can have here: 65 536)
        mesh: GridMesh { resolution: Qt.size(120 * 68 * 4 - 1, 1) }
        vertexShader: "dunes-grain.vert.qsb"; fragmentShader: "dunes-grain.frag.qsb"
    }
    Loader {
        id: fly
        active: o.flying && !o.cant
        sourceComponent: Item {
            readonly property var shot: shotOf
            Item { id: both; width: o.width; height: o.height
                Grains { }
                Grains { lay: 1; visible: v.uT > 0.2 }
                Grains { lay: 2; visible: v.uT > 0.2 }
            }
            Shot { id: shotOf; sourceItem: both; format: ShaderEffectSource.RGBA16F; textureSize: Qt.size(o.pw, o.ph); live: o.mode === "stand" }
        }
    }
    Rectangle { id: none; visible: false; width: 2; height: 2; color: "transparent" }
    Shot { id: noneT; sourceItem: none; live: false }

    Item {
        id: stage
        width: o.width; height: o.height
        ShaderEffect {
            id: stone
            anchors.fill: parent
            blending: false
            property variant sky: skyT; property variant face: faceT; property variant desk: deskT; property variant brick: fly.item ? fly.item.shot : noneT; property variant land: landT
            property real tiles: fly.item && o.mode === "stand" ? 1 : 0
            property matrix4x4 tw: v.tw; property matrix4x4 stA: v.stA; property matrix4x4 stB: v.stB
            property vector3d ro: v.ro; property vector3d cR: v.cR; property vector3d cU: v.cU; property vector3d cF: v.cF
            property vector3d c1: o.c1; property vector3d c2: o.c2; property vector3d c3: o.c3
            property real tm: v.tm; property real asp: v.asp; property real tanf: v.tanf; property real build: v.build; property real lit: v.lit; property real split: v.split
            property real red: v.red; property real pulse: v.pulse; property real through: v.through; property real ry: o.ph; property real off: v.off
            property real sec: v.sec; property real storm: v.storm; property real wind: v.wind; property real trail: v.trail; property real turnS: v.turnS; property real logo: o.has("Logo") ? 1 : 0; property real mono: o.mono ? 1 : 0; property real yaw: v.yaw; property real scan: v.scan
            fragmentShader: "dunes-scene.frag.qsb"
        }
        ShaderEffect {
            anchors.fill: parent
            visible: o.has("Wind") && !o.calm && o.mode !== "wait" && v.lit > 0 && v.split < 0.7
            property matrix4x4 stA: v.stA; property matrix4x4 stB: v.stB
            property vector3d ro: v.ro; property vector3d cR: v.cR; property vector3d cU: v.cU; property vector3d cF: v.cF; property vector3d c1: o.c1; property vector3d c2: o.c2
            property vector2d size: v.size
            property real tm: v.tm; property real asp: v.asp; property real tanf: v.tanf; property real off: v.off; property real lit: v.lit * (1 - o.soft(v.split * 1.4)); property real red: v.red; property real wind: v.wind; property real mono: o.mono ? 1 : 0
            property real count: 900
            mesh: GridMesh { resolution: Qt.size(900 * 4 - 1, 1) }
            vertexShader: "dunes-spray.vert.qsb"; fragmentShader: "dunes-spray.frag.qsb"
        }
    }
    Shot { id: stageT; sourceItem: stage; format: ShaderEffectSource.RGBA16F; textureSize: Qt.size(o.pw, o.ph) }

    // the glow: what shines, smaller and smaller, then added back up
    component Down: Pass {
        property int n: 1
        property variant from
        property variant t: from
        width: Math.max(2, o.pw >> n); height: Math.max(2, o.ph >> n)
        property vector2d d: Qt.vector2d(1 / Math.max(2, o.pw >> (n - 1)), 1 / Math.max(2, o.ph >> (n - 1)))
        fragmentShader: "slab-down.frag.qsb"
    }
    component Up: Pass {
        property int n: 1
        property variant small
        property variant own
        property variant t: small
        property variant under: own
        property real k: 0.62
        width: Math.max(2, o.pw >> n); height: Math.max(2, o.ph >> n)
        property vector2d d: Qt.vector2d(1 / Math.max(2, o.pw >> (n + 1)), 1 / Math.max(2, o.ph >> (n + 1)))
        fragmentShader: "slab-up.frag.qsb"
    }
    component Half: Shot { format: ShaderEffectSource.RGBA16F; textureSize: sourceItem ? Qt.size(sourceItem.width, sourceItem.height) : Qt.size(2, 2) }
    Pass { id: m0; width: Math.max(2, o.pw >> 1); height: Math.max(2, o.ph >> 1); property variant t: stageT; fragmentShader: "slab-bright.frag.qsb" }
    Half { id: m0T; sourceItem: m0 }
    Down { id: m1; n: 2; from: m0T } Half { id: m1T; sourceItem: m1 }
    Down { id: m2; n: 3; from: m1T } Half { id: m2T; sourceItem: m2 }
    Down { id: m3; n: 4; from: m2T } Half { id: m3T; sourceItem: m3 }
    Down { id: m4; n: 5; from: m3T } Half { id: m4T; sourceItem: m4 }
    Down { id: m5; n: 6; from: m4T } Half { id: m5T; sourceItem: m5 }
    Up { id: u4; n: 5; small: m5T; own: m4T } Half { id: u4T; sourceItem: u4 }
    Up { id: u3; n: 4; small: u4T; own: m3T } Half { id: u3T; sourceItem: u3 }
    Up { id: u2; n: 3; small: u3T; own: m2T } Half { id: u2T; sourceItem: u2 }
    Up { id: u1; n: 2; small: u2T; own: m1T } Half { id: u1T; sourceItem: u1 }
    Up { id: u0; n: 1; small: u1T; own: m0T } Half { id: u0T; sourceItem: u0 }
    Pass { id: rays; width: m1.width; height: m1.height; property variant t: m1T; property vector2d at: v.at; property real tm: v.tm; fragmentShader: "slab-ray.frag.qsb" }
    Half { id: raysT; sourceItem: rays }

    Rectangle { anchors.fill: parent; color: "#05040f" }
    ShaderEffect {
        id: look
        anchors.fill: parent
        blending: false
        property variant s: stageT; property variant b: u0T; property variant ry: raysT
        property vector3d c1: o.c1; property vector2d shake: v.shake
        property real tm: o.calm ? 0 : v.tm; property real ca: v.ca; property real flash: v.flash; property real red: v.red; property real dark: Math.max(0, Math.min(0.6, (o.ui.dimK - 1) * 0.5)); property real edges: o.ui.vignetteK
        property real inK: o.shown
        fragmentShader: "dunes-end.frag.qsb"
    }

    HoverHandler { onPointChanged: { o.eyeTX = point.position.x / Math.max(1, o.width) * 2 - 1; o.eyeTY = 1 - point.position.y / Math.max(1, o.height) * 2; o.lastTouch = o.clock; } }
    PointHandler { onActiveChanged: if (active && !o.calm && o.mode === "stand" && o.t > 3) { o.fall((point.position.x / o.width * 2 - 1 - v.off) * 7, 2.2, 1.2, 0.3); o.sPulse = Math.max(o.sPulse, 0.4); o.lastTouch = o.clock; } }

    // ── along the bottom: you and your desktop at the left, the power buttons at the right ──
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
        color: hovered ? Qt.tint(o.pad, Qt.rgba(1, 1, 1, 0.16)) : o.pad
        Behavior on color { ColorAnimation { duration: 150 } }
        scale: bm.pressed ? 0.92 : 1
        Behavior on scale { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
        Ico { anchors.centerIn: parent; name: b.icon; font.pixelSize: 22 * o.u; color: o.ink }
        MouseArea { id: bm; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: b.clicked() }
    }
    Item {
        anchors.fill: parent
        opacity: o.ui.part(0.3, 0.7) * o.ui.awake * (o.opening ? 0 : 1)
        Behavior on opacity { enabled: o.opening; NumberAnimation { duration: 250 } }
        Item {
            id: who
            visible: o.ui.showFace
            x: o.faceX; y: o.faceY; width: 44 * o.u; height: width
        }
        Text {
            id: named
            x: who.visible ? who.x + who.width + 12 * o.u : 40 * o.u
            y: o.height - 60 * o.u - height / 2
            width: Math.min(implicitWidth, 220 * o.u); elide: Text.ElideRight
            text: o.ui.userName
            font.family: o.ui.font; font.pixelSize: 16 * o.u; font.weight: Font.DemiBold
            color: o.ink
            MouseArea { anchors.fill: parent; anchors.margins: -12 * o.u; enabled: o.ui.userCount > 1; cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor; onClicked: { o.ui.nextUser(1); o.ui.typeHere(); } }
        }
        Rectangle {
            id: session
            visible: o.ui.showSession && (o.ui.sessionCount > 1 || o.ui.sessionName !== "")
            x: named.x + named.width + 16 * o.u; y: o.height - 82 * o.u
            width: sessRow.implicitWidth + 28 * o.u; height: 44 * o.u; radius: o.r(12, 44)
            color: sessMouse.containsMouse || o.ui.sessionsOpen ? Qt.tint(o.pad, Qt.rgba(1, 1, 1, 0.16)) : o.pad
            Behavior on color { ColorAnimation { duration: 150 } }
            Row {
                id: sessRow
                anchors.centerIn: parent
                spacing: 8 * o.u
                Ico { visible: o.ui.symReady; name: "desktop_windows"; font.pixelSize: 18 * o.u; color: o.dim; anchors.verticalCenter: parent.verticalCenter }
                Text {
                    visible: o.ui.showSessionName || !o.ui.symReady
                    text: o.ui.sessionName
                    font.family: o.ui.font; font.pixelSize: 14 * o.u
                    color: o.ink
                    anchors.verticalCenter: parent.verticalCenter
                }
                Ico {
                    visible: o.ui.sessionCount > 1 && o.ui.symReady
                    name: "expand_more"; font.pixelSize: 16 * o.u; color: o.dim
                    anchors.verticalCenter: parent.verticalCenter
                    rotation: o.ui.sessionsOpen ? 0 : 180
                    Behavior on rotation { NumberAnimation { duration: 260; easing.type: Easing.OutCubic } }
                }
            }
            MouseArea { id: sessMouse; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: if (o.ui.sessionCount > 1) o.ui.openSessions() }
        }
        Row {
            visible: o.ui.showPower
            x: o.ui.powerX(width, 44 * o.u, 8 * o.u, 40 * o.u); y: o.height - 82 * o.u
            spacing: 8 * o.u
            Text {
                anchors.verticalCenter: parent.verticalCenter
                text: sleepB.hovered ? o.ui.cfg("t_sleep", "Sleep") : restartB.hovered ? o.ui.cfg("t_restart", "Restart") : offB.hovered ? o.ui.cfg("t_off", "Power off") : ""
                font.family: o.ui.font; font.pixelSize: 14 * o.u
                color: o.ink
                rightPadding: 6 * o.u
            }
            Btn { id: sleepB; icon: "bedtime"; visible: o.ui.canSleep; onClicked: o.ui.sleep() }
            Btn { id: restartB; icon: "restart_alt"; visible: o.ui.canRestart; onClicked: o.ui.restart() }
            Btn { id: offB; icon: "power_settings_new"; visible: o.ui.canOff; onClicked: o.ui.powerOff() }
        }
    }
}
