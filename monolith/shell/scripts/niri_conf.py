#!/usr/bin/env python3
"""Change one setting in a niri config file, leaving the rest of the file (comments, order,
everything you wrote) as it is. niri reloads the file by itself.

    niri_conf.py set  FILE BLOCK KEY VALUE...   set `KEY VALUE...` inside BLOCK (added if missing)
    niri_conf.py flag FILE BLOCK KEY on|off     a line that is just `KEY` (like `off`, `tap`)
    niri_conf.py get  FILE BLOCK KEY            print the value, nothing if unset
    niri_conf.py unset FILE BLOCK KEY           remove the KEY line (niri's default again)

    niri_conf.py json FILE BLOCK|KEY...         several values as JSON (null = unset, "" = a bare flag)
    niri_conf.py rules DIR SECTION on|off       window rules for every window (no app or title
                                                 match) that set SECTION (border, focus-ring,
                                                 shadow) turned on or off with the layout's
    niri_conf.py rules DIR SECTION set KEY VAL   the same rules' KEY in SECTION, where they set one
    niri_conf.py opacity DIR FOCUSED UNFOCUSED   Monolith's window opacity rules (0.1..1; both 1: none)

A KEY can also be a small block (`window-open { duration-ms 150; curve "ease-out-expo"; }`):
set writes it on one line, replacing it whether it was on one line or spread over several, and
get gives it on one line ("{ duration-ms 150; curve ... }").
BLOCK is a path of node headers split by '/', e.g. 'input/mouse' or 'output "DP-1"'; '-' is the
top level. Values are written as given: quote strings yourself ('"us,de"').
FILE can be niri's config folder (~/.config/niri): then the file that already has the block is
used (config.kdl or one it includes from config/), else config.kdl.
"""
import glob
import json
import os
import re
import sys


def strip_comment(line):
    out, in_str, i = [], False, 0
    while i < len(line):
        ch = line[i]
        if ch == '"' and (i == 0 or line[i - 1] != "\\"):
            in_str = not in_str
        if not in_str and line.startswith("//", i):
            break
        out.append(ch)
        i += 1
    return "".join(out)


def find_block(lines, path, start=0, end=None, depth_indent=""):
    """Return (open_line, close_line) of the block at `path` inside lines[start:end]."""
    end = len(lines) if end is None else end
    head, rest = path[0], path[1:]
    pat = re.compile(r"^\s*" + re.escape(head) + r"\s*\{\s*$")
    depth = 0
    i = start
    while i < end:
        code = strip_comment(lines[i])
        if depth == 0 and pat.match(code):
            # find its closing brace
            d, j = 0, i
            while j < end:
                c = strip_comment(lines[j])
                d += c.count("{") - c.count("}")
                if d == 0:
                    break
                j += 1
            if not rest:
                return i, j
            return find_block(lines, rest, i + 1, j)
        depth += code.count("{") - code.count("}")
        i += 1
    return None


def ensure_block(lines, path):
    """Find the block, creating it (and its parents) when missing."""
    for n in range(1, len(path) + 1):
        if find_block(lines, path[:n]) is None:
            if n == 1:
                if lines and lines[-1].strip():
                    lines.append("")
                lines += [path[0] + " {", "}"]
            else:
                o, c = find_block(lines, path[: n - 1])
                ind = indent_of(lines, o)
                lines[c:c] = [ind + path[n - 1] + " {", ind + "}"]
    return find_block(lines, path)


def key_line(lines, o, c, key):
    pat = re.compile(r"^\s*" + re.escape(key) + r"(\s|$)")
    d = 0
    for i in range(o + 1, c):
        code = strip_comment(lines[i])
        if d == 0 and pat.match(code):
            return i
        d += code.count("{") - code.count("}")
    return None


def indent_of(lines, o):
    if o < 0:
        return ""
    return re.match(r"^\s*", lines[o]).group(0) + "    "


