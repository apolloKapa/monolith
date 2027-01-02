#!/usr/bin/env python3
"""Monolith's niri keybinds as DriftWM keybindings ("mod+shift+x" = "action").

    drift_keys.py <niri keybinds.kdl> <monolith command path> <monolith|own> [your config.toml]

Prints JSON: {"keybindings": {trigger: action}, "env": {name: value}}.

DriftWM's own keys stay in both modes (its zoom, panning, bookmarks: what a canvas needs), and a
key in your own config always wins.
  monolith  Monolith's layout, the same as on niri, over DriftWM's: where both bind a key, Monolith's
            does it. niri's actions become DriftWM's nearest (workspaces are bookmarks, columns
            windows); ones with no counterpart (column presets, tabs) are left out, and DriftWM's own
            stays on that key.
  own       DriftWM's keys as they are. Monolith only adds its shell's keys (launcher, panels,
            Settings, screenshots…) on keys DriftWM and you leave free, and takes over the few of
            DriftWM's that start a program Monolith has its own of: the lock, the volume,
            brightness and media keys, Print. Its launcher key opens Monolith's ($LAUNCHER).
"""
import json
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hypr_keys import niri_binds, command_of, shipped  # noqa: E402

# DriftWM 0.22's own keybindings (config.reference.toml)
DEFAULTS = {
    "mod+return": "exec-terminal", "mod+d": "exec-launcher", "mod+q": "close-window", "mod+shift+q": "suspend-window",
    "mod+f": "toggle-fullscreen", "mod+m": "fit-window-snapped", "mod+shift+m": "fit-window", "mod+t": "toggle-pin-to-screen",
    "mod+c": "center-window", "mod+x": "focus-center", "mod+a": "home-toggle",
    "mod+up": "focus-nearest up", "mod+down": "focus-nearest down", "mod+left": "focus-nearest left", "mod+right": "focus-nearest right",
    "mod+shift+up": "move-to-snap up", "mod+shift+down": "move-to-snap down", "mod+shift+left": "move-to-snap left", "mod+shift+right": "move-to-snap right",
    "mod+ctrl+up": "pan-viewport up", "mod+ctrl+down": "pan-viewport down", "mod+ctrl+left": "pan-viewport left", "mod+ctrl+right": "pan-viewport right",
    "alt+tab": "cycle-windows forward", "alt+shift+tab": "cycle-windows backward",
    "mod+equal": "zoom-in", "mod+minus": "zoom-out", "mod+0": "zoom-reset", "mod+w": "zoom-to-fit", "mod+shift+w": "zoom-to-fit-snapped",
    "mod+1": "go-to-bookmark 1", "mod+2": "go-to-bookmark 2", "mod+3": "go-to-bookmark 3", "mod+4": "go-to-bookmark 4",
    "mod+shift+1": "set-bookmark 1", "mod+shift+2": "set-bookmark 2", "mod+shift+3": "set-bookmark 3", "mod+shift+4": "set-bookmark 4",
    "mod+alt+up": "send-to-output up", "mod+alt+down": "send-to-output down", "mod+alt+left": "send-to-output left", "mod+alt+right": "send-to-output right",
    "mod+l": "spawn swaylock -f -c 000000 -kl", "mod+ctrl+shift+q": "quit",
    "XF86AudioRaiseVolume": "spawn wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%+", "XF86AudioLowerVolume": "spawn wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%-",
    "XF86AudioMute": "spawn wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle", "XF86MonBrightnessUp": "spawn brightnessctl set +5%",
    "XF86MonBrightnessDown": "spawn brightnessctl set 5%-", "XF86AudioPlay": "spawn playerctl play-pause", "XF86AudioPause": "spawn playerctl play-pause",
    "XF86AudioNext": "spawn playerctl next", "XF86AudioPrev": "spawn playerctl previous", "XF86AudioStop": "spawn playerctl stop",
    "Print": "spawn grim - | wl-copy", "shift+Print": 'spawn grim -g "$(slurp -d)" - | wl-copy',
}

