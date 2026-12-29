#!/usr/bin/env python3
"""Monolith on Umbriel: its config made, and what Settings changes there.

    umbriel_conf.py build [--keys monolith|own]   ~/.config/umbriel/config.toml made again
    umbriel_conf.py read                          JSON: the values Settings shows ({"layout.gap": 8, …})
    umbriel_conf.py set KEY VALUE [KEY VALUE …]   kept (VALUE as JSON, else a string), then build
    umbriel_conf.py unset KEY [KEY …]             back to yours / Umbriel's own, then build
    umbriel_conf.py screen NAME FIELD VALUE […]   a screen's mode ("2560x1440@143.912"), scale,
                                                  transform, position ([x, y]) or enabled kept, then build
    umbriel_conf.py keys                          the keys mode in use: monolith or own
    umbriel_conf.py keep-edited                   a config.toml changed by hand copied aside (before `off`)

Umbriel reads one file (~/.config/umbriel/config.toml, else the one it comes with) and reads it
again by itself when it changes. A config of yours replaces the packaged one whole, and wins over
anything it includes; so, as on DriftWM, Monolith keeps everything in ~/.config/umbriel/monolith/:
  my-config.toml   your config, as it was before Monolith (the one to edit: it's never changed).
                   Empty (only comments): Umbriel's packaged config stands in for it
  settings.json    what Settings set
  keys             which keys: "monolith" (Monolith's layout, as on niri) or "own" (Umbriel's)
  keymap.kdl       Monolith's keys in niri's words, as Settings changed them (made the first time
                   a shortcut is changed there; until then niri's, or Monolith's own)
and config.toml is made from them: yours, Monolith's start line, its keys and Settings' values.
Your own keys win; a key as Umbriel comes with it, or one starting Noctalia (the shell Umbriel comes
set up for), gives way to Monolith's. Every answer is JSON: {"ok": true} or {"ok": false, "error":
"..."}; read prints the values.
"""
import copy
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import whole  # noqa: E402

HOME = os.path.expanduser("~")
CONF = os.environ.get("XDG_CONFIG_HOME") or os.path.join(HOME, ".config")
DIR = os.path.join(CONF, "umbriel")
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
                if os.path.isfile(os.path.join(d, "umbriel_keys.py"))), None)

# The values Settings may set (dotted, as in Umbriel's config), each with Umbriel's own default
KNOWN = {
    "input.keyboard.layout": "", "input.keyboard.options": "", "input.keyboard.repeat_rate": 25, "input.keyboard.repeat_delay": 600,
    "input.keyboard.numlock_toggle": False,
    "input.mouse.sensitivity": 0.0, "input.mouse.accel_profile": "adaptive", "input.mouse.natural_scroll": False,
    "input.touchpad.tap": True, "input.touchpad.natural_scroll": False, "input.touchpad.disable_while_typing": True,
    "input.touchpad.sensitivity": 0.0, "input.touchpad.accel_profile": "adaptive",
    "input.cursor.theme": "", "input.cursor.size": 24, "input.focus.follows_mouse": "off",
    "appearance.border_width": 2, "appearance.corner_radius": 10, "appearance.shadow.enabled": True,
    "colors.border.focused": "#7aa3ffff", "colors.border.unfocused": "#292933ff",
    "layout.gap": 8, "animation.enabled": True,
    "layout.mode": "scrolling", "input.tiled_edge_resize": False, "appearance.title_bar.mode": "off",
    # (Settings → Animations → Workspace switching: "" leaves Umbriel's own as it is; "slide" its
    # slide on that spring, "fade" a crossfade that many ms long (Monolith's shader), "off" at once)
    "monolith.ws.style": "", "monolith.ws.curve": "spring:1,900", "monolith.ws.ms": 300,
    # (window opacity: two window rules, the focused window and the others)
    "monolith.opacity.focused": 1.0, "monolith.opacity.unfocused": 1.0,
    # (and the apps with an opacity of their own: [[pattern, opacity], ...] (#97))
    "monolith.opacity.apps": [],
    # (App rules: [{p: pattern, ws, out, how, w, h, follow}, ...], each a [[window_rule]])
    "monolith.apps": [],
    # (a tap of Super by itself opens Monolith's launcher: Settings → Menus & launcher. Off unless
    # switched on: on, the launcher opened whenever Super was let go without a key, and keys
    # pressed with Super opened it by mistake (#32))
    "monolith.super_tap": False,
}

