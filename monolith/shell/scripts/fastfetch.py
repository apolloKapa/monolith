#!/usr/bin/env python3
"""Fastfetch presets (Settings -> Appearance -> Fastfetchlings). Presets are fastfetch configs in
~/.config/monolith/fastfetch/NAME.jsonc; {{colors.ROLE.VARIANT.hex}} (.red, .green, .blue too) or {{ROLE}} in them becomes the
shell's colour (as the shell shows it: the wallpaper's or a colour theme's). The one in use is written to fastfetch's own config.

    fastfetch.py list              JSON: each preset, whether it's in use, and a preview (HTML)
    fastfetch.py apply NAME        use NAME
    fastfetch.py render            write the one in use again (after the colours change)
    fastfetch.py new               a new preset (from fastfetch's defaults); prints its name
    fastfetch.py duplicate NAME    a copy; prints its name
    fastfetch.py delete NAME
    fastfetch.py picture NAME FILE [small|medium|large]   a picture as NAME's logo (kitty)
    fastfetch.py picsize NAME small|medium|large          the picture's size
    fastfetch.py ascii NAME FILE   a text file (ASCII art) as NAME's logo: $1…$9 colour codes as
                                   fastfetch reads them, or the file's own colours (ANSI escapes).
                                   Kept in the ASCII list too, under the file's name
    fastfetch.py asciis            JSON: the ASCII arts kept (every file ever picked, until deleted):
                                   each one's title, its first lines and the presets showing it
    fastfetch.py ascii-use NAME TITLE   a kept ASCII art as NAME's logo
    fastfetch.py ascii-forget TITLE     a kept ASCII art deleted (presets showing it keep their copy)
    fastfetch.py text NAME         back to the text logo NAME had before its picture or ASCII art
    fastfetch.py distros NAME LOGO…  fastfetch's own logos of those systems side by side as NAME's
                                   logo, in that order (none: back to the text logo)
    fastfetch.py logos             JSON: every logo name this fastfetch has, lower case
    fastfetch.py support           "yes" if this fastfetch can show pictures at all
    fastfetch.py missing           JSON: the bundled presets that were deleted
    fastfetch.py restore           those copied in again, as they came (yours aren't touched)
    fastfetch.py seed              copy in the bundled presets that are missing (list does it too)
    fastfetch.py intact            "yes" if fastfetch's config is still as Monolith wrote it
"""
import base64
import concurrent.futures
import hashlib
import html
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import unicodedata

HOME = os.path.expanduser("~")
CONF = os.environ.get("XDG_CONFIG_HOME") or HOME + "/.config"
# (the shell's settings: always here, whatever XDG_CONFIG_HOME says)
NEXT_JSON = HOME + "/.config/monolith/next.json"
DIR = CONF + "/monolith/fastfetch"
TARGET = CONF + "/fastfetch/config.jsonc"
STATE_DIR = (os.environ.get("XDG_STATE_HOME") or HOME + "/.local/state") + "/monolith"
# the shell's colours as it shows them (the wallpaper's, or a colour theme's); the wallpaper
# palette only until the shell has written that
PALETTE = STATE_DIR + "/shell-palette.json" if os.path.exists(STATE_DIR + "/shell-palette.json") else STATE_DIR + "/next-palette.json"
HEADER = '// Monolith: the "%s" preset with the shell\'s colours, rewritten when they change.\n// Change it in Settings -> Appearance -> Fastfetchlings (%s), not here.\n'


# the presets Monolith comes with (Classic, Minimal, Monolith, Side), copied into DIR the first
# time they're missing there. DIR/.seeded remembers which were copied, so one you delete stays
# deleted. (The rewritten shell had lost them: a new install showed no presets at all.)
BUNDLED = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "assets", "fastfetch")
SEEDED = DIR + "/.seeded"
# a bundled preset that changed since it was copied: the copy is brought up to date while it is
# still exactly as an earlier Monolith left it, never one you changed (sha256 of the earlier ones)
EARLIER = {
    # (Side before 8.0.6: no GPU line, #57)
    "Side.jsonc": {"b0fd34371977cce9e23f688c80e7a34269c31da9d8511e3788d09f208646de92"},
}
# one that isn't among them any more: its copy goes too, while nobody changed it and it isn't in use
RETIRED = {"modOS.jsonc": "51f1b245e1dde7bc3da1cb67adfa01291eae1c6e7fb25219d99f05f39d9f2a5b"}
# the fallback when the bundled ones can't be found and there are no presets at all
FALLBACK = """// Monolith: a short list in your theme colours (built in: the bundled presets were missing)
{
  "$schema": "https://github.com/fastfetch-cli/fastfetch/raw/master/doc/json_schema.json",
  "logo": { "type": "small", "padding": { "top": 1, "right": 3 }, "color": { "1": "{{primary}}", "2": "{{tertiary}}" } },
  "display": { "separator": "  ", "color": { "keys": "{{primary}}", "output": "{{on_surface}}" } },
  "modules": ["title", "separator", "os", "kernel", "wm", "shell", "uptime", "memory", "break", { "type": "colors", "symbol": "circle" }]
}
"""


def seed():
    os.makedirs(DIR, exist_ok=True)
    try:
        done = set(open(SEEDED).read().split("\n"))
    except OSError:
        done = set()
    for f, was in RETIRED.items():
        try:
            if active() != f[:-6] and hashlib.sha256(open(os.path.join(DIR, f), "rb").read()).hexdigest() == was:
                os.remove(os.path.join(DIR, f))
        except OSError:
            pass
    added = []
    try:
        bundled = sorted(f for f in os.listdir(BUNDLED) if f.endswith(".jsonc"))
    except OSError:
        bundled = []
    for f in bundled:
        if f in done:
            mine = os.path.join(DIR, f)
            try:
                if hashlib.sha256(open(mine, "rb").read()).hexdigest() in EARLIER.get(f, ()):
                    shutil.copy(os.path.join(BUNDLED, f), mine)
                    if active() == f[:-6]:
                        write_target(f[:-6])
            except (OSError, ValueError):
                pass
            continue
        if not os.path.exists(os.path.join(DIR, f)):
            try:
                shutil.copy(os.path.join(BUNDLED, f), os.path.join(DIR, f))
            except OSError:
                continue
        added.append(f)
    if added:
        with open(SEEDED, "a") as fh:
            fh.write("".join(f + "\n" for f in added))
    # nothing bundled and nothing of your own: one built-in preset, so the page isn't empty
    if not any(f.endswith(".jsonc") for f in os.listdir(DIR)):
        open(os.path.join(DIR, "Monolith.jsonc"), "w").write(FALLBACK)
    # nothing in use yet and no fastfetch config of your own: the Monolith one (or the first)
    if not active() and not os.path.exists(TARGET):
        names = sorted(f[:-6] for f in os.listdir(DIR) if f.endswith(".jsonc"))
        if names:
            try:
                write_target("Monolith" if "Monolith" in names else names[0])
            except (OSError, ValueError):
                pass


