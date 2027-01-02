#!/usr/bin/env python3
"""Monolith's niri keybinds as sway bindsym lines.

    sway_keys.py <niri keybinds.kdl> <monolith command path> <monolith|own> [your sway config]

Prints the lines of keys.conf (loaded last, so a key here is the one sway uses).

  monolith  Monolith's layout, the same as on niri: niri's actions become sway's nearest (columns
            are containers, workspaces sway's numbered ones); ones with no counterpart (column
            presets, tabs, the overview) are left out, and sway's own stays on that key. Keys in
            your config that Monolith's layout doesn't use stay as they are.
  own       your sway keys as they are. Monolith only adds its shell's keys (launcher, panels,
            Settings, screenshots…) on keys you leave free, and takes over the few of yours that
            start a program Monolith has its own of: the lock, the menu, the volume, brightness and
            media keys, Print.
"""
import glob
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hypr_keys import niri_binds, command_of  # noqa: E402

MODS = {"mod": "Mod4", "super": "Mod4", "win": "Mod4", "mod4": "Mod4", "logo": "Mod4", "alt": "Mod1", "mod1": "Mod1",
        "ctrl": "Ctrl", "control": "Ctrl", "shift": "Shift", "mod5": "Mod5", "iso_level3_shift": "Mod5"}

# what Monolith takes over in "own" mode: a key of yours that starts one of these
REPLACEABLE = re.compile(r"^exec(_always)?\s+(--no-startup-id\s+)?(\S*/)?(swaylock|wpctl|pactl|pamixer|brightnessctl|light|playerctl|grim|swaynag)\b")
# (and a key of yours that opens a menu of apps: it opens Monolith's launcher)
MENU = re.compile(r"^exec(_always)?\s+(--no-startup-id\s+)?(\S*/)?(dmenu\S*|wmenu\S*|bemenu\S*|wofi|rofi|fuzzel|tofi|\$menu)\b")

DIRS = ("left", "right", "up", "down")


def action(name, args):
    """sway's command for a niri action, or None."""
    m = re.match(r"^focus-(column|window)-(left|right|up|down)$", name)
    if m:
        return "focus " + m.group(2)
    m = re.match(r"^focus-(column|window)-or-monitor-(left|right|up|down)$", name)
    if m:
        return "focus " + m.group(2)
    m = re.match(r"^move-(column|window)-(left|right|up|down)$", name)
    if m:
        return "move " + m.group(2)
    m = re.match(r"^move-workspace-to-monitor-(left|right|up|down)$", name)
    if m:
        return "move workspace to output " + m.group(1)
    if name == "focus-workspace-previous":
        return "workspace back_and_forth"
    m = re.match(r"^focus-monitor-(left|right|up|down)$", name)
    if m:
        return "focus output " + m.group(1)
    m = re.match(r"^move-(column|window)-to-monitor-(left|right|up|down)$", name)
    if m:
        return "move container to output " + m.group(2) + "; focus output " + m.group(2)
    if name == "focus-workspace" and args and args[0].isdigit():
        return "workspace number " + args[0]
    if name in ("move-column-to-workspace", "move-window-to-workspace") and args and args[0].isdigit():
        return "move container to workspace number " + args[0]
    if name == "focus-workspace-down":
        return "workspace next_on_output"
    if name == "focus-workspace-up":
        return "workspace prev_on_output"
    if name in ("move-column-to-workspace-down", "move-window-to-workspace-down"):
        return "move container to workspace next_on_output; workspace next_on_output"
    if name in ("move-column-to-workspace-up", "move-window-to-workspace-up"):
        return "move container to workspace prev_on_output; workspace prev_on_output"
    if name == "close-window":
        return "kill"
    if name in ("fullscreen-window", "maximize-column"):
        return "fullscreen toggle"
    if name in ("toggle-window-floating", "switch-focus-between-floating-and-tiling"):
        return "floating toggle" if name == "toggle-window-floating" else "focus mode_toggle"
    if name == "switch-layout":
        return "input type:keyboard xkb_switch_layout " + (args[0] if args else "next")
    if name == "quit":
        return "exit"
    if name == "set-column-width" and args:
        m = re.match(r"^([+-])(\d+)%$", args[0])
        if m:
            return "resize %s width %s ppt" % ("grow" if m.group(1) == "+" else "shrink", m.group(2))
    if name == "set-window-height" and args:
        m = re.match(r"^([+-])(\d+)%$", args[0])
        if m:
            return "resize %s height %s ppt" % ("grow" if m.group(1) == "+" else "shrink", m.group(2))
    if name in ("consume-window-into-column", "consume-or-expel-window-left"):
        return "splitv"
    if name == "toggle-column-tabbed-display":
        return "layout toggle tabbed split"
    if name == "show-hotkey-overlay":
        return "exec " + MONOLITH + " msg toggle cheatsheet"
    if name == "power-off-monitors":
        return "output * power off"
    return None


MONOLITH = "monolith"


# a mouse's other buttons, as sway numbers them, and the three after those by Linux's names
BUTTON = {"MouseMiddle": "button2", "MouseBack": "button8", "MouseForward": "button9",
          "Mouse6": "BTN_FORWARD", "Mouse7": "BTN_BACK", "Mouse8": "BTN_TASK"}


def trigger(key):
    """niri's "Mod+Shift+Slash" as sway's "Mod4+Shift+slash" (None: a key sway can't bind: the wheel)."""
    parts = key.split("+")
    if any(p.startswith("Wheel") or p.startswith("Touchpad") or (p.startswith("Mouse") and p not in BUTTON) for p in parts):
        return None
    mods = []
    for p in parts[:-1]:
        m = MODS.get(p.lower())
        if m is None:
            return None
        if m not in mods:
            mods.append(m)
    k = BUTTON.get(parts[-1], parts[-1])
    # (one letter: sway's keysyms are lower case for letters; names (Return, XF86…) as they are)
    if len(k) == 1:
        k = k.lower()
    return "+".join(mods + [k])


