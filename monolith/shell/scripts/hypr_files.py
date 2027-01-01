#!/usr/bin/env python3
"""Monolith's own files in Hyprland's config: one folder, ~/.config/hypr/monolith/, each part in
a file named for what it holds, all loaded by monolith/init.lua (init.conf for a classic
hyprland.conf), which your main config includes with one line.

    start       Monolith starting at login, and its environment     (rewritten on updates)
    keybinds    the keys, in sections                                (rewritten on updates)
    monitors    Settings -> Displays                                 (rewritten by Settings)
    input       Settings -> Devices -> mouse scroll speed            (rewritten by Settings)
    workspaces  Settings -> Windows -> Workspaces per screen         (rewritten by Settings)
    borders     Settings -> Windows -> window borders                (rewritten by Settings)
    cursor      Settings -> Appearance -> Cursor                     (rewritten by Settings)
    animations  Settings -> Animations -> Workspace switching        (rewritten by Settings)
    still       Settings -> Animations -> No animations              (there while it's on)
    my-keys     YOUR keys: never changed by Monolith; a key you set here wins (Monolith leaves
                that key out of its own)

    hypr_files.py write NAME     the part NAME from stdin (then init and the include are made sure of)
    hypr_files.py path NAME      where NAME is
    hypr_files.py migrate        older setups (monolith.lua, monolith-*.lua beside your config) moved in
    hypr_files.py remove         Monolith's folder and its include line taken out again
    hypr_files.py kind           lua or conf
    hypr_files.py entry          the main config file Hyprland reads (an empty line: there is none yet)
    hypr_files.py running        the main config the running Hyprland's log names (empty: it doesn't say)
    hypr_files.py unhook         only its include line taken out
    hypr_files.py loaded         0: that file loads Monolith's folder; 3: it doesn't

The main config is hyprland.lua or hyprland.conf in ~/.config/hypr, or a file of another name or
place when Hyprland was started with one (-c FILE): the running Hyprland's log says so, and one
outside the usual place is remembered in monolith/entry.
"""
import functools
import os
import re
import subprocess
import sys

CONF = os.environ.get("XDG_CONFIG_HOME") or os.path.join(os.path.expanduser("~"), ".config")
HYPR = os.path.join(CONF, "hypr")
FOLDER = os.path.join(HYPR, "monolith")
ENTRY = os.path.join(FOLDER, "entry")
ORDER = ["start", "monitors", "input", "keybinds", "workspaces", "borders", "cursor", "animations", "moves", "still", "my-keys"]
HEADERS = {
    "start": "Monolith starting at login, and its environment. Rewritten on every update.",
    "keybinds": "Monolith's keys, in sections. Rewritten on every update: put keys of your own in my-keys.",
    "workspaces": "Workspaces per screen (Settings -> Windows). Rewritten by Settings.",
    "borders": "Window borders (Settings -> Windows). Rewritten by Settings.",
    "cursor": "The cursor (Settings -> Appearance). Rewritten by Settings.",
    "animations": "Switching workspaces (Settings -> Appearance). Rewritten by Settings.",
    "still": "No animations (Settings -> Animations). Goes when that's switched off.",
    "monitors": "Screens (Settings -> Displays). Rewritten by Settings.",
    "input": "Mouse and touchpad (Settings -> Devices). Rewritten by Settings.",
}


def running_config():
    """The config file the running Hyprland loaded (its log says so), or None. With both a
    hyprland.lua and a hyprland.conf around, only this tells which one Hyprland actually reads."""
    sig = os.environ.get("HYPRLAND_INSTANCE_SIGNATURE")
    if not sig:
        return None
    for base in (os.environ.get("XDG_RUNTIME_DIR") or "/run/user/%d" % os.getuid(), "/tmp"):
        log = os.path.join(base, "hypr", sig, "hyprland.log")
        try:
            with open(log, encoding="utf-8", errors="replace") as f:
                head = f.read(200000)
        except OSError:
            continue
        m = re.search(r"(?:Regular config at|[Uu]sing config(?: file)?:?|config file:?)\s+(\S+\.(?:lua|conf))\b", head)
        if m:
            return m.group(1)
    return None


@functools.lru_cache(None)
def main_config():
    """The main config: what the running Hyprland loaded; else the one remembered from then; else
    hyprland.lua if there is one (Hyprland 0.55+ prefers it), else hyprland.conf. One answer for its
    format and its place both: the format was the running session's and the file the usual one, so
    Lua lines went into a hyprland.conf, or into a file Hyprland never read."""
    usual = [os.path.join(HYPR, "hyprland.lua"), os.path.join(HYPR, "hyprland.conf")]
    loaded = running_config()
    if not loaded:
        try:
            with open(ENTRY, encoding="utf-8") as f:
                loaded = f.read().strip()
        except OSError:
            pass
    # (one that can't be changed, a system's own in /etc or /usr: the usual place instead)
    if loaded and os.path.isfile(loaded) and os.access(os.path.dirname(os.path.abspath(loaded)), os.W_OK):
        return next((u for u in usual if os.path.exists(u) and os.path.samefile(u, loaded)), os.path.abspath(loaded))
    return usual[0] if os.path.exists(usual[0]) or not os.path.exists(usual[1]) else usual[1]


