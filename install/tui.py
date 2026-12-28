#!/usr/bin/env python3
"""Monolith installer: the full-screen display.

The installer itself is the shell scripts beside this file. This program only draws and reads
keys for them: install.sh starts it, sends it one request a line through a named pipe (a page to
show, a step that started, ...) and reads the answer (what was picked) from another. It owns the
terminal meanwhile: the other screen, colours, the animations.

    tui.py --req PIPE --rep PIPE --i18n DIR [--shell-i18n DIR] [--ppid PID]

A request is fields joined by \\x1f; a page's rows are fields joined by \\x1d; a text with values
in it is its English template and the values joined by \\x1e ("{} isn't installed\\x1eniri"), so
it can be shown in the language picked. Nothing here changes the system; the one program it runs
is `sudo -S -v`, to check the password typed on its password page.

Python's own library only: it runs before anything is installed.
"""
import argparse
import fcntl
import json
import math
import os
import random
import select
import signal
import socket
import struct
import subprocess
import sys
import termios
import time
import unicodedata

F, R, A, L = "\x1f", "\x1d", "\x1e", "\x1c"
ASK = "monolith-asks:"   # what sudo is told to ask with, so a second asking is seen

LANGS = [("en", "English", "English"), ("el", "Ελληνικά", "Greek"), ("tr", "Türkçe", "Turkish"),
         ("es", "Español", "Spanish"), ("cs", "Čeština", "Czech"), ("it", "Italiano", "Italian"),
         ("fr", "Français", "French"), ("de", "Deutsch", "German"), ("pt", "Português", "Portuguese"),
         ("pl", "Polski", "Polish"), ("nl", "Nederlands", "Dutch"), ("ro", "Română", "Romanian"),
         ("uk", "Українська", "Ukrainian"), ("ru", "Русский", "Russian"),
         ("ja", "日本語", "Japanese"), ("ko", "한국어", "Korean"),
         ("zh-CN", "简体中文", "Chinese")]

# the colours: neutral greys and one flat accent (the website's soft green); no gradients, no
# glow. (PINK and VIOLET are the accent's names from before, kept so the drawing code reads the same)
BG_TOP, BG_BOT = 0x111214, 0x111214
PANEL, PANEL_HI = 0x17181B, 0x23252A
BORDER, BORDER_HI = 0x2E3036, 0x6B7080
TEXT, MUTED, DIM = 0xECECEC, 0xA3A6AD, 0x60646C
ACCENT = 0xF2F2F2   # white: the installer's one colour (titles, the current step, buttons, picks)
PINK, VIOLET, CYAN = ACCENT, ACCENT, 0xCDD2DA
GREEN, YELLOW, RED = 0x9FD49A, 0xE6CF7E, 0xF08A8A
INK = 0x121314
# (a page's cards: the picked one, and the one the arrows are on)
WHITE, ON_GREY = 0xFFFFFF, 0x9EA2AA
GRAD = (ACCENT, ACCENT)
# (the focused row's and buttons' fills, the cards' fills)
SEL_BG, BTN_BG, CARD_ON, CARD_OFF = 0x2A2D33, 0x202227, 0x262930, 0x1A1B1F


def mix(a, b, t):
    t = 0.0 if t < 0 else 1.0 if t > 1 else t
    ar, ag, ab = a >> 16, (a >> 8) & 255, a & 255
    br, bg, bb = b >> 16, (b >> 8) & 255, b & 255
    return (int(ar + (br - ar) * t) << 16) | (int(ag + (bg - ag) * t) << 8) | int(ab + (bb - ab) * t)


def grad(stops, t):
    """flat: the first colour (the installer has no colour fades any more)"""
    return stops[0]


def ease(t):
    t = 0.0 if t < 0 else 1.0 if t > 1 else t
    return 1 - (1 - t) ** 3


_W = {}


def cw(ch):
    """how many columns a character takes"""
    w = _W.get(ch)
    if w is None:
        o = ord(ch)
        if o < 32 or 0x7F <= o < 0xA0 or unicodedata.combining(ch) or unicodedata.category(ch) in ("Mn", "Me", "Cf"):
            w = 0
        elif unicodedata.east_asian_width(ch) in ("W", "F"):
            w = 2
        else:
            w = 1
        _W[ch] = w
    return w


def width(text):
    return sum(cw(c) for c in text)


def clip(text, w):
    """the text cut to w columns, an ellipsis where it was cut"""
    if width(text) <= w:
        return text
    out, n = "", 0
    for c in text:
        k = cw(c)
        if n + k > w - 1:
            break
        out += c
        n += k
    return out + "…"


NO_START = set("。、，．！？：；）」』】〉》…,.!?:;)]}%")   # never the first thing on a line


def wrap(text, w):
    """the text in lines of at most w columns. Broken at spaces, and between any two wide
    characters (Japanese, Chinese and Korean are written without spaces); a word longer than
    a line is cut"""
    w = max(4, w)
    # atoms: (text, columns, a space before it)
    atoms, cur, n, spaced = [], "", 0, False
    def flush():
        nonlocal cur, n, spaced
        if cur:
            atoms.append((cur, n, spaced))
            cur, n, spaced = "", 0, False
    for ch in text:
        if ch == " ":
            flush()
            spaced = True
            continue
        k = cw(ch)
        if k == 2 and ch not in NO_START:
            flush()
            atoms.append((ch, 2, spaced))
            spaced = False
        elif ch in NO_START and atoms and not cur and not spaced:
            t, tn, ts = atoms[-1]
            atoms[-1] = (t + ch, tn + k, ts)       # (stays with what it closes)
        else:
            cur += ch
            n += k
    flush()
    lines, line, used = [], "", 0
    for t, tn, sp in atoms:
        gap = 1 if sp and line else 0
        if line and used + gap + tn > w:
            lines.append(line)
            line, used, gap = "", 0, 0
        while tn > w:                              # a word longer than a line
            part, k = "", 0
            for c in t:
                if k + cw(c) > w:
                    break
                part += c
                k += cw(c)
            lines.append(part)
            t, tn = t[len(part):], tn - k
        line += (" " if gap else "") + t
        used += gap + tn
    if line or not lines:
        lines.append(line)
    return lines


class I18n:
    """English → the language picked. The installer's own words (install/i18n), then the
    shell's (it has many of the same); what neither has stays English."""

    def __init__(self, dirs, misses=None):
        self.dirs = [d for d in dirs if d]
        self.lang = "en"
        self.maps = []
        self.misses = misses
        self.missed = set()

    def set(self, lang):
        self.lang = lang if any(lang == l[0] for l in LANGS) else "en"
        self.maps = []
        if self.lang == "en":
            return
        for d in self.dirs:
            try:
                with open(os.path.join(d, self.lang + ".json"), encoding="utf-8") as f:
                    m = json.load(f)
                if isinstance(m, dict):
                    self.maps.append(m)
            except (OSError, ValueError):
                pass

    def tr(self, text):
        if not text:
            return ""
        tmpl, *args = text.split(A)
        out = tmpl
        if self.lang != "en":
            for m in self.maps:
                v = m.get(tmpl)
                if isinstance(v, str) and v:
                    out = v
                    break
            else:
                if self.misses and tmpl not in self.missed and any(c.isalpha() for c in tmpl):
                    self.missed.add(tmpl)
                    try:
                        with open(self.misses, "a", encoding="utf-8") as f:
                            f.write(json.dumps(tmpl, ensure_ascii=False) + "\n")
                    except OSError:
                        pass
        for a in args:
            # (a value can be a phrase of its own: "{}" filled with "Monolith's")
            out = out.replace("{}", self.tr(a) if a and not a[:1].isdigit() else a, 1)
        return out


class Term:
    def __init__(self):
        self.fd = os.open("/dev/tty", os.O_RDWR | os.O_NOCTTY)
        self.saved = termios.tcgetattr(self.fd)
        term = os.environ.get("TERM", "")
        ct = os.environ.get("COLORTERM", "")
        # (the Linux console: 16 colours, a small font; plain glyphs there)
        self.safe = term in ("linux", "vt100", "vt220") or term.startswith("xterm-mono")
        self.true = ct in ("truecolor", "24bit") or any(k in term for k in ("kitty", "alacritty", "foot", "wezterm", "ghostty"))
        self.cols, self.rows = 80, 24
        self.resized = True
        self.size()
        self.raw = False
        self.on = False

    def size(self):
        try:
            r, c, _, _ = struct.unpack("HHHH", fcntl.ioctl(self.fd, termios.TIOCGWINSZ, b"\0" * 8))
            if r > 0 and c > 0:
                self.rows, self.cols = r, c
        except OSError:
            pass

    def write(self, data):
        b = data.encode("utf-8", "replace")
        while b:
            try:
                n = os.write(self.fd, b)
                b = b[n:]
            except InterruptedError:
                continue
            except BlockingIOError:
                select.select([], [self.fd], [], 0.2)
            except OSError:
                return

    def enter(self):
        self.on = True
        self.write("\x1b[?1049h\x1b[?25l\x1b[?7l\x1b[2J")
        self.keys(True)

    def keys(self, raw):
        """raw: every key comes here. Not raw: the terminal as it was but silent, for what the
        install itself asks (a password sudo wants halfway)"""
        a = termios.tcgetattr(self.fd)
        if raw:
            a[0] &= ~(termios.BRKINT | termios.ICRNL | termios.INPCK | termios.ISTRIP | termios.IXON)
            a[3] &= ~(termios.ECHO | termios.ICANON | termios.IEXTEN | termios.ISIG)
            a[6][termios.VMIN] = 0
            a[6][termios.VTIME] = 0
        else:
            a = list(self.saved)
            a[3] &= ~termios.ECHO
        try:
            termios.tcsetattr(self.fd, termios.TCSANOW, a)
        except termios.error:
            pass
        self.raw = raw

    def leave(self):
        if not self.on:
            return
        self.on = False
        self.write("\x1b[0m\x1b[2J\x1b[H\x1b[?7h\x1b[?25h\x1b[?1049l")
        try:
            termios.tcsetattr(self.fd, termios.TCSANOW, self.saved)
        except termios.error:
            pass

    def sgr(self, fg, bg, bold):
        if self.true or self.safe:
            s = "\x1b[0;%s38;2;%d;%d;%d;48;2;%d;%d;%dm" % ("1;" if bold else "", fg >> 16, (fg >> 8) & 255, fg & 255, bg >> 16, (bg >> 8) & 255, bg & 255)
        else:
            s = "\x1b[0;%s38;5;%d;48;5;%dm" % ("1;" if bold else "", c256(fg), c256(bg))
        return s


def c256(c):
    r, g, b = c >> 16, (c >> 8) & 255, c & 255
    if abs(r - g) < 10 and abs(g - b) < 10:
        return 16 if r < 8 else 231 if r > 248 else 232 + (r - 8) * 24 // 247
    q = lambda v: 0 if v < 48 else 1 if v < 115 else (v - 35) // 40
    return 16 + 36 * q(r) + 6 * q(g) + q(b)


class Frame:
    """what the screen shows: a cell is (character, ink, paper, bold)"""

    def __init__(self, w, h):
        self.w, self.h = w, h
        self.top, self.end = 0, h     # the lines put and fill may draw on (a scrolled list's own)
        self.rows = []
        for y in range(h):
            bg = mix(BG_TOP, BG_BOT, y / max(1, h - 1))
            self.rows.append([(" ", TEXT, bg, 0)] * w)

    def put(self, x, y, text, fg=TEXT, bg=None, bold=0, maxw=None):
        if y < self.top or y >= self.end:
            return x
        row = self.rows[y]
        lim = self.w if maxw is None else min(self.w, x + maxw)
        for ch in text:
            k = cw(ch)
            if k == 0:
                continue
            if x + k > lim:
                break
            if x >= 0:
                b = row[x][2] if bg is None else bg
                row[x] = (ch, fg, b, bold)
                if k == 2:
                    row[x + 1] = ("", fg, b, bold)
            x += k
        return x

    def grad(self, x, y, text, stops=GRAD, bold=1, bg=None, fade=1.0, maxw=None):
        n = max(1, width(text) - 1)
        i = 0
        lim = self.w if maxw is None else min(self.w, x + maxw)
        for ch in text:
            k = cw(ch)
            if x + k > lim:
                break
            c = grad(stops, i / n)
            if fade < 1 and 0 <= y < self.h and 0 <= x < self.w:
                c = mix(self.rows[y][x][2], c, fade)
            self.put(x, y, ch, c, bg, bold)
            x += k
            i += k
        return x

    def fill(self, x, y, w, h, bg):
        for yy in range(max(self.top, y), min(self.end, y + h)):
            row = self.rows[yy]
            for xx in range(max(0, x), min(self.w, x + w)):
                row[xx] = (" ", TEXT, bg, 0)

    def box(self, x, y, w, h, fg, bg=None, safe=False):
        if w < 2 or h < 2:
            return
        tl, tr, bl, br = ("+", "+", "+", "+") if safe else ("╭", "╮", "╰", "╯")
        hz, vt = ("-", "|") if safe else ("─", "│")
        # (the panel's colour inside the border only: a border line runs through the middle of its
        # cell, so a coloured cell there showed the panel half a cell past the line, and square
        # patches behind the round corners. The border's cells keep what's behind them)
        if bg is not None:
            self.fill(x + 1, y + 1, w - 2, h - 2, bg)
        self.put(x, y, tl + hz * (w - 2) + tr, fg)
        self.put(x, y + h - 1, bl + hz * (w - 2) + br, fg)
        for yy in range(y + 1, y + h - 1):
            self.put(x, yy, vt, fg)
            self.put(x + w - 1, yy, vt, fg)

    def fade(self, x, y, w, h, t):
        """that part of the picture faded towards its paper (1 = as drawn, 0 = gone)"""
        if t >= 1:
            return
        for yy in range(max(0, y), min(self.h, y + h)):
            row = self.rows[yy]
            for xx in range(max(0, x), min(self.w, x + w)):
                ch, fg, bg, b = row[xx]
                base = mix(BG_TOP, BG_BOT, yy / max(1, self.h - 1))
                row[xx] = (ch, mix(base, fg, t), mix(base, bg, t), b)


