#!/usr/bin/env python3
"""Monolith on DriftWM: its config made, and what Settings changes there.

    drift_conf.py build [--keys monolith|own]   ~/.config/driftwm/config.toml made again
    drift_conf.py read                          JSON: the values Settings shows ({"input.mouse.accel_speed": 0.2, …})
    drift_conf.py set KEY VALUE [KEY VALUE …]   kept (VALUE as JSON, else a string), then build
    drift_conf.py unset KEY [KEY …]             back to yours / DriftWM's own, then build
    drift_conf.py screen NAME FIELD VALUE […]   a screen's mode ("2560x1440@144"), scale, transform or
                                                position ([x, y]) kept, then build ([[outputs]])
    drift_conf.py keys                          the keys mode in use: monolith or own
    drift_conf.py hold                          no shortcuts at all till stdin closes (20 s at most): Settings
                                                is waiting for keys to be pressed
    drift_conf.py keep-edited                   a config.toml changed by hand copied aside (before `off`)

DriftWM reads one file, ~/.config/driftwm/config.toml, with nothing like an include, and reads it
again by itself when it changes. So Monolith keeps everything in ~/.config/driftwm/monolith/:
  my-config.toml   your config, as it was before Monolith (the one to edit: it's never changed)
  settings.json    what Settings set (Displays aside: DriftWM takes those live)
  keys             which keys: "monolith" (Monolith's layout, as on niri) or "own" (DriftWM's)
  keymap.kdl       Monolith's keys in niri's words, as Settings changed them (made the first time
                   a shortcut is changed there; until then niri's, or Monolith's own)
and config.toml is made from them: yours, then Monolith's start line, its wallpaper (DriftWM's own
background off), its keys and Settings' values. Your own keys always win. A config.toml changed by
hand since it was made is kept beside it (monolith/config.toml.edited) before it's made again.
Every answer is JSON: {"ok": true} (with "kept": that copy, when one was just made) or {"ok": false, "error": "..."}; read prints the values.
"""
import copy
import fcntl
import hashlib
import json
import os
import re
import select
import shutil
import signal
import subprocess
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import whole  # noqa: E402

HOME = os.path.expanduser("~")
CONF = os.environ.get("XDG_CONFIG_HOME") or os.path.join(HOME, ".config")
DIR = os.path.join(CONF, "driftwm")
MINE = os.path.join(DIR, "monolith")
CONFIG = os.path.join(DIR, "config.toml")
USER = os.path.join(MINE, "my-config.toml")
SETTINGS = os.path.join(MINE, "settings.json")
KEYS = os.path.join(MINE, "keys")
KEYMAP = os.path.join(MINE, "keymap.kdl")
BUILT = os.path.join(MINE, "built.sha256")
HERE = os.path.dirname(os.path.abspath(__file__))
MODULES = next((d for d in (os.path.join(HOME, ".local", "share", "monolith", "install", "modules"),
                            os.path.normpath(os.path.join(HERE, "..", "..", "..", "install", "modules")),
                            os.path.normpath(os.path.join(HERE, "..", "..", "install", "modules")))
                if os.path.isfile(os.path.join(d, "drift_keys.py"))), None)

# The values Settings may set (dotted, as in the config), each with what DriftWM uses without one
KNOWN = {
    "input.keyboard.layout": "us", "input.keyboard.options": "", "input.keyboard.repeat_rate": 25, "input.keyboard.repeat_delay": 200,
    "input.keyboard.num_lock": True,
    "input.mouse.accel_speed": 0.0, "input.mouse.accel_profile": "flat", "input.mouse.natural_scroll": False,
    "input.trackpad.tap_to_click": True, "input.trackpad.natural_scroll": True, "input.trackpad.disable_while_typing": True,
    "input.trackpad.accel_speed": 0.0, "input.trackpad.accel_profile": "adaptive",
    "cursor.theme": "none", "cursor.size": 0,
    "decorations.border_width": 0, "decorations.corner_radius": 10, "decorations.border_color": "#333333",
    "decorations.border_color_focused": "#333333", "decorations.shadow": True, "decorations.opacity": 1.0, "decorations.opacity_focused": 1.0,
    "snap.gap": 12.0, "snap.outer_gap": 12.0,
    "effects.animation_speed": 0.5,
    # (apps with an opacity of their own: [[pattern, opacity], ...], each a [[window_rules]] (#97))
    "monolith.opacity.apps": [],
    # (App rules: [{p: pattern, at: [x, y], out, how, w, h, follow}, ...], each a [[window_rules]])
    "monolith.apps": [],
}


