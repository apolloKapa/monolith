#!/usr/bin/env python3
"""Other desktop shells' processes (Noctalia, Caelestia, DankMaterialShell, illogical impulse,
HyprPanel, Waybar, Serpantinum, Ryoku): found by what runs, not by one way of writing its command line.
A Quickshell shell runs as qs / quickshell (or Noctalia's own noctalia-qs) with its config named
(-c noctalia-shell, --config=noctalia, -n -c …) or its folder given (-p /etc/xdg/quickshell/
noctalia-shell, …/noctalia/shell.qml): each of those is the shell. Matching a few fixed spellings
missed some, and Noctalia's bar stayed up next to Monolith's.

    other_shells.py list [--shell NAME] [--except NAME] [--session]    pid and shell, one a line
    other_shells.py stop [--shell NAME] [--except NAME] [--session]    those stopped (TERM; a service's
                          own process: the service stopped); their names printed
    other_shells.py units [--shell NAME] [--wide]    the systemd user services that start one, a line each
                          (tabs between): unit, shell, its file, enabled or not, active or not, its pid
    other_shells.py entry FILE [--wide]              the shell a .desktop file starts, if it's one
    other_shells.py exclude FILE TO "niri;Niri;"     an autostart entry (copied from FILE when TO is
                          another one) kept out of those desktops; the names it added are printed
    other_shells.py startup KIND FOLDER              the shells a desktop's config starts at login
    other_shells.py monolith KIND FOLDER             0: that config starts Monolith; 1: it doesn't
    other_shells.py here PID                         0: a process of this graphical session

--shell: only that one (a name as in the installer's table: Noctalia, "illogical impulse", …).
--except NAME: all but that one (Serpantinum, which keeps running in its own sessions).
--session: only processes of this graphical session (the same Wayland display, runtime folder and
compositor): another session's shell (Serpantinum in its own Hyprland login, a nested test) stays.
--wide: bars, notification and wallpaper programs that aren't a whole shell too (ags, mako, swww …).
What a command line runs is what counts, never a name somewhere in it: a backup of ~/.config/waybar
isn't Waybar, and a Quickshell widget of your own (qs -c clock) isn't a shell.
Never this process or what started it, never anything of Monolith's, never an editor or shell that
merely has one of their files open.
"""
import glob
import os
import re
import shlex
import signal
import subprocess
import sys
import tempfile

# name: (Quickshell config names / folder names, programs of its own)
SHELLS = {
    "Noctalia": ({"noctalia-shell", "noctalia"}, {"noctalia-shell", "noctalia-qs", "noctalia"}),
    "Caelestia": ({"caelestia"}, {"caelestia"}),
    "DankMaterialShell": ({"dms", "DankMaterialShell"}, {"dms", "dms-shell"}),
    "illogical impulse": ({"ii", "illogical-impulse"}, set()),
    "HyprPanel": (set(), {"hyprpanel"}),
    "Waybar": (set(), {"waybar"}),
    "Serpantinum": (set(), {"serpantinumd"}),
    # (its bar is `ryoku-shell daemon`, which starts and ends its own Quickshell windows. Its login
    # cover is a Quickshell of its own, qs -p …/reload-cover, started by Ryoku's Hyprland config and
    # taken down by its bar: with the bar kept out it stood over the desktop for 45 s)
    "Ryoku": ({"reload-cover"}, {"ryoku-shell"}),
}
# (--wide: what does one of Monolith's jobs without being a whole shell; the same shape)
MORE = {
    "inir": ({"inir"}, {"inir"}),
    "end-4": ({"end-4"}, set()),
    "ags": (set(), {"ags", "agsv1", "astal"}),
    "eww": (set(), {"eww"}),
    "nwg-panel": (set(), {"nwg-panel"}),
    "nwg-dock": (set(), {"nwg-dock", "nwg-dock-hyprland"}),
    "ironbar": (set(), {"ironbar"}),
    "yambar": (set(), {"yambar"}),
    "swaync": (set(), {"swaync"}),
    "mako": (set(), {"mako"}),
    "dunst": (set(), {"dunst"}),
    "fnott": (set(), {"fnott"}),
    "hyprpaper": (set(), {"hyprpaper"}),
    "swww": (set(), {"swww", "swww-daemon"}),
    "awww": (set(), {"awww", "awww-daemon"}),
    "swaybg": (set(), {"swaybg"}),
    "mpvpaper": (set(), {"mpvpaper"}),
    "wpaperd": (set(), {"wpaperd"}),
    # (Ryoku's wallpaper program, a service of its session)
    "ryogami": (set(), {"ryogami"}),
}
# (a service named exactly so is the shell's, whatever script of yours it starts it with)
UNITS = {"Noctalia": {"noctalia", "noctalia-shell"}, "Caelestia": {"caelestia", "caelestia-shell"},
         "DankMaterialShell": {"dms", "dms-shell", "dankmaterialshell"}, "illogical impulse": {"illogical-impulse"},
         "HyprPanel": {"hyprpanel"}, "Waybar": {"waybar"}, "Serpantinum": {"serpantinum", "serpantinumd"},
         "Ryoku": {"ryoku-shell"}}
