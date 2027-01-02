#!/usr/bin/env python3
"""Monolith's niri keybinds as mango binds, so mango gets the same key layout.

    mango_keys.py <niri keybinds.kdl> <monolith command path> [your config files…]

Prints mango config lines (bind=, bindl=, axisbind=, mousebind=). Each niri action becomes mango's
nearest one: niri's workspaces are mango's tags (1-9; niri's workspace 10 has none), columns are
windows. Actions with no mango counterpart (column presets, tabbed columns) are left out, and so is a key
bound in my-keys.conf (mango takes two binds of one key as a conflict: yours wins).
"""
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hypr_keys import niri_binds, command_of  # noqa: E402

MODS = {"mod": "SUPER", "super": "SUPER", "win": "SUPER", "logo": "SUPER", "ctrl": "CTRL", "control": "CTRL", "shift": "SHIFT", "alt": "ALT"}
# niri's key names as xkb's (mango finds a key by its xkb name)
KEYS = {"Slash": "slash", "Comma": "comma", "Period": "period", "Minus": "minus", "Equal": "equal",
        "BracketLeft": "bracketleft", "BracketRight": "bracketright", "Space": "space", "Tab": "Tab",
        "Semicolon": "semicolon", "Apostrophe": "apostrophe", "Grave": "grave", "Backslash": "backslash"}
WHEEL = {"WheelScrollDown": "DOWN", "WheelScrollUp": "UP", "WheelScrollLeft": "LEFT", "WheelScrollRight": "RIGHT"}
# a mouse's other buttons (mousebind=): the ones mango has a word for
BUTTON = {"MouseMiddle": "btn_middle", "MouseBack": "btn_side", "MouseForward": "btn_extra",
          "Mouse6": "btn_forward", "Mouse7": "btn_back", "Mouse8": "btn_task"}


def action(name, args):
    """mango's dispatcher and its parameters ("focusdir,left") for a niri action, or None."""
    m = re.match(r"^(focus|move)-(column|window)-(left|right|up|down)$", name)
    if m:
        return ("focusdir," if m.group(1) == "focus" else "exchange_client,") + m.group(3)
    m = re.match(r"^focus-monitor-(left|right|up|down|next|previous)$", name)
    if m:
        return "focusmon," + m.group(1).replace("previous", "prev")
    m = re.match(r"^move-(column|window)-to-monitor-(left|right|up|down)$", name)
    if m:
        return "tagmon," + m.group(2)
    own = {"focus-window-previous": "focuslast", "focus-workspace-previous": "view,-1", "switch-preset-column-width": "switch_proportion_preset",
           "center-window": "centerwin", "toggle-windowed-fullscreen": "togglefakefullscreen"}.get(name)
    if own:
        return own
    # (a number is the screen's own Nth workspace, as on niri: mango's tags are each screen's own)
    if name == "focus-workspace" and args and args[0].isdigit() and 1 <= int(args[0]) <= 9:
        return "view," + args[0]
    if name in ("move-column-to-workspace", "move-window-to-workspace") and args and args[0].isdigit() and 1 <= int(args[0]) <= 9:
        return "tag," + args[0]
    # (the next / previous tag, empty ones too, as niri's workspaces up and down)
    if name == "focus-workspace-down":
        return "viewtoright"
    if name == "focus-workspace-up":
        return "viewtoleft"
    if name in ("move-column-to-workspace-down", "move-window-to-workspace-down"):
        return "tagtoright"
    if name in ("move-column-to-workspace-up", "move-window-to-workspace-up"):
        return "tagtoleft"
    if name == "close-window":
        return "killclient"
    if name == "toggle-window-floating":
        return "togglefloating"
    if name == "fullscreen-window":
        return "togglefullscreen"
    if name in ("maximize-column", "expand-column-to-available-width"):
        return "togglemaximizescreen"
    if name in ("center-column", "center-visible-columns"):
        return "centerwin"
    if name in ("set-column-width", "set-window-height") and args:
        m = re.match(r"^([+-])(\d+)%$", args[0].strip('"'))
        if not m:
            return None
        px = (1 if m.group(1) == "+" else -1) * int(m.group(2)) * 10
        x, y = (px, 0) if name == "set-column-width" else (0, px)
        return "resizewin,%+d,%+d" % (x, y)
    if name == "switch-layout":
        return "switch_keyboard_layout"
    # (niri asks before it quits; mango's quit is at once, so one slip of Super+M ended the
    # session and every app in it. Monolith's power menu asks: Log out is one of its choices)
    if name == "quit":
        return "spawn," + MONOLITH + " msg toggle power"
    # niri's own windows: mango's overview, Monolith's cheat sheet
    if name == "toggle-overview":
        return "toggleoverview"
    if name == "show-hotkey-overlay":
        return "spawn," + MONOLITH + " msg toggle cheatsheet"
    return None


MONOLITH = "monolith"


def spawn(cmd):
    """A command line as mango runs it: plainly (spawn), or through a shell when it needs one.
    (A comma ends a bind's command in mango's config: such a command goes through sh, quoted)"""
    # (one of mango's own actions, as Settings writes it: niri has no word for it)
    m = re.fullmatch(r"mmsg dispatch ([a-z_]+(?:,[a-z_0-9+-]+)?)", cmd.strip())
    if m:
        return m.group(1)
    if "," in cmd:
        return None
    if re.search(r"[|;&<>$`*?(){}\"']", cmd):
        return "spawn_shell," + cmd
    return "spawn," + cmd


