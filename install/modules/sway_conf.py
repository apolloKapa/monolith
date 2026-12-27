#!/usr/bin/env python3
"""Monolith's part of a sway config.

    sway_conf.py on   <sway dir> <monolith command> <monolith|own> <niri keymap>
    sway_conf.py keys <sway dir> <monolith command> <monolith|own> <niri keymap>   (keys.conf again)
    sway_conf.py off  <sway dir>

on: in your config (made from sway's own, /etc/sway/config, when you have none) the lines that
start another bar or shell (bar { … } blocks, `exec waybar` and the like) are turned off: kept,
commented out with "# monolith-off: " in front. At its end one line loads Monolith's folder (with
a comment line above it: sway takes no comment at the end of a line):

    # monolith: Monolith's part (`monolith sway off` takes it out)
    include <sway dir>/monolith/*.conf

which holds start.conf (Monolith started at login), keys.conf (sway_keys.py) and look.conf. `off` takes the
include line out, turns the lines back on and removes the folder.
"""
import json
import os
import re
import shutil
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import merge_keys  # noqa: E402
import sway_keys  # noqa: E402

OFF = "# monolith-off: "
# (a key of yours Monolith's keys.conf binds too: off, as sway shows every overwritten key on its
# red "errors in your config" bar; on again when Monolith no longer binds it, or at `off`)
KEY_OFF = "# monolith-key-off: "
TAG = "# monolith: Monolith's part (`monolith sway off` takes it out)"


def ours(line, d):
    """Monolith's two lines at the config's end."""
    s = line.strip()
    return s == TAG or s == "include %s/monolith/*.conf" % d


def config_path(d):
    return os.path.join(d, "config")


def braces(s):
    """How many more { than } a line has, as sway counts them: none in a comment or in quotes."""
    n, q = 0, ""
    for i, ch in enumerate(s):
        if q:
            q = "" if ch == q else q
        elif ch in "\"'":
            q = ch
        elif ch == "#" and (not s[:i].strip() or (s[i - 1] in " \t" and s[i + 1:i + 2] in ("", " ", "\t"))):
            break
        elif ch in "{}":
            n += 1 if ch == "{" else -1
    return n


def block_end(lines, i):
    """The last line of the block that begins on line i (its { there, or alone on the next line);
    i itself for a line without one."""
    depth, j = braces(lines[i]), i
    if not depth and "{" not in lines[i] and i + 1 < len(lines) and lines[i + 1].strip() == "{":
        depth, j = 1, i + 1
    while depth > 0:
        j += 1
        if j == len(lines):
            sys.exit("line %d of your sway config opens a block that never ends" % (i + 1))
        depth += braces(lines[j])
    return j


def last_of(lines, i):
    """The last line of the command on line i: one ending in \\ goes on in the next (a comment doesn't)."""
    while i + 1 < len(lines) and lines[i].endswith("\\") and not lines[i].lstrip().startswith("#"):
        i += 1
    return i


def whole(lines, i, j):
    return " ".join(l.rstrip("\\").strip() for l in lines[i:j + 1])


def starts_left(d):
    """What else the exec lines turned off for another shell started: lines for Monolith's own file."""
    try:
        lines = open(config_path(d), encoding="utf-8", errors="replace").read().splitlines()
    except OSError:
        return []
    got, i = [], 0
    while i < len(lines):
        if not lines[i].startswith(OFF):
            i += 1
            continue
        end = i
        while end < len(lines) and lines[end].startswith(OFF):
            end += 1
        block = [l[len(OFF):] for l in lines[i:end]]
        j = last_of(block, 0)
        m = EXEC.match(whole(block, 0, j))
        left = merge_keys.without_shells(m.group(3)) if m else ""
        if left and left != m.group(3):
            got.append("exec%s %s%s" % (m.group(1) or "", m.group(2) or "", left))
        i += j + 1
    return got


EXEC = re.compile(r"^exec(_always)?\s+(--no-startup-id\s+)?(.+)$")


