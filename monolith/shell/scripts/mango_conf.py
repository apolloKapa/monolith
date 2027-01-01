#!/usr/bin/env python3
"""Monolith's settings for mango (mangowm): gaps, borders, the cursor, keyboard and mouse, screens.

    mango_conf.py read                         JSON: every plain option in effect (your config, then
                                               Monolith's file over it), and "monitors": the screens' rules
    mango_conf.py set KEY VALUE [KEY VALUE…]   kept in Monolith's file, and set in the running mango
    mango_conf.py unset KEY […]                taken out again (mango's own, or your config's, counts)
    mango_conf.py live KEY VALUE […]           set in the running mango only (a slider being dragged)
    mango_conf.py monitors '<json>'            {"DP-1": {"width": 2560, "height": 1440, "refresh": 144.0,
                                               "x": 0, "y": 0, "scale": 1, "rr": 0, "disable": 0}, …}:
                                               those screens' rules (whole ones), then the config reloaded
    mango_conf.py seed [NIRI_DIR]              once, when Monolith's file isn't there yet: what you had
                                               on niri (gaps, borders, corners, keyboard, mouse) and the
                                               cursor in use, so mango starts out looking the same
    mango_conf.py anim KIND TEXT|-             a window animation as niri's config writes it ("{ duration-ms
                                               180; curve \"ease-out-expo\"; }", "{ spring … }", "{ off; }";
                                               "-": mango's own), or KIND "slowdown" (niri's: 2 is half as
                                               fast): kept, and made into mango's lengths and curves
    mango_conf.py anims                        JSON: those kept ({"window-open": "{ … }", "slowdown": "2"})
    mango_conf.py shell '<json>'               {"options": {name: value or null}, "lines": [window_rule=…,
                                               layer_rule=…]}: what the shell's own settings ask of mango
                                               (blur behind its panels, Desktop mode's windows); the lines go
                                               to shell.conf, the config read again only when they changed

Everything goes to ~/.config/mango/monolith/settings.conf, loaded by Monolith's init.conf after
your own config and before my-keys.conf (so what you set there still wins). A screen's rule here
takes the place of one for the same screen in your own files (turned off with a mark, since two
rules for one screen don't both count). The running mango is told through its socket
(MANGO_INSTANCE_SIGNATURE): `setoption` for a plain value, a config reload otherwise.
"""
import json
import os
import re
import shutil
import socket
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import whole  # noqa: E402

CONF = os.environ.get("XDG_CONFIG_HOME") or os.path.join(os.path.expanduser("~"), ".config")
# (mango itself looks in ~/.config only, whatever XDG_CONFIG_HOME says)
DIR = os.path.join(os.path.expanduser("~"), ".config", "mango")
MINE = os.path.join(DIR, "monolith")
FILE = os.path.join(MINE, "settings.conf")
SHELL = os.path.join(MINE, "shell.conf")
ANIMS = os.path.join(MINE, "animations.json")
INIT = os.path.join(MINE, "init.conf")
MARK = "monolith-off: "
HEAD = ["# Written by Monolith (Settings): what you set there for mango. Changes here are replaced;",
        "# settings of your own go in my-keys.conf (loaded after this, so they win)."]
# (lines that aren't one value for one name: never read or written as options)
NOT_OPTIONS = re.compile(r"^(bind[a-z]*|axisbind|mousebind|gesturebind|switchbind|source|source_optional|exec|exec_once|env|var|"
                         r"monitor_rule|tag_rule|layer_rule|window_rule|window_rule_once|device_rule|key_mode)$")
KEY = re.compile(r"^[a-z][a-z0-9_]*$")
# (the cursor for GTK apps too: they take theirs from these, not from the compositor. mango sets
# XCURSOR_THEME and XCURSOR_SIZE itself, from cursor_theme and cursor_size, for what it starts)
GSETTINGS = {"cursor_theme": "cursor-theme", "cursor_size": "cursor-size"}
RULE_KEYS = ("width", "height", "refresh", "x", "y", "scale", "rr", "vrr", "disable")


def lines_of(path):
    try:
        return open(path, encoding="utf-8", errors="surrogateescape").read().split("\n")
    except OSError:
        return []


