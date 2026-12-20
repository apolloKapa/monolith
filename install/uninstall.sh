#!/usr/bin/env bash
# Monolith's uninstaller (`monolith remove`): takes Monolith off this computer after asking.
#
# Gone: the shell and the `monolith` command, its state, caches, fonts, icon packs and launcher
# entries, the lines it added to your shell's startup files, its colours in GTK, Qt and kitty, and
# (with your password) its login screen theme and lock screen PAM file.
# Kept as you have them: your niri and Hyprland configs (only Monolith's own lines come out of them).
# Kept: your wallpapers, your AppImages, the packages it installed (they're yours to remove: some,
# like niri itself, you may want to keep), and your settings unless you say otherwise.
#
#   monolith remove          asks before anything is touched
#   monolith remove --yes    no questions: the answers in [brackets] (settings kept)

set -u

YES=false
for a in "$@"; do
    case "$a" in
        -y|--yes) YES=true ;;
        -h|--help) sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "Unknown option: $a (try --help)" >&2; exit 2 ;;
    esac
done

B=$'\e[1m'; G=$'\e[32m'; Y=$'\e[33m'; R=$'\e[31m'; C=$'\e[36m'; D=$'\e[2m'; X=$'\e[0m'
[ -t 1 ] || { B=; G=; Y=; R=; C=; D=; X=; }

CONF="${XDG_CONFIG_HOME:-$HOME/.config}"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
STATE="${XDG_STATE_HOME:-$HOME/.local/state}"
CACHE="${XDG_CACHE_HOME:-$HOME/.cache}"
BIN="$HOME/.local/bin"
SHELL_HOME="$DATA/monolith"
NIRI_DIR="$CONF/niri"
HYPR_DIR="$CONF/hypr"
# (FreeBSD keeps sddm's settings and themes under /usr/local)
SDDM_ETC=/etc; SDDM_SHARE=/usr/share/sddm
[ "$(uname -s)" = FreeBSD ] && { SDDM_ETC=/usr/local/etc; SDDM_SHARE=/usr/local/share/sddm; }
SDDM_CONF="$SDDM_ETC/sddm.conf.d/10-monolith.conf"
# (read now: Monolith's state folder is gone by the time Strata's folders setting is undone)
folders_was="$(head -n 1 "$STATE/monolith/folders-before" 2>/dev/null)"
SDDM_THEME="$SDDM_SHARE/themes/monolith"

# a yes/no question; $2 is the answer when Enter alone is pressed (or with --yes)
ask() {
    local q="$1" def="$2" a hint
    [ "$def" = y ] && hint="[Y/n]" || hint="[y/N]"
    if [ "$YES" = true ] || [ ! -t 0 ]; then
        [ "$YES" = true ] || { echo "$q $hint: no terminal to ask in; run it in one, or with --yes" >&2; exit 1; }
        [ "$def" = y ]; return
    fi
    while true; do
        read -r -p "$q $hint " a || exit 1
        a="${a,,}"
        [ -z "$a" ] && a="$def"
        case "$a" in y|yes) return 0 ;; n|no) return 1 ;; esac
    done
}

done_() { echo "  ${G}✓${X} $*"; }
note() { echo "  ${C}·${X} $*"; }
warn() { echo "  ${Y}!${X} $*"; }

# what's there to take off (so the list says only what applies)
installed=false
for p in "$SHELL_HOME" "$BIN/monolith" "$BIN/monolith-bar" "$STATE/monolith"; do [ -e "$p" ] || [ -L "$p" ] && installed=true; done
login_theme=false
{ [ -e "$SDDM_THEME" ] || [ -e "$SDDM_CONF" ] || [ -e /etc/pam.d/monolith ] || [ -e /usr/local/libexec/monolith-auth ] || [ -d /var/lib/monolith ]; } && login_theme=true
niri_backup="$(ls -d "${NIRI_DIR}_backup"/backup_* 2>/dev/null | sort | head -n 1)"
mango_on=false
[ -f "$CONF/mango/monolith/init.conf" ] && mango_on=true
drift_on=false
[ -f "$CONF/driftwm/monolith/keys" ] && drift_on=true
sway_on=false
[ -f "$CONF/sway/monolith/keys" ] && sway_on=true
umb_on=false
[ -f "$CONF/umbriel/monolith/keys" ] && umb_on=true
hypr_on=false
{ [ -f "$HYPR_DIR/monolith/init.lua" ] || [ -f "$HYPR_DIR/monolith/init.conf" ] || [ -f "$HYPR_DIR/monolith.lua" ] || [ -f "$HYPR_DIR/monolith.conf" ]; } && hypr_on=true

