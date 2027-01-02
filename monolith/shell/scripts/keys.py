#!/usr/bin/env python3
"""Keyboard shortcuts (Settings -> Devices -> Keyboard shortcuts): list them, change a key, remove
one, add one, on niri, Hyprland, mango, DriftWM and Umbriel.

    keys.py list                       JSON: {"compositor", "items": [{key, label, section, title, action}]}
    keys.py change OLD NEW [--replace] OLD/NEW like "Super+Shift+S". A NEW that another shortcut has is
                                       refused; with --replace that one loses it, in the same step
    keys.py remove KEY
    keys.py add KEY ACTION_JSON [--replace]
                                       {"type": "app", "cmd": "firefox"} | {"type": "monolith", "sub": "msg toggle launcher"}
                                       | {"type": "window", "name": "close"} (or a niri action of WINDOW) | {"type": "workspace", "n": 3}
                                       | {"type": "like", "raw": "...", "props": "..."} (what another shortcut does)
    keys.py clear KEY                  its keys taken away, the shortcut kept
    keys.py restore ACT [--replace]    one shortcut's keys as Monolith has them (ACT: a group's "act")
    keys.py window-list                the desktop's own actions Settings offers (WINDOW), with the keys each has
    keys.py old-list                   your shortcuts from before Monolith (the newest kept niri config), each with
                                       "state": new, replace (takes the key from one of Monolith's) or skip
    keys.py old-apply                  puts them into the keymap (a copy of it kept as *.before-old-keys first)
    keys.py old-undo                   the keymap as it was before old-apply
    keys.py reset                      Monolith's own shortcuts put back (yours kept as *.before-reset)
    keys.py reset-undo                 the keymap as it was before reset
    keys.py hypr-apply                 stdin -> stdout: Hyprland's freshly made keybinds with your changes
                                       put back on (the installer runs it after an update)
Every answer is JSON: {"ok": true} or {"ok": false, "error": "..."}.

niri: ~/.config/niri/config/keybinds.kdl is edited in place (it's your config); niri checks it,
and a change it doesn't accept is undone.
Hyprland: Monolith's ~/.config/hypr/monolith/keybinds file is edited, and the change is kept in
~/.config/monolith/keys-hyprland.json, so an update (which writes that file again) keeps it. If
Hyprland reports a new config error after a change, the change is undone.
"""
import contextlib
import glob
import io
import json
import os
import re
import shlex
import shutil
import socket
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import key_actions as ka  # noqa: E402
import whole  # noqa: E402

HOME = os.path.expanduser("~")
CONF = os.environ.get("XDG_CONFIG_HOME") or os.path.join(HOME, ".config")
NIRI_KEYS = os.path.join(CONF, "niri", "config", "keybinds.kdl")
NIRI_MAIN = os.path.join(CONF, "niri", "config.kdl")
OVERRIDES = os.path.join(CONF, "monolith", "keys-hyprland.json")
MONOLITH = os.path.join(HOME, ".local", "bin", "monolith")
HYPR = bool(os.environ.get("HYPRLAND_INSTANCE_SIGNATURE")) or "--hyprland" in sys.argv
# mango: its keys are made from a niri keymap (install/modules/mango_keys.py). Shortcuts changed in
# Settings go into mango's own copy of it (~/.config/mango/monolith/keymap.kdl: made from niri's, or
# Monolith's, the first time), and mango's keybinds.conf is made again from that
MANGO = bool(os.environ.get("MANGO_INSTANCE_SIGNATURE")) and not HYPR
MANGO_DIR = os.path.join(os.path.expanduser("~"), ".config", "mango")     # (all mango reads)
MANGO_MAP = os.path.join(MANGO_DIR, "monolith", "keymap.kdl")
# (the ones that came with this script first, installed or in the repo: the home folder's can be an older
# version's, on NixOS or run from a clone, and don't fit together with it)
_HERE = os.path.dirname(os.path.abspath(__file__))
MODULES = next((d for d in (os.path.normpath(os.path.join(_HERE, "..", "..", "install", "modules")),
                            os.path.normpath(os.path.join(_HERE, "..", "..", "..", "install", "modules")),
                            os.path.join(HOME, ".local", "share", "monolith", "install", "modules"))
                if os.path.isfile(os.path.join(d, "mango_keys.py"))), None)


def own_keymap(path):
    """The keymap a desktop's keys come from (mango's, DriftWM's): its own copy, made the first
    time it's needed from niri's, or Monolith's."""
    if not os.path.exists(path):
        for src in (NIRI_KEYS, os.path.join(MODULES or "", "..", "niri-keybinds.kdl"),
                    os.path.join(MODULES or "", "..", "..", "config", "niri", "config", "keybinds.kdl")):
            if os.path.isfile(src):
                os.makedirs(os.path.dirname(path), exist_ok=True)
                # (monolith by its full path, as the installer has it: see shipped_keymap)
                text = open(src, encoding="utf-8").read().replace('spawn "monolith"', 'spawn "%s"' % MONOLITH)
                whole.write(path, text)
                break
    return path


def mango_keymap():
    return own_keymap(MANGO_MAP)


# DriftWM: the same, its keys made from a niri keymap (install/modules/drift_keys.py), here inside
# its whole config (scripts/drift_conf.py makes config.toml, and DriftWM reads it again by itself).
# Settings changes shortcuts in DriftWM's own copy, ~/.config/driftwm/monolith/keymap.kdl
DRIFT = not HYPR and not MANGO and (bool(os.environ.get("DRIFTWM_SOCKET")) or "--driftwm" in sys.argv or any(
    p.strip().lower() == "driftwm" for p in os.environ.get("XDG_CURRENT_DESKTOP", "").split(":")))
DRIFT_DIR = os.path.join(CONF, "driftwm")
DRIFT_MAP = os.path.join(DRIFT_DIR, "monolith", "keymap.kdl")
# Umbriel: just like DriftWM (install/modules/umbriel_keys.py, scripts/umbriel_conf.py), its own
# copy ~/.config/umbriel/monolith/keymap.kdl
UMB = not HYPR and not MANGO and not DRIFT and (bool(os.environ.get("UMBRIEL_SOCKET")) or "--umbriel" in sys.argv or any(
    p.strip().lower() == "umbriel" for p in os.environ.get("XDG_CURRENT_DESKTOP", "").split(":")))
# Bedrock: its own keymap too, ~/.config/bedrock/keymap.kdl (install/modules/bedrock_keys.py makes
# monolith.toml from it; the shell has it made again after a change). It was niri's file before:
# changing a shortcut on Bedrock changed niri's, or made a niri folder where there's no niri
ROCK = not HYPR and not MANGO and not DRIFT and not UMB and not os.environ.get("NIRI_SOCKET") and (
    bool(os.environ.get("BEDROCK_SOCKET")) or "--bedrock" in sys.argv or any(
        p.strip().lower() == "bedrock" for p in os.environ.get("XDG_CURRENT_DESKTOP", "").split(":")))


# sway: its own keymap too, ~/.config/sway/monolith/keymap.kdl (install/modules/sway_keys.py makes
# keys.conf from it), once Monolith is set up there (`monolith sway on`)
SWAY_DIR = os.path.join(CONF, "sway")
SWAY = not (HYPR or MANGO or DRIFT or UMB or ROCK) and not os.environ.get("NIRI_SOCKET") and (
    bool(os.environ.get("SWAYSOCK")) or "--sway" in sys.argv) and os.path.isfile(os.path.join(SWAY_DIR, "monolith", "keys"))


def rock_keymap(make=False):
    sys.path.insert(0, MODULES or "")
    import bedrock_keys
    return bedrock_keys.keymap(make) or bedrock_keys.OWN


# (the desktop whose whole config Monolith makes, keys and all: its name, folder, script, key module)
TOMLWM = (("DriftWM", DRIFT_DIR, "drift_conf.py", "drift_keys") if DRIFT
          else ("Umbriel", os.path.join(CONF, "umbriel"), "umbriel_conf.py", "umbriel_keys") if UMB else None)


def toml_mode():
    """Whose keys DriftWM (or Umbriel) has: "monolith" or "own"."""
    try:
        return open(os.path.join(TOMLWM[1], "monolith", "keys"), encoding="utf-8").read().strip() or "monolith"
    except OSError:
        return "monolith"


def drift_keys():
    """DriftWM's (or Umbriel's) config made again with the keymap's keys. Its error when it
    couldn't be (the desktop didn't accept it), else None."""
    name, _, script, _ = TOMLWM
    try:
        r = subprocess.run(["python3", os.path.join(os.path.dirname(os.path.abspath(__file__)), script), "build"],
                           capture_output=True, text=True, timeout=30)
        got = json.loads(r.stdout or "{}")
    except (OSError, subprocess.SubprocessError, ValueError):
        return name + "'s config couldn't be made"
    return None if got.get("ok") else (got.get("error") or name + "'s config couldn't be made")


def sway_mode():
    try:
        return open(os.path.join(SWAY_DIR, "monolith", "keys"), encoding="utf-8").read().strip() or "monolith"
    except OSError:
        return "monolith"


def sway_make():
    """sway's keys.conf made again from the keymap, and sway's config read again. None, or what went wrong."""
    sys.path.insert(0, MODULES or "")
    try:
        import sway_conf
        with contextlib.redirect_stdout(io.StringIO()):
            sway_conf.write_keys(SWAY_DIR, MONOLITH, sway_mode(), NIRI_KEYS)
    except (ImportError, OSError) as e:
        return "sway's keys couldn't be made (%s)" % e
    if not os.environ.get("SWAYSOCK"):
        return None
    try:
        r = subprocess.run(["swaymsg", "-t", "command", "reload"], capture_output=True, text=True, timeout=10)
    except (OSError, subprocess.SubprocessError):
        return None
    return None if r.returncode == 0 else "sway didn't accept that (%s)" % ((r.stderr or r.stdout).strip().splitlines() or ["?"])[-1]


def mango_mine():
    """mango's own config files (a key bound there wins over Monolith's)."""
    d = os.path.join(MANGO_DIR, "monolith")
    mine = [os.path.join(r, f) for r, _, fs in os.walk(MANGO_DIR) for f in fs
            if f.endswith(".conf") and not os.path.realpath(r).startswith(os.path.realpath(d)) and r.count(os.sep) - MANGO_DIR.count(os.sep) <= 1]
    return [os.path.join(d, "my-keys.conf")] + sorted(mine)


def in_force(path, mine=True):
    """The keys of a keymap this desktop really gets, as (modifiers, key): each desktop's keys are
    made from the keymap, and what it has no word for (niri's columns on mango, the wheel on sway) or
    you bound yourself is left out. None: every one (niri has the keymap itself; Hyprland's file
    is made already). Settings listed them all, and the ones left out did nothing when pressed."""
    if not (MANGO or TOMLWM or ROCK or SWAY) or not MODULES:
        return None
    sys.path.insert(0, MODULES)
    kept = []
    try:
        if ROCK:
            import bedrock_keys
            bedrock_keys.build(path, MONOLITH, kept)
        elif MANGO:
            import mango_keys as km
            km.translate(path, MONOLITH, mango_mine() if mine else (), kept)
        elif SWAY:
            import sway_keys as km
            km.translate(path, MONOLITH, sway_mode(), os.path.join(SWAY_DIR, "config") if mine else None, kept)
        else:
            km = __import__(TOMLWM[3])
            km.translate(path, MONOLITH, toml_mode(), os.path.join(TOMLWM[1], "monolith", "my-config.toml") if mine else None, kept)
    except (ImportError, OSError, ValueError):
        return None
    return {(tuple(pk[0]), pk[1].lower()) for pk in map(parse_key, kept) if pk}


def can_do(raws):
    """Which of these actions (as the keymap writes them) this desktop has: each tried on a key of
    its own, in a keymap made up for it."""
    raws = list(raws)
    spare = ["+".join(m + ["F%d" % n]) for m in (["Mod", "Ctrl"], ["Mod", "Alt"], ["Mod", "Shift"], ["Mod", "Ctrl", "Alt"], ["Mod", "Ctrl", "Shift"], ["Ctrl", "Alt"], ["Ctrl", "Shift"], ["Alt", "Shift"], ["Ctrl", "Alt", "Shift"], ["Mod", "Alt", "Shift"])
             for n in range(1, 25)]
    done = set()
    for i in range(0, len(raws), len(spare)):
        part = list(zip(spare, raws[i:i + len(spare)]))
        with tempfile.NamedTemporaryFile("w", suffix=".kdl", encoding="utf-8") as f:
            f.write("binds {\n" + "".join("    %s { %s; }\n" % p for p in part) + "}\n")
            f.flush()
            ok = in_force(f.name, mine=False)
        if ok is None:
            return set(raws)
        done |= {r for k, r in part if (tuple(parse_key(k)[0]), parse_key(k)[1].lower()) in ok}
    return done


