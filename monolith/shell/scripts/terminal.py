#!/usr/bin/env python3
"""Settings -> Terminal: the terminal's see-through background, font, cursor and the rest, for every
terminal here that Monolith knows (kitty, foot, Ghostty, Alacritty).

    terminal.py read [TERMINAL]    JSON: the terminals here, the one asked about (what "kitty -e"
                                   or a path names; none: the first there), what it can do and what
                                   its own files say now, without Monolith's
    terminal.py apply JSON         what's set in Settings, written for each of them
                                   (a key that isn't there: the terminal's own config decides)

Each gets a file of Monolith's own beside its config, and one line in the config that takes it in,
after everything else there, so what's picked in Settings counts. With nothing picked both go again
and the config is what it was, to the byte. A config that can't be written is left alone and said.
"""
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

HOME = os.path.expanduser("~")
CONF = os.environ.get("XDG_CONFIG_HOME") or HOME + "/.config"
HEAD = "# Written by Monolith (Settings -> Terminal). Changes here are replaced."
NOTE = "# Monolith: Settings -> Terminal"
NAMES = {"kitty": "kitty", "foot": "foot", "ghostty": "Ghostty", "alacritty": "Alacritty"}
SHAPES = ("block", "beam", "underline")
# what each can do of what Settings has
CAN = {
    "kitty": "transparency blur background font size line ligatures pad cursor blink trail scrollback copySelect bell askClose tabs",
    "foot": "transparency blur background font size pad cursor blink scrollback copySelect",
    "ghostty": "transparency blur background font size line ligatures pad cursor blink copySelect bell askClose tabs",
    "alacritty": "transparency blur background font size pad cursor blink scrollback copySelect",
}
# what they do when nothing says otherwise
DEFAULTS = {
    "kitty": {"transparency": 0.0, "blur": False, "font": "", "size": 11.0, "line": 1.0, "ligatures": True, "pad": 0, "cursor": "block", "blink": True,
              "trail": False, "scrollback": 2000, "copySelect": False, "bell": True, "askClose": True, "tabs": "bottom"},
    "foot": {"transparency": 0.0, "blur": False, "font": "", "size": 8.0, "pad": 0, "cursor": "block", "blink": False, "scrollback": 1000, "copySelect": False},
    "ghostty": {"transparency": 0.0, "blur": False, "font": "", "size": 12.0, "line": 1.0, "ligatures": True, "pad": 2, "cursor": "block", "blink": True,
                "copySelect": False, "bell": False, "askClose": True, "tabs": "top"},
    "alacritty": {"transparency": 0.0, "blur": False, "font": "", "size": 11.25, "pad": 0, "cursor": "block", "blink": False, "scrollback": 10000, "copySelect": False},
}


class Cant(Exception):
    """said to the user: what couldn't be done"""


def text_of(path):
    """a file's words; "" when there's none"""
    try:
        # (its line ends as they are: they were all turned into this system's own (#1246))
        with open(path, encoding="utf-8", errors="surrogateescape", newline="") as f:
            return f.read()
    except (FileNotFoundError, NotADirectoryError):
        return ""


def write(path, text):
    """a whole file or none of it; through a link, and with the rights the old one had"""
    real = os.path.realpath(path)
    os.makedirs(os.path.dirname(real), exist_ok=True)
    fd, tmp = tempfile.mkstemp(dir=os.path.dirname(real), prefix=".monolith-")
    try:
        with os.fdopen(fd, "w", encoding="utf-8", errors="surrogateescape", newline="") as f:
            f.write(text)
        os.chmod(tmp, os.stat(real).st_mode & 0o7777 if os.path.exists(real) else 0o644)
        os.replace(tmp, real)
    except BaseException:
        if os.path.exists(tmp):
            os.unlink(tmp)
        raise


