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

# (careful edits of your files, and the record of the ones Monolith made)
[ -f "$(dirname "$0")/modules/edit.sh" ] || { echo "The uninstaller's other files aren't next to it ($(dirname "$0")/modules). Nothing was changed." >&2; exit 1; }
. "$(dirname "$0")/modules/edit.sh"

B=$'\e[1m'; G=$'\e[32m'; Y=$'\e[33m'; R=$'\e[31m'; C=$'\e[36m'; D=$'\e[2m'; X=$'\e[0m'
[ -t 1 ] || { B=; G=; Y=; R=; C=; D=; X=; }

CONF="${XDG_CONFIG_HOME:-$HOME/.config}"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
STATE="${XDG_STATE_HOME:-$HOME/.local/state}"
CACHE="${XDG_CACHE_HOME:-$HOME/.cache}"
BIN="$HOME/.local/bin"
# (the installer always puts the shell there, whatever XDG_DATA_HOME says)
SHELL_HOME="$HOME/.local/share/monolith"
NIRI_DIR="$CONF/niri"
HYPR_DIR="$CONF/hypr"
# (all mango reads, whatever XDG_CONFIG_HOME says)
MANGO_CONF="$HOME/.config/mango"
# (FreeBSD keeps sddm's settings and themes under /usr/local)
SDDM_ETC=/etc; SDDM_SHARE=/usr/share/sddm
[ "$(uname -s)" = FreeBSD ] && { SDDM_ETC=/usr/local/etc; SDDM_SHARE=/usr/local/share/sddm; }
SDDM_CONF="$SDDM_ETC/sddm.conf.d/10-monolith.conf"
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
for p in "$SHELL_HOME" "$BIN/monolith" "$BIN/monolith-bar" "$STATE/monolith" "$HOME/.local/state/monolith"; do [ -e "$p" ] || [ -L "$p" ] && installed=true; done
login_theme=false
{ [ -e "$SDDM_THEME" ] || [ -e "$SDDM_CONF" ] || [ -e /etc/pam.d/monolith ] || [ -e /usr/local/libexec/monolith-auth ] || [ -d /var/lib/monolith ]; } && login_theme=true
niri_backup="$(ls -d "${NIRI_DIR}_backup"/backup_* 2>/dev/null | sort | head -n 1)"
mango_on=false
[ -f "$MANGO_CONF/monolith/init.conf" ] && mango_on=true
drift_on=false
[ -f "$CONF/driftwm/monolith/keys" ] && drift_on=true
sway_on=false
[ -f "$CONF/sway/monolith/keys" ] && sway_on=true
umb_on=false
[ -f "$CONF/umbriel/monolith/keys" ] && umb_on=true
hypr_on=false
{ [ -f "$HYPR_DIR/monolith/init.lua" ] || [ -f "$HYPR_DIR/monolith/init.conf" ] || [ -f "$HYPR_DIR/monolith.lua" ] || [ -f "$HYPR_DIR/monolith.conf" ]; } && hypr_on=true

# (the desktops Monolith was on, before its lines come out of them: for the autostart entries below)
was_on=""
grep -rqs monolith "$NIRI_DIR" && was_on="niri Niri "
[ "$hypr_on" = true ] && was_on="${was_on}Hyprland "
[ "$mango_on" = true ] && was_on="${was_on}mango "
[ "$drift_on" = true ] && was_on="${was_on}driftwm DriftWM "
[ "$sway_on" = true ] && was_on="${was_on}sway "
[ "$umb_on" = true ] && was_on="${was_on}umbriel Umbriel "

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
[ -d /usr/share/plymouth/themes/monolith ] && echo "  • its boot animation: the one before it comes back (Plymouth itself stays)"
[ -d "$NIRI_DIR" ] && echo "  • niri: your config stays as it is; only Monolith's startup line and keybinds come out of it (no key for a terminal left: Monolith's stay, running the apps you have)"
[ "$hypr_on" = true ] && echo "  • Hyprland: your config stays as it is; only Monolith's part comes out (and lines it turned off are on again)"
[ "$mango_on" = true ] && echo "  • mango: your config stays as it is; only Monolith's part comes out (and lines it turned off are on again)"
[ "$drift_on" = true ] && echo "  • DriftWM: your own config (monolith/my-config.toml) becomes config.toml again"
[ "$umb_on" = true ] && echo "  • Umbriel: your own config (monolith/my-config.toml) becomes config.toml again"
[ "$sway_on" = true ] && echo "  • sway: your config stays as it is; only Monolith's line and folder come out (and lines it turned off are on again)"
echo
echo "Kept: your wallpapers, your AppImages and the packages Monolith installed (niri, kitty, …)."
echo "Your settings (~/.config/monolith) are kept unless you say otherwise below."
if [ -n "${NIRI_SOCKET:-}${HYPRLAND_INSTANCE_SIGNATURE:-}${BEDROCK_SOCKET:-}${MANGO_INSTANCE_SIGNATURE:-}${SWAYSOCK:-}" ]; then
    if pgrep -u "$(id -u)" -f 'quickshell -p [^ ]*/shell/shell\.qml' >/dev/null 2>&1 || pgrep -u "$(id -u)" -x monolith-bar >/dev/null 2>&1; then
        echo
        warn "You're using Monolith right now: its bar, dock and menus close when it's removed."
        warn "Log out afterwards and pick another desktop (Plasma, GNOME, …) at the login screen."
    fi