SCREEN = ("mode", "scale", "transform", "position")


def screen_ok(field, v):
    """a screen value as DriftWM takes it (its own check lets a bad mode through)"""
    if field == "mode":
        return isinstance(v, str) and re.fullmatch(r"preferred|max|[1-9][0-9]*x[1-9][0-9]*(@[1-9][0-9]*)?", v) is not None
    if field == "scale":
        return isinstance(v, (int, float)) and not isinstance(v, bool) and 0.25 <= v <= 8
    if field == "transform":
        return v in ("normal", "90", "180", "270", "flipped", "flipped-90", "flipped-180", "flipped-270")
    if field == "position":
        return isinstance(v, list) and len(v) == 2 and all(isinstance(x, int) and not isinstance(x, bool) for x in v)
    return False


def out(v):
    print(json.dumps(v))


def monolith_cmd():
    m = os.path.join(HOME, ".local", "bin", "monolith")
    return m if os.access(m, os.X_OK) or not shutil.which("monolith") else "monolith"


def keymap():
    """Monolith's niri keymap: DriftWM's own copy, the one Settings changes shortcuts in
    (scripts/keys.py), else niri's (the shortcuts Settings changed on niri are in it)."""
    for f in (KEYMAP, os.path.join(CONF, "niri", "config", "keybinds.kdl"),
              os.path.join(MODULES or "", "..", "niri-keybinds.kdl"),
              os.path.join(MODULES or "", "..", "..", "config", "niri", "config", "keybinds.kdl")):
        if os.path.isfile(f):
            return f
    return None


def load_toml(path):
    import tomllib
    with open(path, "rb") as f:
        return tomllib.load(f)


def load_json(path, default):
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return default


# ── TOML out (the config is made, never edited: tomllib reads, this writes) ──

BARE = re.compile(r"^[A-Za-z0-9_-]+$")


def tkey(k):
    return k if BARE.match(k) else json.dumps(k)


def tval(v):
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, (int, float)):
        if isinstance(v, float) and (v != v or v in (float("inf"), float("-inf"))):
            return "0.0"
        return repr(v)
    if isinstance(v, str):
        return json.dumps(v, ensure_ascii=False)
    if isinstance(v, list):
        return "[" + ", ".join(tval(x) for x in v) + "]"
    if isinstance(v, dict):
        return "{ " + ", ".join("%s = %s" % (tkey(k), tval(x)) for k, x in v.items()) + " }"
    return json.dumps(str(v))


def is_table_list(v):
    return isinstance(v, list) and v and all(isinstance(x, dict) for x in v)


def dump(d, path=()):
    lines = []
    plain = [(k, v) for k, v in d.items() if not isinstance(v, dict) and not is_table_list(v)]
    for k, v in plain:
        lines.append("%s = %s" % (tkey(k), tval(v)))
    for k, v in d.items():
        if isinstance(v, dict):
            sub = path + (k,)
            # (a table with only tables inside gets no header of its own)
            if any(not isinstance(x, dict) and not is_table_list(x) for x in v.values()) or not v:
                lines += ["", "[%s]" % ".".join(tkey(p) for p in sub)]
            lines += dump(v, sub)
    for k, v in d.items():
        if is_table_list(v):
            for item in v:
                lines += ["", "[[%s]]" % ".".join(tkey(p) for p in path + (k,))]
                lines += dump(item, path + (k,))
    return lines


# ── the config made ──

def put(d, dotted, v):
    parts = dotted.split(".")
    for p in parts[:-1]:
        if not isinstance(d.get(p), dict):
            d[p] = {}
        d = d[p]
    d[parts[-1]] = v


def get(d, dotted):
    for p in dotted.split("."):
        if not isinstance(d, dict) or p not in d:
            return None
        d = d[p]
    return d


def other_shell(cmd):
    """Another shell's start-up line (its bar, notifications, wallpaper): Monolith has its own."""
    if MODULES:
        sys.path.insert(0, MODULES)
        try:
            from merge_keys import autostart_off
            return autostart_off(cmd)
        except ImportError:
            pass
    return bool(re.search(r"\b(waybar|swaync|mako|dunst|swaybg|swww|hyprpaper|mpvpaper|qs|quickshell|ags|eww|fuzzel|swayosd-server)\b", cmd)) and "monolith" not in cmd


