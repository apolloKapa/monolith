#!/usr/bin/env python3
"""Settings -> Animations -> No animations, on Hyprland: every window and workspace animation off,
over whatever is set for them, in a file of its own (~/.config/hypr/monolith/still.lua or .conf).

    hypr_still.py on      the file made (what animations:enabled was is kept on its second line)
    hypr_still.py off     the file gone: everything as it's set
"""
import json
import os
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hypr_files as hf  # noqa: E402


def was():
    """What animations:enabled was before No animations; None: it isn't on, or it's not known."""
    try:
        with open(hf.path("still"), encoding="utf-8") as f:
            for line in f:
                if " was " in line and line.startswith(hf.comment()):
                    return json.loads(line.split(" was ", 1)[1])
    except (OSError, ValueError):
        pass
    return None


def on():
    import hypr_input
    if os.path.exists(hf.path("still")):
        return
    # (asked before the file is there. Not known: on, as Hyprland starts out)
    before = hypr_input.live("animations:enabled")
    text = "%s was %s\n" % (hf.comment(), json.dumps(True if before is None else bool(before)))
    text += "hl.config({ animations = { enabled = false } })\n" if hf.kind() == "lua" else "animations {\n    enabled = false\n}\n"
    hf.migrate()
    hf.write("still", text)


def off():
    gone = False
    # (either format's: the main config may have changed since)
    for e in (".lua", ".conf"):
        p = os.path.join(hf.FOLDER, "still" + e)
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


if __name__ == "__main__":
    what = sys.argv[1] if len(sys.argv) > 1 else ""
    if what == "on":
        on()
    elif what == "off":
        off()
    else:
        sys.exit(__doc__)
