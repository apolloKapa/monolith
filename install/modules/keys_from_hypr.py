#!/usr/bin/env python3
"""Your own shortcuts in Hyprland's config, in the words of Monolith's keymap (niri's).

    keys_from_hypr.py       (prints them)

Read by monolith/shell/scripts/keys_travel.py, which takes your keys along to the next desktop. Both
kinds of config (hyprland.lua and hyprland.conf) and what they pull in. What the keymap has no word for
(groups, special workspaces, splits, Hyprland's own commands) is left out.
"""
import glob
import os
import re
import shutil

CONF = os.environ.get("XDG_CONFIG_HOME") or ""
HYPR = os.path.join(CONF if os.path.isabs(CONF) else os.path.join(os.path.expanduser("~"), ".config"), "hypr")
DIRS = {"l": "left", "r": "right", "u": "up", "d": "down", "left": "left", "right": "right", "up": "up", "down": "down"}
FOCUS = {"left": "focus-column-left", "right": "focus-column-right", "up": "focus-window-up", "down": "focus-window-down"}
MOVE = {"left": "move-column-left", "right": "move-column-right", "up": "move-window-up", "down": "move-window-down"}
KEYS = {k.lower(): k for k in (
    "Left Right Up Down Return Tab Space Escape BackSpace Delete Insert Home End Page_Up Page_Down Print Pause Menu "
    "Comma Period Slash Backslash Semicolon Apostrophe Grave Minus Equal BracketLeft BracketRight "
    "KP_Enter KP_Add KP_Subtract Less Greater Plus").split()}
KEYS.update({"enter": "Return", "esc": "Escape", "prior": "Page_Up", "next": "Page_Down", "mouse_down": "WheelScrollDown",
             "mouse_up": "WheelScrollUp", "mouse:274": "MouseMiddle", "mouse:275": "MouseBack", "mouse:276": "MouseForward",
             **{"mouse:%d" % (271 + n): "Mouse%d" % n for n in range(6, 17)}})


def key_of(words):
    """Hyprland's keys ("SUPER", "SHIFT", "left") as Monolith's keymap writes them ("Mod+Shift+Left")."""
    mods, key = set(), None
    for w in words:
        m = {"super": "Mod", "mod4": "Mod", "win": "Mod", "logo": "Mod", "meta": "Mod", "ctrl": "Ctrl", "control": "Ctrl",
             "shift": "Shift", "alt": "Alt", "mod1": "Alt"}.get(w.lower())
        if m:
            mods.add(m)
        elif key:
            return None
        else:
            key = w
    if not key:
        return None
    code = re.fullmatch(r"code:(\d+)", key)
    if code:
        n = int(code.group(1))
        if not 10 <= n <= 19:
            return None
        key = str((n - 9) % 10)
    # (the volume and media keys: Monolith's do them, with its own pop-up)
    if key.startswith("XF86") or not mods and not re.fullmatch(r"(?i)f\d+|print|pause", key):
        return None
    name = KEYS.get(key.lower()) or (key.upper() if re.fullmatch(r"(?i)[a-z]|f\d{1,2}", key) else key if re.fullmatch(r"\d|[A-Za-z_]+", key) else None)
    return "+".join([m for m in ("Mod", "Ctrl", "Alt", "Shift") if m in mods] + [name]) if name else None


def run(cmd):
    """A program's key, or None for one that only works on Hyprland."""
    cmd = re.sub(r"^\s*(\[[^\]]*\]\s*)?(uwsm(-| )app\s+(--\s+)?)?", "", cmd).strip()
    if not cmd or re.search(r"\bhypr|\bhl\.", cmd):
        return None
    # (a program that isn't here, and another shell's menus: Monolith's do that)
    # (GTK_THEME=… before it is no program)
    words = re.sub(r"^(env\s+)?(\w+=(\"[^\"]*\"|'[^']*'|\S*)\s+)*", "", cmd).split()
    if not words:
        return None
    first = os.path.expanduser(os.path.expandvars(words[0].strip("\"'")))
    if re.fullmatch(r"(.*/)?(qs|quickshell|ags|astal|eww|waybar|caelestia|noctalia(-shell)?|dms|swaync-client|makoctl)", first) or not shutil.which(first):
        return None
    return 'spawn-sh "%s"' % cmd.replace("\\", "\\\\").replace('"', '\\"')