def drift_config_items(own=None):
    """DriftWM's keys that aren't Monolith's: yours (monolith/my-config.toml, they win over
    Monolith's) and DriftWM's own ones Monolith leaves (its zoom, panning, bookmarks). A key of
    DriftWM's own can still be given to a shortcut here: Monolith's wins over it."""
    name, wdir, _, mod = TOMLWM
    sys.path.insert(0, MODULES or "")
    try:
        km = __import__(mod)
    except ImportError:
        return []
    mine, mod_key = km.user_keys(os.path.join(wdir, "monolith", "my-config.toml"))
    # (Umbriel's own keys that start Noctalia: Monolith's take them over, so not listed as free)
    gone = getattr(km, "REPLACEABLE", None)
    # (a key in your config that is Umbriel's own as it comes, or starts Noctalia: the config is
    # made with Monolith's there (umbriel_conf.made), so it's listed as Umbriel's, not yours)
    stock = getattr(km, "stock", None)
    if stock is not None and hasattr(km, "norm"):
        defaults = km.stock_keys(mod_key) if hasattr(km, "stock_keys") else {km.norm(k, mod_key): (k, v) for k, v in km.DEFAULTS.items()}
        mine = {k: v for k, v in mine.items() if not stock(k, v, defaults, mod_key)}
    # (the desktop's own on a key taken away from Monolith's: off, not free)
    off = set()
    if hasattr(km, "norm"):
        try:
            # (with the desktop's own keys kept nothing of its is off: they were missing from the list)
            off = {km.norm(k, mod_key) for k in km.translate(NIRI_KEYS, MONOLITH, toml_mode(), os.path.join(wdir, "monolith", "my-config.toml"))["gone"]}
        except (OSError, KeyError):
            pass
    items = []
    for group, tag, yours in ((mine, "Your %s config (monolith/my-config.toml)" % name, True), ({v[0]: v[-1] for v in defaults.values()} if stock is not None and hasattr(km, "stock_keys") else km.DEFAULTS, "%s's own" % name, False)):
        if own is not None and yours != own:
            continue
        for trig, act in group.items():
            # (a key written as a table: its action)
            if isinstance(act, dict):
                act = act.get("action", "")
            if not isinstance(act, str) or not act.strip():
                continue
            if not yours and (gone is not None and re.search(gone, act) or off and km.norm(trig, mod_key) in off):
                continue
            parts = [x.strip() for x in trig.split("+") if x.strip()]
            if not parts:
                continue
            # (Umbriel says WheelUp where the keymap says WheelScrollUp)
            parts[-1] = re.sub(r"^wheel(?=(up|down|left|right)$)", "WheelScroll", parts[-1], flags=re.I)
            mods = " ".join(("SUPER" if mod_key.lower() in ("super", "logo") else mod_key.upper()) if x.lower() == "mod" else x.upper() for x in parts[:-1])
            pk = parse_key(conf_key(mods or "NONE", parts[-1], {}))
            if not pk:
                continue
            words = act.split(None, 1)
            title = describe_cmd(words[1]) if words[0] == "spawn" and len(words) > 1 else own_words(act) or act.replace("-", " ").capitalize()
            it = {"key": "+".join(pk[0] + [pk[1]]), "label": label(*pk), "section": tag, "title": title, "action": act}
            it["mine" if yours else "free"] = True
            items.append(it)
    return items


def mango_keys():
    """mango's keybinds.conf made again from the keymap, and mango's config read again. False when
    that couldn't be done."""
    if not MODULES:
        return False
    d = os.path.join(MANGO_DIR, "monolith")
    try:
        made = subprocess.run(["python3", os.path.join(MODULES, "mango_keys.py"), MANGO_MAP, MONOLITH] + mango_mine(),
                              capture_output=True, text=True, timeout=20)
    except (OSError, subprocess.SubprocessError):
        return False
    if made.returncode != 0 or not made.stdout.strip():
        return False
    head = ("# Monolith's keys, the same layout as on niri. Rewritten on every update: keys of your own go\n"
            "# in my-keys.conf (a key you set there wins, and Monolith leaves it out of this file).\n\n")
    path = os.path.join(d, "keybinds.conf")
    with open(path + ".tmp", "w", encoding="utf-8") as f:
        f.write(head + made.stdout)
    os.replace(path + ".tmp", path)
    try:
        s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        s.settimeout(3)
        s.connect(os.environ["MANGO_INSTANCE_SIGNATURE"])
        s.sendall(b"dispatch reload_config\n")
        s.recv(4096)
        s.close()
    except (OSError, KeyError):
        pass
    return True


def niri_keys_file():
    """The file niri's shortcuts are changed in, and whether it's the whole config. Monolith's own
    config has them in config/keybinds.kdl, included from config.kdl. A config of your own (kept at
    install), or one put into a single file for an older niri that can't `include`, has no such
    file, or has one niri never reads: there the shortcuts are the `binds { }` block of config.kdl
    itself. (Before, a change was written to the file niri doesn't read, and with no file at all
    the script ended without an answer: "That didn't work".)"""
    try:
        main = open(NIRI_MAIN, encoding="utf-8").read()
    except OSError:
        return NIRI_KEYS, False
    if os.path.isfile(NIRI_KEYS) and re.search(r'^\s*include\s+"(?:\./)?config/keybinds\.kdl"', main, flags=re.M):
        return NIRI_KEYS, False
    return NIRI_MAIN, True


# (WHOLE: the keys file is the whole niri config, so only the lines inside its binds block count)
WHOLE = False
if MANGO:
    NIRI_KEYS = mango_keymap()
elif TOMLWM:
    NIRI_KEYS = own_keymap(os.path.join(TOMLWM[1], "monolith", "keymap.kdl"))
elif ROCK:
    # (only looked at: Monolith's own as it comes, till something is changed)
    NIRI_KEYS = rock_keymap(make=any(a in ("change", "remove", "clear", "add", "restore", "old-apply", "old-undo", "reset", "reset-undo")
                                      # (the command, wherever the flags are: one put first made it write in the keymap Monolith comes with)
                                      for a in [x for x in sys.argv[1:] if not x.startswith("--")][:1]))
elif SWAY:
    NIRI_KEYS = own_keymap(os.path.join(SWAY_DIR, "monolith", "keymap.kdl"))
elif not HYPR:
    # (no niri config at all (sway, a new user's): Monolith's keymap copied in. Settings listed only
    # Monolith's own keys, no "Close the window")
    if not os.path.exists(NIRI_MAIN) and not os.path.exists(NIRI_KEYS):
        own_keymap(NIRI_KEYS)
    NIRI_KEYS, WHOLE = niri_keys_file()


def bind_rows(lines):
    """The lines that are inside a `binds { }` block (None: every line, the file is only keys)."""
    if not WHOLE:
        return None
    rows, depth = set(), 0
    for i, l in enumerate(lines):
        bare = re.sub(r'"(?:[^"\\]|\\.)*"', '""', l).split("//", 1)[0]
        if not depth:
            if re.match(r"^\s*binds\s*\{", bare):
                depth = bare.count("{") - bare.count("}")
            continue
        depth += bare.count("{") - bare.count("}")
        if depth <= 0:
            depth = 0
            continue
        rows.add(i)
    return rows

MODS = ["Super", "Ctrl", "Alt", "Shift"]
MODIN = {"MOD": "Super", "SUPER": "Super", "WIN": "Super", "LOGO": "Super", "META": "Super", "MOD4": "Super",
         "CTRL": "Ctrl", "CONTROL": "Ctrl", "ALT": "Alt", "MOD1": "Alt", "SHIFT": "Shift"}
# niri's key names -> Hyprland's
HYPR_KEY = {"Slash": "slash", "Comma": "comma", "Period": "period", "Minus": "minus", "Equal": "equal",
            "BracketLeft": "bracketleft", "BracketRight": "bracketright", "Page_Down": "Next", "Page_Up": "Prior",
            "Space": "SPACE", "Tab": "TAB", "WheelScrollDown": "mouse_down", "WheelScrollUp": "mouse_up",
            "WheelScrollLeft": "mouse_left", "WheelScrollRight": "mouse_right", "Semicolon": "semicolon",
            "Apostrophe": "apostrophe", "Grave": "grave", "Backslash": "backslash",
            # (a mouse's other buttons (#85): the middle one, the two at its side)
            "MouseMiddle": "mouse:274", "MouseBack": "mouse:275", "MouseForward": "mouse:276",
            **{"Mouse%d" % n: "mouse:%d" % (271 + n) for n in range(6, 17)}}
NIRI_KEY = {v.lower(): k for k, v in HYPR_KEY.items()}


def out(obj):
    print(json.dumps(obj))
    sys.exit(0)


# ── keys, however they're written ──
def parse_key(text):
    """"Super+Shift+S", "Mod+Shift+S", "SUPER + SHIFT + S" -> (mods in order, key in niri's words)."""
    parts = [p.strip() for p in re.split(r"\s*\+\s*", text.strip()) if p.strip()]
    if not parts:
        return None
    mods = sorted({MODIN[p.upper()] for p in parts[:-1] if p.upper() in MODIN}, key=MODS.index)
    k = parts[-1]
    k = NIRI_KEY.get(k.lower(), k)
    if len(k) == 1:
        k = k.upper()
    return mods, k


def alone_ok(k):
    """A key that can be a shortcut by itself (F-keys, Print, media keys…): the Settings recorder
    has the same rule (prefs.rs alone_ok)."""
    return k.startswith("XF86") or k in ("Print", "Pause", "Scroll_Lock", "Menu", "Help", "Cancel", "MouseBack", "MouseForward") or bool(re.fullmatch(r"(F|Mouse)[0-9]+", k))


def typing_key(pk):
    """A key used for typing with no Super, Ctrl or Alt (Space, Enter, a letter, with Shift at
    most): the desktop would take it from every app. Saved like that from Settings, Enter or Space
    opened the shortcut's app instead of typing (DriftWM)."""
    return not any(m in pk[0] for m in ("Super", "Ctrl", "Alt")) and not alone_ok(pk[1])


ALONE = False
TYPING = "%s is used for typing: add Super, Ctrl or Alt to it"


def refused(pk):
    """Why a key can't be a shortcut, or None: one used for typing alone, or one Linux keeps."""
    # (Chisel's single key: a shortcut only while Chisel is open, clickwin.rs)
    if typing_key(pk) and not ALONE:
        return TYPING % label(*pk)
    if pk[1].startswith("Mouse"):
        if DRIFT:
            return "DriftWM can't have a mouse button as a shortcut"
        # (niri refuses its whole config over a word it doesn't know)
        n = re.fullmatch(r"Mouse(\d+)", pk[1])
        if n and not 6 <= int(n.group(1)) <= (16 if ROCK or HYPR else 8 if MANGO or SWAY else 5):
            return "%s can't have that mouse button as a shortcut" % DESKTOP
        if UMB and not any(m in pk[0] for m in ("Super", "Ctrl", "Alt")):
            return "Umbriel takes a mouse button only with Super, Ctrl or Alt held"
    if {"Ctrl", "Alt"} <= set(pk[0]) and re.fullmatch(r"F([1-9]|1[0-2])", pk[1]):
        return "%s can't be a shortcut: Ctrl + Alt with F1 to F12 switches to a text console" % label(*pk)
    return None


def same(a, b):
    pa, pb = parse_key(a), parse_key(b)
    return bool(pa and pb) and pa[0] == pb[0] and pa[1].lower() == pb[1].lower()


def label(mods, k):
    return " + ".join(mods + [k.replace("_", " ")])


def niri_key(mods, k):
    return "+".join(["Mod" if m == "Super" else m for m in mods] + [k])


def hypr_key(mods, k):
    return " + ".join([m.upper() for m in mods] + [HYPR_KEY.get(k, k)])


# ── what a key does, in words ──
MENU = {"launcher": "Open the launcher", "system": "Control center", "settings": "Settings", "network": "Network",
        "volume": "Sound", "autohide": "Hide or show the bar", "clipboard": "Clipboard", "cheatsheet": "All the keys",
        "music": "Music", "wallpaper": "Wallpapers", "emoji": "Emoji", "switcher": "Window switcher",
        "notifications": "Notifications", "sidebar": "Side panel (notifications, calendar, weather, music)", "calendar": "Calendar", "power": "Power menu", "wellbeing": "Wellbeing", "whiteboard": "Whiteboard", "keyboard": "Virtual keyboard"}
# Monolith's own shortcuts (what `monolith` runs after its name), and the window managers' in
# niri's words: every one there is, in key_actions.py
MONO = [s for s, _, _ in ka.MONO]
MONO_IS = {s: (t, sec) for s, t, sec in ka.MONO}
WINDOW = ka.WINDOW
OWN_IS = {k: t for d in ka.OWN.values() for k, (t, _) in d.items()}
ACTIONS = {"close-window": "Close the window", "center-column": "Centre the window", "switch-preset-column-width": "Next width", "fullscreen-window": "Fullscreen", "maximize-column": "Maximise",
           "toggle-window-floating": "Float or tile the window", "toggle-overview": "Overview", "quit": "Log out",
           "power-off-monitors": "Turn the screens off", "show-hotkey-overlay": "Show the keys",
           "consume-or-expel-window-left": "Pull a window into the column (left)",
           "consume-or-expel-window-right": "Pull a window into the column (right)",
           "consume-window-into-column": "Pull a window into the column", "expand-column-to-available-width": "Fill the free width",
           "center-visible-columns": "Centre the columns", "toggle-column-tabbed-display": "Tabbed column",
           "switch-focus-between-floating-and-tiling": "Between floating and tiled windows",
           "reset-window-height": "Reset the height", "switch-preset-column-width-back": "Previous width",
           "switch-preset-window-height": "Next height", "set-dynamic-cast-window": "Cast the window (OBS)",
           "clear-dynamic-cast-target": "Stop casting (OBS)"}