def read_lines(file):
    try:
        with open(file) as f:
            text = f.read()
    except FileNotFoundError:
        text = ""
    lines = text.split("\n")
    if lines and lines[-1] == "":
        lines.pop()
    return lines


def block_of(lines, path):
    if not path:
        return -1, len(lines)
    return find_block(lines, path)


def pick_file(target, path, key=None):
    """A folder: the file that has the block's top node (or, at the top level, the key),
    else config.kdl."""
    if not os.path.isdir(target):
        return target
    main = os.path.join(target, "config.kdl")
    files = [main] + sorted(glob.glob(os.path.join(target, "config", "*.kdl")))
    if path:
        for f in files:
            # (Settings -> Animations -> No animations puts its own `animations { off }` in Monolith's
            # file: what you set for them is somewhere else, and stays)
            if path[0] == "animations" and os.path.basename(f) == "monolith-shell.kdl":
                continue
            if find_block(read_lines(f), path[:1]):
                return f
    elif key:
        for f in files:
            ls = read_lines(f)
            if key_line(ls, -1, len(ls), key) is not None:
                return f
    return main


def key_end(lines, k):
    """The last line of the KEY at line k: itself, or the closing brace of a block it opens."""
    d, j = 0, k
    while j < len(lines):
        c = strip_comment(lines[j])
        d += c.count("{") - c.count("}")
        if d <= 0:
            return j
        j += 1
    return k


def value_of(lines, path, key):
    b = block_of(lines, path)
    if not b:
        return None
    k = key_line(lines, *b, key)
    if k is None:
        return None
    e = key_end(lines, k)
    if e == k:
        return strip_comment(lines[k]).strip()[len(key):].strip()
    # a block over several lines: on one line, its statements split by ";"
    first = strip_comment(lines[k]).strip()[len(key):].strip()
    inner = [strip_comment(l).strip().rstrip(";") for l in lines[k + 1:e]]
    inner = [x for x in inner if x]
    return first.rstrip("{").strip() + ("{ " + "; ".join(inner) + "; }" if inner else "{ }")


def config_files(target):
    """niri's config file and the ones it includes from config/ (a folder given), or the file."""
    if os.path.isdir(target):
        main = os.path.join(target, "config.kdl")
        return [main] + sorted(glob.glob(os.path.join(target, "config", "*.kdl")))
    return [target]


def general_rules(lines):
    """(open, close) of each top-level window-rule that applies to every window: its matches (if
    any) name no app or title (a rule for one app is that app's business)."""
    out, i, n = [], 0, len(lines)
    pat = re.compile(r"^\s*window-rule\s*\{\s*$")
    while i < n:
        if pat.match(strip_comment(lines[i])):
            d, j = 0, i
            while j < n:
                c = strip_comment(lines[j])
                d += c.count("{") - c.count("}")
                if d == 0:
                    break
                j += 1
            body = [strip_comment(x) for x in lines[i + 1:j]]
            if not any(re.match(r"^\s*(match|exclude)\b.*\b(app-id|title)=", b) for b in body):
                out.append((i, j))
            i = j + 1
            continue
        i += 1
    return out


def rules(target, section, args):
    """Keep window rules for every window in step with the layout (see the usage above): a rule
    that turns borders on for all tiled windows otherwise overrode the Borders switch for good."""
    for file in config_files(target):
        lines = read_lines(file)
        changed = False
        for o, c in reversed(general_rules(lines)):
            blk = find_block(lines, [section], o + 1, c)
            if blk is None:
                continue
            bo, bc = blk
            if args[0] in ("on", "off"):
                want, drop = ("on", "off") if args[0] == "on" else ("off", "on")
                k = key_line(lines, bo, bc, drop)
                if k is not None:
                    del lines[k]; bc -= 1; changed = True
                if key_line(lines, bo, bc, want) is None:
                    lines.insert(bc, indent_of(lines, bo) + want); changed = True
            elif args[0] == "set" and len(args) >= 3:
                k = key_line(lines, bo, bc, args[1])
                if k is not None:
                    new = indent_of(lines, bo) + args[1] + " " + " ".join(args[2:])
                    if lines[k] != new:
                        lines[k] = new; changed = True
        if changed:
            with open(file, "w") as f:
                f.write("\n".join(lines) + "\n")