def turn_off(lines):
    """bar blocks, other shells' exec lines and sway's own wallpaper (`output … bg …`: Monolith draws
    it, and sway refuses a config whose picture isn't there, as Gentoo's default is) commented out;
    how many."""
    out, n, end = [], 0, -1
    for i, line in enumerate(lines):
        s = line.strip()
        if i <= end:
            out.append(OFF + line)
            continue
        if re.match(r"^bar\b", s) and not s.startswith("bar_"):
            # ("bar {" on one line and its "}" later; "bar id mode …" is one line)
            end = block_end(lines, i)
            out.append(OFF + line)
            n += 1
            continue
        if re.match(r"^output\s+\S+\s+(bg|background)\s", s):
            out.append(OFF + line)
            n += 1
            continue
        # (all of its lines: the first alone left the others behind as commands of their own)
        last = last_of(lines, i)
        m = EXEC.match(whole(lines, i, last))
        if m and merge_keys.autostart_off(m.group(3)):
            out.append(OFF + line)
            n += 1
            end = last
            continue
        out.append(line)
    return out, n


def niri_look():
    """Monolith's window look as your niri config has it (Settings writes it there): gaps, the
    border (on or off, width, colours) and the corners. Monolith's own when there's none."""
    look = {"layout|gaps": "10", "layout/border|on": True, "layout/border|width": "2",
            "border:active": "#ffffff", "border:inactive": "#555555", "window-rule|geometry-corner-radius": "8"}
    base = os.path.join(os.environ.get("XDG_CONFIG_HOME") or os.path.expanduser("~/.config"), "niri")
    def text(*names):
        for n in names:
            try:
                return open(os.path.join(base, n), encoding="utf-8", errors="replace").read()
            except OSError:
                pass
        return ""
    strip = lambda t: re.sub(r"//[^\n]*", "", t)
    lay = strip(text("config/layout.kdl", "config.kdl"))
    m = re.search(r"(?m)^\s*gaps\s+(\d+)", lay)
    if m:
        look["layout|gaps"] = m.group(1)
    m = re.search(r"(?s)\bborder\s*\{(.*?)\}", lay)
    if m:
        b = m.group(1)
        if re.search(r"(?m)^\s*off\s*$", b):
            look["layout/border|on"] = False
        w = re.search(r"(?m)^\s*width\s+(\d+)", b)
        if w:
            look["layout/border|width"] = w.group(1)
        for k, name in (("border:active", "active-color"), ("border:inactive", "inactive-color")):
            c = re.search(name + r'\s+"(#[0-9A-Fa-f]{6})', b)
            if c:
                look[k] = c.group(1)
    m = re.search(r"geometry-corner-radius\s+(\d+)", strip(text("config/rules.kdl", "config.kdl")))
    if m:
        look["window-rule|geometry-corner-radius"] = m.group(1)
    return look


def swayfx():
    """SwayFX (sway with round corners) takes corner_radius; plain sway refuses it."""
    try:
        return "swayfx" in subprocess.run(["sway", "--version"], capture_output=True, text=True, timeout=10).stdout.lower()
    except (OSError, subprocess.SubprocessError):
        return False


def look_text(look):
    """look.conf: Monolith's look as sway lines (settings.conf, read after it, has Settings' changes)."""
    on, w = look["layout/border|on"], look["layout/border|width"]
    border = "pixel %s" % w if on else "none"
    a, i = look["border:active"], look["border:inactive"]
    lines = ["# Monolith's look (yours, from its niri config): no title bars, its border, gaps" +
             (", round corners (SwayFX)" if swayfx() else "") + ".",
             "# Made by `monolith sway on`; Settings' changes go in settings.conf, which comes after this.",
             "default_border " + border, "default_floating_border " + border,
             "gaps inner " + look["layout|gaps"],
             "client.focused %s %s #000000 %s %s" % (a, a, a, a),
             "client.focused_inactive %s %s #ffffff %s %s" % (i, i, i, i),
             "client.unfocused %s %s #ffffff %s %s" % (i, i, i, i),
             "client.urgent #9b0000 #9b0000 #ffffff #9b0000 #9b0000"]
    if swayfx():
        lines.append("corner_radius " + look["window-rule|geometry-corner-radius"])
    lines += ["# the screenshot editor floats; Steam's toasts float, without a border or taking the keyboard",
              'for_window [app_id="^monolith-shot-editor$"] floating enable',
              'for_window [title="^notificationtoasts_"] floating enable, border none',
              'no_focus [title="^notificationtoasts_"]']
    return "\n".join(lines) + "\n"