QS = {"qs", "quickshell", "noctalia-qs"}
# what started it, if it's one of these, is not the shell (an editor with its file, a shell script)
NEVER = {"bash", "sh", "dash", "zsh", "fish", "sudo", "doas", "su", "env", "nvim", "vim", "vi", "nano",
         "emacs", "code", "codium", "less", "cat", "grep", "pgrep", "pkill", "ps", "pacman", "yay", "paru"}


def prog(arg0):
    b = os.path.basename(arg0)
    # (a Nix / wrapper name: .quickshell-wrapped)
    if b.startswith(".") and b.endswith("-wrapped"):
        b = b[1:-len("-wrapped")]
    return b


def qs_config(args):
    """The config a Quickshell command line runs: its name (-c) and the folder parts of its path (-p)."""
    names, i = set(), 0
    while i < len(args):
        a = args[i]
        for flag in ("-c", "--config", "-p", "--path"):
            if a == flag and i + 1 < len(args):
                v = args[i + 1]
            elif a.startswith(flag + "=") and flag.startswith("--"):
                v = a.split("=", 1)[1]
            elif flag == "-c" and a.startswith("-c") and len(a) > 2 and not a.startswith("--"):
                v = a[2:]
            else:
                continue
            if flag in ("-p", "--path"):
                parts = [p for p in v.split("/") if p]
                if parts and parts[-1].endswith(".qml"):
                    parts = parts[:-1]
                names.update(parts[-1:])
            else:
                names.add(v)
        i += 1
    return names


def which(args, wide=False):
    """The shell this command line is, or None."""
    if not args:
        return None
    p = prog(args[0])
    if p in NEVER or any("monolith" in a for a in args):
        return None
    # (a script of theirs run by its interpreter: python3 /usr/bin/caelestia, gjs …/hyprpanel)
    if re.match(r"(python[\d.]*|gjs|node|bun)$", p):
        script = next((a for a in args[1:] if not a.startswith("-")), "")
        p = prog(script)
    # (qs ipc / msg / log / list / kill …: a short command to a shell, not the shell)
    if p in QS and len(args) > 1 and args[1] in ("ipc", "msg", "log", "list", "kill"):
        return None
    # (ryoku-shell quit / lock / settings …: a short command to Ryoku's bar, not the bar)
    if p == "ryoku-shell" and "daemon" not in args[1:]:
        return None
    # (ryoku-host session start …: the line Ryoku's Hyprland config starts its whole session with,
    # the bar among it. Not known, a config that starts Ryoku passed for one that starts no shell)
    if p == "ryoku-host":
        return "Ryoku" if args[1:3] == ["session", "start"] else None
    # (ryogami wallpaper ui / random …: a command to Ryoku's wallpaper program, which runs bare)
    if p == "ryogami" and len(args) > 1:
        return None
    conf = qs_config(args[1:]) if p in QS else set()
    for name, (qs_names, progs) in ({**SHELLS, **MORE} if wide else SHELLS).items():
        if p in progs:
            return name
        if conf & qs_names:
            return name
    return None


def environ(pid):
    try:
        raw = open("/proc/%d/environ" % pid, "rb").read().split(b"\0")
    except OSError:
        return {}
    out = {}
    for kv in raw:
        if b"=" in kv:
            k, v = kv.split(b"=", 1)
            out[k.decode(errors="replace")] = v.decode(errors="replace")
    return out


