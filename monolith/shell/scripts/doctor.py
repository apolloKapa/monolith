#!/usr/bin/env python3
"""monolith doctor: is everything Monolith needs here and working, and what's broken put right.

  monolith doctor                 look, say what's wrong, and ask before repairing it
  monolith doctor --check         only look
  monolith doctor --repair [ID…]  repair what can be (those, or everything), nothing asked
  monolith doctor --report FILE   what was found, for a bug report (your name and folders left out)
  monolith doctor --json          for Settings → General → System check

How it goes about it: every look has a time limit, and one that can't tell says nothing instead of
guessing. A repair counts only when the same look finds it fixed afterwards. Nothing runs as root:
what needs your password is written out for you. Whatever's replaced is kept beside it.
Works on any of the desktops, with the shell running or not, with systemd or without.
"""
import glob, json, os, re, shutil, signal, socket, subprocess, sys, threading, time

HOME = os.path.expanduser("~")
ENV = os.environ
def base(var, d): return ENV.get(var) or os.path.join(HOME, d)
CONFIG, STATE, DATA, CACHE = base("XDG_CONFIG_HOME", ".config"), base("XDG_STATE_HOME", ".local/state") + "/monolith", base("XDG_DATA_HOME", ".local/share"), base("XDG_CACHE_HOME", ".cache")
SETTINGS = HOME + "/.config/monolith/next.json"
HERE = os.path.dirname(os.path.dirname(os.path.dirname(os.path.realpath(__file__))))
CMD = HERE + "/bin/monolith"
LAST, IGNORED = STATE + "/doctor.json", STATE + "/doctor-ignored.json"
LINUX = sys.platform.startswith("linux")
SYSTEMD = os.path.isdir("/run/systemd/system")

def runtime():
    d = ENV.get("XDG_RUNTIME_DIR")
    return d if d and os.path.isdir(d) else None

def run(cmd, t=5, **kw):
    """(code, output); code None: it isn't here, or took too long"""
    try:
        p = subprocess.Popen(cmd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, start_new_session=True, **kw)
    except OSError:
        return None, ""
    try:
        out, _ = p.communicate(timeout=t)
        return p.returncode, out.decode("utf-8", "replace")
    except subprocess.TimeoutExpired:
        try: os.killpg(p.pid, signal.SIGKILL)
        except OSError: pass
        try: p.communicate(timeout=1)
        except Exception: pass
        return None, "took too long"

def has(x): return shutil.which(x) is not None
def pids(name):
    c, o = run(["pgrep", "-u", str(os.getuid()), "-x", name[:15]])
    return [int(x) for x in o.split() if x.isdigit()] if c == 0 else []
def bus(): return bool(ENV.get("DBUS_SESSION_BUS_ADDRESS")) or bool(runtime() and os.path.exists(runtime() + "/bus"))
def owner(name):
    """the process that holds a name on the session bus: its pid, 0 when nobody does, None: can't tell"""
    if not bus() or not has("dbus-send"): return None
    c, o = run(["dbus-send", "--session", "--print-reply", "--reply-timeout=2500", "--dest=org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus.GetConnectionUnixProcessID", "string:" + name])
    if c == 0:
        m = re.search(r"uint32 (\d+)", o)
        return int(m.group(1)) if m else None
    return 0 if "NameHasNoOwner" in o or "Could not get" in o else None
def comm(pid):
    c, o = run(["ps", "-o", "comm=", "-p", str(pid)])
    return os.path.basename(o.strip()) if c == 0 else ""
def desktop():
    # (Bedrock answers as Umbriel does: asked first)
    if ENV.get("HYPRLAND_INSTANCE_SIGNATURE"): return "hyprland"
    if ENV.get("NIRI_SOCKET"): return "niri"
    if ENV.get("MANGO_INSTANCE_SIGNATURE"): return "mango"
    n = ENV.get("XDG_CURRENT_DESKTOP", "").lower().split(":")
    if ENV.get("DRIFTWM_SOCKET") or "driftwm" in n: return "driftwm"
    if ENV.get("SWAYSOCK"): return "sway"
    if ENV.get("BEDROCK_SOCKET") or "bedrock" in n: return "bedrock"
    if ENV.get("UMBRIEL_SOCKET") or "umbriel" in n: return "umbriel"
    return ""
NAMES = {"hyprland": "Hyprland", "niri": "niri", "mango": "mango", "driftwm": "DriftWM", "sway": "Sway", "bedrock": "Bedrock", "umbriel": "Umbriel"}

# ── what a look comes back with ──
# ok: fine · fix: broken, and it can be repaired here · you: it needs a step of yours ·
# note: worth knowing, nothing's wrong · skip: can't tell, or not for this computer
def ok(d="", *a): return ("ok", d, a, None)
def fix(d, *a): return ("fix", d, a, None)
def you(d, *a, step=None): return ("you", d, a, step)
def note(d, *a, step=None): return ("note", d, a, step)
SKIP = ("skip", "", (), None)