def sig(t):
    """A trigger as one spelling, to compare: (modifiers, key in lower case)."""
    parts = t.split("+")
    return (frozenset(MODS.get(p.lower(), p) for p in parts[:-1]), parts[-1].lower())


def config_lines(path, seen=None):
    """Your sway config's lines, its includes followed (their globs, ~ and $variables filled in)."""
    seen = seen if seen is not None else set()
    path = os.path.realpath(path)
    if path in seen or not os.path.isfile(path):
        return []
    seen.add(path)
    out, variables = [], {}
    try:
        text = open(path, encoding="utf-8", errors="replace").read()
    except OSError:
        return []
    for line in text.replace("\\\n", " ").splitlines():
        s = line.strip()
        m = re.match(r"^set\s+(\$\S+)\s+(.+)$", s)
        if m:
            variables[m.group(1)] = m.group(2).strip()
        m = re.match(r"^include\s+(.+)$", s)
        if m:
            pat = m.group(1).strip().strip('"')
            for k in sorted(variables, key=len, reverse=True):
                pat = pat.replace(k, variables[k])
            pat = os.path.expanduser(pat)
            if not os.path.isabs(pat):
                pat = os.path.join(os.path.dirname(path), pat)
            # (Monolith's own part: never counted as yours)
            if "/monolith/" in pat:
                continue
            for f in sorted(glob.glob(pat)):
                out += config_lines(f, seen)
            continue
        out.append(s)
    return out


def user_keys(path):
    """The keys your config binds: {signature: (command, trigger as written)}."""
    lines = config_lines(path) if path else []
    from sway_conf import braces
    variables = {}
    keys = {}
    depth = 0
    for s in lines:
        # (a mode "…" { } block's keys work only in that mode: a plain D in one opened the launcher everywhere)
        if depth or (s.endswith("{") and not s.startswith("#")):
            depth = max(0, depth + braces(s))
            continue
        m = re.match(r"^set\s+(\$\S+)\s+(.+)$", s)
        if m:
            variables[m.group(1)] = m.group(2).strip()
            continue
        m = re.match(r"^bindsym\s+((?:--\S+\s+)*)(\S+)\s+(.+)$", s)
        if not m:
            continue
        t, cmd = m.group(2), m.group(3).strip()
        for k in sorted(variables, key=len, reverse=True):
            t = t.replace(k, variables[k])
        keys[sig(t)] = (cmd, t)
    return keys


def translate(path, monolith, mode, mine=None, kept=None):
    """sway's bindsym lines.

    kept: a list, given the key (as the keymap has it) of every shortcut that made it: Settings shows
    only those, and says so when a new one didn't."""
    global MONOLITH
    MONOLITH = monolith
    yours = user_keys(mine)
    out, seen = [], set()
    if mode == "own":
        for s, (cmd, t) in yours.items():
            if MENU.match(cmd):
                out.append("bindsym %s exec %s msg toggle launcher" % (t, monolith))
                seen.add(s)
    for key, props, words, raw in niri_binds(path):
        name, args = words[0], words[1:]
        shell = False
        if name in ("spawn", "spawn-sh"):
            cmd = command_of(words, monolith)
            if not cmd:
                continue
            if re.match(r"^\S*monolith desk maximize$", cmd):
                got = "fullscreen toggle"
            elif "niri msg" in cmd:
                acts = re.findall(r"niri msg action ([a-z-]+)", cmd)
                got = action(acts[-1], []) if acts else None
            else:
                # (apps from the keys take qt6ct's look: sway can't set it for what it starts)
                got = "exec " + (cmd if re.match(r"^\S*monolith\b", cmd) or "QT_QPA_PLATFORMTHEME" in cmd else "env QT_QPA_PLATFORMTHEME=qt6ct " + cmd)
                shell = True
        else:
            got = action(name, args)
        t = trigger(key)
        if not got or not t:
            continue
        s = sig(t)
        if s in seen:
            continue
        seen.add(s)
        if mode == "own":
            if not shell:
                continue
            had = yours.get(s)
            if had is not None and not REPLACEABLE.match(had[0]):
                continue
        if kept is not None:
            kept.append(key)
        flags = []
        if re.search(r"allow-when-locked\s*=\s*true", props or ""):
            flags.append("--locked")
        if re.search(r"repeat\s*=\s*false", props or ""):
            flags.append("--no-repeat")
        # (a mouse button: anywhere on the window, not on its title bar alone)
        if "button" in t or "BTN_" in t:
            flags.append("--whole-window")
        out.append("bindsym %s%s %s" % ("".join(f + " " for f in flags), t, got))
    # Alt+Tab: sway has no window switcher, so Monolith's (the card Hyprland has: every window,
    # most recent first; letting go of Alt goes to the one picked). A key of yours there stays
    for t, word in (("Mod1+Tab", "alttab"), ("Mod1+Shift+Tab", "alttab back")):
        s = sig(t)
        if s not in seen and s not in yours:
            seen.add(s)
            out.append("bindsym %s exec %s msg %s" % (t, monolith, word))
    return out


if __name__ == "__main__":
    if len(sys.argv) < 4 or sys.argv[3] not in ("monolith", "own"):
        sys.exit(__doc__)
    print("\n".join(translate(sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4] if len(sys.argv) > 4 else None)))