# Ones 0.25 has as well (drift_conf.py hold)
LATER = ("ctrl+Print", "mod+ctrl+shift+up", "mod+ctrl+shift+down", "mod+ctrl+shift+left", "mod+ctrl+shift+right")

# DriftWM's keys that start a program Monolith has its own of: Monolith's takes them over in "own".
# (Its launcher key stays its own: $LAUNCHER makes it open Monolith's launcher)
REPLACEABLE = re.compile(r"^spawn (swaylock|wpctl|brightnessctl|playerctl|grim)\b")

MODS = {"mod": "mod", "super": "super", "logo": "super", "ctrl": "ctrl", "control": "ctrl", "shift": "shift", "alt": "alt", "mod3": "mod3"}


def norm(trigger, mod_key="super"):
    """A trigger as one spelling: (frozenset of modifiers, key in lower case); "mod" is mod_key."""
    parts = [p.strip() for p in trigger.split("+") if p.strip()]
    if not parts:
        return None
    mods = set()
    for p in parts[:-1]:
        m = MODS.get(p.lower())
        if m is None:
            return None
        mods.add(mod_key if m == "mod" else m)
    return (frozenset(mods), parts[-1].lower())


def typing_alone(parts):
    """A niri key ("Shift+Space", "Return") that is a typing key with no Super, Ctrl or Alt.
    F-keys, Print, Pause, media keys can be shortcuts alone (keys.py's alone_ok)."""
    k = parts[-1]
    if any(p.lower() in ("mod", "super", "logo", "ctrl", "control", "alt") for p in parts[:-1]):
        return False
    return not (k.startswith("XF86") or k in ("Print", "Pause", "Scroll_Lock", "Menu", "Help", "Cancel") or re.fullmatch(r"F[0-9]+", k))


def action(name, args):
    """DriftWM's action for a niri one, or None."""
    m = re.match(r"^focus-(column|window)-(left|right|up|down)$", name)
    if m:
        return "focus-nearest " + m.group(2)
    m = re.match(r"^move-(column|window)-(left|right|up|down)$", name)
    if m:
        return "move-to-snap " + m.group(2)
    m = re.match(r"^focus-monitor-(left|right|up|down)$", name)
    if m:
        return "send-cursor-to-output " + m.group(1)
    m = re.match(r"^move-(column|window)-to-monitor-(left|right|up|down)$", name)
    if m:
        return "send-to-output " + m.group(2)
    # (workspaces are bookmarks: 1-9, the ones a key can name)
    if name == "focus-workspace" and args and args[0].isdigit() and 1 <= int(args[0]) <= 9:
        return "go-to-bookmark " + args[0]
    if name in ("move-column-to-workspace", "move-window-to-workspace") and args and args[0].isdigit() and 1 <= int(args[0]) <= 9:
        return "move-to-bookmark " + args[0]
    if name == "close-window":
        return "close-window"
    if name == "fullscreen-window":
        return "toggle-fullscreen"
    if name == "maximize-column":
        return "fit-window"
    if name == "expand-column-to-available-width":
        return "fill-window"
    if name in ("center-column", "center-visible-columns"):
        return "center-window"
    if name == "switch-layout":
        return "switch-layout " + (args[0] if args else "next")
    # (niri asks before it quits; DriftWM's quit is at once, so one slip of Super+M ended the
    # session, back at the login screen. Monolith's power menu asks: Log out is one of its choices)
    if name == "quit":
        return "spawn " + MONOLITH + " msg toggle power"
    # (niri's overview: the whole canvas at once)
    if name == "toggle-overview":
        return "zoom-to-fit"
    if name == "show-hotkey-overlay":
        return "spawn " + MONOLITH + " msg toggle cheatsheet"
    return None


MONOLITH = "monolith"


def user_keys(path):
    """Your config's own [keybindings] and its mod_key."""
    try:
        import tomllib
        with open(path, "rb") as f:
            conf = tomllib.load(f)
    except (OSError, ValueError, ImportError):
        return {}, "super"
    keys = conf.get("keybindings") if isinstance(conf.get("keybindings"), dict) else {}
    return {k: v for k, v in keys.items() if isinstance(v, str)}, str(conf.get("mod_key", "super"))