def workspace(w, move):
    # (a screen's own third one, as Monolith's keys there have it: "m~3")
    w = re.sub(r"^[mr]~(?=\d+$)", "", w.strip().strip("\"'"))
    n = re.fullmatch(r"\d+", w)
    if n and 1 <= int(w) <= 10:
        return ("move-column-to-workspace " if move else "focus-workspace ") + w
    s = re.fullmatch(r"[emr]?~?([+-])1", w)
    if s:
        return ("move-column-to-workspace-" if move else "focus-workspace-") + ("down" if s.group(1) == "+" else "up")
    return None


def wider(x):
    # (a name that isn't a number here: this key is left out, not every key after it (#1266))
    try:
        x = int(float(x))
    except (TypeError, ValueError, OverflowError):
        return None
    # (Hyprland's step is in pixels: as a share of the screen, 2 to 20 in a hundred)
    return 'set-column-width "%s%d%%"' % ("+" if x > 0 else "-", min(20, max(2, round(abs(x) / 16)))) if x else None


def classic(name, arg):
    """A classic config's dispatcher in the keymap's words, or None."""
    name, arg = name.strip().lower(), arg.strip()
    if name in ("exec", "execr"):
        return run(arg)
    if name in ("killactive", "closewindow", "forcekillactive"):
        return "close-window"
    if name == "togglefloating":
        return "toggle-window-floating"
    if name == "fullscreen":
        return "maximize-column" if arg.startswith("1") else "fullscreen-window"
    if name == "movefocus":
        return FOCUS.get(DIRS.get(arg.lower(), ""))
    if name in ("movewindow", "swapwindow", "movewindoworgroup"):
        if arg.lower().startswith("mon:"):
            d = DIRS.get(arg[4:].strip().lower())
            return d and "move-column-to-monitor-" + d
        return MOVE.get(DIRS.get(arg.lower(), ""))
    if name == "workspace":
        return workspace(arg, False)
    if name in ("movetoworkspace", "movetoworkspacesilent"):
        return workspace(arg, True)
    if name == "focusmonitor":
        d = DIRS.get(arg.lower())
        return d and "focus-monitor-" + d
    if name == "resizeactive":
        m = re.match(r"(-?\d+)%?\s+(-?\d+)", arg)
        return m and wider(m.group(1))
    if name == "cyclenext":
        return 'spawn "bedrock" "msg" "cycle-windows" "next"'
    if name == "exit":
        return "quit"
    return None


def modern(call, known=None):
    """A Lua config's dispatcher (hl.dsp.…) in the keymap's words, or None. `known`: what the names in
    it stand for."""
    known = known or {}
    m = re.match(r"hl\.dsp\.([\w.]+)\s*\((.*)\)\s*$", call.strip(), re.S)
    if not m:
        return None
    name, a = m.group(1), m.group(2)

    def field(k):
        # (a text, a number or a name alone; a sum isn't worked out)
        f = re.search(r"\b%s\s*=\s*(\"[^\"]*\"|'[^']*'|-?[\w.]+)\s*(?=[,;}]|$)" % k, a)
        if not f:
            return None
        v = f.group(1)
        minus, name = ("-", v[1:]) if v[0] == "-" else ("", v)
        return minus + known[name] if name in known else v.strip("\"'")
    if name == "exec_cmd":
        t = re.match(r"\s*(\"(?:[^\"\\]|\\.)*\"|'(?:[^'\\]|\\.)*')", a)
        return run(re.sub(r"\\(.)", r"\1", t.group(1)[1:-1])) if t else None
    if name in ("window.close", "window.kill"):
        return "close-window"
    if name == "window.float":
        return "toggle-window-floating"
    if name == "window.fullscreen":
        return "maximize-column" if field("mode") in ("maximized", "1") else "fullscreen-window"
    if name in ("focus", "window.move", "window.swap"):
        move = name != "focus"
        if field("workspace"):
            return workspace(field("workspace"), move)
        d = DIRS.get((field("monitor") or "").lower())
        if d:
            return ("move-column-to-monitor-" if move else "focus-monitor-") + d
        return (MOVE if move else FOCUS).get(DIRS.get((field("direction") or "").lower(), ""))
    if name == "window.resize":
        return wider(field("x") or 0) if field("x") else None
    if name == "window.cycle_next":
        return 'spawn "bedrock" "msg" "cycle-windows" "next"'
    if name == "exit":
        return "quit"
    return None


