#!/usr/bin/env python3
"""Monolith's niri keybinds as Umbriel keybinds ("Mod+Shift+X" = "action", or a table with its options).

    umbriel_keys.py <niri keybinds.kdl> <monolith command path> <monolith|own> [your config.toml]

Prints JSON: {"keybinds": {chord: action or {action, allow_when_locked, repeat}}}.

Umbriel's actions are niri's nearly word for word (its scrolling layout is niri's), so most keys
do the same thing as on niri. A key in your own config always wins.
  monolith  Monolith's layout, the same as on niri, over Umbriel's own: where both bind a key,
            Monolith's does it. Umbriel's other keys stay.
  own       Umbriel's keys as they are. Monolith only adds its shell's keys (launcher, panels,
            Settings, screenshots…) on keys Umbriel and you leave free, and takes over Umbriel's keys
            that start Noctalia (the shell Umbriel comes set up for): its launcher, volume,
            brightness and media keys do Monolith's instead.
"""
import json
import os
import re
import shutil
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hypr_keys import niri_binds, command_of, shipped  # noqa: E402

# Umbriel 1.0's packaged keybinds (examples/config.toml), the ones a key of Monolith's can land on
DEFAULTS = {
    "Mod+Return": "spawn kitty", "Mod": "spawn noctalia msg panel-toggle launcher", "Mod+Q": "window-close",
    "Mod+Escape": "session-quit", "Mod+Shift+Escape": "shortcuts-inhibit-toggle",
    "XF86AudioRaiseVolume": "spawn noctalia msg volume-up", "XF86AudioLowerVolume": "spawn noctalia msg volume-down",
    "XF86AudioMute": "spawn noctalia msg volume-mute", "XF86AudioPlay": "spawn noctalia msg media toggle",
    "XF86AudioNext": "spawn noctalia msg media next", "XF86AudioPrev": "spawn noctalia msg media previous",
    "XF86MonBrightnessUp": "spawn noctalia msg brightness-up", "XF86MonBrightnessDown": "spawn noctalia msg brightness-down",
    "Mod+Left": "window-focus-left", "Mod+Down": "window-focus-down", "Mod+Up": "window-focus-up", "Mod+Right": "window-focus-right",
    "Mod+H": "window-focus-left", "Mod+J": "window-focus-down", "Mod+K": "window-focus-up", "Mod+L": "window-focus-right",
    "Mod+F1": "window-focus-next", "Mod+Shift+Left": "column-move-left", "Mod+Shift+Down": "window-move-down",
    "Mod+Shift+Up": "window-move-up", "Mod+Shift+Right": "column-move-right", "Mod+T": "window-toggle-floating",
    "Mod+Shift+T": "window-focus-switch-floating", "Mod+P": "window-toggle-pinned", "Mod+M": "window-toggle-maximize-to-edges",
    "Mod+F": "window-toggle-fullscreen", "Mod+Ctrl+F": "window-toggle-maximize", "Mod+Alt+F": "window-toggle-windowed-fullscreen",
    "Mod+R": "window-cycle-primary-extent", "Mod+Shift+R": "window-cycle-primary-extent-back",
    "Mod+Minus": "window-modify-primary-extent -0.02", "Mod+Equal": "window-modify-primary-extent +0.02",
    "Mod+Comma": "window-consume-left", "Mod+Period": "window-consume-right", "Mod+W": "column-toggle-tabbed",
    "Mod+O": "overview-toggle", "Mod+Shift+Space": "window-move-to-scratchpad", "Mod+Space": "scratchpad-toggle",
    "Mod+Ctrl+Space": "window-restore-from-scratchpad", "Mod+Tab": "scratchpad-focus-next",
    **{"Mod+%d" % i: "workspace-switch --index %d" % i for i in range(1, 10)},
    **{"Mod+Shift+%d" % i: "window-move-to-workspace --index %d" % i for i in range(1, 10)},
}

# what Umbriel comes set up with that Monolith has its own of: Noctalia's commands (its launcher,
# volume, brightness, media); in "own" Monolith's takes those keys
REPLACEABLE = re.compile(r"^spawn\s+noctalia\b")

MODS = {"mod": "Mod", "super": "Super", "logo": "Super", "win": "Super", "ctrl": "Ctrl", "control": "Ctrl", "shift": "Shift", "alt": "Alt"}

# (niri's wheel names; Umbriel's)
WHEEL = {"wheelscrollup": "WheelUp", "wheelscrolldown": "WheelDown", "wheelscrollleft": "WheelLeft", "wheelscrollright": "WheelRight"}