def kind():
    """lua or conf: the main config's."""
    return "lua" if main_config().endswith(".lua") else "conf"


def ext():
    return "." + kind()


def path(name):
    return os.path.join(FOLDER, name + ext())


def comment():
    return "--" if kind() == "lua" else "#"


def outside():
    """The main config is somewhere else than in ~/.config/hypr."""
    return os.path.dirname(os.path.realpath(main_config())) != os.path.realpath(HYPR) \
        and os.path.dirname(main_config()) != HYPR


def include_line():
    if kind() != "lua":
        return "source = " + os.path.join(FOLDER, "init.conf")
    # (require looks beside the main config: from another place it's told where ~/.config/hypr is)
    return ('package.path = "%s/?.lua;" .. package.path; ' % HYPR if outside() else "") + 'require("monolith/init")'


LOADS = {"lua": re.compile(r"""^(?!\s*--).*\brequire\s*\(?\s*["']monolith(?:[/.]init)?["']"""),
         "conf": re.compile(r"^\s*source\s*=.*/monolith(?:/init)?\.conf\s*(?:#.*)?$")}


def loaded():
    """Does the main config load Monolith's folder (or an older setup's monolith.lua)? Looked for in
    the main config, and in your other files beside it (you may have moved the line)."""
    files = [main_config()]
    for r, ds, fs in os.walk(HYPR):
        if r == HYPR:
            ds[:] = [d for d in ds if d != "monolith"]
        files += [os.path.join(r, f) for f in fs if f.endswith(ext()) and not f.startswith("monolith")]
    texts = {}
    for p in files:
        try:
            with open(p, encoding="utf-8", errors="replace") as f:
                texts[p] = f.read()
        except OSError:
            pass
    for p, text in texts.items():
        if any(LOADS[kind()].match(line) for line in text.split("\n")):
            # (an old copy of a config left in the folder has the line too: only one that's named
            # in another file counts)
            name = os.path.splitext(os.path.basename(p))[0]
            if p == main_config() or any(q != p and (name in t or "*" + ext() in t) for q, t in texts.items()):
                return True
    return False


def atomic(p, text):
    p = os.path.realpath(p)     # (a link: the file it stands for, the link stays)
    os.makedirs(os.path.dirname(p), exist_ok=True)
    tmp = "%s.part-%d" % (p, os.getpid())
    with open(tmp, "w", encoding="utf-8") as f:
        f.write(text)
    os.replace(tmp, p)


MY_KEYS_LUA = """-- Your own keys: Monolith never changes this file, and a key you set here wins: Monolith
-- leaves that key out of its own (monolith/keybinds.lua). Hyprland applies changes when you save.
--
-- A key is one line:   hl.bind("KEYS", WHAT IT DOES)
--   KEYS: SUPER, SHIFT, CTRL, ALT, then the key, joined with " + "     e.g. "SUPER + SHIFT + Return"
--   WHAT IT DOES:
--     run a program       hl.dsp.exec_cmd("firefox")
--     close the window    hl.dsp.window.close()
--     fullscreen          hl.dsp.window.fullscreen({ mode = "fullscreen", action = "toggle" })
--     a workspace         hl.dsp.focus({ workspace = 3 })
--
-- Examples (take the -- away to use one):
-- hl.bind("SUPER + Q", hl.dsp.exec_cmd("kitty"))
-- hl.bind("SUPER + C", hl.dsp.window.close())
-- hl.bind("SUPER + SHIFT + B", hl.dsp.exec_cmd("firefox --private-window"))
"""

MY_KEYS_CONF = """# Your own keys: Monolith never changes this file, and a key you set here wins: Monolith
# leaves that key out of its own (monolith/keybinds.conf). Hyprland applies changes when you save.
#
# A key is one line:   bind = MODIFIERS, KEY, WHAT, ARGUMENTS
#   MODIFIERS: SUPER, SHIFT, CTRL, ALT (with spaces between)
#   run a program       bind = SUPER, Q, exec, kitty
#   close the window    bind = SUPER, C, killactive,
#   fullscreen          bind = SUPER, F, fullscreen, 0
#   a workspace         bind = SUPER, 3, workspace, 3
#
# Examples (take the # away to use one):
# bind = SUPER, Q, exec, kitty
# bind = SUPER, C, killactive,
"""