def set_by_you(sig, got, theirs):
    """A shortcut you gave a key yourself in Settings, not one Monolith comes with: in "own" it wins
    over the desktop's own on that key (#143: Super + 1 was refused, whatever it was given)."""
    if theirs is None:
        return False
    return not theirs.get(sig, "").startswith("spawn ") or not re.match(r"^spawn \S*monolith(\s|$)", got)


def translate(path, monolith, mode, mine=None, kept=None, whole=True):
    """The keybindings as JSON has them.

    kept: a list, given the key (as the keymap has it) of every shortcut that made it: Settings shows
    only those, and says so when a new one didn't."""
    global MONOLITH
    MONOLITH = monolith
    yours, mod_key = user_keys(mine) if mine else ({}, "super")
    taken = {norm(k, mod_key) for k in yours}
    defaults = {norm(k, mod_key): (k, v) for k, v in DEFAULTS.items()}
    out, seen = {}, set()
    theirs = None
    if mode == "own" and whole and shipped():
        theirs = {norm(k, mod_key): v for k, v in translate(shipped(), monolith, "monolith", None, None, False)["keybindings"].items()}
    for key, props, words, raw in niri_binds(path):
        name, args = words[0], words[1:]
        shell = False
        if name in ("spawn", "spawn-sh"):
            cmd = command_of(words, monolith)
            if not cmd:
                continue
            if re.match(r"^\S*monolith desk maximize$", cmd):
                got = "fit-window"
            elif "niri msg" in cmd:
                acts = re.findall(r"niri msg action ([a-z-]+)", cmd)
                got = action(acts[-1], []) if acts else None
            else:
                got = "spawn " + cmd
                shell = True
        else:
            got = action(name, args)
        if not got or "Wheel" in key or "Mouse" in key:
            continue
        parts = key.split("+")
        # (niri's "Mod" is Super, as Settings shows it: written "mod" it became Alt with your
        # config's mod_key = "alt", and Monolith's keys, Super + Space too, did nothing)
        trigger = "+".join([("super" if p.lower() == "mod" else p.lower()) if p.lower() in MODS else p for p in parts[:-1]] + [parts[-1]])
        # (a key used for typing with no Super, Ctrl or Alt: never DriftWM's to take from every app.
        # Settings once saved such a key (Enter, Space) and it opened the shortcut's app instead)
        if typing_alone(parts):
            continue
        sig = norm(trigger, mod_key)
        if sig is None or sig in seen or sig in taken:
            continue
        seen.add(sig)
        if mode == "own":
            # (Monolith's shell keys only; on a key of DriftWM's, only where that starts a program
            # Monolith has its own of)
            if not shell:
                continue
            d = defaults.get(sig)
            if d and not REPLACEABLE.match(d[1]) and not set_by_you(sig, got, theirs):
                continue
            if d:
                trigger = d[0]
        if kept is not None:
            kept.append(key)
        out[trigger] = got
        # (Print with Alt is another key to DriftWM: the keyboard's old SysRq. Alt + Print, a screenshot
        # to draw on, did nothing)
        if parts[-1].lower() == "print" and "alt" in trigger.lower().split("+"):
            out[trigger.rsplit("+", 1)[0] + "+Sys_Req"] = got
    env = {}
    if mode == "own":
        env["LAUNCHER"] = monolith + " msg toggle launcher"
    # (a key Monolith's keymap has, but yours no longer (taken away in Settings): DriftWM's own there
    # is off too, or the key would go on doing something)
    gone = []
    if whole and shipped() and mode == "monolith":
        ours = translate(shipped(), monolith, mode, mine, None, False)["keybindings"]
        gone = [k for k in ours if norm(k, mod_key) not in seen]
        gone = [k for k in gone if norm(k, mod_key) in defaults]
        out.update({k: "none" for k in gone})
    return {"keybindings": out, "env": env, "gone": gone}


if __name__ == "__main__":
    if len(sys.argv) < 4 or sys.argv[3] not in ("monolith", "own"):
        sys.exit(__doc__)
    print(json.dumps(translate(sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4] if len(sys.argv) > 4 else None), indent=1))
