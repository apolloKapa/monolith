#!/usr/bin/env python3
"""HDMI scaling on niri and Bedrock (Settings -> Displays): the borders niri with Monolith's
underscan patch (monolith/patches/niri-underscan.patch) gives a screen, or Bedrock by itself, kept in
~/.config/aquamarine/underscan (lines of "NAME H V" in pixels; the same file the aquamarine patch
reads on Hyprland).

    underscan.py read              JSON: {"patched", "restart", "outputs": {name: {"pct", "max", "driver", "can"}}}
                                   (on Bedrock what the screen really has and can take; "can" false:
                                   not on this connector)
    underscan.py set NAME PERCENT  the borders for that much smaller, then the screen off and on
                                   (niri reads them as it turns a screen on; Bedrock is told).
                                   JSON: {"ok"}, or with "why" ("gone", "cant", "file", "busy") and
                                   "error": nothing was changed then, in the file either
    underscan.py status            what HDMI scaling needs and has on this PC, in words (Hyprland,
                                   niri or Bedrock), to see why it doesn't work

Only some graphics drivers can draw the picture smaller: amdgpu and radeon (AMD) and nouveau
(NVIDIA's open driver). Intel's and NVIDIA's own don't have it, whatever the compositor does.
"""
import glob
import json
import os
import re
import shutil
import subprocess
import sys
import time

MAX = 128   # pixels of border per axis amdgpu takes at most
DRIVERS = ("amdgpu", "radeon", "nouveau")   # the ones with "underscan"


def driver(name):
    """the graphics driver of the card a connector is on ("" when it's not found)"""
    for c in glob.glob("/sys/class/drm/card*-" + name):
        card = os.path.basename(c).split("-", 1)[0]
        d = os.path.realpath("/sys/class/drm/%s/device/driver" % card)
        if os.path.isdir(d):
            return os.path.basename(d)
    return ""


def path():
    return os.path.join(os.environ.get("XDG_CONFIG_HOME") or os.path.expanduser("~/.config"), "aquamarine", "underscan")


def text():
    """the file as it is ("" when there's none). One that can't be read is an error (OSError): what
    other screens have in it would be written over (#1240)"""
    try:
        return open(path(), "rb").read()
    except FileNotFoundError:
        return b""


def lines():
    out = {}
    # (a letter that isn't text, in a note beside a line, doesn't matter)
    for l in text().decode("utf-8", "replace").splitlines():
        p = l.split()
        if len(p) >= 3 and re.match(r"^[0-9]+$", p[1]) and re.match(r"^[0-9]+$", p[2]):
            out[p[0]] = (int(p[1]), int(p[2]))
    return out


def write(b):
    p = path()
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p + ".tmp", "wb") as f:
        f.write(b)
    os.replace(p + ".tmp", p)


def bedrock():
    """on Bedrock, Monolith's own compositor (its names can be left behind under another desktop)"""
    if any(os.environ.get(k) for k in ("NIRI_SOCKET", "HYPRLAND_INSTANCE_SIGNATURE")):
        return False
    return bool(os.environ.get("BEDROCK_SOCKET")) or "bedrock" in os.environ.get("XDG_CURRENT_DESKTOP", "").lower().split(":")


def bedrock_bin():
    own = os.path.expanduser("~/.local/bin/bedrock")
    return own if os.access(own, os.X_OK) else shutil.which("bedrock")


def bedrock_ask():
    """Bedrock's screens with their borders, read from the file and set again as it's asked:
    {name: {"can", "h", "v", "max_h", "max_v", "width", "height"}}. None: it doesn't know HDMI
    scaling (an older one)"""
    try:
        r = subprocess.run([bedrock_bin() or "bedrock", "ipc", "underscan"], capture_output=True, text=True, timeout=5)
        v = json.loads(r.stdout) if r.returncode == 0 else None
    except (OSError, ValueError, subprocess.SubprocessError):
        return None
    return v if isinstance(v, dict) else None