def describe_cmd(cmd):
    m = re.search(r"monolith\S*\s+(.*)$", cmd)
    if m:
        sub = m.group(1).strip()
        said = MONO_IS.get(sub, (None,))[0]
        if said:
            return said
        n = re.match(r"(timer|capture-in) (\d+)$", sub)
        if n:
            return ("Timer: %s minutes" if n.group(1) == "timer" else "Screenshot in %s seconds") % n.group(2)
        if sub.startswith("profile "):
            return "Profile: " + sub[8:].strip().strip("'\"")
        t = re.match(r"(?:msg\s+toggle|hub)\s+(\S+)", sub)
        if t:
            return MENU.get(t.group(1), t.group(1).capitalize())
        first = sub.split()[0] if sub else ""
        # (Alt+Tab where the desktop has no switcher of its own: Umbriel, sway)
        if sub.split()[:2] == ["msg", "alttab"]:
            return "Switch windows" + (" (backwards)" if sub.split()[2:] == ["back"] else "")
        if first == "clip":
            w = (sub.split() + [""])[1]
            if w in ("mark", "record"):
                return "Mark this moment" if w == "mark" else "Record until pressed again"
            n = "".join(c for c in (sub.split() + [""])[1] if c.isdigit())
            return "Save a clip" if not n else "Save the last minute" if n == "60" else "Save the last %s seconds" % n
        if first == "clips":
            return "Your clips' window"
        if first == "point":
            return "Settings from your desktop"
        if first == "whiteboard":
            return "Whiteboard" + (" over your apps" if "over" in sub.split() else "")
        if first == "overlay":
            w = sub.split()[1:]
            return ("Keys on screen" if "keys" in w else "Performance overlay") + (": count from zero" if "reset" in w else ": move it" if "move" in w else "")
        if first == "keyboard":
            return "Virtual keyboard"
        if first == "clicker":
            w = (sub.split() + [""])[1]
            return {"toggle": "Chisel (autoclicker): start or stop", "start": "Chisel (autoclicker): start", "stop": "Chisel (autoclicker): stop"}.get(w, "Chisel (autoclicker)")
        if sub.split()[:2] == ["desk", "show"]:
            return "Show the desktop (Desktop mode)"
        return {"lock": "Lock the screen", "phone": "Your phone's screen", "restart": "Restart the shell", "appimages": "AppImages", "desk": "Maximise (floating windows too)",
                "brightness": "Brightness " + (sub.split()[1] if len(sub.split()) > 1 else ""),
                "screenshot": "Screenshot" + (" of the whole screen" if "--full" in sub else " of an area") + (", edit it" if "--edit" in sub else ""),
                "zoom": "Zoom " + (sub.split()[1] if len(sub.split()) > 1 else "")}.get(first, "Monolith: " + sub)
    other = next((t for c, t, _ in ka.OTHER if c == cmd.strip()), None) or OWN_IS.get(cmd.strip())
    if other:
        return other
    if re.search(r"wpctl(?=.*SOURCE).*mute", cmd):
        return "Microphone on or off"
    if re.search(r"wpctl.*mute", cmd):
        return "Sound on or off"
    if re.search(r"wpctl.*%\+", cmd):
        return "Volume up"
    if re.search(r"wpctl.*%-", cmd):
        return "Volume down"
    if "brightnessctl" in cmd:
        return "Brightness " + ("up" if "+" in cmd else "down")
    if "playerctl" in cmd:
        return {"play-pause": "Play or pause", "next": "Next track", "previous": "Previous track", "stop": "Stop"}.get(cmd.split()[-1], "Media")
    if "niri msg" in cmd:
        return "Maximise (floating windows too)"
    return "Run " + cmd.split()[0].rsplit("/", 1)[-1]


_OWN_WORDS = {}


def own_words(act):
    """What one of this desktop's own actions is called, as its config writes it ("togglefloating",
    "window-toggle-floating"): the name the same thing has in Settings. None: nothing of Settings'."""
    if not _OWN_WORDS and MODULES:
        sys.path.insert(0, MODULES)
        name = "mango_keys" if MANGO else "sway_keys" if SWAY else TOMLWM[3] if TOMLWM else "bedrock_keys" if ROCK else ""
        try:
            km = __import__(name) if name else None
        except ImportError:
            km = None
        for n in WINDOW if km else []:
            w = shlex.split(n)
            got = km.action(w, MONOLITH) if ROCK else km.action(w[0], w[1:])
            if got and not re.match(r"(spawn|exec)\b", got):
                _OWN_WORDS.setdefault(" ".join(got.split()).lower(), describe_niri(w))
        for k, (t, _) in ka.OWN.get(DESKTOP, {}).items():
            k = re.sub(r"^(mmsg dispatch|swaymsg|umbriel msg|driftwm msg action|bedrock msg) ", "", k)
            _OWN_WORDS.setdefault(k.lower(), t)
    return _OWN_WORDS.get(" ".join(act.split()).lower())


def describe_niri(words):
    name, args = words[0], words[1:]
    if name in ("spawn", "spawn-sh"):
        return describe_cmd(args[0] if name == "spawn-sh" else " ".join(args))
    said = ka.TITLES.get(" ".join(words)) or ka.TITLES.get(name)
    if said:
        return said
    m = re.match(r"^(focus|move)-(column|window)-(left|right|up|down|first|last)$", name)
    if m:
        return ("Focus " if m.group(1) == "focus" else "Move the window ") + m.group(3)
    m = re.match(r"^(focus-monitor|move-column-to-monitor|move-window-to-monitor)-(left|right|up|down)$", name)
    if m:
        return ("Focus the screen " if m.group(1) == "focus-monitor" else "Move the window to the screen ") + m.group(2)
    if name == "focus-workspace":
        return "Workspace " + args[0]
    if name in ("move-column-to-workspace", "move-window-to-workspace"):
        return "Move the window to workspace " + args[0]
    if name in ("focus-workspace-down", "focus-workspace-up"):
        return ("Next" if name.endswith("down") else "Previous") + " workspace"
    if name.startswith("move-column-to-workspace-") or name.startswith("move-window-to-workspace-"):
        return "Move the window to the " + ("next" if name.endswith("down") else "previous") + " workspace"
    if name in ("set-column-width", "set-window-height"):
        return ("Wider" if "+" in (args[0] if args else "") else "Narrower") if name == "set-column-width" else \
            ("Taller" if "+" in (args[0] if args else "") else "Shorter")
    if name in ("move-column-to-first", "move-column-to-last"):
        return "Move the window to the " + name.rsplit("-", 1)[-1]
    return ACTIONS.get(name, name.replace("-", " ").capitalize())


def describe_hypr(dispatch):
    said = next((t for lua, conf, t, _ in ka.HYPR if dispatch.strip() in (lua, conf)), None) or hypr_said().get(dispatch.strip())
    if said:
        return said
    m = re.search(r'exec_cmd\(\s*"((?:[^"\\]|\\.)*)"', dispatch) or re.match(r"^exec,\s*(.*)$", dispatch)
    if m:
        return describe_cmd(m.group(1))
    # Monolith's own Lua for the keys niri has built in (install/modules/hypr_keys.py)
    if "zoom_factor" in dispatch:
        return "Zoom in" if "z *" in dispatch else "Zoom out" if "z /" in dispatch else "Zoom toggle"
    m = re.search(r"monolith_ws_step\(\s*(-?\d+)\s*(,\s*true)?", dispatch)
    if m:
        way = "next" if int(m.group(1)) > 0 else "previous"
        return "Move the window to the %s workspace" % way if m.group(2) else way.capitalize() + " workspace"
    m = re.search(r'\blayout\("([^"]+)"\)|^layoutmsg,\s*(.+?)\s*$', dispatch)
    if m:
        return {"consume_or_expel prev": ACTIONS["consume-or-expel-window-left"], "consume_or_expel next": ACTIONS["consume-or-expel-window-right"],
                "consume": ACTIONS["consume-window-into-column"], "expel": "Push the window out of the column",
                "center": ACTIONS["center-visible-columns"], "colresize +conf": "Next width",
                "colresize -conf": ACTIONS["switch-preset-column-width-back"]}.get(m.group(1) or m.group(2), "Layout: " + (m.group(1) or m.group(2)))
    m = re.search(r'quickshell:monolith-alttab(-back)?(?!-done)\b', dispatch)
    if m:
        return "Switch windows (backwards)" if m.group(1) else "Switch windows"
    if re.search(r"window\.drag\(\)", dispatch):
        return "Drag the window with the mouse"
    if re.search(r"window\.resize\(\)", dispatch):
        return "Resize the window with the mouse"
    for rx, t in ((r"window\.close|killactive", "Close the window"), (r'mode = "fullscreen"|fullscreen,\s*0', "Fullscreen"),
                  (r'mode = "maximized"|fullscreen,\s*1', "Maximise"), (r"window\.float|togglefloating", "Float or tile the window"),
                  (r"group\.toggle|togglegroup", "Tabbed group"), (r"\bexit\b", "Log out"), (r"dpms", "Turn the screens off")):
        if re.search(rx, dispatch):
            return t
    m = re.search(r'window\.move\(\{\s*workspace = "?([^"\s}]+)|movetoworkspace,\s*(\S+)', dispatch)
    if m:
        w = (m.group(1) or m.group(2)).replace("m~", "")
        return {"m+1": "Move the window to the next workspace", "m-1": "Move the window to the previous workspace"}.get(w, "Move the window to workspace " + w)
    m = re.search(r'focus\(\{\s*workspace = "?([^"\s}]+)|workspace,\s*(\S+)', dispatch)
    if m:
        w = (m.group(1) or m.group(2)).replace("m~", "")
        return {"m+1": "Next workspace", "m-1": "Previous workspace"}.get(w, "Workspace " + w)
    m = re.search(r'focus\(\{\s*monitor = "(\w)"|focusmonitor,\s*(\w)', dispatch)
    if m:
        return "Focus the screen " + {"l": "left", "r": "right", "u": "up", "d": "down"}.get(m.group(1) or m.group(2), m.group(1) or m.group(2))
    m = re.search(r'window\.move\(\{\s*monitor = "(\w)"|movewindow,\s*mon:(\w)', dispatch)
    if m:
        d = m.group(1) or m.group(2)
        return "Move the window to the screen " + {"l": "left", "r": "right", "u": "up", "d": "down"}.get(d, d)
    m = re.search(r'focus\(\{\s*direction = "(\w+)"|movefocus,\s*(\w)', dispatch)
    if m:
        d = m.group(1) or m.group(2)
        return "Focus " + {"l": "left", "r": "right", "u": "up", "d": "down"}.get(d, d)
    m = re.search(r'window\.move\(\{\s*direction = "(\w)"|movewindow,\s*(\w)', dispatch)
    if m:
        return "Move the window " + {"l": "left", "r": "right", "u": "up", "d": "down"}.get(m.group(1) or m.group(2), m.group(1) or m.group(2))
    m = re.search(r"resize\(\{\s*x = (-?\d+), y = (-?\d+)|resizeactive,\s*(-?\d+)\s+(-?\d+)", dispatch)
    if m:
        x, y = int(m.group(1) or m.group(3)), int(m.group(2) or m.group(4))
        return ("Wider" if x > 0 else "Narrower") if x else ("Taller" if y > 0 else "Shorter")
    return dispatch


# ── niri ──
# (a comment may stand after it)
NIRI_BIND = re.compile(r"^(\s*)([A-Za-z0-9_+]+)((?:\s+[a-z-]+=(?:\"[^\"]*\"|\S+))*)\s*\{\s*((?:\"(?:[^\"\\]|\\.)*\"|[^\"])*?);?\s*\}\s*(?://.*)?$")
SECTION = re.compile(r"^\s*//\s*──\s*(.+?)\s*─*\s*$")


# A shortcut whose keys were taken away in Settings ("No keys"): its line kept, commented out
# with this mark, so it keeps its place and can be given keys again. Called "off:<n>" (the n-th
# such line in the file) while it has no keys.
OFF = re.compile(r"^(\s*)(?://|--|#)\s*off:\s?(.*)$")


def off_lines(lines):
    """the commented-out shortcuts: [(line index, the line as it was, uncommented)]"""
    found, rows = [], bind_rows(lines)
    for i, line in enumerate(lines):
        if rows is not None and i not in rows:
            continue
        m = OFF.match(line)
        if m:
            found.append((i, m.group(1) + m.group(2)))
    return found


def off_n(key):
    """"off:3" -> 3; None for real keys"""
    m = re.match(r"^off:(\d+)$", key or "")
    return int(m.group(1)) if m else None


def niri_items():
    items, sec, n = [], "", 0
    works = in_force(NIRI_KEYS)
    lines = open(NIRI_KEYS, encoding="utf-8").read().split("\n")
    rows = bind_rows(lines)
    for i, line in enumerate(lines):
        if rows is not None and i not in rows:
            continue
        h = SECTION.match(line)
        if h:
            sec = h.group(1)
            continue
        off = OFF.match(line.rstrip("\n"))
        if off:
            line, key_as = off.group(1) + off.group(2), "off:%d" % n
            n += 1
        elif line.strip().startswith("//"):
            continue
        else:
            key_as = None
        m = NIRI_BIND.match(line.rstrip("\n"))
        if not m:
            continue
        try:
            words = shlex.split(m.group(4))
        except ValueError:
            continue
        pk = parse_key(m.group(2))
        if not pk or not words:
            continue
        # (this desktop has no word for it, or you bound the key yourself: not a shortcut here)
        if works is not None and not key_as and (tuple(pk[0]), pk[1].lower()) not in works:
            continue
        t = re.search(r'hotkey-overlay-title="([^"]*)"', m.group(3))
        items.append({"key": key_as or "+".join(pk[0] + [pk[1]]), "label": "" if key_as else label(*pk), "section": sec or "Other",
                      "title": t.group(1) if t else describe_niri(words), "action": " ".join(words), "off": bool(key_as),
                      "raw": m.group(4), "props": m.group(3).strip()})
    if works is not None and any(i["off"] for i in items):
        can = can_do({i["raw"] for i in items if i["off"]})
        items = [i for i in items if not i["off"] or i["raw"] in can]
    return items