def bundled_gone():
    """The presets Monolith comes with that aren't there (deleted): their names."""
    try:
        return sorted(f[:-6] for f in os.listdir(BUNDLED) if f.endswith(".jsonc") and not os.path.exists(os.path.join(DIR, f)))
    except OSError:
        return []


def restore():
    os.makedirs(DIR, exist_ok=True)
    failed = None
    for name in bundled_gone():
        try:
            shutil.copy(os.path.join(BUNDLED, name + ".jsonc"), path(name))
        except OSError as e:
            failed = e
    if failed:
        sys.exit("Couldn't bring a preset back: %s" % failed)


def presets():
    os.makedirs(DIR, exist_ok=True)
    return sorted(f[:-6] for f in os.listdir(DIR) if f.endswith(".jsonc"))


def active():
    try:
        m = re.search(r'the "(.+?)" preset', open(TARGET).readline())
        return m.group(1) if m else ""
    except OSError:
        return ""


def keep_defaults():
    """Settings -> Fastfetch -> "fastfetch's own colours": the shell's colours stay out of it.
    MONOLITH_FF_DEFAULTS (1/0) when Settings runs this right after changing it, else the setting"""
    env = os.environ.get("MONOLITH_FF_DEFAULTS")
    if env in ("0", "1"):
        return env == "1"
    try:
        return json.load(open(NEXT_JSON)).get("fastfetch", {}).get("defaultColors", False) is True
    except (OSError, ValueError, AttributeError):
        return False


def plain(text):
    """a preset without the shell's colours: every colour that names one ("keys": "{{primary}}",
    or a colour code built from {{colors.ROLE.VARIANT.red}} and the like inside a string) is left
    out, so fastfetch uses its own (the distribution's logo colours and so on)"""
    ph = r"\{\{[^}]*\}\}"
    # colour codes inside strings that are made of placeholders: \u001b[38;2;{{r}};{{g}};{{b}}m
    text = re.sub(r"(?:\\u001b|\\e|\x1b)\[[0-9;]*(?:" + ph + r"[0-9;]*)+m", "", text)
    # "name": "{{role}}" pairs (with the comma after them)
    text = re.sub(r'"[^"\\]*"\s*:\s*"' + ph + r'"\s*,?', "", text)
    text = re.sub(r",(\s*[}\]])", r"\1", text)
    return re.sub(ph, "", text)


def coloured(text):
    if keep_defaults():
        return plain(text)
    try:
        roles = json.load(open(PALETTE)).get("colors", {})
    except (OSError, ValueError):
        roles = {}

    def colour(role, variant="default"):
        v = roles.get(role, {})
        pick = v.get(variant) or v.get("default") or v.get("dark") or {}
        return pick.get("color", "#888888") if isinstance(pick, dict) else "#888888"
    def field(role, variant, what):
        c = colour(role, variant)
        r, g, b = int(c[1:3], 16), int(c[3:5], 16), int(c[5:7], 16)
        return {"hex": c, "hex_stripped": c[1:], "red": str(r), "green": str(g), "blue": str(b),
                "rgb": "rgb(%d, %d, %d)" % (r, g, b)}.get(what, c)
    # {{colors.ROLE.VARIANT.hex}} (or .red / .green / .blue / .hex_stripped / .rgb)
    text = re.sub(r"\{\{\s*colors\.(\w+)\.(\w+)\.(\w+)\s*\}\}", lambda m: field(m.group(1), m.group(2), m.group(3)), text)
    # the short form: {{primary}}
    text = re.sub(r"\{\{\s*(\w+)\s*\}\}", lambda m: colour(m.group(1)), text)
    # (a colour alone, as the terminal's own code: an older fastfetch (2.40, Debian 13's) says
    # "invalid color code" to "#rrggbb" and shows nothing at all; every one knows this)
    return re.sub(r'"#([0-9a-fA-F]{2})([0-9a-fA-F]{2})([0-9a-fA-F]{2})"', lambda m: '"38;2;%d;%d;%d"' % tuple(int(x, 16) for x in m.groups()), text)


def path(name):
    return os.path.join(DIR, name + ".jsonc")


# ── pictures as logos ──
# A preset's picture is copied (as a PNG, fitted) to DIR/images/NAME.png and shown with
# kitty's graphics protocol ("kitty-direct": kitty reads the file itself; it takes PNG only).
# The text logo it replaced is kept next to it (NAME.logo.json) for "Back to text".
IMAGES = DIR + "/images"
SIZES = {"small": 22, "medium": 32, "large": 44}     # width in terminal cells


def strip_jsonc(text):
    """JSON with comments (// and /* */) and trailing commas -> plain JSON; strings untouched."""
    out, i, n, in_str = [], 0, len(text), False
    while i < n:
        ch = text[i]
        if in_str:
            out.append(ch)
            if ch == "\\":
                out.append(text[i + 1:i + 2])
                i += 2
                continue
            if ch == '"':
                in_str = False
        elif ch == '"':
            in_str = True
            out.append(ch)
        elif text.startswith("//", i):
            j = text.find("\n", i)
            i = n if j < 0 else j
            continue
        elif text.startswith("/*", i):
            j = text.find("*/", i + 2)
            i = n if j < 0 else j + 2
            continue
        else:
            out.append(ch)
        i += 1
    # (trailing commas: only those outside strings. A label with ",]" in it lost its comma (#596))
    text, out = "".join(out), []
    for kind, a, b in tokens(text, keep_space=True):
        if kind == "," and CLOSE.match(text, b):
            continue
        out.append(text[a:b])
    return "".join(out)


CLOSE = re.compile(r"\s*[}\]]")