def chain(path, seen=None):
    """A config file's lines with the files it sources in place, as mango reads them."""
    seen = seen if seen is not None else set()
    real = os.path.realpath(path)
    if real in seen or len(seen) > 64:
        return
    seen.add(real)
    for line in lines_of(path):
        m = re.match(r"^\s*source(_optional)?\s*=\s*(.+?)\s*$", line)
        if m:
            p = os.path.expanduser(m.group(2))
            if not os.path.isabs(p):
                p = os.path.join(os.path.dirname(path), p)
            yield from chain(p, seen)
        else:
            yield line


def option(line):
    m = re.match(r"^\s*([A-Za-z_][A-Za-z0-9_]*)\s*=\s*(.*?)\s*$", line)
    if not m or NOT_OPTIONS.match(m.group(1)):
        return None
    return m.group(1), m.group(2)


def rule(line):
    """A monitor_rule line as {field: value} ("name" without its ^ and $), or None."""
    m = re.match(r"^\s*monitor_rule\s*=\s*(.*?)\s*$", line)
    if not m:
        return None
    out = {}
    for part in m.group(1).split(","):
        k, _, v = part.partition(":")
        out[k.strip()] = v.strip()
    return out


def plain_name(rx):
    """The screen a rule's name names when it names just one (^DP-1$ or DP-1), else None."""
    n = rx[1:] if rx.startswith("^") else rx
    n = n[:-1] if n.endswith("$") else n
    return n if re.match(r"^[A-Za-z0-9_-]+$", n) else None


def saved():
    """Monolith's file: (options in order, rules by screen)."""
    opts, rules = {}, {}
    for line in lines_of(FILE):
        o = option(line)
        if o:
            opts[o[0]] = o[1]
            continue
        r = rule(line)
        if r and plain_name(r.get("name", "")):
            rules[plain_name(r["name"])] = {k: v for k, v in r.items() if k != "name"}
    return opts, rules


def write(opts, rules):
    os.makedirs(MINE, exist_ok=True)
    out = list(HEAD) + [""]
    for k, v in opts.items():
        out.append("%s=%s" % (k, v))
    if rules:
        out += ["", "# the screens (Settings → Displays)"]
    for name in sorted(rules):
        r = rules[name]
        keys = [k for k in RULE_KEYS if k in r] + sorted(k for k in r if k not in RULE_KEYS)
        out.append("monitor_rule=name:^%s$," % name + ",".join("%s:%s" % (k, r[k]) for k in keys))
    tmp = FILE + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        f.write("\n".join(out) + "\n")
    os.replace(tmp, FILE)
    hook()


def hook(path=FILE):
    """Monolith's init.conf loads the file (an init written before there was one doesn't yet),
    before the keys and my-keys.conf (yours win)."""
    want = "source=%s" % path
    ls = lines_of(INIT)
    if not ls or any(x.strip() == want for x in ls):
        return
    # (Monolith's own rules, shell.conf, after what Settings set: No animations is in it)
    ends = ("/keybinds.conf", "/my-keys.conf") + (("/shell.conf",) if path == FILE else ())
    at = next((i for i, x in enumerate(ls) if x.strip().endswith(ends)), len(ls))
    ls.insert(at, want)
    whole.write(INIT, "\n".join(ls))


def shell_last():
    """shell.conf loaded after settings.conf (an init.conf made the other way round is put right)."""
    ls = lines_of(INIT)
    at = {p: next((i for i, x in enumerate(ls) if x.strip() == "source=%s" % p), -1) for p in (FILE, SHELL)}
    if 0 <= at[SHELL] < at[FILE]:
        ls[at[SHELL]], ls[at[FILE]] = ls[at[FILE]], ls[at[SHELL]]
        with open(INIT + ".tmp", "w", encoding="utf-8") as f:
            f.write("\n".join(ls))
        os.replace(INIT + ".tmp", INIT)


# Settings -> Animations -> No animations: these two lines in shell.conf, over what Settings set
STILL = re.compile(r"^(animations|layer_animations)=0$")