def niri_valid():
    try:
        return subprocess.run(["niri", "validate", "-c", NIRI_MAIN], capture_output=True, timeout=15).returncode == 0
    except (OSError, subprocess.SubprocessError):
        return True


def niri_edit(fn, want=None):
    """Change keybinds.kdl with fn(lines) -> lines or an error; niri checks it, undone if not accepted.
    want: the key that must work afterwards, else it's undone too, and said."""
    old = open(NIRI_KEYS, encoding="utf-8").read()
    res = fn(old.split("\n"))
    if isinstance(res, str):
        out({"ok": False, "error": res})
    if WHOLE and not os.path.exists(NIRI_KEYS + ".before-settings"):
        # (your own config, about to be changed from Settings for the first time: a copy of it as it was)
        try:
            shutil.copyfile(NIRI_KEYS, NIRI_KEYS + ".before-settings")
        except OSError:
            pass
    whole.write(NIRI_KEYS, "\n".join(res))
    works = in_force(NIRI_KEYS) if want else None
    if works is not None and (tuple(parse_key(want)[0]), parse_key(want)[1].lower()) not in works:
        whole.write(NIRI_KEYS, old)
        pk = parse_key(want)
        out({"ok": False, "error": ("%s can't have a shortcut on the scroll wheel" % DESKTOP) if "Wheel" in pk[1]
             else "%s can't do that with %s, so nothing changed" % (DESKTOP, label(*pk))})
    if SWAY:
        err = sway_make()
        if err:
            whole.write(NIRI_KEYS, old)
            sway_make()
            out({"ok": False, "error": err + ", so nothing changed"})
        out({"ok": True})
    if MANGO:
        if not mango_keys():
            whole.write(NIRI_KEYS, old)
            out({"ok": False, "error": "mango's keys couldn't be made from that, so nothing changed"})
        out({"ok": True})
    if TOMLWM:
        err = drift_keys()
        if err:
            whole.write(NIRI_KEYS, old)
            out({"ok": False, "error": TOMLWM[0] + " didn't accept that, so nothing changed (" + err + ")"})
        out({"ok": True})
    if not ROCK and not niri_valid():
        whole.write(NIRI_KEYS, old)
        out({"ok": False, "error": "niri didn't accept that, so nothing changed"})
    out({"ok": True})


DESKTOP = "Hyprland" if HYPR else "mango" if MANGO else TOMLWM[0] if TOMLWM else "Bedrock" if ROCK else "sway" if SWAY else "niri"


def niri_find(lines, key):
    n = off_n(key)
    if n is not None:
        off = off_lines(lines)
        if n >= len(off):
            return None, None
        i, line = off[n]
        return i, NIRI_BIND.match(line)
    rows = bind_rows(lines)
    for i, line in enumerate(lines):
        if line.strip().startswith("//") or (rows is not None and i not in rows):
            continue
        m = NIRI_BIND.match(line)
        if m and same(m.group(2), key):
            return i, m
    return None, None


def turn_off(lines, key):
    """A shortcut's keys taken away, the shortcut kept ("No keys" in Settings, given keys again
    later): its line commented out with the off: mark. Whether it was there. (A shortcut whose keys
    went to another, with Replace, was deleted: what it did was lost from the list)"""
    i, _ = niri_find(lines, key)
    if i is None:
        return False
    ind = re.match(r"^\s*", lines[i]).group(0)
    lines[i] = ind + "// off: " + lines[i][len(ind):]
    return True


def app_cmd(cmd):
    """A command typed in: "monolith …" by the command's full path, as Monolith's own keys have
    it (a desktop started from a login manager often has no ~/.local/bin on its PATH, and the key
    did nothing)."""
    m = re.match(r"^\s*monolith(\s|$)", cmd)
    if m and os.access(MONOLITH, os.X_OK):
        return MONOLITH + cmd[m.end() - len(m.group(1)):]
    return cmd


def niri_action(action):
    t = action.get("type")
    if t == "app":
        return 'spawn-sh "%s"' % app_cmd(action["cmd"]).replace("\\", "\\\\").replace('"', '\\"')
    if t == "monolith":
        return "spawn " + " ".join('"%s"' % w for w in [MONOLITH] + action["sub"].split())
    if t == "workspace":
        return "focus-workspace %d" % int(action["n"])
    if t == "like":
        return action["raw"].strip().rstrip(";") or None
    name = action.get("name")
    if name in WINDOW:
        return name
    return {"close": "close-window", "fullscreen": "fullscreen-window", "maximize": "maximize-column",
            "float": "toggle-window-floating", "overview": "toggle-overview"}.get(name, None)


_HYPR_SAID = {}


def hypr_said():
    """What Hyprland runs for each of niri's actions → what it's called."""
    if not _HYPR_SAID:
        for n in WINDOW:
            w = shlex.split(n)
            for d in (hypr_niri(w) or ()) if w[0] not in ("toggle-overview", "show-hotkey-overlay") else ():
                _HYPR_SAID.setdefault(d, describe_niri(w))
    return _HYPR_SAID


def hypr_niri(words):
    """(Lua, classic) for one of niri's actions on Hyprland, or None (install/modules/hypr_keys.py)."""
    sys.path.insert(0, MODULES or "")
    try:
        import hypr_keys
    except ImportError:
        return None
    hypr_keys.MONOLITH = MONOLITH
    return hypr_keys.action(words[0], words[1:])


# Bedrock's own actions niri has no word for
ROCK_OWN = ka.OWN["Bedrock"]


# ── Hyprland ──
def hypr_paths():
    import hypr_files as hf
    return hf.path("keybinds"), hf.path("my-keys"), hf.kind() == "lua"


HYPR_LUA = re.compile(r'^(\s*)hl\.bind\("([^"]+)",\s*(.*)\)\s*$')
HYPR_CONF = re.compile(r"^(\s*)(bind[a-z]*)\s*=\s*([^,]*),\s*([^,]+),\s*(.*)$")


def hypr_line_key(line, lua):
    if lua:
        m = HYPR_LUA.match(line)
        return (m.group(2), m.group(3)) if m else None
    m = HYPR_CONF.match(line)
    # ("SUPER CTRL, H": every modifier. They were read as one word, and Super + Ctrl + H as H alone:
    # a change to it went to the wrong line)
    return (conf_key(m.group(3), m.group(4), {}), m.group(5)) if m else None


def hypr_items():
    path, mine, lua = hypr_paths()
    items, sec = [], ""
    c = "--" if lua else "#"
    for src, tag in ((path, None), (mine, "Your own (my-keys)")):
        try:
            lines = open(src, encoding="utf-8").read().split("\n")
        except OSError:
            continue
        n = 0
        for line in lines:
            h = re.match(r"^\s*" + re.escape(c) + r"\s*──\s*(.+?)\s*─*\s*$", line)
            if h:
                sec = h.group(1)
                continue
            off = OFF.match(line) if not tag else None
            if off:
                line, key_as = off.group(1) + off.group(2), "off:%d" % n
                n += 1
            elif line.strip().startswith(c):
                continue
            else:
                key_as = None
            got = hypr_line_key(line, lua)
            if not got:
                continue
            # (letting go of Alt ends Alt+Tab: the switcher's own wiring, not a shortcut to change)
            if "monolith-alttab-done" in got[1]:
                continue
            pk = parse_key(got[0])
            if not pk:
                continue
            items.append({"key": key_as or "+".join(pk[0] + [pk[1]]), "label": "" if key_as else label(*pk), "section": tag or sec or "Other",
                          "title": describe_hypr(got[1]), "action": got[1], "mine": bool(tag), "off": bool(key_as),
                          "raw": got[1], "props": "" if lua else HYPR_CONF.match(line).group(2)})
    return items


HEAD = " ── Added in Settings " + "─" * 41


def load_over():
    try:
        o = json.load(open(OVERRIDES, encoding="utf-8"))
        return o if isinstance(o.get("ops"), list) else {"ops": []}
    except (OSError, ValueError, AttributeError):
        return {"ops": []}


def save_over(o):
    os.makedirs(os.path.dirname(OVERRIDES), exist_ok=True)
    whole.write(OVERRIDES, json.dumps(o, indent=1))


def apply_ops(text, lua, ops):
    """Your changes, in the order you made them, on a keybinds file."""
    lines = text.split("\n")
    c = "--" if lua else "#"
    for op in ops:
        # (a key you gave to something, that an update has given to one of Monolith's since: yours.
        # Both were there, and one press did the two)
        n = off_n(op.get("key"))
        # (which one that is, before the key's other shortcut is turned off: that adds one to the list
        # above it, and the one before it got the key)
        off = off_lines(lines) if n is not None else []
        to = op.get("key") if op.get("op") == "add" else op.get("to") if op.get("op") == "move" else None
        if to and not same(to, op.get("key", "") if op["op"] == "move" else ""):
            for i, line in enumerate(lines):
                got = hypr_line_key(line, lua) if not line.strip().startswith(c) else None
                if got and same(got[0], to):
                    ind = re.match(r"^\s*", line).group(0)
                    lines[i] = ind + c + " off: " + line[len(ind):]
        if op.get("op") == "add":
            if not op.get("lua" if lua else "conf"):
                continue
            # (after the last line, not after the empty one a file ends with: every added key
            # used to get a blank line above it)
            while lines and not lines[-1].strip():
                lines.pop()
            if c + HEAD not in lines:
                lines += ["", c + HEAD]
            lines.append(op["lua"] if lua else op["conf"])
            continue
        if n is not None:
            # (one with no keys: given keys again, or taken away for good)
            if n < len(off):
                i, line = off[n]
                if op["op"] == "remove":
                    del lines[i]
                elif op["op"] == "move":
                    lines[i] = apply_ops(line, lua, [{"op": "move", "key": hypr_line_key(line, lua)[0], "to": op["to"]}])
            continue
        for i, line in enumerate(lines):
            got = hypr_line_key(line, lua) if not line.strip().startswith(c) else None
            if not got or not same(got[0], op.get("key", "")):
                continue
            if op["op"] == "remove":
                del lines[i]
            elif op["op"] == "off":
                ind = re.match(r"^\s*", line).group(0)
                lines[i] = ind + c + " off: " + line[len(ind):]
            elif op["op"] == "move":
                pk = parse_key(op["to"])
                if lua:
                    lines[i] = line.replace('"%s"' % got[0], '"%s"' % hypr_key(*pk), 1)
                else:
                    m = HYPR_CONF.match(line)
                    lines[i] = "%s%s = %s, %s, %s" % (m.group(1), m.group(2), " ".join(x.upper() for x in pk[0]), HYPR_KEY.get(pk[1], pk[1]), m.group(5))
            break
    return "\n".join(lines)


def hypr_errors():
    try:
        r = subprocess.run(["hyprctl", "configerrors"], capture_output=True, text=True, timeout=5).stdout.strip()
    except (OSError, subprocess.SubprocessError):
        return ""
    return "" if r.lower() in ("", "no errors") else r


def hypr_change(ops):
    """Apply a change (or a few that belong together: the other shortcut loses a key, this one
    takes it) to the keybinds file and remember it (updates replay it); all undone if Hyprland
    then reports a new error."""
    path, mine, lua = hypr_paths()
    old_text = open(path, encoding="utf-8").read()
    c = "--" if lua else "#"
    for op in ops:
        n = off_n(op.get("key"))
        if n is not None:
            if n >= len(off_lines(old_text.split("\n"))):
                out({"ok": False, "error": "That shortcut isn't in the keybinds file any more"})
            continue
        if op["op"] != "add" and not any((g := hypr_line_key(l, lua)) and same(g[0], op["key"]) for l in old_text.split("\n") if not l.strip().startswith(c)):
            out({"ok": False, "error": "%s is in your own config, not Monolith's keybinds file: change it there" % label(*parse_key(op["key"]))})
    o = load_over()
    o["ops"] += ops
    hypr_write(path, apply_ops(old_text, lua, ops), o)
    out({"ok": True})


def hypr_write(path, new_text, o):
    """The keybinds file and what's kept of your changes, written; undone if Hyprland reports a new error."""
    old_text, old_o, before = open(path, encoding="utf-8").read(), load_over(), hypr_errors()
    whole.write(path, new_text if new_text.endswith("\n") else new_text + "\n")
    save_over(o)
    if os.environ.get("HYPRLAND_INSTANCE_SIGNATURE"):
        subprocess.run(["hyprctl", "reload"], capture_output=True)
        time.sleep(1.0)
        after = hypr_errors()
        if after and after != before:
            whole.write(path, old_text)
            save_over(old_o)
            subprocess.run(["hyprctl", "reload"], capture_output=True)
            out({"ok": False, "error": "Hyprland didn't accept that, so nothing changed: " + after.splitlines()[0]})


def user_bound(mine, lua):
    """The keys you bound yourself: in Hyprland's config (and what it pulls in) and in my-keys."""
    keys = []
    try:
        keys += [i["key"] for i in hypr_config_items()]
    except Exception:
        pass
    try:
        c = "--" if lua else "#"
        for line in open(mine, encoding="utf-8").read().split("\n"):
            got = hypr_line_key(line, lua) if not line.strip().startswith(c) else None
            if got:
                keys.append(got[0])
    except OSError:
        pass
    return keys


def drop_taken(text, lua, taken):
    """Monolith's lines on keys you bound yourself left out: yours run, not both. A change made
    in Settings (replayed at each update) put Monolith's Open Settings on Super+comma where a
    line of the user's already was: one press ran both, Settings opened and closed at once."""
    if not taken:
        return text
    c = "--" if lua else "#"
    out = []
    for line in text.split("\n"):
        got = hypr_line_key(line, lua) if not line.strip().startswith(c) else None
        if got and any(same(got[0], k) for k in taken):
            continue
        out.append(line)
    return "\n".join(out)