def tokens(text, keep_space=False):
    """(kind, start, end) for the parts of a JSONC text: "s" a string, "w" a word (number, true…),
    a punctuation mark as itself, " " a gap (keep_space only); comments are skipped"""
    i, n = 0, len(text)
    while i < n:
        ch = text[i]
        if ch == '"':
            j = i + 1
            while j < n and text[j] != '"':
                j += 2 if text[j] == "\\" else 1
            yield ("s", i, min(j + 1, n))
            i = j + 1
        elif text.startswith("//", i):
            j = text.find("\n", i)
            i = n if j < 0 else j
        elif text.startswith("/*", i):
            j = text.find("*/", i + 2)
            i = n if j < 0 else j + 2
        elif ch in "{}[]:,":
            yield (ch, i, i + 1)
            i += 1
        elif ch.isspace():
            j = i
            while j < n and text[j].isspace():
                j += 1
            if keep_space:
                yield (" ", i, j)
            i = j
        else:
            j = i
            while j < n and not text[j].isspace() and text[j] not in '{}[]:,"' and not text.startswith(("//", "/*"), j):
                j += 1
            yield ("w", i, j)
            i = j


def set_member(raw, key, value):
    """raw (a JSONC preset) with its top-level KEY set to VALUE (None: taken out), everything else
    as it was: comments, other keys, their spelling. Picture edits rewrote the whole preset from
    its parsed data, and the comments in it went (#597)"""
    toks = list(tokens(raw))
    depth, at = 0, None
    for k, (kind, a, b) in enumerate(toks):
        if kind in "{[":
            depth += 1
        elif kind in "}]":
            depth -= 1
        elif kind == "s" and depth == 1 and k + 1 < len(toks) and toks[k + 1][0] == ":" and toks[k - 1][0] in "{,":
            try:
                if json.loads(raw[a:b]) == key:
                    at = k
                    break
            except ValueError:
                pass
    line = raw.rfind("\n", 0, toks[at][1]) + 1 if at is not None else 0
    indent = re.match(r"[ \t]*", raw[line:]).group(0) if at is not None else "  "
    text = json.dumps(value, indent=2, ensure_ascii=False).replace("\n", "\n" + indent)
    if at is not None:
        # the value's end: its closing bracket, or the one word
        v, d, end = at + 2, 0, at + 2
        for end in range(v, len(toks)):
            if toks[end][0] in "{[":
                d += 1
            elif toks[end][0] in "}]":
                d -= 1
            if d == 0:
                break
        a, b = toks[at][1], toks[end][2]
        if value is not None:
            return raw[:toks[v][1]] + text + raw[b:]
        # (taken out with its comma: the one after it, else the one before)
        if end + 1 < len(toks) and toks[end + 1][0] == ",":
            b = toks[end + 1][2]
            b += len(re.match(r"[ \t]*\n?", raw[b:]).group(0))
            a = line if not raw[line:a].strip() else a
        elif toks[at - 1][0] == ",":
            a = toks[at - 1][1]
        return raw[:a] + raw[b:]
    if value is None:
        return raw
    first = next((k for k, t in enumerate(toks) if t[0] == "{"), None)
    if first is None:
        raise ValueError("not a fastfetch config")
    more = "," if toks[first + 1][0] != "}" else ""
    o = toks[first][2]
    return raw[:o] + "\n" + indent + json.dumps(key) + ": " + text + more + raw[o:]


def read_preset(name):
    raw = open(path(name), encoding="utf-8").read()
    return raw, json.loads(strip_jsonc(raw))


def write_preset(name, raw, logo, note=None):
    """the preset with LOGO as its logo (None: none), the rest of it as it was; NOTE: the picture's
    file name for its "// Picture:" line ("": the line goes, None: kept). Written beside it, then
    put in its place"""
    raw = set_member(raw, "logo", logo)
    if note is not None:
        raw = "".join(l for l in raw.splitlines(True) if not l.startswith("// Picture:"))
        if note:
            lines = raw.splitlines(True)
            k = next((i for i, l in enumerate(lines) if not l.lstrip().startswith("//")), len(lines))
            lines.insert(k, "// Picture: " + one_line(note) + "\n")
            raw = "".join(lines)
    part = path(name) + ".part"
    with open(part, "w", encoding="utf-8") as f:
        f.write(raw)
    os.replace(part, path(name))


def one_line(text):
    return " ".join(str(text).split())


def picture_of(data):
    logo = data.get("logo")
    if isinstance(logo, dict) and logo.get("type") in ("kitty", "kitty-direct", "sixel", "iterm", "chafa", "kitty-icat"):
        return logo
    return None


def fit_picture(src, dest, cells):
    """The picture as a PNG at most 2x what it shows at; returns its height in cells."""
    from PIL import Image, ImageOps
    im = ImageOps.exif_transpose(Image.open(src))
    im.seek(0)
    im = im.convert("RGBA")
    w, h = im.size
    px = cells * 20
    if w > px:
        im = im.resize((px, max(1, round(h * px / w))), Image.LANCZOS)
    os.makedirs(os.path.dirname(dest), exist_ok=True)
    tmp = dest + ".tmp.png"
    im.save(tmp, "PNG")
    os.replace(tmp, dest)
    # terminal cells are about twice as tall as wide
    return max(1, round(cells * (h / w) / 2.1))


def set_picture(name, src, size="medium"):
    raw, data = read_preset(name)
    keep = IMAGES + "/" + name + ".logo.json"
    if not picture_of(data) and not os.path.exists(keep):
        os.makedirs(IMAGES, exist_ok=True)
        json.dump(data.get("logo", {}), open(keep, "w"))
    if os.path.exists(IMAGES + "/" + name + ".txt"):
        os.remove(IMAGES + "/" + name + ".txt")
    dest = IMAGES + "/" + name + ".png"
    cells = SIZES.get(size, SIZES["medium"])
    rows = fit_picture(src, dest, cells)
    logo = {"type": "kitty-direct", "source": dest, "width": cells, "height": rows,
            "position": "left", "padding": {"top": 1, "left": 2, "right": 3}}
    write_preset(name, raw, logo, os.path.basename(src))
    if name == active():
        try:
            write_target(name)
        except ValueError:
            pass


def set_size(name, size):
    raw, data = read_preset(name)
    logo = picture_of(data)
    if not logo or not os.path.exists(logo.get("source", "")):
        return
    from PIL import Image
    w, h = Image.open(logo["source"]).size
    cells = SIZES.get(size, SIZES["medium"])
    logo["width"], logo["height"] = cells, max(1, round(cells * (h / w) / 2.1))
    write_preset(name, raw, logo)
    if name == active():
        try:
            write_target(name)
        except ValueError:
            pass