def ask_shell(what, t=4):
    """the shell's own answer (its main loop gives it, so it proves that one's alive)"""
    r = runtime()
    for d in [r, "/tmp/monolith-%d" % os.getuid()]:
        if not d: continue
        try:
            s = socket.socket(socket.AF_UNIX); s.settimeout(t); s.connect(d + "/monolith-native.sock")
            s.sendall(what.encode()); s.shutdown(socket.SHUT_WR)
            out = b""
            while True:
                b = s.recv(65536)
                if not b: break
                out += b
            # (one from before this version closes without a word: it's old, not stuck)
            return json.loads(out) if out.strip() else {}
        except (OSError, ValueError): continue
    return None

# ── the shell ──
def c_shell():
    p = pids("monolith-bar")
    if not desktop(): return SKIP
    if not p: return fix("The shell isn't running: no bar, no menus, no notifications")
    h = ask_shell("health")
    if h is None:
        return fix("The shell is running but doesn't answer")
    if not h: return ok()
    if h.get("safe"): return fix("It's in safe mode: it kept stopping with your settings, so it runs with its own. Yours are untouched")
    return ok("It answers, up for {}", ago(h.get("up", 0)))
def exe_gone(pid):
    try: return os.readlink("/proc/%d/exe" % pid).endswith(" (deleted)")
    except OSError: return False