class Row:
    __slots__ = ("kind", "id", "label", "value", "vkind", "desc", "extra")

    def __init__(self, fields):
        f = fields + [""] * (7 - len(fields))
        self.kind, self.id, self.label, self.value, self.vkind, self.desc, self.extra = f[:7]


class Page:
    def __init__(self, pid, step, title, sub, opts, rows):
        self.id, self.step, self.title, self.sub = pid, step, title, sub
        self.opts = dict(o.split("=", 1) for o in opts.split(";") if "=" in o)
        self.rows = rows
        self.focus = None   # the row it's on (its id)
        self.scroll = 0
        self.born = time.monotonic()


FOCUS = ("item", "card", "btn", "cell")

# the apps' icons in pixels (two to a character, ▀ and ▄). Strata's: its three layers on its dark tile
LOGOS = {
    "strata": ([
        "...kkkkkkkkkkkkkk...",
        ".kkkkkkkkkkkkkkkkkk.",
        "kkkkkkkkaaaakkkkkkkk",
        "kkkkkaaaaaaaaaakkkkk",
        "kkkaaaaaaaaaaaaaakkk",
        "kkkkkaaaaaaaaaakkkkk",
        "kkkbbkkkaaaakkkbbkkk",
        "kkkbbbbkkkkkkbbbbkkk",
        "kkkkkbbbbkkbbbbkkkkk",
        "kkkcckkkbbbbkkkcckkk",
        "kkkcccckkkkkkcccckkk",
        "kkkkkcccckkcccckkkkk",
        "kkkkkkkkcccckkkkkkkk",
        "kkkkkkkkkkkkkkkkkkkk",
        ".kkkkkkkkkkkkkkkkkk.",
        "...kkkkkkkkkkkkkk...",
    ], {"k": 0x1D1B20, "a": 0xD0BCFF, "b": 0xA78BDA, "c": 0x7A62B3}),
    # (Vessel's: its flask on its dark tile, the liquid from cyan to violet, the play mark in it)
    "vessel": ([
        "...kkkkkkkkkkkkkk...",
        ".kkkkkkwwwwwwkkkkkk.",
        "kkkkkkkkwkkwkkkkkkkk",
        "kkkkkkkkwkkwkkkkkkkk",
        "kkkkkkkwkkkkwkkkkkkk",
        "kkkkkwwkkkkkkwwkkkkk",
        "kkkkwkkkkkkkkkkwkkkk",
        "kkkwaaaaabbbbbbbwkkk",
        "kkkwaaaabbbbbbbbwkkk",
        "kkkwaaabpbbbbbccwkkk",
        "kkkwaabbpppbbcccwkkk",
        "kkkkwbbbpbbbcccwkkkk",
        "kkkkkwwbbbbccwwkkkkk",
        "kkkkkkkwwwwwwkkkkkkk",
        ".kkkkkkkkkkkkkkkkkk.",
        "...kkkkkkkkkkkkkk...",
    ], {"k": 0x1A1924, "w": 0xE8E8F2, "a": 0x5EE7DF, "b": 0x7F8CFF, "c": 0xB06CFF, "p": 0xFFFFFF}),
}