def image_support():
    """Distributions can build fastfetch without picture logos (Gentoo: USE=-imagemagick);
    then any picture preset only prints an error."""
    with tempfile.NamedTemporaryFile("w", suffix=".jsonc", delete=False) as f:
        f.write('{"logo": {"type": "kitty-direct", "source": "/nonexistent.png"}, "modules": []}')
        tmp = f.name
    try:
        r = subprocess.run(["fastfetch", "-c", tmp, "--pipe", "true"], capture_output=True, text=True, timeout=6,
                           stdin=subprocess.DEVNULL)
        return "without image logo support" not in (r.stdout + r.stderr)
    except (OSError, subprocess.TimeoutExpired):
        return False
    finally:
        os.unlink(tmp)


def ascii_of(data):
    """the preset's own ASCII art (a file Monolith keeps beside the pictures), or None"""
    logo = data.get("logo")
    if isinstance(logo, dict) and logo.get("type") in ("file", "file-raw") and str(logo.get("source", "")).startswith(IMAGES + "/"):
        return logo
    return None


def read_art(src):
    """SRC's text, if it can be ASCII art (not too big, not empty, not a binary file)"""
    raw_text = open(src, "rb").read()
    if len(raw_text) > 256 * 1024:
        raise ValueError("that file is too big for ASCII art")
    try:
        text = raw_text.decode("utf-8")
    except UnicodeDecodeError:
        text = raw_text.decode("latin-1")
    if not text.strip():
        raise ValueError("that file is empty")
    if "\x00" in text:
        raise ValueError("that isn't a text file")
    return text.replace("\r\n", "\n")


# ── the ASCII arts kept: every file picked stays in the list until it's deleted ──
ARTS = DIR + "/ascii"


def art_title(text):
    """a title fit for a file name: one line, no slashes or leading dots"""
    t = one_line(text).replace("/", "-").replace("\\", "-").lstrip(".").strip()
    return t[:60] or "ASCII art"


def keep_art(src):
    """SRC's text kept in the list under its file's name (another text of that name: "NAME 2");
    the same text kept already: that one. Returns its title"""
    text = read_art(src)
    os.makedirs(ARTS, exist_ok=True)
    for t in arts():
        try:
            if open(ARTS + "/" + t + ".txt", encoding="utf-8").read() == text:
                return t
        except (OSError, UnicodeDecodeError):
            pass
    base = art_title(os.path.splitext(os.path.basename(src))[0])
    title, i = base, 2
    while os.path.exists(ARTS + "/" + title + ".txt"):
        title, i = "%s %d" % (base, i), i + 1
    part = ARTS + "/" + title + ".txt.part"
    with open(part, "w", encoding="utf-8") as f:
        f.write(text)
    os.replace(part, ARTS + "/" + title + ".txt")
    return title


def arts():
    """the kept arts' titles, the first kept first"""
    try:
        files = [f for f in os.listdir(ARTS) if f.endswith(".txt") and not f.startswith(".")]
    except OSError:
        return []
    files.sort(key=lambda f: (os.path.getmtime(ARTS + "/" + f), f))
    return [f[:-4] for f in files]


def art_path(title):
    """a kept art's file, or ValueError for a title that isn't one"""
    if not title or "/" in title or title.startswith(".") or not os.path.isfile(ARTS + "/" + title + ".txt"):
        raise ValueError("there's no ASCII art called “%s” any more" % title)
    return ARTS + "/" + title + ".txt"


def arts_list():
    """each kept art: its title, its first lines (no colour codes) and the presets showing it"""
    shown = {}
    for n in presets():
        try:
            if ascii_of(read_preset(n)[1]) and not distros_of(read_preset(n)[0]):
                shown[n] = open(IMAGES + "/" + n + ".txt", encoding="utf-8").read()
        except (OSError, ValueError, UnicodeDecodeError):
            pass
    out = []
    for t in arts():
        try:
            text = open(ARTS + "/" + t + ".txt", encoding="utf-8").read()
        except (OSError, UnicodeDecodeError):
            continue
        lines = [re.sub(r"\$[1-9]", "", ANSI.sub("", l)).rstrip() for l in text.split("\n")]
        while lines and not lines[0].strip():
            lines.pop(0)
        while lines and not lines[-1].strip():
            lines.pop()
        out.append({"title": t, "lines": lines[:14], "uses": [n for n, v in shown.items() if v == text]})
    return out


def set_ascii(name, src, note=None):
    """SRC's text as NAME's logo: copied beside the pictures (the original can move or go), its
    old logo kept for Back to text. Colour escapes in it: shown as they are (file-raw).
    NOTE: what its "// Picture:" line says (the file's name when not given)"""
    text = read_art(src)
    raw, data = read_preset(name)
    keep = IMAGES + "/" + name + ".logo.json"
    if not picture_of(data) and not ascii_of(data) and not os.path.exists(keep):
        os.makedirs(IMAGES, exist_ok=True)
        json.dump(data.get("logo", {}), open(keep, "w"))
    # (a picture it had before: its file goes, the text logo kept from before it stays)
    if os.path.exists(IMAGES + "/" + name + ".png"):
        os.remove(IMAGES + "/" + name + ".png")
    os.makedirs(IMAGES, exist_ok=True)
    dest = IMAGES + "/" + name + ".txt"
    tmp = dest + ".part"
    with open(tmp, "w", encoding="utf-8") as f:
        f.write(text)
    os.replace(tmp, dest)
    raw_colours = "\x1b[" in text
    logo = {"type": "file-raw" if raw_colours else "file", "source": dest,
            "padding": {"top": 1, "left": 2, "right": 3}}
    write_preset(name, raw, logo, note or os.path.basename(src))
    if name == active():
        try:
            write_target(name)
        except ValueError:
            pass


# the Pokes preset's Pokémon as the previews last drew it (`monolith pokes` keeps it there)
POKES_KEEP = STATE_DIR + "/pokes-preview.ansi"


def command_logo(data):
    """the preset's logo is what a command prints (Pokes): it can be any size from one look to the next"""
    logo = data.get("logo")
    return isinstance(logo, dict) and logo.get("type") in ("command", "command-raw")


def pokes_logo(data):
    """the preset's logo is `monolith pokes` (a Pokémon)"""
    return command_logo(data) and (data["logo"].get("source") or "").split() == ["monolith", "pokes"]