OPACITY_START = "// >>> monolith window opacity (Settings -> Windows; changed there) >>>"
OPACITY_END = "// <<< monolith window opacity <<<"


def opacity(target, focused, unfocused):
    """Settings -> Windows -> Window opacity: two window rules of Monolith's, between markers at the
    end of the file with niri's window rules (a later rule wins in niri), one for every window and
    one for those not focused. Both 1: taken out. Monolith's own Settings is left alone (its glass
    is see-through already)."""
    f = min(1.0, max(0.1, float(focused)))
    u = min(1.0, max(0.1, float(unfocused)))
    files = config_files(target)
    # (the file that has Monolith's rules already, else the one with window rules, else config.kdl)
    pick = next((x for x in files if OPACITY_START in "\n".join(read_lines(x))), None) \
        or next((x for x in files if any(re.match(r"^\s*window-rule\s*\{", strip_comment(l)) for l in read_lines(x))), None) \
        or files[0]
    for file in files:
        lines = read_lines(file)
        if OPACITY_START not in lines and file != pick:
            continue
        if OPACITY_START in lines:
            i = lines.index(OPACITY_START)
            j = lines.index(OPACITY_END, i) if OPACITY_END in lines[i:] else i
            # (with the blank line put before it)
            if i > 0 and lines[i - 1] == "":
                i -= 1
            del lines[i:j + 1]
        if file == pick and (f < 1.0 or u < 1.0):
            num = lambda x: ("%.2f" % x).rstrip("0").rstrip(".")
            lines += ["", OPACITY_START,
                      "window-rule {", '    exclude app-id="^monolith-settings$"', "    opacity " + num(f), "}",
                      "window-rule {", "    match is-focused=false", '    exclude app-id="^monolith-settings$"', "    opacity " + num(u), "}",
                      OPACITY_END]
        with open(file, "w") as fh:
            fh.write("\n".join(lines) + "\n")


def main():
    cmd, target = sys.argv[1:3]
    # (on Bedrock niri's config is niri's: whatever asks, it's only read there)
    if cmd not in ("get", "json") and os.environ.get("BEDROCK_SOCKET") and not os.environ.get("NIRI_SOCKET"):
        sys.exit("niri_conf.py: on Bedrock, niri's config isn't changed")
    if cmd == "opacity":
        opacity(target, sys.argv[3], sys.argv[4])
        return
    if cmd == "rules":
        rules(target, sys.argv[3], sys.argv[4:])
        return
    if cmd == "json":
        out = {}
        for spec in sys.argv[3:]:
            block, key = spec.split("|", 1)
            path = [p for p in block.split("/") if p and p != "-"]
            out[spec] = value_of(read_lines(pick_file(target, path, key)), path, key)
        print(json.dumps(out))
        return
    block, key = sys.argv[3:5]
    args = sys.argv[5:]
    path = [p for p in block.split("/") if p and p != "-"]
    file = pick_file(target, path, key)
    lines = read_lines(file)

    if cmd == "get":
        v = value_of(lines, path, key)
        if v is not None:
            print(v)
        return

    o, c = ensure_block(lines, path) if path else (-1, len(lines))
    k = key_line(lines, o, c, key)
    if cmd == "set":
        new = indent_of(lines, o) + key + " " + " ".join(args)
        if k is None:
            lines.insert(c, new)
        else:
            lines[k:key_end(lines, k) + 1] = [new]
    elif cmd == "unset":
        if k is not None:
            del lines[k:key_end(lines, k) + 1]
    elif cmd == "flag":
        on = args and args[0] == "on"
        if on and k is None:
            lines.insert(c, indent_of(lines, o) + key)
        elif not on and k is not None:
            del lines[k]
    else:
        sys.exit("unknown command " + cmd)

    with open(file, "w") as f:
        f.write("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