# ── what was picked, made safe to write into a config ──
def picked(j):
    """the values that can be used, each within its limits; anything else isn't written"""
    out = {}

    def num(key, lo, hi, whole=False):
        v = j.get(key)
        if isinstance(v, (int, float)) and not isinstance(v, bool) and v == v:
            v = min(max(v, lo), hi)
            out[key] = int(round(v)) if whole else round(float(v), 3)

    num("transparency", 0.0, 0.95)
    num("size", 4.0, 72.0)
    num("line", 0.7, 2.5)
    num("pad", 0, 200, True)
    num("scrollback", 0, 1000000, True)
    for key in ("blur", "ligatures", "blink", "trail", "copySelect", "bell", "askClose"):
        if isinstance(j.get(key), bool):
            out[key] = j[key]
    if j.get("cursor") in SHAPES:
        out["cursor"] = j["cursor"]
    if j.get("tabs") in ("top", "bottom"):
        out["tabs"] = j["tabs"]
    # (a name goes into four kinds of file: nothing that ends a line or a string in one)
    font = j.get("font")
    if isinstance(font, str) and font.strip() and not re.search(r"[\x00-\x1f\"'\\:,=#]", font):
        out["font"] = font.strip()
    if j.get("background") == "black":
        out["background"] = "000000"
    elif j.get("background") == "own" and re.fullmatch(r"#?[0-9a-fA-F]{6}", str(j.get("backgroundHex", "")).strip()):
        out["background"] = j["backgroundHex"].strip().lstrip("#").lower()
    return out


def n(v):
    """a number as a config has it: 12, 12.5"""
    return ("%.3f" % v).rstrip("0").rstrip(".") if isinstance(v, float) else str(v)


# ── the line that takes Monolith's file in ──
def eol(text):
    """how the lines of a file end"""
    m = re.search(r"\r?\n", text)
    return m.group(0) if m else "\n"


def cut(text, start, end, rest=""):
    """what Monolith put in (its note and the lines under it) taken out again, and what went before it:
    an empty line, or the end of a last line that had none"""
    before, after, e = text[:start], text[end:], eol(text)
    if rest:
        return before + rest + after
    if before.endswith(e + e) or not after:
        before = before.removesuffix(e)
    return before + after


def under(text):
    """something of yours under a section's name, before the next one's"""
    for line in text.split("\n"):
        if re.match(r"\s*\[", line):
            return False
        if line.strip() and line.strip()[0] not in "#;":
            return True
    return False


def config_without(text, ours, known):
    """a config without the lines that take Monolith's file in: `ours` says which do. One without
    Monolith's note over it only goes when that file is Monolith's (`known`)"""
    lines = [(m.start(), m.end(), m.group(0).strip("\r\n")) for m in re.finditer(r"[^\n]*\n|[^\n]+", text)]
    i, spans = 0, []
    while i < len(lines):
        noted = lines[i][2].strip() == NOTE
        first = j = i + noted
        while j < len(lines) and ours(lines[j][2]):
            j += 1
        if j > first and (noted or known or "#monolith" in lines[first][2]):
            # (foot: its section's name stays for what you wrote after it)
            head = "[main]" + eol(text) if lines[first][2].startswith("[") and under(text[lines[j - 1][1]:]) else ""
            spans.append((lines[i][0], lines[j - 1][1], head, noted))
        i = max(j, i + 1)
    for start, end, head, noted in reversed(spans):
        text = cut(text, start, end, head) if noted else text[:start] + head + text[end:]
    return text


def with_line(text, add):
    """…and with it, at the end"""
    e = eol(text)
    block = NOTE + e + add.replace("\n", e) + e
    # (an empty line before it, or only the end of the last line where that had none: cut() knows by it)
    return text + e + block if text else block


def config_with(text, ours, known, add):
    """the config with Monolith's line last (add None: without it). One already last stays"""
    bare = config_without(text, ours, known)
    return bare if add is None else with_line(bare, add)


def takes_in(pattern, path):
    """a config's line that takes in `path` itself, whatever way it's written: another file of that
    name somewhere else is yours (#1244)"""
    def ours(line):
        m = re.fullmatch(pattern, line)
        return m is not None and os.path.normpath(os.path.join(os.path.dirname(path), os.path.expanduser(os.path.expandvars(m.group(1).strip())))) == os.path.normpath(path)
    return ours


# ── kitty ──
def kitty_dir():
    return os.environ.get("KITTY_CONFIG_DIRECTORY") or CONF + "/kitty"