fi
# (Bedrock goes with Monolith: with no other desktop on the login screen there's only a text console left)
if [ -x "$BIN/bedrock" ]; then
    others=false
    for f in {/usr/share,/usr/local/share,/run/current-system/sw/share,"$DATA"}/{wayland-sessions,xsessions}/*.desktop; do
        [ -e "$f" ] || continue
        case "${f##*/}" in bedrock.desktop | monolith.desktop) ;; *) others=true ;; esac
    done
    if [ "$others" = false ]; then
        echo
        warn "Bedrock is the only desktop on this computer, and it goes with Monolith: after you log"
        warn "out there's nothing to log in to but a text console. Install another desktop first"
        warn "(your package manager has them; monolith new wm does it too)."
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
        # (another account with $1 in its ~/.local/bin: what serves every account stays then)
        account_with() {
            { getent passwd 2>/dev/null || cat /etc/passwd; } | awk -F: -v me="$HOME" '$3 >= 1000 && $6 != me && $6 != "/" {print $6}' | sort -u \
                | while IFS= read -r h; do sudo -n test -x "$h/.local/bin/$1" </dev/null 2>/dev/null && { echo "$h"; break; }; done
        }
        # (SDDM's own settings back as they were, going by the installer's record: sddm.sh)
        . "$(dirname "$0")/modules/sddm.sh"
        shared="$(account_with monolith-bar)"
        if [ -n "$shared" ]; then
            # (its login theme, its lock screen's password check, its entry on the login screen)
            note "Monolith's login screen and lock screen files stay: another account uses them ($shared)"
            sddm_nopass_on "$(id -un)" && sddm_nopass_del "$(id -un)" && done_ "the login screen asks for your password again"
        else
        sddm_undo
        [ "$(cat /var/lib/monolith/plymouth 2>/dev/null)" = off ] && note "Plymouth stays off, as you set it: \"plymouth.enable=0\" among the kernel's options. Take it out there to have it back"
        # (the boot animation, before the folder that knows what was there before it)
        if [ -d /usr/share/plymouth/themes/monolith ] && [ -f "$(dirname "$0")/modules/boot.sh" ]; then
            . "$(dirname "$0")/modules/boot.sh"
            maker="$(boot_maker)"
            why="$(boot_refuse "$maker")"
            if [ -n "$why" ]; then
                note "Monolith's boot animation stays. ${why%% Take the*}"
            elif boot_begin images; then
                # (whatever stops half way: what this computer starts from goes back as it was)
                trap 'trap "" INT TERM HUP; boot_back boot; exit 130' INT TERM HUP
                BOOT_SIGN_LATER=true
                if boot_undo; then
                    echo "Making the start-up image again without the boot animation, which can take a minute..."
                    if [ -n "$maker" ] && boot_rebuild "$maker" >/dev/null 2>&1 && { ! boot_signed || boot_signed_again >/dev/null; }; then
                        boot_end
                        if $BOOT_TEXT; then done_ "the boot animation is out: this computer starts with plain text again, as before"; else done_ "the boot animation is \"$BOOT_WAS\" again"; fi
                    elif [ -z "$maker" ]; then boot_end; note "The boot animation is out once the start-up image is made again: that couldn't be done here"
                    elif boot_back boot; then note "The start-up image couldn't be made again, so the one from before is back: the boot animation shows until your next kernel update"
                    else note "Your boot files couldn't be put back. Their copies are in /var/lib/monolith/boot-undo: put them back BEFORE you restart"; boot_copies=true; fi
                    [ -z "$BOOT_STAYS" ] || note "These couldn't be taken out by themselves (they do no harm): $BOOT_STAYS"
                else boot_back && note "Monolith's boot animation couldn't be taken out: everything about it is as it was"; fi
                trap - INT TERM HUP
            else note "Monolith's boot animation stays: copies of your boot files couldn't be made first"
            fi
        fi
        [ "${boot_copies:-false}" = true ] || sudo rm -rf /var/lib/monolith
        [ -e /etc/pam.d/monolith ] && sudo rm -f /etc/pam.d/monolith && done_ "lock screen sign-in file removed (/etc/pam.d/monolith)"
        # (OpenBSD and FreeBSD: the lock screen's password helper)
        [ -e /usr/local/libexec/monolith-auth ] && sudo rm -f /usr/local/libexec/monolith-auth && done_ "lock screen password helper removed (/usr/local/libexec/monolith-auth)"
        fi
        # (Bedrock's login-screen entry and what it starts, when Monolith's installer made them. One
        # entry serves every account: kept while another account has Bedrock)
        other="$(account_with start-bedrock)"
        for f in /usr/share/wayland-sessions/bedrock.desktop /usr/local/share/wayland-sessions/bedrock.desktop /usr/local/bin/monolith-start-bedrock; do
            grep -qs "Made by Monolith's installer (Bedrock)" "$f" || continue
            if [ -n "$other" ]; then note "Bedrock stays on the login screen: another account uses it ($other)"; break; fi
            sudo rm -f "$f" && case "$f" in *.desktop) done_ "Bedrock taken off the login screen ($f)" ;; esac
        done
        # (the login screen's "Monolith" entry: session.sh)
        for f in /usr/share/wayland-sessions/monolith.desktop /usr/local/share/wayland-sessions/monolith.desktop /usr/local/bin/monolith-start-session; do
            [ -z "$shared" ] && grep -qs "Made by Monolith's installer (Monolith's session)" "$f" || continue
            sudo rm -f "$f" && case "$f" in *.desktop) done_ "Monolith taken off the login screen ($f)" ;; esac
        done
    else
        warn "skipped (no password given): remove these by hand later:"
        note "sudo rm -rf $SDDM_THEME /var/lib/monolith; sudo rm -f $SDDM_CONF /etc/pam.d/monolith /usr/local/libexec/monolith-auth /usr/share/wayland-sessions/bedrock.desktop /usr/local/bin/monolith-start-bedrock /usr/share/wayland-sessions/monolith.desktop /usr/local/bin/monolith-start-session"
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
        ( C_GREEN=$G; C_YELLOW=$Y; C_RED=$R; C_CYAN=$C; RESET=$X; . "$mod"; HYPR_BACKUP="/nonexistent/monolith-keep-current"; hypr_undo >/dev/null ) \
            && done_ "Monolith's part taken out of your Hyprland config" \
            || warn "Hyprland: Monolith's part couldn't be taken out of its config"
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
        ( C_GREEN=$G; C_YELLOW=$Y; C_RED=$R; C_CYAN=$C; RESET=$X; . "$mod"; MANGO_BACKUP="/nonexistent/monolith-keep-current"; mango_undo >/dev/null ) \
            && done_ "Monolith's part taken out of your mango config" \
            || warn "mango: Monolith's part couldn't be taken out of its config"
        [ -d "$MANGO_CONF.before-monolith" ] && note "your mango config from before Monolith is still in ~/.config/mango.before-monolith, if you ever want it"
    else
        warn "mango: Monolith's part is in $MANGO_CONF/monolith; remove it and the line that loads it from config.conf"
    fi
