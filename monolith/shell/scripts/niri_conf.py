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
    niri_conf.py shell DIR                      Monolith's own file (its text comes in on stdin) written,
                                                 without what this niri doesn't know, and included
    niri_conf.py include DIR NAME               config/NAME included from config.kdl, unless it is
    niri_conf.py apps DIR JSON                   Monolith's app rules (where and how an app's windows open)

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
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import whole  # noqa: E402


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


def statements(text):
    """`a 1; b { c; }` as ["a 1", "b { c; }"]: split at each ; outside strings and blocks. Second:
    what follows a } that closes more than was opened here, None when none does"""
    out, cur, depth, in_str = [], "", 0, False
    for i, ch in enumerate(text):
        if ch == '"' and (i == 0 or text[i - 1] != "\\"):
            in_str = not in_str
        if not in_str:
            if ch == "}" and depth == 0:
                out.append(cur)
                return [x.strip() for x in out if x.strip()], text[i + 1:]
            if ch == ";" and depth == 0:
                out.append(cur)
                cur = ""
                continue
            depth += {"{": 1, "}": -1}.get(ch, 0)
        cur += ch
    return [x.strip() for x in out + [cur] if x.strip()], None


def spread(lines, i):
    """A block with something on its { line (`cursor { xcursor-size 24; }`), in place: a line for each
    thing in it. One like that wasn't seen, a second block of its name was put in, and niri takes no
    config with two."""
    code = strip_comment(lines[i])
    note = lines[i][len(code):].strip()
    b, in_str = 0, False
    while b < len(code) and (code[b] != "{" or in_str):
        in_str ^= code[b] == '"'
        b += 1
    inner, after = statements(code[b + 1:])
    ind = re.match(r"^\s*", code).group(0)
    new = [code[:b + 1].rstrip() + (" " + note if note else "")] + [ind + "    " + x for x in inner]
    if after is not None:
        new.append(ind + "}")
        new += [ind + x for x in statements(after)[0]]
    lines[i:i + 1] = new


def spread_inside(lines, o, c):
    """The block's own lines (o its {, c its }) one thing each, its } on a line of its own; its } now"""
    code = strip_comment(lines[c])
    k = code.rfind("}")
    if code[:k].strip():
        ind = re.match(r"^\s*", lines[o]).group(0)
        lines[c:c + 1] = [code[:k].rstrip(), ind + "}" + lines[c][k + 1:]]
        c += 1
    d, i = 0, o + 1
    while i < c:
        code = strip_comment(lines[i])
        many = statements(code)[0] if d == 0 and ";" in code else []
        if len(many) > 1:
            ind = re.match(r"^\s*", code).group(0)
            note = lines[i][len(code):].strip()
            lines[i:i + 1] = [ind + x + (" " + note if note and n == 0 else "") for n, x in enumerate(many)]
            c += len(many) - 1
        code = strip_comment(lines[i])
        d += code.count("{") - code.count("}")
        i += 1
    return c


def find_block(lines, path, start=0, end=None, depth_indent=""):
    """Return (open_line, close_line) of the block at `path` inside lines[start:end]. (One written
    on one line is spread over several first, in `lines`)"""
    end = len(lines) if end is None else end
    head, rest = path[0], path[1:]
    pat = re.compile(r"^\s*" + re.escape(head) + r"\s*\{")
    depth = 0
    i = start
    while i < end:
        code = strip_comment(lines[i])
        if depth == 0 and pat.match(code):
            if not re.search(r"\{\s*$", code) or code.count("{") > 1:
                n = len(lines)
                spread(lines, i)
                end += len(lines) - n
            # find its closing brace
            d, j = 0, i
            while j < end:
                c = strip_comment(lines[j])
                d += c.count("{") - c.count("}")
                if d == 0:
                    break
                j += 1
            if j < end:
                j = spread_inside(lines, i, j)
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
    pat = re.compile(r"^\s*" + re.escape(key) + r"(\s|;|$)")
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


# niri's config folder, when that's what was given
FOLDER = None


def niri_says(folder):
    """what niri has against the config in this folder; None: nothing, or it can't be asked"""
    try:
        r = subprocess.run(["niri", "validate", "-c", os.path.join(folder, "config.kdl")], capture_output=True, text=True,
                           errors="replace", env=dict(os.environ, NO_COLOR="1"), timeout=15)
    except (OSError, subprocess.SubprocessError):
        return None
    return None if r.returncode == 0 else r.stdout + r.stderr or "refused"