def sprite(out):
    """a picture written in half blocks and colours (krabby, pokeget, pokemon-colorscripts) as its
    pixels: {"w", "h", "px": base64 of RGBA}. None: it isn't one (the distro's logo, words)"""
    rows, fg, bg = [], None, None
    for line in out.replace("\r", "").split("\n"):
        up, low, i = [], [], 0
        while i < len(line):
            m = re.match(r"\x1b\[([0-9;]*)([A-Za-z])", line[i:])
            if m:
                args = [int(x or 0) for x in m.group(1).split(";")]
                k = 0
                while m.group(2) == "m" and k < len(args):
                    a = args[k]
                    if a == 0:
                        fg = bg = None
                    elif a in (39, 49):
                        fg, bg = (None if a == 39 else fg), (None if a == 49 else bg)
                    elif a in (38, 48) and k + 1 < len(args):
                        col = None
                        if args[k + 1] == 2 and k + 4 < len(args):
                            col, k = tuple(x & 255 for x in args[k + 2:k + 5]), k + 4
                        elif args[k + 1] == 5 and k + 2 < len(args):
                            h = xterm256(args[k + 2])
                            col, k = tuple(int(h[j:j + 2], 16) for j in (1, 3, 5)), k + 2
                        if a == 38:
                            fg = col
                        else:
                            bg = col
                    elif 30 <= a <= 37 or 90 <= a <= 97:
                        h = PALETTE16[a - 30 if a < 40 else a - 82]
                        fg = tuple(int(h[j:j + 2], 16) for j in (1, 3, 5))
                    k += 1
                i += m.end()
                continue
            ch = line[i]
            i += 1
            if ch not in " ▀▄█":
                return None
            up.append(fg if ch in "▀█" else bg)
            low.append(fg if ch in "▄█" else bg)
        rows += [up, low]
    lit = [(x, y) for y, r in enumerate(rows) for x, c in enumerate(r) if c]
    if not lit:
        return None
    x0, x1 = min(p[0] for p in lit), max(p[0] for p in lit) + 1
    y0, y1 = min(p[1] for p in lit), max(p[1] for p in lit) + 1
    if x1 - x0 > 200 or y1 - y0 > 200:
        return None
    px = bytearray()
    for r in rows[y0:y1]:
        for x in range(x0, x1):
            c = r[x] if x < len(r) else None
            px += bytes(c) + b"\xff" if c else b"\0\0\0\0"
    return {"w": x1 - x0, "h": y1 - y0, "px": base64.b64encode(bytes(px)).decode()}


def sprites(many=12):
    """the Pokémon the preset's card goes through: your favourite alone, else random ones"""
    def one(_):
        try:
            out = subprocess.run(["monolith", "pokes"], capture_output=True, text=True, timeout=5, stdin=subprocess.DEVNULL,
                                 env=dict(os.environ, MONOLITH_POKES_PLAIN="1")).stdout
            return sprite(out)
        except (OSError, ValueError, subprocess.SubprocessError):
            return None
    first = one(0)
    if not first:
        return []
    try:
        fav = json.load(open(NEXT_JSON)).get("fastfetch", {}).get("pokes")
    except (OSError, ValueError, AttributeError):
        fav = None
    if fav:
        return [first]
    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        return [first] + [s for s in pool.map(one, range(many - 1)) if s]


# ── several systems' logos side by side ──
DISTROS_NOTE = "logos of "
ANSI = re.compile(r"\x1b\[[0-9;?]*[A-Za-z]")


def builtin_logos():
    """every name this fastfetch has a logo for (each logo answers to a few), lower case"""
    try:
        out = subprocess.run(["fastfetch", "--list-logos"], capture_output=True, text=True, timeout=10).stdout
    except (OSError, subprocess.SubprocessError):
        return []
    names = []
    for line in out.splitlines():
        names += [n.lower() for n in re.findall(r'"([^"]+)"', line)]
    return names


def logo_lines(logo):
    """fastfetch's own logo of that name as it prints it, in its colours: its lines, no blank
    ones at the top or the bottom"""
    out = subprocess.run(["fastfetch", "-c", "none", "--logo-type", "builtin", "-l", logo, "-s", "Break", "--pipe", "false"],
                         capture_output=True, text=True, timeout=10).stdout
    # (colours stay; anything that moves the cursor goes)
    out = ANSI.sub(lambda m: m.group(0) if m.group(0).endswith("m") else "", out).replace("\r", "")
    lines = [l.rstrip() for l in out.split("\n")]
    blank = lambda l: not ANSI.sub("", l).strip()
    while lines and blank(lines[0]):
        lines.pop(0)
    while lines and blank(lines[-1]):
        lines.pop()
    return lines


def shown_width(line):
    return sum(cell_width(c) for c in ANSI.sub("", line))


def distros_of(raw):
    """the systems whose logos NAME shows side by side (its "// Picture:" line says), or []"""
    for l in raw.splitlines():
        if l.startswith("// Picture: " + DISTROS_NOTE):
            return l[len("// Picture: " + DISTROS_NOTE):].split()
        if not l.lstrip().startswith("//"):
            break
    return []


def set_distros(name, logos):
    """those systems' logos side by side as NAME's logo, in that order, each in its own colours,
    the shorter ones in the middle of the tallest's height"""
    have = builtin_logos()
    logos = [l.lower() for l in logos][:6]
    bad = [l for l in logos if l not in have]
    if bad:
        raise ValueError("this fastfetch has no logo for " + ", ".join(bad))
    if not logos:
        back_to_text(name)
        return
    blocks = [logo_lines(l) for l in logos]
    if any(not b for b in blocks):
        raise ValueError("fastfetch printed no logo")
    tall = max(len(b) for b in blocks)
    rows = [""] * tall
    for k, b in enumerate(blocks):
        wide = max(shown_width(l) for l in b)
        top = (tall - len(b)) // 2
        for i in range(tall):
            line = b[i - top] if top <= i < top + len(b) else ""
            # (its colours end with it: the room to the next one stays plain)
            rows[i] += line + "\x1b[m" + " " * (wide - shown_width(line)) + ("   " if k < len(blocks) - 1 else "")
    fd, tmp = tempfile.mkstemp(suffix=".txt")
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            f.write("\n".join(r.rstrip() for r in rows) + "\n")
        set_ascii(name, tmp, DISTROS_NOTE + " ".join(logos))
    finally:
        os.remove(tmp)