fi
# DriftWM: your own config back as config.toml, Monolith's folder out (the backup from before
# Monolith stays where it is)
if [ "$drift_on" = true ]; then
    mod=""
    for m in "$SHELL_HOME/install/modules/drift.sh" "$(dirname "$0")/modules/drift.sh"; do [ -f "$m" ] && { mod="$m"; break; }; done
    if [ -n "$mod" ]; then
        ( C_GREEN=$G; C_YELLOW=$Y; C_RED=$R; C_CYAN=$C; RESET=$X; . "$mod"; DRIFT_BACKUP="/nonexistent/monolith-keep-current"; drift_undo >/dev/null ) \
            && done_ "Your own DriftWM config is config.toml again" \
            || warn "DriftWM: Monolith's part couldn't be taken out of its config"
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
        ( C_GREEN=$G; C_YELLOW=$Y; C_RED=$R; C_CYAN=$C; RESET=$X; . "$mod"; UMB_BACKUP="/nonexistent/monolith-keep-current"; umb_undo >/dev/null ) \
            && done_ "Your own Umbriel config is config.toml again" \
            || warn "Umbriel: Monolith's part couldn't be taken out of its config"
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
        ( C_GREEN=$G; C_YELLOW=$Y; C_RED=$R; C_CYAN=$C; RESET=$X; . "$mod"; sway_undo >/dev/null ) \
            && done_ "Monolith's part taken out of your sway config" \
            || warn "sway: Monolith's part couldn't be taken out of its config"
        [ -d "$CONF/sway.before-monolith" ] && note "your sway config from before Monolith is still in ~/.config/sway.before-monolith, if you ever want it"
    else
        warn "sway: Monolith's part is in $CONF/sway/monolith; remove it and the include line at the end of your sway config"
    fi
fi
# niri: your config as it is now, only Monolith's lines out (the backup from before Monolith stays where it is)
if [ -d "$NIRI_DIR" ]; then
    # (its start line and its keys, which would now run a command that's gone, out of every .kdl file
    # there; what it turned off or took over from another shell is yours again: niri.sh, merge_keys.py)
    mod="" n=""
    for m in "$SHELL_HOME/install/modules/niri.sh" "$(dirname "$0")/modules/niri.sh"; do grep -qs '^niri_undo()' "$m" && { mod="$m"; break; }; done
    if [ -n "$mod" ]; then n="$( C_GREEN=$G; C_YELLOW=$Y; C_RED=$R; C_CYAN=$C; RESET=$X; . "$mod"; niri_undo )"; fi
    case "$n" in '' | *[!0-9]*) n=0; warn "niri: Monolith's part couldn't be taken out of its config" ;; esac
    [ "$n" -gt 0 ] && done_ "Monolith's lines taken out of $n niri config file(s) (each kept as .before-uninstall)"
    [ -n "$niri_backup" ] && note "your niri config from before Monolith is still there. To go back to it: mv ~/.config/niri ~/.config/niri.monolith && cp -r ${niri_backup/#$HOME/\~} ~/.config/niri"