def kitty_opts(path, seen=None):
    """{option: its last value}, the files taken in read too, Monolith's own not"""
    seen = seen if seen is not None else set()
    out = {}
    real = os.path.realpath(path)
    if real in seen or len(seen) > 50:
        return out
    seen.add(real)
    joined = re.sub(r"\n[ \t]*\\", "", text_of(path))
    for line in joined.split("\n"):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        key, _, val = line.partition(" ")
        val = val.strip()
        if key == "include":
            val = os.path.expandvars(os.path.expanduser(val))
            if os.path.basename(val) != "monolith-terminal.conf":
                out.update(kitty_opts(os.path.join(os.path.dirname(path), val), seen))
        elif key == "modify_font":
            what, _, by = val.partition(" ")
            out["modify_font " + what] = by.strip()
        else:
            out[key] = val
    return out


def number(s, other):
    m = re.match(r"\s*([0-9]*\.?[0-9]+)", str(s))
    return float(m.group(1)) if m else other


def yes(s):
    return str(s).strip().lower() in ("y", "yes", "true", "on", "1")


def kitty_now():
    o = kitty_opts(kitty_dir() + "/kitty.conf")
    v = {}
    if "background_opacity" in o:
        v["transparency"] = 1 - min(max(number(o["background_opacity"], 1.0), 0.0), 1.0)
    if "background_blur" in o:
        v["blur"] = number(o["background_blur"], 0) > 0
    if "font_family" in o:
        m = re.search(r'family=(?:"([^"]*)"|\'([^\']*)\'|(\S+))', o["font_family"])
        f = next(g for g in m.groups() if g) if m and any(m.groups()) else o["font_family"]
        v["font"] = "" if f in ("monospace", "auto") else f
    if "font_size" in o:
        v["size"] = number(o["font_size"], 11.0)
    by = o.get("modify_font cell_height", "")
    if by.endswith("%"):
        v["line"] = number(by, 100) / 100
    if "disable_ligatures" in o:
        v["ligatures"] = o["disable_ligatures"] != "always"
    if "window_padding_width" in o:
        v["pad"] = int(number(o["window_padding_width"], 0))
    if o.get("cursor_shape", "").lower() in SHAPES:
        v["cursor"] = o["cursor_shape"].lower()
    if "cursor_blink_interval" in o:
        v["blink"] = not re.match(r"\s*0*\.?0*(\s|$)", o["cursor_blink_interval"])
    if "cursor_trail" in o:
        v["trail"] = number(o["cursor_trail"], 0) > 0
    if "scrollback_lines" in o:
        v["scrollback"] = 1000000 if o["scrollback_lines"].strip().startswith("-") else int(number(o["scrollback_lines"], 2000))
    if "copy_on_select" in o:
        v["copySelect"] = o["copy_on_select"].lower() not in ("no", "n", "false", "")
    if "enable_audio_bell" in o:
        v["bell"] = yes(o["enable_audio_bell"])
    if "confirm_os_window_close" in o:
        v["askClose"] = not re.match(r"\s*0+(\s|$)", o["confirm_os_window_close"])
    if o.get("tab_bar_edge") in ("top", "bottom"):
        v["tabs"] = o["tab_bar_edge"]
    return v


def kitty_text(p):
    out = []
    if "transparency" in p:
        out += ["background_opacity " + n(round(1 - p["transparency"], 3)),
                "# (so windows that are open already can change too)", "dynamic_background_opacity yes"]
    if "blur" in p:
        out.append("background_blur %d" % (32 if p["blur"] else 0))
    if "background" in p:
        out.append("background #" + p["background"])
    if "font" in p:
        out += ["font_family " + p["font"], "bold_font auto", "italic_font auto", "bold_italic_font auto"]
    if "size" in p:
        out.append("font_size " + n(p["size"]))
    if "line" in p:
        out.append("modify_font cell_height %d%%" % round(p["line"] * 100))
    if "ligatures" in p:
        out.append("disable_ligatures " + ("never" if p["ligatures"] else "always"))
    if "pad" in p:
        out.append("window_padding_width %d" % p["pad"])
    if "cursor" in p:
        out.append("cursor_shape " + p["cursor"])
        # (kitty's own shell help makes it a beam at the prompt, whatever was picked)
        had = kitty_opts(kitty_dir() + "/kitty.conf").get("shell_integration", "enabled").split()
        if "disabled" not in had and "no-cursor" not in had:
            out.append("shell_integration " + " ".join([w for w in had if w != "enabled"] + ["no-cursor"]))
    if "blink" in p:
        out.append("cursor_blink_interval " + ("0.5" if p["blink"] else "0"))
    if "trail" in p:
        out.append("cursor_trail " + ("1" if p["trail"] else "0"))
    if "scrollback" in p:
        out.append("scrollback_lines %d" % p["scrollback"])
    if "copySelect" in p:
        out.append("copy_on_select " + ("clipboard" if p["copySelect"] else "no"))
    if "bell" in p:
        out.append("enable_audio_bell " + ("yes" if p["bell"] else "no"))
    if "askClose" in p:
        out.append("confirm_os_window_close " + ("-1" if p["askClose"] else "0"))
    if "tabs" in p:
        out.append("tab_bar_edge " + p["tabs"])
    return out