def hypr_action(action, lua):
    t = action.get("type")
    if t == "app":
        cmd = app_cmd(action["cmd"])
        return ('hl.dsp.exec_cmd("%s")' % cmd.replace("\\", "\\\\").replace('"', '\\"')) if lua else "exec, " + cmd
    if t == "monolith":
        cmd = MONOLITH + " " + action["sub"]
        return ('hl.dsp.exec_cmd("%s")' % cmd) if lua else "exec, " + cmd
    if t == "like":
        return action["raw"]
    if t == "workspace":
        n = int(action["n"])
        return ("hl.dsp.focus({ workspace = %d })" % n) if lua else "workspace, %d" % n
    # (a window action in niri's words: as Hyprland's own keys are made from Monolith's keymap)
    if action.get("name") in WINDOW:
        got = hypr_niri(shlex.split(action["name"]))
        return got and got[0 if lua else 1]
    lua_map = {"close": "hl.dsp.window.close()", "fullscreen": 'hl.dsp.window.fullscreen({ mode = "fullscreen", action = "toggle" })',
               "maximize": 'hl.dsp.window.fullscreen({ mode = "maximized", action = "toggle" })', "float": 'hl.dsp.window.float({ action = "toggle" })'}
    conf_map = {"close": "killactive,", "fullscreen": "fullscreen, 0", "maximize": "fullscreen, 1", "float": "togglefloating,"}
    return (lua_map if lua else conf_map).get(action.get("name"))


# ── Hyprland: the keys in your own config (not Monolith's files), and what Hyprland has live ──
# Someone running Hyprland with their own config (or another shell's) has their keys there, not
# in Monolith's keybinds file: they're listed too, as yours (change them in that file).
def hypr_config_files():
    """Hyprland's main config and every file it pulls in (require/dofile in Lua, source = in a
    classic config), Monolith's own folder left out (it's read on its own)."""
    import hypr_files as hf
    lua = hf.kind() == "lua"
    main = hf.running_config() or hf.main_config()
    found, seen = [], set()

    def visit(p, depth):
        p = os.path.realpath(os.path.expanduser(p))
        if p in seen or depth > 6 or len(found) >= 80 or not os.path.isfile(p):
            return
        seen.add(p)
        if p.startswith(os.path.realpath(hf.FOLDER) + os.sep):
            return
        try:
            text = open(p, encoding="utf-8", errors="replace").read()
        except OSError:
            return
        found.append((p, text))
        base = os.path.dirname(p)
        if lua:
            for m in re.finditer(r"""\brequire\s*\(?\s*["']([^"']+)["']""", text):
                mod = m.group(1).replace(".", "/")
                for cand in (os.path.join(hf.HYPR, mod + ".lua"), os.path.join(hf.HYPR, mod, "init.lua")):
                    visit(cand, depth + 1)
            for m in re.finditer(r"""\bdofile\s*\(?\s*["']([^"']+)["']""", text):
                visit(os.path.join(base, os.path.expanduser(m.group(1))), depth + 1)
        else:
            for m in re.finditer(r"^\s*source\s*=\s*(.+?)\s*$", text, re.M):
                pat = os.path.join(base, os.path.expanduser(m.group(1)))
                for f in sorted(glob.glob(pat)) or [pat]:
                    visit(f, depth + 1)
    visit(main, 0)
    return found, lua


def lua_calls(text, name):
    """Each name("first", rest…) call in Lua source, however it's spread over lines: (first, rest)."""
    out, i = [], 0
    rx = re.compile(re.escape(name) + r'\s*\(\s*"((?:[^"\\]|\\.)*)"\s*,')
    while True:
        m = rx.search(text, i)
        if not m:
            return out
        j, depth, q = m.end(), 1, None
        while j < len(text) and depth:
            c = text[j]
            if q:
                if c == "\\":
                    j += 1
                elif c == q:
                    q = None
            elif c in "\"'":
                q = c
            elif c == "(":
                depth += 1
            elif c == ")":
                depth -= 1
            j += 1
        out.append((m.group(1), text[m.end():j - 1].strip()))
        i = j


def conf_key(mods, key, variables):
    mods = re.sub(r"\$(\w+)", lambda v: variables.get(v.group(1), v.group(0)), mods)
    words = [w for w in re.split(r"[\s_+]+", mods.strip()) if w]
    return " + ".join(words + [key.strip()])


def hypr_config_items():
    files, lua = hypr_config_files()
    items = []
    for path, text in files:
        tag = "Your Hyprland config (" + os.path.basename(path) + ")"
        if lua:
            body = re.sub(r"--\[\[.*?\]\]", "", text, flags=re.S)
            body = "\n".join(l for l in body.split("\n") if not l.strip().startswith("--"))
            for key, rest in lua_calls(body, "hl.bind"):
                pk = parse_key(key)
                if pk:
                    items.append({"key": "+".join(pk[0] + [pk[1]]), "label": label(*pk), "section": tag,
                                  "title": describe_hypr(rest), "action": rest, "mine": True})
        else:
            variables = {}
            for line in text.split("\n"):
                line = line.split("#", 1)[0].rstrip()
                v = re.match(r"^\s*\$(\w+)\s*=\s*(.*)$", line)
                if v:
                    variables[v.group(1)] = v.group(2).strip()
                    continue
                m = re.match(r"^\s*bind([a-z]*)\s*=\s*(.*)$", line)
                if not m:
                    continue
                parts = [x.strip() for x in m.group(2).split(",")]
                if len(parts) < 3:
                    continue
                desc = None
                if "d" in m.group(1) and len(parts) >= 4:
                    desc = parts.pop(2)
                dispatch = parts[2] + ", " + ", ".join(parts[3:]) if len(parts) > 3 else parts[2] + ","
                pk = parse_key(conf_key(parts[0], parts[1], variables))
                if pk:
                    items.append({"key": "+".join(pk[0] + [pk[1]]), "label": label(*pk), "section": tag,
                                  "title": desc or describe_hypr(dispatch), "action": dispatch, "mine": True})
    return items


HYPR_MODS = ((64, "Super"), (4, "Ctrl"), (8, "Alt"), (1, "Shift"))
HYPR_WHAT = {"exec": "Run a program", "exec_cmd": "Run a program", "killactive": "Close the window", "close": "Close the window",
             "movefocus": "Focus", "focus": "Focus", "movewindow": "Move the window", "move": "Move", "workspace": "Workspace",
             "movetoworkspace": "Move the window to a workspace", "fullscreen": "Fullscreen", "togglefloating": "Float or tile the window",
             "float": "Float or tile the window", "resizeactive": "Resize the window", "resize": "Resize the window", "exit": "Log out",
             "global": "A shortcut of an app", "layout": "Layout", "pass": "Passed to an app", "submap": "Key mode", "dpms": "Turn the screens off"}


def hypr_live_items():
    """What the running Hyprland has bound (hyprctl binds): the keys and the kind of action."""
    try:
        r = subprocess.run(["hyprctl", "binds", "-j"], capture_output=True, text=True, timeout=5)
        binds = json.loads(r.stdout or "[]")
    except (OSError, ValueError, subprocess.SubprocessError):
        return []
    items = []
    for b in binds if isinstance(binds, list) else []:
        if b.get("mouse"):
            continue
        key = str(b.get("key") or "")
        if not key:
            continue
        side = re.match(r"^(ALT|SUPER|CONTROL|SHIFT|META)_([LR])$", key, re.I)
        if side and b.get("release"):
            continue    # (letting go of a modifier: Alt+Tab's own wiring)
        if side:
            key = ("Left " if side.group(2).upper() == "L" else "Right ") + {"control": "Ctrl"}.get(side.group(1).lower(), side.group(1).capitalize())
        mods = [n for bit, n in HYPR_MODS if int(b.get("modmask") or 0) & bit]
        pk = parse_key(" + ".join(mods + [key]))
        if not pk:
            continue
        d = str(b.get("dispatcher") or "")
        name = re.sub(r"^HL\.Dispatcher\((.*)\)$", r"\1", d)
        arg = str(b.get("arg") or "")
        if b.get("has_description") and b.get("description"):
            title = b["description"]
        elif name != d:
            title = HYPR_WHAT.get(name, name.replace("_", " ").capitalize())
        else:
            title = describe_hypr(name + ", " + arg)
        sub = str(b.get("submap") or "")
        if sub:
            # (a key in a key mode: only there, so not the same key as outside it)
            items.append({"key": "submap:" + sub + ":" + "+".join(pk[0] + [pk[1]]), "label": label(*pk), "section": "Key mode: " + sub,
                          "title": title, "action": d + (" " + arg if name == d and arg else ""), "mine": True})
            continue
        items.append({"key": "+".join(pk[0] + [pk[1]]), "label": label(*pk), "section": "Set in Hyprland",
                      "title": title, "action": d + (" " + arg if name == d and arg else ""), "mine": True})
    return items


def hypr_all_items():
    """Monolith's keys and your my-keys, then your own config's, then anything else Hyprland
    has live; a key listed once (the first place it's found)."""
    try:
        first = hypr_items()
    except OSError:
        first = []
    out, keys = [], set()
    for group in (first, hypr_config_items(), hypr_live_items()):
        for it in group:
            k = it["key"].lower()
            if k in keys:
                continue
            keys.add(k)
            out.append(it)
    return out


def kdl_blocks(text, name):
    """The insides of each top-level `name { ... }` block of a KDL text (comments taken out)."""
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    text = "\n".join(l.split("//", 1)[0] if '"' not in l.split("//", 1)[0] or l.count('"') % 2 == 0 else l for l in text.split("\n"))
    out = []
    for m in re.finditer(r"(?:^|\n)\s*" + re.escape(name) + r"\s*\{", text):
        i, depth, q = m.end(), 1, False
        j = i
        while j < len(text) and depth:
            c = text[j]
            if c == '"' and text[j - 1] != "\\":
                q = not q
            elif not q and c == "{":
                depth += 1
            elif not q and c == "}":
                depth -= 1
            j += 1
        out.append(text[i:j - 1])
    return out


def niri_config_items():
    """Keys bound anywhere else in niri's config (config.kdl, the files it includes, a bind written
    over several lines): listed so every key niri has shows, from what it does."""
    root = os.path.join(CONF, "niri")
    files = sorted(glob.glob(os.path.join(root, "**", "*.kdl"), recursive=True))
    items = []
    for path in files:
        if os.path.realpath(path) == os.path.realpath(NIRI_KEYS) and not WHOLE:
            continue
        # (a keybinds.kdl that niri doesn't read: not niri's keys)
        if WHOLE and os.path.realpath(path) == os.path.realpath(os.path.join(root, "config", "keybinds.kdl")):
            continue
        try:
            text = open(path, encoding="utf-8").read()
        except OSError:
            continue
        tag = "Your niri config (" + os.path.relpath(path, root) + ")"
        for pk, props, act, words in kdl_binds(text):
            t = re.search(r'hotkey-overlay-title="([^"]*)"', props)
            items.append({"key": "+".join(pk[0] + [pk[1]]), "label": label(*pk), "section": tag,
                          "title": t.group(1) if t else describe_niri(words), "action": act, "mine": True})
    return items


def kdl_binds(text):
    """Every shortcut in the binds blocks of a niri config's text: (keys, its options, what it
    does, that in words)."""
    found = []
    for body in kdl_blocks(text, "binds"):
        # (a brace inside a command's text, "echo ${HOME}", isn't the end of the shortcut)
        body = re.sub(r'"(?:[^"\\]|\\.)*"', lambda q: q.group(0).replace("{", "\x01").replace("}", "\x02"), body)
        for m in re.finditer(r'([A-Za-z0-9_+]+)((?:\s+[a-z-]+=(?:"[^"]*"|\S+))*)\s*\{([^{}]*)\}', body):
            pk = parse_key(m.group(1))
            if not pk:
                continue
            act = " ".join(m.group(3).split()).rstrip(";").strip().replace("\x01", "{").replace("\x02", "}")
            try:
                words = shlex.split(act.split(";")[0])
            except ValueError:
                words = act.split()
            if words:
                found.append((pk, m.group(2).replace("\x01", "{").replace("\x02", "}"), act, words))
    return found


def mango_config_items():
    """mango's own bind= lines (your config.conf, my-keys.conf and the files beside them), not the
    ones Monolith makes from its keymap (those are listed already)."""
    made = os.path.realpath(os.path.join(MANGO_DIR, "monolith", "keybinds.conf"))
    items = []
    for path in sorted(glob.glob(os.path.join(MANGO_DIR, "**", "*.conf"), recursive=True)):
        if os.path.realpath(path) == made:
            continue
        try:
            lines = open(path, encoding="utf-8").read().split("\n")
        except OSError:
            continue
        tag = "Your mango config (" + os.path.relpath(path, MANGO_DIR) + ")"
        for line in lines:
            line = line.split("#", 1)[0].strip()
            m = re.match(r"^bind[a-z]*\s*=\s*(.*)$", line)
            if not m:
                continue
            parts = [x.strip() for x in m.group(1).split(",")]
            if len(parts) < 3:
                continue
            mods = "NONE" if parts[0].lower() in ("", "none") else parts[0]
            pk = parse_key(conf_key(mods.replace("+", " "), parts[1], {}))
            if not pk:
                continue
            act = ", ".join(parts[2:])
            what = parts[2].lower()
            arg = ",".join(parts[3:]).strip()
            title = (describe_cmd(arg) if what in ("spawn", "spawn_shell") and arg
                     else own_words(what + ("," + arg if arg else "")) or what.replace("_", " ").capitalize() + (" " + arg if arg else ""))
            items.append({"key": "+".join(pk[0] + [pk[1]]), "label": label(*pk), "section": tag,
                          "title": title, "action": act, "mine": True})
    return items