if [ "$installed" = false ] && [ "$login_theme" = false ] && [ "$hypr_on" = false ] && [ "$mango_on" = false ] && [ "$drift_on" = false ] && [ "$sway_on" = false ] && [ "$umb_on" = false ]; then
    echo "Monolith doesn't seem to be installed for $USER (nothing of it in ~/.local or the login screen)."
    exit 0
fi

echo
echo "${B}Monolith uninstaller${X}"
echo
echo "This takes Monolith off this computer:"
echo "  • the shell and the ${B}monolith${X} command (~/.local/bin, ~/.local/share/monolith)"
echo "  • its state, caches, fonts, icon packs and launcher entries"
echo "  • the lines it added to your shell's startup files (PATH, fastfetch in kitty)"
echo "  • its colours in GTK, Qt and kitty (and fastfetch's config from before it, when there is one)"
[ "$login_theme" = true ] && echo "  • its login screen theme and lock screen sign-in file (asks for your password)"
[ -d "$NIRI_DIR" ] && echo "  • niri: your config stays as it is; only Monolith's startup line and keybinds come out of it"
[ "$hypr_on" = true ] && echo "  • Hyprland: your config stays as it is; only Monolith's part comes out (and lines it turned off are on again)"
[ "$mango_on" = true ] && echo "  • mango: your config stays as it is; only Monolith's part comes out (and lines it turned off are on again)"
[ "$drift_on" = true ] && echo "  • DriftWM: your own config (monolith/my-config.toml) becomes config.toml again"
[ "$umb_on" = true ] && echo "  • Umbriel: your own config (monolith/my-config.toml) becomes config.toml again"
[ "$sway_on" = true ] && echo "  • sway: your config stays as it is; only Monolith's line and folder come out (and lines it turned off are on again)"
echo
echo "Kept: your wallpapers, your AppImages and the packages Monolith installed (niri, kitty, …)."
echo "Your settings (~/.config/monolith) are kept unless you say otherwise below."
if [ -n "${NIRI_SOCKET:-}" ] || [ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]; then
    if pgrep -u "$(id -u)" -f 'quickshell -p [^ ]*/shell/shell\.qml' >/dev/null 2>&1 || pgrep -u "$(id -u)" -x monolith-bar >/dev/null 2>&1; then
        echo
        warn "You're using Monolith right now: its bar, dock and menus close when it's removed."
        warn "Log out afterwards and pick another desktop (Plasma, GNOME, …) at the login screen."
    fi
fi
echo
# (--yes: that's the answer to this one; the others take their defaults)
[ "$YES" = true ] || ask "Remove Monolith?" n || { echo "Nothing was changed."; exit 0; }
keep_settings=true
if [ -d "$CONF/monolith" ]; then
    ask "Also delete your Monolith settings (~/.config/monolith)?" n && keep_settings=false
fi
echo

# ── the system's part first (needs sudo): if that's declined, the rest still goes ──
if [ "$login_theme" = true ]; then
    echo "${B}Login screen${X}"
    if sudo -v 2>/dev/null; then
        [ -e "$SDDM_THEME" ] && sudo rm -rf "$SDDM_THEME" && done_ "login screen theme removed (SDDM goes back to its own)"
        sudo rm -f "$SDDM_CONF"
        # (the installer moved an /etc/sddm.conf aside; the oldest copy is the one from before Monolith)
        if [ ! -e "$SDDM_ETC/sddm.conf" ]; then
            first="$(ls "$SDDM_ETC"/sddm.conf.backup.* 2>/dev/null | sort | head -n 1)"
            [ -n "$first" ] && sudo mv "$first" "$SDDM_ETC/sddm.conf" && done_ "$SDDM_ETC/sddm.conf put back as it was before Monolith"
        fi
        sudo rm -rf /var/lib/monolith
        [ -e /etc/pam.d/monolith ] && sudo rm -f /etc/pam.d/monolith && done_ "lock screen sign-in file removed (/etc/pam.d/monolith)"
        # (OpenBSD and FreeBSD: the lock screen's password helper)
        [ -e /usr/local/libexec/monolith-auth ] && sudo rm -f /usr/local/libexec/monolith-auth && done_ "lock screen password helper removed (/usr/local/libexec/monolith-auth)"
        # (Bedrock's login-screen entry, when Monolith's installer made it)
        for f in /usr/share/wayland-sessions/bedrock.desktop /usr/local/share/wayland-sessions/bedrock.desktop; do
            grep -qs "Made by Monolith's installer (Bedrock)" "$f" && sudo rm -f "$f" && done_ "Bedrock taken off the login screen ($f)"
        done
    else
        warn "skipped (no password given): remove these by hand later:"
        note "sudo rm -rf $SDDM_THEME /var/lib/monolith; sudo rm -f $SDDM_CONF /etc/pam.d/monolith /usr/local/libexec/monolith-auth /usr/share/wayland-sessions/bedrock.desktop"
    fi
    echo
