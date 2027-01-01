#!/usr/bin/env python3
"""Windows and panels coming, going and moving on Hyprland (Settings -> Animations -> Windows &
panels), and what goes with them: fades, the border's colour, the special workspace, zoom.

    hypr_moves.py apply '<json>'   a list of {"leaf": "windowsIn", "on": true, "speed": 3.8,
                                   "curve": {"bezier": [x1, y1, x2, y2]} or {"spring": [stiffness, damping], "ratio": r},
                                   "style": "popin 87%"}; an empty list: the file goes

Written to ~/.config/hypr/monolith/moves.lua (or .conf), loaded by Monolith's init after your own
config. Only what you set in Settings is in it; the rest stays as your config has it.
"""
import json
import os
import re
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hypr_files as hf  # noqa: E402

LEAVES = {"windowsIn", "windowsOut", "windowsMove", "layersIn", "layersOut", "border", "fade", "specialWorkspace",
          "borderangle", "zoomFactor", "monitorAdded"}
STYLE = re.compile(r"^(popin \d{1,3}%|slide( (top|bottom|left|right))?|slidevert|fade|gnomed|once|loop)$")


def num(x):
    return ("%.4f" % float(x)).rstrip("0").rstrip(".") or "0"


def lines(items, lua):
    c = "--" if lua else "#"
    out = [c + " Windows and panels (Settings -> Animations -> Windows & panels). Written by Monolith: changes here are replaced."]
    for it in items:
        leaf = it.get("leaf")
        if leaf not in LEAVES:
            continue
        if not it.get("on"):
            out.append('hl.animation({ leaf = "%s", enabled = false })' % leaf if lua else "animation = %s, 0" % leaf)
            continue
        name = "monolith_" + leaf
        curve = it.get("curve") or {}
        speed = max(0.1, float(it.get("speed", 4)))
        style = it.get("style") or ""
        if style and not STYLE.match(style):
            style = ""
        spring = curve.get("spring")
        if spring and lua:
            out.append('hl.curve("%s", { type = "spring", mass = 1, stiffness = %s, damping = %s })' % (name, num(spring[0]), num(spring[1])))
            kind = "spring"
        else:
            if spring:
                # (a classic hyprland.conf has no springs: a curve that goes past the end about as far)
                z = float(curve.get("ratio", 1))
                b = [0.23, 1, 0.32, 1] if z >= 0.95 else [0.34, 1 + (1 - z) * 1.3, 0.64, 1]
            else:
                b = curve.get("bezier") or [0.23, 1, 0.32, 1]
            b = [num(x) for x in b]
            kind = "bezier"
            out.append('hl.curve("%s", { type = "bezier", points = { {%s, %s}, {%s, %s} } })' % (name, *b) if lua
                       else "bezier = %s, %s, %s, %s, %s" % (name, *b))
        if lua:
            out.append('hl.animation({ leaf = "%s", enabled = true, speed = %s, %s = "%s"%s })' % (leaf, num(speed), kind, name, ', style = "%s"' % style if style else ""))
        else:
            out.append("animation = %s, 1, %s, %s%s" % (leaf, num(speed), name, ", " + style if style else ""))
    return out


def apply(items):
    items = [i for i in items if isinstance(i, dict) and i.get("leaf") in LEAVES]
    if not items:
        gone = False
        for e in (".lua", ".conf"):
            p = os.path.join(hf.FOLDER, "moves" + e)
            if os.path.exists(p):
                os.remove(p)
                gone = True
        if gone:
            hf.rebuild()
            if os.environ.get("HYPRLAND_INSTANCE_SIGNATURE"):
                try:
                    subprocess.run(["hyprctl", "reload"], capture_output=True, timeout=5)
                except (OSError, subprocess.SubprocessError):
                    pass
        return
    hf.migrate()
    text = "\n".join(lines(items, hf.kind() == "lua")) + "\n"
    try:
        if open(hf.path("moves"), encoding="utf-8").read() == text:
            return
    except OSError:
        pass
    hf.write("moves", text)


if __name__ == "__main__":
    if len(sys.argv) > 2 and sys.argv[1] == "apply":
        apply(json.loads(sys.argv[2]))
        print("ok")
    else:
        sys.exit(__doc__)