def not_stilled(pairs):
    """The ones to set in the running mango: not the animations' own switch while No animations is on
    (it's kept for when that's off again)."""
    held = {x.split("=")[0] for x in lines_of(SHELL) if STILL.match(x.strip())}
    return [(k, v) for k, v in pairs if k not in held]


def change(opts, wanted):
    """Options set (a value) or taken out (None) in opts: (the ones set, whether any went)."""
    set_, gone = [], False
    for k, v in wanted.items():
        if not KEY.match(k) or NOT_OPTIONS.match(k):
            continue
        if v is None:
            if k in opts:
                opts.pop(k)
                gone = True
        elif opts.get(k) != clean(v):
            opts[k] = clean(v)
            set_.append((k, opts[k]))
    return set_, gone


# niri's named curves as mango's cubic béziers
CURVES = {"ease-out-quad": "0.25,0.46,0.45,0.94", "ease-out-cubic": "0.215,0.61,0.355,1",
          "ease-out-expo": "0.19,1,0.22,1", "linear": "0,0,1,1"}
# niri's window animations mango has: its names for them (window-resize is mango's "move" too)
ANIM_KIND = {"window-open": "open", "window-close": "close", "window-movement": "move"}


def anim_of(text, slow):
    """One niri animation as mango's (length in ms, curve or None)."""
    t = text or ""
    if re.search(r"\boff\b", t):
        return 0, None
    m = re.search(r"\bspring\b", t)
    if m:
        k = float((re.search(r"stiffness\s*=\s*([0-9.]+)", t) or [0, "800"])[1])
        z = float((re.search(r"damping-ratio\s*=\s*([0-9.]+)", t) or [0, "1"])[1])
        w = max(k, 1.0) ** 0.5
        # (how long a spring takes to settle; one that bounces gets a curve that goes a little past)
        ms = 1000 * (6.6 / w if z >= 1 else 4.6 / (max(z, 0.05) * w))
        return int(min(max(ms * slow, 30), 3000)), ("0.34,1.25,0.64,1" if z < 0.9 else "0.22,1,0.36,1")
    d = re.search(r"duration-ms\s+([0-9.]+)", t)
    ms = float(d.group(1)) if d else 250
    c = re.search(r'curve\s+"([a-z-]+)"(?:\s+([0-9.\s-]+))?', t)
    curve = None
    if c:
        if c.group(1) == "cubic-bezier" and c.group(2):
            nums = c.group(2).split()
            curve = ",".join(nums[:4]) if len(nums) >= 4 else None
        else:
            curve = CURVES.get(c.group(1))
    return int(min(max(ms * slow, 0), 3000)), curve


def anims_load():
    try:
        v = json.load(open(ANIMS, encoding="utf-8"))
        return v if isinstance(v, dict) else {}
    except (OSError, ValueError):
        return {}


def anim_options(store):
    """mango's options for the kept animations (None: mango's own, your config's)."""
    try:
        slow = max(float(store.get("slowdown") or 1), 0.05)
    except ValueError:
        slow = 1.0
    out = {}
    for kind, name in ANIM_KIND.items():
        dk, ck = "animation_duration_" + name, "animation_curve_" + name
        t = store.get(kind)
        if not t:
            out[dk] = out[ck] = None
            continue
        ms, curve = anim_of(t, slow)
        out[dk], out[ck] = str(ms), curve
    return out


def apply_changes(set_, gone):
    if gone or any("," in v for _, v in set_):
        tell("dispatch reload_config")
    else:
        for k, v in not_stilled(set_):
            tell("dispatch setoption,%s,%s" % (k, v))


def covers(r, names):
    """Could this rule of yours be taken for one of these screens? (one that names none: yes)"""
    rx = r.get("name", "")
    if not rx:
        return True
    try:
        return any(re.search(rx, n) for n in names)
    except re.error:
        return True