fi

echo "${B}Your desktops${X}"
# Hyprland: its own undo (the installer's), which puts the backed-up config back
if [ "$hypr_on" = true ]; then
    mod=""
    for m in "$SHELL_HOME/install/modules/hyprland.sh" "$(dirname "$0")/modules/hyprland.sh"; do [ -f "$m" ] && { mod="$m"; break; }; done
    if [ -n "$mod" ]; then
        # (your config as it is now, only Monolith's part out: the backup from before Monolith
        # isn't swapped in, and stays where it is)
        ( C_GREEN=$G; C_YELLOW=$Y; C_RED=$R; C_CYAN=$C; RESET=$X; . "$mod"; HYPR_BACKUP="/nonexistent/monolith-keep-current"; hypr_undo >/dev/null ) && done_ "Monolith's part taken out of your Hyprland config"
        [ -d "$CONF/hypr.before-monolith" ] && note "your Hyprland config from before Monolith is still in ~/.config/hypr.before-monolith, if you ever want it"
    else
        warn "Hyprland: Monolith's part is in $HYPR_DIR/monolith; remove it and the lines that load it from hyprland.conf"
    fi
fi
# mango: the same (the installer's own undo, without swapping in the backup)
if [ "$mango_on" = true ]; then
    mod=""
    for m in "$SHELL_HOME/install/modules/mango.sh" "$(dirname "$0")/modules/mango.sh"; do [ -f "$m" ] && { mod="$m"; break; }; done
    if [ -n "$mod" ]; then
        ( C_GREEN=$G; C_YELLOW=$Y; C_RED=$R; C_CYAN=$C; RESET=$X; . "$mod"; MANGO_BACKUP="/nonexistent/monolith-keep-current"; mango_undo >/dev/null ) && done_ "Monolith's part taken out of your mango config"
        [ -d "$CONF/mango.before-monolith" ] && note "your mango config from before Monolith is still in ~/.config/mango.before-monolith, if you ever want it"
    else
        warn "mango: Monolith's part is in $CONF/mango/monolith; remove it and the line that loads it from config.conf"
    fi
fi
# DriftWM: your own config back as config.toml, Monolith's folder out (the backup from before
# Monolith stays where it is)
if [ "$drift_on" = true ]; then
    mod=""
    for m in "$SHELL_HOME/install/modules/drift.sh" "$(dirname "$0")/modules/drift.sh"; do [ -f "$m" ] && { mod="$m"; break; }; done
    if [ -n "$mod" ]; then
        ( C_GREEN=$G; C_YELLOW=$Y; C_RED=$R; C_CYAN=$C; RESET=$X; . "$mod"; DRIFT_BACKUP="/nonexistent/monolith-keep-current"; drift_undo >/dev/null ) && done_ "Your own DriftWM config is config.toml again"
        [ -d "$CONF/driftwm.before-monolith" ] && note "your DriftWM config from before Monolith is still in ~/.config/driftwm.before-monolith, if you ever want it"
    else
        warn "DriftWM: your own config is $CONF/driftwm/monolith/my-config.toml; copy it over config.toml"
    fi
fi
# Umbriel: your own config back as config.toml, Monolith's folder out (the backup from before
# Monolith stays where it is)
if [ "$umb_on" = true ]; then
    mod=""
    for m in "$SHELL_HOME/install/modules/umbriel.sh" "$(dirname "$0")/modules/umbriel.sh"; do [ -f "$m" ] && { mod="$m"; break; }; done
    if [ -n "$mod" ]; then
        ( C_GREEN=$G; C_YELLOW=$Y; C_RED=$R; C_CYAN=$C; RESET=$X; . "$mod"; UMB_BACKUP="/nonexistent/monolith-keep-current"; umb_undo >/dev/null ) && done_ "Your own Umbriel config is config.toml again"
        [ -d "$CONF/umbriel.before-monolith" ] && note "your Umbriel config from before Monolith is still in ~/.config/umbriel.before-monolith, if you ever want it"
    else
        warn "Umbriel: your own config is $CONF/umbriel/monolith/my-config.toml; copy it over config.toml"
    fi