def put(file, lines):
    """written whole, and only when it says something else (niri reads its config again each time).
    Refused by niri, which then takes none of the config: back as it was"""
    text = "\n".join(lines) + "\n"
    old = None
    try:
        with open(file) as f:
            old = f.read()
        if old == text:
            return
    except OSError:
        pass
    whole.write(file, text)
    if FOLDER is None or old is None or niri_says(FOLDER) is None:
        return
    whole.write(file, old)
    if niri_says(FOLDER) is None:
        sys.exit("niri_conf.py: niri refuses that, so it's as it was")
    whole.write(file, text)     # (it refused the config before this too: not this change's doing)


def generated(file):
    """Monolith's own file, written again from the settings at each change: nothing else goes in it"""
    return os.path.basename(file) == "monolith-shell.kdl"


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


def block_of(lines, path, key=None):
    if not path:
        return -1, len(lines)
    if path[0] == "window-rule":
        r = rule_with(lines, path[1:], key)[0]
        return r and (find_block(lines, path[1:], r[0] + 1, r[1]) if path[1:] else r)
    return find_block(lines, path)


def pick_file(target, path, key=None):
    """A folder: the file that has the block's top node (or, at the top level, the key),
    else config.kdl."""
    if not os.path.isdir(target):
        return target
    main = os.path.join(target, "config.kdl")
    # (not in Monolith's own file: it's written again from the settings, and what was set went with it)
    files = config_files(target)
    if path and path[0] == "window-rule":
        # (the rule for every window: the last that says it (niri goes by that one), else the first)
        f = [f for f in files if any(True for _ in plain_rules(read_lines(f)))]
        has = [x for x in f if rule_with(read_lines(x), path[1:], key)[1]]
        return (has[-1:] or f[:1] or [x for x in files if "window-rule" in "".join(strip_comment(l) for l in read_lines(x))][:1] or [main])[0]
    if path:
        for f in files:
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
    b = block_of(lines, path, key)
    if not b:
        return None
    k = key_line(lines, *b, key)
    if k is None:
        return None
    e = key_end(lines, k)
    if e == k:
        return strip_comment(lines[k]).strip()[len(key):].strip().removesuffix(";").strip()
    # a block over several lines: on one line, its statements split by ";"
    first = strip_comment(lines[k]).strip()[len(key):].strip()
    inner = [strip_comment(l).strip().rstrip(";") for l in lines[k + 1:e]]
    inner = [x for x in inner if x]
    return first.rstrip("{").strip() + ("{ " + "; ".join(inner) + "; }" if inner else "{ }")


def config_files(target):
    """niri's config file and the ones it includes from config/ (a folder given), or the file."""
    if os.path.isdir(target):
        main = os.path.join(target, "config.kdl")
        return [main] + [f for f in sorted(glob.glob(os.path.join(target, "config", "*.kdl"))) if not generated(f)]
    return [target]


def rules_of(lines):
    """(open, close) of each top-level window-rule"""
    out, i = [], 0
    pat = re.compile(r"^\s*window-rule\s*\{")
    d = 0
    while i < len(lines):
        code = strip_comment(lines[i])
        if d == 0 and pat.match(code):
            b = find_block(lines, ["window-rule"], i)
            if b is None:
                break
            out.append(b)
            i = b[1] + 1
            continue
        d += code.count("{") - code.count("}")
        i += 1
    return out


def plain_rules(lines):
    """those that apply to every window: no match and no exclude at all"""
    for o, c in rules_of(lines):
        if not any(re.match(r"^\s*(match|exclude)\b", strip_comment(x)) for x in lines[o + 1:c]):
            yield o, c


def rule_with(lines, rest, key):
    """the window rule for every window to read or change, and whether it says `key`"""
    all_, found = list(plain_rules(lines)), None
    for o, c in all_:
        b = find_block(lines, rest, o + 1, c) if rest else (o, c)
        if b and key_line(lines, *b, key) is not None:
            found = (o, c)
    return found or (all_[0] if all_ else None), found is not None