def rebuild():
    """init (loading the parts there are, in order), my-keys made once, the include made sure of."""
    os.makedirs(FOLDER, exist_ok=True)
    if not os.path.exists(path("my-keys")):
        atomic(path("my-keys"), MY_KEYS_LUA if kind() == "lua" else MY_KEYS_CONF)
    c = comment()
    lines = [c + " Monolith's files, loaded in this order (written by Monolith: changes here are replaced).",
             c + " Your own keys go in my-keys, which Monolith never changes."]
    for n in ORDER:
        if os.path.exists(path(n)):
            lines.append('require("monolith/%s")' % n if kind() == "lua" else "source = " + path(n))
    atomic(os.path.join(FOLDER, "init" + ext()), "\n".join(lines) + "\n")
    main = main_config()
    try:
        text = open(main, encoding="utf-8").read()
    except OSError:
        return
    if outside():
        atomic(ENTRY, main + "\n")
    elif os.path.exists(ENTRY):
        os.remove(ENTRY)
    # (nor when it's in another file of yours: loaded twice, each key did its thing twice)
    if include_line() not in text.splitlines() and not loaded():
        atomic(main, text + ("" if text.endswith("\n") else "\n") + "\n" + include_line() + "\n")


def write(name, body):
    head = HEADERS.get(name)
    text = body if not head or body.startswith(comment() + " monolith ") or body.startswith(comment() + " " + head[:20]) \
        else comment() + " " + head + "\n" + body
    new = not os.path.exists(path(name))
    atomic(path(name), text if text.endswith("\n") else text + "\n")
    rebuild()
    # (a part written for the first time: Hyprland only watches files it has already read, so it
    # is told to read its config again. Without this the first change of the border width, the
    # cursor or the animations went back to Hyprland's default until the next reload)
    if new and os.environ.get("HYPRLAND_INSTANCE_SIGNATURE"):
        try:
            subprocess.run(["hyprctl", "reload"], capture_output=True, timeout=5)
        except (OSError, subprocess.SubprocessError):
            pass


def migrate():
    """An older setup's files beside your config (monolith.lua and monolith-workspaces/borders/
    cursor) moved into the folder, and their include lines swapped for the folder's one."""
    e = ext()
    moved = False
    for old, new in (("monolith-workspaces", "workspaces"), ("monolith-borders", "borders"), ("monolith-cursor", "cursor")):
        p = os.path.join(HYPR, old + e)
        if os.path.exists(p):
            os.makedirs(FOLDER, exist_ok=True)
            os.replace(p, path(new))
            moved = True
    oldmain = os.path.join(HYPR, "monolith" + e)
    if os.path.exists(oldmain):
        # (start and keys are written again by the installer; the old keys choice is kept in the
        # new keybinds file so the update keeps it)
        m = re.search(r"^[#-]+ keys: (\w+)$", open(oldmain, encoding="utf-8").read(), re.M)
        if m and not os.path.exists(path("keybinds")):
            atomic(path("keybinds"), comment() + " keys: " + m.group(1) + "\n")
        os.remove(oldmain)
        moved = True
    main = main_config()
    if os.path.exists(main):
        text = open(main, encoding="utf-8").read()
        olds = ['require("monolith")', 'require("monolith-workspaces")', 'require("monolith-borders")', 'require("monolith-cursor")'] \
            if kind() == "lua" else ["source = " + os.path.join(HYPR, n + ".conf") for n in ("monolith", "monolith-workspaces", "monolith-borders", "monolith-cursor")]
        new = "\n".join(l for l in text.split("\n") if l.strip() not in olds)
        if new != text:
            atomic(main, new)
            moved = True
    if moved or os.path.isdir(FOLDER):
        rebuild()
    return moved


def unhook():
    """Monolith's line out of the main config (its folder stays)."""
    # (the line comes out of every main config there is: one left in the format that isn't read
    # now would load a folder that's gone once it is)
    mains = {main_config(), os.path.join(HYPR, "hyprland.lua"), os.path.join(HYPR, "hyprland.conf")}
    lines = {include_line(), 'require("monolith/init")', "source = " + os.path.join(FOLDER, "init.conf")}
    for main in mains:
        if os.path.exists(main):
            text = open(main, encoding="utf-8").read()
            # (with the empty line hook() put before it)
            had = text.split("\n")
            new = "\n".join(l for i, l in enumerate(had) if l.strip() not in lines
                            and not (not l.strip() and had[i + 1:i + 2] and had[i + 1].strip() in lines))
            if new != text:
                atomic(main, new)


def remove():
    import shutil
    unhook()
    shutil.rmtree(FOLDER, ignore_errors=True)


if __name__ == "__main__":
    cmd = sys.argv[1] if len(sys.argv) > 1 else ""
    if cmd == "write":
        write(sys.argv[2], sys.stdin.read())
    elif cmd == "path":
        print(path(sys.argv[2]))
    elif cmd == "migrate":
        migrate()
    elif cmd == "remove":
        remove()
    elif cmd == "kind":
        print(kind())
    elif cmd == "entry":
        print(main_config() if os.path.isfile(main_config()) else "")
    elif cmd == "running":
        print(running_config() or "")
    elif cmd == "unhook":
        unhook()
    elif cmd == "loaded":
        sys.exit(0 if loaded() else 3)
    else:
        sys.exit(__doc__)