def others_off(names):
    """Rules of your own that these screens could take, in your own files: turned off (mango goes
    by the first rule that fits when a screen comes, the last when the config is read again, so
    two for one screen gave it one place at login and another after a change). What such a rule
    set besides the picture and the place (vrr, hdr…) is given back, by screen, to be kept."""
    extra = {}
    for root, _, files in os.walk(DIR):
        # (Monolith's folder: only my-keys.conf is yours there. It's read last, so a screen's rule
        # in it won over Settings each time the config was read again, and lost at login)
        mine = os.path.realpath(root).startswith(os.path.realpath(MINE))
        for fn in files:
            if not fn.endswith(".conf") or (mine and (fn != "my-keys.conf" or os.path.realpath(root) != os.path.realpath(MINE))):
                continue
            p = os.path.join(root, fn)
            ls, changed = lines_of(p), False
            for i, line in enumerate(ls):
                r = rule(line)
                if r and covers(r, names):
                    n = plain_name(r.get("name", ""))
                    if n in names:
                        extra.setdefault(n, {}).update({k: v for k, v in r.items() if k not in RULE_KEYS and k not in ("name", "make", "model", "serial")})
                        if "vrr" in r:
                            extra[n]["vrr"] = r["vrr"]
                    ind = line[:len(line) - len(line.lstrip())]
                    ls[i] = "%s# %s%s" % (ind, MARK, line.lstrip())
                    changed = True
            if changed:
                whole.write(p, "\n".join(ls))
    return extra


def tell(cmd):
    """One command to the running mango; its answer ("" when there's none to tell)."""
    path = os.environ.get("MANGO_INSTANCE_SIGNATURE", "")
    if not path:
        return ""
    try:
        s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        s.settimeout(3)
        s.connect(path)
        s.sendall((cmd + "\n").encode())
        out = b""
        while True:
            b = s.recv(4096)
            if not b:
                break
            out += b
        s.close()
        return out.decode(errors="replace")
    except OSError:
        return ""


def apply_live(pairs):
    """Plain values set in the running mango; a value mango's command line can't carry (a comma
    in it: two keyboard layouts) by reading the config again."""
    if any("," in v or not v for _, v in pairs):
        tell("dispatch reload_config")
        return
    for k, v in not_stilled(pairs):
        tell("dispatch setoption,%s,%s" % (k, v))


def gtk_cursor(pairs):
    if not shutil.which("gsettings"):
        return
    for k, v in pairs:
        if k in GSETTINGS and v:
            try:
                subprocess.run(["gsettings", "set", "org.gnome.desktop.interface", GSETTINGS[k], v],
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5)
            except (OSError, subprocess.SubprocessError):
                pass


def colour(c):
    """"#rrggbb" or "#rrggbbaa" as mango's 0xrrggbbaa (None when it's neither)."""
    c = c.strip().strip('"').lstrip("#")
    if re.match(r"^[0-9a-fA-F]{6}$", c):
        c += "ff"
    return "0x" + c.lower() if re.match(r"^[0-9a-fA-F]{8}$", c) else None