def lua_text(e, known):
    """A Lua string made of texts and names (mainMod .. " + Q"), or None when it's more than that."""
    out = ""
    for part in re.findall(r"\"(?:[^\"\\]|\\.)*\"|'(?:[^'\\]|\\.)*'|\.\.|[^\s\"'.]+|\S", e):
        if part == "..":
            continue
        if part[0] in "\"'":
            out += re.sub(r"\\(.)", r"\1", part[1:-1])
        elif part in known:
            out += known[part]
        else:
            return None
    return out


def lua_plain(text):
    """Lua without its comments, and with [[texts]] as "texts". What's in quotes is left as it is:
    dashes in there are no comment, and a comment after a line is one (#1267)."""
    out, i = [], 0
    for m in re.finditer(r"""--\[(=*)\[.*?(?:\]\1\]|\Z)|--[^\n]*|"(?:[^"\\\n]|\\.)*"|'(?:[^'\\\n]|\\.)*'|\[(=*)\[(.*?)\]\2\]""", text, re.S):
        out.append(text[i:m.start()])
        t, i = m.group(0), m.end()
        if t.startswith("--"):
            out.append("\n" * t.count("\n") or " ")
        elif t[0] == "[" and "\n" not in t:
            out.append('"' + m.group(3).replace("\\", "\\\\").replace('"', '\\"') + '"')
        else:
            out.append(t)
    return "".join(out) + text[i:]


def split_args(text, i):
    """A call's arguments from just after its ( : ([each one's text], where it ends)."""
    args, start, depth, q = [], i, 0, None
    while i < len(text):
        c = text[i]
        if q:
            if c == "\\":
                i += 1
            elif c == q:
                q = None
        elif c in "\"'":
            q = c
        elif c in "({[":
            depth += 1
        elif c in ")}]":
            if not depth:
                return args + [text[start:i].strip()], i
            depth -= 1
        elif c == "," and not depth:
            args.append(text[start:i].strip())
            start = i + 1
        i += 1
    return args, i


# what counts in a Lua config, looked for where no text is
LUA = re.compile(r"^[ \t]*(?:local\s+)?(?P<name>\w+)[ \t]*=(?!=)[ \t]*(?P<value>[^\n]+)$|\b(?P<pull>require|dofile)\b\s*\(?\s*|\bhl\.(?P<call>bind|unbind)\s*\(", re.M)


