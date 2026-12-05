#!/usr/bin/env python3
"""Other desktop shells' processes (Noctalia, Caelestia, DankMaterialShell, illogical impulse,
HyprPanel, Waybar, Serpantinum): found by what runs, not by one way of writing its command line.
A Quickshell shell runs as qs / quickshell (or Noctalia's own noctalia-qs) with its config named
(-c noctalia-shell, --config=noctalia, -n -c …) or its folder given (-p /etc/xdg/quickshell/
noctalia-shell, …/noctalia/shell.qml): each of those is the shell. Matching a few fixed spellings
missed some, and Noctalia's bar stayed up next to Monolith's.

    other_shells.py list [--shell NAME] [--except NAME] [--session]    pid and shell, one a line
    other_shells.py stop [--shell NAME] [--except NAME] [--session]    those stopped (TERM); their names printed

--shell: only that one (a name as in the installer's table: Noctalia, "illogical impulse", …).
--except NAME: all but that one (Serpantinum, which keeps running in its own sessions).
--session: only processes of this graphical session (the same Wayland display, runtime folder and
compositor): another session's shell (Serpantinum in its own Hyprland login, a nested test) stays.
Never this process or what started it, never anything of Monolith's, never an editor or shell that
merely has one of their files open.
"""
import os
import signal
import sys

# name: (Quickshell config names / folder names, programs of its own)
SHELLS = {
    "Noctalia": ({"noctalia-shell", "noctalia"}, {"noctalia-shell", "noctalia-qs", "noctalia"}),
    "Caelestia": ({"caelestia"}, {"caelestia"}),
    "DankMaterialShell": ({"dms", "DankMaterialShell"}, {"dms", "dms-shell"}),
    "illogical impulse": ({"ii", "illogical-impulse"}, set()),
    "HyprPanel": (set(), {"hyprpanel"}),
    "Waybar": (set(), {"waybar"}),
    "Serpantinum": (set(), {"serpantinumd"}),
}
QS = {"qs", "quickshell", "noctalia-qs"}
# what started it, if it's one of these, is not the shell (an editor with its file, a shell script)
NEVER = {"bash", "sh", "dash", "zsh", "fish", "sudo", "doas", "su", "env", "nvim", "vim", "vi", "nano",
         "emacs", "code", "codium", "less", "cat", "grep", "pgrep", "pkill", "ps", "pacman", "yay", "paru"}


def prog(arg0):
    b = os.path.basename(arg0)
    # (a Nix / wrapper name: .quickshell-wrapped)
    if b.startswith(".") and b.endswith("-wrapped"):
        b = b[1:-len("-wrapped")]
    return b


def qs_config(args):
    """The config a Quickshell command line runs: its name (-c) and the folder parts of its path (-p)."""
    names, i = set(), 0
    while i < len(args):
        a = args[i]
        for flag in ("-c", "--config", "-p", "--path"):
            if a == flag and i + 1 < len(args):
                v = args[i + 1]
            elif a.startswith(flag + "=") and flag.startswith("--"):
                v = a.split("=", 1)[1]
            elif flag == "-c" and a.startswith("-c") and len(a) > 2 and not a.startswith("--"):
                v = a[2:]
            else:
                continue
            if flag in ("-p", "--path"):
                parts = [p for p in v.split("/") if p]
                if parts and parts[-1].endswith(".qml"):
                    parts = parts[:-1]
                names.update(parts[-1:])
            else:
                names.add(v)
        i += 1
    return names


def which(args):
    """The shell this command line is, or None."""
    if not args:
        return None
    p = prog(args[0])
    if p in NEVER or p.startswith("python"):
        return None
    if any("monolith" in a for a in args):
        return None
    # (qs ipc / msg / log / list / kill …: a short command to a shell, not the shell)
    if p in QS and len(args) > 1 and args[1] in ("ipc", "msg", "log", "list", "kill"):
        return None
    conf = qs_config(args[1:]) if p in QS else set()
    for name, (qs_names, progs) in SHELLS.items():
        if p in progs:
            return name
        if conf & qs_names:
            return name
    return None


def environ(pid):
    try:
        raw = open("/proc/%d/environ" % pid, "rb").read().split(b"\0")
    except OSError:
        return {}
    out = {}
    for kv in raw:
        if b"=" in kv:
            k, v = kv.split(b"=", 1)
            out[k.decode(errors="replace")] = v.decode(errors="replace")
    return out


SESSION_KEYS = ("WAYLAND_DISPLAY", "XDG_RUNTIME_DIR", "NIRI_SOCKET", "HYPRLAND_INSTANCE_SIGNATURE")


def same_session(pid):
    env = environ(pid)
    for k in SESSION_KEYS:
        mine = os.environ.get(k)
        if mine and env.get(k) != mine:
            return False
    # (none of ours set: not in a graphical session, so nothing is "this session's")
    return any(os.environ.get(k) for k in SESSION_KEYS)


def ancestors():
    out, p = set(), os.getpid()
    while p > 1:
        out.add(p)
        try:
            p = int(open("/proc/%d/stat" % p).read().rsplit(")", 1)[1].split()[1])
        except (OSError, ValueError, IndexError):
            break
    return out


def found(only=None, session=False, but=None):
    uid, mine = os.getuid(), ancestors()
    for d in os.listdir("/proc"):
        if not d.isdigit():
            continue
        pid = int(d)
        if pid in mine:
            continue
        try:
            if os.stat("/proc/%d" % pid).st_uid != uid:
                continue
            args = [a.decode(errors="replace") for a in open("/proc/%d/cmdline" % pid, "rb").read().split(b"\0") if a]
        except OSError:
            continue
        name = which(args)
        if not name or (only and name.lower() != only.lower()) or (but and name.lower() == but.lower()):
            continue
        if session and not same_session(pid):
            continue
        yield pid, name


def main(argv):
    if not argv or argv[0] not in ("list", "stop"):
        sys.exit(__doc__)
    only, but, session, i = None, None, False, 1
    while i < len(argv):
        if argv[i] == "--shell" and i + 1 < len(argv):
            only = argv[i + 1]
            i += 1
        elif argv[i] == "--except" and i + 1 < len(argv):
            but = argv[i + 1]
            i += 1
        elif argv[i] == "--session":
            session = True
        i += 1
    hits = list(found(only, session, but))
    if argv[0] == "list":
        for pid, name in hits:
            print(pid, name)
        return
    stopped = []
    for pid, name in hits:
        try:
            os.kill(pid, signal.SIGTERM)
            if name not in stopped:
                stopped.append(name)
        except OSError:
            pass
    if stopped:
        print(" ".join(stopped))


if __name__ == "__main__":
    main(sys.argv[1:])