# the crossfade between two workspaces (Umbriel's "reveal": both whole screens, mixed)
FADE = os.path.join(MINE, "fade.glsl")
FADE_GLSL = """// Made by Monolith: workspaces fade into each other (Settings → Animations → Workspace switching).
vec4 animation(vec2 uv) {
  return mix(umbriel_sample(uv), umbriel_sample_incoming(uv), umbriel_clamped_progress);
}
"""


# apps that draw their own frame and shadow (made()): left without Umbriel's border and shadow.
# OnlyOffice as an X11 window (its two names over the versions), from its package and from Flatpak
OWN_FRAME = ["^(DesktopEditors|ONLYOFFICE|ONLYOFFICE Desktop Editors|onlyoffice-desktopeditors|org[.]onlyoffice[.]desktopeditors)$"]


def shader():
    """The fade's shader beside the config (Umbriel finds it from the file that names it)."""
    try:
        with open(FADE, encoding="utf-8") as f:
            if f.read() == FADE_GLSL:
                return
    except OSError:
        pass
    os.makedirs(MINE, exist_ok=True)
    with open(FADE, "w", encoding="utf-8") as f:
        f.write(FADE_GLSL)


SCREEN = ("mode", "scale", "transform", "position", "enabled", "workspaces")


def screen_ok(field, v):
    if field == "mode":
        return isinstance(v, str) and re.fullmatch(r"[1-9][0-9]*x[1-9][0-9]*(@[0-9]+(\.[0-9]+)?)?", v) is not None
    if field == "scale":
        return isinstance(v, (int, float)) and not isinstance(v, bool) and 0.25 <= v <= 8
    if field == "transform":
        return v in ("normal", "90", "180", "270", "flipped", "flipped-90", "flipped-180", "flipped-270")
    if field == "position":
        return isinstance(v, list) and len(v) == 2 and all(isinstance(x, int) and not isinstance(x, bool) for x in v)
    if field == "enabled":
        return isinstance(v, bool)
    # (a number of them, kept; or "dynamic": made as they're used, Umbriel's own way)
    if field == "workspaces":
        return v == "dynamic" or (isinstance(v, int) and not isinstance(v, bool) and 1 <= v <= 64)
    return False


def out(v):
    print(json.dumps(v))


def monolith_cmd():
    m = os.path.join(HOME, ".local", "bin", "monolith")
    return m if os.access(m, os.X_OK) or not shutil.which("monolith") else "monolith"


def keymap():
    """Monolith's niri keymap: Umbriel's own copy, the one Settings changes shortcuts in
    (scripts/keys.py), else niri's (the shortcuts Settings changed on niri are in it)."""
    for f in (KEYMAP, os.path.join(CONF, "niri", "config", "keybinds.kdl"),
              os.path.join(MODULES or "", "..", "niri-keybinds.kdl"),
              os.path.join(MODULES or "", "..", "..", "config", "niri", "config", "keybinds.kdl")):
        if os.path.isfile(f):
            return f
    return None


def packaged():
    """The config Umbriel comes with (share/umbriel/config.toml beside its program), or None."""
    exe = shutil.which("umbriel")
    places = []
    if exe:
        places.append(os.path.join(os.path.dirname(os.path.realpath(exe)), "..", "share", "umbriel", "config.toml"))
    for d in (os.environ.get("XDG_CONFIG_DIRS") or "/etc/xdg").split(":"):
        places.append(os.path.join(d, "umbriel", "config.toml"))
    places += ["/usr/local/share/umbriel/config.toml", "/usr/share/umbriel/config.toml"]
    return next((os.path.normpath(p) for p in places if os.path.isfile(p)), None)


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