def back_to_text(name):
    raw, data = read_preset(name)
    keep = IMAGES + "/" + name + ".logo.json"
    try:
        logo = json.load(open(keep))
    except (OSError, ValueError):
        logo = None
    # (the preset saved first, the picture and the kept logo taken away only once it is: they went
    # first, and a preset that couldn't be written pointed at a picture that was gone (#595))
    write_preset(name, raw, logo or None, "")
    for f in (keep, IMAGES + "/" + name + ".png", IMAGES + "/" + name + ".txt"):
        if os.path.exists(f):
            os.remove(f)
    if name == active():
        try:
            write_target(name)
        except ValueError:
            pass


def no_pretty_name(body):
    """Systems without an os-release (OpenBSD): fastfetch has no pretty name for them, and the distro
    line came out empty. Its plain name there instead ("OpenBSD"; the kernel line has the version)"""
    if any(os.path.exists(p) for p in ("/etc/os-release", "/usr/lib/os-release", "/var/run/os-release")):
        return body
    # (each os module: from its "type" to the next module's)
    return re.sub(r'"type"\s*:\s*"os".*?(?="type"\s*:|\Z)', lambda m: m.group(0).replace("{pretty-name", "{name"), body, flags=re.S)


def write_target(name):
    """The preset put in use. Read first: one that isn't whole (a brace missing while it's being
    edited) raises ValueError and the one in use stays as it was (#593: it was written over the
    working config first and only read after). Written beside it, then put in its place"""
    os.makedirs(os.path.dirname(TARGET), exist_ok=True)
    body = no_pretty_name(coloured(open(path(name)).read()))
    data = json.loads(strip_jsonc(body))
    if not isinstance(data, dict):
        raise ValueError("not a fastfetch config")
    # (a config of your own there: kept beside it, for the first preset picked over it; `monolith remove`
    # puts it back. A link: the file it stands for is written, the link stays)
    real = os.path.realpath(TARGET)
    if os.path.isfile(real) and os.path.getsize(real) and not active():
        kept = TARGET + ".pre-monolith"
        if os.path.exists(kept) and open(kept, "rb").read() != open(real, "rb").read():
            kept += "." + time.strftime("%Y%m%d%H%M%S")
        shutil.copy2(real, kept)
    part = real + ".part"
    with open(part, "w") as f:
        f.write(HEADER % (name, path(name)) + body)
    os.replace(part, real)
    write_fits(body)


# Narrower terminals (a 1080p screen, a split window): the preset again with its logo above the
# info instead of beside it, then with fastfetch's small distro logo (beside, then above), next to
# config.jsonc, and how wide each comes out; `monolith fastfetch` runs the first that fits, so
# there's always a logo (the full one wrapped every line where it didn't fit).
FITS = ["top", "small", "smalltop"]
FIT_WIDTHS = CONF + "/fastfetch/monolith-widths.json"


def fit_path(key):
    return CONF + "/fastfetch/monolith-" + key + ".jsonc"


ANSI = re.compile(r"\x1b(?:\[[0-9;?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[@-Z\\-_])")


def measure(cfg):
    """How many columns fastfetch's output takes with this config (its text, no colours)."""
    try:
        out = subprocess.run(["fastfetch", "-c", cfg, "--pipe", "true"], capture_output=True, text=True, timeout=20).stdout
    except (OSError, subprocess.SubprocessError):
        return 0
    # (fastfetch before 2.72 leaves the colour codes in its keys in, --pipe or not (OpenBSD's 2.69):
    # they counted as text, every layout came out far too wide, and the narrowest was always picked)
    return max((len(ANSI.sub("", plain(l)).rstrip()) for l in out.splitlines()), default=0)