def taken(path):
    """The keys a mango config binds itself: {(frozenset(mods), key)}"""
    out = set()
    try:
        lines = open(path, encoding="utf-8", errors="replace").read().split("\n")
    except OSError:
        return out
    wheel = {v.lower(): k.lower() for k, v in WHEEL.items()}
    if path.endswith(".toml"):
        # (mango's TOML format: tables [bind.default], [mousebind.default]… of "MODS+key" = "action")
        sec = ""
        for line in lines:
            m = re.match(r"^\s*\[+\s*([^\]\s]+)\s*\]+", line)
            if m:
                sec = m.group(1).split(".")[0]
                continue
            m = re.match(r"""^\s*["']?([^"'=#]+?)["']?\s*=""", line)
            if not m or sec not in ("bind", "keybind", "axisbind", "mousebind"):
                continue
            parts = [x.strip() for x in m.group(1).split("+") if x.strip()]
            if not parts:
                continue
            mods = frozenset(x.upper() for x in parts[:-1] if x.upper() != "NONE")
            key = parts[-1].lower()
            out.add((mods, wheel.get(key, key) if sec == "axisbind" else key))
        return out
    for line in lines:
        m = re.match(r"^\s*(bind[a-z]*|axisbind|mousebind)\s*=\s*([^,]*),([^,]*)", line)
        if not m:
            continue
        mods = frozenset(x.strip().upper() for x in m.group(2).split("+") if x.strip() and x.strip().upper() != "NONE")
        key = m.group(3).strip().lower()
        if m.group(1) == "axisbind":
            key = wheel.get(key, key)
        out.add((mods, key))
    return out


def translate(path, monolith, mine=(), kept=None):
    """[(line, section)] for every niri bind mango can do (but the keys `mine`, files, bind).

    kept: a list, given the key (as the keymap has it) of every shortcut that made it: Settings shows
    only those, and says so when a new one didn't."""
    global MONOLITH
    MONOLITH = monolith
    out, secs, seen = [], {}, set()
    for f in mine:
        seen |= taken(f)
    for key, props, words, raw in niri_binds(path, secs):
        name, args = words[0], words[1:]
        if name in ("spawn", "spawn-sh"):
            cmd = command_of(words, monolith)
            if not cmd:
                continue
            if re.match(r"^\S*monolith desk maximize$", cmd):
                got = action("maximize-column", [])
            elif "niri msg" in cmd:
                acts = re.findall(r"niri msg action ([a-z-]+)", cmd)
                got = action(acts[-1], []) if acts else None
            else:
                got = spawn(cmd)
        else:
            got = action(name, args)
        if not got:
            continue
        parts = key.split("+")
        # (a modifier mango has no word for: left out, not bound without it)
        mods = [MODS.get(p.lower()) for p in parts[:-1]]
        if None in mods:
            continue
        k = parts[-1]
        # (a mouse button it has no word for)
        if re.fullmatch(r"Mouse\d+", k) and k not in BUTTON:
            continue
        sig = (frozenset(mods), BUTTON.get(k, KEYS.get(k, k)).lower())
        if sig in seen:
            continue
        seen.add(sig)
        if kept is not None:
            kept.append(key)
        mod = "+".join(mods) or "NONE"
        if k in WHEEL:
            out.append(("axisbind=%s,%s,%s" % (mod, WHEEL[k], got), secs.get(raw, "")))
            continue
        if k in BUTTON:
            out.append(("mousebind=%s,%s,%s" % (mod, BUTTON[k], got), secs.get(raw, "")))
            continue
        locked = "allow-when-locked=true" in props
        # (a key that shouldn't repeat while held: once per press)
        flags = ("l" if locked else "") + ("n" if "repeat=false" in props else "")
        out.append(("bind%s=%s,%s,%s" % (flags, mod, KEYS.get(k, k), got), secs.get(raw, "")))
    # Alt+Tab: mango's own switcher (the screen's windows; letting go of Alt picks)
    if (frozenset(["ALT"]), "tab") not in seen and (frozenset(["ALT", "SHIFT"]), "tab") not in seen:
        out.append(("bind=ALT,Tab,switcher,all_tag_next", "Alt+Tab"))
        out.append(("bind=ALT+SHIFT,Tab,switcher,all_tag_prev", "Alt+Tab"))
    # windows moved and resized with Super and the mouse, as on niri
    for btn, what in (("btn_left", "curmove"), ("btn_right", "curresize")):
        if (frozenset(["SUPER"]), btn) not in seen:
            out.append(("mousebind=SUPER,%s,moveresize,%s" % (btn, what), "Mouse"))
    return out


def render(binds):
    lines, cur = [], None
    for line, sec in binds:
        if sec != cur:
            if lines:
                lines.append("")
            lines.append("# ── %s ──" % (sec or "Keys"))
            cur = sec
        lines.append(line)
    return "\n".join(lines)


if __name__ == "__main__":
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    print(render(translate(sys.argv[1], sys.argv[2], sys.argv[3:])))
