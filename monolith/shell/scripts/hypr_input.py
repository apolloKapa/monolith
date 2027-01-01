#!/usr/bin/env python3
"""Hyprland's options that Settings changes (Devices -> Keyboard & mouse, Windows, Animations).

    hypr_input.py read                        JSON of every option below: Monolith's value, else
                                              what Hyprland uses now
    hypr_input.py set KEY VALUE [KEY VALUE…]  several in one go are written together

The options, by their place in Hyprland's config ("input:touchpad:natural_scroll"): the keyboard
(repeat_delay, repeat_rate, numlock_by_default, kb_layout "us,gr", kb_variant, kb_options), the
mouse (sensitivity -1..1, accel_profile "flat" or "", scroll_factor, natural_scroll; the pointer
hidden while it's still, cursor:inactive_timeout in seconds, 0 never), the touchpad
(tap-to-click, natural_scroll, disable_while_typing), gaps (general:gaps_in, gaps_out), rounded
corners (decoration:rounding), the blur's strength (decoration:blur:size, passes: Settings ->
Appearance -> Effects -> Blur strength) and animations on or off (animations:enabled). The older names
without "input:" (scroll_factor, kb_layout…) are still taken.

Kept in Monolith's folder, ~/.config/hypr/monolith/input.lua (or .conf), loaded after your own
config, so it wins. The settings are kept as JSON on its first line. Hyprland reloads it by itself
(a new file once by `hyprctl reload`: it only watches files it has read).
"""
import json
import os
import re
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hypr_files as hf  # noqa: E402
from whole import one_at_a_time  # noqa: E402
import hypr_still  # noqa: E402

# numbers (lowest, highest, whole numbers only)
# (as far as Settings lets each go: with tighter limits here, a number typed past them was shown
# and set live, then cut back when the file was read)
KEYS = {"input:scroll_factor": (0.1, 5.0, False), "input:sensitivity": (-1.0, 1.0, False),
        "input:repeat_delay": (50, 3000, True), "input:repeat_rate": (1, 200, True),
        "general:gaps_in": (0, 100, True), "general:gaps_out": (0, 200, True), "decoration:rounding": (0, 100, True), "decoration:active_opacity": (0.1, 1.0, False), "decoration:inactive_opacity": (0.1, 1.0, False),
        "decoration:blur:size": (1, 20, True), "decoration:blur:passes": (1, 8, True),
        # (the pointer hidden after this many seconds without moving; 0 never)
        "cursor:inactive_timeout": (0, 3600, False)}
FLAGS = {"input:numlock_by_default", "input:natural_scroll", "input:touchpad:tap-to-click",
         "input:touchpad:natural_scroll", "input:touchpad:disable_while_typing", "animations:enabled"}
# text settings, and what each may hold (they go into the config as written)
TEXT = {"input:kb_layout": r"[A-Za-z0-9_]+(,[A-Za-z0-9_]+)*", "input:kb_variant": r"[A-Za-z0-9_,-]*",
        "input:kb_options": r"[A-Za-z0-9_:,+-]*", "input:accel_profile": r"(flat|adaptive)?"}


def full(k):
    """an option's whole name (the older ones were input's without saying)"""
    return k if ":" in k else "input:" + k


def saved():
    try:
        first = open(hf.path("input"), encoding="utf-8").readline()
        return {full(k): v for k, v in json.loads(first.split(" monolith ", 1)[1]).items()}
    except (OSError, IndexError, ValueError, AttributeError):
        return {}


def live(key):
    try:
        r = subprocess.run(["hyprctl", "getoption", key, "-j"], capture_output=True, text=True, timeout=5)
        o = json.loads(r.stdout)
        if key in TEXT:
            v = str(o.get("str") or "")
            return "" if v == "[[EMPTY]]" else v
        if key in FLAGS:
            return bool(o.get("int", o.get("bool", 0)))
        # (gaps are kept as four sides: the first)
        for f in ("float", "int"):
            if o.get(f) is not None:
                return o[f]
        for f in ("css", "custom"):
            if isinstance(o.get(f), str) and o[f].split():
                return int(float(o[f].split()[0]))
        return None
    except (OSError, ValueError, TypeError, subprocess.SubprocessError):
        return None


def tree(state, lua=False):
    """{"input:touchpad:tap-to-click": true} -> {"input": {"touchpad": {"tap-to-click": true}}}"""
    t = {}
    for k, v in sorted(state.items()):
        *path, last = k.split(":")
        at = t
        for p in path:
            at = at.setdefault(p, {})
        # (Lua names have _ where hyprland.conf has -: tap-to-click is tap_to_click there)
        at[last.replace("-", "_") if lua else last] = v
    return t


def lua_val(v):
    return ("true" if v else "false") if isinstance(v, bool) else (json.dumps(v) if isinstance(v, str) else str(v))


def lua_lines(t, depth):
    out, pad = [], "  " * depth
    for k, v in t.items():
        name = k if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", k) else '["%s"]' % k
        if isinstance(v, dict):
            out += [pad + name + " = {"] + lua_lines(v, depth + 1) + [pad + "},"]
        else:
            out.append("%s%s = %s," % (pad, name, lua_val(v)))
    return out


def conf_lines(t, depth):
    out, pad = [], "    " * depth
    for k, v in t.items():
        if isinstance(v, dict):
            out += [pad + k + " {"] + conf_lines(v, depth + 1) + [pad + "}"]
        else:
            out.append("%s%s = %s" % (pad, k, ("true" if v else "false") if isinstance(v, bool) else v))
    return out


def write(state):
    lua = hf.kind() == "lua"
    c = "--" if lua else "#"
    out = [c + " monolith " + json.dumps(state, separators=(",", ":")),
           c + " Written by Monolith (Settings -> Devices, Windows, Animations). Changes here are replaced."]
    out += (["hl.config({"] + lua_lines(tree(state, True), 1) + ["})"]) if lua else conf_lines(tree(state), 0)
    hf.migrate()
    # (written for the first time: hypr_files tells Hyprland to read its config again)
    hf.write("input", "\n".join(out) + "\n")


def main():
    a = sys.argv[1:]
    if not a or a[0] == "read":
        out = {}
        have = saved()
        for k in list(KEYS) + list(FLAGS) + list(TEXT):
            v = have.get(k)
            # (No animations holds them off: what they were before it)
            if v is None and k == "animations:enabled":
                v = hypr_still.was()
            out[k] = v if v is not None else live(k)
        print(json.dumps(out))
        return
    pairs = [(full(k), v) for k, v in zip(a[1::2], a[2::2])]
    if a[0] == "set" and pairs and len(a) % 2 == 1 and all(k in KEYS or k in TEXT or k in FLAGS for k, _ in pairs):
        state = saved()
        for k, text in pairs:
            if k in FLAGS:
                state[k] = text.lower() in ("1", "true", "on", "yes")
                continue
            if k in TEXT:
                if not re.fullmatch(TEXT[k], text):
                    print(json.dumps({"ok": False, "error": "Not a %s: %s" % (k, text)}))
                    return
                state[k] = text
                continue
            lo, hi, whole = KEYS[k]
            try:
                x = min(hi, max(lo, float(text)))
                state[k] = int(round(x)) if whole else round(x, 2)
            except ValueError:
                print(json.dumps({"ok": False, "error": "Not a number: " + text}))
                return
        write(state)
        print(json.dumps({"ok": True}))
        return
    sys.exit(__doc__)


if __name__ == "__main__":
    # (a change alone with the file: of two at once, the one that wrote last took the other's out)
    if sys.argv[1:2] == ["set"]:
        with one_at_a_time():
            main()
    else:
        main()