fi
echo

# other shells the installer kept out of niri and Hyprland sessions: let back in
n=0
while IFS= read -r f; do
    [ -f "$f" ] && [ "$(basename "$f")" = monolith-off.conf ] || continue
    rm -f "$f"; rmdir "$(dirname "$f")" 2>/dev/null; n=$((n + 1))
done < <(printf '%s\n' "$CONF"/systemd/user/*.d/monolith-off.conf "$HOME"/.config/systemd/user/*.d/monolith-off.conf
    awk -F '\t' '$1 == "unit" { print $2 }' "$STATE/monolith/quieted" "$HOME/.local/state/monolith/quieted" 2>/dev/null)
[ "$n" -gt 0 ] && { command -v systemctl >/dev/null && systemctl --user daemon-reload 2>/dev/null; done_ "$n other shell service(s) start in niri and Hyprland again"; }
# (autostart entries Monolith kept out of its desktops: other shells' (migrate.sh) and KDE's
# xwaylandvideobridge (the shell). Its desktops come out of NotShowIn=, in whatever order and mix
# they were added (only "niri;Niri;Hyprland;" was taken out, the bridge's "niri;Niri;mango;Hyprland;"
# never). Only the names Monolith added, where it noted them (its state folder's "quieted", or, from
# before that was kept, the names of the desktops it was on): a desktop you kept a bar out of yourself
# stays kept out. A copy of the system's entry that's then the same as it is deleted: a copy left in
# ~/.config/autostart overrides the system's own on every desktop, KDE Plasma's too. Nothing else
# in ~/.config/autostart is touched)
rx=""
for m in "$SHELL_HOME/install/modules/migrate.sh" "$(dirname "$0")/modules/migrate.sh"; do
    [ -f "$m" ] && { rx="$(sed -n "s/^OTHER_SHELLS_RX='\(.*\)'$/\1/p" "$m" | head -n 1)"; [ -n "$rx" ] && break; }
done
n="$(MONOLITH_RX="$rx" MONOLITH_ON="$was_on" python3 - "$CONF/autostart" "${XDG_CONFIG_DIRS:-/etc/xdg}" "$STATE/monolith/quieted" "$HOME/.local/state/monolith/quieted" 2>/dev/null <<'PY'
import os, re, sys
auto, dirs = sys.argv[1], [d for d in sys.argv[2].split(":") if d] + ["/etc/xdg"]
rx = os.environ.get("MONOLITH_RX", "")
was_on = set(os.environ.get("MONOLITH_ON", "").split())
noted = {}
for rec in set(sys.argv[3:]):
    try:
        for l in open(rec, encoding="utf-8", errors="replace"):
            p = l.rstrip("\n").split("\t")
            if p[0] == "autostart" and len(p) > 2:
                noted.setdefault(os.path.realpath(p[1]), set()).update(x for x in p[2].split(";") if x)
    except OSError:
        pass
def names(l): return [x.strip() for x in l.split("=", 1)[1].split(";") if x.strip()]
def key(l): return l.split("=", 1)[0].strip() if "=" in l and not l.lstrip().startswith("#") else ""
def flat(text):
    # (for comparing with the system's own: the list however it's written)
    return "\n".join("NotShowIn=" + ";".join(names(l)) if key(l) == "NotShowIn" else l for l in text.strip().split("\n"))
n = 0
files = {os.path.join(auto, x) for x in (os.listdir(auto) if os.path.isdir(auto) else [])}
files |= {f for f in noted if f not in {os.path.realpath(x) for x in files}}
for f in sorted(files):
    name = os.path.basename(f)
    if not name.endswith(".desktop") or not os.path.isfile(f):
        continue
    text = open(f, encoding="utf-8", errors="surrogateescape").read()
    ex = next((l[5:] for l in text.splitlines() if l.startswith("Exec=")), "")
    bridge = "xwaylandvideobridge" in name.lower() or "xwaylandvideobridge" in ex.lower()
    shell = bool(rx) and "monolith" not in ex and re.search(r"(^|[^a-z0-9])(%s)([^a-z0-9]|$)|(qs|quickshell) +(-c|--config)" % rx, ex, re.I)
    ours = noted.get(os.path.realpath(f))
    if ours is None:
        if not (bridge or shell):
            continue
        ours = {"niri", "Niri", "Hyprland", "mango"} if bridge else was_on
    out, changed, sec = [], False, ""
    for l in text.split("\n"):
        if l.strip().startswith("["):
            sec = l.strip()
        elif sec == "[Desktop Entry]" and key(l) == "NotShowIn":
            have = names(l)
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
    try:
        if sysf and flat(open(sysf, encoding="utf-8", errors="surrogateescape").read()) == flat(new):
            os.remove(f)
        else:
            at = os.path.realpath(f)
            tmp = at + ".monolith-new"
            open(tmp, "w", encoding="utf-8", errors="surrogateescape").write(new)
            os.replace(tmp, at)
    except OSError:
        continue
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
# (Settings -> Terminal: its file and the line that takes it in, out of kitty, foot, Ghostty and
# Alacritty: their configs are again as they were)
if [ -f "$SHELL_HOME/shell/scripts/terminal.py" ] && command -v python3 >/dev/null && [ -n "$(ls "$CONF"/{kitty,foot,ghostty,alacritty}/monolith-terminal* 2>/dev/null)" ]; then
    python3 "$SHELL_HOME/shell/scripts/terminal.py" apply '{}' >/dev/null 2>&1 && done_ "its settings taken out of your terminal"
fi
# (your icon pack back: in GTK, Qt and KDE Plasma's own kdeglobals, where Monolith's Settings set
# one. Only where it still shows the one Monolith set, or one of Monolith's packs, which go below:
# a pack you picked since in Plasma stays. Nothing noted (set up before this was kept): a place
# naming one of Monolith's packs goes back to the desktop's own default, not to a missing pack)
packs_used=""
if command -v python3 >/dev/null; then
    said="$(python3 - "$STATE/monolith" "$CONF" "$DATA/icons" 2>/dev/null <<'PY'
import configparser, os, re, shutil, subprocess, sys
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
def ini_now(path, sec, key):
    # (as the reader sees it: spaces around the "=", the last one when there are several. None: it
    # can't be read)
    cp = configparser.RawConfigParser(strict=False); cp.optionxform = str
    try:
        with open(path, encoding="utf-8", errors="surrogateescape") as f: cp.read_file(f)
    except (configparser.Error, OSError): return None
    return cp.get(sec, key) if cp.has_option(sec, key) else ""
def ini_edit(path, sec, key, val):
    # (only that setting changed or taken out, every line that sets it: the rest of the file as it is)
    lines = open(path, encoding="utf-8", errors="surrogateescape").read().split("\n")
    out, in_s, done = [], False, False
    for l in lines:
        t = l.strip()
        if t.startswith("[") and t.endswith("]"):
            in_s = t == "[%s]" % sec
        elif in_s and re.match(re.escape(key) + r"[ \t]*[=:]", t):
            if val and not done: out.append("%s=%s" % (key, val))
            done = True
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
    at = os.path.realpath(path)
    tmp = at + ".monolith-new"
    open(tmp, "w", encoding="utf-8", errors="surrogateescape").write(text)
    shutil.copymode(at, tmp)
    os.replace(tmp, at)
used = set()
n = 0
for name, where in places.items():
    if where is None:
        try: now = subprocess.run(["gsettings", "get", "org.gnome.desktop.interface", "icon-theme"], capture_output=True, text=True).stdout.strip().strip("'")
        except OSError: continue
    else:
        path, sec, key = where
        if not os.path.isfile(path): continue
        now = ini_now(path, sec, key)
    if not now or now not in mine: continue
    old = before.get(name, "")
    if old in packs: old = ""
    if where is None:
        subprocess.run(["gsettings", "set", "org.gnome.desktop.interface", "icon-theme", old] if old else ["gsettings", "reset", "org.gnome.desktop.interface", "icon-theme"], stderr=subprocess.DEVNULL)
    else:
        try: ini_edit(path, sec, key, old)
        except OSError: pass
        # (looked at again: one that still names it isn't put back, and its pack stays)
        if os.path.isfile(path) and ini_now(path, sec, key) == now != old:
            if now in packs: used.add(now)
            continue
    n += 1
print(n)
print("\n".join(sorted(used)))
PY
)"
    packs_used="$(printf '%s\n' "$said" | sed 1d)"; said="$(printf '%s\n' "$said" | head -n 1)"
    [ "${said:-0}" -gt 0 ] 2>/dev/null && done_ "your icon pack from before Monolith put back ($said place(s): GTK, Qt, KDE Plasma)"
fi
# (kitty's colours file, when it's Monolith's: emptied, so the include in kitty.conf still finds it)
if head -n 1 "$CONF/kitty/colors.conf" 2>/dev/null | grep -q '^# Monolith'; then
    if [ -f "$CONF/kitty/colors.conf.before-monolith" ]; then mv -f "$CONF/kitty/colors.conf.before-monolith" "$CONF/kitty/colors.conf" && done_ "your own kitty colours put back"
    else : > "$CONF/kitty/colors.conf" && done_ "its colours taken out of kitty"; fi
fi
# (and gone, when no kitty.conf takes it in: it was Monolith's alone)
if [ -f "$CONF/kitty/colors.conf" ] && [ ! -s "$CONF/kitty/colors.conf" ] && ! grep -qs 'colors\.conf' "$CONF/kitty/kitty.conf"; then
    rm -f "$CONF/kitty/colors.conf"; rmdir "$CONF/kitty" 2>/dev/null
fi
# (qt6ct/qt5ct folders Monolith made, left empty by the colours taken out above)
for q in qt6ct qt5ct; do rmdir "$CONF/$q/colors" "$CONF/$q" 2>/dev/null; done
# (fastfetch's config, still as Monolith wrote it? Asked while its script and colours are here)
ff_ours="$(python3 "$SHELL_HOME/shell/scripts/fastfetch.py" intact 2>/dev/null)"
# the shell stops (only this user's: the Quickshell one, or the native one)
stopped=false
for p in $(pgrep -u "$(id -u)" -f 'quickshell -p [^ ]*/shell/shell\.qml' 2>/dev/null); do pkill -P "$p" 2>/dev/null; kill "$p" 2>/dev/null && stopped=true; done
# (its keeper first: left running, it took the shell's going for a crash, tried to start a program
# that's no longer there, and opened a terminal saying "the shell keeps stopping" again and again)
pkill -u "$(id -u)" -f '^(/bin/)?sh [^ ]*/monolith native-run$' 2>/dev/null
pkill -u "$(id -u)" -x monolith-bar 2>/dev/null && stopped=true
[ "$stopped" = true ] && done_ "shell stopped"
# Strata, Vessel and Chisel, when they're the ones Monolith installed: each one's own installer takes
# it out, as `monolith strata remove`, `monolith vessel remove` and `monolith chisel remove` do (their windows go on till you close
# them; the settings of both, and Vessel's library, covers and prefixes, stay). Before the shell's
# folder goes: they're in it, else in the copy of Monolith this was started from
take_out() { # name
    local n="$1" d g="" out r=0 l beside=""
    [ -e "$BIN/$n" ] || [ -e "$DATA/applications/$n.desktop" ] || return 0
    d="$(cd "$(dirname "$0")" && pwd -P)" || return 0
    # (the checkout's own only when this is in one: copied to /tmp/tmp.XXXX and run there, "beside it"
    # was /tmp/monolith, a folder anybody on this computer can make and put a script of theirs in)
    [ "${d##*/}" != install ] || beside="$d/../monolith/native/$n/get.sh"
    for g in "$beside" "$d/$n-get.sh" "$SHELL_HOME/install/$n-get.sh"; do
        [ -n "$g" ] || continue
        # (one that knows --ours: an older one takes out one of your own too)
        grep -qs -- '--ours)' "$g" && break
        g=""
    done
    if [ -n "$g" ]; then
        out="$(sh "$g" --remove --ours < /dev/null 2>&1)" || r=1
        [ -z "$out" ] || while IFS= read -r l; do if [ $r = 0 ]; then note "$l"; else warn "$l"; fi; done <<< "$out"
        [ $r = 0 ] && return 0
    fi
    warn "${n^} wasn't taken out. To do it later: curl -fsSL https://raw.githubusercontent.com/apolloKapa/monolith/main/monolith/native/$n/get.sh | sh -s -- --remove"
    return 1
}
take_out strata && [ ! -e "$BIN/strata" ] && rm -rf "$CACHE/strata"
take_out vessel
take_out chisel
rm -rf "$CACHE/monolith-strata-build" "$CACHE/monolith-vessel-build" "$CACHE/monolith-chisel-build"
# shells it replaced were backed up inside its folder by older versions: moved out before that goes,
# next to the ones backed up since (~/.local/share/monolith-replaced, which stays). One that can't be
# moved stays where it is, and so does its folder
kept="$HOME/.local/share/monolith-replaced"; stuck=""
for d in "$SHELL_HOME/replaced" "$SHELL_HOME.old/replaced" "$SHELL_HOME.new/replaced"; do
    [ -n "$(ls -A "$d" 2>/dev/null)" ] || continue
    mkdir -p "$kept" 2>/dev/null
    for f in "$d"/* "$d"/.[!.]*; do
        [ -e "$f" ] || [ -L "$f" ] || continue
        to="$kept/$(basename "$f")"; i=2
        while [ -e "$to" ] || [ -L "$to" ]; do to="$kept/$(basename "$f")-$i"; i=$((i + 1)); done
        [ -d "$kept" ] && mv "$f" "$to" 2>/dev/null || stuck="$stuck
$f"
    done
done
if [ -n "$(ls -A "$kept" 2>/dev/null)" ]; then
    note "the shells Monolith replaced were backed up; their files are in ~/.local/share/monolith-replaced (kept)"
fi
[ -n "$stuck" ] && warn "couldn't be moved to $kept, so they stay where they are:$stuck"
# a folder of Monolith's shell gone, when that's what it is; what couldn't be moved out of it stays
drop_shell_dir() {
    local f
    [ -e "$1" ] || [ -L "$1" ] || return 0
    if ! { [ -e "$1/bin/monolith" ] || [ -f "$1/install/source.env" ] || [ -f "$1/version.txt" ] || [ -d "$1/shell/scripts" ] || [ -d "$1/src/scripts" ]; }; then
        rmdir "$1" 2>/dev/null || [ -d "$1/replaced" ] || warn "$1 doesn't look like Monolith's, so it was left"
        return 0
    fi
    if [ -n "$(ls -A "$1/replaced" 2>/dev/null)" ]; then
        for f in "$1"/* "$1"/.[!.]*; do [ "$(basename "$f")" = replaced ] || rm -rf "$f"; done
    else rm -rf "$1"; fi
}
rm -f "$BIN/monolith" "$BIN/monolith-bar" "$BIN/monolithd" "$BIN/monolith-next" "$BIN"/.monolith-bar.*
for d in "$SHELL_HOME" "$SHELL_HOME.old" "$SHELL_HOME.new"; do drop_shell_dir "$d"; done
# (the title bars' plugin is built in XDG_DATA_HOME)
if [ "$DATA/monolith" != "$SHELL_HOME" ] && [ -d "$DATA/monolith/plugins" ]; then
    rm -f "$DATA/monolith/plugins"/hyprbars.*; rmdir "$DATA/monolith/plugins" "$DATA/monolith" 2>/dev/null
fi
rm -rf "$HOME/.local/share/monolith-next" "$HOME/.local/share/monolith-before" "$CACHE/monolith" "$CACHE/monolith-installer" "$CACHE/monolith-installer.new"
# (its state folder goes last: what's below still reads its notes)
if [ -e "$BIN/monolith" ] || [ -L "$BIN/monolith" ] || [ -e "$SHELL_HOME/bin" ]; then warn "some of its files couldn't be deleted: look at $BIN/monolith and $SHELL_HOME"
else done_ "shell, command, state and caches removed"; fi
rm -rf "$DATA/fonts/monolith" "$DATA/fonts/monolith-microsoft"
rm -f "${XDG_CONFIG_HOME:-$HOME/.config}/fontconfig/conf.d/60-monolith-microsoft.conf"
command -v fc-cache >/dev/null && fc-cache -f >/dev/null 2>&1
# (the cursor theme you use now stays, though Monolith brought it: gone, the pointer would be the plain one)
cursor_now="$(gsettings get org.gnome.desktop.interface cursor-theme 2>/dev/null | tr -d "'")"
for d in "$DATA"/icons/*/; do
    [ -f "$d/.monolith-icon-pack" ] || continue
    if [ -n "$cursor_now" ] && [ "$(basename "$d")" = "$cursor_now" ] && [ -d "$d/cursors" ]; then rm -f "$d/.monolith-icon-pack"; continue; fi
    if [ -n "$packs_used" ] && printf '%s\n' "$packs_used" | grep -qxF -e "$(basename "$d")"; then
        warn "the icon pack $(basename "$d") is still set in GTK, Qt or KDE Plasma and couldn't be changed there: kept in $DATA/icons"
    else rm -rf "$d"; fi
done
rm -f "$DATA/applications/monolith-appimages.desktop" "$DATA/applications/monolith-settings.desktop" "$DATA/applications/monolith-theme.desktop" "$DATA/applications/monolith-phone.desktop" "$DATA/applications/monolith-clips.desktop" "$DATA/applications/monolith-clicker.desktop"
# Bedrock, Monolith's compositor: the program and its start script (a Bedrock session running now
# keeps going till you log out), the keys Monolith made for it and its screen-sharing files.
# Your own ~/.config/bedrock/config.toml stays, and keymap.kdl (it is only there with keys you changed)
rm -f "$BIN/bedrock" "$BIN"/.bedrock.* "$BIN/start-bedrock" "$CONF/bedrock/monolith.toml"
for f in "$CONF/xdg-desktop-portal/bedrock-portals.conf" "$CONF/xdg-desktop-portal-wlr/Bedrock" "$DATA/xdg-desktop-portal/portals/bedrock.portal"; do
    grep -qs "Made by Monolith" "$f" && rm -f "$f"
done
rm -rf "$CACHE/monolith-bedrock-build"
command -v update-desktop-database >/dev/null && update-desktop-database "$DATA/applications" >/dev/null 2>&1
done_ "fonts, icon packs and launcher entries removed"
# what it added to the shells' startup files: its own files, and only its own marked lines
[ "$(cat "$CONF/environment.d/monolith-qt.conf" 2>/dev/null)" = "QT_QPA_PLATFORMTHEME=qt6ct" ] && rm -f "$CONF/environment.d/monolith-qt.conf"
# (files the installer made: gone when they're still as it made them. drop_made FILE TEXT: TEXT is
# what it writes, for one from before it kept a record)
drop_made() {
    local r=0
    [ -e "$1" ] || [ -L "$1" ] || return 0
    made_same "$1" || r=$?
    if [ "$r" = 0 ] || { [ "$r" = 2 ] && [ "$(cat "$1" 2>/dev/null)" = "$2" ]; }; then rm -f "$1"
    else note "$1 has changes of yours, or was there before Monolith: kept"; fi
}
drop_made "$CONF/environment.d/60-monolith-path.conf" '# Added by the Monolith installer: its command (monolith) lives here
PATH=$HOME/.local/bin:${PATH}'
seen=""
for f in "$CONF/fish/conf.d/monolith.fish" "$HOME/.config/fish/conf.d/monolith.fish"; do
    [ "$f" != "$seen" ] || continue
    seen="$f"
    drop_made "$f" "# added by Monolith: the monolith command
fish_add_path -g $HOME/.local/bin"
done
f="$CONF/fish/conf.d/monolith-fastfetch.fish"; r=0
made_same "$f" || r=$?
# (one of an older version's, which changed over time: fish doesn't read it under the other name)
if [ "$r" = 2 ] && grep -qs '^# Added by the Monolith installer' "$f"; then
    mv -f "$f" "$f.before-uninstall" && note "fish's fastfetch greeting is off; its file is kept as $f.before-uninstall"
else drop_made "$f" ""; fi
# drop_block FILE START END: Monolith's own lines, between its two markers. One of them gone: what's
# yours in there can't be told apart, so nothing is touched
drop_block() {
    local r=0
    marked_block_drop "$1" "$2" "$3" || r=$?
    case "$r" in
        2) warn "$1: Monolith's lines there have lost one of their two marker lines, so the file was left as it is. Take them out by hand: from \"$2 …\" to \"$3\"" ;;
        3) warn "$1 couldn't be written; Monolith's lines are still in it, from \"$2 …\" to \"$3\"" ;;
    esac
    return "$r"
}
for rc in "$HOME/.bashrc" "$HOME/.zshrc" "$HOME/.kshrc" "$HOME/.profile"; do
    [ -f "$rc" ] || continue
    if grep -q '# added by Monolith$' "$rc"; then file_through "$rc" sed '/# added by Monolith$/d' || warn "$rc couldn't be written; the lines ending in \"# added by Monolith\" are still in it"; fi
    drop_block "$rc" '# >>> monolith fastfetch' '# <<< monolith fastfetch <<<'