def kitty_apply(p):
    d = kitty_dir()
    own = d + "/monolith-terminal.conf"
    if put(d + "/kitty.conf", own, kitty_text(p), takes_in(r"\s*include\s+(.+?)\s*", own), "include monolith-terminal.conf") and shutil.which("pkill"):
        subprocess.run(["pkill", "-USR1", "-u", str(os.getuid()), "-x", "kitty"], stderr=subprocess.DEVNULL)


# ── foot ──
def ini(path, seen=None):
    """foot.ini as {(section, key): value}, the files taken in read too, Monolith's own not"""
    seen = seen if seen is not None else set()
    out = {}
    real = os.path.realpath(path)
    if real in seen or len(seen) > 50:
        return out
    seen.add(real)
    sec = "main"
    for line in text_of(path).split("\n"):
        line = line.strip()
        if not line or line[0] in "#;":
            continue
        m = re.fullmatch(r"\[([^\]]+)\].*", line)
        if m:
            sec = m.group(1).strip()
            continue
        key, _, val = line.partition("=")
        key, val = key.strip(), re.sub(r"\s+#.*$", "", val).strip().strip('"')
        if key == "include":
            if os.path.basename(val) != "monolith-terminal.ini":
                out.update(ini(os.path.join(os.path.dirname(path), os.path.expanduser(val)), seen))
        else:
            out[(sec, key)] = val
    return out


def foot_now():
    o = ini(CONF + "/foot/foot.ini")
    v = {}
    colour = lambda key: next((o[(s, key)] for s in ("colors-dark", "colors") if (s, key) in o), None)
    if colour("alpha") is not None:
        v["transparency"] = 1 - min(max(number(colour("alpha"), 1.0), 0.0), 1.0)
    if colour("blur") is not None:
        v["blur"] = yes(colour("blur"))
    font = o.get(("main", "font"), "").split(",")[0].split(":")
    if font[0].strip() and font[0].strip() != "monospace":
        v["font"] = font[0].strip()
    for part in font[1:]:
        if part.startswith("size="):
            v["size"] = number(part[5:], 8.0)
    if ("main", "pad") in o:
        v["pad"] = int(number(o[("main", "pad")], 0))
    if o.get(("cursor", "style")) in SHAPES:
        v["cursor"] = o[("cursor", "style")]
    if ("cursor", "blink") in o:
        v["blink"] = yes(o[("cursor", "blink")])
    if ("scrollback", "lines") in o:
        v["scrollback"] = int(number(o[("scrollback", "lines")], 1000))
    if ("main", "selection-target") in o:
        v["copySelect"] = o[("main", "selection-target")] in ("clipboard", "both")
    return v


def foot_ok(lines):
    """whether this foot knows what's written (a version before blur says no)"""
    with tempfile.NamedTemporaryFile("w", suffix=".ini") as f:
        f.write("\n".join(lines) + "\n")
        f.flush()
        try:
            r = subprocess.run(["foot", "--check-config", "-c", f.name], stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, timeout=5)
            return r.returncode == 0
        except (OSError, subprocess.SubprocessError):
            return False


def foot_section():
    """[colors] is [colors-dark] in newer ones"""
    return "colors-dark" if foot_ok(["[colors-dark]", "alpha=1.0"]) else "colors"


