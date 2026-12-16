#!/usr/bin/env python3
"""Startup apps for Settings -> Software (AppImages are scripts/appimages.py).

    startup.py apps              JSON list: every app (name, id, icon) and whether it starts at login
    startup.py set ID on|off     start that app at login, or not (~/.config/autostart/ID)
    startup.py run               start the ones that are on (once, at login; not when systemd's
                                 xdg-desktop-autostart target runs, which starts them itself)
"""
import configparser
import glob
import json
import os
import re
import shlex
import subprocess
import sys

HOME = os.path.expanduser("~")
CONF = os.environ.get("XDG_CONFIG_HOME") or HOME + "/.config"
DATA = os.environ.get("XDG_DATA_HOME") or HOME + "/.local/share"
AUTO = CONF + "/autostart"
# the system's autostart folders (/etc/xdg/autostart): where systemd starts the autostart entries,
# one there starts unless one of the same name in AUTO says otherwise. Only AUTO was looked at:
# such an app showed as off while it started (#723). (Where Monolith starts them, `run`, only yours
# start, as before: the system ones there are other desktops' applets and Gentoo's PipeWire restart)
SYS_AUTO = [d + "/autostart" for d in (os.environ.get("XDG_CONFIG_DIRS") or "/etc/xdg").split(":") if d]
_SYSTEMD = []


def system_dirs():
    """the system's autostart folders when they're started (systemd's target), else none"""
    if not _SYSTEMD:
        _SYSTEMD.append(systemd_autostarts())
    return SYS_AUTO if _SYSTEMD[0] else []
APPS_DIRS = [DATA + "/applications"] + [d + "/applications" for d in (os.environ.get("XDG_DATA_DIRS") or "/usr/local/share:/usr/share").split(":")]
TAG = "X-Monolith-Next"


def entry(path):
    cp = configparser.RawConfigParser(strict=False, interpolation=None)
    cp.optionxform = str
    try:
        cp.read(path, encoding="utf-8")
        return dict(cp["Desktop Entry"])
    except Exception:
        return {}


def installed():
    apps = {}
    for d in reversed(APPS_DIRS):  # the user's own entries win
        for f in glob.glob(d + "/*.desktop"):
            e = entry(f)
            if e.get("Type") == "Application" and e.get("NoDisplay") != "true" and e.get("Hidden") != "true":
                apps[os.path.basename(f)] = {"id": os.path.basename(f), "name": e.get("Name", ""), "icon": e.get("Icon", ""), "path": f}
            else:
                apps.pop(os.path.basename(f), None)
    return apps


def is_on(e):
    return bool(e) and e.get("Hidden") != "true" and e.get("X-GNOME-Autostart-enabled", "true") != "false"


def system_entry(i):
    """the system's autostart file of this name (the first folder that has it), or None"""
    return next((d + "/" + i for d in system_dirs() if os.path.isfile(d + "/" + i)), None)


def autostarts():
    """name -> the file that says whether it starts: yours (AUTO), else the system's"""
    out = {}
    for d in reversed(system_dirs()):
        for f in glob.glob(d + "/*.desktop"):
            out[os.path.basename(f)] = f
    for f in glob.glob(AUTO + "/*.desktop"):
        out[os.path.basename(f)] = f
    return out


def cmd_apps():
    apps = installed()
    auto = autostarts()
    out = []
    def here(i):
        # (an entry for other desktops only (OnlyShowIn / NotShowIn): switched on, but not started
        # here, and not counted as starting (#724))
        if i not in auto:
            return True
        e = entry(auto[i])
        if system_entry(i) and auto[i] != system_entry(i):
            e = dict(entry(system_entry(i)), **e)
        return for_this_desktop(e)
    for i, a in apps.items():
        a = dict(a, on=is_on(entry(auto[i])) if i in auto else False, here=here(i))
        out.append(a)
    # autostart entries with no installed app (written by hand or by the app)
    for i, f in auto.items():
        if i not in apps:
            e = entry(f)
            # (a file of yours that only switches a system one off: named from the system one)
            if not e.get("Name") and system_entry(i):
                e = dict(entry(system_entry(i)), **e)
            out.append({"id": i, "name": e.get("Name", i), "icon": e.get("Icon", ""), "path": f, "on": is_on(e), "here": for_this_desktop(e)})
    out.sort(key=lambda a: (not a["on"], a["name"].lower()))
    print(json.dumps(out))


def with_line(lines, line):
    """LINE put in the [Desktop Entry] group, right under its header. It went on the file's second
    line, and a file starting with a comment then had it before the header: unreadable (#721)"""
    at = lines.index("[Desktop Entry]") + 1 if "[Desktop Entry]" in lines else 0
    return lines[:at] + [line] + lines[at:]


def write_lines(dst, lines):
    part = dst + ".part"
    with open(part, "w", encoding="utf-8") as fh:
        fh.write("\n".join(lines).rstrip("\n") + "\n")
    os.replace(part, dst)