fi
# sway: Monolith's line and folder out of your config, the lines it turned off on again
if [ "$sway_on" = true ]; then
    mod=""
    for m in "$SHELL_HOME/install/modules/sway.sh" "$(dirname "$0")/modules/sway.sh"; do [ -f "$m" ] && { mod="$m"; break; }; done
    if [ -n "$mod" ]; then
        ( C_GREEN=$G; C_YELLOW=$Y; C_RED=$R; C_CYAN=$C; RESET=$X; . "$mod"; sway_undo >/dev/null ) && done_ "Monolith's part taken out of your sway config"
        [ -d "$CONF/sway.before-monolith" ] && note "your sway config from before Monolith is still in ~/.config/sway.before-monolith, if you ever want it"
    else
        warn "sway: Monolith's part is in $CONF/sway/monolith; remove it and the include line at the end of your sway config"
    fi
fi
# niri: your config as it is now, only Monolith's lines out (the backup from before Monolith stays where it is)
if [ -d "$NIRI_DIR" ]; then
    n=0
    for f in "$NIRI_DIR"/config.kdl "$NIRI_DIR"/config/*.kdl; do
        [ -f "$f" ] || continue
        # (its startup line, and keybinds that would now run a command that's gone)
        # (only whole lines that are one of those: a startup line, or a keybind on a line of its
        # own; a line that also opens or closes a block is left, so the config stays whole)
        local_re_start='^[[:space:]]*spawn(-sh)?-at-startup +"[^"]*monolith"'
        local_re_bind='^[[:space:]]*[^{}]+\{[[:space:]]*spawn(-sh)? +"[^"]*monolith"[^{}]*\}[[:space:]]*$'
        if grep -qE "$local_re_start|$local_re_bind" "$f"; then
            cp -a "$f" "$f.before-uninstall"
            sed -i -E -e "/$local_re_start/d" -e "/$local_re_bind/d" "$f"
            n=$((n + 1))
        fi
    done
    [ "$n" -gt 0 ] && done_ "Monolith's lines taken out of $n niri config file(s) (each kept as .before-uninstall)"
    [ -n "$niri_backup" ] && note "your niri config from before Monolith is still in ~/.config/niri_backup, if you ever want it"
fi
echo

# other shells the installer kept out of niri and Hyprland sessions: let back in
n=0
for f in "$CONF"/systemd/user/*.d/monolith-off.conf; do
    [ -f "$f" ] || continue
    rm -f "$f"; rmdir "$(dirname "$f")" 2>/dev/null; n=$((n + 1))
done
[ "$n" -gt 0 ] && { command -v systemctl >/dev/null && systemctl --user daemon-reload 2>/dev/null; done_ "$n other shell service(s) start in niri and Hyprland again"; }
# (autostart entries Monolith kept out of its desktops: other shells' (migrate.sh) and KDE's
# xwaylandvideobridge (the shell). Its desktops come out of NotShowIn=, in whatever order and mix
# they were added (only "niri;Niri;Hyprland;" was taken out, the bridge's "niri;Niri;mango;Hyprland;"
# never). A copy of the system's entry that's then the same as it is deleted: a copy left in
# ~/.config/autostart overrides the system's own on every desktop, KDE Plasma's too. Nothing else
# in ~/.config/autostart is touched)
rx=""
for m in "$SHELL_HOME/install/modules/migrate.sh" "$(dirname "$0")/modules/migrate.sh"; do
    [ -f "$m" ] && { rx="$(sed -n "s/^OTHER_SHELLS_RX='\(.*\)'$/\1/p" "$m" | head -n 1)"; [ -n "$rx" ] && break; }
done
n="$(MONOLITH_RX="$rx" python3 - "$CONF/autostart" "${XDG_CONFIG_DIRS:-/etc/xdg}" 2>/dev/null <<'PY'
import os, re, sys
auto, dirs = sys.argv[1], [d for d in sys.argv[2].split(":") if d] + ["/etc/xdg"]
rx = os.environ.get("MONOLITH_RX", "")
ours = {"niri", "Niri", "Hyprland", "mango"}
n = 0
for name in sorted(os.listdir(auto)) if os.path.isdir(auto) else []:
    f = os.path.join(auto, name)
    if not name.endswith(".desktop") or not os.path.isfile(f):
        continue
    text = open(f, encoding="utf-8", errors="replace").read()
    ex = next((l[5:] for l in text.splitlines() if l.startswith("Exec=")), "")
    bridge = "xwaylandvideobridge" in name.lower() or "xwaylandvideobridge" in ex.lower()
    shell = bool(rx) and "monolith" not in ex and re.search(r"(^|[^a-z0-9])(%s)([^a-z0-9]|$)|(qs|quickshell) +(-c|--config)" % rx, ex, re.I)
    if not (bridge or shell):
        continue
    out, changed = [], False
    for l in text.split("\n"):
        if l.startswith("NotShowIn="):
            have = [x for x in l[10:].split(";") if x]
            keep = [x for x in have if x not in ours]
            if keep != have:
                changed = True
                if keep:
                    out.append("NotShowIn=" + ";".join(keep) + ";")
                continue
        out.append(l)
    if not changed:
        continue
    new = "\n".join(out)
    sysf = next((os.path.join(d.rstrip("/"), "autostart", name) for d in dirs if os.path.isfile(os.path.join(d.rstrip("/"), "autostart", name))), None)
    if sysf and open(sysf, encoding="utf-8", errors="replace").read().strip() == new.strip():
        os.remove(f)
    else:
        open(f, "w", encoding="utf-8").write(new)
    n += 1
print(n)
PY
)"
[ "${n:-0}" -gt 0 ] 2>/dev/null && done_ "$n autostart entr$([ "$n" = 1 ] && echo y || echo ies) Monolith kept out of its desktops start there again (copies of the system's taken away)"
echo

echo "${B}Monolith itself${X}"
# (its colours out of the apps it coloured, while its scripts are still here)
if [ -f "$SHELL_HOME/shell/scripts/app_colours.py" ] && command -v python3 >/dev/null; then
    python3 "$SHELL_HOME/shell/scripts/app_colours.py" off gtk qt kitty mode >/dev/null 2>&1 && done_ "its colours taken out of GTK and Qt"
fi
# (your icon pack back: in GTK, Qt and KDE Plasma's own kdeglobals, where Monolith's Settings set
# one. Only where it still shows the one Monolith set, or one of Monolith's packs, which go below:
# a pack you picked since in Plasma stays. Nothing noted (set up before this was kept): a place
# naming one of Monolith's packs goes back to the desktop's own default, not to a missing pack)
if command -v python3 >/dev/null; then
    said="$(python3 - "$STATE/monolith" "$CONF" "$DATA/icons" 2>/dev/null <<'PY'
import configparser, os, subprocess, sys
st, conf, icons = sys.argv[1:4]
packs = {d for d in (os.listdir(icons) if os.path.isdir(icons) else []) if os.path.isfile(os.path.join(icons, d, ".monolith-icon-pack"))}
def read(p):
    try: return dict(l.rstrip("\n").split("\t", 1) for l in open(p) if "\t" in l)
    except OSError: return {}
before = read(os.path.join(st, "icons-before"))
try: last = open(os.path.join(st, "icons-set")).read().strip()
except OSError: last = ""
mine = packs | ({last} if last else set())
places = {"gsettings": None, "qt6ct": (conf + "/qt6ct/qt6ct.conf", "Appearance", "icon_theme"), "qt5ct": (conf + "/qt5ct/qt5ct.conf", "Appearance", "icon_theme"),
          "gtk-3.0": (conf + "/gtk-3.0/settings.ini", "Settings", "gtk-icon-theme-name"), "gtk-4.0": (conf + "/gtk-4.0/settings.ini", "Settings", "gtk-icon-theme-name"),
          "kdeglobals": (conf + "/kdeglobals", "Icons", "Theme")}
def ini_edit(path, sec, key, val):
    # (only that one line changed or taken out: the rest of the file as it is)
    lines = open(path, encoding="utf-8", errors="replace").read().split("\n")
    out, in_s, done = [], False, False
    for l in lines:
        t = l.strip()
        if t.startswith("[") and t.endswith("]"):
            in_s = t == "[%s]" % sec
        elif in_s and not done and l.startswith(key + "="):
            done = True
            if val: out.append("%s=%s" % (key, val))
            continue
        out.append(l)
    text = "\n".join(out)
    # (nothing left but empty sections: the file was Monolith's alone, and goes, with its empty folders)
    if all(not l.strip() or (l.strip().startswith("[") and l.strip().endswith("]")) for l in text.split("\n")):
        os.remove(path)
        for d in (os.path.join(os.path.dirname(path), "colors"), os.path.dirname(path)):
            try: os.rmdir(d)
            except OSError: pass
        return
    open(path, "w", encoding="utf-8").write(text)
n = 0
for name, where in places.items():
    if where is None:
        try: now = subprocess.run(["gsettings", "get", "org.gnome.desktop.interface", "icon-theme"], capture_output=True, text=True).stdout.strip().strip("'")
        except OSError: continue
    else:
        path, sec, key = where
        if not os.path.isfile(path): continue
        cp = configparser.RawConfigParser(strict=False); cp.optionxform = str
        try: cp.read(path)
        except configparser.Error: continue
        now = cp.get(sec, key) if cp.has_option(sec, key) else ""
    if not now or now not in mine: continue
    old = before.get(name, "")
    if old in packs: old = ""
    if where is None:
        subprocess.run(["gsettings", "set", "org.gnome.desktop.interface", "icon-theme", old] if old else ["gsettings", "reset", "org.gnome.desktop.interface", "icon-theme"], stderr=subprocess.DEVNULL)
    else:
        ini_edit(path, sec, key, old)
    n += 1
print(n)
PY
)"
    [ "${said:-0}" -gt 0 ] 2>/dev/null && done_ "your icon pack from before Monolith put back ($said place(s): GTK, Qt, KDE Plasma)"
fi
# (kitty's colours file, when it's Monolith's: emptied, so the include in kitty.conf still finds it)
if head -n 1 "$CONF/kitty/colors.conf" 2>/dev/null | grep -q '^# Monolith'; then
    : > "$CONF/kitty/colors.conf" && done_ "its colours taken out of kitty"
fi
# (and gone, when no kitty.conf takes it in: it was Monolith's alone)
if [ -f "$CONF/kitty/colors.conf" ] && [ ! -s "$CONF/kitty/colors.conf" ] && ! grep -qs 'colors\.conf' "$CONF/kitty/kitty.conf"; then
    rm -f "$CONF/kitty/colors.conf"; rmdir "$CONF/kitty" 2>/dev/null
fi
# (qt6ct/qt5ct folders Monolith made, left empty by the colours taken out above)
for q in qt6ct qt5ct; do rmdir "$CONF/$q/colors" "$CONF/$q" 2>/dev/null; done
# the shell stops (only this user's: the Quickshell one, or the native one)
stopped=false
for p in $(pgrep -u "$(id -u)" -f 'quickshell -p [^ ]*/shell/shell\.qml' 2>/dev/null); do pkill -P "$p" 2>/dev/null; kill "$p" 2>/dev/null && stopped=true; done
# (its keeper first: left running, it took the shell's going for a crash, tried to start a program
# that's no longer there, and opened a terminal saying "the shell keeps stopping" again and again)
pkill -u "$(id -u)" -f '^(/bin/)?sh [^ ]*/monolith native-run$' 2>/dev/null
pkill -u "$(id -u)" -x monolith-bar 2>/dev/null && stopped=true
[ "$stopped" = true ] && done_ "shell stopped"
# shells it replaced were backed up inside its folder: moved out before that goes
if [ -d "$SHELL_HOME/replaced" ] && [ -n "$(ls -A "$SHELL_HOME/replaced" 2>/dev/null)" ]; then
    mkdir -p "$HOME/monolith-replaced-shells"
    mv "$SHELL_HOME/replaced"/* "$HOME/monolith-replaced-shells/" 2>/dev/null
    note "the shells Monolith replaced were backed up; their files are now in ~/monolith-replaced-shells"
fi
rm -f "$BIN/monolith" "$BIN/monolith-bar" "$BIN/monolithd" "$BIN/monolith-next" "$BIN"/.monolith-bar.*
rm -rf "$SHELL_HOME" "$DATA/monolith-next" "$STATE/monolith" "$CACHE/monolith" "$CACHE/monolith-installer"
done_ "shell, command, state and caches removed"
rm -rf "$DATA/fonts/monolith"
command -v fc-cache >/dev/null && fc-cache -f >/dev/null 2>&1
for d in "$DATA"/icons/*/; do [ -f "$d/.monolith-icon-pack" ] && rm -rf "$d"; done
rm -f "$DATA/applications/monolith-appimages.desktop" "$DATA/applications/monolith-settings.desktop" "$DATA/applications/monolith-theme.desktop"
# Strata, the file manager: the program, its entry, icon and "show in folder" service (only when
# it's Strata's), and folders opening in it. Its settings (~/.config/strata: your own converters) stay
pkill -u "$(id -u)" -x strata 2>/dev/null
rm -f "$BIN/strata" "$BIN"/.strata.* "$DATA/applications/strata.desktop" "$DATA/icons/hicolor/scalable/apps/strata.svg"
grep -qs "strata --service" "$DATA/dbus-1/services/org.freedesktop.FileManager1.service" && rm -f "$DATA/dbus-1/services/org.freedesktop.FileManager1.service"
if [ -f "$CONF/mimeapps.list" ] && grep -q '^inode/directory=strata\.desktop;\?$' "$CONF/mimeapps.list"; then
    sed -i '/^inode\/directory=strata\.desktop;\?$/d' "$CONF/mimeapps.list"
    # (the one you had for folders before, back in its place (noted by the installer); none: your
    # desktop's own default, Dolphin on KDE Plasma)
    was="$folders_was"
    if [ -n "$was" ] && [ "$was" != "strata.desktop" ] && [ "$was" != "strata.desktop;" ]; then
        if grep -q '^\[Default Applications\]' "$CONF/mimeapps.list"; then
            sed -i "/^\[Default Applications\]/a inode/directory=$was" "$CONF/mimeapps.list"
        else
            printf '\n[Default Applications]\ninode/directory=%s\n' "$was" >> "$CONF/mimeapps.list"
        fi
    fi