def has_settings(path):
    """Whether a file says anything (not only comments and blank lines)."""
    try:
        return any(l.strip() and not l.strip().startswith("#") for l in open(path, encoding="utf-8"))
    except OSError:
        return False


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
            if any(not isinstance(x, dict) and not is_table_list(x) for x in v.values()) or not v:
                lines += ["", "[%s]" % ".".join(tkey(p) for p in sub)]
            lines += dump(v, sub)
    for k, v in d.items():
        if is_table_list(v):
            for item in v:
                lines += ["", "[[%s]]" % ".".join(tkey(p) for p in path + (k,))]
                lines += dump(item, path + (k,))
    return lines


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
    """Another shell's start-up line (Noctalia, a bar, notifications, wallpaper): Monolith has its own."""
    if re.search(r"\bnoctalia\b", cmd):
        return True
    if MODULES:
        sys.path.insert(0, MODULES)
        try:
            from merge_keys import autostart_off
            return autostart_off(cmd)
        except ImportError:
            pass
    return bool(re.search(r"\b(waybar|swaync|mako|dunst|swaybg|swww|hyprpaper|mpvpaper|qs|quickshell|ags|eww|fuzzel|swayosd-server)\b", cmd)) and "monolith" not in cmd


def base():
    """What Umbriel would read without Monolith: your config, else the one it comes with; and
    the file it came from (for its keys)."""
    if os.path.isfile(USER) and has_settings(USER):
        return load_toml(USER), USER
    p = packaged()
    return (load_toml(p), p) if p else ({}, None)


def no_animations():
    """Settings -> Animations -> No animations (the shell's settings, next.json)."""
    v = load_json(os.path.join(os.path.expanduser("~"), ".config", "monolith", "next.json"), {})
    t = v.get("theme") if isinstance(v.get("theme"), dict) else {}
    return t.get("still") is True