def general_rules(lines):
    """(open, close) of each top-level window-rule that applies to every window: its matches (if
    any) name no app or title (a rule for one app is that app's business)."""
    return [(o, c) for o, c in rules_of(lines)
            if not any(re.match(r"^\s*(match|exclude)\b.*\b(app-id|title)=", strip_comment(x)) for x in lines[o + 1:c])]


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
            put(file, lines)


OPACITY_START = "// >>> monolith window opacity (Settings -> Windows; changed there) >>>"
OPACITY_END = "// <<< monolith window opacity <<<"


def opacity(target, focused, unfocused, apps=()):
    """Settings -> Windows -> Window opacity: two window rules of Monolith's, between markers at the
    end of the file with niri's window rules (a later rule wins in niri), one for every window and
    one for those not focused; then one for each app with an opacity of its own (apps: [[pattern,
    opacity], ...] (#97)). Both 1 and no such app: taken out. Monolith's own Settings is left alone (its glass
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
        own = [(str(p), min(1.0, max(0.1, float(k)))) for p, k in apps if p and not re.search(r'["\\\n]', str(p))]
        if file == pick and (f < 1.0 or u < 1.0 or own):
            # (always with its point: niri takes no whole number here, and then none of the config)
            num = lambda x: "%.2f" % x
            lines += ["", OPACITY_START,
                      "window-rule {", '    exclude app-id="^monolith-settings$"', "    opacity " + num(f), "}",
                      "window-rule {", "    match is-focused=false", '    exclude app-id="^monolith-settings$"', "    opacity " + num(u), "}"]
            for p, k in own:
                lines += ["window-rule {", '    match app-id="%s"' % p, "    opacity " + num(k), "}"]
            lines += [OPACITY_END]
        put(file, lines)


APPS_START = "// >>> monolith app rules (Settings -> Windows -> App rules; changed there) >>>"
APPS_END = "// <<< monolith app rules <<<"


def apps(target, rules):
    """Settings -> Windows -> App rules: a window rule of Monolith's for each app, between markers at
    the end of the file with niri's window rules. rules: [{p: pattern, ws, out, how, w, h, follow}].
    The workspace is the shell's (a rule here only knows workspaces with names); a window that's sent
    on quietly isn't given the keys. None: taken out."""
    files = config_files(target)
    pick = next((x for x in files if APPS_START in "\n".join(read_lines(x))), None) \
        or next((x for x in files if any(re.match(r"^\s*window-rule\s*\{", strip_comment(l)) for l in read_lines(x))), None) \
        or files[0]
    new = []
    for r in rules:
        p, out = str(r.get("p", "")), str(r.get("out", ""))
        if not p or re.search(r'["\\\n]', p + out):
            continue
        how, w, h = r.get("how", ""), int(r.get("w") or 0), int(r.get("h") or 0)
        body = []
        if out:
            body.append('open-on-output "%s"' % out)
        if how in ("float", "tile"):
            body.append("open-floating " + ("true" if how == "float" else "false"))
        if how == "max":
            body.append("open-maximized true")
        if how == "full":
            body.append("open-fullscreen true")
        if w > 0:
            body.append("default-column-width { fixed %d; }" % w)
        if h > 0:
            body.append("default-window-height { fixed %d; }" % h)
        if (r.get("ws") or out) and r.get("follow") is False:
            body.append("open-focused false")
        if body:
            new += ["window-rule {", '    match app-id="%s"' % p] + ["    " + b for b in body] + ["}"]
    for file in files:
        lines = read_lines(file)
        if APPS_START not in lines and (file != pick or not new):
            continue
        if APPS_START in lines:
            i = lines.index(APPS_START)
            j = lines.index(APPS_END, i) if APPS_END in lines[i:] else i
            if i > 0 and lines[i - 1] == "":
                i -= 1
            del lines[i:j + 1]
        if file == pick and new:
            lines += ["", APPS_START] + new + [APPS_END]
        put(file, lines)


def includes(folder, name):
    """whether niri's config reads config/NAME"""
    pat = re.compile(r'^\s*include\b.*[/"]%s"' % re.escape(name))
    return any(pat.match(l) for f in [os.path.join(folder, "config.kdl")] + sorted(glob.glob(os.path.join(folder, "config", "*.kdl")))
               for l in read_lines(f))