def ago(s):
    s = int(s)
    return "%d min" % max(1, s // 60) if s < 3600 else "%d h" % (s // 3600) if s < 172800 else "%d d" % (s // 86400)
def restart_shell():
    run([CMD, "restart"], 25)
    for _ in range(40):
        if ask_shell("health", 1): return
        time.sleep(0.25)
def c_old():
    p = pids("monolith-bar")
    if not p or not LINUX: return SKIP
    return fix("Monolith was updated, but the one from before is still running") if any(exe_gone(x) for x in p) else ok()
def c_twice():
    if not LINUX: return SKIP
    by = {}
    for x in pids("monolith-bar"):
        try:
            e = open("/proc/%d/environ" % x, "rb").read().split(b"\0"); a = open("/proc/%d/cmdline" % x, "rb").read().split(b"\0")
        except OSError: continue
        # (a helper of its own has arguments: the shell has none)
        if len([y for y in a if y]) > 1: continue
        w = next((y for y in e if y.startswith(b"WAYLAND_DISPLAY=")), b"") + next((y for y in e if y.startswith(b"XDG_RUNTIME_DIR=")), b"")
        by[w] = by.get(w, 0) + 1
    n = max(by.values(), default=0)
    if n == 0: return SKIP
    return fix("{} of them run at once: two bars, everything twice", n) if n > 1 else ok()
def c_crashes():
    try: t = open(STATE + "/shell.log", errors="replace").read()[-300000:]
    except OSError: return SKIP
    now, n, why = time.time(), 0, ""
    for m in re.finditer(r"^--- stopped with code (\d+) at (\S+ \S+)$", t, re.M):
        try: at = time.mktime(time.strptime(m.group(2), "%Y-%m-%d %H:%M:%S"))
        except ValueError: continue
        # (75: the desktop itself went. Not the shell's doing)
        if m.group(1) in ("75", "143", "137") or now - at > 86400: continue
        n += 1
        b = re.findall(r"panicked at ([^\n]+)\n([^\n]*)", t[max(0, m.start() - 4000):m.start()])
        if b: why = (b[-1][0].split("/")[-1] + " " + b[-1][1]).strip()[:140]
    if n == 0: return ok("None in the last day")
    if n == 1: return note("It stopped by itself once in the last day, and was started again. {}", why, step="monolith doctor --report ~/monolith-report.txt")
    if why: return note("It stopped by itself {} times in the last day, and was started again. The last time: {}", n, why, step="monolith doctor --report ~/monolith-report.txt")
    return note("It stopped by itself {} times in the last day, and was started again", n, step="monolith doctor --report ~/monolith-report.txt")

# ── its files ──
def parse(f):
    try: return isinstance(json.load(open(f)), dict)
    except (OSError, ValueError): return False
def copies(): return sorted(glob.glob(STATE + "/settings/*.json"), reverse=True)
def c_settings():
    if not os.path.exists(SETTINGS): return ok("Everything as it comes")
    if parse(SETTINGS): return ok()
    return fix("The settings file can't be read, so everything's as it comes. A copy from {} is kept", os.path.basename(copies()[0])[:10]) if any(map(parse, copies())) else fix("The settings file can't be read, so everything's as it comes. It's set aside, and Monolith starts a new one")
def f_settings():
    os.replace(SETTINGS, SETTINGS + ".broken-" + time.strftime("%Y%m%d-%H%M%S"))
    for c in copies():
        if parse(c):
            shutil.copyfile(c, SETTINGS + ".tmp"); os.chmod(SETTINGS + ".tmp", 0o600); os.replace(SETTINGS + ".tmp", SETTINGS)
            return
def c_write():
    bad = [d for d in (os.path.dirname(SETTINGS), STATE) if os.path.isdir(d) and not os.access(d, os.W_OK | os.X_OK)]
    if os.path.exists(SETTINGS) and not os.access(SETTINGS, os.R_OK | os.W_OK) and not os.path.islink(SETTINGS): bad.append(SETTINGS)
    if not bad: return ok()
    return you("{} can't be written, so nothing you change is kept", tidy(bad[0]), step="sudo chown -R \"$(id -un)\" " + " ".join(tidy(b) for b in bad))
def c_files():
    if HERE.startswith("/nix/") or os.path.isdir(HERE + "/native/bar"): return SKIP
    need = ["version.txt", "bin/monolith", "install/install.sh", "shell/scripts/keys.py", "shell/scripts/relay.sh", "shell/scripts/login_sync.py", "shell/scripts/updates.sh", "shell/i18n"]
    gone = [f for f in need if not os.path.exists(os.path.join(HERE, f))]
    if not os.access(HOME + "/.local/bin/monolith-bar", os.X_OK) and not has("monolith-bar"): gone.append("monolith-bar")
    if gone: return you("Missing: {}", ", ".join(gone[:4]), step="monolith install --update")
    return ok("Monolith {}", open(HERE + "/version.txt").read().strip())
def c_command():
    if has("monolith"): return ok()
    return you("Your shell doesn't find the monolith command: ~/.local/bin isn't on its PATH", step="echo 'export PATH=\"$HOME/.local/bin:$PATH\"' >> ~/.profile")
def c_space():
    try: v = os.statvfs(HOME)
    except OSError: return SKIP
    free = v.f_bavail * v.f_frsize
    if v.f_blocks == 0: return SKIP
    if free < 512 << 20: return you("Only {} MB left in your home folder: settings and pictures can't be saved when it's full", free >> 20, step="monolith settings about")
    if v.f_favail == 0 and v.f_files > 0: return you("Your home folder has no room for another file (its file count is used up)", step="df -i ~")
    return ok("{} GB free", round(free / (1 << 30), 1))
def c_runtime():
    r = ENV.get("XDG_RUNTIME_DIR")
    if not r: return you("This session has no folder of its own (XDG_RUNTIME_DIR isn't set): sound, screen sharing and the switch between desktops need it. A login through elogind, seatd's turnstile or systemd makes one")
    try: s = os.stat(r)
    except OSError: return you("The session's folder {} isn't there", r)
    if s.st_uid != os.getuid(): return you("The session's folder {} belongs to someone else", r)
    if not os.access(r, os.W_OK): return you("The session's folder {} can't be written", r)
    return ok()

# ── the desktop ──
def first_err(o):
    l = [re.sub(r"\x1b\[[0-9;]*m", "", x).strip(" ×╭│╰─·") for x in o.splitlines()]
    l = [x for x in l if x]
    return next((x for x in l if re.search(r"error|unknown|invalid|expected|unexpected|failed", x, re.I)), l[0] if l else "")[:200]
def c_config():
    d = desktop()
    if d == "niri":
        c, o = run(["niri", "validate"], 6)
        if c is None: return SKIP
        if c != 0: return you("niri refuses its config, so it runs with an older one or its own: {}", first_err(o), step="niri validate")
        return ok("niri reads all of it")
    if d == "hyprland":
        c, o = run(["hyprctl", "configerrors"])
        if c != 0: return SKIP
        o = o.strip()
        if o and "no errors" not in o.lower(): return you("Hyprland found a mistake in its config: {}", first_err(o), step="hyprctl configerrors")
        return ok("Hyprland reads all of it")
    if d == "sway":
        f = CONFIG + "/sway/config"
        if not os.path.exists(f): return SKIP
        c, o = run(["sway", "-C", "-c", f], 6)
        if c is None: return SKIP
        if c != 0: return you("Sway found a mistake in its config: {}", first_err(o), step="sway -C")
        return ok("Sway reads all of it")
    return SKIP
def c_autostart():
    d = desktop()
    if not d: return SKIP
    c, o = run([CMD, "new", "wm", "--list"], 12)
    st = {l.split("\t")[0]: l.split("\t")[1].strip() for l in o.splitlines() if "\t" in l} if c == 0 else {}
    if d not in st: return SKIP
    if st[d] == "set up": return ok("{} starts Monolith at login", NAMES[d])
    return you("{} doesn't start Monolith at login", NAMES[d], step="monolith new wm " + d)
OTHERS = ["waybar", "quickshell", "qs", "ags", "gjs", "eww", "polybar", "swaybar", "hyprpanel", "dms", "noctalia-shell", "ironbar", "sfwbar", "yambar"]
DAEMONS = ["mako", "dunst", "swaync", "fnott", "wired"]
def c_notes():
    if not desktop() or not pids("monolith-bar"): return SKIP
    p = owner("org.freedesktop.Notifications")
    if p is None: return SKIP
    n = comm(p) if p else ""
    if p and n == "monolith-bar": return ok("Monolith shows them")
    if n in DAEMONS: return fix("{} shows them instead of Monolith", n)
    if p: return note("{} shows them instead of Monolith", n or p)
    return fix("Nothing shows them: apps that send one may wait for an answer")
def f_notes():
    p = owner("org.freedesktop.Notifications")
    if p and comm(p) in DAEMONS:
        # (its own service would start it again)
        if SYSTEMD: run(["systemctl", "--user", "stop", comm(p) + ".service"])
        try: os.kill(p, signal.SIGTERM)
        except OSError: pass
        time.sleep(0.5)
    restart_shell()
def c_others():
    if not desktop(): return SKIP
    on = []
    for x in OTHERS:
        for p in pids(x):
            if x in ("gjs", "qs", "quickshell"):
                c, o = run(["ps", "-o", "args=", "-p", str(p)])
                if x == "gjs" and "ags" not in o: continue
            on.append(x); break
    if not on: return ok("None")
    return note("{} is running too: its bar and Monolith's share the screen", ", ".join(on), step="monolith new wm " + desktop())
def c_env():
    # (only systemd says what programs started for you are given)
    if not SYSTEMD or not ENV.get("WAYLAND_DISPLAY"): return SKIP
    c, o = run(["systemctl", "--user", "show-environment"])
    if c != 0: return SKIP
    e = dict(l.split("=", 1) for l in o.splitlines() if "=" in l)
    off = [k for k in ("WAYLAND_DISPLAY", "XDG_CURRENT_DESKTOP") if ENV.get(k) and e.get(k) != ENV[k]]
    return fix("Programs started in the background don't know this desktop ({}): file dialogs and screen sharing fail", ", ".join(off)) if off else ok()
def f_env():
    v = [k for k in ("WAYLAND_DISPLAY", "DISPLAY", "XDG_CURRENT_DESKTOP", "XDG_SESSION_TYPE", "NIRI_SOCKET", "HYPRLAND_INSTANCE_SIGNATURE", "SWAYSOCK", "MANGO_INSTANCE_SIGNATURE", "BEDROCK_SOCKET", "UMBRIEL_SOCKET") if ENV.get(k)]
    run(["dbus-update-activation-environment", "--systemd"] + v)
    f_portal()

# ── portals: file dialogs, screen sharing, Flatpak apps ──
def portal_there():
    return any(os.path.exists(d + "/dbus-1/services/org.freedesktop.portal.Desktop.service") for d in (ENV.get("XDG_DATA_DIRS") or "/usr/local/share:/usr/share").split(":") + ["/usr/share", "/usr/local/share", "/run/current-system/sw/share"])
def c_portal():
    if not desktop() or not bus() or not has("dbus-send"): return SKIP
    if not portal_there(): return note("xdg-desktop-portal isn't installed: no screen sharing, and Flatpak apps can't open files")
    c, o = run(["dbus-send", "--session", "--print-reply", "--reply-timeout=12000", "--dest=org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", "org.freedesktop.DBus.Properties.Get", "string:org.freedesktop.portal.ScreenCast", "string:AvailableSourceTypes"], 14)
    if c == 0:
        m = re.search(r"uint32 (\d+)", o)
        if m and int(m.group(1)) == 0: return fix("The screen sharing part runs, but offers nothing to share")
        return ok("Screens can be shared")
    if c is None or "NoReply" in o or "did not receive a reply" in o.lower(): return fix("The part behind file dialogs and screen sharing doesn't answer: apps start slowly or not at all")
    if "UnknownInterface" in o or "InvalidArgs" in o or "No such interface" in o: return fix("The screen sharing part isn't loaded for this desktop")
    return fix("The part behind file dialogs and screen sharing didn't start")
def f_portal():
    if SYSTEMD:
        c, o = run(["systemctl", "--user", "list-units", "--plain", "--no-legend", "--state=active,failed,activating", "xdg-desktop-portal*"])
        u = [l.split()[0] for l in o.splitlines() if l.split() and l.split()[0].startswith("xdg-desktop-portal")]
        # (the parts first, the one that asks them after)
        u.sort(key=lambda x: x == "xdg-desktop-portal.service")
        run(["systemctl", "--user", "reset-failed"] + u)
        run(["systemctl", "--user", "restart"] + (u or ["xdg-desktop-portal.service"]), 30)
    else:
        for n in ("xdg-desktop-portal",):
            c, o = run(["pgrep", "-u", str(os.getuid()), "-f", r"(^|/)xdg-desktop-portal(-[a-z]+)?( |$)"])
            for p in o.split():
                try: os.kill(int(p), signal.SIGTERM)
                except (OSError, ValueError): pass
        time.sleep(0.6)
def c_docs():
    r = runtime()
    if not r or not has("flatpak") or not LINUX: return SKIP
    mounted = any(l.split()[1] == r + "/doc" for l in open("/proc/self/mounts") if len(l.split()) > 1)
    p = owner("org.freedesktop.portal.Documents")
    if p is None: return SKIP
    # (nobody asked for it yet: it starts with the first Flatpak app)
    if p == 0 and not mounted: return ok()
    c, _ = run(["ls", r + "/doc"], 3)
    if mounted and c == 0: return ok("Flatpak apps can start")
    return fix("Flatpak apps can't start: the folder they get files through ({}) is gone", r + "/doc")
def f_docs():
    if SYSTEMD: run(["systemctl", "--user", "restart", "xdg-document-portal.service"], 10)
    else:
        for p in pids("xdg-document-portal"):
            try: os.kill(p, signal.SIGTERM)
            except OSError: pass
        time.sleep(0.5)
    r = runtime()
    if run(["ls", r + "/doc"], 3)[0] != 0: run(["fusermount3", "-uz", r + "/doc"])
    run(["dbus-send", "--session", "--print-reply", "--dest=org.freedesktop.portal.Documents", "/org/freedesktop/portal/documents", "org.freedesktop.portal.Documents.GetMountPoint"])

# ── sound ──
def c_sound():
    if not LINUX or not has("pipewire") or not has("wpctl"): return SKIP
    if not pids("pipewire"): return fix("PipeWire isn't running: no sound")
    c, o = run(["wpctl", "status"], 6)
    if c is None: return fix("The sound server is stuck: it doesn't answer")
    if c != 0: return fix("Nothing manages the sound devices (WirePlumber isn't running)")
    c, o = run(["wpctl", "get-volume", "@DEFAULT_AUDIO_SINK@"])
    if c != 0: return note("No speakers or headphones are found")
    return ok()
def f_sound():
    if SYSTEMD: run(["systemctl", "--user", "restart", "wireplumber", "pipewire", "pipewire-pulse"], 20)
    else: run([CMD, "sound-check"], 25)
    time.sleep(1.5)

# ── looks, apps ──
def c_font():
    if not has("fc-list"): return SKIP
    c, o = run(["fc-list", ":", "family"], 12)
    if c != 0 or not o.strip(): return you("No fonts are found: words show as boxes", step="fc-cache -f")
    try: want = json.load(open(SETTINGS)).get("theme", {}).get("font", "")
    except (OSError, ValueError, AttributeError): want = ""
    fams = {x.strip().lower() for l in o.splitlines() for x in l.split(",")}
    if isinstance(want, str) and want and want.lower() not in fams and not want.lower().startswith(("google sans", "system")): return note("Your font {} isn't installed any more: another is shown", want, step="monolith settings appearance")
    if not any(re.search("emoji", f) for f in fams): return note("There's no emoji font: emoji show as boxes")
    return ok()
def c_folders():
    if not has("xdg-mime"): return SKIP
    c, o = run(["xdg-mime", "query", "default", "inode/directory"], 6)
    d = o.strip()
    if c != 0 or not d: return SKIP
    dirs = [DATA] + (ENV.get("XDG_DATA_DIRS") or "/usr/local/share:/usr/share").split(":") + [DATA + "/flatpak/exports/share", "/var/lib/flatpak/exports/share"]
    if any(os.path.exists(x + "/applications/" + d) or os.path.exists(x + "/applications/" + d.replace("-", "/", 1)) for x in dirs): return ok()
    return you("Folders open in an app that isn't installed any more ({})", d, step="monolith settings defaults")
def c_wine():
    # (Wine's helper runs into the limit with ntsync: a modded game stays black)
    if not LINUX or not os.path.exists("/dev/ntsync"): return SKIP
    if not (has("wine") or has("umu-run") or os.path.isdir(HOME + "/.steam") or os.path.isdir(CONFIG + "/heroic")): return SKIP
    try: hard = int(next(l for l in open("/proc/self/limits") if l.startswith("Max open files")).split()[4])
    except (OSError, ValueError, StopIteration): return SKIP
    if hard > 0 and hard <= 8192: return note("Programs may keep only {} files open. A Windows game with many mods can stay black at its start", hard, step="echo '* hard nofile 524288' | sudo tee /etc/security/limits.d/90-files.conf")
    return ok()

# ── logging in ──
def sddm_theme():
    t = ""
    for f in ["/usr/lib/sddm/sddm.conf.d", "/etc/sddm.conf.d"]:
        for x in sorted(glob.glob(f + "/*.conf")): t = theme_of(x) or t
    return theme_of("/etc/sddm.conf") or t
def theme_of(f):
    try: s = open(f, errors="replace").read()
    except OSError: return ""
    m = re.search(r"^\[Theme\][^\[]*?^Current=(\S+)", s, re.M | re.S)
    return m.group(1) if m else ""
def c_login():
    t = sddm_theme()
    if not t or not has("sddm"): return SKIP
    dirs = ["/run/current-system/sw/share/sddm/themes/" + t, "/usr/share/sddm/themes/" + t, "/usr/local/share/sddm/themes/" + t]
    d = next((x for x in dirs if os.path.isdir(x)), "")
    if not d:
        if os.path.isdir("/nix/store"): return you("The login screen's theme ({}) isn't there: it falls back to a plain one", t, step="set programs.monolith.loginScreen = true (NixOS)")
        return you("The login screen's theme ({}) isn't there: it falls back to a plain one", t, step="monolith login-theme")
    if not os.access(d + "/Main.qml", os.R_OK): return you("The login screen can't read its theme ({})", t, step="sudo chmod -R a+rX " + d)
    if t != "monolith": return ok("{} (not Monolith's)", t)
    new = HERE + "/sddm/themes/monolith"
    if not os.path.isdir(new): new = os.path.dirname(HERE) + "/sddm/themes/monolith"
    try:
        if not os.path.isdir("/nix/store") and any(not os.path.exists(d + f[len(new):]) or open(f, "rb").read() != open(d + f[len(new):], "rb").read() for f in [new + "/Main.qml"] + glob.glob(new + "/designs/*.qml")): return you("This Monolith brings a newer login screen than the one installed", step="monolith login-theme")
    except OSError: pass
    if os.path.isdir("/var/lib/monolith/login") and not os.access("/var/lib/monolith/login", os.W_OK):
        if os.path.isdir("/nix/store"): return you("Your changes don't reach the login screen: its folder isn't writable", step="check programs.monolith.loginScreen and /var/lib/monolith/login permissions")
        return you("Your changes don't reach the login screen: its folder isn't yours", step="monolith login-theme")
    return ok()
def c_entries():
    d = desktop()
    if not d: return SKIP
    if ENV.get("MONOLITH_RELAY"): return ok("It can go from one desktop to another without logging out")
    if d == "bedrock": return note("From your next login on, you can go from one desktop to another without logging out")
    return note("Going to another desktop shows the login screen once each time. It doesn't have to", step="monolith session --setup")
def c_failed():
    if not SYSTEMD: return SKIP
    c, o = run(["systemctl", "--user", "--failed", "--plain", "--no-legend"])
    if c != 0: return SKIP
    # (an app that ended badly once isn't a broken service)
    u = [l.split()[0] for l in o.splitlines() if l.split() and not l.split()[0].startswith(("app-", "run-", "dbus-:"))]
    return note("Stopped with an error: {}", ", ".join(u[:4]), step="systemctl --user status " + u[0]) if u else ok()

CHECKS = [
    # (id, group, title, look, repair, what the repair is called)
    ("shell", "Monolith", "The shell", c_shell, restart_shell, "Restart it"),
    ("shell-old", "Monolith", "The version that's running", c_old, restart_shell, "Restart it"),
    ("shell-twice", "Monolith", "One shell only", c_twice, restart_shell, "Restart it"),
    ("crashes", "Monolith", "Crashes", c_crashes, None, ""),
    ("settings", "Monolith", "Your settings", c_settings, lambda: (f_settings(), restart_shell()), "Put them back"),
    ("writable", "Monolith", "Settings can be saved", c_write, None, ""),
    ("files", "Monolith", "Monolith's own files", c_files, None, ""),
    ("command", "Monolith", "The monolith command", c_command, None, ""),
    ("space", "Monolith", "Free space", c_space, None, ""),
    ("runtime", "Desktop", "The session's folder", c_runtime, None, ""),
    ("config", "Desktop", "The desktop's config", c_config, None, ""),
    ("autostart", "Desktop", "Starting at login", c_autostart, None, ""),
    ("others", "Desktop", "Other bars and shells", c_others, None, ""),
    ("notifications", "Desktop", "Notifications", c_notes, f_notes, "Give them to Monolith"),
    ("env", "Desktop", "Background programs", c_env, f_env, "Tell them"),
    ("services", "Desktop", "Background services", c_failed, None, ""),
    ("portal", "Apps", "File dialogs and screen sharing", c_portal, f_portal, "Restart it"),
    ("flatpak", "Apps", "Flatpak apps", c_docs, f_docs, "Put it back"),
    ("sound", "Apps", "Sound", c_sound, f_sound, "Restart the sound"),
    ("fonts", "Apps", "Fonts", c_font, None, ""),
    ("folders", "Apps", "Opening folders", c_folders, None, ""),
    ("wine", "Apps", "Windows games", c_wine, None, ""),
    ("login", "Login", "Login screen", c_login, None, ""),
    ("switch", "Login", "Switching desktops", c_entries, None, ""),
]

def look(c):
    try: st, d, a, step = c[3]()
    # (a look of ours that breaks isn't your computer's fault)
    except Exception as e: st, d, a, step = "skip", "", (), None; sys.stderr.write("doctor: %s: %r\n" % (c[0], e))
    return {"id": c[0], "group": c[1], "title": c[2], "status": st, "detail": d, "args": [str(x) for x in a], "fix": c[5] if st == "fix" else "", "step": step or ""}

def ignored():
    try: v = json.load(open(IGNORED)); return v if isinstance(v, dict) else {}
    except (OSError, ValueError): return {}
def said(r): return r["detail"].replace("{}", "%s") % tuple(r["args"]) if r["args"] else r["detail"]
def save(f, v):
    os.makedirs(STATE, exist_ok=True)
    fd = os.open(f + ".tmp", os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w") as o: json.dump(v, o, indent=1)
    os.replace(f + ".tmp", f)

def together(l, most=22):
    """all at once; one that hangs (a dead network folder, a file that never answers) is left behind"""
    out = {}
    def one(c): out[c[0]] = look(c)
    th = [threading.Thread(target=one, args=(c,), daemon=True) for c in l]
    for x in th: x.start()
    end = time.monotonic() + most
    for x in th: x.join(max(0, end - time.monotonic()))
    return [out.get(c[0]) or {"id": c[0], "group": c[1], "title": c[2], "status": "note", "detail": "This couldn't be looked at: it took too long", "args": [], "fix": "", "step": ""} for c in l]

def look_all(only=None, extra=None):
    l = [c for c in CHECKS if not only or c[0] in only]
    res = together(l)
    ig = ignored()
    for r in res:
        # (ignored: until it says something else)
        r["ignored"] = r["status"] in ("fix", "you", "note") and ig.get(r["id"]) == said(r)
        if extra and r["id"] in extra: r["repaired"] = extra[r["id"]]
    return res

def store(res, only):
    old = []
    if only:
        try: old = json.load(open(LAST))["checks"]
        except (OSError, ValueError, KeyError, TypeError): old = []
    new = {r["id"]: r for r in res}
    out = [new.pop(r["id"], r) for r in old] + list(new.values()) if old else res
    order = {c[0]: i for i, c in enumerate(CHECKS)}
    out = sorted((r for r in out if r.get("id") in order), key=lambda r: order[r["id"]])
    v = {"at": int(time.time()), "checks": out}
    save(LAST, v)
    return v

def repair(ids):
    done = {}
    for c in CHECKS:
        if c[0] not in ids or c[4] is None: continue
        # (still broken? an earlier repair may have fixed this one too)
        if together([c])[0]["status"] != "fix": continue
        try: c[4]()
        except Exception as e: sys.stderr.write("doctor: %s: %r\n" % (c[0], e))
        done[c[0]] = together([c])[0]["status"] != "fix"
    return done

def tidy(t):
    t = str(t).replace(HOME, "~")
    u = os.path.basename(HOME)
    return re.sub(r"\b%s\b" % re.escape(u), "user", t) if len(u) > 2 else t
def desktop_version():
    """the desktop's own version: a crash can be its doing, and it's updated apart from Monolith"""
    d = desktop()
    if d in ("bedrock", "") or not d or not has("Hyprland" if d == "hyprland" else d): return ""
    c, t = run(["Hyprland" if d == "hyprland" else d, "-v" if d == "mango" else "--version"])
    m = re.search(r"v?\d+(\.\d+)+\S*", t or "")
    return m.group(0) if c == 0 and m else ""
def desktop_crashes():
    """what the desktop and the shell left when they stopped, in the last two days: a desktop that
    crashes at the login takes the shell with it, and the shell's log doesn't say why"""
    out = []
    if has("coredumpctl"):
        c, t = run(["coredumpctl", "list", "--no-pager", "--no-legend", "--since", "-2days"])
        out += [l for l in (t or "").splitlines() if re.search(r"/(monolith-bar|bedrock|niri|Hyprland|sway|mango|driftwm|umbriel|sddm\S*)\b", l)][-10:] if c == 0 else []
    if has("journalctl"):
        c, t = run(["journalctl", "--user", "--no-pager", "--since", "-2days", "-o", "short", "-g", "panicked at|segfault|dumped core|code=dumped"], 10)
        out += [l[:300] for l in (t or "").splitlines() if not l.startswith("--")][-15:] if c == 0 else []
    return out
def report(res):
    o = ["Monolith doctor", ""]
    try: o.append("Monolith " + open(HERE + "/version.txt").read().strip())
    except OSError: pass
    try: o.append("System   " + re.search(r'^PRETTY_NAME=["\']?([^"\'\n]*)', open("/etc/os-release").read(), re.M).group(1))
    except (OSError, AttributeError): o.append("System   " + sys.platform)
    o.append("Kernel   " + os.uname().release)
    o.append("Desktop  " + ((NAMES.get(desktop(), "") or "none") + " " + desktop_version()).strip())
    if has("lspci"):
        c, t = run(["lspci"])
        o += ["Graphics " + l.split(": ", 1)[-1] for l in t.splitlines() if re.search("VGA|3D controller", l)]
    o.append("")
    for r in res:
        if r["status"] != "skip": o.append("%-5s %-32s %s" % ({"ok": "ok", "fix": "BAD", "you": "BAD", "note": "note"}[r["status"]], r["title"], said(r)))
    try:
        t = open(STATE + "/shell.log", errors="replace").read().splitlines()
        o += ["", "The end of the shell's log:"] + t[-60:]
    except OSError: pass
    for f in ("session.log",):
        try: o += ["", "The end of " + f + ":"] + open(STATE + "/" + f, errors="replace").read().splitlines()[-25:]
        except OSError: pass
    t = desktop_crashes()
    if t: o += ["", "Programs that crashed in the last two days:"] + t
    return tidy("\n".join(o)) + "\n"

def main():
    a = sys.argv[1:]
    if os.getuid() == 0:
        print("monolith doctor is for your own account: run it without sudo.", file=sys.stderr); return 2
    js = "--json" in a; a = [x for x in a if x != "--json"]
    mode = a[0] if a else ""
    ids = [x for x in a[1:] if not x.startswith("-")]
    known = {c[0] for c in CHECKS}
    if mode in ("--ignore", "--unignore"):
        ig = ignored()
        for i in ids:
            r = next((look(c) for c in CHECKS if c[0] == i), None)
            if not r: continue
            if mode == "--ignore": ig[i] = said(r)
            else: ig.pop(i, None)
        save(IGNORED, ig)
        v = store(look_all(ids), ids)
        if js: print(json.dumps(v))
        return 0
    if mode not in ("", "--check", "--repair", "--report"):
        print(__doc__.strip().split("\n\n")[1]); return 0 if mode in ("-h", "--help") else 2
    if mode != "--report" and any(i not in known for i in ids):
        print("monolith doctor --repair: one of %s" % ", ".join(sorted(known)), file=sys.stderr); return 2
    if mode == "--report":
        t = report(look_all())
        if ids and ids[0] != "-":
            f = os.path.expanduser(ids[0])
            with open(f, "w") as o: o.write(t)
            print("Written to " + f)
        else: sys.stdout.write(t)
        return 0
    if mode == "--repair":
        done = repair(ids or [c[0] for c in CHECKS])
        v = store(look_all(None, done), None)
        if js: print(json.dumps(v)); return 0
        show(v["checks"], done); return 1 if any(r["status"] == "fix" for r in v["checks"]) else 0
    res = look_all()
    v = store(res, None)
    if js: print(json.dumps(v)); return 0
    show(res)
    bad = [r for r in res if r["status"] == "fix" and not r["ignored"]]
    if bad and mode == "" and sys.stdin.isatty():
        try: y = input("\nRepair %s? [Y/n] " % ("it" if len(bad) == 1 else "these %d" % len(bad))).strip().lower()
        except (EOFError, KeyboardInterrupt): print(); return 1
        if y in ("", "y", "yes"):
            done = repair([r["id"] for r in bad])
            v = store(look_all(None, done), None)
            print(); show(v["checks"], done)
            bad = [r for r in v["checks"] if r["status"] == "fix"]
    return 1 if bad else 0

def show(res, done=None):
    tty = sys.stdout.isatty()
    col = lambda c, t: "\x1b[%sm%s\x1b[0m" % (c, t) if tty else t
    g = ""
    for r in res:
        if r["status"] == "skip": continue
        if r["group"] != g: g = r["group"]; print("\n" + col("1", g))
        s = r["status"]
        mark = col("2", "–") if r.get("ignored") else {"ok": col("32", "✓"), "fix": col("31", "✗"), "you": col("33", "!"), "note": col("36", "i")}[s]
        d = said(r)
        if done is not None and r["id"] in done: d = ("Repaired. " if done[r["id"]] else "The repair ran, but it's still there. ") + d
        print("  %s %s%s" % (mark, r["title"], ": " + d if d else ""))
        if r["step"] and not r.get("ignored"): print("      " + col("2", r["step"]))
    n = [sum(1 for r in res if r["status"] == s and not r.get("ignored")) for s in ("fix", "you")]
    print("\n" + ("Everything's fine." if not any(n) else "%d can be repaired, %d need a step of yours." % tuple(n)))

if __name__ == "__main__":
    code = 0
    try: code = main(); sys.stdout.flush()
    except BrokenPipeError: pass
    # (without waiting for a look that was left behind)
    os._exit(code or 0)
