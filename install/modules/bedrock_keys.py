#!/usr/bin/env python3
"""Monolith's shortcuts for Bedrock, written to ~/.config/bedrock/monolith.toml.

    bedrock_keys.py [keymap.kdl] [monolith command path]   (prints what it wrote)
    bedrock_keys.py --print …                                     (prints it, writes nothing)

Bedrock (Monolith's own compositor) reads monolith.toml beneath your config.toml: its own keys
first, then Monolith's from here over them, then your config.toml's [keybinds] over both. The
keymap is Bedrock's own, ~/.config/bedrock/keymap.kdl (or the one Monolith ships): written in niri's
words, as every desktop's is, but niri's own config is never read or written for it.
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
    # (the strip's ends; the next width the other way; as wide as there's room for)
    "focus-column-first": "focus first", "focus-column-last": "focus last",
    "move-column-to-first": "move first", "move-column-to-last": "move last",
    "switch-preset-column-width-back": "width-prev", "expand-column-to-available-width": "width-fill",
    "switch-focus-between-floating-and-tiling": "focus-floating",
    # (workspaces one on or back: the wheel had them, the keys (Super+Page Down, Super+U) did nothing)
    "focus-workspace-down": "workspace next", "focus-workspace-up": "workspace prev",
    "move-column-to-workspace-down": "move-to-workspace next", "move-column-to-workspace-up": "move-to-workspace prev",
    "move-window-to-workspace-down": "move-to-workspace next", "move-window-to-workspace-up": "move-to-workspace prev",
    "switch-layout": "keyboard-layout-next",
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
    "move-column-to-monitor-previous": "move-to-screen prev", "move-window-to-monitor-previous": "move-to-screen prev",
}

# Bedrock's own keys (config.rs default_binds) that Monolith's keymap has too: one taken away in
# Settings is said to be nothing ("none"), or Bedrock's own would still do it (Super+Q still closed
# windows with its shortcut taken away)
DEFAULTS = {"Super+Return", "Super+Q", "Super+Alt+P", "Super+Shift+P", "Super+Shift+E", "Super+F", "Super+V", "Super+R",
            "Super+Minus", "Super+Equal", "Super+Home"} | {
    "Super%s+%s" % (m, k) for m in ("", "+Shift") for k in ("Left", "Right", "Up", "Down", "H", "J", "K", "L")} | {
    "Super+Ctrl+%s" % k for k in ("Left", "Right", "Up", "Down")} | {"Super%s+%d" % (m, n) for m in ("", "+Shift") for n in range(10)}
# the wheel with Super, which Bedrock does itself (in Canvas it zooms): written only when changed
WHEEL = {"Super+WheelScrollDown": "workspace next", "Super+WheelScrollUp": "workspace prev",
         "Super+WheelScrollLeft": "focus left", "Super+WheelScrollRight": "focus right"}
WHEELS = {w.lower(): w for w in ("WheelScrollDown", "WheelScrollUp", "WheelScrollLeft", "WheelScrollRight")}
# a mouse's other buttons (Bedrock 8.1.2; the ones with a number: 8.3.3)
BUTTONS = {b.lower(): b for b in ("MouseMiddle", "MouseBack", "MouseForward", *("Mouse%d" % n for n in range(6, 17)))}

MODS = {"mod": "Super", "super": "Super", "win": "Super", "logo": "Super", "ctrl": "Ctrl", "control": "Ctrl", "shift": "Shift", "alt": "Alt"}


BEDROCK = os.path.join(CONF if os.path.isabs(CONF) else os.path.join(HOME, ".config"), "bedrock")
OWN = os.path.join(BEDROCK, "keymap.kdl")
STATE = os.environ.get("XDG_STATE_HOME") or os.path.join(HOME, ".local", "state")


def shipped():
    """The keymap Monolith comes with."""
    for f in (os.path.join(HERE, "..", "niri-keybinds.kdl"),
              # (the installed copy before the repo's: on the BSDs it's the one with their volume keys)
              os.path.join(HOME, ".local", "share", "monolith", "install", "niri-keybinds.kdl"),
              os.path.join(HERE, "..", "..", "config", "niri", "config", "keybinds.kdl")):
        if os.path.isfile(f):
            return os.path.normpath(f)
    return None


def _text(path):
    try:
        with open(path, encoding="utf-8") as f:
            return f.read()
    except (OSError, UnicodeDecodeError):
        return ""


def _write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path + ".new", "w", encoding="utf-8") as f:
        f.write(text)
    os.replace(path + ".new", path)


def _plain(text):
    """A keymap to compare: monolith's full path left out."""
    return re.sub(r'"[^"\s]*/monolith"', '"monolith"', text).strip()