def desktop_mode():
    """Monolith's Desktop mode on (its settings, next.json)."""
    # (always ~/.config's, whatever XDG_CONFIG_HOME says: the shell reads it there)
    v = load_json(os.path.join(os.path.expanduser("~"), ".config", "monolith", "next.json"), {})
    d = v.get("desktop") if isinstance(v.get("desktop"), dict) else {}
    x = v.get("experimental") if isinstance(v.get("experimental"), dict) else {}
    on = d.get("enabled") is True
    return on and x.get("enabled", on) is True


def no_animations():
    """Settings -> Animations -> No animations (the shell's settings, next.json)."""
    v = load_json(os.path.join(os.path.expanduser("~"), ".config", "monolith", "next.json"), {})
    t = v.get("theme") if isinstance(v.get("theme"), dict) else {}
    return t.get("still") is True


def made(mode):
    user = load_toml(USER) if os.path.isfile(USER) else {}
    c = copy.deepcopy(user)
    m = monolith_cmd()
    # (Monolith starting at login; another shell's start-up lines left out of the made file)
    auto = [a for a in (c.get("autostart") or []) if isinstance(a, str) and not other_shell(a)]
    if not any(re.search(r"(^|/)monolith start\b", a) for a in auto):
        auto.append(m + " start --login")
    c["autostart"] = auto
    env = c.get("env") if isinstance(c.get("env"), dict) else {}
    env.setdefault("QT_QPA_PLATFORMTHEME", "qt6ct")
    # (DriftWM outlines where the other screens' views are on its canvas, a thin white box across
    # the wallpaper; off, unless your config sets it)
    out_t = c.get("output") if isinstance(c.get("output"), dict) else {}
    outline = out_t.get("outline") if isinstance(out_t.get("outline"), dict) else {}
    outline.setdefault("thickness", 0)
    out_t["outline"] = outline
    c["output"] = out_t
    # (DriftWM tells every app to draw its own title bar ("client"): kitty and GTK apps showed a
    # white bar across the top that niri (prefer-no-csd) never has. "minimal": none, DriftWM's own
    # corners and shadow kept. In Monolith's Desktop mode apps keep their own title bars, as on
    # niri; your config's default_mode wins either way)
    deco = c.get("decorations") if isinstance(c.get("decorations"), dict) else {}
    deco.setdefault("default_mode", "client" if desktop_mode() else "minimal")
    c["decorations"] = deco
    # (the "ghost cursor": a faded pointer DriftWM draws on the other screens, where the pointer
    # is on its canvas; off, unless your config sets it)
    cur = c.get("cursor") if isinstance(c.get("cursor"), dict) else {}
    cur.setdefault("inactive_opacity", 0.0)
    c["cursor"] = cur
    # (Monolith draws the wallpaper on the background layer: DriftWM's own would be over it)
    bg = c.get("background") if isinstance(c.get("background"), dict) else {}
    bg["type"] = "none"
    c["background"] = bg
    # the keys: Monolith's over DriftWM's (or only its shell's, "own"); yours over both
    keys = dict(c.get("keybindings") or {})
    km = keymap()
    if MODULES and km:
        sys.path.insert(0, MODULES)
        from drift_keys import translate
        t = translate(km, m, mode, USER if os.path.isfile(USER) else None)
        merged = dict(t["keybindings"])
        merged.update(keys)
        keys = merged
        for k, v in t["env"].items():
            env.setdefault(k, v)
    c["env"] = env
    if keys:
        c["keybindings"] = keys
    # (Monolith's keys: windows moved and resized with Super and the mouse, as on niri and Hyprland:
    # left drag moves, right drag resizes. DriftWM's own are Alt's, kept; yours win)
    if (mode or mode_now()) != "own":
        mouse = c.get("mouse") if isinstance(c.get("mouse"), dict) else {}
        onw = mouse.get("on-window") if isinstance(mouse.get("on-window"), dict) else {}
        onw.setdefault("mod+left", "move-window")
        onw.setdefault("mod+right", "resize-window-snapped")
        mouse["on-window"] = onw
        c["mouse"] = mouse
    # what Settings set
    mine = load_json(SETTINGS, {})
    for k, v in mine.items():
        if k in KNOWN and not k.startswith("monolith."):
            put(c, k, v)
    # (after yours: the last rule that says it counts)
    apps = mine.get("monolith.opacity.apps")
    if isinstance(apps, list) and apps:
        c["window_rules"] = [r for r in (c.get("window_rules") or []) if isinstance(r, dict)] + [
            {"app_id": "/%s/" % p, "opacity": float(k)} for p, k in apps if isinstance(p, str) and isinstance(k, (int, float))]
    rules = []
    for r in mine.get("monolith.apps") if isinstance(mine.get("monolith.apps"), list) else []:
        if not isinstance(r, dict) or not isinstance(r.get("p"), str):
            continue
        e = {"app_id": "/%s/" % r["p"]}
        if isinstance(r.get("at"), list) and len(r["at"]) == 2:
            e["position"] = [int(round(x)) for x in r["at"]]
            if r.get("follow") is False:
                e["focus_on_open"] = False
        if r.get("w") and r.get("h"):
            e["size"] = [int(r["w"]), int(r["h"])]
        if r.get("how") == "full":
            e["fullscreen"] = True
        if r.get("out"):
            e["output"] = str(r["out"])
        if len(e) > 1:
            rules.append(e)
    if rules:
        c["window_rules"] = [r for r in (c.get("window_rules") or []) if isinstance(r, dict)] + rules
    # (over it while No animations is on; what's set is kept in settings.json. The camera goes
    # straight there too, and doesn't coast on after a swipe)
    if no_animations():
        put(c, "effects.animation_speed", 1.0)
        put(c, "navigation.camera_speed", 1.0)
        put(c, "navigation.drift", 0.0)
    # (screens: each one's entry in [[outputs]], yours kept and the fields Settings set over them)
    screens = mine.get("outputs") if isinstance(mine.get("outputs"), dict) else {}
    if screens:
        outs = [o for o in (c.get("outputs") or []) if isinstance(o, dict)]
        for name, fields in screens.items():
            e = next((o for o in outs if o.get("name") == name), None)
            if e is None:
                e = {"name": name}
                outs.append(e)
            e.update({k: v for k, v in fields.items() if k in SCREEN})
        c["outputs"] = outs
    # (a tap of modifiers alone bound to switch layout, "alt+shift", and xkb's own toggle on the
    # same pair: the toggle eats the modifiers, so the tap never fires and DriftWM says so at login.
    # The tap is kept, the toggle on its pair left out)
    TOGGLE = {frozenset(("alt", "shift")): "grp:alt_shift_toggle", frozenset(("ctrl", "shift")): "grp:ctrl_shift_toggle",
              frozenset(("ctrl", "alt")): "grp:ctrl_alt_toggle"}
    taps = set()
    for k, v in (c.get("keybindings") or {}).items():
        if isinstance(k, str) and isinstance(v, str) and v.startswith("switch-layout"):
            pair = frozenset(p.strip().lower().replace("control", "ctrl") for p in k.split("+"))
            if pair in TOGGLE:
                taps.add(TOGGLE[pair])
    kb = (c.get("input") or {}).get("keyboard") if isinstance(c.get("input"), dict) else None
    if taps and isinstance(kb, dict) and isinstance(kb.get("options"), str):
        kb["options"] = ",".join(o for o in kb["options"].split(",") if o.strip() and o.strip() not in taps)
    return c