def norm(chord, mod_key="Super"):
    """A chord as one spelling: (frozenset of modifiers, key in lower case); Mod is mod_key."""
    parts = [p.strip() for p in chord.split("+") if p.strip()]
    if not parts:
        return None
    mods = set()
    # (a modifier alone, "Mod": a chord of its own)
    if len(parts) == 1 and parts[0].lower() in MODS:
        m = MODS[parts[0].lower()]
        return (frozenset(), (mod_key if m == "Mod" else m).lower())
    for p in parts[:-1]:
        m = MODS.get(p.lower())
        if m is None:
            return None
        mods.add(mod_key.lower() if m == "Mod" else m.lower())
    return (frozenset(mods), parts[-1].lower())


def extent(arg):
    """niri's column width change ("+10%", "-5%", "50%") as Umbriel's fraction, or None."""
    m = re.fullmatch(r"([+-]?)(\d+(?:\.\d+)?)%", arg or "")
    if not m:
        return None
    f = float(m.group(2)) / 100
    if m.group(1):
        return "window-modify-primary-extent %s%g" % (m.group(1), f)
    return "window-set-primary-extent %g" % f


def action(name, args):
    """Umbriel's action for a niri one, or None."""
    m = re.match(r"^focus-(column|window)-(left|right|up|down)$", name)
    if m:
        return "window-focus-" + m.group(2)
    m = re.match(r"^focus-(column|window)-or-monitor-(left|right|up|down)$", name)
    if m:
        return "window-focus-or-output-" + m.group(2)
    m = re.match(r"^focus-window-or-workspace-(up|down)$", name)
    if m:
        return "window-focus-or-workspace-" + m.group(1)
    m = re.match(r"^move-column-(left|right)$", name)
    if m:
        return "column-move-" + m.group(1)
    m = re.match(r"^move-window-(left|right|up|down)$", name)
    if m:
        return "window-move-" + m.group(1)
    m = re.match(r"^move-window-(up|down)-or-to-workspace-(up|down)$", name)
    if m:
        return "window-move-or-workspace-" + m.group(1)
    m = re.match(r"^focus-monitor-(left|right|up|down|next|previous)$", name)
    if m:
        return "output-focus-" + m.group(1)
    m = re.match(r"^move-column-to-monitor-(left|right|up|down)$", name)
    if m:
        return "column-move-to-output-" + m.group(1)
    m = re.match(r"^move-window-to-monitor-(left|right|up|down|next|previous)$", name)
    if m:
        return "window-move-to-output-" + m.group(1)
    m = re.match(r"^move-workspace-to-monitor-(left|right|up|down|next|previous)$", name)
    if m:
        return "workspace-move-to-output-" + m.group(1)
    if name == "focus-workspace" and args and args[0].isdigit() and 1 <= int(args[0]) <= 64:
        return "workspace-switch --index " + args[0]
    if name == "focus-workspace" and args:
        return "workspace-switch " + args[0]
    if name in ("focus-workspace-up", "focus-workspace-down"):
        return "workspace-previous" if name.endswith("up") else "workspace-next"
    if name == "focus-workspace-previous":
        return "workspace-focus-last"
    for niri, ours in (("move-column-to-workspace", "column-move-to-workspace"), ("move-window-to-workspace", "window-move-to-workspace")):
        if name == niri and args and args[0].isdigit() and 1 <= int(args[0]) <= 64:
            return ours + " --index " + args[0]
        if name == niri + "-up":
            return ours + "-previous"
        if name == niri + "-down":
            return ours + "-next"
    if name in ("move-workspace-up", "move-workspace-down"):
        return "workspace-move-" + name.rsplit("-", 1)[1]
    simple = {
        "close-window": "window-close", "fullscreen-window": "window-toggle-fullscreen", "maximize-column": "window-toggle-maximize",
        "maximize-window-to-edges": "window-toggle-maximize-to-edges", "toggle-window-floating": "window-toggle-floating",
        "switch-focus-between-floating-and-tiling": "window-focus-switch-floating", "center-column": "column-center",
        "center-window": "window-center", "center-visible-columns": "column-center",
        "consume-or-expel-window-left": "window-consume-or-expel-left", "consume-or-expel-window-right": "window-consume-or-expel-right",
        "consume-window-into-column": "window-consume-from-right", "expel-window-from-column": "window-consume-or-expel-right",
        "switch-preset-column-width": "window-cycle-primary-extent", "switch-preset-column-width-back": "window-cycle-primary-extent-back",
        "switch-preset-window-height": "window-cycle-secondary-extent", "toggle-column-tabbed-display": "column-toggle-tabbed",
        "toggle-overview": "overview-toggle", "open-overview": "overview-open", "close-overview": "overview-close",
        "focus-column-first": "column-focus-first", "focus-column-last": "column-focus-last",
        "move-column-to-first": "column-move-to-first", "move-column-to-last": "column-move-to-last",
        "focus-window-previous": "window-focus-last", "power-off-monitors": "dpms-off", "power-on-monitors": "dpms-on",
        "toggle-keyboard-shortcuts-inhibit": "shortcuts-inhibit-toggle", "focus-monitor-next": "output-focus-next",
        "focus-monitor-previous": "output-focus-previous",
        "move-column-to-monitor-next": "window-move-to-output-next", "move-column-to-monitor-previous": "window-move-to-output-previous",
        "toggle-windowed-fullscreen": "window-toggle-windowed-fullscreen", "swap-window-left": "window-swap-left", "swap-window-right": "window-swap-right",
        "switch-preset-window-height-back": "window-cycle-secondary-extent-back",
    }
    if name in simple:
        return simple[name]
    if name == "set-column-width" and args:
        return extent(args[0])
    if name == "set-window-height" and args:
        e = extent(args[0])
        return e.replace("primary", "secondary") if e else None
    if name == "switch-layout":
        return "keyboard-layout-next"
    # (Umbriel asks before it quits; Monolith's power menu has Log out among its choices)
    if name == "quit":
        return "spawn " + MONOLITH + " msg toggle power"
    if name == "show-hotkey-overlay":
        return "spawn " + MONOLITH + " msg toggle cheatsheet"
    return None