def write_fits(body):
    try:
        data = json.loads(strip_jsonc(body))
    except ValueError:
        return
    old = data.get("logo") if isinstance(data.get("logo"), dict) else ({"source": data["logo"]} if isinstance(data.get("logo"), str) else {})
    pic = picture_of(data)
    # (a picture isn't drawn in --pipe: its cells are added to the text's width by hand)
    pic_w = int(pic.get("width") or 0) if pic else 0
    widths = {}
    # the text alone, for pictures
    bare = dict(data); bare["logo"] = {"type": "none"}
    open(fit_path("bare"), "w").write(json.dumps(bare))
    text_w = measure(fit_path("bare"))
    os.remove(fit_path("bare"))
    for key in FITS:
        d = dict(data)
        if key.startswith("small"):
            # the distro's small built-in logo, in the preset's logo colours (a picture: half its size)
            if pic:
                lg = dict(pic); lg["width"] = max(8, pic_w // 2) if pic_w else 16
                lg.pop("height", None)
            else:
                lg = {"type": "small"}; lg.update({k: v for k, v in old.items() if k in ("color",)})
        else:
            lg = dict(old) if old else {}
        if key.endswith("top"):
            lg["position"] = "top"
        d["logo"] = lg
        open(fit_path(key), "w").write("// Monolith: the preset in use, for a narrower terminal (" + key + "). Rewritten with it.\n"
                                       + json.dumps(d, indent=2) + "\n")
        if pic:
            lw = d["logo"].get("width") or pic_w
            widths[key] = max(text_w, int(lw)) if key.endswith("top") else text_w + int(lw) + 3
        else:
            widths[key] = measure(fit_path(key))
    widths["full"] = text_w + pic_w + 3 if pic else measure(TARGET)
    json.dump(widths, open(FIT_WIDTHS, "w"))
    # (the logo-less files of the version before go)
    for gone in ("plain",):
        if os.path.exists(fit_path(gone)):
            os.remove(fit_path(gone))


# ── preview: run fastfetch and replay its output on a small character grid ──
PALETTE16 = ["#1e1e1e", "#e06c75", "#98c379", "#e5c07b", "#61afef", "#c678dd", "#56b6c2", "#dcdfe4",
             "#5c6370", "#ef8891", "#b5e890", "#f0d197", "#86c5ff", "#dd9bf0", "#7ad3de", "#ffffff"]


def xterm256(n):
    if n < 16:
        return PALETTE16[n]
    if n < 232:
        n -= 16
        lv = [0, 95, 135, 175, 215, 255]
        return "#%02x%02x%02x" % (lv[n // 36], lv[n // 6 % 6], lv[n % 6])
    g = 8 + (n - 232) * 10
    return "#%02x%02x%02x" % (g, g, g)


def cell_width(ch):
    """how many terminal cells a character takes: 0 for an accent that sits on the one before, 2 for a wide one"""
    if unicodedata.combining(ch) or ch in "\u200d\ufe0e\ufe0f":
        return 0
    return 2 if unicodedata.east_asian_width(ch) in ("W", "F") else 1


def to_html(out):
    rows, r, c = [[]], 0, 0
    style = {"fg": None, "bold": False}

    def put(ch):
        nonlocal c
        while len(rows) <= r:
            rows.append([])
        row = rows[r]
        # a terminal's cells: an accent goes with the letter before it, a wide letter takes two
        # (one column each, they pushed what followed out of line, #605)
        w = cell_width(ch)
        if w == 0:
            if 0 < c <= len(row):
                prev = row[c - 1]
                row[c - 1] = (prev[0] + ch, prev[1], prev[2])
            return
        while len(row) < c:
            row.append((" ", None, False))
        cell = (ch, style["fg"], style["bold"])
        if c < len(row):
            row[c] = cell
        else:
            row.append(cell)
        c += 1
        if w == 2:
            filler = ("", style["fg"], style["bold"])
            if c < len(row):
                row[c] = filler
            else:
                row.append(filler)
            c += 1

    i = 0
    while i < len(out):
        ch = out[i]
        if ch == "\x1b" and i + 1 < len(out) and out[i + 1] == "[":
            m = re.match(r"\x1b\[([0-9;?]*)([A-Za-z])", out[i:])
            if not m:
                i += 1
                continue
            args = [int(x) if x.isdigit() else 0 for x in m.group(1).replace("?", "").split(";")] if m.group(1) else []
            cmd, n = m.group(2), (args[0] if args and args[0] else 1)
            if cmd == "m":
                k = 0
                args = args or [0]
                while k < len(args):
                    a = args[k]
                    if a == 0:
                        style = {"fg": None, "bold": False}
                    elif a == 1:
                        style["bold"] = True
                    elif a == 22:
                        style["bold"] = False
                    elif 30 <= a <= 37:
                        style["fg"] = PALETTE16[a - 30]
                    elif 90 <= a <= 97:
                        style["fg"] = PALETTE16[a - 90 + 8]
                    elif a == 39:
                        style["fg"] = None
                    elif a == 38 and k + 1 < len(args):
                        if args[k + 1] == 2 and k + 4 < len(args):
                            style["fg"] = "#%02x%02x%02x" % tuple(args[k + 2:k + 5])
                            k += 4
                        elif args[k + 1] == 5 and k + 2 < len(args):
                            style["fg"] = xterm256(args[k + 2])
                            k += 2
                    k += 1
            elif cmd == "A":
                r = max(0, r - n)
            elif cmd == "B":
                r += n
            elif cmd == "C":
                c += n
            elif cmd == "D":
                c = max(0, c - n)
            elif cmd == "G":
                c = n - 1
            elif cmd == "H":
                r, c = (args[0] - 1 if args else 0), (args[1] - 1 if len(args) > 1 else 0)
            i += len(m.group(0))
            continue
        if ch == "\x1b":           # other escapes (images, titles): skip to their end
            j = out.find("\x1b\\", i)
            k = out.find("\x07", i)
            ends = [x for x in (j + 2 if j >= 0 else -1, k + 1 if k >= 0 else -1) if x > 0]
            i = min(ends) if ends else i + 2
            continue
        if ch == "\n":
            r += 1
            c = 0
        elif ch == "\r":
            c = 0
        elif ch == "\t":
            c = (c // 8 + 1) * 8
        elif ch >= " ":
            put(ch)
        i += 1

    lines = []
    for row in rows[:40]:
        parts, cur, buf = [], None, ""
        # (wide enough for six systems' logos side by side: Settings writes those smaller. At 110
        # the fourth logo never reached it)
        for ch, fg, bold in row[:360]:
            key = (fg, bold)
            if key != cur:
                if buf:
                    parts.append(span(cur, buf))
                cur, buf = key, ""
            buf += ch
        if buf:
            parts.append(span(cur, buf))
        lines.append("".join(parts))
    while lines and not lines[-1].strip():
        lines.pop()
    return "<pre style=\"font-family: '%s'\">" % terminal_font() + "\n".join(lines) + "</pre>"


def span(key, text):
    fg, bold = key if key else (None, False)
    t = html.escape(text)
    if bold:
        t = "<b>" + t + "</b>"
    return '<span style="color:%s">%s</span>' % (fg, t) if fg else t


def terminal_font():
    """kitty's font, so a preview looks like the terminal it greets (fixed width lines up)."""
    try:
        for line in open(CONF + "/kitty/kitty.conf", encoding="utf-8"):
            m = re.match(r"\s*font_family\s+(.+)", line)
            if m:
                return m.group(1).strip()
    except OSError:
        pass
    return "monospace"


def terminal_name():
    """Your terminal (Settings → Launcher's terminal, else Monolith's), for the preview's
    "Terminal" line: run from the shell, fastfetch would see the shell there instead."""
    for path, keys in ((NEXT_JSON, ("search", "terminal")), (HOME + "/.config/monolith/settings.json", ("launcher", "terminalCommand"))):
        try:
            d = json.load(open(path))
            v = d.get(keys[0], {}).get(keys[1], "")
            if v:
                return os.path.basename(v.split()[0])
        except (OSError, ValueError, AttributeError):
            pass
    return "kitty"


def preview(name, bare=False):
    """what a terminal shows with it, as HTML; `bare`: without its logo"""
    text = coloured(open(path(name)).read())
    try:
        data = json.loads(strip_jsonc(text))
        if bare or picture_of(data):
            # outside a terminal fastfetch draws no picture (and then nothing else either):
            # the preview runs without it, and Settings puts the picture next to the text
            data["logo"] = {"type": "none"}
            text = json.dumps(data)
    except ValueError:
        pass
    with tempfile.NamedTemporaryFile("w", suffix=".jsonc", delete=False) as f:
        f.write(text)
        tmp = f.name
    try:
        # not a terminal: no input, and no hint of a terminal it could query (kitty answers
        # image queries; asked without one, fastfetch waits)
        env = {k: v for k, v in os.environ.items() if not k.startswith(("KITTY", "TERM", "WEZTERM", "GHOSTTY", "KONSOLE", "VTE"))}
        env.update(TERM="xterm-256color", COLORTERM="truecolor", COLUMNS="110", LINES="40")
        # through your login shell, so the "Shell" line names it
        shell = "/bin/sh"
        try:
            import pwd
            shell = pwd.getpwuid(os.getuid()).pw_shell or shell
        except (ImportError, KeyError):
            pass
        env["FF_PREVIEW_CONF"] = tmp
        # (a preset that draws something random, Pokes: the same one at each look, until Reload)
        env["MONOLITH_POKES_KEEP"] = POKES_KEEP
        out = subprocess.run([shell, "-c", 'fastfetch -c "$FF_PREVIEW_CONF" --pipe false'], capture_output=True, text=True, timeout=6,
                             stdin=subprocess.DEVNULL, env=env).stdout
        # (colour codes sit right against the name, so no word boundary before it)
        out = re.sub(r"(quickshell|python3(?:\.\d+)?)(?=[\s\x1b]|$)", terminal_name(), out)
        return to_html(out)
    except (OSError, subprocess.TimeoutExpired):
        return ""
    finally:
        os.unlink(tmp)


def fresh_name(base):
    names = presets()
    if base not in names:
        return base
    i = 2
    while "%s %d" % (base, i) in names:
        i += 1
    return "%s %d" % (base, i)


def main():
    a = sys.argv[1:]
    if not a:
        sys.exit(__doc__)
    if a[0] == "list":
        seed()
        # (Reload pressed: a new random one)
        if os.environ.get("MONOLITH_FF_FRESH") == "1":
            for f in (POKES_KEEP, POKES_KEEP + ".key"):
                if os.path.exists(f):
                    os.remove(f)
        cur = active()
        items = []
        for n in presets():
            pic = {}
            try:
                logo = picture_of(read_preset(n)[1])
                if logo:
                    size = next((k for k, v in SIZES.items() if v == logo.get("width")), "")
                    pic = {"image": logo.get("source", ""), "cols": logo.get("width", 0), "rows": logo.get("height", 0),
                           "size": size, "padTop": (logo.get("padding") or {}).get("top", 0),
                           "padLeft": (logo.get("padding") or {}).get("left", 0)}
                elif ascii_of(read_preset(n)[1]):
                    pic = {"ascii": True, "distros": distros_of(read_preset(n)[0])}
                elif command_logo(read_preset(n)[1]):
                    pic = {"command": True}
                    # (its Pokémon beside the words, not in them: drawn as text, their half blocks
                    # lost the colour behind them and came out in stripes)
                    if pokes_logo(read_preset(n)[1]):
                        pic["sprites"] = sprites()
            except (OSError, ValueError):
                pass
            # one preset that can't be read or shown keeps its card (empty preview), and the
            # rest still come: one failure ended the list, and Settings said "No presets yet" (#600)
            try:
                html = preview(n, bare=bool(pic.get("sprites")))
            except Exception:  # noqa: BLE001 (anything one preset does wrong)
                html = ""
            # its own file, as this script finds it (XDG_CONFIG_HOME): what Edit opens (#598)
            items.append({"name": n, "active": n == cur, "html": html, "path": path(n), **pic})
        print(json.dumps(items))
    elif a[0] == "apply":
        try:
            write_target(a[1])
        except ValueError as e:
            sys.exit("“%s” can't be read (%s): the preset in use is kept" % (a[1], e))
    elif a[0] == "intact":
        # (asked by `monolith remove`: one you changed by hand isn't written over)
        try:
            cur = active()
            same = bool(cur) and open(TARGET).read() == HEADER % (cur, path(cur)) + no_pretty_name(coloured(open(path(cur)).read()))
        except (OSError, ValueError):
            same = False
        print("yes" if same else "no")
    elif a[0] == "render":
        cur = active()
        if cur and os.path.exists(path(cur)):
            try:
                write_target(cur)
            except ValueError:
                pass
    elif a[0] == "new":
        name = fresh_name("New preset")
        out = subprocess.run(["fastfetch", "--gen-config", path(name)], capture_output=True)
        if not os.path.exists(path(name)):
            open(path(name), "w").write('{\n  "modules": ["title", "separator", "os", "kernel", "uptime", "packages", "shell", "wm", "cpu", "gpu", "memory", "colors"]\n}\n')
        print(name)
    elif a[0] == "duplicate":
        name = fresh_name(a[1] + " copy")
        shutil.copy(path(a[1]), path(name))
        # (its picture and kept text logo copied too, and the copy pointed at its own picture: it
        # used the original's, gone with it when that was deleted (#594))
        for ext in (".png", ".txt", ".logo.json"):
            if os.path.exists(IMAGES + "/" + a[1] + ext):
                shutil.copy(IMAGES + "/" + a[1] + ext, IMAGES + "/" + name + ext)
        try:
            raw, data = read_preset(name)
            logo = picture_of(data) or ascii_of(data)
            for ext in (".png", ".txt"):
                if logo and logo.get("source") == IMAGES + "/" + a[1] + ext:
                    logo["source"] = IMAGES + "/" + name + ext
                    write_preset(name, raw, logo)
        except (OSError, ValueError):
            pass
        print(name)
    elif a[0] == "delete":
        if a[1] != active() and os.path.exists(path(a[1])):
            os.remove(path(a[1]))
            for f in (IMAGES + "/" + a[1] + ".png", IMAGES + "/" + a[1] + ".txt", IMAGES + "/" + a[1] + ".logo.json"):
                if os.path.exists(f):
                    os.remove(f)
    elif a[0] == "picture":
        set_picture(a[1], a[2], a[3] if len(a) > 3 else "medium")
    elif a[0] == "picsize":
        set_size(a[1], a[2])
    elif a[0] == "ascii":
        try:
            title = keep_art(a[2])
            set_ascii(a[1], art_path(title), title)
        except (OSError, ValueError) as e:
            sys.exit("Couldn't use that file: %s" % e)
    elif a[0] == "asciis":
        print(json.dumps(arts_list()))
    elif a[0] == "ascii-use":
        try:
            set_ascii(a[1], art_path(a[2]), a[2])
        except (OSError, ValueError) as e:
            sys.exit("Couldn't use that ASCII art: %s" % e)
    elif a[0] == "ascii-forget":
        try:
            os.remove(art_path(a[1]))
        except (OSError, ValueError):
            pass
    elif a[0] == "distros":
        try:
            set_distros(a[1], a[2:])
        except (OSError, ValueError, subprocess.SubprocessError) as e:
            sys.exit("Couldn't make that logo: %s" % e)
    elif a[0] == "logos":
        print(json.dumps(builtin_logos()))
    elif a[0] == "text":
        back_to_text(a[1])
    elif a[0] == "missing":
        print(json.dumps(bundled_gone()))
    elif a[0] == "restore":
        restore()
    elif a[0] == "seed":
        seed()
    elif a[0] == "support":
        print("yes" if image_support() else "no")


if __name__ == "__main__":
    main()