def sway_config_items():
    """The keys your own sway config binds (Monolith's come after it, and win where they're made)."""
    sys.path.insert(0, MODULES or "")
    import sway_keys
    items = []
    for (mods, key), (cmd, trig) in sway_keys.user_keys(os.path.join(SWAY_DIR, "config")).items():
        pk = parse_key(conf_key(" ".join({"Mod4": "SUPER", "Mod1": "ALT", "Ctrl": "CTRL", "Shift": "SHIFT"}.get(m, m) for m in mods) or "NONE", trig.split("+")[-1], {}))
        if not pk:
            continue
        m = re.match(r"^exec(?:_always)?\s+(?:--no-startup-id\s+)?(.*)$", cmd)
        items.append({"key": "+".join(pk[0] + [pk[1]]), "label": label(*pk), "section": "Your sway config", "title": describe_cmd(m.group(1)) if m else own_words(cmd) or cmd.capitalize(), "action": cmd, "mine": True})
    return items


def put_in_binds(lines, head, new):
    """New shortcut lines put under a heading of their own in the binds block (after the ones
    there already, if it's there), else at the block's end."""
    if head in lines:
        j = lines.index(head) + 1
        while j < len(lines) and lines[j].strip() and not lines[j].strip().startswith("}"):
            j += 1
        lines[j:j] = new
        return lines
    # the end of the binds block
    depth, end = 0, None
    for i, l in enumerate(lines):
        if re.match(r"^\s*binds\s*\{", l):
            depth = 1
            continue
        if depth:
            depth += l.count("{") - l.count("}")
            if depth <= 0:
                end = i
                break
    if end is None and WHOLE:
        # (a config with no shortcuts of its own yet: a block for them, at its end)
        return lines + ["", "binds {", head] + new + ["}", ""]
    if end is None:
        return "No binds block in the keybinds file"
    lines[end:end] = ["", head] + new
    return lines


# ── your shortcuts from before Monolith ──
# (the installer kept your niri config: ~/.config/niri_backup/backup_<date>, `monolith niri-config`
# and NixOS's first login ~/.config/niri_backup/<date>, a merge of Monolith's keys into yours
# ~/.config/niri.before-monolith-keys. Settings → Keyboard shortcuts → Use my old shortcuts puts
# them back into the keymap)
OLD_HEAD = "    // ── Your old shortcuts " + "─" * 41
OLD_UNDO_SUFFIX = ".before-old-keys"
# (Monolith's keys never given to an old one: you'd have no way to open the launcher, Settings or
# to lock the screen)
KEEP = re.compile(r"\bmonolith (msg toggle (launcher|settings)|lock)\b")


def norm(act):
    """What a shortcut does, written one way (quotes, spaces, monolith's full path left out)."""
    try:
        words = shlex.split(act.split(";")[0])
    except ValueError:
        words = act.split()
    return " ".join("monolith" if w.endswith("/monolith") else w for w in words)


def old_dirs():
    """The kept copies of your niri config, newest first."""
    dirs = glob.glob(os.path.join(CONF, "niri_backup", "*")) + glob.glob(os.path.join(CONF, "niri.before-monolith-keys*"))

    def when(d):
        m = re.search(r"(\d{8}_\d{6})", os.path.basename(d))
        return m.group(1) if m else time.strftime("%Y%m%d_%H%M%S", time.localtime(os.path.getmtime(d)))
    return sorted((d for d in dirs if os.path.isfile(os.path.join(d, "config.kdl"))), key=when, reverse=True)


def old_files(path, seen):
    """A kept config.kdl and the files it includes (inside the kept copy only)."""
    real = os.path.realpath(path)
    if real in seen or not os.path.isfile(real):
        return []
    seen.add(real)
    try:
        text = open(real, encoding="utf-8").read()
    except OSError:
        return []
    got = [(path, text)]
    for m in re.finditer(r'^\s*include\s+(?:[a-z-]+=\S+\s+)*"([^"]+)"', text, flags=re.M):
        inc = os.path.expanduser(m.group(1))
        if not os.path.isabs(inc):
            got += old_files(os.path.join(os.path.dirname(path), inc), seen)
    return got


def old_binds(have):
    """The newest kept config with shortcuts you don't have now: (its folder, its shortcuts as
    `list` gives them, each with "state": new (its key is free), replace (one of Monolith's has
    the key, the old one gets it), skip (Monolith's launcher, Settings or lock key, or a key in
    your own config), and "line" (as it goes into the keymap))."""
    live = [h for h in have if not h.get("off") and not h.get("free")]
    for d in old_dirs():
        olds, keys = [], set()
        for path, text in old_files(os.path.join(d, "config.kdl"), set()):
            for pk, props, act, words in kdl_binds(text):
                key = "+".join(pk[0] + [pk[1]])
                if key.lower() in keys:
                    continue
                keys.add(key.lower())
                holder = next((h for h in live if same(h["key"], key)), None)
                if holder and norm(holder["action"]) == norm(act):
                    continue
                # (your config is the keymap itself (WHOLE): only Monolith's keys in it give theirs up)
                theirs = holder and (holder.get("mine") or (WHOLE and "monolith" not in norm(holder["action"])))
                state = ("new" if not holder else "skip" if theirs or KEEP.search(norm(holder["action"])) else "replace")
                t = re.search(r'hotkey-overlay-title="([^"]*)"', props)
                olds.append({"key": key, "label": label(*pk), "section": "Your old shortcuts", "title": t.group(1) if t else describe_niri(words),
                             "action": act, "from": path, "state": state, "held_by": holder["title"] if holder else "",
                             "line": "    %s%s { %s; }" % (niri_key(*pk), props, act)})
        if olds:
            return d, olds
    return "", []


def old_summary(have):
    """For Settings' row: how many old shortcuts can be put back, where from, whether Undo can."""
    src, olds = old_binds(have)
    return {"count": sum(o["state"] != "skip" for o in olds), "skip": sum(o["state"] == "skip" for o in olds),
            "from": src.replace(HOME, "~", 1), "undo": not HYPR and os.path.isfile(NIRI_KEYS + OLD_UNDO_SUFFIX), "hyprland": HYPR,
            "reset_undo": os.path.isfile((hypr_paths()[0] if HYPR else NIRI_KEYS) + RESET_UNDO_SUFFIX)}


def keys_ok():
    """The keymap as it is now taken by the desktop (mango's and DriftWM's configs made from it
    again): None, or what went wrong."""
    if MANGO:
        return None if mango_keys() else "mango's keys couldn't be made from that"
    if SWAY:
        return sway_make()
    if TOMLWM:
        err = drift_keys()
        return TOMLWM[0] + " didn't accept that (" + err + ")" if err else None
    return None if ROCK or niri_valid() else "niri didn't accept that"


def old_apply():
    if HYPR:
        out({"ok": False, "error": "Your old shortcuts are niri's: they can't be used on Hyprland"})
    src, olds = old_binds(items())
    todo = [o for o in olds if o["state"] != "skip"]
    skipped = len(olds) - len(todo)
    if not todo:
        out({"ok": True, "added": 0, "replaced": 0, "skipped": skipped, "from": src})
    before = open(NIRI_KEYS, encoding="utf-8").read()
    undo = NIRI_KEYS + OLD_UNDO_SUFFIX
    made = not os.path.exists(undo)
    if made:
        shutil.copyfile(NIRI_KEYS, undo)

    def write(some):
        lines = before.split("\n")
        for o in some:
            if o["state"] == "replace":
                # (Monolith's shortcut keeps its place, with no keys: it can be given others)
                turn_off(lines, o["key"])
        res = put_in_binds(lines, OLD_HEAD, [o["line"] for o in some])
        if isinstance(res, str):
            return res
        whole.write(NIRI_KEYS, "\n".join(res))
        err = keys_ok()
        if err:
            whole.write(NIRI_KEYS, before)
        return err
    err = write(todo)
    if err and not MANGO and not TOMLWM and not ROCK:
        # (one the desktop doesn't take, an option this niri doesn't know: the others still put back)
        took = []
        for o in todo:
            if not write(took + [o]):
                took.append(o)
        skipped += len(todo) - len(took)
        todo, err = took, (None if took else err)
        if took:
            write(took)
    if err or not todo:
        if made:
            os.remove(undo)
        out({"ok": False, "error": (err or "None of them could be used") + ", so nothing changed"})
    out({"ok": True, "added": sum(o["state"] == "new" for o in todo), "replaced": sum(o["state"] == "replace" for o in todo),
         "skipped": skipped, "from": src, "undo": undo})


def shipped_keymap():
    """Monolith's own keymap, as the installer puts it in place: `spawn "monolith"` by its full
    path (niri's PATH often has no ~/.local/bin, and every Monolith key, Super+Z's launcher too,
    did nothing in a copy of the shipped file). None when it isn't there."""
    for src in (os.path.join(MODULES or "", "..", "niri-keybinds.kdl"),
                os.path.join(MODULES or "", "..", "..", "config", "niri", "config", "keybinds.kdl")):
        if MODULES and os.path.isfile(src):
            text = open(src, encoding="utf-8").read()
            return text.replace('spawn "monolith"', 'spawn "%s"' % MONOLITH)
    return None


def binds_span(lines):
    """The first binds block of a config: (its first line, the line after its end), or None."""
    depth, start = 0, None
    for i, l in enumerate(lines):
        bare = re.sub(r'"(?:[^"\\]|\\.)*"', '""', l).split("//", 1)[0]
        if start is None:
            if re.match(r"^\s*binds\s*\{", bare):
                start, depth = i, bare.count("{") - bare.count("}")
                if depth <= 0:
                    return start, i + 1
            continue
        depth += bare.count("{") - bare.count("}")
        if depth <= 0:
            return start, i + 1
    return None


def reset():
    """Monolith's shortcuts put back (a copy of yours kept as *.before-reset first). Your whole
    niri config (WHOLE): only its binds block, your layout and the rest stay."""
    if HYPR:
        hypr_reset()
    text = shipped_keymap()
    if text is None:
        out({"ok": False, "error": "Monolith's own keymap isn't there (reinstall Monolith)"})
    before = open(NIRI_KEYS, encoding="utf-8").read()
    if WHOLE:
        lines, new = before.split("\n"), text.split("\n")
        span, got = binds_span(lines), binds_span(new)
        if not got:
            out({"ok": False, "error": "Monolith's own keymap has no binds block"})
        block = new[got[0]:got[1]]
        lines = lines[:span[0]] + block + lines[span[1]:] if span else lines + [""] + block
        text = "\n".join(lines)
    undo = NIRI_KEYS + RESET_UNDO_SUFFIX
    # (Monolith's already, Reset pressed again: the copy of yours stays, it was written over with these)
    if text == before:
        out({"ok": True, **({"undo": undo} if os.path.isfile(undo) else {})})
    older = put_by(undo)
    shutil.copyfile(NIRI_KEYS, undo)
    whole.write(NIRI_KEYS, text)
    err = keys_ok()
    if err:
        whole.write(NIRI_KEYS, before)
        os.remove(undo)
        if older:
            os.replace(older, undo)
        out({"ok": False, "error": err + ", so nothing changed"})
    # (the old shortcuts' Undo meant the keymap before them: gone with the reset)
    if os.path.exists(NIRI_KEYS + OLD_UNDO_SUFFIX):
        os.remove(NIRI_KEYS + OLD_UNDO_SUFFIX)
    out({"ok": True, "undo": undo})


RESET_UNDO_SUFFIX = ".before-reset"


def put_by(p):
    """An earlier copy where one is about to be made: kept under the time it was made. Its new name."""
    if not os.path.isfile(p):
        return None
    to = "%s-%s" % (p, time.strftime("%Y%m%d-%H%M%S", time.localtime(os.stat(p).st_mtime)))
    while os.path.exists(to):
        to += "x"
    os.replace(p, to)
    return to


def old_undo(suffix=OLD_UNDO_SUFFIX):
    undo = NIRI_KEYS + suffix
    if HYPR or not os.path.isfile(undo):
        out({"ok": False, "error": "Nothing to undo"})
    now = open(NIRI_KEYS, encoding="utf-8").read()
    text = open(undo, encoding="utf-8").read()
    if WHOLE:
        # (the whole niri config: only its shortcuts go back. Everything else changed since went with
        # them, the gaps, the screens, the window rules)
        lines, had = now.split("\n"), text.split("\n")
        span, was = binds_span(lines), binds_span(had)
        if span and was:
            text = "\n".join(lines[:span[0]] + had[was[0]:was[1]] + lines[span[1]:])
    shutil.copyfile(NIRI_KEYS, NIRI_KEYS + ".before-undo")
    whole.write(NIRI_KEYS, text)
    err = keys_ok()
    if err:
        whole.write(NIRI_KEYS, now)
        out({"ok": False, "error": err + ", so nothing changed"})
    os.remove(undo)
    out({"ok": True})


# ── commands ──
def items():
    if HYPR:
        return hypr_all_items()
    # (Monolith's keys file first, then everything else bound: a key listed once, where it's first found)
    out, keys = [], set()
    # (DriftWM: a key in your config wins over Monolith's, so yours come first there)
    parts = ((drift_config_items(True), niri_items(), drift_config_items(False)) if TOMLWM
              else (niri_items(), mango_config_items() if MANGO else rock_items() if ROCK else sway_config_items() if SWAY else niri_config_items()))
    for group in parts:
        for it in group:
            k = it["key"].lower()
            if k in keys and not it.get("off"):
                continue
            keys.add(k)
            out.append(it)
    return out