def bedrock_outputs():
    """its screens as niri lists them (the size is all that's needed here), and their borders"""
    return {n: {"modes": [{"width": o["width"], "height": o["height"]}], "current_mode": 0, "borders": o}
            for n, o in (bedrock_ask() or {}).items() if isinstance(o, dict) and o.get("width") and o.get("height")}


def outputs():
    if bedrock():
        return bedrock_outputs()
    r = subprocess.run(["niri", "msg", "-j", "outputs"], capture_output=True, text=True, timeout=5)
    try:
        return json.loads(r.stdout or "{}")
    except ValueError:
        return {}


def size(o):
    """the screen's current mode (else its first): width, height in pixels"""
    modes = o.get("modes") or []
    i = o.get("current_mode")
    m = modes[i] if i is not None and i < len(modes) else (modes[0] if modes else None)
    return (m["width"], m["height"]) if m else (0, 0)


def patched():
    """niri with the patch names the file it reads. "yes" when the niri that's running has it,
    "restart" when only the installed one does (a running niri keeps the program it started with
    until you log out and in), else no"""
    def has(path):
        try:
            return b"aquamarine/underscan" in open(path, "rb").read()
        except OSError:
            return False
    if bedrock():
        if bedrock_ask() is not None:
            return "yes"
        return "restart" if has(bedrock_bin() or "") else "no"
    exe = shutil.which("niri")
    on_disk = bool(exe) and has(exe)
    try:
        pid = int(subprocess.run(["pgrep", "-u", str(os.getuid()), "-x", "niri"], capture_output=True, text=True).stdout.split()[0])
        running = os.readlink("/proc/%d/exe" % pid)
    except (IndexError, ValueError, OSError):
        return "yes" if on_disk else "no"
    if not running.endswith("(deleted)") and has("/proc/%d/exe" % pid):
        return "yes"
    return "restart" if on_disk else "no"


def limits(o):
    """the widest borders a screen takes: its own (Bedrock says them), else amdgpu's"""
    b = o.get("borders") or {}
    n = lambda k: b[k] if isinstance(b.get(k), int) else MAX
    return n("max_h"), n("max_v")


def no(why, error):
    print(json.dumps({"ok": False, "why": why, "error": error}))


def main():
    a = sys.argv[1:]
    if not a or a[0] == "read":
        try:
            have = lines()
        except OSError:
            have = {}
        res = {}
        for name, o in outputs().items():
            w, h = size(o)
            hb, vb = have.get(name, (0, 0))
            b = o.get("borders") or {}
            # (Bedrock: what the screen has, not what was asked for: the driver may give less, or
            # have been busy (#1235))
            if isinstance(b.get("h"), int):
                hb = b["h"]
            mh, mv = limits(o)
            res[name] = {"pct": round(hb * 100 / w, 1) if w and hb else 0,
                         "max": int(min(mh / w, mv / h) * 1000) / 10 if w and h else 0,
                         "driver": driver(name), "can": b.get("can") is not False}
        state = patched()
        print(json.dumps({"patched": state == "yes", "restart": state == "restart", "outputs": res}))
        return
    if a[0] == "set" and len(a) >= 3:
        name = a[1]
        if not re.match(r"^[A-Za-z0-9._-]+$", name):
            sys.exit(1)
        try:
            pct = max(0.0, min(15.0, float(a[2])))
        except ValueError:
            pct = 0.0
        o = outputs().get(name)
        if not o:
            return no("gone", "No screen " + name)
        if (o.get("borders") or {}).get("can") is False:
            return no("cant", name + " has no such setting")
        w, h = size(o)
        try:
            was = text()
            have = lines()
            if pct > 0 and w and h:
                mh, mv = limits(o)
                have[name] = (min(mh, round(w * pct / 100)), min(mv, round(h * pct / 100)))
            else:
                have.pop(name, None)
            write("".join("%s %d %d\n" % (n, hb, vb) for n, (hb, vb) in sorted(have.items())).encode())
        except OSError as e:
            return no("file", str(e))
        if bedrock():
            # (its word for this very screen: one unplugged meanwhile, or a driver that said no,
            # counted as done (#1234). The file goes back to what it was then)
            now = (bedrock_ask() or {}).get(name)
            if isinstance(now, dict) and now.get("can") and "err" not in now:
                print(json.dumps({"ok": True}))
                return
            try:
                write(was)
            except OSError:
                pass
            if not isinstance(now, dict):
                return no("gone", "No screen " + name)
            return no("busy", str(now["err"])) if "err" in now else no("cant", name + " has no such setting")
        # (niri sets them as a screen comes on: off and on again, if it's on)
        if o.get("current_mode") is not None:
            subprocess.run(["niri", "msg", "output", name, "off"], capture_output=True, timeout=5)
            time.sleep(0.8)
            subprocess.run(["niri", "msg", "output", name, "on"], capture_output=True, timeout=5)
        print(json.dumps({"ok": True}))