# ── command lines as written in a config, a service or an autostart entry ──
SHS = {"sh", "bash", "dash", "zsh", "fish", "ksh"}
# (what only starts the rest of its line; its options that take a value of their own)
WRAPS = {"env": {"-u", "--unset", "-C", "--chdir"}, "nohup": set(), "setsid": set(), "exec": {"-a"}, "nice": {"-n", "--adjustment"},
         "ionice": {"-c", "-n", "--class", "--classdata"}, "systemd-cat": {"-t", "-p", "--identifier", "--priority"},
         "dbus-run-session": {"--config-file", "--dbus-daemon"}, "dbus-launch": set(), "uwsm-app": {"-s", "-a", "-u", "-t"},
         "app2unit": {"-s", "-a", "-u", "-t"}, "uwsm": {"-s", "-a", "-u", "-t"}, "command": set()}
# (what may stand beside it in a line that starts a shell and does nothing else)
BESIDE = {"sleep", "killall", "pkill", "kill", "pidof", "pgrep", "true", "test", "[", "wait", "cd", "export", "set"}


def pieces(line):
    """A shell line's commands, each a list of words."""
    try:
        lex = shlex.shlex(line, posix=True, punctuation_chars="();<>|&\n")
        lex.whitespace = " \t\r"
        lex.whitespace_split = True
        lex.commenters = ""
        words = list(lex)
    except ValueError:
        return []
    out, cur, skip = [], [], False
    for w in words:
        if w and set(w) <= set("();|&\n"):
            out.append(cur)
            cur, skip = [], False
        elif w and set(w) <= set("<>&"):
            # (a redirection: where it goes isn't a word of the command)
            if cur and cur[-1].isdigit():
                cur.pop()
            skip = True
        elif skip:
            skip = False
        else:
            cur.append(w)
    out.append(cur)
    return [c for c in out if c]


def bare(words):
    """The words without what only starts them (env A=b, uwsm app --, nohup …), and the line a
    sh -c among them runs (then there are no words)."""
    while words:
        p = prog(words[0])
        if re.match(r"[A-Za-z_]\w*=", words[0]):
            words = words[1:]
            continue
        if p in SHS and len(words) > 2:
            for i, w in enumerate(words[1:], 1):
                if re.match(r"-[a-z]*c$", w):
                    # (systemd writes a service's line without its quotes: the rest is all of it)
                    return [], " ".join(words[i + 1:])
                if not w.startswith("-"):
                    break
            return words, None
        if p not in WRAPS:
            return words, None
        i = 1
        if p == "uwsm":
            if len(words) < 2 or words[1] != "app":
                return words, None
            i = 2
        while i < len(words) and words[i].startswith("-"):
            if words[i] == "--":
                i += 1
                break
            i += 2 if words[i] in WRAPS[p] else 1
        words = words[i:]
    return [], None


def names_in(line, wide=False, depth=0):
    """The shells a line runs, and whether it runs anything else."""
    names, other = [], False
    for words in pieces(line) if isinstance(line, str) else [line]:
        words, inner = bare(words)
        if inner is not None:
            if depth < 3:
                f, o = names_in(inner, wide, depth + 1)
                names += f
                other = other or o
            continue
        if not words:
            continue
        n = which(words, wide)
        if n:
            names.append(n)
        elif prog(words[0]) not in BESIDE:
            other = True
    return names, other


def is_shell(line, wide=False):
    """The shell a line starts when that's all it does; None for anything else."""
    f, other = names_in(line, wide)
    return f[0] if f and not other else None


# ── systemd user services ──
def ctl(*args):
    return subprocess.run(["systemctl", "--user", *args], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, universal_newlines=True)


def unit_shell(unit, lines, wide=False):
    """The shell a service (its name, its ExecStart lines) is, or None."""
    if "monolith" in unit or any("monolith" in l for l in lines):
        return None
    got = [is_shell(l, wide) for l in lines]
    if got and all(got):
        return got[0]
    stem = unit.rsplit(".", 1)[0].lower()
    return next((n for n, s in UNITS.items() if stem in s), None)


def units(only=None, wide=False):
    r = ctl("list-unit-files", "--type=service", "--no-legend")
    if r.returncode:
        sys.exit(2)
    names = [l.split()[0] for l in r.stdout.splitlines() if l.split() and "@." not in l.split()[0]]
    keys = ("Id", "ExecStart", "FragmentPath", "UnitFileState", "ActiveState", "MainPID")
    seen = set()
    for i in range(0, len(names), 100):
        out = ctl("show", "-p", ",".join(keys), *names[i:i + 100]).stdout
        for block in out.split("\n\n"):
            p, key = {}, None
            for l in block.split("\n"):
                k = l.split("=", 1)[0]
                if k in keys and "=" in l:
                    key = k
                    p[k] = (p[k] + "\n" if k in p else "") + l.split("=", 1)[1]
                elif key == "ExecStart":
                    p[key] += "\n" + l
            u = p.get("Id", "")
            if not u or u in seen:
                continue
            seen.add(u)
            name = unit_shell(u, re.findall(r"argv\[\]=(.*?) ; ignore_errors=", p.get("ExecStart", ""), re.S), wide)
            if name and (not only or name.lower() == only.lower()):
                yield [u, name] + [p.get(k) or "-" for k in keys[2:]]