def made(mode):
    b, src = base()
    c = copy.deepcopy(b)
    m = monolith_cmd()
    gen = c.get("general") if isinstance(c.get("general"), dict) else {}
    # (Monolith starting at login; another shell's start-up lines, Noctalia's too, left out)
    auto = [a for a in (gen.get("autostart") or []) if isinstance(a, str) and not other_shell(a)]
    if not any(re.search(r"(^|/)monolith start\b", a) for a in auto):
        auto.append(m + " start --login")
    gen["autostart"] = auto
    # (Umbriel's key cheatsheet over the screen at every start: Monolith's own is Super+Shift+/,
    # and the welcome tour shows the keys. Yours, when your config says)
    gen.setdefault("show_cheatsheet", False)
    c["general"] = gen
    env = c.get("environment") if isinstance(c.get("environment"), dict) else {}
    env.setdefault("QT_QPA_PLATFORMTHEME", "qt6ct")
    c["environment"] = env
    # the keys: Monolith's over Umbriel's (or only its shell's, "own"); yours over both
    keys = dict(c.get("keybinds") or {}) if isinstance(c.get("keybinds"), dict) else {}
    km = keymap()
    if MODULES and km:
        sys.path.insert(0, MODULES)
        from umbriel_keys import translate, norm, stock, stock_keys
        mod_key = str(gen.get("mod_key", "Super"))
        t = translate(km, m, mode, src)
        gone = {norm(k, mod_key) for k in t["gone"]}
        t = t["keybinds"]
        defaults = stock_keys(mod_key)
        ours = {norm(k, mod_key) for k in t}
        kept = {}
        for k, v in keys.items():
            sig = norm(k, mod_key)
            # (Umbriel's own on a key Monolith uses, or one starting Noctalia: Monolith's goes there)
            if stock(k, v, defaults, mod_key) and (sig in ours | gone or re.match(r"^spawn\s+noctalia\b", str(v.get("action", "") if isinstance(v, dict) else v))):
                continue
            kept[k] = v
        have = {norm(k, mod_key) for k in kept}
        for k, v in t.items():
            if norm(k, mod_key) not in have:
                kept[k] = v
        keys = kept
        # (Super by itself left free unless that's switched on: Monolith's launcher key on it
        # taken out; one of your own there stays)
        if load_json(SETTINGS, {}).get("monolith.super_tap") is not True:
            lone = norm("Mod", mod_key)
            keys = {k: v for k, v in keys.items() if not (norm(k, mod_key) == lone and re.search(r"\bmsg toggle launcher\b", str(v.get("action", "") if isinstance(v, dict) else v)))}
    if keys:
        c["keybinds"] = keys
    # what Settings set
    mine = load_json(SETTINGS, {})
    for k, v in mine.items():
        if k in KNOWN and not k.startswith("monolith."):
            put(c, k, v)
    # (floating windows with no word on title bars: with them, or an app that draws none of its own
    # can only be moved with a key held (#64))
    if get(c, "layout.mode") == "stacking" and get(c, "appearance.title_bar.mode") is None:
        put(c, "appearance.title_bar.mode", "on")
    # ("strip", Monolith's word: a bar as thin as Umbriel makes one, with no title and no buttons,
    # on every window. A window with no bar of its own is moved by it, without the look of one (#64))
    if get(c, "appearance.title_bar.mode") == "strip":
        put(c, "appearance.title_bar.mode", "forced")
        put(c, "appearance.title_bar.height", 16)
        put(c, "appearance.title_bar.buttons", [])
        # (Umbriel has no way to leave the title out, and draws a see-through one black: the title
        # in the bar's own colour, so nothing of it shows)
        for k, own in (("", "#292933FF"), ("_unfocused", "#1A1A1FFF")):
            put(c, "colors.title_bar.text" + k, get(c, "colors.title_bar.background" + k) or own)
    # (workspace switching, as Settings has it)
    ws = mine.get("monolith.ws.style")
    if ws in ("slide", "fade", "off"):
        a = c.get("animation") if isinstance(c.get("animation"), dict) else {}
        w = {"enabled": ws != "off"}
        if ws == "slide":
            curve = mine.get("monolith.ws.curve")
            w.update(style="slide", curve=curve if isinstance(curve, str) and re.fullmatch(r"spring:[0-9.]+,[0-9]+", curve) else "spring:1,900")
        elif ws == "fade":
            ms = mine.get("monolith.ws.ms")
            w.update(style="reveal", effect="monolith_fade", curve="easeout",
                     duration_ms=int(ms) if isinstance(ms, (int, float)) and not isinstance(ms, bool) and 50 <= ms <= 3000 else 300)
            e = c.get("effects") if isinstance(c.get("effects"), dict) else {}
            p = e.get("preset") if isinstance(e.get("preset"), dict) else {}
            p["monolith_fade"] = {"kind": "animation", "shader": "monolith/fade.glsl"}
            e["preset"] = p
            c["effects"] = e
        a["workspaces"] = w
        c["animation"] = a
    # (No animations: every one off, over all of that; what's set is kept in settings.json)
    if no_animations():
        an = c.get("animation") if isinstance(c.get("animation"), dict) else {}
        for part in an.values():
            if isinstance(part, dict) and "enabled" in part:
                part["enabled"] = False
        an["enabled"] = False
        c["animation"] = an
    # (apps that draw their own frame and shadow inside their window: Umbriel's border and shadow
    # went round the whole of it, a blue outline well outside what's seen of the app (#106:
    # OnlyOffice). First among the rules, so one of yours for the same app has the last word)
    c["window_rule"] = [{"match": {"app_id": p}, "border_width": 0, "corner_radius": 0, "shadow": False} for p in OWN_FRAME] \
        + [r for r in (c.get("window_rule") or []) if isinstance(r, dict)]
    # (window opacity: two rules at the end, so they win; Monolith's Settings window stays solid,
    # it's glass of its own)
    f, u = mine.get("monolith.opacity.focused"), mine.get("monolith.opacity.unfocused")
    apps = [(p, float(k)) for p, k in (mine.get("monolith.opacity.apps") or []) if isinstance(p, str) and isinstance(k, (int, float))]
    if (isinstance(f, (int, float)) and f < 1) or (isinstance(u, (int, float)) and u < 1) or apps:
        rules = [r for r in (c.get("window_rule") or []) if isinstance(r, dict)]
        rules.append({"match": {"is_focused": True}, "opacity": float(f if isinstance(f, (int, float)) else 1.0)})
        rules.append({"match": {"is_focused": False}, "opacity": float(u if isinstance(u, (int, float)) else 1.0)})
        rules += [{"match": {"app_id": p}, "opacity": k} for p, k in apps]
        rules.append({"match": {"app_id": "^monolith-settings$"}, "opacity": 1.0})
        c["window_rule"] = rules
    own = []
    for r in mine.get("monolith.apps") if isinstance(mine.get("monolith.apps"), list) else []:
        if not isinstance(r, dict) or not isinstance(r.get("p"), str):
            continue
        # (its dialogs stay with it, at their own size)
        e = {"match": {"app_id": r["p"], "is_dialog": False}}
        if r.get("ws"):
            e["default_workspace"] = int(r["ws"])
        if r.get("out"):
            e["default_output"] = str(r["out"])
        if (r.get("ws") or r.get("out")) and r.get("follow") is not None:
            e["default_focused"] = bool(r["follow"])
        how = r.get("how")
        if how in ("float", "tile"):
            e["default_floating"] = how == "float"
        elif how == "max":
            e["default_maximize"] = True
        elif how == "full":
            e["default_fullscreen"] = True
        if r.get("w") and r.get("h"):
            e["default_floating_size_px"] = {"width": int(r["w"]), "height": int(r["h"])}
        if len(e) > 1:
            own.append(e)
    if own:
        c["window_rule"] = [r for r in (c.get("window_rule") or []) if isinstance(r, dict)] + own
    # (screens: each one's [output."NAME"] table, yours kept and the fields Settings set over them)
    screens = mine.get("outputs") if isinstance(mine.get("outputs"), dict) else {}
    if screens:
        outs = c.get("output") if isinstance(c.get("output"), dict) else {}
        for name, fields in screens.items():
            e = outs.get(name) if isinstance(outs.get(name), dict) else {}
            e.update({k: v for k, v in fields.items() if k in SCREEN})
            outs[name] = e
        c["output"] = outs
    return c