def cmd_set(i, on):
    os.makedirs(AUTO, exist_ok=True)
    dst = AUTO + "/" + i
    system = system_entry(i)
    if on:
        if os.path.exists(dst):
            lines = [l for l in open(dst, encoding="utf-8").read().split("\n") if not l.startswith(("Hidden=", "X-GNOME-Autostart-enabled="))]
            write_lines(dst, lines)
            # (a file that only switched a system one off, its header and Hidden=true: with that
            # gone it ran nothing and still hid the system one. Taken away, the system one starts (#722))
            if not entry(dst).get("Exec"):
                if system:
                    os.remove(dst)
                elif installed().get(i):
                    os.remove(dst)
                    cmd_set(i, True)
        elif system and is_on(entry(system)):
            pass    # (the system's starts it already)
        else:
            src = installed().get(i)
            if not src:
                sys.exit("no such app " + i)
            lines = open(src["path"], encoding="utf-8").read().rstrip("\n").split("\n")
            write_lines(dst, with_line(lines, TAG + "=true"))   # made here: removed again when switched off
    elif os.path.exists(dst):
        # a copy made here is just removed (unless a system one of its name would start then); the
        # app's own entry is switched off, so it stays known
        if TAG + "=true" in open(dst, encoding="utf-8").read() and not system:
            os.remove(dst)
        else:
            text = open(dst, encoding="utf-8").read().rstrip("\n").split("\n")
            text = [l for l in text if not l.startswith(("Hidden=", "X-GNOME-Autostart-enabled="))]
            write_lines(dst, with_line(text, "Hidden=true"))
    elif system:
        # (a system one: switched off by a copy of yours that says so (#723))
        lines = open(system, encoding="utf-8").read().rstrip("\n").split("\n")
        lines = [l for l in lines if not l.startswith(("Hidden=", "X-GNOME-Autostart-enabled="))]
        write_lines(dst, with_line(lines, "Hidden=true"))


def systemd_autostarts():
    """systemd starts ~/.config/autostart itself, but only when the session runs its
    xdg-desktop-autostart target (niri started with niri-session); otherwise nobody would"""
    if not os.path.isdir("/run/systemd/system"):
        return False
    try:
        r = subprocess.run(["systemctl", "--user", "is-active", "xdg-desktop-autostart.target"],
                           capture_output=True, text=True, timeout=5)
        return r.stdout.strip() in ("active", "activating")
    except (OSError, subprocess.TimeoutExpired):
        return False


def for_this_desktop(e, desktop=None):
    """Whether an entry is meant for this desktop: OnlyShowIn= must name it, NotShowIn= must not
    (XDG_CURRENT_DESKTOP, a list). NotShowIn wasn't looked at: the copy Monolith itself writes to
    keep KDE's xwaylandvideobridge out of niri, mango and Hyprland (NotShowIn=niri;…) was started
    all the same wherever systemd doesn't do the autostart (Void, Gentoo, Artix)."""
    cur = desktop if desktop is not None else os.environ.get("XDG_CURRENT_DESKTOP", "")
    names = {n.strip().lower() for n in cur.split(":") if n.strip()}
    if os.environ.get("NIRI_SOCKET"):
        names.add("niri")
    if os.environ.get("HYPRLAND_INSTANCE_SIGNATURE"):
        names.add("hyprland")
    if os.environ.get("MANGO_INSTANCE_SIGNATURE"):
        names.add("mango")
    only = {n.strip().lower() for n in e.get("OnlyShowIn", "").split(";") if n.strip()}
    never = {n.strip().lower() for n in e.get("NotShowIn", "").split(";") if n.strip()}
    if only and not (only & names):
        return False
    return not (never & names)


def exec_args(e, path):
    """an entry's Exec as the words to run, its field codes filled in as the spec says (no files at
    login: %f %F %u %U go; %i is --icon ICON, %c its name, %k its file, %% a %). Every two-letter
    word with a % went, and "--title %c" lost its title (#727)"""
    out = []
    for w in shlex.split(e.get("Exec", "")):
        if w == "%i":
            out += ["--icon", e["Icon"]] if e.get("Icon") else []
            continue
        if w in ("%f", "%F", "%u", "%U"):
            continue
        w = re.sub(r"%(.)", lambda m: {"%": "%", "c": e.get("Name", ""), "k": path}.get(m.group(1), ""), w)
        out.append(w)
    return out


def terminal_args(args):
    """a program run in your terminal (Terminal=true): through `monolith terminal`, which knows the
    one picked in Settings. It was started with no terminal at all (#726)"""
    here = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "bin", "monolith")
    mono = here if os.access(here, os.X_OK) else "monolith"
    return [mono, "terminal"] + args


def cmd_run():
    if systemd_autostarts():
        return
    for i, f in sorted(autostarts().items()):
        e = entry(f)
        if not is_on(e) or not e.get("Exec"):
            continue
        if not for_this_desktop(e) or e.get("TryExec") and not any(os.access(os.path.join(p, e["TryExec"]), os.X_OK) for p in os.environ.get("PATH", "").split(":")):
            continue
        # (one entry that can't be read, an unmatched quote, is said and skipped: it stopped every
        # one after it (#725))
        try:
            args = exec_args(e, f)
        except ValueError as err:
            print("startup: %s: its Exec can't be read (%s)" % (f, err), file=sys.stderr)
            continue
        if not args:
            continue
        if e.get("Terminal", "").lower() == "true":
            args = terminal_args(args)
        try:
            subprocess.Popen(args, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
        except OSError as err:
            print("startup: %s: %s" % (f, err), file=sys.stderr)


def main():
    a = sys.argv[1:]
    if not a:
        sys.exit(__doc__)
    if a[0] == "apps":
        cmd_apps()
    elif a[0] == "set":
        cmd_set(a[1], a[2] == "on")
    elif a[0] == "run":
        cmd_run()


if __name__ == "__main__":
    main()