def seed_settings(part, look):
    """settings.json given the look for what Settings hasn't set on sway yet, so its rows show it
    and keep it (Settings writes settings.conf from this file)."""
    p = os.path.join(part, "settings.json")
    try:
        m = json.load(open(p, encoding="utf-8"))
    except (OSError, ValueError):
        m = {}
    if not isinstance(m, dict):
        return
    changed = False
    for k, v in look.items():
        if k == "window-rule|geometry-corner-radius" and not swayfx():
            continue
        if k not in m:
            m[k] = v
            changed = True
    if changed:
        with open(p, "w", encoding="utf-8") as f:
            json.dump(m, f, indent=2)

def cursor_line():
    """The cursor theme Monolith's Appearance page set (it writes GTK's settings.ini), for sway too."""
    ini = os.path.join(os.environ.get("XDG_CONFIG_HOME") or os.path.expanduser("~/.config"), "gtk-3.0", "settings.ini")
    got = {}
    try:
        for line in open(ini, encoding="utf-8", errors="replace"):
            k, _, v = line.partition("=")
            got[k.strip()] = v.strip()
    except OSError:
        pass
    theme, size = got.get("gtk-cursor-theme-name", ""), got.get("gtk-cursor-theme-size", "24")
    if not re.match(r"^[A-Za-z0-9_.+-]+$", theme):
        return ""
    return "seat * xcursor_theme %s %s\n" % (theme, size if size.isdigit() else "24")


BIND = re.compile(r"^bind(?:sym|code)\s+((?:--\S+\s+)*)(\S+)\s+\S")


def taken_keys(keys):
    """keys.conf's lines as trigger signatures."""
    out = set()
    for k in keys:
        m = BIND.match(k)
        if m:
            out.add(sway_keys.sig(m.group(2)))
    return out


def keys_off(d, keys):
    """Your config's top-level bindsym lines for keys Monolith binds turned off, the others it had
    turned off on again; how many are off."""
    cfg = config_path(d)
    if not os.path.isfile(cfg):
        return 0
    taken = taken_keys(keys)
    lines = open(cfg, encoding="utf-8", errors="surrogateescape").read().splitlines()
    out, variables, depth, n = [], {}, 0, 0
    plain = [l[len(KEY_OFF):] if l.startswith(KEY_OFF) else l for l in lines]
    i = 0
    while i < len(plain):
        last = last_of(plain, i)
        group, s = plain[i:last + 1], whole(plain, i, last)
        i = last + 1
        m = re.match(r"^set\s+(\$\S+)\s+(.+)$", s)
        if m and not depth:
            variables[m.group(1)] = m.group(2).strip()
        m = BIND.match(s) if not depth else None
        if m and not s.endswith("{"):
            t = m.group(2)
            for k, v in sorted(variables.items(), key=lambda x: -len(x[0])):
                t = t.replace(k, v)
            if sway_keys.sig(t) in taken:
                out += [KEY_OFF + l for l in group]
                n += 1
                continue
        elif not group[0].startswith(OFF):
            # (a mode "resize" { … } block's keys are its own: left alone)
            depth = max(0, depth + braces(s))
        out += group
    if out != lines:
        # (your config: a whole file or none of it, and bytes that aren't UTF-8 as they were)
        merge_keys.write_text(cfg, "\n".join(out) + "\n")
    return n


