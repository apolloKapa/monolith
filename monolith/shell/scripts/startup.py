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
    return e and e.get("Hidden") != "true" and e.get("X-GNOME-Autostart-enabled", "true") != "false"


def cmd_apps():
    apps = installed()
    out = []
    for i, a in apps.items():
        a = dict(a, on=is_on(entry(AUTO + "/" + i)) if os.path.exists(AUTO + "/" + i) else False)
        out.append(a)
    # autostart entries with no installed app (written by hand or by the app)
    for f in glob.glob(AUTO + "/*.desktop"):
        i = os.path.basename(f)
        if i not in apps:
            e = entry(f)
            out.append({"id": i, "name": e.get("Name", i), "icon": e.get("Icon", ""), "path": f, "on": is_on(e)})
    out.sort(key=lambda a: (not a["on"], a["name"].lower()))
    print(json.dumps(out))


def cmd_set(i, on):
    os.makedirs(AUTO, exist_ok=True)
    dst = AUTO + "/" + i
    if on:
        if os.path.exists(dst):
            lines = [l for l in open(dst, encoding="utf-8").read().split("\n") if not l.startswith(("Hidden=", "X-GNOME-Autostart-enabled="))]
            open(dst, "w", encoding="utf-8").write("\n".join(lines))
        else:
            src = installed().get(i)
            if not src:
                sys.exit("no such app " + i)
            lines = open(src["path"], encoding="utf-8").read().rstrip("\n").split("\n")
            at = lines.index("[Desktop Entry]") + 1 if "[Desktop Entry]" in lines else 0
            lines.insert(at, TAG + "=true")   # made here: removed again when switched off
            open(dst, "w", encoding="utf-8").write("\n".join(lines) + "\n")
    elif os.path.exists(dst):
        # a copy made here is just removed; the app's own entry is switched off, so it stays known
        if TAG + "=true" in open(dst, encoding="utf-8").read():
            os.remove(dst)
        else:
            text = open(dst, encoding="utf-8").read().rstrip("\n").split("\n")
            text = [l for l in text if not l.startswith("Hidden=")]
            text.insert(1, "Hidden=true")
            open(dst, "w", encoding="utf-8").write("\n".join(text) + "\n")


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


def cmd_run():
    if systemd_autostarts():
        return
    for f in sorted(glob.glob(AUTO + "/*.desktop")):
        e = entry(f)
        if not is_on(e) or not e.get("Exec"):
            continue
        if not for_this_desktop(e) or e.get("TryExec") and not any(os.access(os.path.join(p, e["TryExec"]), os.X_OK) for p in os.environ.get("PATH", "").split(":")):
            continue
        args = [a for a in shlex.split(e["Exec"]) if not (len(a) == 2 and a[0] == "%")]
        try:
            subprocess.Popen(args, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
        except OSError:
            pass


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