def text_of(c, mode):
    head = [
        "# Made by Monolith: don't edit this file, it's made again (by Settings, updates and each login).",
        "# Your own config is ~/.config/umbriel/monolith/my-config.toml: edit that one (keys you bind there",
        "# win over Monolith's), then run `monolith umbriel on` or log in again.",
        "# Keys: %s. `monolith umbriel keys own` keeps Umbriel's own keys, `… keys monolith` Monolith's." % (
            "Monolith's, as on niri" if mode == "monolith" else "Umbriel's own, with Monolith's shell keys where they're free"),
        "# Undo all of it: monolith umbriel off",
        # (the shell looks for this line: is the file as its switch is?)
        *(["# No animations (Settings -> Animations) is on"] if no_animations() else []),
        "",
    ]
    return "\n".join(head + dump(c)).rstrip("\n") + "\n"


def check(text):
    """Umbriel's own check of a config (None: fine, or no umbriel to ask). The file is checked
    beside the real one: your includes are found from there."""
    exe = shutil.which("umbriel")
    if not exe:
        return None
    os.makedirs(DIR, exist_ok=True)
    tmp = os.path.join(DIR, ".monolith-check.toml")
    try:
        with open(tmp, "w", encoding="utf-8") as f:
            f.write(text)
        ask = lambda *more: subprocess.run([exe, *more], capture_output=True, text=True, timeout=20)
        r = ask("config", "validate", "-c", tmp, "--json")
        # (an Umbriel from before 1.0 doesn't know --json: that was taken for a config it refuses)
        if r.returncode != 0 and "unknown option" in r.stderr + r.stdout and "--json" in r.stderr + r.stdout:
            r = ask("config", "validate", "-c", tmp)
            said = (r.stderr + "\n" + r.stdout).splitlines()
            bad = [l.strip() for l in said if l.strip().startswith("error:")]
            # (its "configuration invalid" also stands under mere warnings)
            if bad or not any(l.strip().startswith("warning:") for l in said):
                return None if r.returncode == 0 else (bad[0][6:].strip().replace(tmp, "config.toml") if bad else "umbriel config validate failed")
            return None
        try:
            v = json.loads(r.stdout)
        except ValueError:
            last = (r.stderr or r.stdout).strip().splitlines()[-1:]
            return None if r.returncode == 0 else (last[0] if last else "umbriel config validate failed")
        errs = [d for d in v.get("diagnostics") or [] if d.get("severity") == "error"]
        if v.get("valid") is False or errs:
            d = (errs or v.get("diagnostics") or [{}])[0]
            return "%s (line %s)" % (d.get("message", "invalid"), d.get("line"))
    except (OSError, subprocess.SubprocessError):
        return None
    finally:
        try:
            os.unlink(tmp)
        except OSError:
            pass
    return None