def write_part(d, monolith, mode, keymap):
    part = os.path.join(d, "monolith")
    os.makedirs(part, exist_ok=True)
    with open(os.path.join(part, "start.conf"), "w", encoding="utf-8") as f:
        f.write("# Made by Monolith (`monolith sway on`); `monolith sway off` takes it out.\n"
                "# Apps started from sway learn where the desktop is; then Monolith's shell.\n"
                "# (Qt apps take qt6ct's look in this session only: sway has no setting of its own for it)\n"
                "exec sh -c 'command -v dbus-update-activation-environment >/dev/null && "
                "dbus-update-activation-environment WAYLAND_DISPLAY SWAYSOCK XDG_CURRENT_DESKTOP "
                "QT_QPA_PLATFORMTHEME=${QT_QPA_PLATFORMTHEME:-qt6ct}; true'\n"
                "exec %s start --login\n" % monolith)
        left = starts_left(d)
        if left:
            f.write("# (started with another shell's bar, on the same line of your config)\n" + "\n".join(left) + "\n")
    # (Monolith's look, as on niri; settings.conf, read after it, holds what Settings changes)
    with open(os.path.join(part, "look.conf"), "w", encoding="utf-8") as f:
        look = niri_look()
        f.write(look_text(look) + cursor_line())
    seed_settings(part, look)
    return write_keys(d, monolith, mode, keymap)


def write_keys(d, monolith, mode, keymap):
    """keys.conf alone (Settings changed a shortcut)."""
    part = os.path.join(d, "monolith")
    # (your keys read with Monolith's earlier turn-offs back on, so `own` sees what you bound)
    keys_off(d, [])
    keys = sway_keys.translate(keymap, monolith, mode, config_path(d))
    keys_off(d, keys)
    with open(os.path.join(part, "keys.conf"), "w", encoding="utf-8") as f:
        f.write("# Monolith's keys (%s), made from its niri keymap; `monolith sway keys monolith|own` makes them again.\n" % (
            "its whole layout" if mode == "monolith" else "only its shell's, on keys you leave free"))
        f.write("\n".join(keys) + "\n")
    with open(os.path.join(part, "keys"), "w", encoding="utf-8") as f:
        f.write(mode + "\n")
    return len(keys)


def on(d, monolith, mode, keymap):
    cfg = config_path(d)
    if not os.path.isfile(cfg):
        os.makedirs(d, exist_ok=True)
        for base in ("/etc/sway/config", "/usr/local/etc/sway/config", "/etc/xdg/sway/config"):
            if os.path.isfile(base):
                shutil.copy(base, cfg)
                break
        else:
            open(cfg, "w").close()
    lines = open(cfg, encoding="utf-8", errors="surrogateescape").read().splitlines()
    lines, n = turn_off(lines)
    lines = [l for l in lines if not ours(l, d)]
    lines += [TAG, "include %s/monolith/*.conf" % d]
    merge_keys.write_text(cfg, "\n".join(lines) + "\n")
    k = write_part(d, monolith, mode, keymap)
    print("ok: %d keys, %d lines turned off" % (k, n))


def off(d):
    cfg = config_path(d)
    if os.path.isfile(cfg):
        lines = open(cfg, encoding="utf-8", errors="surrogateescape").read().splitlines()
        lines = [l[len(KEY_OFF):] if l.startswith(KEY_OFF) else l for l in lines]
        lines = [l[len(OFF):] if l.startswith(OFF) else l for l in lines if not ours(l, d)]
        merge_keys.write_text(cfg, "\n".join(lines) + "\n")
    shutil.rmtree(os.path.join(d, "monolith"), ignore_errors=True)
    print("ok")


if __name__ == "__main__":
    a = sys.argv[1:]
    if len(a) == 5 and a[0] == "on":
        on(a[1], a[2], a[3], a[4])
    elif len(a) == 5 and a[0] == "keys":
        print("ok: %d keys" % write_part(a[1], a[2], a[3], a[4]))
    elif len(a) == 2 and a[0] == "off":
        off(a[1])
    else:
        sys.exit(__doc__)