def text_of(c, mode):
    head = [
        "# Made by Monolith: don't edit this file, it's made again (by Settings, updates and each login).",
        "# Your own config is ~/.config/driftwm/monolith/my-config.toml: edit that one (keys you bind there",
        "# win over Monolith's), then run `monolith driftwm on` or log in again.",
        "# Keys: %s. `monolith driftwm keys own` keeps DriftWM's own keys, `… keys monolith` Monolith's." % (
            "Monolith's, as on niri" if mode == "monolith" else "DriftWM's own, with Monolith's shell keys where they're free"),
        "# Undo all of it: monolith driftwm off",
        # (the shell looks for this line: is the file as its switch is?)
        *(["# No animations (Settings -> Animations) is on"] if no_animations() else []),
        "",
    ]
    return "\n".join(head + dump(c)).rstrip("\n") + "\n"


def check(text):
    """DriftWM's own check of a config (None: fine, or no driftwm to ask)."""
    exe = shutil.which("driftwm")
    if not exe:
        return None
    fd, tmp = tempfile.mkstemp(suffix=".toml", prefix="monolith-drift-")
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            f.write(text)
        r = subprocess.run([exe, "--check-config", "--config", tmp], capture_output=True, text=True, timeout=20)
        if r.returncode != 0:
            msg = re.sub(r"\x1b\[[0-9;]*m", "", (r.stderr or r.stdout).strip())
            return msg.splitlines()[-1] if msg else "driftwm --check-config failed"
    except (OSError, subprocess.SubprocessError):
        return None
    finally:
        os.unlink(tmp)
    return None