class App:
    def __init__(self, args):
        self.args = args
        self.term = Term()
        self.i18n = I18n([args.i18n, args.shell_i18n], os.environ.get("MONOLITH_TUI_MISSES"))
        self.demo = bool(os.environ.get("MONOLITH_TUI_DEMO"))
        self.req = os.open(args.req, os.O_RDONLY | os.O_NONBLOCK)
        self.rep = os.open(args.rep, os.O_WRONLY | os.O_NONBLOCK)
        self.buf = b""
        self.keybuf = b""
        self.prev = None
        self.t0 = time.monotonic()
        self.now = self.t0
        self.info = {}
        self.steps = []          # the rail: (id, label)
        self.page = None
        self.old = None          # the page going away, while the new one comes in
        self.trans = 0.0         # when the change of page began
        self.dir = 1
        self.focus_of = {}
        self.waiting = False     # a page is up and its answer is owed
        self.answered = 0.0
        self.mode = "intro"      # intro, form, pkgs, auth, busy, progress
        self.intro_until = self.t0 + (0.0 if os.environ.get("MONOLITH_NO_ANIM") else 2.6)
        self.anim = not os.environ.get("MONOLITH_NO_ANIM")
        self.busy_text = ""
        self.stars = []
        self.sparks = []
        self.quit = False
        self.next_mode = "busy"
        self.pulse = 0.0
        # packages
        self.pk = None
        # password
        self.au = None
        # (the password, once sudo took it, kept for as long as the install runs and nowhere but
        # here: a sudo of the install that asks again gets it (ask_*), so nothing asks under the
        # panel. Where each call of sudo has its own memory of the password, or none at all,
        # every step asked again, its prompt somewhere on the panel and the keys shared with it)
        self.secret = None
        self.ask = None          # the socket sudo's askpass program asks at
        self.pending = []        # (asker, its sudo) waiting for the password page, or for a trial
        self.asked = {}          # how often each sudo asked (twice: it turned the password down)
        self.trial = None        # (sudo, when): a typed password handed over, not yet known good
        self.ask_bad = 0
        self.no_more = False     # the page was left: later askers get nothing
        self.back = "progress"   # the page to go back to
        self.keys_were = True    # whether the keys were read there
        if getattr(args, "ask", "") and sys.platform.startswith("linux"):
            try:
                if os.path.exists(args.ask):
                    os.unlink(args.ask)
                k = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
                old = os.umask(0o177)
                try:
                    k.bind(args.ask)
                finally:
                    os.umask(old)
                k.listen(8)
                k.setblocking(False)
                self.ask = k
            except OSError as e:
                sys.stderr.write("ask: %s\n" % e)
        # progress
        self.pg = None
        self.toast = ("", 0.0)
        signal.signal(signal.SIGWINCH, self.on_winch)
        for s in (signal.SIGTERM, signal.SIGHUP, signal.SIGINT):
            signal.signal(s, self.on_stop)

    # ---- plumbing ----------------------------------------------------------------------------
    def on_winch(self, *_):
        self.term.resized = True

    def on_stop(self, *_):
        self.quit = True

    def tr(self, text):
        return self.i18n.tr(text)

    def reply(self, text):
        self.waiting = False
        self.answered = self.now
        try:
            os.write(self.rep, (text.replace("\n", " ") + "\n").encode("utf-8"))
        except OSError:
            self.quit = True

    def read_requests(self):
        try:
            while True:
                b = os.read(self.req, 65536)
                if not b:
                    break
                self.buf += b
        except BlockingIOError:
            pass
        except OSError:
            self.quit = True
            return
        while b"\n" in self.buf:
            line, self.buf = self.buf.split(b"\n", 1)
            try:
                self.request(line.decode("utf-8", "replace").split(F))
            except Exception as e:   # (a request it can't make sense of must not take the screen down)
                sys.stderr.write("request: %r\n" % (e,))
                self.reply("error")
            # (the password asked for halfway stays up over whatever page the install went on to)
            if self.au is not None and self.au.get("over") and self.mode != "auth":
                self.back = self.mode
                self.mode = "auth"

    # ---- sudo asking again -------------------------------------------------------------------
    def ask_who(self, conn):
        """The sudo that is asking, or None: the asker must be this user's, started by a sudo
        (root's, by its name and its rights) that the install itself started. Anything else
        that finds the socket gets nothing"""
        try:
            pid, uid, _ = struct.unpack("3i", conn.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, struct.calcsize("3i")))
            if uid != os.getuid():
                return None

            def parent(q):
                with open("/proc/%d/stat" % q) as fh:
                    return int(fh.read().rsplit(")", 1)[1].split()[1])
            sudo = parent(pid)
            name, euid = "", -1
            with open("/proc/%d/status" % sudo) as fh:
                for ln in fh:
                    if ln.startswith("Name:"):
                        name = ln.split(None, 1)[1].strip()
                    elif ln.startswith("Uid:"):
                        euid = int(ln.split()[2])
            if name not in ("sudo", "sudo-rs") or euid != 0:
                return None
            q, top = sudo, self.args.ppid
            for _ in range(64):
                q = parent(q)
                if q == top:
                    return sudo
                if q <= 1:
                    break
        except (OSError, ValueError, IndexError, struct.error):
            pass
        return None

    def ask_give(self, conn, what):
        try:
            conn.setblocking(True)
            conn.settimeout(1.0)
            if what:
                conn.sendall(what.encode("utf-8") + b"\n")
        except OSError:
            pass
        try:
            conn.close()
        except OSError:
            pass

    def ask_accept(self):
        """A sudo of the install wants the password. The one sudo took on the first page is given
        at once. One typed on the page put up halfway can't be tried with a sudo of our own (sudo
        lets one of them ask at a time on a terminal: ours waited for the one waiting for us), so
        the asker itself tries it: asking again means it was turned down. Until that's known
        nobody else is given it, as every wrong try counts towards locking the account"""
        while True:
            try:
                conn, _ = self.ask.accept()
            except (BlockingIOError, InterruptedError):
                return
            except OSError:
                return
            sudo = self.ask_who(conn)
            if sudo is None or self.no_more:
                self.ask_give(conn, "")
                continue
            n = self.asked.get(sudo, 0) + 1
            self.asked[sudo] = n
            if len(self.asked) > 4096:
                self.asked = {sudo: n}
            if self.secret is not None and self.trial is None and n == 1:
                self.ask_give(conn, self.secret)
                continue
            if self.secret is not None and self.trial is not None and self.trial[0] != sudo:
                # (another one while the trial runs: it waits for how that ends)
                self.pending.append((conn, sudo))
                continue
            refused = self.secret is not None
            if refused:
                self.secret = None
                self.trial = None
                self.ask_bad += 1
                self.pending.insert(0, (conn, sudo))
            else:
                self.pending.append((conn, sudo))
            self.ask_page(refused)

    def ask_page(self, refused):
        if self.au is None:
            self.back = self.mode if self.mode != "auth" else self.back
            # (while it installs the keys aren't read: they are for this page)
            self.keys_were = self.term.raw
            self.term.keys(True)
            self.flush_keys()
            self.au = {"title": "Your password", "text": "sudo asks for your password again to go on installing. It goes to sudo and nowhere else.", "pw": [], "msg": "", "bad": 0, "check": None, "t": self.now, "shake": 0.0, "since": 0.0, "said": "", "over": True}
            self.mode = "auth"
        if refused:
            self.au["bad"] = self.ask_bad
            self.au["shake"] = self.now
            self.au["msg"] = "That password wasn't accepted. Try again."
            if self.ask_bad >= 2:
                self.au["msg"] = "That password wasn't accepted. Careful: after a few wrong tries the system can lock the account for some minutes."

    def ask_close(self):
        self.au = None
        self.mode = self.back
        if not self.keys_were:
            self.term.keys(False)

    def ask_typed(self, pw):
        """the password typed on the page put up halfway: to the first asker, as a trial"""
        self.secret = pw
        if self.pending:
            conn, sudo = self.pending.pop(0)
            self.ask_give(conn, pw)
            self.trial = (sudo, self.now)
        self.ask_close()

    def ask_tick(self):
        """the trial went well: its sudo didn't ask again (a refusal comes after the system's
        pause for wrong passwords, two or three seconds), or is done already. The others waiting get
        the password now"""
        if self.trial is None:
            return
        sudo, t = self.trial
        alive = os.path.exists("/proc/%d" % sudo)
        if self.now - t < 6.0 and alive:
            return
        self.trial = None
        if not alive and self.asked.get(sudo, 0) >= 3:
            # (its last try, and it's gone without a word: not known. Typed again when asked for)
            self.secret = None
            if self.pending:
                self.ask_page(False)
            return
        self.ask_bad = 0
        for conn, _ in self.pending:
            self.ask_give(conn, self.secret or "")
        self.pending = []

    def ask_left(self):
        """the page left: the steps that asked go without, and say so; nothing asks again"""
        self.no_more = True
        self.secret = None
        self.trial = None
        for conn, _ in self.pending:
            self.ask_give(conn, "")
        self.pending = []
        self.ask_close()

    def request(self, f):
        cmd = f[0]
        if cmd == "hello":
            self.reply("ok%s%d%s%d" % (F, self.term.cols, F, self.term.rows))
        elif cmd == "init":
            for kv in f[1:]:
                k, _, v = kv.partition("=")
                self.info[k] = v
            self.steps = [tuple((s.split(":", 1) + [""])[:2]) for s in self.info.get("steps", "").split(R) if s]
            if self.info.get("lang"):
                self.i18n.set(self.info["lang"])
            if self.info.get("intro") == "0":
                self.intro_until = 0
            self.reply("ok")
        elif cmd == "lang":
            self.i18n.set(f[1] if len(f) > 1 else "en")
            self.reply("ok")
        elif cmd == "langpage":
            cur = f[1] if len(f) > 1 else self.i18n.lang
            langs = [l for l in LANGS if not (self.term.safe and l[0] in ("ja", "ko", "zh-CN"))]
            rows = [Row(["cell", l[0], l[2] if self.term.safe else l[1], "", "", "", l[2]]) for l in langs]
            rows.append(Row(["btn", "@next", "Continue", "", "primary", "Go on in this language. It becomes Monolith's language too."]))
            p = Page("lang", "lang", "Language", "Pick the language for the installer and for Monolith.", "grid=4;live=lang", rows)
            self.show(p, cur if any(l[0] == cur for l in langs) else "en")
        elif cmd == "form":
            pid, step, title, sub, opts = (f[1:6] + [""] * 5)[:5]
            rows = [Row(r.split(R)) for r in f[6:] if r]
            self.show(Page(pid, step, title, sub, opts, rows))
        elif cmd == "pkgs":
            self.open_pkgs(f)
        elif cmd == "busy":
            self.busy_text = f[1] if len(f) > 1 else ""
            self.mode_after_intro("busy")
            self.reply("ok")
        elif cmd == "auth":
            self.au = {"title": f[1] if len(f) > 1 else "", "text": f[2] if len(f) > 2 else "", "pw": [], "msg": "", "bad": 0, "check": None, "t": self.now, "shake": 0.0, "since": 0.0, "said": ""}
            self.mode_after_intro("auth")
            self.waiting = True
        elif cmd == "progress":
            title, log, tty = (f[1:4] + [""] * 3)[:3]
            names = [s for s in (f[4].split(R) if len(f) > 4 else []) if s]
            self.pg = {"title": title, "log": log, "tty": tty, "t0": self.now, "steps": [{"name": n, "st": "p", "t": 0.0, "dur": 0.0} for n in names],
                       "shown": 0.0, "lines": [], "read": 0.0, "wait": "", "waited": 0.0, "end": None, "fail": False}
            self.intro_until = 0
            self.mode = "progress"
            self.page = None
            self.term.keys(False)
            self.reply("ok")
        elif cmd == "step":
            self.step_on(f[1] if len(f) > 1 else "")
            self.reply("ok")
        elif cmd == "endprogress":
            if self.pg:
                for s in self.pg["steps"]:
                    if s["st"] == "c":
                        s["st"], s["dur"] = "d", self.now - s["t"]
                self.pg["end"] = self.now
                self.pg["fail"] = len(f) > 1 and f[1] == "fail"
                if not self.pg["fail"]:
                    self.burst()
            self.term.keys(True)
            self.flush_keys()
            self.reply("ok")
        elif cmd == "quit":
            self.reply("ok")
            self.quit = True
        else:
            self.reply("error")

    def mode_after_intro(self, mode):
        self.next_mode = mode
        if self.now >= self.intro_until:
            self.mode = mode

    def show(self, page, focus=None):
        """a page to show; its answer goes back when something on it is picked"""
        old = self.page
        if old is not None and old.id == page.id:
            page.focus = old.focus
            page.scroll = old.scroll
            page.born = old.born
        else:
            page.focus = focus or page.opts.get("cursor") or self.focus_of.get(page.id)
            if old is not None and self.anim:
                self.old = old
                self.trans = self.now
                self.dir = 1 if self.step_index(page.step) >= self.step_index(old.step) else -1
        ids = [r.id for r in page.rows if r.kind in FOCUS and r.extra != "off"]
        if page.focus not in ids:
            first = [r.id for r in page.rows if r.kind in ("item", "card", "cell") and r.extra != "off"]
            # (a page of words and buttons: on its first button)
            page.focus = (first or ids or [None])[0]
            sel = [r.id for r in page.rows if r.kind == "card" and r.value == "1"]
            if sel:
                page.focus = sel[0]
        self.page = page
        self.pk = None
        if self.mode == "progress" and self.pg is not None and self.pg["end"] is not None:
            self.old = None          # (the finish page: beside the monolith, where the steps were)
        else:
            self.mode_after_intro("form")
        self.waiting = True

    def step_index(self, sid):
        for i, s in enumerate(self.steps):
            if s[0] == sid:
                return i
        return len(self.steps)

    def flush_keys(self):
        try:
            termios.tcflush(self.term.fd, termios.TCIFLUSH)
        except termios.error:
            pass
        self.keybuf = b""

    # ---- keys --------------------------------------------------------------------------------
    def read_keys(self):
        try:
            b = os.read(self.term.fd, 4096)
        except (BlockingIOError, InterruptedError):
            return
        except OSError:
            self.quit = True
            return
        if not b:
            return
        self.keybuf += b
        while self.keybuf:
            k, n = self.parse_key(self.keybuf)
            if n == 0:
                break
            self.keybuf = self.keybuf[n:]
            if k:
                self.key(k)

    def parse_key(self, b):
        c = b[0]
        if c == 0x1B:
            if len(b) == 1:
                return "esc", 1
            if b[1] in (0x5B, 0x4F):   # CSI, SS3
                i = 2
                while i < len(b) and not (0x40 <= b[i] <= 0x7E):
                    i += 1
                if i >= len(b):
                    return ("esc", 1) if len(b) > 16 else (None, 0)
                seq = b[2:i + 1].decode("ascii", "replace")
                name = {"A": "up", "B": "down", "C": "right", "D": "left", "H": "home", "F": "end", "Z": "btab",
                        "5~": "pgup", "6~": "pgdn", "1~": "home", "4~": "end", "3~": "del"}.get(seq)
                return name or "", i + 1
            return "esc", 1
        if c in (0x0D, 0x0A):
            return "enter", 1
        if c == 0x09:
            return "tab", 1
        if c in (0x7F, 0x08):
            return "back", 1
        if c == 0x03:
            return "ctrl-c", 1
        if c == 0x15:
            return "ctrl-u", 1
        if c < 0x20:
            return "", 1
        # one character, however many bytes it takes
        n = 1 if c < 0x80 else 2 if c < 0xE0 else 3 if c < 0xF0 else 4
        if len(b) < n:
            return None, 0
        return b[:n].decode("utf-8", "replace"), n

    def key(self, k):
        if self.mode == "intro":
            self.intro_until = 0
            return
        if self.mode == "auth":
            return self.key_auth(k)
        if not self.waiting:
            return
        if self.pk is not None:
            return self.key_pkgs(k)
        if self.mode in ("form", "progress") and self.page is not None:
            return self.key_form(k)

    def nav(self, page):
        """the page's places to be on, in lines: [[row, ...], ...] (cards and buttons side by
        side, a grid's cells in its columns)"""
        lines, cur, grid = [], [], getattr(page, "grid_now", int(page.opts.get("grid", "0") or 0))
        cells, btns = [], []

        def cards():
            # (the cards as they are drawn: in rows when they don't all fit side by side. They
            # were one line whatever the width, so Down from the first row went to the buttons
            # and the cards under it were only reached with Right)
            n = max(1, getattr(page, "card_cols", {}).get(cur[0].id, len(cur)))
            for i in range(0, len(cur), n):
                row = [c for c in cur[i:i + n] if c.extra != "off"]
                if row:
                    lines.append(row)

        for r in page.rows:
            if r.kind == "card":
                cur.append(r)
                continue
            if r.extra == "off":
                continue
            if cur:
                cards()
                cur = []
            if r.kind == "item":
                lines.append([r])
            elif r.kind == "cell":
                cells.append(r)
            elif r.kind == "btn":
                btns.append(r)
        if cur:
            cards()
        if cells:
            g = max(1, grid)
            for i in range(0, len(cells), g):
                lines.append(cells[i:i + g])
        if btns:
            lines.append(btns)
        return lines

    def key_form(self, k):
        p = self.page
        lines = self.nav(p)
        if not lines:
            if k in ("enter", " ", "esc", "q"):
                self.reply("back")
            return
        li, ci = 0, 0
        for i, ln in enumerate(lines):
            for j, r in enumerate(ln):
                if r.id == p.focus:
                    li, ci = i, j
        row = lines[li][ci]

        def go(i, j):
            i %= len(lines)
            j = max(0, min(len(lines[i]) - 1, j))
            p.focus = lines[i][j].id
            self.focus_of[p.id] = p.focus
            self.pulse = self.now
            if p.opts.get("live") == "lang" and lines[i][j].kind == "cell":
                self.i18n.set(p.focus)

        if len(lines) == 1 and k in ("up", "down", "k", "j", "pgup", "pgdn"):
            # (a page of words with buttons under it: the arrows scroll the words)
            p.scroll = max(0, p.scroll + {"up": -1, "k": -1, "down": 1, "j": 1, "pgup": -6, "pgdn": 6}[k])
        elif k in ("up", "k"):
            # (from the buttons up into a grid or the cards: the same side)
            j = ci if len(lines[(li - 1) % len(lines)]) > 1 and lines[li][0].kind == lines[(li - 1) % len(lines)][0].kind else (ci * len(lines[(li - 1) % len(lines)]) // max(1, len(lines[li])))
            go(li - 1, j)
        elif k in ("down", "j"):
            j = ci if len(lines[(li + 1) % len(lines)]) > 1 and lines[li][0].kind == lines[(li + 1) % len(lines)][0].kind else (ci * len(lines[(li + 1) % len(lines)]) // max(1, len(lines[li])))
            go(li + 1, j)
        elif k in ("left", "h", "right", "l") and row.kind == "card":
            # (through all the cards, row after row and round again, as when they were one line)
            a = b = li
            while a > 0 and lines[a - 1][0].kind == "card":
                a -= 1
            while b + 1 < len(lines) and lines[b + 1][0].kind == "card":
                b += 1
            flat = [(i, j) for i in range(a, b + 1) for j in range(len(lines[i]))]
            go(*flat[(flat.index((li, ci)) + (1 if k in ("right", "l") else -1)) % len(flat)])
        elif k in ("left", "h"):
            if len(lines[li]) > 1:
                go(li, (ci - 1) % len(lines[li]))
            elif row.kind == "item" and row.vkind in ("on", "off", "word"):
                # (Left: the choice before, Right and Enter the next one)
                self.reply("pick" + F + row.id + F + "back")
        elif k in ("right", "l"):
            if len(lines[li]) > 1:
                go(li, (ci + 1) % len(lines[li]))
            elif row.kind == "item" and row.vkind in ("on", "off", "word"):
                self.reply("pick" + F + row.id)
        elif k == "tab":
            flat = [r for ln in lines for r in ln]
            i = (flat.index(row) + 1) % len(flat)
            for a, ln in enumerate(lines):
                if flat[i] in ln:
                    go(a, ln.index(flat[i]))
        elif k == "btab":
            flat = [r for ln in lines for r in ln]
            i = (flat.index(row) - 1) % len(flat)
            for a, ln in enumerate(lines):
                if flat[i] in ln:
                    go(a, ln.index(flat[i]))
        elif k in ("home", "pgup"):
            go(0, 0)
        elif k in ("end", "pgdn"):
            go(len(lines) - 1, 0)
        elif k in ("enter", " "):
            # (the language page's Continue: with the language the page is showing in)
            self.reply("pick" + F + row.id + (F + self.i18n.lang if p.opts.get("live") == "lang" and row.kind == "btn" else ""))
        elif k in ("esc", "back"):
            self.reply("back")
        elif k in ("q", "Q", "ctrl-c"):
            self.reply("quit")

    # ---- packages ----------------------------------------------------------------------------
    def open_pkgs(self, f):
        title, sub, modes = (f[1:4] + [""] * 3)[:3]
        ms = [tuple(m.split("=", 1)) for m in modes.split(",") if "=" in m]
        rows = []
        for r in f[4:]:
            x = r.split(R)
            # (a group's heading: H, title, what it's for. An app to pick, one of a group: A, group,
            # option, name, m new / i installed / - nothing, 1 picked. Else a package: [P,] name,
            # m new / i installed, mode, the modes it can have, ! for one that can't be changed)
            if x[0] == "H" and len(x) >= 3:
                rows.append({"kind": "h", "name": x[1], "sub": x[2]})
            elif x[0] == "A" and len(x) >= 6:
                rows.append({"kind": "a", "group": x[1], "opt": x[2], "name": x[3], "missing": x[4] == "m", "none": x[4] == "-",
                             "sel": x[5] == "1", "was_sel": x[5] == "1", "fixed": False, "mode": "c", "was": "c", "ok": "c"})
            else:
                if x[0] == "P":
                    x = x[1:]
                if len(x) >= 4:
                    rows.append({"kind": "p", "name": x[0], "missing": x[1] == "m", "mode": x[2], "was": x[2], "ok": x[3], "fixed": x[3].startswith("!")})
        # ("open": the group of apps showing all its choices; the others show the picked one alone)
        self.pk = {"title": title, "sub": sub, "modes": ms, "rows": rows, "cur": 0, "top": 0, "msg": "", "find": None, "typing": False, "open": None, "btn": False}
        self.pk["cur"] = self.pk_step(self.pk_view(), -1, 1)
        self.page = Page("packages", "packages", title, sub, "", [])
        self.mode_after_intro("form")
        self.waiting = True

    def pk_view(self):
        pk = self.pk
        q = (pk["find"] or "").lower()
        if q:
            return [r for r in pk["rows"] if r["kind"] != "h" and q in r["name"].lower()]
        # (a group of apps closed: its picked one alone under its heading; opened, every choice)
        return [r for r in pk["rows"] if r["kind"] != "a" or r["sel"] or r["group"] == pk.get("open")]

    def pk_others(self, r):
        """how many other choices r's group has"""
        return sum(1 for x in self.pk["rows"] if x["kind"] == "a" and x["group"] == r["group"] and x is not r)

    def pk_follow(self, r):
        """the cursor put on r again, after the list changed (a group opened or closed)"""
        view = self.pk_view()
        for i, x in enumerate(view):
            if x is r:
                self.pk["cur"] = i
                return

    def pk_step(self, view, cur, d):
        """the row d places on from cur, past the headings (cur itself when there's none that way)"""
        i = cur + d
        while 0 <= i < len(view):
            if view[i]["kind"] != "h":
                return i
            i += d
        return cur if 0 <= cur < len(view) and view[cur]["kind"] != "h" else max(0, min(len(view) - 1, cur))

    def pk_pick(self, r):
        """an app picked: the one of its group"""
        for x in self.pk["rows"]:
            if x["kind"] == "a" and x["group"] == r["group"]:
                x["sel"] = x is r

    def pk_set(self, r, m):
        pk = self.pk
        if r["kind"] == "a":
            if m == "x":
                pk["msg"] = "Pick another one, or None"
                return False
            self.pk_pick(r)
            return True
        if r["fixed"]:
            pk["msg"] = "{} is important: the shell needs it to start, so it's always installed" + A + r["name"]
            return False
        if m not in r["ok"]:
            pk["msg"] = "{} isn't prebuilt: it's compiled" + A + r["name"]
            return False
        r["mode"] = m
        return True

    def key_pkgs(self, k):
        pk = self.pk
        view = self.pk_view()
        n = len(view)
        codes = [m[0] for m in pk["modes"]]
        pk["msg"] = ""
        if pk["find"] is not None and pk["typing"]:
            # (typing what to find: letters narrow the list, Esc lets it go. Enter does what it does
            # on the marked one: it only left the search, which looked like nothing)
            act = False
            if k == "esc":
                pk["find"] = None
            elif k == "enter":
                pk["typing"] = False
                act = bool(pk["find"])
                if not pk["find"]:
                    pk["find"] = None
            elif k in ("tab", "btab"):
                pk["typing"] = False
                act = True
            elif k == "back":
                pk["find"] = pk["find"][:-1]
            elif len(k) == 1 and k.isprintable():
                pk["find"] += k
            elif k in ("up", "down"):
                pk["typing"] = False
            pk["cur"] = 0
            if act:
                pk["cur"] = self.pk_step(view, -1, 1)
                if k == "enter" and not any(x["kind"] != "h" for x in view):
                    pk["msg"] = "Nothing found"
                    return
            elif k not in ("up", "down"):
                return
        cur = pk["cur"]
        r = view[cur] if 0 <= cur < n else None
        if r is not None and r["kind"] == "h":
            r = None
        # (the Done button under the list: Tab from anywhere, or Down past the last row)
        if k in ("tab", "btab"):
            pk["btn"] = not pk["btn"]
            return
        if pk["btn"]:
            if k in ("enter", " "):
                self.pk_done("done")
                return
            if k in ("down", "j", "left", "right", "h", "l"):
                return
            if k not in ("esc", "back", "q", "Q", "ctrl-c"):
                pk["btn"] = False
                if k in ("up", "k"):
                    return
        if k in ("down", "j") and (n == 0 or self.pk_step(view, cur, 1) == cur):
            pk["btn"] = True
        elif k in ("up", "k", "down", "j"):
            pk["cur"] = self.pk_step(view, cur, -1 if k in ("up", "k") else 1)
            # (out of an open group of apps: it closes, its picked one stays)
            if pk["open"] is not None:
                nr = view[pk["cur"]] if 0 <= pk["cur"] < n else None
                if nr is None or nr["kind"] != "a" or nr["group"] != pk["open"]:
                    pk["open"] = None
                    if nr is not None:
                        self.pk_follow(nr)
        elif k == "pgup":
            pk["cur"] = self.pk_step(view, max(0, cur - 10) + 1, -1)
        elif k == "pgdn":
            pk["cur"] = self.pk_step(view, min(n - 1, cur + 10) - 1, 1)
        elif k in ("home", "g"):
            pk["cur"] = self.pk_step(view, -1, 1)
        elif k in ("end", "G"):
            pk["cur"] = self.pk_step(view, n, -1)
        elif r is not None and r["kind"] == "a" and k in ("enter", " "):
            # (an app: Enter or Space on the picked one shows the group's other choices, or hides
            # them again; on another one, picks it and closes the group)
            if not r["sel"]:
                self.pk_pick(r)
                pk["open"] = None
            elif not self.pk_others(r):
                pk["msg"] = "There's no other one to pick here"
            elif pk["find"]:
                # (found by its name: the search let go, its group's choices shown)
                pk["find"] = None
                pk["open"] = r["group"]
            else:
                pk["open"] = None if pk["open"] == r["group"] else r["group"]
            self.pk_follow(r)
        elif r is not None and r["kind"] == "a" and k in ("left", "right", "h", "l"):
            # (←→: the group's next or last choice picked, open or not)
            group = [x for x in pk["rows"] if x["kind"] == "a" and x["group"] == r["group"]]
            at = next((i for i, x in enumerate(group) if x["sel"]), 0)
            nxt = group[(at + (1 if k in ("right", "l") else -1)) % len(group)]
            self.pk_pick(nxt)
            self.pk_follow(nxt if pk["open"] != r["group"] else r)
        elif k in ("left", "right", "h", "l", "enter", " ") and r:
            # (Enter and Space change it too, to its next choice: Enter left the page, which looked
            # like it did nothing)
            if r["fixed"]:
                self.pk_set(r, r["mode"])
            else:
                step = -1 if k in ("left", "h") else 1
                i = codes.index(r["mode"]) if r["mode"] in codes else 0
                for _ in codes:
                    i = (i + step) % len(codes)
                    if codes[i] in r["ok"]:
                        r["mode"] = codes[i]
                        break
        elif k in codes and r:
            self.pk_set(r, k)
        elif len(k) == 1 and k.lower() in codes and k.isupper():
            m, skipped = k.lower(), 0
            for x in pk["rows"]:
                if x["fixed"] or x["kind"] != "p":
                    continue
                if m in x["ok"]:
                    x["mode"] = m
                else:
                    skipped += 1
            if skipped:
                pk["msg"] = "{} can't be set that way and stay as they are" + A + str(skipped)
        elif k == "/":
            pk["find"] = ""
            pk["typing"] = True
            pk["cur"] = 0
        elif k in ("esc", "back"):
            if pk["find"] is not None:
                pk["find"] = None
                pk["cur"] = 0
                pk["btn"] = False
                return
            self.pk_done("back")
        elif k in ("q", "Q", "ctrl-c"):
            self.reply("quit")

    def pk_done(self, word):
        """the page left (Done, or Esc), with what was changed on it"""
        pk = self.pk
        changed = [x["name"] + "=" + x["mode"] for x in pk["rows"] if x["kind"] == "p" and x["mode"] != x["was"]]
        changed += ["@" + x["group"] + "=" + x["opt"] for x in pk["rows"] if x["kind"] == "a" and x["sel"] and not x["was_sel"]]
        self.reply(word + F + R.join(changed))

    # ---- the password ------------------------------------------------------------------------
    def key_auth(self, k):
        au = self.au
        if au is None or au["check"] is not None:
            return
        if k == "enter" and au.get("over"):
            if au["pw"]:
                pw = "".join(au["pw"])
                au["pw"] = []
                self.ask_typed(pw)
        elif k == "enter":
            if not au["pw"]:
                return
            self.check_password()
        elif k in ("esc", "ctrl-c") and au.get("over"):
            # (left: the step that asked goes without, and says so; nothing asks again)
            au["pw"] = []
            self.ask_left()
        elif k == "esc":
            au["pw"] = []
            self.au = None
            self.mode = "form"
            self.reply("cancel")
        elif k == "ctrl-c":
            au["pw"] = []
            self.reply("quit")
        elif k == "back":
            if au["pw"]:
                au["pw"].pop()
        elif k == "ctrl-u":
            au["pw"] = []
        elif len(k) == 1 and k.isprintable():
            au["pw"].append(k)
            au["msg"] = ""

    def check_password(self):
        """the password to sudo (`sudo -S -v`), and nowhere else. sudo asks again after a wrong
        one; it's stopped right there, before it can count a second failed try (an account
        locks after a few: pam_faillock)"""
        au = self.au
        pw = "".join(au["pw"])
        au["pw"] = []
        au["tried"] = pw
        au["since"] = self.now
        if self.demo:
            # (the preview: nothing is asked of the system; "demo" is the right one)
            au["check"] = ("demo", self.now + 0.7, pw == "demo")
            return
        try:
            p = subprocess.Popen(["sudo", "-S", "-p", ASK, "-v"], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL,
                                 stderr=subprocess.PIPE, env=dict(os.environ, LC_ALL="C"), start_new_session=False)
            os.set_blocking(p.stderr.fileno(), False)
            p.stdin.write((pw + "\n").encode("utf-8"))
            p.stdin.flush()
            au["check"] = ("sudo", p, b"")
        except OSError as e:
            au["msg"] = "sudo couldn't be run: {}" + A + str(e)
        pw = None

    def poll_auth(self):
        au = self.au
        if au is None or au["check"] is None:
            return
        kind, x, y = au["check"]
        said = ""
        if kind == "demo":
            if self.now < x:
                return
            ok = y
        else:
            try:
                while True:
                    b = x.stderr.read(4096)
                    if not b:
                        break
                    y += b
            except (BlockingIOError, OSError):
                pass
            au["check"] = (kind, x, y)
            again = y.count(ASK.encode()) >= 2 or b"try again" in y
            rc = x.poll()
            if rc is None and not again and self.now - au["since"] < 25:
                return
            if rc is None:
                x.kill()
                x.wait()
            for f in (x.stdin, x.stderr):
                try:
                    f.close()
                except OSError:
                    pass
            ok = rc == 0
            # (what sudo said besides asking: "account locked", "not in the sudoers file")
            for ln in y.decode("utf-8", "replace").replace(ASK, "\n").splitlines():
                ln = ln.strip()
                if ln and "try again" not in ln and "incorrect password" not in ln:
                    said = ln
            if not ok and ("usage:" in said.lower() or "unrecognized" in said.lower() or "unexpected argument" in said.lower()):
                # (a sudo that can't be asked this way: the plain terminal asks instead)
                self.au = None
                self.mode = "busy"
                self.reply("plain")
                return
        au["check"] = None
        tried = au.pop("tried", None)
        if ok:
            # (kept only where a sudo of the install can ask for it again)
            self.secret = tried if self.ask is not None else None
            self.au = None
            self.mode = "busy"
            self.busy_text = "Starting"
            self.reply("ok")
            return
        au["bad"] += 1
        au["shake"] = self.now
        au["msg"] = "That password wasn't accepted. Try again."
        if au["bad"] >= 2:
            au["msg"] = "That password wasn't accepted. Careful: after a few wrong tries the system can lock the account for some minutes."
        au["said"] = said

    # ---- the install -------------------------------------------------------------------------
    def step_on(self, name):
        pg = self.pg
        if not pg:
            return
        for s in pg["steps"]:
            if s["st"] == "c":
                s["st"], s["dur"] = "d", self.now - s["t"]
        for s in pg["steps"]:
            if s["name"] == name and s["st"] == "p":
                s["st"], s["t"] = "c", self.now
                return
        pg["steps"].append({"name": name, "st": "c", "t": self.now, "dur": 0.0})

    def progress_target(self):
        pg = self.pg
        n = max(1, len(pg["steps"]))
        d = sum(1 for s in pg["steps"] if s["st"] == "d")
        if pg["end"] is not None and not pg["fail"]:
            return 1.0
        cur = [s for s in pg["steps"] if s["st"] == "c"]
        part = 0.0
        if cur:
            # (inside a step: it creeps on, fast at first, never reaching the next one)
            part = 1 - math.exp(-(self.now - cur[0]["t"]) / 45.0)
        return min(0.99, (d + 0.9 * part) / n)

    def read_log(self):
        pg = self.pg
        if self.now - pg["read"] < 0.25 or not pg["log"]:
            return
        pg["read"] = self.now
        try:
            with open(pg["log"], "rb") as f:
                f.seek(0, 2)
                size = f.tell()
                f.seek(max(0, size - 24000))
                raw = f.read().decode("utf-8", "replace")
        except OSError:
            return
        out = []
        for ln in raw.replace("\r", "\n").replace("\t", " ").split("\n"):
            ln = strip_codes(ln).strip()
            if ln:
                out.append(ln)
        pg["lines"] = out[-40:]

    def watch_tty(self):
        """something of the install waiting to be typed to (a password sudo asks for halfway):
        a program reading the terminal sleeps in the kernel's tty read"""
        pg = self.pg
        if self.now - pg["waited"] < 0.5 or not pg["tty"] or pg["end"] is not None:
            return
        pg["waited"] = self.now
        try:
            o = subprocess.run(["ps", "-t", pg["tty"], "-o", "wchan:32=,comm="], capture_output=True, text=True, timeout=1).stdout
        except (OSError, subprocess.SubprocessError):
            return
        pg["wait"] = ""
        for ln in o.splitlines():
            p = ln.split(None, 1)
            if len(p) == 2 and p[0] in ("wait_woken", "n_tty_read") and not p[1].startswith("python"):
                pg["wait"] = p[1].strip()
                break

    def burst(self):
        w, h = self.term.cols, self.term.rows
        for _ in range(60):
            self.sparks.append([random.uniform(0, w), h + random.uniform(0, 6), random.uniform(-0.2, 0.2), random.uniform(0.25, 0.9), self.now, random.uniform(2.5, 5.0), random.random()])

    # ---- drawing -----------------------------------------------------------------------------
    def glyph(self, fancy, plain):
        return plain if self.term.safe else fancy

    def sky(self, fr):
        """the background: plain (it had stars, light drifting along the ground and sparks)"""
        self.sparks = []

    def slab(self, fr, x, y, w, h, lit=1.0, t=None, red=False, line=True):
        """the monolith: w by h cells standing on a line of light; `lit` of it (from the ground
        up) glowing, the rest a dark outline"""
        if w < 2 or h < 1:
            return
        t = (self.now - self.t0) if t is None else t
        stops = (RED,) if red else (ACCENT,)
        full = lit * h
        for r in range(h):                       # r = 0 at the top
            from_ground = h - 1 - r
            k = max(0.0, min(1.0, full - from_ground))
            for c in range(w):
                yy, xx = y + r, x + c
                if not (0 <= yy < fr.h and 0 <= xx < fr.w):
                    continue
                base = fr.rows[yy][xx][2]
                side = c >= w - max(1, w // 4)
                col = stops[0]
                col = mix(col, INK, 0.35 if side else 0.0)
                dark = mix(base, BORDER, 0.55 if not side else 0.35)
                if k >= 1:
                    fr.rows[yy][xx] = (" ", TEXT, col, 0)
                elif k <= 0:
                    fr.rows[yy][xx] = (" ", TEXT, dark, 0)
                elif self.term.safe:
                    fr.rows[yy][xx] = (" ", TEXT, col if k > 0.5 else dark, 0)
                else:
                    fr.rows[yy][xx] = (" ▁▂▃▄▅▆▇█"[int(k * 8)], col, dark, 0)
        # the line of light it stands on
        gy = y + h
        if line and 0 <= gy < fr.h:
            span = w + 8
            for i in range(span):
                xx = x - 4 + i
                if 0 <= xx < fr.w:
                    base = fr.rows[gy][xx][2]
                    fr.rows[gy][xx] = (self.glyph("─", "-"), BORDER_HI, base, 0)

    def draw(self):
        term = self.term
        if term.resized:
            term.resized = False
            term.size()
            self.prev = None
        w, h = term.cols, term.rows
        fr = Frame(w, h)
        self.sky(fr)
        if w < 44 or h < 12:
            msg = self.tr("Make the terminal window bigger")
            fr.put(max(0, (w - width(msg)) // 2), h // 2, clip(msg, w), YELLOW, None, 1)
        elif self.mode == "intro":
            self.draw_intro(fr)
            if self.now >= self.intro_until:
                self.mode = getattr(self, "next_mode", "busy")
                self.trans = self.now
                self.old = None
        else:
            self.draw_chrome(fr)
            if self.mode == "progress":
                self.draw_progress(fr)
            elif self.mode == "auth" and self.au is not None:
                self.draw_auth(fr)
            elif self.mode == "busy" or self.page is None:
                self.draw_busy(fr)
            elif self.pk is not None:
                self.draw_pkgs(fr)
            else:
                self.draw_form(fr)
        self.emit(fr)

    def emit(self, fr):
        term = self.term
        out = ["\x1b[?2026h"]
        prev = self.prev
        last = None
        for y, row in enumerate(fr.rows):
            if prev is not None and y < len(prev.rows) and prev.rows[y] == row:
                continue
            a, b = 0, fr.w - 1
            if prev is not None and y < len(prev.rows) and len(prev.rows[y]) == fr.w:
                pr = prev.rows[y]
                while a < b and pr[a] == row[a]:
                    a += 1
                while b > a and pr[b] == row[b]:
                    b -= 1
                # (a wide character's second half is never where a run starts)
                while a > 0 and row[a][0] == "":
                    a -= 1
            out.append("\x1b[%d;%dH" % (y + 1, a + 1))
            last = None
            for x in range(a, b + 1):
                ch, fg, bg, bold = row[x]
                if ch == "":
                    continue
                st = (fg, bg, bold)
                if st != last:
                    out.append(term.sgr(fg, bg, bold))
                    last = st
                out.append(ch)
        out.append("\x1b[0m\x1b[?2026l")
        if len(out) > 2:
            term.write("".join(out))
        self.prev = fr

    def rail_w(self, w):
        return 28 if w >= 104 else 0

    def draw_chrome(self, fr):
        """the rail down the left: the monolith, the name, where the install is"""
        w, h = fr.w, fr.h
        rw = self.rail_w(w)
        cur = self.cur_step()
        if not rw:
            # no room: one line along the top
            x = fr.grad(2, 0, "MONOLITH")
            i = self.step_index(cur)
            if self.steps and i < len(self.steps):
                fr.put(x + 2, 0, clip("%d/%d  %s" % (i + 1, len(self.steps), self.tr(self.steps[i][1])), w - x - 4), MUTED)
            return
        self.slab(fr, 3, 1, 4, 3, 1.0)
        fr.grad(11, 2, "MONOLITH")
        fr.put(11, 3, clip(self.info.get("version", ""), rw - 12), DIM)
        y = 7
        ci = self.step_index(cur)
        t = self.now - self.t0
        for i, (sid, label) in enumerate(self.steps):
            if y >= h - 3:
                break
            if i < ci:
                fr.put(4, y, self.glyph("✓", "+"), GREEN, None, 1)
                fr.put(7, y, clip(self.tr(label), rw - 9), MUTED)
            elif i == ci:
                fr.put(4, y, self.glyph("◆", "#"), ACCENT, None, 1)
                fr.grad(7, y, clip(self.tr(label), rw - 9), (PINK, VIOLET))
            else:
                fr.put(4, y, self.glyph("◇", "o"), DIM)
                fr.put(7, y, clip(self.tr(label), rw - 9), DIM)
            if i < len(self.steps) - 1 and y + 1 < h - 3:
                fr.put(4, y + 1, self.glyph("│", "|"), mix(BG_TOP, ACCENT, 0.6) if i < ci else mix(BG_TOP, DIM, 0.6))
            y += 2
        lang = next((l[2] if self.term.safe else l[1] for l in LANGS if l[0] == self.i18n.lang), "English")
        fr.put(4, h - 2, clip(lang, rw - 6), DIM)
        for yy in range(1, h - 1):
            fr.put(rw, yy, self.glyph("│", "|"), mix(fr.rows[yy][rw][2], BORDER, 0.55))

    def cur_step(self):
        if self.mode == "progress":
            return self.page.step if self.page is not None else "install"
        if self.mode == "auth":
            return "review"
        return self.page.step if self.page is not None else (self.steps[0][0] if self.steps else "")

    def area(self, fr):
        """where a page's content can go: x, y, w, h (its window's border goes around that)"""
        rw = self.rail_w(fr.w)
        x0 = rw + (5 if rw else 3)
        room = fr.w - x0 - 4
        cw_ = min(room, 100)
        x0 += (room - cw_) // 2
        return x0, 2, cw_, fr.h - 5

    def window(self, fr, x, y, w, h):
        """a pane floating over the sky, around content at x, y, w, h: a touch lighter than
        the night, light along its top edge"""
        x, y, w, h = x - 3, y - 1, w + 6, h + 2
        # (the pane's colour inside its border only: see Frame.box)
        for yy in range(max(0, y + 1), min(fr.h, y + h - 1)):
            row = fr.rows[yy]
            for xx in range(max(0, x + 1), min(fr.w, x + w - 1)):
                row[xx] = (" ", TEXT, mix(row[xx][2], PANEL, 0.72), 0)
        safe = self.term.safe
        tl, tr_, bl, br = ("+", "+", "+", "+") if safe else ("╭", "╮", "╰", "╯")
        hz, vt = ("-", "|") if safe else ("─", "│")
        t = (self.now - self.t0) if self.anim else 0.0
        for i in range(w):
            xx = x + i
            if not (0 <= xx < fr.w):
                continue
            ch = tl if i == 0 else tr_ if i == w - 1 else hz
            if 0 <= y < fr.h:
                fr.rows[y][xx] = (ch, mix(fr.rows[y][xx][2], BORDER, 0.8), fr.rows[y][xx][2], 0)
            yb = y + h - 1
            if 0 <= yb < fr.h:
                ch = bl if i == 0 else br if i == w - 1 else hz
                fr.rows[yb][xx] = (ch, mix(fr.rows[yb][xx][2], BORDER, 0.8), fr.rows[yb][xx][2], 0)
        # (its sides the same grey as its top, bottom and corners: they were bright at the top and
        # faded down, so a dim corner met a bright line and looked broken)
        for yy in range(y + 1, y + h - 1):
            if 0 <= yy < fr.h:
                for xx in (x, x + w - 1):
                    if 0 <= xx < fr.w:
                        fr.rows[yy][xx] = (vt, mix(fr.rows[yy][xx][2], BORDER, 0.8), fr.rows[yy][xx][2], 0)

    def hints(self, fr, pairs):
        x0, _, cw_, _ = self.area(fr)
        y = fr.h - 1
        x = x0
        for key, what in pairs:
            t = self.tr(what)
            if x + width(key) + width(t) + 4 > x0 + cw_:
                break
            x = fr.put(x, y, key, MUTED, None, 1)
            x = fr.put(x + 1, y, t, DIM) + 3

    def head(self, fr, x, y, w, title, sub):
        """a page's title and the line under it; how many lines it took"""
        fr.grad(x, y, clip(self.tr(title), w))
        n = 1
        # (all of it, up to four lines: at two the Packages page's ended mid-sentence at 80
        # columns, and in Greek and Russian at 120 too. A very short terminal keeps two)
        for ln in wrap(self.tr(sub), w)[:4 if fr.h >= 22 else 2] if sub else []:
            fr.put(x, y + n, ln, MUTED)
            n += 1
        return n + 1

    def draw_intro(self, fr):
        w, h = fr.w, fr.h
        t = self.now - (self.intro_until - 2.6)
        cx, gy = w // 2, h // 2 + 3
        sw, sh = 11, min(11, max(4, h // 2 - 4))
        rise = ease((t - 0.35) / 0.9)
        # the line of light first, growing from the middle
        span = int((w * 0.5) * ease(t / 0.6))
        for i in range(-span // 2, span // 2 + 1):
            xx = cx + i
            if 0 <= xx < w:
                base = fr.rows[gy][xx][2]
                fr.rows[gy][xx] = (self.glyph("─", "-"), BORDER_HI, base, 0)
        if rise > 0:
            hh = max(1, int(round(sh * rise)))
            self.slab(fr, cx - sw // 2, gy - hh, sw, hh, 1.0, t, line=False)
        name = "M O N O L I T H"
        k = int(len(name) * ease((t - 1.0) / 0.7))
        if k > 0:
            fr.grad(cx - len(name) // 2, gy + 2, name[:k])
        tag = self.tr("Pick your distro. Pick your window manager. Keep your desktop :3")
        a = ease((t - 1.6) / 0.6)
        # (a terminal too narrow for it: left out)
        if a > 0 and width(tag) + 2 <= w:
            fr.put(cx - width(tag) // 2, gy + 4, tag, mix(fr.rows[min(h - 1, gy + 4)][0][2], MUTED, a))
        fr.fade(0, 0, w, h, 1 - ease((t - 2.35) / 0.25))

    def draw_busy(self, fr):
        x0, y0, cw_, ch = self.area(fr)
        sp = self.glyph("⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏", "|/-\\")
        s = sp[int((self.now - self.t0) * 12) % len(sp)]
        text = self.tr(self.busy_text or "One moment")
        x = x0 + max(0, (cw_ - width(text) - 2) // 2)
        y = y0 + ch // 2
        fr.put(x, y, s, PINK, None, 1)
        fr.put(x + 2, y, clip(text, cw_ - 2), MUTED)

    # (one page's rows, laid out: what's drawn where, and what's under the pointer of focus)
    def draw_form(self, fr):
        x0, y0, cw_, ch = self.area(fr)
        p = self.page
        shown, dx = 1.0, 0
        if self.old is not None:
            k = (self.now - self.trans) / 0.22
            if k >= 1 or not self.anim:
                self.old = None
            else:
                shown = ease(k)
                dx = int(round((1 - shown) * 10 * self.dir))
        elif self.anim and self.now - self.trans < 0.22 and self.trans > 0 and p.born >= self.trans - 0.01:
            shown = ease((self.now - self.trans) / 0.22)
        self.form(fr, p, x0 + dx, y0, cw_, ch)
        if shown < 1:
            fr.fade(x0 - 14, y0 - 1, cw_ + 28, ch + 2, shown)
        pairs = [("↑↓" if not self.term.safe else "up/down", "move"), ("⏎" if not self.term.safe else "Enter", "choose"), ("esc", "back"), ("q", "quit")]
        self.hints(fr, pairs)
        if not self.waiting and self.now - self.answered > 0.35:
            sp = self.glyph("⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏", "|/-\\")
            fr.put(fr.w - 3, fr.h - 1, sp[int((self.now - self.t0) * 12) % len(sp)], PINK)

    def logo_block(self, fr, r, x0, cw_):
        """an app's icon (LOGOS[id]) with its name beside it, bold, and a line or two under that;
        the name alone on the Linux console, or when the page is too narrow for the picture"""
        tr = self.tr
        art, pal = LOGOS.get(r.id, ([], {}))
        pic = bool(art) and not self.term.safe and cw_ >= len(art[0]) + 24
        pw = len(art[0]) + 3 if pic else 0
        words = wrap(tr(r.desc), cw_ - pw - 1) if r.desc else []
        h = max((len(art) + 1) // 2 if pic else 0, 1 + len(words))

        def draw(yy):
            if pic:
                for ln in range(0, len(art), 2):
                    top, bot = art[ln], art[ln + 1] if ln + 1 < len(art) else "." * len(art[ln])
                    for i, (a, b) in enumerate(zip(top, bot)):
                        x, y = x0 + 1 + i, yy + ln // 2
                        if not (0 <= y < fr.h and 0 <= x < fr.w):
                            continue
                        under = fr.rows[y][x][2]
                        if a == "." and b == ".":
                            continue
                        if a == b:
                            fr.put(x, y, " ", TEXT, pal[a])
                        elif a == ".":
                            fr.put(x, y, "▄", pal[b], under)
                        elif b == ".":
                            fr.put(x, y, "▀", pal[a], under)
                        else:
                            fr.put(x, y, "▀", pal[a], pal[b])
            # (the words in the middle of the picture's height)
            ty = yy + max(0, (h - 1 - len(words)) // 2)
            fr.put(x0 + 1 + pw, ty, clip(tr(r.label), cw_ - pw - 1), TEXT, None, 1)
            for n, ln in enumerate(words):
                fr.put(x0 + 1 + pw, ty + 1 + n, ln, MUTED)
        return (h, draw, [])

    def form(self, fr, p, x0, y0, cw_, ch, window=True):
        tr = self.tr
        focus = next((r for r in p.rows if r.id == p.focus and r.kind in FOCUS), None)
        btns = [r for r in p.rows if r.kind == "btn"]
        grid = self.grid_of(p, cw_)

        # the body as blocks: (height, draw(y), [focusable ids])
        blocks = []
        rows = [r for r in p.rows if r.kind != "btn"]
        i = 0
        while i < len(rows):
            r = rows[i]
            if r.kind == "card":
                group = []
                while i < len(rows) and rows[i].kind == "card":
                    group.append(rows[i])
                    i += 1
                blocks.extend(self.cards_block(fr, group, x0, cw_, p))
                continue
            if r.kind == "cell":
                group = []
                while i < len(rows) and rows[i].kind == "cell":
                    group.append(rows[i])
                    i += 1
                for a in range(0, len(group), grid):
                    blocks.append(self.cells_block(fr, group[a:a + grid], x0, cw_, grid, p))
                continue
            i += 1
            if r.kind == "gap":
                blocks.append((1, None, []))
            elif r.kind == "head":
                blocks.append((1, (lambda yy, r=r: fr.put(x0, yy, clip(tr(r.label), cw_), VIOLET, None, 1)), []))
            elif r.kind in ("text", "warn", "good"):
                col = {"text": MUTED, "warn": YELLOW, "good": GREEN}[r.kind]
                mark = {"text": "", "warn": self.glyph("▲ ", "! "), "good": self.glyph("✓ ", "+ ")}[r.kind]
                lines = wrap(mark + tr(r.label), cw_ - 1)
                blocks.append((len(lines), (lambda yy, lines=lines, col=col: [fr.put(x0, yy + n, ln, col) for n, ln in enumerate(lines)]), []))
            elif r.kind == "kv":
                def kv(yy, r=r):
                    kw = min(cw_ // 2, 3 + max(width(tr(k.label)) for k in p.rows if k.kind == "kv"))
                    fr.put(x0 + 1, yy, clip(tr(r.label), kw - 1), DIM)
                    fr.put(x0 + 1 + kw, yy, clip(tr(r.value), cw_ - kw - 2), TEXT if r.vkind != "warn" else YELLOW)
                blocks.append((1, kv, []))
            elif r.kind == "item":
                blocks.append((1, (lambda yy, r=r: self.item(fr, r, x0, yy, cw_, p)), [r.id]))
            elif r.kind == "logo":
                blocks.append(self.logo_block(fr, r, x0, cw_))
        # as tall as what's on it, in the upper middle; scrolled when there's more than fits
        total = sum(b[0] for b in blocks)
        while blocks and blocks[-1][1] is None:
            total -= blocks.pop()[0]
        sub_lines = wrap(tr(p.sub), cw_)[:4 if fr.h >= 22 else 2] if p.sub else []
        head_h = 2 + len(sub_lines)
        desc_h = 4 if any(r.desc for r in p.rows if r.kind in FOCUS) else 0
        # (the buttons in as many rows as they need: in a narrow terminal, or a language with long
        # words, the last ones ran off the right edge and Exit was out of sight)
        labels = [" " + clip(tr(b.label), max(1, cw_ - 4)) + " " for b in btns]
        gap, brows = self.btn_rows(labels, cw_)
        btn_h = len(brows) + 1 if btns else 0
        need = head_h + total + btn_h + (1 if desc_h else 0) + desc_h
        if need < ch:
            y0 += (ch - need) * 2 // 5
            ch = need
        if window:
            self.window(fr, x0, y0, cw_, ch)
        y = y0 + self.head(fr, x0, y0, cw_, p.title, p.sub)
        bottom = y0 + ch
        btn_y = bottom - desc_h - (2 if desc_h else 1) - (len(brows) - 1) if btns else None
        body_h = (btn_y - 1 if btns else bottom - desc_h - (1 if desc_h else 0)) - y
        if total > body_h:
            at, top, hgt = 0, None, 1
            for b in blocks:
                if focus is not None and focus.id in b[2]:
                    top, hgt = at, b[0]
                at += b[0]
            # (on a button: the list stays where it was scrolled to, with the arrows or PgUp/PgDn)
            if top is not None:
                if top - 1 < p.scroll:
                    p.scroll = max(0, top - 1)
                if top + hgt + 1 > p.scroll + body_h:
                    p.scroll = top + hgt + 1 - body_h
                # (taller than the view: its top shown, not its bottom edge)
                if hgt + 1 > body_h:
                    p.scroll = top
            p.scroll = max(0, min(p.scroll, total - body_h))
        else:
            p.scroll = 0
        at = -p.scroll
        fr.top, fr.end = max(0, y), min(fr.h, y + body_h)
        for hgt, draw, _ in blocks:
            if draw is not None and at + hgt > 0 and at < body_h:
                draw(y + at)
            at += hgt
        fr.top, fr.end = 0, fr.h
        if total > body_h:
            if p.scroll > 0:
                fr.put(x0 + cw_ - 1, y, self.glyph("▲", "^"), DIM)
            if p.scroll + body_h < total:
                fr.put(x0 + cw_ - 1, y + body_h - 1, self.glyph("▼", "v"), DIM)
        # the buttons, in the middle
        for n, row in enumerate(brows):
            tw = sum(width(labels[i]) + 2 for i in row) + gap * (len(row) - 1)
            x = x0 + max(0, (cw_ - tw) // 2)
            for i in row:
                x = self.button(fr, btns[i], labels[i], x, btn_y + n, btns[i].id == p.focus) + gap
        # what the one it's on does
        if desc_h:
            dy = bottom - desc_h
            fr.put(x0, dy, self.glyph("─", "-") * cw_, mix(PANEL, BORDER, 0.7))
            text = ""
            if focus is not None:
                text = tr("Enter picks {}" + A + focus.label) if focus.kind == "card" else tr(focus.desc)
                if focus.kind == "card" and focus.id in getattr(p, "cut", ()):
                    text = tr(focus.desc.split(L)[0])
                if focus.kind == "card" and focus.extra == "off":
                    text = tr(focus.vkind)
            for n, ln in enumerate(wrap(text, cw_ - 2)[:3] if text else []):
                fr.put(x0 + 1, dy + 1 + n, ln, mix(CYAN, TEXT, 0.35))

    def item(self, fr, r, x, y, w, p):
        tr = self.tr
        on = r.id == p.focus
        bg = None
        if on:
            k = ease((self.now - self.pulse) / 0.18) if self.anim else 1.0
            bg = mix(PANEL, SEL_BG, 0.4 + 0.6 * k)
            fr.fill(x, y, w, 1, bg)
            fr.put(x, y, self.glyph("▌", "|"), PINK, bg)
        label = tr(r.label)
        if r.vkind == "on":
            val, col = self.glyph("● ", "(x) ") + tr("On"), GREEN
        elif r.vkind == "off":
            val, col = self.glyph("○ ", "( ) ") + tr("Off"), DIM if not on else MUTED
        elif r.vkind == "go":
            val, col = tr(r.value) + self.glyph(" ›", " >"), CYAN
        else:
            val, col = tr(r.value), CYAN
        # (a choice of several: its arrows always there, so it shows there's more to pick; bright
        # on the row you're on)
        arrows = r.vkind == "word"
        if arrows:
            lt, rt = self.glyph("‹ ", "< "), self.glyph(" ›", " >")
            val = lt + val + rt
        vw = width(val)
        fr.put(x + 2, y, clip(label, max(4, w - vw - 6)), TEXT if on else mix(TEXT, MUTED, 0.35), bg, 1 if on else 0)
        fr.put(x + w - vw - 2, y, val, col, bg, 1 if on else 0)
        if arrows:
            ac = PINK if on else mix(MUTED, PANEL, 0.35)
            fr.put(x + w - vw - 2, y, lt, ac, bg, 1 if on else 0)
            fr.put(x + w - 2 - width(rt), y, rt, ac, bg, 1 if on else 0)

    def btn_rows(self, labels, cw_):
        """a page's buttons in rows that fit its width: the space between two, and each row's buttons"""
        ws = [width(l) + 2 for l in labels]
        if not ws:
            return 3, []
        for gap in (3, 1):
            if sum(ws) + gap * (len(ws) - 1) <= cw_:
                return gap, [list(range(len(ws)))]
        rows, cur, used = [], [], 0
        for i, w in enumerate(ws):
            if cur and used + 2 + w > cw_:
                rows.append(cur)
                cur, used = [], 0
            used += (2 if cur else 0) + w
            cur.append(i)
        rows.append(cur)
        return 2, rows

    def button(self, fr, b, label, x, y, on):
        w = width(label) + 2
        style = b.vkind or "plain"
        if on:
            if style == "danger":
                stops = (RED, PINK)
            else:
                stops = (PINK, VIOLET) if style == "primary" else (VIOLET, CYAN)
            for i in range(w):
                if 0 <= x + i < fr.w and 0 <= y < fr.h:
                    fr.rows[y][x + i] = (" ", INK, grad(stops, i / max(1, w - 1)), 1)
            fr.put(x + 1, y, label, INK, None, 1)
        else:
            col = {"primary": PINK, "danger": RED}.get(style, MUTED)
            fr.fill(x, y, w, 1, SEL_BG if style == "primary" else BTN_BG)
            fr.put(x + 1, y, label, col, None, 1 if style == "primary" else 0)
        return x + w

    def cards_block(self, fr, group, x0, cw_, p):
        n = len(group)
        gap = 2
        # (as many side by side as fit at 28 wide or more, so a card's name, its tag and its words
        # read whole; the rest on the next rows: at 14 wide every tag and word was cut short)
        cols = max(1, min(n, (cw_ + gap) // (28 + gap)))
        each = (cw_ - gap * (cols - 1)) // cols
        # (for the arrow keys: nav)
        if not hasattr(p, "card_cols"):
            p.card_cols = {}
        p.card_cols[group[0].id] = cols
        body = [wrap(self.tr(c.desc.split(L)[0]), each - 4) for c in group]
        # (tall enough for all of each card's words; a short terminal: one line of them, so a row
        # of cards still fits)
        rows = (n + cols - 1) // cols
        # (each row as tall as its own longest card)
        cap = 12 if fr.h >= 30 else 5
        hgts = [min(cap, 4 + max(len(body[i]) for i in range(len(group)) if i // cols == r)) for r in range(rows)]
        # (the cards whose words don't all fit, as in a terminal of 24 lines: the one you're on has
        # them whole under the buttons. Its first line alone, cut mid-sentence, said nothing)
        p.cut = {c.id for i, c in enumerate(group) if len(body[i]) > hgts[i // cols] - 4}

        # (a block per row of cards: as one block, a short terminal scrolled to the bottom of the
        # whole group and showed one card's bottom edge alone)
        def draw(y0, row):
            hgt = hgts[row]
            for i, c in enumerate(group):
                if i // cols != row:
                    continue
                x = x0 + (i % cols) * (each + gap)
                yy = y0
                on, sel, off = c.id == p.focus, c.value == "1", c.extra == "off"
                bg = CARD_ON if on else CARD_OFF
                # (the picked one pure white, the one the arrows are on a bit grey: both were the
                # same white, and which one was picked couldn't be told while moving about)
                edge = WHITE if sel else (ON_GREY if on else BORDER)
                if off:
                    edge, bg = mix(PANEL, BORDER, 0.5), PANEL
                fr.box(x, yy, each, hgt, edge, bg, self.term.safe)
                mark = self.glyph("● ", "(x) ") if sel else self.glyph("○ ", "( ) ")
                xx = fr.put(x + 2, yy + 1, mark, WHITE if sel else (ON_GREY if on else DIM), bg, 1)
                fr.put(xx, yy + 1, clip(self.tr(c.label), each - 6), DIM if off else WHITE if sel else ON_GREY if on else MUTED, bg, 1)
                tag = self.tr(c.vkind)
                if tag:
                    fr.put(x + 2, yy + 2, clip(tag, each - 4), YELLOW if c.extra in ("warn", "off") else CYAN, bg)
                shown = body[i][:hgt - 4]
                if shown and len(body[i]) > len(shown):
                    last = clip(shown[-1], each - 5)
                    shown = shown[:-1] + [last if last.endswith("…") else last + "…"]
                for k, ln in enumerate(shown):
                    fr.put(x + 2, yy + 3 + k, clip(ln, each - 4), DIM if off else MUTED, bg)
        return [(hgts[r] + (1 if r < rows - 1 else 0), (lambda y0, r=r: draw(y0, r)), [c.id for i, c in enumerate(group) if i // cols == r])
                for r in range(rows)]

    def grid_of(self, p, cw_):
        """a grid's columns here: as many as asked for, fewer when a name wouldn't fit in its cell (a
        narrow terminal cut "Português" and "Nederlands" with room to spare). Kept for the arrow keys"""
        grid = max(1, int(p.opts.get("grid", "0") or 0))
        longest = max([width(r.label) for r in p.rows if r.kind == "cell"] or [0])
        while grid > 1 and max(10, min(26, (cw_ - 2 * (grid - 1)) // grid)) - 3 < longest:
            grid -= 1
        p.grid_now = grid
        return grid

    def cells_block(self, fr, group, x0, cw_, grid, p):
        each = max(10, min(26, (cw_ - 2 * (grid - 1)) // grid))

        def draw(yy):
            for i, c in enumerate(group):
                x = x0 + i * (each + 2)
                on = c.id == p.focus
                bg = SEL_BG if on else PANEL_HI
                fr.fill(x, yy, each, 1, bg)
                if on:
                    fr.put(x, yy, self.glyph("▌", "|"), PINK, bg)
                    fr.grad(x + 2, yy, clip(c.label, each - 3), (PINK, VIOLET), 1, bg)
                else:
                    fr.put(x + 2, yy, clip(c.label, each - 3), MUTED, bg)
        return (2, draw, [c.id for c in group])

    def draw_pkgs(self, fr):
        x0, y0, cw_, ch = self.area(fr)
        pk, tr = self.pk, self.tr
        view = self.pk_view()
        self.window(fr, x0, y0, cw_, ch)
        y = y0 + self.head(fr, x0, y0, cw_, pk["title"], pk["sub"])
        n = len(view)
        modes = pk["modes"]
        mcol = {"c": GREEN, "b": CYAN, "x": RED}
        prow = [r for r in pk["rows"] if r["kind"] == "p"]
        counts = {m[0]: sum(1 for r in prow if r["mode"] == m[0]) for m in modes}
        missing = sum(1 for r in prow if r["missing"] and r["mode"] != "x") + sum(1 for r in pk["rows"] if r["kind"] == "a" and r["sel"] and r["missing"])
        x = fr.put(x0, y, tr("{} packages" + A + str(len(prow) + sum(1 for r in pk["rows"] if r["kind"] == "a" and r["sel"] and not r["none"]))), TEXT, None, 1)
        x = fr.put(x + 2, y, tr("{} to install" + A + str(missing)), YELLOW)
        for code, name in modes:
            x = fr.put(x + 3, y, "%d %s" % (counts[code], tr(name)), mcol.get(code, MUTED))
        if pk["find"] is not None:
            fr.put(x0, y + 1, "/ " + pk["find"] + (self.glyph("▏", "_") if pk["typing"] else ""), PINK)
        y += 2
        page = max(3, y0 + ch - 6 - y)
        cur = max(0, min(n - 1, pk["cur"]))
        pk["cur"] = cur
        if cur < pk["top"]:
            pk["top"] = cur
        if cur >= pk["top"] + page:
            pk["top"] = cur - page + 1
        pk["top"] = max(0, min(pk["top"], max(0, n - page)))
        optw = sum(width(tr(m[1])) + 3 for m in modes)
        stw = max(width(tr("New")), width(tr("Installed"))) + 2
        namew = max(12, cw_ - optw - stw - 8)
        for i in range(pk["top"], min(n, pk["top"] + page)):
            r = view[i]
            yy = y + i - pk["top"]
            on = i == cur and not pk["btn"]
            bg = SEL_BG if on else None
            if r["kind"] == "h":
                # a group's heading: its name, then what it's for, along a rule
                xx = fr.put(x0, yy, tr(r["name"]), VIOLET, None, 1)
                sub = tr(r["sub"])
                if sub:
                    xx = fr.put(xx + 2, yy, clip(sub, max(0, cw_ - (xx - x0) - 4)), MUTED)
                if xx < x0 + cw_ - 1:
                    fr.put(xx + 1, yy, self.glyph("─", "-") * (x0 + cw_ - xx - 1), mix(PANEL, BORDER, 0.7))
                continue
            if on:
                fr.fill(x0, yy, cw_, 1, bg)
                fr.put(x0, yy, self.glyph("▌", "|"), PINK, bg)
            if r["kind"] == "a":
                # an app to pick, one of its group: ● the picked one
                if not r["none"]:
                    st = tr("New") if r["missing"] else tr("Installed")
                    fr.put(x0 + 2, yy, clip(st, stw), YELLOW if r["missing"] and r["sel"] else DIM, bg)
                dot = self.glyph("●", "*") if r["sel"] else self.glyph("○", "o")
                xx = fr.put(x0 + 2 + stw + 1, yy, dot, GREEN if r["sel"] else DIM, bg, 1)
                fr.put(xx + 1, yy, clip(tr(r["name"]), namew - 2), TEXT if (on or r["sel"]) else mix(TEXT, MUTED, 0.4), bg, 1 if (on or r["sel"]) else 0)
                if r["sel"]:
                    # (closed: how many more there are to pick from; open: this is the one)
                    if pk["open"] == r["group"] or pk["find"]:
                        lab = tr("picked")
                    else:
                        lab = tr("{} more" + A + str(self.pk_others(r))) + " " + self.glyph("▸", ">")
                    fr.put(x0 + cw_ - width(lab) - 2, yy, lab, GREEN, bg, 1 if on else 0)
                continue
            st = tr("New") if r["missing"] else tr("Installed")
            fr.put(x0 + 2, yy, clip(st, stw), YELLOW if r["missing"] else DIM, bg)
            fr.put(x0 + 2 + stw + 1, yy, clip(r["name"], namew), TEXT if on else mix(TEXT, MUTED, 0.4), bg, 1 if on else 0)
            x = x0 + cw_ - optw - 1
            if r["fixed"]:
                lab = tr("needed")
                fr.put(x0 + cw_ - width(lab) - 2, yy, lab, YELLOW, bg)
                continue
            for code, name in modes:
                lab = tr(name)
                if code not in r["ok"]:
                    fr.put(x + 1, yy, self.glyph("─", "-") * width(lab), DIM, bg)
                elif r["mode"] == code:
                    if on:
                        fr.fill(x, yy, width(lab) + 2, 1, mix(INK, mcol.get(code, MUTED), 0.35))
                    fr.put(x + 1, yy, lab, mcol.get(code, MUTED), None, 1 if on else 0)
                else:
                    fr.put(x + 1, yy, lab, DIM, bg)
                x += width(lab) + 3
        if n > page:
            # where the list is: a thumb down the right
            th = max(1, page * page // n)
            ty = (page - th) * pk["top"] // max(1, n - page)
            for k in range(page):
                fr.put(x0 + cw_ + 1, y + k, self.glyph("┃" if ty <= k < ty + th else "│", "|"), VIOLET if ty <= k < ty + th else mix(PANEL, BORDER, 0.6))
        # the button that leaves the page
        lab = " " + tr("Done") + " "
        self.button(fr, Row(["btn", "done", "Done", "", "primary"]), lab, x0 + max(0, (cw_ - width(lab) - 2) // 2), y0 + ch - 5, pk["btn"])
        by = y0 + ch - 3
        fr.put(x0, by, self.glyph("─", "-") * cw_, mix(PANEL, BORDER, 0.7))
        cr = view[cur] if 0 <= cur < n else None
        if pk["msg"]:
            fr.put(x0 + 1, by + 1, clip(tr(pk["msg"]), cw_ - 2), YELLOW)
        elif pk["btn"]:
            fr.put(x0 + 1, by + 1, clip(tr("Enter keeps these and goes back"), cw_ - 2), mix(CYAN, TEXT, 0.35))
        elif cr is not None and cr["kind"] == "a":
            arrows = "←→" if not self.term.safe else "left/right"
            if not cr["sel"]:
                say = tr("Enter picks this one")
            elif not self.pk_others(cr):
                say = tr("There's no other one to pick here")
            elif pk["open"] == cr["group"]:
                say = tr("Enter hides the others")
            else:
                say = tr("Enter shows the others, {} picks the next one" + A + arrows)
            fr.put(x0 + 1, by + 1, clip(say, cw_ - 2), mix(CYAN, TEXT, 0.35))
        else:
            keys = "/".join(m[0] for m in modes)
            pos = sum(1 for r in view[:cur + 1] if r["kind"] != "h")
            tot = sum(1 for r in view if r["kind"] != "h")
            fr.put(x0 + 1, by + 1, clip("%d/%d   %s" % (pos if n else 0, tot, tr("{} sets this one, {} all of them" + A + keys + A + keys.upper())), cw_ - 2), mix(CYAN, TEXT, 0.35))
        self.hints(fr, [("↑↓" if not self.term.safe else "up/down", "package"), ("←→" if not self.term.safe else "left/right", "change"), ("⏎" if not self.term.safe else "Enter", "change"), ("/", "find"), ("tab", "done"), ("esc", "back")])

    def draw_auth(self, fr):
        x0, y0, cw_, ch = self.area(fr)
        au, tr = self.au, self.tr
        cw2 = min(cw_, 72)
        x0 += (cw_ - cw2) // 2
        cw_ = cw2
        text = wrap(tr(au["text"]), cw_ - 2)
        need = 2 + len(text) + 1 + 3 + 1 + 5
        if need < ch:
            y0 += (ch - need) * 2 // 5
            ch = need
        self.window(fr, x0, y0, cw_, ch)
        y = y0 + self.head(fr, x0, y0, cw_, au["title"], "")
        for ln in text:
            fr.put(x0, y, ln, MUTED)
            y += 1
        y += 1
        bw = min(44, cw_)
        sx = 0
        if self.anim and self.now - au["shake"] < 0.35:
            sx = int(round(math.sin((self.now - au["shake"]) * 40) * 2 * (1 - (self.now - au["shake"]) / 0.35)))
        edge = RED if au["msg"] and not au["pw"] and au["bad"] else BORDER_HI
        fr.box(x0 + sx, y, bw, 3, edge, 0x0E0F11, self.term.safe)
        dots = self.glyph("•", "*") * min(len(au["pw"]), bw - 6)
        xx = fr.put(x0 + sx + 2, y + 1, dots, PINK, None, 1)
        if au["check"] is None and int((self.now - self.t0) * 2) % 2 == 0:
            fr.put(xx, y + 1, self.glyph("▏", "_"), TEXT)
        if not au["pw"] and au["check"] is None:
            fr.put(x0 + sx + 3, y + 1, clip(tr(au["title"] or "Your password"), bw - 6), DIM)
        y += 4
        if au["check"] is not None:
            sp = self.glyph("⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏", "|/-\\")
            fr.put(x0, y, sp[int((self.now - self.t0) * 12) % len(sp)] + " " + tr("Checking"), CYAN)
        elif au["msg"]:
            lines = wrap(tr(au["msg"]), cw_ - 2)[:3]
            for n, ln in enumerate(lines):
                fr.put(x0, y + n, ln, YELLOW if au["bad"] < 2 else RED)
            if au.get("said"):
                fr.put(x0, y + len(lines) + 1, clip("sudo: " + au["said"], cw_ - 2), DIM)
        self.hints(fr, [("⏎" if not self.term.safe else "Enter", "confirm"), ("esc", "back")])

    def draw_progress(self, fr):
        pg, tr = self.pg, self.tr
        x0, y0, cw_, ch = self.area(fr)
        self.read_log()
        self.watch_tty()
        target = self.progress_target()
        pg["shown"] += (target - pg["shown"]) * (0.25 if self.anim else 1.0)
        if abs(target - pg["shown"]) < 0.002:
            pg["shown"] = target
        frac = pg["shown"]
        done = pg["end"] is not None
        self.window(fr, x0, y0, cw_, ch)
        # the monolith, filling with light from the ground up
        sw = 13 if cw_ >= 80 else 9 if cw_ >= 64 else 7
        sh = max(5, min(22, ch - 8))
        show_slab = cw_ >= 56 and ch >= 14
        left = sw + 9 if show_slab else 0
        if show_slab:
            sx, sy = x0 + 3, y0 + max(1, (ch - sh - 3) // 2)
            self.slab(fr, sx, sy, sw, sh, frac, red=pg["fail"])
            pct = "%d%%" % int(round(frac * 100))
            fr.grad(sx + (sw - len(pct)) // 2, sy + sh + 2, pct, (RED, YELLOW) if pg["fail"] else GRAD)
            if self.anim and not done and random.random() < 0.25:
                self.sparks.append([sx + random.uniform(-1, sw + 1), sy + sh * (1 - frac) + 1, random.uniform(-0.05, 0.05), random.uniform(0.1, 0.3), self.now, random.uniform(1.0, 2.2), random.random()])
        x, w = x0 + left, cw_ - left
        if done and self.page is not None:
            # the finish page beside it
            self.form(fr, self.page, x, y0, w, ch, window=False)
            self.hints(fr, [("←→" if not self.term.safe else "left/right", "move"), ("⏎" if not self.term.safe else "Enter", "choose")])
            return
        y = y0
        fr.grad(x, y, clip(tr(pg["title"]), w - 8))
        el = int(self.now - pg["t0"])
        tm = "%d:%02d" % (el // 60, el % 60)
        fr.put(x + w - len(tm), y, tm, MUTED)
        y += 1
        # a thin bar under the title
        bw = w
        fill = frac * bw
        for i in range(bw):
            base = fr.rows[y][x + i][2] if x + i < fr.w else BG_TOP
            if i < int(fill):
                fr.put(x + i, y, self.glyph("━", "="), grad(GRAD, i / max(1, bw - 1)), None, 1)
            else:
                fr.put(x + i, y, self.glyph("─", "-"), mix(base, BORDER, 0.8))
        y += 2
        sp = self.glyph("⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏", "|/-\\")
        spin = sp[int((self.now - self.t0) * 12) % len(sp)]
        steps = pg["steps"]
        room = ch - 4 - 6
        # (more steps than fit: the ones around where it is)
        first = 0
        if len(steps) > room:
            ci = next((i for i, s in enumerate(steps) if s["st"] == "c"), len(steps) - 1)
            first = max(0, min(len(steps) - room, ci - room // 2))
        for s in steps[first:first + max(1, room)]:
            name = clip(tr(s["name"]), w - 12)
            if s["st"] == "d":
                fr.put(x + 1, y, self.glyph("✓", "+"), GREEN, None, 1)
                fr.put(x + 4, y, name, MUTED)
                d = int(s["dur"])
                tm = "%d:%02d" % (d // 60, d % 60)
                fr.put(x + w - len(tm), y, tm, DIM)
            elif s["st"] == "c":
                fr.put(x + 1, y, spin, PINK, None, 1)
                fr.grad(x + 4, y, name, (PINK, VIOLET))
                d = int(self.now - s["t"])
                tm = "%d:%02d" % (d // 60, d % 60)
                fr.put(x + w - len(tm), y, tm, CYAN)
            else:
                fr.put(x + 1, y, self.glyph("○", "o"), DIM)
                fr.put(x + 4, y, name, DIM)
            y += 1
        y += 1
        # what it's doing: the last of what the install prints
        lh = y0 + ch - y
        if lh >= 4:
            fr.box(x, y, w, lh, mix(PANEL, BORDER, 0.7), 0x0E0F11, self.term.safe)
            fr.put(x + 2, y, " " + tr("What it's doing") + " ", VIOLET)
            inner = lh - 2
            lines = pg["lines"][-inner:]
            if pg["wait"]:
                who = pg["wait"]
                msg = ("{} wants your password: type it (it stays hidden), then Enter" if who in ("sudo", "sudo-rs", "su", "doas", "run0", "pkexec") else "{} is waiting for an answer: type it, then Enter") + A + who
                lines = lines[-(inner - 1):] if inner > 1 else []
                fr.put(x + 2, y + lh - 2, clip(self.glyph("▲ ", "! ") + tr(msg), w - 4), YELLOW, None, 1)
            for n, ln in enumerate(lines):
                k = (n + 1) / max(1, len(lines))
                fr.put(x + 2, y + 1 + n, clip(ln, w - 4), mix(DIM, MUTED, k * k))
        if pg["log"]:
            fr.put(x0, fr.h - 2, clip(tr("Everything it prints: {}" + A + pg["log"].replace(os.path.expanduser("~"), "~", 1)), cw_), DIM)

    # ---- the loop ----------------------------------------------------------------------------
    def animating(self):
        if not self.anim:
            return False
        if self.mode in ("intro", "progress", "busy", "auth"):
            return True
        if self.old is not None or self.sparks or self.now - self.pulse < 0.3 or self.now - self.trans < 0.3:
            return True
        return not self.waiting

    def run(self):
        ppid = self.args.ppid
        self.term.enter()
        nxt = 0.0
        checked = 0.0
        try:
            while not self.quit:
                self.now = time.monotonic()
                fds = [self.req]
                if self.term.raw:
                    fds.append(self.term.fd)
                if self.ask is not None:
                    fds.append(self.ask)
                try:
                    r, _, _ = select.select(fds, [], [], max(0.0, min(0.25, nxt - self.now)))
                except InterruptedError:
                    r = []
                self.now = time.monotonic()
                if self.req in r:
                    self.read_requests()
                if self.ask is not None and self.ask in r:
                    self.ask_accept()
                self.ask_tick()
                if self.term.fd in r:
                    self.read_keys()
                elif self.keybuf == b"\x1b":
                    # (Esc by itself: nothing came after it)
                    self.keybuf = b""
                    self.key("esc")
                self.poll_auth()
                if self.now - checked > 0.5:
                    checked = self.now
                    if ppid and os.getppid() != ppid:
                        break
                if self.now >= nxt or self.term.resized or r:
                    self.draw()
                    nxt = self.now + (1 / 30 if self.animating() else 1 / 10 if self.anim and self.term.true else 1 / 4)
        finally:
            self.secret = None
            for conn, _ in self.pending:
                self.ask_give(conn, "")
            if self.ask is not None:
                try:
                    self.ask.close()
                    os.unlink(self.args.ask)
                except OSError:
                    pass
            self.term.leave()


def strip_codes(s):
    out, i, n = [], 0, len(s)
    while i < n:
        c = s[i]
        if c == "\x1b":
            i += 1
            if i < n and s[i] == "[":
                i += 1
                while i < n and not ("@" <= s[i] <= "~"):
                    i += 1
            elif i < n and s[i] == "]":
                while i < n and s[i] not in ("\x07",):
                    i += 1
            i += 1
            continue
        if ord(c) >= 32:
            out.append(c)
        i += 1
    return "".join(out)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--req", required=True)
    ap.add_argument("--rep", required=True)
    ap.add_argument("--i18n", default="")
    ap.add_argument("--shell-i18n", default="")
    ap.add_argument("--ppid", type=int, default=0)
    ap.add_argument("--ask", default="", help="a socket sudo's askpass program asks for the password at")
    args = ap.parse_args()
    try:
        app = App(args)
    except OSError as e:
        sys.stderr.write("tui: %s\n" % e)
        return 1
    app.run()
    return 0


if __name__ == "__main__":
    sys.exit(main())