done
done_ "its lines taken out of your shell's startup files"
# foot's config and colours, when they're Monolith's (a foot.ini of your own, or one you changed,
# stays, with the colours it takes in)
if grep -qs '^# foot config from Monolith' "$CONF/foot/foot.ini"; then
    # (one from before the record was kept: the one version there was)
    if ! made_same "$CONF/foot/foot.ini" && [ "$(cksum < "$CONF/foot/foot.ini")" = "2322968640 509" ]; then rm -f "$CONF/foot/foot.ini"; fi
    drop_made "$CONF/foot/foot.ini" ""
fi
if [ -f "$CONF/foot/colors.ini.before-monolith" ] && { [ ! -s "$CONF/foot/colors.ini" ] || grep -q '^# Monolith' "$CONF/foot/colors.ini"; }; then
    mv -f "$CONF/foot/colors.ini.before-monolith" "$CONF/foot/colors.ini" && done_ "your own foot colours put back"
fi
if [ -f "$CONF/foot/colors.ini" ] && { [ ! -s "$CONF/foot/colors.ini" ] || grep -q '^# Monolith' "$CONF/foot/colors.ini"; }; then
    grep -qs 'colors.ini' "$CONF/foot/foot.ini" || rm -f "$CONF/foot/colors.ini"
fi
# (OpenBSD: the lines in ~/.profile that start Monolith on the first console)
drop_block "$HOME/.profile" '# >>> monolith autostart' '# <<< monolith autostart <<<' && done_ "Monolith no longer starts from ~/.profile"
# fastfetch: the config from before Monolith back (older installers kept it as .pre-monolith). Not
# over one you changed since
if [ -f "$CONF/fastfetch/config.jsonc.pre-monolith" ]; then
    if [ "$ff_ours" = yes ] || [ ! -e "$CONF/fastfetch/config.jsonc" ]; then
        mv -f "$CONF/fastfetch/config.jsonc.pre-monolith" "$CONF/fastfetch/config.jsonc" && done_ "fastfetch's config from before Monolith put back"
    else
        note "fastfetch's config was changed since Monolith made it, so it's kept: $CONF/fastfetch/config.jsonc"
        note "the one from before Monolith is next to it: $CONF/fastfetch/config.jsonc.pre-monolith"
    fi
fi
rm -rf "$STATE/monolith" "$HOME/.local/state/monolith"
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
for w in driftwm umbriel mango niri; do [ -x "/usr/local/bin/$w" ] && built="$built${built:+, }$w"; done
if [ -n "$built" ]; then
    note "built from source by Monolith and kept (still on the login screen): $built, in /usr/local"
    note "to remove one: delete its files in /usr/local/bin and /usr/local/share/wayland-sessions; /usr/local/lib/monolith-wm once none is left"
fi
echo "${G}${B}Monolith is removed.${X} Log out and pick another desktop at the login screen."
echo "${D}The packages it installed are still there (they may be used by other things); remove the ones you don't want with your package manager.${X}"
# (OpenBSD, FreeBSD, Chimera: the GNU tool links and the doas stand-in, last: the lines above may have used them)
rm -rf "$DATA/monolith-gnubin"