# ── autostart entries ──
def text_of(path):
    with open(path, encoding="utf-8", errors="surrogateescape", newline="") as f:
        return f.read()


def entry_value(text, key):
    """(line number, value) of a key in [Desktop Entry]; (where to add it, None) when it has none."""
    group, at = None, None
    for i, l in enumerate(text.split("\n")):
        s = l.strip()
        if s.startswith("[") and s.endswith("]"):
            group = s
            if s == "[Desktop Entry]" and at is None:
                at = i + 1
        elif group == "[Desktop Entry]" and re.match(re.escape(key) + r"\s*=", s):
            return i, s.split("=", 1)[1].strip()
    return at, None


def entry(path, wide=False):
    t = text_of(path)
    if (entry_value(t, "Hidden")[1] or "").lower() == "true":
        return None
    return is_shell(entry_value(t, "Exec")[1] or "", wide)


def put(path, text):
    """Written beside it, then put in its place (a link of yours keeps pointing where it did)."""
    path = os.path.realpath(path)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    fd, tmp = tempfile.mkstemp(prefix=".monolith.", dir=os.path.dirname(path))
    try:
        with os.fdopen(fd, "w", encoding="utf-8", errors="surrogateescape", newline="") as f:
            f.write(text)
        os.chmod(tmp, os.stat(path).st_mode & 0o777 if os.path.exists(path) else 0o644)
        os.replace(tmp, path)
    except BaseException:
        try:
            os.unlink(tmp)
        except OSError:
            pass
        raise


def exclude(src, dst, names):
    """Only the NotShowIn= line changes (or comes in): every other line stays as it is."""
    t = text_of(src)
    at, value = entry_value(t, "NotShowIn")
    if at is None:
        sys.exit("no [Desktop Entry] in " + src)
    have = [x for x in (value or "").split(";") if x]
    add = [n for n in names.split(";") if n and n not in have]
    if not add:
        return ""
    lines = t.split("\n")
    cr = "\r" if lines[at - 1 if value is None else at].endswith("\r") else ""
    new = "NotShowIn=" + ";".join(have + add) + ";" + cr
    if value is None:
        lines.insert(at, new)
    else:
        lines[at] = new
    put(dst, "\n".join(lines))
    return ";".join(add) + ";"


# ── what a desktop's config starts at login ──
def kdl(t):
    """niri's config without its comments (// …, /* … */); what's in quotes stays."""
    out, i, depth = [], 0, 0
    while i < len(t):
        if t.startswith("/*", i):
            depth, i = depth + 1, i + 2
        elif depth and t.startswith("*/", i):
            depth, i = depth - 1, i + 2
        elif depth:
            if t[i] == "\n":
                out.append("\n")
            i += 1
        elif t[i] == '"':
            m = re.compile(r'"(?:[^"\\]|\\.)*"', re.S).match(t, i)
            end = m.end() if m else len(t)
            out.append(t[i:end])
            i = end
        elif t.startswith("//", i):
            i = t.find("\n", i)
            if i < 0:
                break
        else:
            out.append(t[i])
            i += 1
    return "".join(out)


def hashes(t):
    """A config without its # comments."""
    return "\n".join("" if l.lstrip().startswith("#") else re.sub(r"\s#(?!#).*", "", l) for l in t.split("\n"))


def lua(t):
    """A Lua config without its -- comments; what's in quotes stays."""
    t = re.sub(r"--\[\[.*?\]\]", "", t, flags=re.S)
    return re.sub(r'("(?:[^"\\\n]|\\.)*"|\'(?:[^\'\\\n]|\\.)*\')|--[^\n]*', lambda m: m.group(1) or "", t)


def files_from(path, rx, clean, seen):
    """The text of a config and of the files it takes in, without comments."""
    path = os.path.realpath(path)
    if path in seen or not os.path.isfile(path) or len(seen) > 200:
        return
    seen.add(path)
    try:
        t = clean(text_of(path))
    except OSError:
        return
    yield t
    for m in re.finditer(rx, t):
        inc = os.path.expanduser(os.path.expandvars(m.group(1).strip().strip("\"'")))
        for f in sorted(glob.glob(os.path.join(os.path.dirname(path), inc))):
            yield from files_from(f, rx, clean, seen)


