#!/usr/bin/env python3
"""Every shortcut that starts something, pressed on a real desktop running hidden.

    keys_press.py --vptr FILE --keymap FILE [--bedrock FILE] [desktop…]

Each desktop runs with no window on your screens (headless, or inside a headless mango), in a home
folder and a runtime folder made up for it, with a `monolith` that only writes down what it was asked.
The shortcuts Settings lists (keys.py) are pressed one after another with a test keyboard; what was
started is compared with what the list says. Then some are changed as Settings changes them, while
the desktop runs: the new keys have to work, the old ones not."""
import json
import os
import re
import shutil
import signal
import subprocess
import tempfile
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from keys_check import Desk, MODS, KEYS  # noqa: E402

CODES = {c: 2 + i for i, c in enumerate("1234567890")}
for start, row in ((16, "qwertyuiop"), (30, "asdfghjkl"), (44, "zxcvbnm")):
    CODES.update({c: start + i for i, c in enumerate(row)})
CODES.update({"minus": 12, "equal": 13, "bracketleft": 26, "bracketright": 27, "semicolon": 39, "apostrophe": 40, "grave": 41, "backslash": 43, "comma": 51, "period": 52, "slash": 53, "space": 57, "return": 28,
              "tab": 15, "escape": 1, "backspace": 14, "print": 99, "home": 102, "end": 107, "page_up": 104, "page_down": 109, "left": 105, "right": 106, "up": 103, "down": 108, "insert": 110, "delete": 111,
              "xf86audioraisevolume": 115, "xf86audiolowervolume": 114, "xf86audiomute": 113, "xf86audiomicmute": 190, "xf86audioplay": 172 - 8, "xf86audionext": 163, "xf86audioprev": 165, "xf86audiostop": 166,
              "xf86monbrightnessup": 225, "xf86monbrightnessdown": 224, "kp_end": 79, "kp_add": 78})
CODES.update({"f%d" % n: 58 + n for n in range(1, 11)})
CODES.update({"f11": 87, "f12": 88})
MOD = {"super": 125, "ctrl": 29, "alt": 56, "shift": 42}
WHEEL = {"wheelscrolldown": "wheel 1", "wheelscrollup": "wheel -1", "wheelscrollright": "hwheel 1", "wheelscrollleft": "hwheel -1"}


def opt(name, default=None):
    return sys.argv[sys.argv.index(name) + 1] if name in sys.argv else default