def mode_file():
    try:
        return open(KEYS, encoding="utf-8").read().strip()
    except OSError:
        return ""


def mode_now():
    m = mode_file()
    return m if m in ("monolith", "own") else "monolith"


# What Settings showed on niri, where Monolith's own settings live (in niri's config): the spec
# niri_conf.py reads, and the Umbriel value it becomes
SEED = {
    "layout|gaps": "layout.gap",
    "window-rule|geometry-corner-radius": "appearance.corner_radius",
    "layout/border|active-color": "colors.border.focused",
    "layout/border|inactive-color": "colors.border.unfocused",
    "cursor|xcursor-theme": "input.cursor.theme",
    "cursor|xcursor-size": "input.cursor.size",
    "input/keyboard/xkb|layout": "input.keyboard.layout",
    "input/keyboard/xkb|options": "input.keyboard.options",
    "input/keyboard|repeat-delay": "input.keyboard.repeat_delay",
    "input/keyboard|repeat-rate": "input.keyboard.repeat_rate",
    "input/mouse|accel-speed": "input.mouse.sensitivity",
    "input/mouse|accel-profile": "input.mouse.accel_profile",
    "input/touchpad|accel-speed": "input.touchpad.sensitivity",
    "input/touchpad|accel-profile": "input.touchpad.accel_profile",
}
SEED_FLAGS = {
    "input/keyboard|numlock": "input.keyboard.numlock_toggle",
    "input/mouse|natural-scroll": "input.mouse.natural_scroll",
    "input/touchpad|tap": "input.touchpad.tap",
    "input/touchpad|natural-scroll": "input.touchpad.natural_scroll",
    "input/touchpad|dwt": "input.touchpad.disable_while_typing",
}


def niri_outputs(ndir):
    """The screens niri's config names (output "DP-1" { … }), in its files."""
    names = []
    for root, _, files in os.walk(ndir):
        for f in files:
            if f.endswith(".kdl"):
                try:
                    t = open(os.path.join(root, f), encoding="utf-8").read()
                except OSError:
                    continue
                for n in re.findall(r'(?m)^\s*output\s+"([^"]+)"\s*\{', t):
                    if n not in names:
                        names.append(n)
    return names