def mode_now():
    try:
        m = open(KEYS, encoding="utf-8").read().strip()
    except OSError:
        m = ""
    return m if m in ("monolith", "own") else "monolith"


def seed(mine):
    """Once: what Settings showed on niri (scripts/niri_seed.py), where Monolith keeps your
    borders, cursor, keyboard, mouse, gaps and screens. Only what isn't set here yet, in Settings on
    DriftWM or in your own config. (Screens switched off on niri stay on: DriftWM can't switch one off.)"""
    if mine.get("seeded"):
        return False
    mine["seeded"] = True
    try:
        sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
        import niri_seed
        n = niri_seed.read(os.path.join(CONF, "niri"))
    except Exception:
        return True
    try:
        yours = load_toml(USER) if os.path.isfile(USER) else {}
    except Exception:
        yours = {}
    def put_new(k, v):
        if v is not None and k not in mine and get(yours, k) is None:
            mine[k] = v
    if "gap" in n:
        put_new("snap.gap", float(n["gap"]))
        put_new("snap.outer_gap", float(n["gap"]))
    put_new("decorations.corner_radius", n.get("radius"))
    put_new("decorations.border_width", (n.get("border_width") or 2) if n.get("border_on") else 0)
    put_new("decorations.border_color_focused", (n.get("border_active") or "")[:7] or None)
    put_new("decorations.border_color", (n.get("border_inactive") or "")[:7] or None)
    put_new("cursor.theme", n.get("cursor_theme"))
    put_new("cursor.size", n.get("cursor_size"))
    put_new("input.keyboard.layout", n.get("kb_layout"))
    put_new("input.keyboard.options", n.get("kb_options"))
    put_new("input.keyboard.repeat_delay", n.get("repeat_delay"))
    put_new("input.keyboard.repeat_rate", n.get("repeat_rate"))
    put_new("input.keyboard.num_lock", n.get("numlock"))
    if "mouse_speed" in n:
        put_new("input.mouse.accel_speed", float(n["mouse_speed"]))
    put_new("input.mouse.accel_profile", n.get("mouse_profile"))
    put_new("input.mouse.natural_scroll", n.get("mouse_natural"))
    put_new("input.trackpad.tap_to_click", n.get("touchpad_tap"))
    put_new("input.trackpad.natural_scroll", n.get("touchpad_natural"))
    put_new("input.trackpad.disable_while_typing", n.get("touchpad_dwt"))
    put_new("effects.animation_speed", 0.5 if n.get("animations", True) else 1.0)
    screens = mine.setdefault("outputs", {})
    for name, o in n.get("outputs", {}).items():
        cur = screens.setdefault(name, {})
        # (DriftWM takes whole hertz: "2560x1440@239.970" is 240)
        m = o.get("mode")
        if m and "@" in m:
            size, hz = m.split("@", 1)
            try:
                m = "%s@%d" % (size, round(float(hz)))
            except ValueError:
                m = None
        for f, v in (("mode", m), ("scale", o.get("scale")), ("transform", o.get("transform")), ("position", o.get("position"))):
            if v is not None and screen_ok(f, v):
                cur.setdefault(f, v)
        if not cur:
            del screens[name]
    return True


def made_here(data):
    """A config.toml Monolith made (its first line says so)."""
    return data.startswith(b"# Made by Monolith")