def filled(line, names):
    for k in sorted(names, key=len, reverse=True):
        line = line.replace("$" + k, names[k])
    return line


# (main file, how it takes in another, how it starts something)
SETS = {
    "hyprland": ("hyprland.conf", r"(?m)^\s*source\s*=\s*(.+)$", r"execr?(?:-once)?\s*=\s*(?:\[[^\]]*\]\s*)?(.+)$"),
    "mango": ("config.conf", r"(?m)^\s*source(?:-optional)?\s*=\s*(.+)$", r"exec(?:-once)?\s*=\s*(.+)$"),
    "sway": ("config", r"(?m)^\s*include\s+(.+)$", r"(?:exec(?:_always)?\s+(?:--no-startup-id\s+)?|(?:bar\s+\{\s*)?swaybar_command\s+)(.+)$"),
}


def startup(kind, d):
    """The command lines a desktop's config starts at login (a line, or a list of words)."""
    j = lambda f: os.path.join(d, f)
    if kind == "niri":
        for t in files_from(j("config.kdl"), r'(?m)^\s*include\s[^"\n]*"([^"\n]+)"', kdl, set()):
            for m in re.finditer(r'(?m)(?:^|;)[ \t]*spawn(-sh)?-at-startup((?:[ \t]+(?:"(?:[^"\\]|\\.)*"|[^\s;"]+))+)', t):
                try:
                    words = shlex.split(m.group(2))
                except ValueError:
                    continue
                if words:
                    yield words[0] if m.group(1) else words
    elif kind in ("driftwm", "umbriel"):
        try:
            import tomllib
            with open(j("config.toml"), "rb") as f:
                c = tomllib.load(f)
        except (ImportError, OSError, ValueError):
            return
        c = c if kind == "driftwm" else c.get("general")
        for a in (c.get("autostart") if isinstance(c, dict) else None) or []:
            if a and isinstance(a, (str, list)):
                yield a
    elif kind == "hyprland" and os.path.isfile(j("hyprland.lua")):
        # (Hyprland's Lua config: every one in the folder, as it can load any; not the keys' own)
        for f in sorted(glob.glob(j("**/*.lua"), recursive=True)):
            for l in lua(text_of(f)).split("\n"):
                for m in [] if "bind" in l else re.finditer(r'\bexec_(?:cmd|once)\s*\(\s*(?:"((?:[^"\\]|\\.)*)"|\'([^\'\n]*)\'|\[\[(.*?)\]\])', l):
                    yield re.sub(r"\\(.)", r"\1", m.group(1)) if m.group(1) is not None else m.group(2) or m.group(3) or ""
    elif kind in SETS:
        main_file, inc, rx = SETS[kind]
        names, lines = {}, []
        for t in files_from(j(main_file), inc, hashes, set()):
            for l in t.split("\n"):
                l = l.strip()
                v = re.match(r"(?:set\s+)?\$([\w-]+)\s*(?:=|\s)\s*(.*)$", l)
                if v:
                    names[v.group(1)] = filled(v.group(2).strip(), names)
                m = re.match(rx, l)
                if m:
                    lines.append(m.group(1))
        for l in lines:
            yield filled(l, names)


def starts(kind, d):
    out = []
    for l in startup(kind, d):
        for n in names_in(l)[0]:
            if n not in out:
                out.append(n)
    return out


def starts_monolith(kind, d):
    todo = list(startup(kind, d))
    while todo:
        l = todo.pop()
        for words in pieces(l) if isinstance(l, str) else [l]:
            words, inner = bare(words)
            if inner:
                todo.append(inner)
            elif words and (prog(words[0]) == "monolithd" or (prog(words[0]) == "monolith" and words[1:2] == ["start"])):
                return True
    return False


# what says which graphical session a process is in
DISPLAY_KEYS = ("WAYLAND_DISPLAY", "NIRI_SOCKET", "HYPRLAND_INSTANCE_SIGNATURE", "SWAYSOCK", "MANGO_INSTANCE_SIGNATURE",
                "UMBRIEL_SOCKET", "DRIFTWM_SOCKET", "BEDROCK_SOCKET")