def status():
    hypr = bool(os.environ.get("HYPRLAND_INSTANCE_SIGNATURE"))
    rock = bedrock()
    print("Compositor:", "Hyprland" if hypr else "Bedrock" if rock else ("niri" if shutil.which("niri") else "unknown"))
    hdmi = sorted(os.path.basename(c).split("-", 1)[1] for c in glob.glob("/sys/class/drm/card*-HDMI-*"))
    for n in hdmi:
        try:
            st = open(glob.glob("/sys/class/drm/card*-" + n)[0] + "/status").read().strip()
        except (OSError, IndexError):
            st = "?"
        d = driver(n)
        print("  %s: %s, driver %s: %s" % (n, st, d or "?", "can do HDMI scaling" if d in DRIVERS else "has no HDMI scaling (only amdgpu, radeon and nouveau do)"))
    if not hdmi:
        print("  no HDMI ports found (a TV on a DisplayPort adapter shows as DP: not supported here)")
    if hypr:
        sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
        import hypr_monitors as hm
        state = hm.underscan_running()
        what = "aquamarine (Hyprland's display library)"
    else:
        state = patched()
        what = "Bedrock" if rock else "niri"
    if rock:
        print("Bedrock:", {"yes": "has HDMI scaling", "restart": "the one installed has HDMI scaling, the running one started before: log out and in",
                           "no": "this version has no HDMI scaling yet: run `monolith install --update`, then log out and in"}[state])
    else:
        print("Patch:", {"yes": what + " with Monolith's patch is running",
                         "restart": what + " is patched but the running one started before: log out and in",
                         "no": what + " isn't patched: run `monolith install`, turn on \"HDMI scaling for TVs\" in its menu, then log out and in"}[state])
    try:
        have = lines()
    except OSError as e:
        have = {}
        print("The borders' file couldn't be read:", e)
    print("Borders (%s):" % path(), ", ".join("%s %dx%d px" % (n, h, v) for n, (h, v) in sorted(have.items())) or "none set")
    if rock:
        return
    folder = os.path.join(os.environ.get("XDG_STATE_HOME") or os.path.expanduser("~/.local/state"), "monolith")
    try:
        print("Chosen in the installer:", open(os.path.join(folder, "hdmi-scaling")).read().strip() or "no")
    except OSError:
        print("Chosen in the installer: no")
    # (Arch, Fedora: what the build said last, when it isn't patched)
    log = os.path.join(folder, ("aquamarine" if hypr else "niri") + "-patched-build.log")
    if state != "yes" and os.path.exists(log):
        try:
            tail = open(log, encoding="utf-8", errors="replace").read().splitlines()[-12:]
            print("The last build's log ends (%s):" % log)
            for l in tail:
                print("   ", l)
        except OSError:
            pass


if __name__ == "__main__":
    if sys.argv[1:2] == ["status"]:
        status()
    else:
        main()