def seed(niri_dir):
    """What niri's config has, as mango's options (a first setup only)."""
    want = ["layout|gaps", "layout/border|width", "layout/border|off", "layout/border|active-color", "layout/border|inactive-color",
            "window-rule|geometry-corner-radius", "input/keyboard|repeat-delay", "input/keyboard|repeat-rate", "input/keyboard|numlock",
            "input/keyboard/xkb|layout", "input/keyboard/xkb|variant", "input/keyboard/xkb|options",
            "input/mouse|accel-speed", "input/mouse|accel-profile", "input/mouse|natural-scroll", "input/mouse|scroll-factor",
            "input/touchpad|tap", "input/touchpad|natural-scroll", "input/touchpad|dwt", "input/touchpad|accel-speed",
            "cursor|xcursor-theme", "cursor|xcursor-size"]
    n = {}
    if niri_dir and os.path.isdir(niri_dir):
        try:
            r = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), "niri_conf.py"), "json", niri_dir] + want,
                               capture_output=True, text=True, timeout=10)
            n = json.loads(r.stdout or "{}")
        except (OSError, ValueError, subprocess.SubprocessError):
            n = {}
    val = lambda k: n[k].strip().strip('"') if isinstance(n.get(k), str) and n[k].strip().strip('"') else None
    flag = lambda k: n.get(k) is not None
    num = lambda k: val(k) if val(k) and re.match(r"^-?[0-9.]+$", val(k)) else None
    o = {}
    if num("layout|gaps"):
        for k in ("gap_inner_horizontal", "gap_inner_vertical", "gap_outer_horizontal", "gap_outer_vertical"):
            o[k] = str(int(float(num("layout|gaps"))))
    if flag("layout/border|off"):
        o["border_px"] = "0"
    elif num("layout/border|width"):
        o["border_px"] = str(int(float(num("layout/border|width"))))
    for spec, k in (("layout/border|active-color", "focus_color"), ("layout/border|inactive-color", "border_color")):
        c = colour(val(spec) or "")
        if c:
            o[k] = c
    for spec, k, whole in (("window-rule|geometry-corner-radius", "border_radius", True), ("input/keyboard|repeat-delay", "repeat_delay", True),
                           ("input/keyboard|repeat-rate", "repeat_rate", True), ("input/mouse|accel-speed", "mouse_accel_speed", False),
                           ("input/mouse|scroll-factor", "axis_scroll_factor", False), ("input/touchpad|accel-speed", "trackpad_accel_speed", False)):
        if num(spec):
            o[k] = str(int(float(num(spec)))) if whole else num(spec)
    for spec, k in (("input/keyboard/xkb|layout", "xkb_rules_layout"), ("input/keyboard/xkb|variant", "xkb_rules_variant"),
                    ("input/keyboard/xkb|options", "xkb_rules_options")):
        if val(spec) and re.match(r"^[A-Za-z0-9_,:+()-]+$", val(spec)):
            o[k] = val(spec)
    if val("input/mouse|accel-profile"):
        o["mouse_accel_profile"] = "1" if val("input/mouse|accel-profile") == "flat" else "2"
    for spec, k in (("input/keyboard|numlock", "numlock_on"), ("input/mouse|natural-scroll", "mouse_natural_scrolling"),
                    ("input/touchpad|natural-scroll", "trackpad_natural_scrolling")):
        if flag(spec):
            o[k] = "1"
    if n:
        # (niri's touchpad: a tap clicks and typing stops it only when its config says so)
        o["tap_to_click"] = "1" if flag("input/touchpad|tap") else "0"
        o["trackpad_disable_while_typing"] = "1" if flag("input/touchpad|dwt") else "0"
    # the cursor in use: what GTK apps were told (set by Monolith on niri and Hyprland alike), else niri's
    theme, size = None, None
    if shutil.which("gsettings"):
        try:
            g = lambda k: subprocess.run(["gsettings", "get", "org.gnome.desktop.interface", k], capture_output=True, text=True, timeout=5).stdout.strip().strip("'")
            theme, size = g("cursor-theme") or None, g("cursor-size") or None
        except (OSError, subprocess.SubprocessError):
            pass
    theme = theme if theme and re.match(r"^[A-Za-z0-9 ._+-]+$", theme) else val("cursor|xcursor-theme")
    size = size if size and size.isdigit() and int(size) > 0 else num("cursor|xcursor-size")
    if theme:
        o["cursor_theme"] = theme
    if size:
        o["cursor_size"] = str(int(float(size)))
    return o


def clean(v):
    return re.sub(r"[\r\n]", " ", str(v)).strip()


def pairs_of(args):
    if len(args) % 2:
        sys.exit("a value for each name")
    out = [(args[i], clean(args[i + 1])) for i in range(0, len(args), 2)]
    for k, _ in out:
        if not KEY.match(k) or NOT_OPTIONS.match(k):
            sys.exit("not an option: " + k)
    return out


def read():
    eff = {}
    # (not shell.conf: what No animations holds there isn't what's set)
    for line in chain(os.path.join(DIR, "config.conf"), {os.path.realpath(SHELL)}):
        o = option(line)
        if o:
            eff[o[0]] = o[1]
    # (Monolith's own once more: an init.conf from before there was this file doesn't load it yet)
    opts, rules = saved()
    eff.update(opts)
    eff["monitors"] = rules
    return eff


