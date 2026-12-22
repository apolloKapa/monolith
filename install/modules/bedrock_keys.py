#!/usr/bin/env python3
"""Monolith's niri keybinds as Bedrock's, written to ~/.config/bedrock/monolith.toml.

    bedrock_keys.py [niri keybinds.kdl] [monolith command path]   (prints what it wrote)
    bedrock_keys.py --print …                                     (prints it, writes nothing)

Bedrock (Monolith's own compositor) reads monolith.toml beneath your config.toml: its own keys
first, then Monolith's from here over them, then your config.toml's [keybinds] over both. So
Monolith's shell keys (launcher, Settings, panels, screenshots, volume…) work as on niri, and the
niri window actions Bedrock has (focus, move, workspaces, fullscreen, float, close) do its own.
Bedrock's Super+Alt+P (the mode) stays unless the keymap takes it (its Super+Shift+P is the keymap's
"screens off").
"""
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hypr_keys import niri_binds, command_of  # noqa: E402

HOME = os.path.expanduser("~")
CONF = os.environ.get("XDG_CONFIG_HOME") or os.path.join(HOME, ".config")
HERE = os.path.dirname(os.path.abspath(__file__))

# niri's actions as Bedrock's (the ones it has a match for; the rest are left out)
SIMPLE = {
    "close-window": "close", "fullscreen-window": "fullscreen", "toggle-window-floating": "float",
    "quit": "quit", "switch-preset-column-width": "width-next", "maximize-column": "maximize",
    "focus-column-left": "focus left", "focus-column-right": "focus right",
    "focus-window-up": "focus up", "focus-window-down": "focus down",
    "focus-window-or-workspace-up": "focus up", "focus-window-or-workspace-down": "focus down",
    "move-column-left": "move left", "move-column-right": "move right",
    "move-window-up": "move up", "move-window-down": "move down",
    "move-window-up-or-to-workspace-up": "move up", "move-window-down-or-to-workspace-down": "move down",
    "power-off-monitors": "dpms-off",
    # (screens: niri's monitor actions as Bedrock's)
    "focus-monitor-left": "focus-screen left", "focus-monitor-right": "focus-screen right",
    "focus-monitor-up": "focus-screen up", "focus-monitor-down": "focus-screen down",
    "focus-monitor-next": "focus-screen next", "focus-monitor-previous": "focus-screen prev",
    "move-column-to-monitor-left": "move-to-screen left", "move-column-to-monitor-right": "move-to-screen right",
    "move-column-to-monitor-up": "move-to-screen up", "move-column-to-monitor-down": "move-to-screen down",
    "move-window-to-monitor-left": "move-to-screen left", "move-window-to-monitor-right": "move-to-screen right",
    "move-window-to-monitor-up": "move-to-screen up", "move-window-to-monitor-down": "move-to-screen down",
    "move-column-to-monitor-next": "move-to-screen next", "move-window-to-monitor-next": "move-to-screen next",
}

MODS = {"mod": "Super", "super": "Super", "ctrl": "Ctrl", "control": "Ctrl", "shift": "Shift", "alt": "Alt"}


def keymap():
    """Monolith's niri keymap: niri's own (Settings' changes are in it), else the one it ships."""
    for f in (os.path.join(CONF, "niri", "config", "keybinds.kdl"),
              os.path.join(HERE, "..", "niri-keybinds.kdl"),
              # (the installed copy before the repo's: on the BSDs it's the one with their volume keys)
              os.path.join(HOME, ".local", "share", "monolith", "install", "niri-keybinds.kdl"),
              os.path.join(HERE, "..", "..", "config", "niri", "config", "keybinds.kdl")):
        if os.path.isfile(f):
            return os.path.normpath(f)
    return None


def chord(key):
    """niri's "Mod+Shift+X" as Bedrock's "Super+Shift+X"; None for what Bedrock can't bind (wheel)."""
    parts = [p for p in key.split("+") if p]
    if not parts or "wheel" in parts[-1].lower() or "touchpad" in parts[-1].lower():
        return None
    mods = []
    for p in parts[:-1]:
        m = MODS.get(p.lower())
        if not m:
            return None
        mods.append(m)
    return "+".join(mods + [parts[-1]])


def action(words, monolith):
    name, args = words[0], words[1:]
    if name in ("spawn", "spawn-sh"):
        cmd = command_of(words, monolith)
        # (Super+T, maximise: Bedrock's own. The shell's way is niri's and Hyprland's, and did
        # nothing here)
        if cmd and re.search(r"(^|/)monolith desk maximi[sz]e$", cmd.strip()):
            return "maximize"
        return "spawn " + cmd if cmd else None
    if name == "focus-workspace" and args and args[0].isdigit():
        return "workspace " + args[0]
    if name in ("move-column-to-workspace", "move-window-to-workspace") and args and args[0].isdigit():
        return "move-to-workspace " + args[0]
    return SIMPLE.get(name)


def build(path, monolith):
    lines, seen = [], set()
    for key, _props, words, _raw in niri_binds(path):
        c = chord(key)
        a = action(words, monolith)
        if not c or not a or c.lower() in seen:
            continue
        seen.add(c.lower())
        lines.append('"%s" = "%s"' % (c, a.replace("\\", "\\\\").replace('"', '\\"')))
    # Alt+Tab: Monolith's card (each window's picture, its icon and title; Bedrock draws the
    # pictures, IPC window-shot). It takes the keyboard and sees Alt let go itself; a quick tap
    # goes straight back to the window before. Was Bedrock's cycle-windows, with no card. Yours wins
    mono = monolith if monolith == "monolith" else command_of(["spawn", monolith], monolith) or "monolith"
    for c, act in (("Alt+Tab", "spawn %s msg alttab" % mono), ("Alt+Shift+Tab", "spawn %s msg alttab back" % mono)):
        if c.lower() not in seen:
            seen.add(c.lower())
            lines.append('"%s" = "%s"' % (c, act))
    # Super tapped alone (pressed and let go, nothing else between): Monolith's launcher (the start
    # menu in Desktop mode), as on KDE and Umbriel; Bedrock acts on it in Desktop mode only.
    # Every Super+key stays as it is
    if "super" not in seen:
        seen.add("super")
        lines.append('"Super" = "spawn %s msg toggle launcher"' % (monolith if monolith == "monolith" else command_of(["spawn", monolith], monolith) or "monolith"))
    return ("# Monolith's keys for Bedrock, made from its niri keymap (%s) by bedrock_keys.py.\n"
            "# Made again at each login: put your own in config.toml's [keybinds], they win.\n\n"
            "[keybinds]\n" % path) + "\n".join(lines) + "\n"


def main():
    args = [a for a in sys.argv[1:] if a != "--print"]
    path = args[0] if args else keymap()
    if not path:
        print("no Monolith keymap found", file=sys.stderr)
        return 1
    mono = args[1] if len(args) > 1 else "monolith"
    text = build(path, mono)
    if "--print" in sys.argv:
        sys.stdout.write(text)
        return 0
    # (Bedrock's folder as Bedrock finds it: an XDG_CONFIG_HOME not named from the root counts as
    # not set (#1004))
    out = os.path.join(CONF if os.path.isabs(CONF) else os.path.join(HOME, ".config"), "bedrock", "monolith.toml")
    os.makedirs(os.path.dirname(out), exist_ok=True)
    old = open(out).read() if os.path.isfile(out) else None
    if old != text:
        with open(out + ".new", "w") as f:
            f.write(text)
        os.replace(out + ".new", out)
    print(out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