def foot_text(p):
    main, colours, cursor, out = [], [], [], []
    if "font" in p or "size" in p:
        now = foot_now()
        main.append("font=%s:size=%s" % (p.get("font") or now.get("font") or "monospace", n(p.get("size", now.get("size", 8.0)))))
        # (a bold or a slanted one of another font, named in foot.ini: this one's)
        own = ini(CONF + "/foot/foot.ini")
        for key, how in (("font-bold", ":weight=bold"), ("font-italic", ":slant=italic"), ("font-bold-italic", ":weight=bold:slant=italic")):
            if "font" in p and ("main", key) in own:
                main.append("%s=%s%s" % (key, p["font"], how))
    if "pad" in p:
        main.append("pad=%dx%d" % (p["pad"], p["pad"]))
    if "copySelect" in p:
        main.append("selection-target=" + ("both" if p["copySelect"] else "primary"))
    if "transparency" in p:
        colours.append("alpha=" + n(round(1 - p["transparency"], 3)))
    if "background" in p:
        colours.append("background=" + p["background"])
    if "blur" in p and foot_ok(["[" + foot_section() + "]", "blur=yes"]):
        colours.append("blur=" + ("yes" if p["blur"] else "no"))
    if "cursor" in p:
        cursor.append("style=" + p["cursor"])
    if "blink" in p:
        cursor.append("blink=" + ("yes" if p["blink"] else "no"))
    if main:
        out += ["[main]"] + main
    if colours:
        out += ["[" + foot_section() + "]"] + colours
    if cursor:
        out += ["[cursor]"] + cursor
    if "scrollback" in p:
        out += ["[scrollback]", "lines=%d" % p["scrollback"]]
    return out


def foot_apply(p):
    d = CONF + "/foot"
    own = d + "/monolith-terminal.ini"
    line = takes_in(r"\s*include\s*=\s*(.+?)\s*", own)
    text = foot_text(p)
    if text and not foot_ok(text):
        raise Cant("foot doesn't know one of these settings")
    # (an include belongs in [main]: said again, as it comes after every other section)
    put(d + "/foot.ini", own, text, lambda x: re.fullmatch(r"\[main\]\s*#monolith\s*", x) is not None or line(x), "[main] #monolith\ninclude=" + own)


# ── Ghostty ──
def ghostty_config():
    d = CONF + "/ghostty/"
    # (both are read, the newer name last)
    return d + "config.ghostty" if os.path.exists(d + "config.ghostty") else d + "config"


def ghostty_opts(path, seen=None):
    seen = seen if seen is not None else set()
    out, more = {}, []
    real = os.path.realpath(path)
    if real in seen or len(seen) > 50:
        return out
    seen.add(real)
    for line in text_of(path).split("\n"):
        line = line.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        key, _, val = line.partition("=")
        key, val = key.strip(), val.strip().strip('"')
        if key == "config-file":
            more.append(val.lstrip("?").strip('"'))
        elif key == "font-family" and val and out.get(key):
            pass  # (the ones after the first are for letters it doesn't have)
        else:
            out[key] = val
    for f in more:
        if os.path.basename(f) != "monolith-terminal":
            out.update(ghostty_opts(os.path.join(os.path.dirname(path), os.path.expanduser(f)), seen))
    return out


def ghostty_now():
    o = ghostty_opts(CONF + "/ghostty/config")
    if os.path.exists(CONF + "/ghostty/config.ghostty"):
        o.update(ghostty_opts(CONF + "/ghostty/config.ghostty"))
    v = {}
    if "background-opacity" in o:
        v["transparency"] = 1 - min(max(number(o["background-opacity"], 1.0), 0.0), 1.0)
    if "background-blur" in o:
        v["blur"] = o["background-blur"] not in ("false", "0", "")
    if o.get("font-family"):
        v["font"] = o["font-family"]
    if "font-size" in o:
        v["size"] = number(o["font-size"], 12.0)
    m = re.fullmatch(r"([+-]?[0-9.]+)%", o.get("adjust-cell-height", ""))
    if m:
        v["line"] = 1 + float(m.group(1)) / 100
    if "font-feature" in o:
        v["ligatures"] = "-calt" not in o["font-feature"] and "-liga" not in o["font-feature"]
    if "window-padding-x" in o:
        v["pad"] = int(number(o["window-padding-x"], 2))
    if o.get("cursor-style") in ("block", "bar", "underline"):
        v["cursor"] = {"bar": "beam"}.get(o["cursor-style"], o["cursor-style"])
    if o.get("cursor-style-blink"):
        v["blink"] = yes(o["cursor-style-blink"])
    if "copy-on-select" in o:
        v["copySelect"] = o["copy-on-select"] == "clipboard"
    if "bell-features" in o:
        v["bell"] = "audio" in re.split(r"[ ,]+", o["bell-features"])
    if "confirm-close-surface" in o:
        v["askClose"] = o["confirm-close-surface"] != "false"
    if o.get("gtk-tabs-location") in ("top", "bottom"):
        v["tabs"] = o["gtk-tabs-location"]
    return v


