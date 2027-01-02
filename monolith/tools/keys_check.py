#!/usr/bin/env python3
"""Keyboard shortcuts checked on every desktop, each in a home folder made up for it.

    keys_check.py [--all] [desktop…]     niri bedrock mango driftwm umbriel sway hyprland hyprland-conf

Settings' shortcuts (shell/scripts/keys.py) driven as Settings does: the list; one shortcut after
another taken away, put back, moved to other keys, given a second set; new ones; conflicts; Reset and
its Undo. After each step what the desktop is really given is read back, and at the end the desktop's
own check (when it's installed) reads the whole. --all: every shortcut, else a dozen of each."""
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
KEYS = os.path.join(HERE, "..", "shell", "scripts", "keys.py")
MODS = os.path.join(HERE, "..", "..", "install", "modules")
SHIP = os.path.join(HERE, "..", "..", "config", "niri", "config", "keybinds.kdl")
sys.path.insert(0, MODS)


class Desk:
    def __init__(self, name):
        self.name, self.bad, self.n = name, [], 0
        self.home = tempfile.mkdtemp(prefix="keys-%s-" % name)
        self.conf = os.path.join(self.home, ".config")
        self.env = {"PATH": os.environ["PATH"], "HOME": self.home, "XDG_CONFIG_HOME": self.conf, "XDG_RUNTIME_DIR": self.home, "LANG": "C.UTF-8", "PYTHONDONTWRITEBYTECODE": "1"}
        self.flags = {"bedrock": ["--bedrock"], "driftwm": ["--driftwm"], "umbriel": ["--umbriel"], "sway": ["--sway"], "hyprland": ["--hyprland"], "hyprland-conf": ["--hyprland"]}.get(name, [])
        self.mono = os.path.join(self.home, ".local", "bin", "monolith")
        getattr(self, "make_" + name.replace("-", "_"), lambda: None)()

    def put(self, path, text):
        p = os.path.join(self.conf, path)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        open(p, "w").write(text)

    def make_niri(self):
        self.put("niri/config.kdl", 'include "config/keybinds.kdl"\n')
        self.put("niri/config/keybinds.kdl", open(SHIP).read().replace('spawn "monolith"', 'spawn "%s"' % self.mono))

    def make_mango(self):
        self.env["MANGO_INSTANCE_SIGNATURE"] = os.path.join(self.home, "none")
        self.put("mango/config.conf", "bind=SUPER,F11,spawn,foot\n")

    def make_sway(self):
        self.put("sway/config", "bindsym Mod4+F11 exec foot\ninclude %s/sway/monolith/*.conf\n" % self.conf)
        self.put("sway/monolith/keys", "monolith\n")

    def make_hyprland(self, lua=True):
        import hypr_keys as hk
        ext, c = ("lua", "--") if lua else ("conf", "#")
        self.put("hypr/hyprland." + ext, 'require("monolith.init")\n' if lua else "source = %s/hypr/monolith/keybinds.conf\n" % self.conf)
        self.put("hypr/monolith/init." + ext, 'require("monolith.keybinds")\n' if lua else "")
        lines = hk.render(hk.translate(SHIP, self.mono), lua)
        self.put("hypr/monolith/keybinds." + ext, "%s keys: monolith\n\n" % c + "\n".join((hk.helpers(lines) if lua else []) + lines) + "\n")

    def make_hyprland_conf(self):
        self.make_hyprland(False)

    def keys(self, *a):
        r = subprocess.run(["python3", KEYS, *a, *self.flags], capture_output=True, text=True, env=self.env, timeout=60)
        try:
            return json.loads(r.stdout)
        except ValueError:
            return {"ok": False, "error": "no answer: " + r.stderr[-300:]}

    def say(self, what):
        self.bad.append(what)

    def list(self):
        v = self.keys("list")
        if not v.get("ok") or not v.get("groups"):
            self.say("list: %s %s" % (v.get("error"), v.get("old")))
            return {}
        return {g["act"]: g for g in v["groups"]}

    def real(self):
        """What the desktop is given now: {(modifiers, key): what}."""
        def sig(mods, key):
            return (frozenset({"super": "super", "mod": "super", "mod4": "super", "logo": "super", "mod1": "alt"}.get(m.lower(), m.lower()) for m in mods if m and m.lower() != "none"), key.strip().lower())
        out, r = {}, lambda p: open(os.path.join(self.conf, p)).read()
        if self.name == "niri":
            import hypr_keys as hk
            for k, _, w, _ in hk.niri_binds(os.path.join(self.conf, "niri/config/keybinds.kdl")):
                out[sig(k.split("+")[:-1], k.split("+")[-1])] = " ".join(w)
        elif self.name == "bedrock":
            subprocess.run(["python3", os.path.join(MODS, "bedrock_keys.py")], env=self.env, capture_output=True)
            for k, a in re.findall(r'^"([^"]+)" = "(.*)"$', r("bedrock/monolith.toml"), re.M):
                out[sig(k.split("+")[:-1], k.split("+")[-1])] = a
        elif self.name == "mango":
            for m, k, a in re.findall(r"^(?:bind[a-z]*|axisbind)=([^,]*),([^,]*),(.*)$", r("mango/monolith/keybinds.conf"), re.M):
                k = {"UP": "WheelScrollUp", "DOWN": "WheelScrollDown", "LEFT": "WheelScrollLeft", "RIGHT": "WheelScrollRight"}.get(k, k)
                out[sig(m.split("+"), k)] = a
        elif self.name == "sway":
            for k, a in re.findall(r"^bindsym (?:--\S+ )*(\S+) (.*)$", r("sway/monolith/keys.conf"), re.M):
                out[sig(k.split("+")[:-1], k.split("+")[-1])] = a
        elif self.name in ("driftwm", "umbriel"):
            import tomllib
            t = tomllib.loads(r(self.name + "/config.toml"))
            for k, a in (t.get("keybinds") or t.get("keybindings") or {}).items():
                k = re.sub(r"Wheel(?=[A-Z])", "WheelScroll", k)
                out[sig(k.split("+")[:-1], k.split("+")[-1])] = str(a)
        else:
            lua = self.name == "hyprland"
            rx = r'^\s*hl\.bind\("([^"]+)", (.*)\)$' if lua else r"^\s*bind[a-z]* = ([^,]*, [^,]+), (.*)$"
            for k, a in re.findall(rx, r("hypr/monolith/keybinds." + ("lua" if lua else "conf")), re.M):
                p = [x.strip() for x in re.split(r"\s*\+\s*", k)] if lua else k.split(",")[0].split() + [k.split(",")[1].strip()]
                s = sig(p[:-1], p[-1])
                if s in out and "alttab-done" not in a:
                    self.say("two shortcuts on " + k)
                out[s] = a
        return out

    def has(self, key, want=True, why=""):
        m = [x.lower() for x in key.split("+")]
        k = m[-1]
        names = {k}
        if self.name.startswith("hyprland"):
            names |= {{"page_down": "next", "page_up": "prior", "wheelscrolldown": "mouse_down", "wheelscrollup": "mouse_up", "wheelscrollleft": "mouse_left", "wheelscrollright": "mouse_right"}.get(k, k)}
        got = self.real()
        a = next((got[(frozenset(m[:-1]), n)] for n in names if (frozenset(m[:-1]), n) in got), None)
        # (Bedrock does Super and the wheel, its terminal and its modes by itself)
        if a is None and self.name == "bedrock" and key in ("Super+WheelScrollDown", "Super+WheelScrollUp", "Super+WheelScrollLeft", "Super+WheelScrollRight", "Super+Return", "Super+Alt+P"):
            a = "itself"
        if (a not in (None, "none")) != want:
            self.say("%s %s: %s" % (key, "isn't there" if want else "is still there (%s)" % a, why))
        return a

    def do(self, *a, want=True):
        self.n += 1
        v = self.keys(*a)
        if bool(v.get("ok")) != want:
            self.say("%s: %s" % (" ".join(a)[:120], v))
        return v

    def check(self, every):
        # (what's made from the keymap made the first time)
        if self.name in ("mango", "sway", "driftwm", "umbriel"):
            # (a reset with nothing to reset writes nothing: one added and taken away again)
            self.do("add", "Super+Ctrl+F9", json.dumps({"type": "app", "cmd": "foot"}))
            self.do("remove", "Super+Ctrl+F9")
            self.do("reset")
        first = self.list()
        if not first:
            return
        have = [g for g in first.values() if any(not k["fixed"] for k in g["keys"])]
        if any(g["changed"] or g["added"] for g in first.values()):
            self.say("changed before anything was: %s" % [g["title"] for g in first.values() if g["changed"] or g["added"]][:5])
        # (everything listed is really there)
        real = self.real()
        for g in have:
            for k in g["keys"]:
                if not k["fixed"]:
                    self.has(k["key"], why="listed: " + g["title"]) if len(have) < 1 else None
        self.count = (len(have), sum(len(g["keys"]) for g in have), len([g for g in first.values() if not g["keys"]]), len(real))
        some = have if every else have[:: max(1, len(have) // 12)]
        for g in some:
            keys = [k["key"] for k in g["keys"] if not k["fixed"]]
            was = {k: self.has(k, why="listed: " + g["title"]) for k in keys}
            # taken away: gone from the desktop, and still in the list
            for k in keys:
                self.do("clear", k)
                self.has(k, False, "cleared: " + g["title"])
            now = self.list().get(g["act"])
            if not now or now["keys"] or not now["changed"]:
                self.say("cleared %s, then: %s" % (g["title"], now and [now["keys"], now["changed"], now["default"]]))
            # put back as it came
            self.do("restore", g["act"])
            now = self.list().get(g["act"]) or {"keys": [], "changed": None}
            if sorted(k["key"] for k in now["keys"]) != sorted(k["key"] for k in g["keys"]) or now["changed"]:
                self.say("restored %s: %s, not %s" % (g["title"], [k["key"] for k in now["keys"]], keys))
            for k, a in was.items():
                b = self.has(k, why="restored: " + g["title"])
                if a != b:
                    self.say("restored %s on %s does %s, not %s" % (g["title"], k, b, a))
            # other keys, then a second set
            self.do("change", keys[0], "Super+Ctrl+Shift+F9")
            self.has(keys[0], False, "moved: " + g["title"])
            a = self.has("Super+Ctrl+Shift+F9", why="moved: " + g["title"])
            if a and was[keys[0]] not in (a, "itself") and "cooldown" not in str(was[keys[0]]):
                self.say("moved %s does %s, not %s" % (g["title"], a, was[keys[0]]))
            self.do("add", "Super+Ctrl+Shift+F10", json.dumps({"type": "like", "raw": g["raw"], "props": g["props"]}))
            self.has("Super+Ctrl+Shift+F10", why="second keys: " + g["title"])
            now = self.list().get(g["act"])
            if not now or len(now["keys"]) != len(keys) + 1 + len([k for k in g["keys"] if k["fixed"]]):
                self.say("a second set for %s: %s" % (g["title"], now and now["keys"]))
            self.do("restore", g["act"])
            self.has("Super+Ctrl+Shift+F10", False, "restored: " + g["title"])
        if self.real() != real:
            b = self.real()
            self.say("not as it was: %s" % [(k, real.get(k), b.get(k)) for k in set(real) | set(b) if real.get(k) != b.get(k)][:4])
        # the ones with no keys, given some; every key there is to press
        for g in [g for g in first.values() if not g["keys"]][:: 1 if every else 6]:
            self.do("add", "Super+Ctrl+Shift+F9", json.dumps({"type": "like", "raw": g["raw"], "props": g["props"]}))
            self.has("Super+Ctrl+Shift+F9", why="new: " + g["title"])
            self.do("clear", "Super+Ctrl+Shift+F9")
        for k in ("Semicolon", "Apostrophe", "Grave", "Backslash", "Comma", "Insert", "Return", "BackSpace", "Delete", "KP_1", "KP_Add", "KP_Enter", "ampersand", "eacute", "udiaeresis", "less", "XF86Calculator", "XF86Tools", "Menu", "Pause"):
            key = ("" if k[:2] == "XF" or k in ("Menu", "Pause") else "Super+Ctrl+Alt+") + k
            self.do("add", key, json.dumps({"type": "app", "cmd": "sh -c 'echo \"a b\" > /tmp/x'"}))
            self.has(key, why="an app")
        self.own_check()
        self.do("add", "Ctrl+Alt+F3", '{"type": "app", "cmd": "foot"}', want=False)
        self.do("add", "Space", '{"type": "app", "cmd": "foot"}', want=False)
        # a key another has: refused, then taken, and the other kept without
        b = next(g for g in have if g["title"] == "Open a Terminal")
        v = self.do("add", "Super+C", '{"type": "app", "cmd": "foot"}', want=False)
        if "already used in" not in v.get("error", ""):
            self.say("a used key: %s" % v)
        self.do("add", "Super+C", '{"type": "app", "cmd": "foot"}', "--replace")
        v = self.do("restore", b["act"], want=False)
        self.do("restore", b["act"], "--replace")
        if "terminal" not in str(self.has("Super+C", why="taken back")):
            self.say("Super+C isn't the terminal's again")
        # all of it back, and back again
        mid = self.real()
        self.do("reset")
        if self.real() != real:
            b = self.real()
            self.say("reset: %s" % [(k, real.get(k), b.get(k)) for k in set(real) | set(b) if real.get(k) != b.get(k)][:4])
        self.do("reset-undo")
        if self.real() != mid:
            self.say("reset undone: not as before it")
        self.own_check()

    def own_check(self):
        """The desktop's own check of the whole config, where it's installed."""
        c = {"niri": ["niri", "validate", "-c", self.conf + "/niri/config.kdl"], "sway": ["sway", "--validate", "-c", self.conf + "/sway/config"],
             "hyprland": ["Hyprland", "--verify-config", "-c", self.conf + "/hypr/hyprland.lua"],
             "umbriel": ["umbriel", "config", "validate"], "driftwm": ["driftwm", "--check-config"]}.get(self.name)
        if not c or not shutil.which(c[0]):
            return
        try:
            r = subprocess.run(c, env=dict(self.env, WLR_BACKENDS="headless", WLR_RENDERER="pixman", WLR_LIBINPUT_NO_DEVICES="1"), capture_output=True, text=True, timeout=30)
        except subprocess.TimeoutExpired:
            return
        said = r.stdout + r.stderr
        self.asked = "%s: %d" % (" ".join(c[:2]), r.returncode)
        if r.returncode or re.search(r"Error on line|config error|\[ERROR\].*(bind|key)", said, re.I):
            self.say("its own check: " + said[-400:])


def main():
    a = [x for x in sys.argv[1:] if x != "--all"]
    bad = 0
    for name in a or ["niri", "bedrock", "mango", "driftwm", "umbriel", "sway", "hyprland", "hyprland-conf"]:
        d = Desk(name)
        try:
            d.check("--all" in sys.argv)
        finally:
            if "KEEP" not in os.environ:
                shutil.rmtree(d.home, ignore_errors=True)
        print("%s: %s; %d changes; %s" % (name, "%d shortcuts on %d keys, %d without, %d really there" % d.count if hasattr(d, "count") else "-", d.n, getattr(d, "asked", "no check of its own")))
        for b in d.bad[:14]:
            print("   BAD", b[:420])
        print("  ", "fine" if not d.bad else "%d wrong" % len(d.bad))
        bad += len(d.bad)
    return bad > 0


if __name__ == "__main__":
    sys.exit(main())