MONOLITH = "monolith"


def user_keys(path):
    """Your config's own [keybinds] and its mod key."""
    try:
        import tomllib
        with open(path, "rb") as f:
            conf = tomllib.load(f)
    except (OSError, ValueError, ImportError):
        return {}, "Super"
    keys = conf.get("keybinds") if isinstance(conf.get("keybinds"), dict) else {}
    gen = conf.get("general") if isinstance(conf.get("general"), dict) else {}
    return keys, str(gen.get("mod_key", "Super"))


def packaged():
    """The config Umbriel comes with (umbriel_conf.py looks in the same places), or None."""
    exe = shutil.which("umbriel")
    places = [os.path.join(os.path.dirname(os.path.realpath(exe)), "..", "share", "umbriel")] if exe else []
    places += [os.path.join(d, "umbriel") for d in (os.environ.get("XDG_CONFIG_DIRS") or "/etc/xdg").split(":")] + ["/usr/local/share/umbriel", "/usr/share/umbriel"]
    return next((f for f in (os.path.join(p, "config.toml") for p in places) if os.path.isfile(f)), None)


def stock_keys(mod_key="Super"):
    """Umbriel's own keys: {the key as one spelling: (as written, what each version of it does…)}. The
    ones above, and the ones in the config this Umbriel comes with: newer ones (Super and the wheel,
    Super + Alt + Left) were taken for yours, and Monolith's on them never worked."""
    out = {}
    pk = user_keys(packaged())[0] if packaged() else {}
    for k, v in list(DEFAULTS.items()) + list(pk.items()):
        sig = norm(k, mod_key)
        out[sig] = (k,) + (out[sig][1:] if sig in out else ()) + (" ".join(action_of(v).split()),)
    return out


def action_of(v):
    """A keybind's action, whether it's written as a string or as a table."""
    if isinstance(v, dict):
        v = v.get("action", "")
    return " ".join(str(v).split()) if isinstance(v, str) else ""


def stock(chord, v, defaults, mod_key):
    """A key of your config that is Umbriel's own as it comes, or one that starts Noctalia."""
    a = action_of(v)
    d = defaults.get(norm(chord, mod_key))
    return bool(REPLACEABLE.match(a)) or (d is not None and " ".join(a.split()) in d[1:])


def chord_of(key):
    """niri's key ("Mod+Shift+Slash", "Mod+WheelScrollDown") in Umbriel's spelling."""
    parts = key.split("+")
    mods = [MODS.get(p.lower(), p) for p in parts[:-1]]
    last = parts[-1]
    last = WHEEL.get(last.lower(), last)
    return "+".join(mods + [last])


def options(props):
    """niri's bind options that Umbriel has too (allow-when-locked, repeat)."""
    o = {}
    if re.search(r"\ballow-when-locked=true\b", props or ""):
        o["allow_when_locked"] = True
    if re.search(r"\brepeat=false\b", props or ""):
        o["repeat"] = False
    return o