def seed(mine):
    """Settings on niri carried over, once: Monolith's border, cursor, keyboard, mouse, gaps and
    screens are kept in niri's config, and on Umbriel they'd start from Umbriel's own otherwise
    (its blue borders, its cursor, every screen at its preferred mode). A value your Umbriel config
    sets, or one already changed in Settings here, stays."""
    if mine.get("seeded"):
        return False
    mine["seeded"] = True
    ndir = os.path.join(CONF, "niri")
    script = os.path.join(os.path.dirname(os.path.abspath(__file__)), "niri_conf.py")
    if not os.path.isdir(ndir) or not os.path.isfile(script):
        return True
    outs = niri_outputs(ndir)
    specs = list(SEED) + list(SEED_FLAGS) + ["layout/border|off", "layout/border|on", "layout/border|width", "animations|off", "input|focus-follows-mouse"]
    for o in outs:
        specs += ['output "%s"|%s' % (o, f) for f in ("mode", "scale", "transform", "position", "off")]
    try:
        r = subprocess.run(["python3", script, "json", ndir] + specs, capture_output=True, text=True, timeout=20)
        v = json.loads(r.stdout or "{}")
    except (OSError, subprocess.SubprocessError, ValueError):
        return True
    try:
        yours = load_toml(USER) if has_settings(USER) else {}
    except Exception:
        yours = {}
    def put_new(k, val):
        if k not in mine and get(yours, k) is None:
            mine[k] = val
    def text(x):
        return x.strip().strip('"') if isinstance(x, str) else None
    for spec, k in SEED.items():
        t = text(v.get(spec))
        if not t:
            continue
        d = KNOWN[k]
        try:
            val = float(t) if isinstance(d, float) else int(float(t)) if isinstance(d, int) and not isinstance(d, bool) else t
        except ValueError:
            continue
        # (colours only as hex: niri also takes names like "red", Umbriel doesn't)
        if k.startswith("colors."):
            if not re.fullmatch(r"#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?", t):
                continue
            val = t + "ff" if len(t) == 7 else t
        put_new(k, val)
    for spec, k in SEED_FLAGS.items():
        if spec in v:
            put_new(k, v[spec] is not None)
    # (borders: niri's "off" (or no "on") is none; its width otherwise)
    on = v.get("layout/border|on") is not None or (v.get("layout/border|off") is None and v.get("layout/border|width") is not None)
    w = text(v.get("layout/border|width"))
    try:
        width = max(0, int(float(w))) if w else 2
    except ValueError:
        width = 2
    put_new("appearance.border_width", width if on else 0)
    put_new("animation.enabled", v.get("animations|off") is None)
    put_new("input.focus.follows_mouse", "sloppy" if v.get("input|focus-follows-mouse") is not None else "off")
    screens = mine.setdefault("outputs", {})
    for o in outs:
        cur = screens.setdefault(o, {})
        q = lambda f: v.get('output "%s"|%s' % (o, f))
        if q("off") is not None:
            cur.setdefault("enabled", False)
        m = text(q("mode"))
        if m and screen_ok("mode", m):
            cur.setdefault("mode", m)
        sc = text(q("scale"))
        try:
            if sc and screen_ok("scale", float(sc)):
                cur.setdefault("scale", float(sc))
        except ValueError:
            pass
        tr = text(q("transform"))
        if tr and screen_ok("transform", tr):
            cur.setdefault("transform", tr)
        pos = re.findall(r"[xy]=(-?\d+)", text(q("position")) or "")
        if len(pos) == 2:
            cur.setdefault("position", [int(pos[0]), int(pos[1])])
        if not cur:
            del screens[o]
    return True