def main(a):
    cmd = a[0] if a else "read"
    if cmd == "read":
        print(json.dumps(read()))
    elif cmd == "set":
        pairs = pairs_of(a[1:])
        opts, rules = saved()
        # (what's already so is left alone: every setoption makes mango re-apply its whole config)
        pairs = [(k, v) for k, v in pairs if opts.get(k) != v]
        if not pairs:
            print(json.dumps({"ok": True, "same": True}))
            return
        for k, v in pairs:
            opts[k] = v
        write(opts, rules)
        apply_live(pairs)
        gtk_cursor(pairs)
        print(json.dumps({"ok": True}))
    elif cmd == "seed":
        if os.path.exists(FILE):
            print(json.dumps({"ok": True, "kept": True}))
            return
        opts = seed(a[1] if len(a) > 1 else os.path.join(CONF, "niri"))
        write(opts, {})
        tell("dispatch reload_config")
        print(json.dumps({"ok": True, "set": len(opts)}))
    elif cmd == "unset":
        opts, rules = saved()
        for k in a[1:]:
            opts.pop(k, None)
        write(opts, rules)
        tell("dispatch reload_config")
        print(json.dumps({"ok": True}))
    elif cmd == "anim":
        if len(a) < 3 or not re.match(r"^[a-z-]+$", a[1]):
            sys.exit(__doc__)
        store = anims_load()
        if a[2] == "-":
            store.pop(a[1], None)
        else:
            store[a[1]] = clean(a[2])
        os.makedirs(MINE, exist_ok=True)
        with open(ANIMS + ".tmp", "w", encoding="utf-8") as f:
            json.dump(store, f, indent=1)
        os.replace(ANIMS + ".tmp", ANIMS)
        opts, rules = saved()
        set_, gone = change(opts, anim_options(store))
        if set_ or gone:
            write(opts, rules)
            apply_changes(set_, gone)
        print(json.dumps({"ok": True}))
    elif cmd == "anims":
        print(json.dumps(anims_load()))
    elif cmd == "shell":
        want = json.loads(a[1]) if len(a) > 1 else {}
        opts, rules = saved()
        set_, gone = change(opts, want.get("options") or {})
        lines = [clean(x) for x in want.get("lines") or [] if re.match(r"^(window_rule|layer_rule)=", clean(x)) or STILL.match(clean(x))]
        text = "\n".join(["# Written by Monolith from its own settings (blur behind its panels, Desktop mode's",
                          "# windows). Changes here are replaced.", ""] + lines) + "\n"
        os.makedirs(MINE, exist_ok=True)
        old = open(SHELL, encoding="utf-8").read() if os.path.exists(SHELL) else None
        if set_ or gone:
            write(opts, rules)
        if old != text:
            with open(SHELL + ".tmp", "w", encoding="utf-8") as f:
                f.write(text)
            os.replace(SHELL + ".tmp", SHELL)
        hook(SHELL)
        if any(STILL.match(x) for x in lines):
            shell_last()
        if old != text:
            tell("dispatch reload_config")
        elif set_ or gone:
            apply_changes(set_, gone)
        print(json.dumps({"ok": True}))
    elif cmd == "live":
        apply_live(pairs_of(a[1:]))
        print(json.dumps({"ok": True}))
    elif cmd == "monitors":
        new = json.loads(a[1])
        opts, rules = saved()
        for name, r in new.items():
            if not re.match(r"^[A-Za-z0-9_-]+$", name):
                continue
            keep = dict(rules.get(name, {}))
            for k in RULE_KEYS:
                if k in r and r[k] is not None and re.match(r"^-?[0-9.]+$", str(r[k])):
                    keep[k] = str(r[k])
            rules[name] = keep
        for name, more in others_off(set(new)).items():
            for k, v in more.items():
                rules.get(name, {}).setdefault(k, v)
        write(opts, rules)
        tell("dispatch reload_config")
        print(json.dumps({"ok": True}))
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    # (one at a time: the shell runs several of these at once, and the one that wrote last took what the
    # others had just set out again)
    if sys.argv[1:2] and sys.argv[1] not in ("read", "anims", "live"):
        with whole.one_at_a_time():
            main(sys.argv[1:])
    else:
        main(sys.argv[1:])