def ghostty_text(p):
    out = []
    if "transparency" in p:
        out.append("background-opacity = " + n(round(1 - p["transparency"], 3)))
    if "blur" in p:
        out.append("background-blur = " + ("true" if p["blur"] else "false"))
    if "background" in p:
        out.append("background = " + p["background"])
    if "font" in p:
        # (empty first: else it's one more font after the ones there)
        out += ['font-family = ""', "font-family = " + p["font"]]
    if "size" in p:
        out.append("font-size = " + n(p["size"]))
    if "line" in p:
        out.append("adjust-cell-height = %d%%" % round((p["line"] - 1) * 100))
    if "ligatures" in p:
        out += ['font-feature = ""'] + ([] if p["ligatures"] else ["font-feature = -calt", "font-feature = -liga"])
    if "pad" in p:
        out += ["window-padding-x = %d" % p["pad"], "window-padding-y = %d" % p["pad"]]
    if "cursor" in p:
        out += ["cursor-style = " + {"beam": "bar"}.get(p["cursor"], p["cursor"]), "shell-integration-features = no-cursor"]
    if "blink" in p:
        out.append("cursor-style-blink = " + ("true" if p["blink"] else "false"))
    if "copySelect" in p:
        out.append("copy-on-select = " + ("clipboard" if p["copySelect"] else "true"))
    if "bell" in p:
        out.append("bell-features = " + ("audio" if p["bell"] else "no-audio"))
    if "askClose" in p:
        out.append("confirm-close-surface = " + ("true" if p["askClose"] else "false"))
    if "tabs" in p:
        out.append("gtk-tabs-location = " + p["tabs"])
    return out


def ghostty_apply(p):
    conf = ghostty_config()
    own = os.path.dirname(conf) + "/monolith-terminal"
    put(conf, own, ghostty_text(p), takes_in(r"\s*config-file\s*=\s*\"?\??\"?(.+?)\"?\s*", own), "config-file = ?monolith-terminal")


# ── Alacritty ──
def toml(path):
    try:
        import tomllib
    except ImportError:
        raise Cant("Alacritty's settings need Python 3.11 or newer")
    try:
        return tomllib.loads(text_of(path))
    except tomllib.TOMLDecodeError as e:
        raise Cant("alacritty.toml has a mistake in it: %s" % e)


def alacritty_config():
    return next((p for p in (CONF + "/alacritty/alacritty.toml", CONF + "/alacritty.toml", HOME + "/.alacritty.toml") if os.path.exists(p)), CONF + "/alacritty/alacritty.toml")


def dig(t, *keys):
    for k in keys:
        t = t.get(k) if isinstance(t, dict) else None
    return t


def alacritty_now(t=None):
    t = toml(alacritty_config()) if t is None else t
    v = {}

    def take(key, kind, *at, how=lambda x: x):
        x = dig(t, *at)
        if isinstance(x, kind):
            v[key] = how(x)

    take("transparency", (int, float), "window", "opacity", how=lambda x: 1 - min(max(x, 0.0), 1.0))
    take("blur", bool, "window", "blur")
    take("font", str, "font", "normal", "family")
    take("size", (int, float), "font", "size", how=float)
    take("pad", int, "window", "padding", "x")
    take("scrollback", int, "scrolling", "history")
    take("copySelect", bool, "selection", "save_to_clipboard")
    style = dig(t, "cursor", "style")
    shape = style if isinstance(style, str) else dig(style, "shape")
    if isinstance(shape, str) and shape.lower() in SHAPES:
        v["cursor"] = shape.lower()
    if isinstance(dig(style, "blinking"), str):
        v["blink"] = style["blinking"].lower() in ("on", "always")
    return v