class Live(Desk):
    def __init__(self, name):
        super().__init__(name)
        # (a socket's path has room for about a hundred letters)
        self.rt = os.path.join(tempfile.gettempdir(), "kp-%s-%d" % (name[:6], os.getpid()))
        for d in (self.rt, os.path.dirname(self.mono)):
            os.makedirs(d, mode=0o700, exist_ok=True)
        self.log, self.procs = os.path.join(self.home, "asked"), []
        with open(self.mono, "w") as f:
            f.write('#!/bin/sh\necho "$*" >> %s\n' % self.log)
        os.chmod(self.mono, 0o755)
        open(self.log, "w").close()
        self.env.update(XDG_RUNTIME_DIR=self.rt, PATH=os.path.dirname(self.mono) + ":/usr/local/bin:/usr/bin:/bin", XDG_STATE_HOME=self.home + "/.local/state", XDG_CACHE_HOME=self.home + "/.cache", XDG_DATA_HOME=self.home + "/.local/share")

    def start(self, argv, **env):
        out = open(os.path.join(self.home, os.path.basename(argv[0]) + ".log"), "w")
        p = subprocess.Popen(argv, env=dict(self.env, **env), stdout=out, stderr=out, stdin=subprocess.DEVNULL, start_new_session=True)
        self.procs.append(p)
        return p

    def wait(self, what, pattern, secs=12):
        for _ in range(secs * 10):
            f = [x for x in sorted(os.listdir(self.rt)) if re.fullmatch(pattern, x)]
            if f:
                return f[0]
            time.sleep(0.1)
        raise SystemExit("%s: %s didn't come up: %s" % (self.name, what, open(self.home + "/" + self.procs[-1].args[0].split("/")[-1] + ".log").read()[-600:]))

    def begin(self):
        head = dict(WLR_BACKENDS="headless", WLR_LIBINPUT_NO_DEVICES="1", WLR_RENDERER="gles2")
        n = self.name
        if n in ("mango", "sway", "driftwm", "umbriel"):
            self.do("reset")
        if n == "sway":
            self.start(["sway", "-c", self.conf + "/sway/config"], **head)
            self.env["SWAYSOCK"] = self.rt + "/" + self.wait("sway", r"sway-ipc\..*\.sock")
            self.wl = self.wait("sway", r"wayland-\d+")
        elif n == "umbriel":
            self.start(["umbriel"], **head)
            s = self.wait("Umbriel", r"umbriel-.*\.sock")
            self.env["UMBRIEL_SOCKET"], self.wl = self.rt + "/" + s, s[8:-5]
        else:
            # (these need a desktop to be a window of: a mango with no keys of its own)
            self.put("parent/config.conf", "\n")
            self.start(["mango", "-c", self.conf + "/parent/config.conf"], **head)
            self.wait("the parent", r"wayland-0")
            inside = dict(WAYLAND_DISPLAY="wayland-0")
            if n == "mango":
                self.put("mango/config.conf", "source=%s/mango/monolith/keybinds.conf\n" % self.conf)
                first = os.listdir(self.rt)
                self.start(["mango", "-c", self.conf + "/mango/config.conf"], WLR_BACKENDS="wayland", **inside)
                for _ in range(100):
                    s = [x for x in os.listdir(self.rt) if x.startswith("mango-") and x not in first]
                    if s:
                        break
                    time.sleep(0.1)
                self.env["MANGO_INSTANCE_SIGNATURE"] = self.rt + "/" + s[0]
            elif n == "niri":
                with open(self.conf + "/niri/config.kdl", "a") as f:
                    f.write('input {\n    mod-key-nested "Super"\n}\n')
                self.start(["niri", "--config", self.conf + "/niri/config.kdl"], **inside)
                self.env["NIRI_SOCKET"] = self.rt + "/" + self.wait("niri", r"niri\..*\.sock")
            elif n.startswith("hyprland"):
                self.start(["Hyprland", "-c", self.conf + "/hypr/hyprland." + ("lua" if n == "hyprland" else "conf")], HYPRLAND_NO_CRASHREPORTER="1", **inside)
                self.wait("Hyprland", "hypr")
                for _ in range(100):
                    s = os.listdir(self.rt + "/hypr")
                    if s and os.path.exists("%s/hypr/%s/.socket.sock" % (self.rt, s[0])):
                        break
                    time.sleep(0.1)
                self.env["HYPRLAND_INSTANCE_SIGNATURE"] = s[0]
            elif n == "driftwm":
                self.start(["driftwm", "--backend", "winit"], **inside)
            elif n == "bedrock":
                self.rock = opt("--bedrock", "bedrock")
                self.rekey(False)
                self.start([self.rock, "--winit"], **inside)
            self.wl = self.wait(n, r"wayland-[1-9]\d*")
            if n == "bedrock":
                self.env["BEDROCK_SOCKET"] = "%s/bedrock-%s.sock" % (self.rt, self.wl)
        time.sleep(1.5)

    def rekey(self, live=True):
        subprocess.run(["python3", os.path.join(MODS, "bedrock_keys.py")], env=self.env, capture_output=True)
        if live:
            subprocess.run([self.rock, "msg", "reload-config"], env=self.env, capture_output=True)

    def press(self, keys):
        """Pressed in turn; what each started. (niri, Bedrock and mango give a test keyboard's keys straight to
        the window: pressed on the desktop they're a window of, they come as a real keyboard's do)"""
        text, sent = ["sleep 400", "move 900 500", "sleep 60", "keys 42", "sleep 60"], []
        for k in keys:
            *mods, last = k.lower().split("+")
            m = [MOD[x] for x in mods if x in MOD]
            if last in WHEEL:
                t = ["hold %d" % c for c in m] + [WHEEL[last]] + ["free %d" % c for c in reversed(m)]
            elif last in CODES:
                t = ["keys " + " ".join(str(c) for c in m + [CODES[last]])]
            else:
                continue
            sent.append(k)
            text += t + ["sleep 110"]
        before = len(open(self.log).read().splitlines())
        r = subprocess.run([opt("--vptr")], input="\n".join(text) + "\nsleep 300\n", text=True, capture_output=True, env=dict(self.env, WAYLAND_DISPLAY="wayland-0" if self.name in ("niri", "bedrock", "mango") else self.wl, VPTR_KEYMAP=opt("--keymap")), timeout=90)
        if r.returncode:
            self.say("the test keyboard: " + r.stderr[-300:])
        time.sleep(0.4)
        return sent, open(self.log).read().splitlines()[before:]

    def starts(self, k, g):
        """What a shortcut of the list asks monolith for, or None when it's the desktop's own doing."""
        m = re.search(r'monolith"?[ "]+([^)}{]*)', g["raw"])
        if not m or not re.search(r"spawn|exec", g["raw"]) or "niri msg" in g["raw"] or re.search(r'desk"? "?maximize', m.group(1)):
            return None
        return " ".join(re.sub(r'["\']|, *\{.*', " ", m.group(1)).split())

    def tell(self, want, got, what):
        """want: [(keys, what it should start)]"""
        left, miss = list(got), []
        for k, w in want:
            if w in left:
                left.remove(w)
            else:
                miss.append("%s (%s)" % (k, w))
        if miss:
            self.say("%s: nothing came of %s" % (what, ", ".join(miss)))
        if left:
            self.say("%s: not asked for: %s" % (what, left))

    def run(self):
        self.begin()
        groups = [g for g in self.list().values()]
        want = [(k["key"], self.starts(k, g)) for g in groups for k in g["keys"] if not k["fixed"] and self.starts(k, g)]
        # (Alt+Tab holds the keyboard while Alt is down; Bedrock does the wheel by itself)
        want = [w for w in want if w[1] and "alttab" not in w[1]]
        sent, got = self.press([k for k, _ in want])
        want = [w for w in want if w[0] in sent]
        self.tell(want, got, "as it comes")
        self.count = len(sent)
        # changed while it runs, as Settings does it
        some = [g for g in groups if g["keys"] and self.starts(None, g) and "alttab" not in self.starts(None, g)]
        news = ["Super+Ctrl+Shift+F9", "Super+Semicolon", "Super+Ctrl+Shift+WheelScrollDown", "Ctrl+Alt+Apostrophe", "Super+Alt+KP_End", "Super+Ctrl+Alt+Backslash", "Super+Alt+Insert"]
        if self.name in ("driftwm", "sway"):
            news = [n for n in news if "Wheel" not in n]
        some = some[2:2 + len(news)]
        olds = []
        for g, new in zip(some, news):
            old = next(k["key"] for k in g["keys"] if not k["fixed"])
            olds.append(old)
            self.do("change", old, new, "--replace")
        self.do("add", "Super+Alt+F8", json.dumps({"type": "app", "cmd": self.mono + " 'an app' of yours"}))
        if self.name == "bedrock":
            self.rekey()
        time.sleep(1.2)
        sent, got = self.press(news + ["Super+Alt+F8"])
        self.tell([(k, self.starts(None, g)) for g, k in zip(some, news)] + [("Super+Alt+F8", "an app of yours")], got, "after a change")
        _, got = self.press(olds)
        self.tell([], got, "the old keys")

    def end(self):
        for p in reversed(self.procs):
            for sig in (signal.SIGTERM, signal.SIGKILL):
                try:
                    os.killpg(p.pid, sig)
                    p.wait(3)
                    break
                except (OSError, subprocess.TimeoutExpired):
                    continue
        shutil.rmtree(self.rt, ignore_errors=True)
        if "KEEP" not in os.environ:
            shutil.rmtree(self.home, ignore_errors=True)


def main():
    names = [a for i, a in enumerate(sys.argv[1:], 1) if not a.startswith("--") and not sys.argv[i - 1].startswith("--")]
    bad = 0
    for n in names or ["bedrock", "niri", "mango", "sway", "umbriel", "driftwm", "hyprland"]:
        d = Live(n)
        try:
            d.run()
        except SystemExit as e:
            d.say(str(e))
        finally:
            d.end()
        print("%s: %s pressed%s" % (n, getattr(d, "count", 0), "" if d.bad else ", all fine"))
        for b in d.bad:
            print("   BAD", b[:900])
        bad += len(d.bad)
    return bad > 0


if __name__ == "__main__":
    sys.exit(main())