SESSION_KEYS = ("WAYLAND_DISPLAY", "XDG_RUNTIME_DIR", "NIRI_SOCKET", "HYPRLAND_INSTANCE_SIGNATURE")


def same_session(pid):
    env = environ(pid)
    for k in SESSION_KEYS:
        mine = os.environ.get(k)
        if mine and env.get(k) != mine:
            return False
    # (none of ours set: not in a graphical session, so nothing is "this session's". The runtime
    # folder alone says nothing: every session of yours has the same one, a login over ssh too)
    return any(os.environ.get(k) and env.get(k) == os.environ[k] for k in DISPLAY_KEYS)


def service_of(pid):
    """The systemd user service this process is the main one of, or None (never the service a whole
    session runs in: there the main process is the compositor)."""
    try:
        path = open("/proc/%d/cgroup" % pid).read().strip().split("\n")[-1].split(":", 2)[2]
    except (OSError, IndexError):
        return None
    unit = path.rsplit("/", 1)[-1]
    if "/user@" not in path or not unit.endswith(".service") or unit.startswith("user@"):
        return None
    try:
        r = ctl("show", "-p", "MainPID", "--value", unit)
    except OSError:
        return None
    return unit if r.returncode == 0 and r.stdout.strip() == str(pid) else None


def ancestors():
    out, p = set(), os.getpid()
    while p > 1:
        out.add(p)
        try:
            p = int(open("/proc/%d/stat" % p).read().rsplit(")", 1)[1].split()[1])
        except (OSError, ValueError, IndexError):
            break
    return out


def found(only=None, session=False, but=None, wide=False):
    uid, mine = os.getuid(), ancestors()
    for d in os.listdir("/proc"):
        if not d.isdigit():
            continue
        pid = int(d)
        if pid in mine:
            continue
        try:
            if os.stat("/proc/%d" % pid).st_uid != uid:
                continue
            args = [a.decode(errors="replace") for a in open("/proc/%d/cmdline" % pid, "rb").read().split(b"\0") if a]
        except OSError:
            continue
        name = which(args, wide)
        if not name or (only and name.lower() != only.lower()) or (but and name.lower() == but.lower()):
            continue
        if session and not same_session(pid):
            continue
        yield pid, name


def main(argv):
    if not argv or argv[0] not in ("list", "stop", "units", "entry", "exclude", "startup", "monolith", "here"):
        sys.exit(__doc__)
    only, but, session, wide, rest, i = None, None, False, False, [], 1
    while i < len(argv):
        if argv[i] == "--shell" and i + 1 < len(argv):
            only = argv[i + 1]
            i += 1
        elif argv[i] == "--except" and i + 1 < len(argv):
            but = argv[i + 1]
            i += 1
        elif argv[i] == "--session":
            session = True
        elif argv[i] == "--wide":
            wide = True
        else:
            rest.append(argv[i])
        i += 1
    what = argv[0]
    if what == "units":
        for u in units(only, wide):
            print("\t".join(u))
        return
    if what == "entry":
        name = entry(rest[0], wide)
        print(name) if name else sys.exit(1)
        return
    if what == "exclude":
        print(exclude(*rest[:3]))
        return
    if what == "startup":
        for n in starts(*rest[:2]):
            print(n)
        return
    if what == "monolith":
        sys.exit(0 if starts_monolith(*rest[:2]) else 1)
    if what == "here":
        sys.exit(0 if rest and rest[0].isdigit() and int(rest[0]) > 1 and same_session(int(rest[0])) else 1)
    hits = list(found(only, session, but, wide))
    if what == "list":
        for pid, name in hits:
            print(pid, name)
        return
    stopped = []
    for pid, name in hits:
        try:
            # (a service's own process: the service is stopped, for this login. Ended by hand, one
            # that says Restart=always was back two seconds later. Asked for, not waited for:
            # Ryoku's has no time limit for stopping, and a stop that hangs would hang this)
            unit = service_of(pid)
            # (already asked and still there, its own stop command stuck: ended by hand after all.
            # A service on its way down isn't started again)
            stuck = unit and ctl("show", "-p", "ActiveState", "--value", unit).stdout.strip() == "deactivating"
            if unit and not stuck and ctl("stop", "--no-block", unit).returncode == 0:
                if name not in stopped:
                    stopped.append(name)
                continue
            os.kill(pid, signal.SIGTERM)
            if name not in stopped:
                stopped.append(name)
        except OSError:
            pass
    if stopped:
        print(" ".join(stopped))


if __name__ == "__main__":
    main(sys.argv[1:])