def alacritty_text(p):
    out = []
    win = []
    if "transparency" in p:
        win.append("opacity = " + ("%.3f" % (1 - p["transparency"])))
    if "blur" in p:
        win.append("blur = " + str(p["blur"]).lower())
    if "pad" in p:
        win.append("padding = { x = %d, y = %d }" % (p["pad"], p["pad"]))
    if win:
        out += ["[window]"] + win
    font = []
    if "size" in p:
        font.append("size = " + n(float(p["size"])))
    if "font" in p:
        font.append('normal = { family = "%s" }' % p["font"])
    if font:
        out += ["[font]"] + font
    style = []
    if "cursor" in p:
        style.append('shape = "%s"' % p["cursor"].capitalize())
    if "blink" in p:
        style.append('blinking = "%s"' % ("Always" if p["blink"] else "Never"))
    if style:
        out += ["[cursor]", "style = { %s }" % ", ".join(style)]
    if "scrollback" in p:
        out += ["[scrolling]", "history = %d" % min(p["scrollback"], 100000)]
    if "copySelect" in p:
        out += ["[selection]", "save_to_clipboard = " + str(p["copySelect"]).lower()]
    if "background" in p:
        out += ["[colors.primary]", 'background = "#%s"' % p["background"]]
    return out


def alacritty_line(text, path):
    """alacritty.toml with Monolith's file among the ones it takes in: in its own list when it has
    one, else a list of its own. Everything else in it stays as it is"""
    q, e = '"%s"' % path, eol(text)
    if q in text:
        return text
    had = re.search(r"^(\s*(?:general\s*\.\s*)?import\s*=\s*\[)", text, re.M)
    if had:
        rest = text[had.end():]
        return text[:had.end()] + q + ("" if re.match(r"\s*\]", rest) else ", ") + rest
    line = "import = [%s] %s" % (q, NOTE)
    table = re.search(r"^[ \t]*\[[ \t]*general[ \t]*\][^\n]*(\n?)", text, re.M)
    if table:
        # (the last line of the file, with no end: the one put under it has none either)
        return text[:table.end()] + (line + e if table.group(1) else e + line) + text[table.end():]
    # (general.… written out in front of everything else, or all of it on one line: [general] can't be
    # said besides (#1247))
    top = text[:m.start()] if (m := re.search(r"^[ \t]*\[", text, re.M)) else text
    dotted = re.search(r"^[ \t]*general[ \t]*\.", top, re.M)
    if dotted:
        return text[:dotted.start()] + "general." + line + e + text[dotted.start():]
    inline = re.search(r"^[ \t]*general[ \t]*=[ \t]*\{", top, re.M)
    if inline:
        rest = text[inline.end():]
        return text[:inline.end()] + " import = [%s]" % q + ("" if re.match(r"\s*\}", rest) else ",") + rest
    return with_line(text, "[general]\nimport = [%s]" % q)


def alacritty_bare(text, path):
    """…and without it"""
    note, q = re.escape(NOTE), re.escape('"%s"' % path)
    block = re.search(r"^%s\r?\n(\[general\]\r?\n)import = \[%s\](\r?\n|\Z)" % (note, q), text, re.M)
    if block:
        # (what you wrote under it since stays in [general] (#1245))
        text = cut(text, block.start(), block.end(), block.group(1) if under(text[block.end():]) else "")
    text = re.sub(r"\r?\nimport = \[%s\] %s\Z" % (q, note), "", text)
    text = re.sub(r"^(general\.)?import = \[%s\] %s\r?\n" % (q, note), "", text, flags=re.M)
    text = re.sub(r"(\{) import = \[%s\],?" % q, r"\1", text)
    return re.sub(q + r"(, ?)?", "", text)


def without_import(t, ours):
    """what an alacritty.toml says, but for Monolith's file"""
    t = json.loads(json.dumps(t, default=str))
    for at in (t, t.get("general") or {}):
        if isinstance(at, dict) and isinstance(at.get("import"), list):
            at["import"] = [x for x in at["import"] if x != ours]
            if not at["import"]:
                del at["import"]
    if t.get("general") == {}:
        del t["general"]
    return t