def seed_workspaces(mine):
    """Each screen's number of workspaces, as Settings → Workspaces has it on niri (none there:
    made as they're used, Umbriel's own way). Once, on its own (added after seed())."""
    if mine.get("seeded_workspaces"):
        return False
    mine["seeded_workspaces"] = True
    script = os.path.join(os.path.dirname(os.path.abspath(__file__)), "workspaces.py")
    screens = mine.setdefault("outputs", {})
    try:
        r = subprocess.run(["python3", script, "read"], capture_output=True, text=True, timeout=20)
        counts = json.loads(r.stdout or "{}")
    except (OSError, subprocess.SubprocessError, ValueError):
        counts = {}
    for o, n in (counts.items() if isinstance(counts, dict) else []):
        if isinstance(n, int) and not isinstance(n, bool) and 1 <= n <= 64:
            screens.setdefault(o, {}).setdefault("workspaces", n)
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


def put_config(text, mode):
    """config.toml and the keys mode it was made with, together: both only once the config was
    accepted (the mode was written first, and a refused one came back with the next update)."""
    try:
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
    before = load_json(SETTINGS, {})
    mine = json.loads(json.dumps(before))
    seeded = seed(mine) | seed_workspaces(mine)
    if seeded:
        save(mine)
    r = make(mode)
    if not r["ok"] and seeded:
        # (something carried over from niri that Umbriel refuses: your settings as they were,
        # marked done so it isn't tried again, and built without it)
        before["seeded"] = before["seeded_workspaces"] = True
        save(before)
        r = make(mode)
    return r


def make(mode=None):
    mode = mode or mode_now()
    try:
        c = made(mode)
    except Exception as e:  # (a config of yours tomllib can't read: said, nothing written)
        return {"ok": False, "error": "my-config.toml: %s" % e}
    text = text_of(c, mode)
    if "monolith_fade" in text:
        shader()
    err = check(text)
    if err:
        return {"ok": False, "error": err}
    # (the same already: not written again, Umbriel reads it anew each time it is)
    if mode == mode_file() and os.path.isfile(CONFIG) and open(CONFIG, "rb").read() == text.encode():
        return {"ok": True}
    return put_config(text, mode)


def parse(v):
    try:
        return json.loads(v)
    except ValueError:
        return v


def save(mine):
    os.makedirs(MINE, exist_ok=True)
    whole.write(SETTINGS, json.dumps(mine, indent=1))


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
    if cmd == "keep-edited":
        keep_edited()
        return out({"ok": True})
    if cmd == "read":
        try:
            b, _ = base()
        except Exception:
            b = {}
        mine = load_json(SETTINGS, {})
        vals = {}
        for k, d in KNOWN.items():
            v = mine.get(k, get(b, k))
            vals[k] = d if v is None else v
        if vals["layout.mode"] == "stacking" and mine.get("appearance.title_bar.mode", get(b, "appearance.title_bar.mode")) is None:
            vals["appearance.title_bar.mode"] = "on"
        vals["outputs"] = mine.get("outputs") if isinstance(mine.get("outputs"), dict) else {}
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
        save(mine)
        r = build()
        if not r["ok"]:
            save(before)
        return out(r)
    if cmd in ("set", "unset"):
        mine = load_json(SETTINGS, {})
        before = copy.deepcopy(mine)
        if cmd == "set":
            if len(a) < 3 or len(a) % 2 == 0:
                return out({"ok": False, "error": "set KEY VALUE [KEY VALUE …]"})
            for k, v in zip(a[1::2], a[2::2]):
                if k not in KNOWN:
                    return out({"ok": False, "error": "unknown: " + k})
                v = parse(v)
                d = KNOWN[k]
                if isinstance(d, float) and isinstance(v, int) and not isinstance(v, bool):
                    v = float(v)
                elif isinstance(d, int) and not isinstance(d, bool) and isinstance(v, float):
                    v = int(round(v))
                elif isinstance(d, str) and not isinstance(v, str):
                    v = str(v)
                mine[k] = v
        else:
            for k in a[1:]:
                mine.pop(k, None)
        save(mine)
        r = build()
        if not r["ok"]:
            save(before)
        return out(r)
    sys.exit(__doc__)


if __name__ == "__main__":
    with whole.one_at_a_time():
        main()