class Reader:
    """Reads the config the way Hyprland does: line by line, a file it pulls in at the line that does
    (each one was read before the whole of the file it's in, so the wrong key or name won, #1270)."""

    def __init__(self):
        self.got, self.known, self.mode = {}, {}, False
        self.inside, self.read = [], []
        self.own = os.path.realpath(os.path.join(HYPR, "monolith")) + os.sep

    def file(self, p, lua):
        p = os.path.realpath(os.path.expanduser(p))
        if p in self.inside or len(self.inside) > 6 or len(self.read) > 80 or not os.path.isfile(p):
            return
        if p.startswith(self.own) and not os.path.basename(p).startswith("my-keys"):
            # (Monolith's own folder isn't yours, except the file of keys you added in Settings)
            return self.mine(lua)
        try:
            with open(p, encoding="utf-8", errors="replace") as f:
                text = f.read()
        except OSError:
            return
        self.read.append(p)
        self.inside.append(p)
        (self.lua if lua else self.classic)(text, os.path.dirname(p))
        self.inside.pop()

    def mine(self, lua):
        for f in sorted(glob.glob(os.path.join(HYPR, "monolith", "my-keys*" + (".lua" if lua else ".conf")))):
            if os.path.realpath(f) not in self.read:
                self.file(f, lua)

    def off(self, words):
        """a key taken off again (#1269)"""
        if [w.lower() for w in words] == ["all"]:
            self.got.clear()
        else:
            self.got.pop(key_of(words), None)

    def lua(self, text, base=None):
        text = lua_plain(text)
        # (the same with every text blank, each at its place)
        bare = re.sub(r"""(["'])(?:\\.|(?!\1)[^\\\n])*\1""", lambda m: m.group(1) + " " * (len(m.group(0)) - 2) + m.group(1), text)
        at = 0
        while True:
            m = LUA.search(bare, at)
            if not m:
                return
            at = m.end()
            if m.group("name"):
                # (what it's set to can pull a file in itself: local x = require("y"))
                at = m.start("value")
                said = text[m.start("value"):m.end("value")].strip().rstrip(";").strip()
                v = said if re.fullmatch(r"-?\d+(\.\d+)?", said) else lua_text(said, self.known)
                if v is not None:
                    self.known[m.group("name")] = v
            elif m.group("pull"):
                t = re.match(r"""(["'])(.*?)\1""", text[m.end():])
                if not t or base is None:
                    continue
                if m.group("pull") == "dofile":
                    self.file(os.path.join(base, os.path.expanduser(t.group(2))), True)
                    continue
                mod = t.group(2).replace(".", "/")
                for p in (os.path.join(HYPR, mod + ".lua"), os.path.join(HYPR, mod, "init.lua")):
                    # (Lua reads a module once, however often it's asked for)
                    if os.path.isfile(p):
                        if os.path.realpath(p) not in self.read:
                            self.file(p, True)
                        break
            else:
                args, at = split_args(text, m.end())
                keys = lua_text(args[0], self.known) if args else None
                words = [w for w in re.split(r"[\s+]+", keys) if w] if keys else []
                if m.group("call") == "unbind":
                    self.off(words)
                    continue
                if len(args) < 2 or len(args) > 2 and re.search(r"\b(release|submap)\s*=", args[2]):
                    continue
                call = re.sub(r"exec_cmd\(\s*(.*)\)$", lambda x: "exec_cmd(\"%s\")" % (lua_text(x.group(1), self.known) or "").replace("\\", "\\\\").replace('"', '\\"'), args[1], flags=re.S)
                k, a = key_of(words), modern(call, self.known)
                if k and a:
                    self.got[k] = a

    def classic(self, text, base=None):
        def fill(t):
            return re.sub(r"\$(\w+)", lambda x: self.known.get(x.group(1), x.group(0)), t)
        for line in text.split("\n"):
            line = re.sub(r"(?<!#)#(?!#).*$", "", line).replace("##", "#").rstrip()
            m = re.match(r"^\s*(\$?\w+)\s*=\s*(.*)$", line)
            if not m:
                continue
            word, said = m.group(1), fill(m.group(2).strip())
            if word[0] == "$":
                self.known[word[1:]] = said
            elif word == "source":
                if base is not None:
                    pat = os.path.join(base, os.path.expanduser(said))
                    for f in sorted(glob.glob(pat)) or [pat]:
                        self.file(f, False)
            elif word == "submap":
                self.mode = said.split()[:1] != ["reset"]
            elif word == "unbind" and not self.mode:
                parts = [x.strip() for x in said.split(",")]
                self.off([w for w in re.split(r"[\s_+&]+", parts[0]) if w] + [x for x in parts[1:2] if x])
            elif re.fullmatch(r"bind[a-z]*", word) and not self.mode:
                how = word[4:]
                if "m" in how or "r" in how:
                    continue
                # (only as many commas as there are parts: the rest is the command's own, to the letter (#1268))
                parts = [x.strip() for x in said.split(",", 4 if "d" in how else 3)]
                if "d" in how and len(parts) >= 4:
                    parts.pop(2)
                if len(parts) < 3:
                    continue
                k = key_of([w for w in re.split(r"[\s_+&]+", parts[0]) if w] + [parts[1]])
                a = classic(parts[2], ", ".join(parts[3:]))
                if k and a:
                    self.got[k] = a


def theirs(texts=None):
    """[(keys, what they do in the keymap's words)], the last of the same keys kept. `texts`: from
    these [(text, is it Lua)], else from Hyprland's config."""
    r = Reader()
    if texts is not None:
        for text, lua in texts:
            (r.lua if lua else r.classic)(text)
        return list(r.got.items())
    main = next((p for p in (os.path.join(HYPR, "hyprland.lua"), os.path.join(HYPR, "hyprland.conf")) if os.path.isfile(p)), None)
    if main:
        r.file(main, main.endswith(".lua"))
        r.mine(main.endswith(".lua"))
    return list(r.got.items())


if __name__ == "__main__":
    for key, what in theirs():
        print("%s { %s; }" % (key, what))