def from_niri():
    """Once: the shortcuts Settings kept for Bedrock in niri's config until 8.1.0, moved to Bedrock's
    own keymap. Only a file that is Monolith's, and only when it isn't just the one it ships. After
    this niri's folder is niri's: Bedrock neither reads nor writes it."""
    mark = os.path.join(STATE, "monolith", "bedrock-own-keys")
    if os.path.exists(mark):
        return
    niri = os.path.join(CONF, "niri", "config", "keybinds.kdl")
    text = _text(niri)
    plain = _plain(text)
    ours = 'spawn "monolith"' in plain
    if ours and not os.path.exists(OWN) and plain != _plain(_text(shipped() or "")):
        _write(OWN, text)
    # (no niri config at all, only the file Settings made there for Bedrock: taken away again)
    folder = os.path.join(CONF, "niri")
    if ours and _text(OWN) in ("", text) and not os.path.islink(folder) and sorted(os.listdir(folder)) == ["config"] \
            and os.listdir(os.path.join(folder, "config")) == ["keybinds.kdl"] and not os.path.islink(niri):
        os.remove(niri)
        os.rmdir(os.path.join(folder, "config"))
        os.rmdir(folder)
    _write(mark, "")


def keymap(make=False):
    """Bedrock's keymap: its own (~/.config/bedrock/keymap.kdl, where Settings keeps your changes),
    else the one Monolith ships, so an update's new keys come by themselves until you change one.
    make: its own made now, for a change."""
    try:
        from_niri()
    except OSError:
        pass
    ship = shipped()
    if os.path.isfile(OWN):
        # (reset, or changed back to what Monolith ships: not kept, so later updates' keys come again)
        if not make and ship and _plain(_text(OWN)) == _plain(_text(ship)):
            os.remove(OWN)
            return ship
        return OWN
    if make and ship:
        # (monolith by its full path, as the installer has it: keys.py's own_keymap)
        _write(OWN, _text(ship).replace('spawn "monolith"', 'spawn "%s"' % os.path.join(HOME, ".local", "bin", "monolith")))
        return OWN
    return ship


def chord(key):
    """niri's "Mod+Shift+X" as Bedrock's "Super+Shift+X"; None for what Bedrock can't bind."""
    parts = [p for p in key.split("+") if p]
    if not parts or "touchpad" in parts[-1].lower():
        return None
    parts[-1] = WHEELS.get(parts[-1].lower(), parts[-1])
    parts[-1] = BUTTONS.get(parts[-1].lower(), parts[-1])
    # (the middle button alone is every app's too)
    if parts == ["MouseMiddle"]:
        return None
    # (the wheel alone is every app's scrolling)
    if parts[-1].startswith("Wheel") and len(parts) == 1:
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
        # (one of Bedrock's own actions, as Settings writes it: niri has no word for it)
        m = re.fullmatch(r"bedrock msg ([a-z-]+(?: [a-z0-9.-]+)?)", (cmd or "").strip())
        if m:
            return m.group(1)
        return "spawn " + cmd if cmd else None
    # (niri's own windows, as Monolith's: every window to pick from, all the keys)
    if name in ("toggle-overview", "show-hotkey-overlay"):
        return "spawn %s msg toggle %s" % (command_of(["spawn", monolith], monolith) or "monolith", "switcher" if name == "toggle-overview" else "cheatsheet")
    if name == "set-column-width" and args:
        m = re.fullmatch(r"([+-])(\d+)%", args[0])
        return "grow %s%.2f" % ("-" if m.group(1) == "-" else "", int(m.group(2)) / 100) if m else None
    if name == "focus-workspace" and args and args[0].isdigit():
        return "workspace " + args[0]
    if name in ("move-column-to-workspace", "move-window-to-workspace") and args and args[0].isdigit():
        return "move-to-workspace " + args[0]
    return SIMPLE.get(name)