def include(folder, name):
    """config/NAME read by config.kdl (a line at its end), unless something there reads it already"""
    main = os.path.join(folder, "config.kdl")
    if os.path.isfile(main) and not includes(folder, name):
        put(main, read_lines(main) + ["", 'include "config/%s"' % name])


LEFT = "// (left out, niri %s doesn't know: %s)"


def shell(folder, want):
    """Monolith's own file (config/monolith-shell.kdl) as the settings have it, and the line that reads
    it. An older niri knows no `blur` or no `include`, and then takes none of the config: what it doesn't
    know is left out, which the file's last line says so it isn't tried again on that niri."""
    file, main = os.path.join(folder, "config", "monolith-shell.kdl"), os.path.join(folder, "config.kdl")
    if not os.path.isfile(main):
        return
    try:
        with open(file) as f:
            had = f.read()
    except OSError:
        had = ""
    try:
        r = subprocess.run(["niri", "--version"], capture_output=True, text=True, timeout=5)
        version = r.stdout.split()[1] if r.returncode == 0 else "?"
    except (OSError, IndexError, subprocess.SubprocessError):
        version = "?"
    m = re.search(r"^// \(left out, niri (\S+) doesn't know: ([^)]*)\)$", had, re.M)
    left = m.group(2).split() if m and m.group(1) == version else []

    def made():
        lines = want.rstrip("\n").split("\n")
        for name in left:
            while name != "include" and (b := find_block(lines, [name])):
                del lines[b[0]:b[1] + 1]
        return "\n".join(lines + ([LEFT % (version, " ".join(left))] if left else [])) + "\n"

    was_main = "\n".join(read_lines(main)) + "\n"
    reads = includes(folder, "monolith-shell.kdl")
    if made() == had and (reads or "include" in left):
        return
    fine = niri_says(folder) is None
    for _ in range(12):
        whole.write(file, made())
        if not reads:
            whole.write(main, was_main + ("" if "include" in left else '\ninclude "config/monolith-shell.kdl"\n'))
        said = niri_says(folder) if fine else None
        if said is None:
            return
        name = next(iter(re.findall(r"unexpected node `([\w-]+)`", said)), None)
        if name is None or name in left or (name != "include" and not find_block(want.split("\n"), [name])):
            break
        left.append(name)
    if had:
        whole.write(file, had)
    else:
        os.unlink(file)
    whole.write(main, was_main)
    sys.exit("niri_conf.py: niri refuses Monolith's part, so it's as it was")


def main():
    global FOLDER
    cmd, target = sys.argv[1:3]
    # (on Bedrock niri's config is niri's: whatever asks, it's only read there)
    if cmd not in ("get", "json") and os.environ.get("BEDROCK_SOCKET") and not os.environ.get("NIRI_SOCKET"):
        sys.exit("niri_conf.py: on Bedrock, niri's config isn't changed")
    if os.path.isdir(target):
        FOLDER = target
    if cmd == "shell":
        shell(target, sys.stdin.read())
        return
    if cmd == "include":
        include(target, sys.argv[3])
        return
    if cmd == "opacity":
        opacity(target, sys.argv[3], sys.argv[4], json.loads(sys.argv[5]) if len(sys.argv) > 5 else ())
        return
    if cmd == "apps":
        apps(target, json.loads(sys.argv[3]))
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

    if path and path[0] == "window-rule":
        # (never the first rule there is: it may be one app's. None for every window: a new one,
        # before the others, so those for one app still have the last word)
        r = rule_with(lines, path[1:], key)[0]
        if r is None:
            at = next((o for o, _ in rules_of(lines)), len(lines))
            while at > 0 and lines[at - 1].lstrip().startswith("//"):
                at -= 1
            lines[at:at] = ["window-rule {", "}", ""]
            r = at, at + 1
        o, c = r
        for i in range(1, len(path)):
            b = find_block(lines, path[i:i + 1], o + 1, c)
            if b is None:
                ind = indent_of(lines, o)
                lines[c:c] = [ind + path[i] + " {", ind + "}"]
                b = c, c + 1
            o, c = b
    else:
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

    put(file, lines)


if __name__ == "__main__":
    with whole.one_at_a_time():
        main()