def set_by_you(sig, got, theirs):
    """A shortcut you gave a key yourself in Settings, not one Monolith comes with: in "own" it wins
    over the desktop's own on that key (#143: Super + 1 was refused, whatever it was given)."""
    if theirs is None:
        return False
    return not theirs.get(sig, "").startswith("spawn ") or not re.match(r"^spawn \S*monolith(\s|$)", got)


def translate(path, monolith, mode, mine=None, kept=None, whole=True):
    """The keybinds as JSON has them.

    kept: a list, given the key (as the keymap has it) of every shortcut that made it: Settings shows
    only those, and says so when a new one didn't."""
    global MONOLITH
    MONOLITH = monolith
    yours, mod_key = user_keys(mine) if mine else ({}, "Super")
    defaults = stock_keys(mod_key)
    # (your keys win, but not a key as Umbriel comes with it (a config copied from its packaged one
    # has them all) nor one starting Noctalia: those are Umbriel's, not yours)
    taken = {norm(k, mod_key) for k, v in yours.items() if not stock(k, v, defaults, mod_key)}
    out, seen = {}, set()
    theirs = None
    if mode == "own" and whole and shipped():
        theirs = {norm(k, mod_key): v["action"] if isinstance(v, dict) else v for k, v in translate(shipped(), monolith, "monolith", None, None, False)["keybinds"].items()}
    for key, props, words, raw in niri_binds(path):
        name, args = words[0], words[1:]
        shell = False
        if name in ("spawn", "spawn-sh"):
            cmd = command_of(words, monolith)
            if not cmd:
                continue
            if re.match(r"^\S*monolith desk maximize$", cmd):
                got = "window-toggle-maximize"
            elif "niri msg" in cmd:
                acts = re.findall(r"niri msg action ([a-z-]+)((?: [^;&|]+)?)", cmd)
                got = action(acts[-1][0], acts[-1][1].split()) if acts else None
            else:
                got = "spawn " + cmd
                shell = True
        else:
            got = action(name, args)
        if not got:
            continue
        chord = chord_of(key)
        # (Umbriel takes wheel and mouse keys only with a modifier, and has no word for a mouse's 6th
        # button and on)
        if re.search(r"Mouse\d", chord) or re.search(r"(Wheel|Mouse)", chord) and "+" not in chord:
            continue
        sig = norm(chord, mod_key)
        if sig is None or sig in seen or sig in taken:
            continue
        seen.add(sig)
        if mode == "own":
            # (Monolith's shell keys only; on one of Umbriel's, only where that starts Noctalia)
            if not shell:
                continue
            d = defaults.get(sig)
            if d and not REPLACEABLE.match(d[1]) and not set_by_you(sig, got, theirs):
                continue
            if d:
                chord = d[0]
        if kept is not None:
            kept.append(key)
        o = options(props)
        out[chord] = dict(action=got, **o) if o else got
    # (Umbriel's Super tap opens Noctalia's launcher: Monolith's, unless your config says)
    if mode == "own" or not any(norm(k, mod_key) == norm("Mod", mod_key) for k in out):
        sig = norm("Mod", mod_key)
        if sig not in taken and sig not in seen:
            out["Mod"] = "spawn " + monolith + " msg toggle launcher"
    # Alt+Tab: Umbriel has no window switcher, so Monolith's (the card Hyprland has: every window,
    # most recent first; letting go of Alt goes to the one picked). A key of yours there stays
    for chord, word in (("Alt+Tab", "alttab"), ("Alt+Shift+Tab", "alttab back")):
        sig = norm(chord, mod_key)
        if sig is not None and sig not in taken and sig not in seen:
            seen.add(sig)
            out[chord] = "spawn %s msg %s" % (monolith, word)
    # (a key Monolith's keymap has, but yours no longer (taken away in Settings): Umbriel's own there
    # is off too, or the key would go on doing something)
    gone = []
    if whole and shipped() and mode == "monolith":
        ours = translate(shipped(), monolith, mode, mine, None, False)["keybinds"]
        gone = [k for k in ours if norm(k, mod_key) not in seen]
    return {"keybinds": out, "gone": gone}


if __name__ == "__main__":
    if len(sys.argv) < 4 or sys.argv[3] not in ("monolith", "own"):
        sys.exit(__doc__)
    print(json.dumps(translate(sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4] if len(sys.argv) > 4 else None), indent=1))