def rock_items():
    """Bedrock's own keys Monolith's keymap leaves as they are (its terminal, how windows are
    arranged), and yours in config.toml."""
    sys.path.insert(0, MODULES or "")
    import bedrock_keys as bk
    text = open(NIRI_KEYS, encoding="utf-8").read()
    gone = [m.group(1) for m in re.finditer(r"^\s*// none: (\S+)", text, re.M)]
    mine, items = bk.yours(), []
    words = {v: k for k, v in reversed(list(bk.SIMPLE.items()))}
    for key, act in mine.items():
        pk = parse_key(key)
        if not pk or act == "none" or not act:
            continue
        w = act.split()
        m = re.fullmatch(r"(workspace|move-to-workspace) (\d+)", act)
        title = (describe_cmd(act[6:]) if w[0] == "spawn" and len(w) > 1 else describe_niri([("focus-workspace" if m.group(1) == "workspace" else "move-column-to-workspace"), m.group(2)]) if m
                 else describe_niri([words[act]]) if act in words else own_words(act) or act.replace("-", " ").capitalize())
        items.append({"key": "+".join(pk[0] + [pk[1]]), "label": label(*pk), "section": "Your Bedrock config (config.toml)", "title": title, "action": act, "mine": True})
    for key, raw, title, sec in (("Super+Return", 'spawn "%s" "terminal"' % MONOLITH, "Open a Terminal", "Apps"),
                                 ("Super+Alt+P", 'spawn "bedrock" "msg" "mode-next"', ROCK_OWN["bedrock msg mode-next"][0], "Windows")):
        pk = parse_key(key)
        if not any(same(k, key) for k in list(mine) + gone):
            items.append({"key": key, "label": label(*pk), "section": sec, "title": title, "action": raw.replace('"', ""), "raw": raw, "props": "", "own": True})
    return items


ORDER = ["Apps", "Monolith", "Windows", "Workspaces", "Monitors", "Sizes", "Screenshots", "Media, volume and brightness", "Zoom", "Session"]


def act_of(raw):
    """What a shortcut does, written one way: two keys that do the same are one shortcut."""
    raw = raw.strip()
    if not HYPR:
        return norm(raw)
    raw = re.sub(r",\s*\{\s*locked = true\s*\}$", "", raw)
    raw = re.sub(r'^monolith_cooldown\(\d+,\s*(.*),\s*"[^"]*"\)$', r"\1", raw)
    return re.sub(r'[^\s"]*/monolith(?=[\s"])', "monolith", raw)


def shipped_binds():
    """Monolith's own shortcuts as they come, that this desktop has: [(key, raw, props, title, section)].
    Empty where the keys aren't Monolith's (your own niri config, your own keys kept on Hyprland)."""
    text = shipped_keymap()
    if text is None or WHOLE:
        return []
    out = []
    with tempfile.NamedTemporaryFile("w", suffix=".kdl", encoding="utf-8") as f:
        f.write(text)
        f.flush()
        if HYPR:
            path, mine, lua = hypr_paths()
            if re.search(r"^[#-]+ keys: (?!monolith)\w+", open(path, encoding="utf-8").read(), re.M):
                return []
            sys.path.insert(0, MODULES or "")
            import hypr_keys
            titles = {}
            for key, props, words, _ in hypr_keys.niri_binds(f.name):
                t = re.search(r'hotkey-overlay-title="([^"]*)"', props)
                # (niri's own windows are Monolith's here: by Monolith's name)
                if t or words[0] not in ("toggle-overview", "show-hotkey-overlay"):
                    titles["+".join(parse_key(key)[0] + [parse_key(key)[1]])] = t.group(1) if t else describe_niri(words)
            taken = user_bound(mine, lua)
            for b in hypr_keys.translate(f.name, MONOLITH):
                got = hypr_line_key(b[3] if lua else b[4], lua)
                pk = got and parse_key(got[0])
                if not pk or "monolith-alttab-done" in got[1] or any(same(got[0], k) for k in taken):
                    continue
                key = "+".join(pk[0] + [pk[1]])
                out.append((key, got[1], "" if lua else HYPR_CONF.match(b[4]).group(2), titles.get(key) or describe_hypr(got[1]), b[6]))
            return out
        works, sec = in_force(f.name), ""
        for line in text.split("\n"):
            h = SECTION.match(line)
            if h:
                sec = h.group(1)
            m = NIRI_BIND.match(line) if not line.strip().startswith("//") else None
            pk = m and parse_key(m.group(2))
            if not pk or works is not None and (tuple(pk[0]), pk[1].lower()) not in works:
                continue
            t = re.search(r'hotkey-overlay-title="([^"]*)"', m.group(3))
            out.append(("+".join(pk[0] + [pk[1]]), m.group(4), m.group(3).strip(), t.group(1) if t else describe_niri(shlex.split(m.group(4))), sec))
    if ROCK:
        out += [(i["key"], i["raw"], "", i["title"], i["section"]) for i in rock_items_plain()]
    return out


def rock_items_plain():
    """Bedrock's own two, whatever your config says."""
    return [{"key": "Super+Return", "raw": 'spawn "%s" "terminal"' % MONOLITH, "title": "Open a Terminal", "section": "Apps"},
            {"key": "Super+Alt+P", "raw": 'spawn "bedrock" "msg" "mode-next"', "title": ROCK_OWN["bedrock msg mode-next"][0], "section": "Windows"}]


def profiles():
    """The profiles saved here (Settings → Profiles), by name."""
    out = []
    for f in sorted(glob.glob(os.path.join(CONF, "monolith", "profiles", "*.json"))):
        try:
            v = json.load(open(f, encoding="utf-8"))
            name = str((v.get("name") if isinstance(v, dict) else "") or os.path.basename(f)[:-5])
        except (OSError, ValueError, AttributeError):
            continue
        # (a name that would need more quoting than a key's command can take: left out)
        if re.fullmatch(r"[^\"'\\`$,{};\n]{1,60}", name):
            out.append(name)
    return out


def keymap_has():
    """What Monolith's keymap does, whoever's keys are in use here: [(raw, title, section)]. Volume and
    the media keys were only known from Monolith's own keys, and a PC with its own had them nowhere."""
    text = shipped_keymap()
    if text is None:
        return []
    out, sec = [], ""
    for line in text.split("\n"):
        h = SECTION.match(line)
        sec = h.group(1) if h else sec
        m = NIRI_BIND.match(line) if not line.strip().startswith("//") else None
        if m:
            t = re.search(r'hotkey-overlay-title="([^"]*)"', m.group(3))
            words = shlex.split(m.group(4))
            out.append((m.group(4).strip(), words, t.group(1) if t else describe_niri(words), sec))
    return out


def offered():
    """Everything a shortcut can do here, keys or not: [(raw, title, section)]. Each once: what two
    names do the same way on this desktop is there under the first."""
    lua = hypr_paths()[2] if HYPR else False

    def run(cmd):
        return hypr_action({"type": "app", "cmd": cmd}, lua) if HYPR else 'spawn-sh "%s"' % cmd

    def mono(sub, words=None):
        if HYPR:
            return hypr_action({"type": "monolith", "sub": sub}, lua)
        return "spawn " + " ".join('"%s"' % w for w in [MONOLITH] + (words or sub.split()))
    l = [(mono(s), describe_cmd("monolith " + s), sec) for s, _, sec in ka.MONO]
    l += [(mono("profile '%s'" % p, ["profile", p]), "Profile: " + p, "Monolith") for p in profiles()]
    for raw, words, title, sec in keymap_has():
        if words[0] not in ("spawn", "spawn-sh") or "niri msg" in raw:
            continue
        cmd = words[1] if words[0] == "spawn-sh" else " ".join(words[1:])
        l.append((run(cmd) if HYPR else raw, title, sec))
    l += [(run(c), t, sec) for c, t, sec in ka.OTHER]
    for n in WINDOW:
        raw = hypr_action({"type": "window", "name": n}, lua) if HYPR else n
        sec = ("Session" if n in ("quit", "power-off-monitors") or n.startswith("switch-layout") else "Monitors" if "monitor" in n and "-or-" not in n and "cast" not in n
               else "Workspaces" if "workspace" in n and "-or-" not in n else "Sizes" if re.search(r"width|height", n) else "Windows")
        if raw:
            l.append((raw, describe_niri(shlex.split(n)), sec))
    if HYPR:
        l += [(x[0 if lua else 1], x[2], x[3]) for x in ka.HYPR]
    l += [(hypr_action({"type": "app", "cmd": k}, lua) if HYPR else "spawn " + " ".join('"%s"' % w for w in k.split()), t, s) for k, (t, s) in ka.OWN.get(DESKTOP, {}).items()]
    can, out, seen = can_do(r for r, _, _ in l), [], set()
    for raw, title, sec in l:
        does = {("act", act_of(raw)), ("title", title), ("kin", kin(raw))}
        if raw in can and not does & seen:
            seen |= does
            out.append((raw, title, sec))
    return out


def kin(raw):
    """What this desktop ends up doing for one of the keymap's actions, in its own words: two of
    niri's that are one here (mango centres a column as it does a window) have the same."""
    raw = re.sub(r'"hub" "|"msg" "toggle" "', '"msg toggle" "', raw)
    try:
        words = shlex.split(raw)
        if HYPR or not MODULES or words[0] in ("spawn", "spawn-sh"):
            return raw
        sys.path.insert(0, MODULES)
        if ROCK:
            import bedrock_keys
            return bedrock_keys.action(words, MONOLITH) or raw
        name = "mango_keys" if MANGO else "sway_keys" if SWAY else TOMLWM[3] if TOMLWM else ""
        return (__import__(name).action(words[0], words[1:]) or raw) if name else raw
    except (ImportError, ValueError, IndexError):
        return raw


def groups(have):
    """The shortcuts by what they do, each with every key it has: what Settings shows. "keys": each
    with "fixed" when it's set outside Monolith's keymap (your own config, the desktop's own);
    "default": its keys as Monolith has them, "changed": yours are others; "added": one of yours."""
    ship, out, order, offer = shipped_binds(), {}, [], offered()
    # (what Settings offers, once it has keys: where it was in the list, not wherever its line is)
    places = {act_of(raw): sec for raw, _, sec in offer}
    where = {}
    for key, raw, props, title, sec in ship:
        w = where.setdefault(act_of(raw), {"raw": raw, "props": props, "title": title, "section": sec, "default": []})
        w["default"].append(key)
    for it in have:
        raw = it.get("raw")
        # (in your own config or the desktop's own words: by its name; Hyprland's, by what it does)
        act = act_of(raw) if raw else act_of(it["action"]) if HYPR else "own:" + it["title"]
        if not raw and not HYPR:
            act = next((a for a, w in where.items() if w["title"] == it["title"]), act)
        w = where.get(act)
        g = out.get(act)
        if g is None:
            sec = w["section"] if w else it["section"]
            if not w and act in places:
                sec = places[act]
            elif not w and raw and sec not in ORDER:
                sec = "Apps" if re.match(r"spawn|hl\.dsp\.exec_cmd|exec", raw) and "monolith" not in act else sec
            g = out[act] = {"act": act, "title": (w or it)["title"] if "title" not in (w or {}) else w["title"], "section": sec, "raw": raw or (w or {}).get("raw", ""), "props": it.get("props") or "",
                            "keys": [], "off": [], "default": w["default"] if w else []}
        if raw and not g["raw"]:
            g["raw"], g["props"] = raw, it.get("props") or ""
        if it.get("off"):
            g["off"].append(it["key"])
        else:
            g["keys"].append({"key": it["key"], "label": it["label"], "fixed": it["section"] if it.get("mine") or it.get("free") else ""})
    kins = {a: kin(g["raw"]) for a, g in out.items() if g["raw"]}
    for raw, title, sec in [(r, t, s) for r, t, s in [(w["raw"], w["title"], w["section"]) for w in where.values()] + offer]:
        act = act_of(raw)
        # (bound in your own config, or under another name: how a key is given it here, which that
        # line doesn't say. Left empty it was in neither of Settings' two menus)
        does = kin(raw)
        twin = out.get(act) or next((g for g in out.values() if g["title"] == title or kins.get(g["act"]) == does), None)
        if twin:
            if not twin["raw"]:
                twin["raw"], twin["props"] = raw, (where.get(act) or {}).get("props", "")
            twin.setdefault("menu", sec)
            continue
        w = where.get(act)
        out[act] = {"act": act, "title": title, "section": sec, "raw": raw, "props": (w or {}).get("props", ""), "keys": [], "off": [], "default": w["default"] if w else []}
    for g in out.values():
        now = sorted(k["key"].lower() for k in g["keys"])
        g["changed"] = bool(ship) and bool(g["default"]) and now != sorted(k.lower() for k in g["default"])
        g["added"] = bool(ship) and not g["default"] and bool(g["raw"]) and any(not k["fixed"] for k in g["keys"])
        order.append(g)
    rank = {a: i for i, a in enumerate(where)}
    n = {id(g): i for i, g in enumerate(order)}
    order.sort(key=lambda g: (ORDER.index(g["section"]) if g["section"] in ORDER else 99, "" if g["section"] in ORDER else g["section"], not g["keys"], rank.get(g["act"], 999), n[id(g)]))
    return order