fi
# (its drive mounting at login, when Settings → Drives had it on)
rm -f "$CONF/autostart/strata-automount.desktop"
rm -rf "$CACHE/strata" "$CACHE/monolith-strata-build"
# Vessel, the launcher for games and apps outside Steam, when it's Monolith's (its menu entry
# says so): the program, its entry and icon, and "open .exe files with Vessel" where that starts
# this program. Your library, settings, covers and prefixes (~/.config/vessel,
# ~/.local/share/vessel) stay; a Vessel open now keeps going till you close it
if grep -qsF "# Made by Monolith (Vessel)." "$DATA/applications/vessel.desktop"; then
    if grep -qsF -e "Exec=$BIN/vessel --open" -e "Exec='$BIN/vessel' --open" "$DATA/applications/vessel-open.desktop"; then
        rm -f "$DATA/applications/vessel-open.desktop"
        if grep -qs 'vessel-open\.desktop' "$CONF/mimeapps.list"; then
            awk '{ if (index($0, "vessel-open.desktop")) { gsub(/vessel-open\.desktop;?/, ""); if ($0 ~ /^[^=]*=$/) next } print }' \
                "$CONF/mimeapps.list" > "$CONF/mimeapps.list.vessel-new" \
                && mv -f "$CONF/mimeapps.list.vessel-new" "$CONF/mimeapps.list" || rm -f "$CONF/mimeapps.list.vessel-new"
        fi
    fi
    rm -f "$BIN/vessel" "$BIN"/.vessel.* "$DATA/applications/vessel.desktop" "$DATA/icons/hicolor/scalable/apps/vessel.svg"