def keep_edited():
    """A config.toml that isn't as Monolith made it (you changed it, or put one of yours back) copied
    to monolith/config.toml.edited, an earlier copy there kept too. Its place, or None when there
    was nothing to keep. A copy that can't be made raises: the file isn't replaced then."""
    if not os.path.isfile(CONFIG):
        return None
    old = open(CONFIG, "rb").read()
    was = open(BUILT).read().strip() if os.path.isfile(BUILT) else ""
    if hashlib.sha256(old).hexdigest() == was or (not was and made_here(old)):
        return None
    if os.path.isfile(USER) and open(USER, "rb").read() == old:
        return None
    to, n = os.path.join(MINE, "config.toml.edited"), 1
    while os.path.exists(to):
        if open(to, "rb").read() == old:
            return None
        n += 1
        to = os.path.join(MINE, "config.toml.edited-%d" % n)
    with open(to + ".new", "wb") as f:
        f.write(old)
    if open(to + ".new", "rb").read() != old:
        raise OSError("%s couldn't be written" % to)
    os.replace(to + ".new", to)
    return to


class one_at_a_time:
    """config.toml written by one of these at a time."""
    def __enter__(self):
        self.f = open(os.path.join(MINE, "lock"), "w")
        fcntl.flock(self.f, fcntl.LOCK_EX)

    def __exit__(self, *_):
        self.f.close()


HELD = "# (no shortcuts for a moment: Settings waits for keys to be pressed)"


def hold():
    """DriftWM's shortcuts out of the way while Settings waits for a shortcut's keys. It gives an app
    that asks for every key (keyboard-shortcuts-inhibit) a yes and keeps them all the same, so the
    keys of a shortcut there is never reached Settings (#143). config.toml without any, and as it was
    again once stdin closes: the keys came, Settings was closed, or the shell is gone."""
    sys.path.insert(0, MODULES or "")
    from drift_keys import DEFAULTS, LATER, norm

    def put(text):
        with open(CONFIG + ".monolith-tmp", "w", encoding="utf-8") as f:
            f.write(text)
        os.replace(CONFIG + ".monolith-tmp", CONFIG)
        with open(BUILT, "w") as f:
            f.write(hashlib.sha256(text.encode()).hexdigest() + "\n")

    def done(*_):
        raise KeyboardInterrupt
    with one_at_a_time():
        was = open(CONFIG, encoding="utf-8").read()
        # (only a file Monolith made, as it made it)
        if not made_here(was.encode()) or HELD in was or hashlib.sha256(was.encode()).hexdigest() != open(BUILT).read().strip():
            return
        c = load_toml(CONFIG)
        mod = c.get("mod_key") if isinstance(c.get("mod_key"), str) else "super"
        keys = {norm(k, mod): k for k in [*DEFAULTS, *LATER, *(c.get("keybindings") or {})]}
        # (modifiers alone have no spelling in common: as they're written)
        keys.update({k: k for k in (c.get("keybindings") or {}) if norm(k, mod) is None})
        c["keybindings"] = {k: "none" for k in keys.values()}
        head = [x for x in was.split("\n\n", 1)[0].split("\n") if x.startswith("#")]
        quiet = "\n".join(head + [HELD, ""] + dump(c)).rstrip("\n") + "\n"
        for s in (signal.SIGTERM, signal.SIGHUP, signal.SIGINT):
            signal.signal(s, done)
        put(quiet)
    try:
        select.select([sys.stdin], [], [], 20)
    except KeyboardInterrupt:
        pass
    for s in (signal.SIGTERM, signal.SIGHUP, signal.SIGINT):
        signal.signal(s, signal.SIG_IGN)
    with one_at_a_time():
        # (made again meanwhile, with the new shortcut in it: that one stays)
        if open(CONFIG, encoding="utf-8").read() == quiet:
            put(was)


def put_config(text, mode):
    """config.toml and the keys mode it was made with, together: both only once the config was
    accepted (the mode was written first, and a refused one came back with the next update)."""
    try:
        with one_at_a_time():
            kept = keep_edited()
            for path, body in ((CONFIG + ".monolith-tmp", text), (KEYS + ".new", mode + "\n")):
                with open(path, "w", encoding="utf-8") as f:
                    f.write(body)
            os.replace(CONFIG + ".monolith-tmp", CONFIG)
            os.replace(KEYS + ".new", KEYS)
            with open(BUILT, "w") as f:
                f.write(hashlib.sha256(text.encode()).hexdigest() + "\n")
    except OSError as e:
        return {"ok": False, "error": str(e)}
    return {"ok": True, "kept": kept} if kept else {"ok": True}