def restore(act, replace):
    """One shortcut's keys as Monolith has them: its own lines taken out, the ones it came with
    put in where they were. A key of them that another has now: said (or taken, with --replace)."""
    want = [b for b in shipped_binds() if act_of(b[1]) == act]
    if not want:
        out({"ok": False, "error": "Monolith has no keys of its own for that"})
    have, losers = items(), []
    for key, *_ in want:
        o = next((i for i in have if not i.get("off") and not i.get("free") and same(i["key"], key) and act_of(i.get("raw") or i["action"]) != act), None)
        if o:
            what = "%s is already used in \u201c%s\u201d" % (label(*parse_key(key)), o["title"])
            if o.get("mine"):
                out({"ok": False, "error": what + ", which is in your own config: change it there, or pick another key"})
            if not replace:
                out({"ok": False, "error": what})
            losers.append(o["key"])
    if HYPR:
        lua = hypr_paths()[2]
        ops = [{"op": "off", "key": k} for k in losers]
        # (from the last down: taking one of the keyless away renumbers the ones after it)
        mine = [i["key"] for i in have if not i.get("mine") and act_of(i.get("raw") or i["action"]) == act]
        ops += [{"op": "remove", "key": k} for k in sorted((k for k in mine if off_n(k) is not None), key=lambda k: -off_n(k))]
        ops = [{"op": "remove", "key": k} for k in mine if off_n(k) is None] + ops[len(losers):] + ops[:len(losers)]
        hypr_change(ops + [hypr_add(k, raw, props, lua) for k, raw, props, *_ in want])
    sec = want[0][4]

    def g(lines):
        for k in losers:
            turn_off(lines, k)
        rows, at, keep = bind_rows(lines), None, []
        for i, line in enumerate(lines):
            o = OFF.match(line)
            m = NIRI_BIND.match(o.group(1) + o.group(2) if o else line) if (rows is None or i in rows) and (o or not line.strip().startswith("//")) else None
            none = re.match(r"^\s*// none: (\S+)", line)
            if m and act_of(m.group(4)) == act or none and any(same(none.group(1), b[0]) for b in want):
                at = len(keep) if at is None else at
                continue
            keep.append(line)
        # (Bedrock's own keys need no line: they're there when nothing takes them away)
        own = {i["key"] for i in rock_items_plain()} if ROCK else set()
        new = ["    %s%s { %s; }" % (niri_key(*parse_key(k)), " " + props if props else "", raw) for k, raw, props, *_ in want if k not in own]
        if at is None:
            inside = False
            for i, line in enumerate(keep):
                h = SECTION.match(line)
                if h:
                    inside = h.group(1) == sec
                elif inside and NIRI_BIND.match(line):
                    at = i + 1
        if at is None:
            return put_in_binds(keep, "    // ── Added in Settings " + "─" * 41, new) if new else keep
        return keep[:at] + new + keep[at:]
    niri_edit(g)


def hypr_add(key, raw, props, lua):
    """A line of its own for a key, as an op (kept, and put back after an update)."""
    pk = parse_key(key)
    return {"op": "add", "key": key, "lua": 'hl.bind("%s", %s)' % (hypr_key(*pk), raw) if lua else "",
            "conf": "" if lua else "%s = %s, %s, %s" % (props or "bind", " ".join(m.upper() for m in pk[0]), HYPR_KEY.get(pk[1], pk[1]), raw)}


def hypr_reset():
    """Hyprland: the keybinds file as Monolith makes it, your changes forgotten (both kept for Undo)."""
    ship = shipped_binds()
    if not ship:
        out({"ok": False, "error": "Your own keys are used on Hyprland, there's nothing of Monolith's to go back to"})
    path, _, lua = hypr_paths()
    lines, c = open(path, encoding="utf-8").read().split("\n"), "--" if lua else "#"
    acts = {}
    for b in ship:
        acts.setdefault(act_of(b[1]), []).append(b[0].lower())
    keep = []
    for line in lines:
        if OFF.match(line) or line == c + HEAD:
            continue
        got = hypr_line_key(line, lua) if not line.strip().startswith(c) else None
        pk = got and parse_key(got[0])
        if pk and "monolith-alttab-done" not in got[1]:
            key, act = "+".join(pk[0] + [pk[1]]).lower(), act_of(got[1])
            if key not in acts.get(act, []):
                continue
            acts[act].remove(key)
        keep.append(line)
    left = [b for b in ship if b[0].lower() in acts.get(act_of(b[1]), [])]
    ops = [hypr_add(b[0], b[1], b[2], lua) for b in left]
    new = apply_ops("\n".join(keep), lua, ops)
    # (Monolith's already: the copy of yours stays)
    if new.rstrip("\n") == open(path, encoding="utf-8").read().rstrip("\n") and not load_over()["ops"]:
        out({"ok": True})
    for src in (path, OVERRIDES):
        put_by(src + RESET_UNDO_SUFFIX)
        if os.path.isfile(src):
            shutil.copyfile(src, src + RESET_UNDO_SUFFIX)
        elif os.path.isfile(src + RESET_UNDO_SUFFIX):
            os.remove(src + RESET_UNDO_SUFFIX)
    hypr_write(path, new, {"ops": []})
    out({"ok": True})


def hypr_reset_undo():
    path = hypr_paths()[0]
    if not os.path.isfile(path + RESET_UNDO_SUFFIX):
        out({"ok": False, "error": "Nothing to undo"})
    o = {"ops": []}
    try:
        o = json.load(open(OVERRIDES + RESET_UNDO_SUFFIX, encoding="utf-8"))
    except (OSError, ValueError):
        pass
    hypr_write(path, open(path + RESET_UNDO_SUFFIX, encoding="utf-8").read(), o)
    for src in (path, OVERRIDES):
        if os.path.isfile(src + RESET_UNDO_SUFFIX):
            os.remove(src + RESET_UNDO_SUFFIX)
    out({"ok": True})


def taken_by(key, skip=None):
    for it in items():
        # (DriftWM's own keys: Monolith's shortcut wins over one, nothing to take away)
        if it.get("off") or it.get("free"):
            continue
        if same(it["key"], key) and not (skip and same(it["key"], skip)):
            return it
    return None


def main():
    a = [x for x in sys.argv[1:] if x not in ("--hyprland", "--replace", "--driftwm", "--bedrock", "--umbriel", "--sway", "--alone")]
    replace = "--replace" in sys.argv

    def holder(key, skip=None):
        """The shortcut that has `key` already: None when it's free. Refused unless it's to be
        replaced, and it can only be replaced when it's one of Monolith's."""
        other = taken_by(key, skip)
        if not other:
            return None
        what = "%s is already used in \u201c%s\u201d" % (label(*parse_key(key)), other["title"])
        if not replace:
            out({"ok": False, "error": what})
        if other.get("mine"):
            out({"ok": False, "error": what + ", which is in your own config: change it there, or pick another key"})
        return other
    cmd = a[0] if a else "list"
    # (a change alone with the config, till this ends: Settings' other scripts write niri's and Hyprland's too.
    # DriftWM's and Umbriel's own scripts, run from here, take the same turn themselves)
    if cmd in ("change", "remove", "clear", "add", "restore", "old-apply", "old-undo", "reset", "reset-undo") and not TOMLWM:
        turn = whole.one_at_a_time()
        turn.__enter__()
    if cmd == "list":
        try:
            have = items()
            try:
                old = old_summary(have)
            except Exception:  # noqa: BLE001 (the list still comes, without the old ones)
                old = {"count": 0}
            try:
                by = groups(have)
            except Exception as e:  # noqa: BLE001 (the plain list still comes)
                by, why = [], "%s: %s" % (type(e).__name__, e)
                old["why"] = why
            out({"ok": True, "groups": by, "compositor": "hyprland" if HYPR else "mango" if MANGO else "driftwm" if DRIFT else "umbriel" if UMB else "sway" if SWAY else "bedrock" if ROCK else "niri", "desktop": DESKTOP, "items": have, "old": old})
        except OSError as e:
            out({"ok": False, "error": "No keybinds file: " + str(e.filename), "items": []})
    if cmd == "monolith-list":
        # each of Monolith's shortcuts, and the keys it has already (used) or none
        try:
            have = items()
        except OSError:
            have = []
        out({"ok": True, "items": [{"sub": sub, "title": t, "used": next((it["label"] for it in have if it["title"] == t and not it.get("off")), "")}
                                   for sub in MONO for t in [describe_cmd("monolith " + sub)]]})
    if cmd == "window-list":
        # the desktop's own actions, and the keys each has already (used) or none
        try:
            have = items()
        except OSError:
            have = []
        can = can_do(n for n in WINDOW) if not HYPR else {n for n in WINDOW if hypr_niri(shlex.split(n))}
        out({"ok": True, "items": [{"name": n, "title": t, "used": next((it["label"] for it in have if it["title"] == t and not it.get("off")), "")}
                                   for n in WINDOW if n in can for t in [describe_niri(shlex.split(n))]]})
    if cmd == "hypr-apply":
        text = sys.stdin.read()
        _, mine, lua = hypr_paths()
        text = apply_ops(text, lua, load_over()["ops"])
        sys.stdout.write(drop_taken(text, lua, user_bound(mine, lua)))
        return
    if cmd == "change":
        old, new = a[1], a[2]
        pn = parse_key(new)
        if not pn or not pn[1]:
            out({"ok": False, "error": "That isn't a key"})
        if refused(pn):
            out({"ok": False, "error": refused(pn)})
        if same(old, new):
            out({"ok": True})
        other = holder(new, skip=old)
        if HYPR:
            # (one with no keys: the move turns the other off itself, once it knows which this one is)
            hypr_change(([{"op": "off", "key": other["key"]}] if other and off_n(old) is None else []) + [{"op": "move", "key": old, "to": new}])

        def g(lines):
            i, m = niri_find(lines, old)
            own = ROCK and next((r for r in rock_items() if r.get("own") and same(r["key"], old)), None)
            if i is None and own:
                # (Bedrock's own key: said to be nothing, and what it did put on the new one)
                if other:
                    turn_off(lines, other["key"])
                return put_in_binds(lines, "    // ── Added in Settings " + "─" * 41, ["    // none: " + niri_key(*parse_key(old)), "    %s { %s; }" % (niri_key(*pn), own["raw"])])
            if i is None or not m:
                return "That key isn't in the keybinds file"
            turn_off(lines, other["key"] if other else new)
            line = lines[i]
            if off_n(old) is not None:
                o = OFF.match(line)
                line = o.group(1) + o.group(2)
            lines[i] = line.replace(m.group(2), niri_key(*pn), 1)
            return lines
        niri_edit(g, new)
    if cmd == "remove":
        key = a[1]
        if HYPR:
            hypr_change([{"op": "remove", "key": key}])

        def g(lines):
            i, _ = niri_find(lines, key)
            if i is None:
                return "That key isn't in the keybinds file"
            del lines[i]
            return lines
        niri_edit(g)
    if cmd == "clear":
        key = a[1]
        if off_n(key) is not None:
            out({"ok": True})
        if HYPR:
            hypr_change([{"op": "off", "key": key}])

        def g(lines):
            if ROCK and any(r.get("own") and same(r["key"], key) for r in rock_items()):
                return put_in_binds(lines, "    // ── Added in Settings " + "─" * 41, ["    // none: " + niri_key(*parse_key(key))])
            return lines if turn_off(lines, key) else "That key isn't in the keybinds file"
        niri_edit(g)
    if cmd == "add":
        key, action = a[1], json.loads(a[2])
        global ALONE
        ALONE = "--alone" in sys.argv and action.get("sub") == "clicker toggle"
        pk = parse_key(key)
        if not pk or not pk[1]:
            out({"ok": False, "error": "That isn't a key"})
        if refused(pk):
            out({"ok": False, "error": refused(pk)})
        other = holder(key)
        gone = [{"op": "off", "key": other["key"]}] if other else []
        if HYPR:
            _, _, lua = hypr_paths()
            d = hypr_action(action, lua)
            if not d:
                out({"ok": False, "error": "Pick what it does"})
            if action.get("type") == "like":
                hypr_change(gone + [hypr_add(key, d, action.get("props") or "", lua)])
            entry = {"op": "add", "key": key, "lua": 'hl.bind("%s", %s)' % (hypr_key(*pk), d),
                     "conf": "bind = %s, %s, %s" % (" ".join(m.upper() for m in pk[0]), HYPR_KEY.get(pk[1], pk[1]), d)}
            hypr_change(gone + [entry])
        d = niri_action(action)
        if not d:
            out({"ok": False, "error": "Pick what it does"})

        def g(lines):
            # (one that isn't shown, as this desktop leaves it out ("own" keys): off too, or it would
            # be first on that key and the new one never made (#143))
            turn_off(lines, other["key"] if other else key)
            return put_in_binds(lines, "    // ── Added in Settings " + "─" * 41, ["    %s%s { %s; }" % (niri_key(*pk), " " + action["props"] if action.get("props") else "", d)])
        niri_edit(g, key)
    if cmd == "restore":
        restore(a[1], replace)
    if cmd == "old-list":
        src, olds = old_binds(items())
        out({"ok": True, "from": src, "hyprland": HYPR, "items": olds})
    if cmd == "old-apply":
        old_apply()
    if cmd == "old-undo":
        old_undo()
    if cmd == "reset":
        reset()
    if cmd == "reset-undo":
        hypr_reset_undo() if HYPR else old_undo(RESET_UNDO_SUFFIX)
    out({"ok": False, "error": "unknown command"})


if __name__ == "__main__":
    # (whatever goes wrong is said, in words: a file that can't be written, one that isn't there.
    # It used to end without an answer, and Settings could only say "That didn't work")
    try:
        main()
    except PermissionError as e:
        out({"ok": False, "error": "Can't write %s (it isn't yours to change: check who owns it)" % (e.filename or "the keybinds file")})
    except FileNotFoundError as e:
        out({"ok": False, "error": "No keybinds file: %s" % (e.filename or "?")})
    except Exception as e:  # noqa: BLE001
        out({"ok": False, "error": "%s: %s" % (type(e).__name__, e)})