fi
rm -rf "$CACHE/monolith-vessel-build"
# Bedrock, Monolith's compositor: the program and its start script (a Bedrock session running now
# keeps going till you log out), the keys Monolith made for it and its screen-sharing files.
# Your own ~/.config/bedrock/config.toml stays
rm -f "$BIN/bedrock" "$BIN"/.bedrock.* "$BIN/start-bedrock" "$CONF/bedrock/monolith.toml"
for f in "$CONF/xdg-desktop-portal/bedrock-portals.conf" "$CONF/xdg-desktop-portal-wlr/Bedrock"; do
    grep -qs "Made by Monolith" "$f" && rm -f "$f"
done
rm -rf "$CACHE/monolith-bedrock-build"
command -v update-desktop-database >/dev/null && update-desktop-database "$DATA/applications" >/dev/null 2>&1
done_ "fonts, icon packs and launcher entries removed"
# what it added to the shells' startup files: its own files, and only its own marked lines
[ "$(cat "$CONF/environment.d/monolith-qt.conf" 2>/dev/null)" = "QT_QPA_PLATFORMTHEME=qt6ct" ] && rm -f "$CONF/environment.d/monolith-qt.conf"
rm -f "$CONF/environment.d/60-monolith-path.conf" "$CONF/fish/conf.d/monolith.fish" "$CONF/fish/conf.d/monolith-fastfetch.fish"
for rc in "$HOME/.bashrc" "$HOME/.zshrc" "$HOME/.kshrc" "$HOME/.profile"; do
    [ -f "$rc" ] || continue
    if grep -q 'added by Monolith\|^# >>> monolith fastfetch' "$rc"; then
        sed -i -e '/# added by Monolith$/d' -e '/^# >>> monolith fastfetch/,/^# <<< monolith fastfetch <<</d' "$rc"
    fi
