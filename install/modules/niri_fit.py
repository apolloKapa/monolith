#!/usr/bin/env python3
"""Monolith's niri config, made to fit the niri that's installed.

Monolith's config is written for the newest niri. An older one (a stable distro's) stops at the
first thing it doesn't know, a newer option or `include` itself, and then refuses the WHOLE
config: it runs its built-in one, with none of Monolith's keys and without starting the shell.
This asks niri itself (`niri validate`) and, for as long as it names a node it doesn't know,
turns that node into a comment and asks again. `include` not known: the included files are put
into config.kdl instead (as the installer did before).

    niri_fit.py DIR [NIRI]     DIR holds config.kdl; NIRI is the niri to ask (default: niri)

Says what it left out. Exit 0: niri takes the config now. 1: it still doesn't (what niri says is
printed), and the files are left as far as it got.
"""
import os
import re
import subprocess
import sys


def validate(niri, d):
    env = dict(os.environ, NO_COLOR="1")
    try:
        r = subprocess.run([niri, "validate", "-c", os.path.join(d, "config.kdl")], capture_output=True, text=True, env=env, timeout=60)
    except (OSError, subprocess.TimeoutExpired) as e:
        return False, str(e)
    return r.returncode == 0, r.stdout + r.stderr


def flatten(d):
    """each `include "x"` line of config.kdl replaced by x's contents"""
    main = os.path.join(d, "config.kdl")
    out = []
    for line in open(main, encoding="utf-8").read().split("\n"):
        m = re.match(r'\s*include\s+"([^"]+)"', line)
        if not m:
            out.append(line)
            continue
        out.append("")
        out.append(f"// ---- {m.group(1)} ----")
        try:
            out.append(open(os.path.join(d, m.group(1)), encoding="utf-8").read().rstrip("\n"))
        except OSError:
            pass
    open(main, "w", encoding="utf-8").write("\n".join(out))


def unknown(text):
    """the node niri doesn't know, from what `niri validate` printed: (file, first line, last
    line, its name), or None when the error is something else"""
    m = re.search(r"unexpected node `([^`]+)`", text)
    if not m:
        return None
    name = m.group(1)
    rest = text[m.start():]
    head = re.search(r"\[([^\]\n]+?):(\d+):\d+\]", rest)
    if not head:
        return None
    lines = rest[head.end():].split("\n")
    first = last = None
    prev = None
    for l in lines:
        n = re.match(r"\s*(\d+) │(.*)$", l)
        if n:
            num, body = int(n.group(1)), n.group(2)
            if "╭─▶" in body[:6]:
                first = num
            elif "├─▶" in body[:6] and first is not None:
                last = num
                break
            prev = num
            continue
        # (the line that underlines a one-line node, right under it)
        if re.match(r"\s*·", l) and first is None and prev is not None and ("┬" in l or "─" in l):
            first = last = prev
            break
        if l.startswith("Error:"):
            break
    if first is None or last is None:
        return None
    return head.group(1), first, last, name


def find(d, path):
    for p in (path, os.path.join(d, path), os.path.join(d, os.path.basename(path)), os.path.join(d, "config", os.path.basename(path))):
        if os.path.isfile(p):
            return p
    return None


def main():
    if len(sys.argv) < 2:
        print(__doc__)
        return 2
    d = sys.argv[1]
    niri = sys.argv[2] if len(sys.argv) > 2 else "niri"
    left, flat = [], False
    said = ""
    for _ in range(60):
        ok, said = validate(niri, d)
        if ok:
            break
        u = unknown(said)
        if not u:
            break
        path, first, last, name = u
        if name == "include":
            if flat:
                break
            flatten(d)
            flat = True
            continue
        f = find(d, path)
        if not f:
            break
        lines = open(f, encoding="utf-8").read().split("\n")
        if not (1 <= first <= last <= len(lines)) or name not in lines[first - 1]:
            break
        for i in range(first - 1, last):
            lines[i] = "// (not in this niri) " + lines[i]
        open(f, "w", encoding="utf-8").write("\n".join(lines))
        left.append(name)
    else:
        ok = False
    if flat:
        print("this niri can't split its config into files: it's all in config.kdl")
    if left:
        names = sorted(set(left))
        print("left out (this niri doesn't know them): " + ", ".join(f"{n} x{left.count(n)}" if left.count(n) > 1 else n for n in names))
    if not ok:
        print(said.strip())
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
