#!/usr/bin/env python3
"""What Settings shows on niri, read once for another desktop to start from.

Monolith keeps your desktop settings (screens, borders, cursor, keyboard, mouse, gaps, each
screen's workspaces) in niri's config. On mango, DriftWM, sway or Umbriel they'd start from that
desktop's own otherwise: other borders, another cursor, one keyboard layout and every screen at its
preferred mode. Each desktop's script maps these values to its own settings, and only fills what
isn't set there yet.

    niri_seed.py [NIRI_DIR]     JSON: {"gap": 4, "border_on": false, …, "outputs": {"DP-1": {…}}}
"""
import json
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
CONF = os.environ.get("XDG_CONFIG_HOME") or os.path.join(os.path.expanduser("~"), ".config")

LOOK = {
    "gap": "layout|gaps", "radius": "window-rule|geometry-corner-radius",
    "border_width": "layout/border|width", "border_active": "layout/border|active-color", "border_inactive": "layout/border|inactive-color",
    "cursor_theme": "cursor|xcursor-theme", "cursor_size": "cursor|xcursor-size",
    "kb_layout": "input/keyboard/xkb|layout", "kb_options": "input/keyboard/xkb|options",
    "repeat_delay": "input/keyboard|repeat-delay", "repeat_rate": "input/keyboard|repeat-rate",
    "mouse_speed": "input/mouse|accel-speed", "mouse_profile": "input/mouse|accel-profile",
    "touchpad_speed": "input/touchpad|accel-speed", "touchpad_profile": "input/touchpad|accel-profile",
}
FLAGS = {
    "numlock": "input/keyboard|numlock", "mouse_natural": "input/mouse|natural-scroll",
    "touchpad_tap": "input/touchpad|tap", "touchpad_natural": "input/touchpad|natural-scroll", "touchpad_dwt": "input/touchpad|dwt",
}
NUMBERS = {"gap", "radius", "border_width", "cursor_size", "repeat_delay", "repeat_rate", "mouse_speed", "touchpad_speed"}


def outputs_named(ndir):
    """The screens niri's config names (output "DP-1" { … }), in its files."""
    names = []
    for root, _, files in os.walk(ndir):
        for f in sorted(files):
            if not f.endswith(".kdl"):
                continue
            try:
                t = open(os.path.join(root, f), encoding="utf-8").read()
            except OSError:
                continue
            for n in re.findall(r'(?m)^\s*output\s+"([^"]+)"\s*\{', t):
                if n not in names:
                    names.append(n)
    return names


def text(x):
    return x.strip().strip('"') if isinstance(x, str) else None


def read(ndir):
    if not os.path.isdir(ndir):
        return {}
    outs = outputs_named(ndir)
    specs = list(LOOK.values()) + list(FLAGS.values()) + ["layout/border|off", "layout/border|on", "animations|off", "input|focus-follows-mouse"]
    for o in outs:
        specs += ['output "%s"|%s' % (o, f) for f in ("mode", "scale", "transform", "position", "off")]
    try:
        r = subprocess.run([sys.executable, os.path.join(HERE, "niri_conf.py"), "json", ndir] + specs,
                           capture_output=True, text=True, timeout=20)
        v = json.loads(r.stdout or "{}")
    except (OSError, subprocess.SubprocessError, ValueError):
        return {}
    got = {}
    for k, spec in LOOK.items():
        t = text(v.get(spec))
        if not t:
            continue
        if k in NUMBERS:
            try:
                n = float(t)
            except ValueError:
                continue
            got[k] = int(n) if n == int(n) and k not in ("mouse_speed", "touchpad_speed") else n
        elif k.startswith("border_") and k != "border_width":
            got[k] = t if re.fullmatch(r"#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?", t) else None
            if got[k] is None:
                del got[k]
        else:
            got[k] = t
    for k, spec in FLAGS.items():
        if spec in v:
            got[k] = v[spec] is not None
    # (borders: niri's "off", or no "on", is none)
    # (niri draws none unless its border block is there without "off", or says "on")
    got["border_on"] = v.get("layout/border|on") is not None or (v.get("layout/border|off") is None and v.get("layout/border|width") is not None)
    got["animations"] = v.get("animations|off") is None
    got["focus_follows_mouse"] = v.get("input|focus-follows-mouse") is not None
    screens = {}
    for o in outs:
        q = lambda f: v.get('output "%s"|%s' % (o, f))
        s = {}
        if q("off") is not None:
            s["off"] = True
        m = text(q("mode"))
        if m and re.fullmatch(r"[1-9][0-9]*x[1-9][0-9]*(@[0-9]+(\.[0-9]+)?)?", m):
            s["mode"] = m
        try:
            sc = float(text(q("scale")) or "")
            if 0.25 <= sc <= 8:
                s["scale"] = sc
        except ValueError:
            pass
        tr = text(q("transform"))
        if tr in ("normal", "90", "180", "270", "flipped", "flipped-90", "flipped-180", "flipped-270"):
            s["transform"] = tr
        pos = re.findall(r"[xy]=(-?\d+)", text(q("position")) or "")
        if len(pos) == 2:
            s["position"] = [int(pos[0]), int(pos[1])]
        if s:
            screens[o] = s
    got["outputs"] = screens
    # (each screen's number of workspaces, as Settings → Workspaces has it; none: made as used)
    try:
        r = subprocess.run([sys.executable, os.path.join(HERE, "workspaces.py"), "read"], capture_output=True, text=True, timeout=20)
        counts = json.loads(r.stdout or "{}")
    except (OSError, subprocess.SubprocessError, ValueError):
        counts = {}
    got["workspaces"] = {o: n for o, n in (counts.items() if isinstance(counts, dict) else [])
                         if isinstance(n, int) and not isinstance(n, bool) and 1 <= n <= 64}
    return got


if __name__ == "__main__":
    print(json.dumps(read(sys.argv[1] if len(sys.argv) > 1 else os.path.join(CONF, "niri"))))