done
done_ "its lines taken out of your shell's startup files"
# foot's config and colours, when they're Monolith's (a foot.ini of your own stays)
if grep -qs '^# foot config from Monolith' "$CONF/foot/foot.ini"; then rm -f "$CONF/foot/foot.ini"; fi
if [ -f "$CONF/foot/colors.ini" ] && { [ ! -s "$CONF/foot/colors.ini" ] || grep -q '^# Monolith' "$CONF/foot/colors.ini"; }; then
    grep -qs 'colors.ini' "$CONF/foot/foot.ini" || rm -f "$CONF/foot/colors.ini"
fi
# (OpenBSD: the lines in ~/.profile that start Monolith on the first console)
if [ -f "$HOME/.profile" ] && grep -q '^# >>> monolith autostart' "$HOME/.profile"; then
    sed -i '/^# >>> monolith autostart/,/^# <<< monolith autostart <<</d' "$HOME/.profile" && done_ "Monolith no longer starts from ~/.profile"
fi
# fastfetch: the config from before Monolith back (the installer kept it as .pre-monolith)
if [ -f "$CONF/fastfetch/config.jsonc.pre-monolith" ]; then
    mv -f "$CONF/fastfetch/config.jsonc.pre-monolith" "$CONF/fastfetch/config.jsonc" && done_ "fastfetch's config from before Monolith put back"