def alacritty_apply(p):
    conf = alacritty_config()
    ours = CONF + "/alacritty/monolith-terminal.toml"
    was = text_of(conf)
    said = toml(conf)
    text = alacritty_text(p)
    now = alacritty_bare(was, ours)
    if text:
        now = alacritty_line(now, ours)
    if now != was:
        # (read back: Monolith's file is in it, or no more, and all of yours says what it said)
        with tempfile.NamedTemporaryFile("w", suffix=".toml", encoding="utf-8", errors="surrogateescape", newline="") as f:
            f.write(now)
            f.flush()
            try:
                then = toml(f.name)
            except Cant:
                then = {}
            if (ours in (dig(then, "general", "import") or dig(then, "import") or [])) != bool(text) or without_import(then, ours) != without_import(said, ours):
                raise Cant("alacritty.toml couldn't be changed safely, so it wasn't")
    files(conf, was, now, ours, text)


# ── all of them ──
def files(conf, was, now, ours, text):
    """Monolith's file, then the config that takes it in (none of it any more: the config first).
    True when something changed"""
    want = "\n".join([HEAD] + text) + "\n" if text else ""
    had = text_of(ours)
    # (a file of that name you made yourself: never written over, never deleted (#1243))
    mine = had.startswith(HEAD)
    if want and had.strip() and not mine:
        raise Cant("%s is a file of your own, so it's left alone: rename it, then try again" % ours)
    if (had == want or not want and not mine) and was == now:
        return False
    try:
        if want and had != want:
            write(ours, want)
        if was != now:
            if now.strip():
                write(conf, now)
            elif os.path.exists(conf):
                # (made by Monolith for its line alone)
                os.unlink(os.path.realpath(conf)) if was.startswith(NOTE) else write(conf, now)
        if not want and mine:
            os.unlink(ours)
    except OSError as e:
        raise Cant("%s couldn't be written (%s)" % (e.filename or conf, e.strerror))
    return True


def put(conf, ours, text, is_ours, add):
    was = text_of(conf)
    return files(conf, was, config_with(was, is_ours, text_of(ours).startswith(HEAD), add if text else None), ours, text)


APPLY = {"kitty": kitty_apply, "foot": foot_apply, "ghostty": ghostty_apply, "alacritty": alacritty_apply}
NOW = {"kitty": kitty_now, "foot": foot_now, "ghostty": ghostty_now, "alacritty": alacritty_now}


def here():
    return [t for t in NAMES if shutil.which(t)]


def named(command):
    """the terminal a command starts ("/usr/bin/kitty -e"); "" when it says nothing"""
    word = (command.split() or [""])[0]
    return os.path.basename(word)


def read(command):
    have = here()
    used = named(command)
    t = used if used in have else (have[0] if have and not used else "")
    out = {"here": [{"id": x, "name": NAMES[x]} for x in have], "used": t, "other": used if used and used not in have else "", "can": [], "now": {}, "own": []}
    if not t:
        return out
    can = CAN[t].split()
    if t == "foot" and not foot_ok(["[" + foot_section() + "]", "blur=yes"]):
        can.remove("blur")
    out["can"] = can
    try:
        said = NOW[t]()
        # (Alacritty reads its own file last: what's in there counts over Settings)
        out["own"] = sorted(said) if t == "alacritty" else []
    except Cant as e:
        said, out["wrong"] = {}, str(e)
    now = dict(DEFAULTS[t])
    now.update(said)
    out["now"] = {k: (round(v, 3) if isinstance(v, float) else v) for k, v in now.items() if k in can}
    return out


def apply(j):
    p = picked(j if isinstance(j, dict) else {})
    wrong = []
    for t in NAMES:
        # (one that's gone: only what was written for it is taken away)
        if not shutil.which(t) and p:
            continue
        try:
            APPLY[t](p)
        except Cant as e:
            wrong.append("%s: %s" % (NAMES[t], e))
        except (OSError, ValueError) as e:
            wrong.append("%s: %s" % (NAMES[t], e))
    return {"ok": not wrong, "wrong": wrong}


def main():
    a = sys.argv[1:]
    if a[:1] == ["read"]:
        print(json.dumps(read(a[1] if len(a) > 1 else "")))
    elif a[:1] == ["apply"] and len(a) == 2:
        r = apply(json.loads(a[1]))
        print(json.dumps(r))
        sys.exit(0 if r["ok"] else 1)
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