def yours():
    """The keys in your own config.toml's [keybinds]: they win over Monolith's. {chord: action}."""
    text, sec, out = _text(os.path.join(BEDROCK, "config.toml")), "", {}
    for line in text.split("\n"):
        m = re.match(r"^\s*\[+\s*([^\]]+?)\s*\]+\s*(#.*)?$", line)
        if m:
            sec = m.group(1)
            continue
        m = re.match(r"""^\s*(?:"([^"]+)"|'([^']+)'|([\w-]+))\s*=\s*(?:"((?:[^"\\]|\\.)*)"|'([^']*)')""", line)
        if m and sec == "keybinds":
            act = m.group(5) if m.group(5) is not None else re.sub(r"\\(.)", r"\1", m.group(4) or "")
            out[m.group(1) or m.group(2) or m.group(3)] = act.strip()
    return out


def build(path, monolith, kept=None):
    """monolith.toml's text.

    kept: a list, given the key (as the keymap has it) of every shortcut that made it: Settings shows
    only those, and says so when a new one didn't."""
    lines, seen = [], {}
    for key, _props, words, _raw in niri_binds(path):
        c = chord(key)
        a = action(words, monolith)
        if not c or not a or c.lower() in seen:
            continue
        seen[c.lower()] = a
        if kept is not None:
            kept.append(key)
        if WHEEL.get(c) == a:
            continue
        lines.append('"%s" = "%s"' % (c, a.replace("\\", "\\\\").replace('"', '\\"')))
    # (Bedrock's own on keys Monolith's keymap has, but yours no longer: nothing. One it never had
    # stays, unless Settings took it away (a "// none:" line))
    gone = {(chord(m.group(1)) or "").lower() for m in re.finditer(r"^\s*// none: (\S+)", _text(path), re.M)}
    ship = shipped()
    mine = {(chord(k) or k).lower() for k in yours()}
    if kept is not None:
        kept[:] = [k for k in kept if (chord(k) or "").lower() not in mine]
    ours = {(chord(k) or "").lower() for k, _p, _w, _r in niri_binds(ship)} if ship else set()
    for c in sorted(DEFAULTS | set(WHEEL)):
        if c.lower() not in seen and c.lower() in ours | gone:
            lines.append('"%s" = "none"' % c)
    # (its terminal key opens yours, the one Settings has: Bedrock's own ran kitty, there or not. A
    # terminal set in config.toml stays)
    if "super+return" not in seen and "super+return" not in gone and not re.search(r"^\s*terminal\s*=", _text(os.path.join(BEDROCK, "config.toml")), re.M):
        seen["super+return"] = ""
        lines.append('"Super+Return" = "%s"' % action(["spawn", "monolith", "terminal"], monolith))
    # Alt+Tab: Monolith's card (each window's picture, its icon and title; Bedrock draws the
    # pictures, IPC window-shot). It takes the keyboard and sees Alt let go itself; a quick tap
    # goes straight back to the window before. Was Bedrock's cycle-windows, with no card. Yours wins
    mono = monolith if monolith == "monolith" else command_of(["spawn", monolith], monolith) or "monolith"
    for c, act in (("Alt+Tab", "spawn %s msg alttab" % mono), ("Alt+Shift+Tab", "spawn %s msg alttab back" % mono)):
        if c.lower() not in seen:
            seen[c.lower()] = act
            lines.append('"%s" = "%s"' % (c, act))
    # Super tapped alone (pressed and let go, nothing else between): Monolith's launcher (the start
    # menu in Desktop mode), as on KDE and Umbriel; Bedrock acts on it in Desktop mode only.
    # Every Super+key stays as it is
    if "super" not in seen:
        seen["super"] = ""
        lines.append('"Super" = "spawn %s msg toggle launcher"' % (monolith if monolith == "monolith" else command_of(["spawn", monolith], monolith) or "monolith"))
    return ("# Monolith's keys for Bedrock, made from its keymap (%s) by bedrock_keys.py.\n"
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