fi
if [ "$keep_settings" = false ]; then
    rm -rf "$CONF/monolith"
    done_ "settings deleted"
else
    note "settings kept in ~/.config/monolith (delete that folder to remove them too)"
fi
echo

# a compositor it patched stays patched until its package is installed again
patched=""
f="$(command -v niri 2>/dev/null)"
[ -n "$f" ] && grep -aqE "WindowMinimizeRequested|aquamarine/underscan" "$f" 2>/dev/null && patched="niri"
for l in /usr/lib*/libaquamarine.so.*; do
    [ -f "$l" ] && [ ! -L "$l" ] && grep -aq "aquamarine/underscan" "$l" 2>/dev/null && { patched="$patched${patched:+ and }aquamarine"; break; }
done
if [ -n "$patched" ]; then
    case "$patched" in *" and "*) has=have ;; *) has=has ;; esac
    warn "$patched still $has Monolith's patches; your package manager's own build puts it back:"
    if command -v pacman >/dev/null; then note "sudo pacman -S ${patched/ and / }"
    elif command -v emerge >/dev/null; then note "remove /etc/portage/patches/*/{niri,aquamarine}*/monolith-* then: sudo emerge --oneshot ${patched/ and / }"
    elif command -v dnf >/dev/null; then note "sudo dnf distro-sync ${patched/ and / }"
    fi
fi
# desktops the installer built from their source (no package for them here): kept, like the
# packages, as you may go on using them; where they are said, to take them out by hand
built=""
for w in driftwm umbriel mango; do [ -x "/usr/local/bin/$w" ] && built="$built${built:+, }$w"; done
if [ -n "$built" ]; then
    note "built from source by Monolith and kept (still on the login screen): $built, in /usr/local"
    note "to remove one: delete its files in /usr/local/bin and /usr/local/share/wayland-sessions; /usr/local/lib/monolith-wm once none is left"
fi
echo "${G}${B}Monolith is removed.${X} Log out and pick another desktop at the login screen."
echo "${D}The packages it installed are still there (they may be used by other things); remove the ones you don't want with your package manager.${X}"
# (OpenBSD, FreeBSD, Chimera: the GNU tool links and the doas stand-in, last: the lines above may have used them)
rm -rf "$DATA/monolith-gnubin"