def build(mode=None):
    os.makedirs(MINE, exist_ok=True)
    # (a config.toml of yours and no my-config.toml: it's yours to keep, not a file to replace)
    if not os.path.isfile(USER) and os.path.isfile(CONFIG):
        data = open(CONFIG, "rb").read()
        if not made_here(data):
            with open(USER + ".new", "wb") as f:
                f.write(data)
            os.replace(USER + ".new", USER)
    # (the first time: Settings on niri carried over)
    mine = load_json(SETTINGS, {})
    if seed(mine):
        whole.write(SETTINGS, json.dumps(mine, indent=1))
    mode = mode or mode_now()
    try:
        c = made(mode)
    except Exception as e:  # (a config of yours tomllib can't read: said, nothing written)
        return {"ok": False, "error": "my-config.toml: %s" % e}
    text = text_of(c, mode)
    err = check(text)
    if err:
        return {"ok": False, "error": err}
    return put_config(text, mode)


def parse(v):
    try:
        return json.loads(v)
    except ValueError:
        return v


def main():
    a = sys.argv[1:]
    if not a:
        sys.exit(__doc__)
    cmd = a[0]
    if cmd == "build":
        mode = None
        if "--keys" in a:
            i = a.index("--keys")
            mode = a[i + 1] if i + 1 < len(a) and a[i + 1] in ("monolith", "own") else None
            if mode is None:
                return out({"ok": False, "error": "--keys monolith|own"})
        return out(build(mode))
    if cmd == "keys":
        return print(mode_now())
    if cmd == "hold":
        try:
            return hold()
        except (OSError, ImportError, ValueError) as e:
            return out({"ok": False, "error": str(e)})
    if cmd == "keep-edited":
        keep_edited()
        return out({"ok": True})
    if cmd == "read":
        user = {}
        try:
            user = load_toml(USER) if os.path.isfile(USER) else {}
        except Exception:
            pass
        mine = load_json(SETTINGS, {})
        vals = {}
        for k, d in KNOWN.items():
            v = mine.get(k, get(user, k))
            vals[k] = d if v is None else v
        return out(vals)
    if cmd == "screen":
        mine = load_json(SETTINGS, {})
        before = copy.deepcopy(mine)
        if len(a) < 4 or (len(a) - 1) % 3:
            return out({"ok": False, "error": "screen NAME FIELD VALUE [NAME FIELD VALUE …]"})
        screens = mine.setdefault("outputs", {})
        for name, field, v in zip(a[1::3], a[2::3], a[3::3]):
            if field not in SCREEN:
                return out({"ok": False, "error": "unknown: " + field})
            v = parse(v)
            if not screen_ok(field, v):
                return out({"ok": False, "error": "bad %s for %s: %r" % (field, name, v)})
            screens.setdefault(name, {})[field] = v
        os.makedirs(MINE, exist_ok=True)
        whole.write(SETTINGS, json.dumps(mine, indent=1))
        r = build()
        if not r["ok"]:
            whole.write(SETTINGS, json.dumps(before, indent=1))
        return out(r)
    if cmd in ("set", "unset"):
        mine = load_json(SETTINGS, {})
        if cmd == "set":
            if len(a) < 3 or len(a) % 2 == 0:
                return out({"ok": False, "error": "set KEY VALUE [KEY VALUE …]"})
            for k, v in zip(a[1::2], a[2::2]):
                if k not in KNOWN:
                    return out({"ok": False, "error": "unknown: " + k})
                v = parse(v)
                # (a number where DriftWM wants a float: written as one)
                if isinstance(KNOWN[k], float) and isinstance(v, int) and not isinstance(v, bool):
                    v = float(v)
                if isinstance(KNOWN[k], int) and not isinstance(KNOWN[k], bool) and isinstance(v, float) and not isinstance(KNOWN[k], float):
                    v = int(round(v))
                mine[k] = v
        else:
            for k in a[1:]:
                mine.pop(k, None)
        os.makedirs(MINE, exist_ok=True)
        before = load_json(SETTINGS, {})
        whole.write(SETTINGS, json.dumps(mine, indent=1))
        r = build()
        if not r["ok"]:
            whole.write(SETTINGS, json.dumps(before, indent=1))
        return out(r)
    sys.exit(__doc__)


if __name__ == "__main__":
    with whole.one_at_a_time():
        main()
