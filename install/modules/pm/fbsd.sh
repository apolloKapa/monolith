#!/usr/bin/env bash
# pkg backend (FreeBSD). The rest of the installer speaks Arch package names; fbsd-map.txt turns
# them into FreeBSD's. FreeBSD has niri, Hyprland, mango, sway and SwayFX, and sddm.
# Root: sudo when it's installed and set up, else doas (with sudo's words carried over by a small
# stand-in); a fresh FreeBSD has neither, and the installer says what to do as root (su -).
# The tools the scripts were written with (GNU coreutils, sed, grep, find, awk) come as packages
# under g-names; the installer and the monolith command find them under their usual names in a
# folder of links. The shell is built here with the rust package (the release's build is Linux's).
# Sound is OSS (mixer(8), the base system's); the lock screen's password check is a small
# set-user-ID helper (native/freebsd/monolith-auth.c: pam_unix reads the hashes only as root).

FBSD_MAP_FILE="$PM_MODULES_DIR/fbsd-map.txt"

PM_BOOTSTRAP_TOOLS=(fzf jq curl git python bash coreutils gsed gnugrep findutils gawk)
# (D-Bus, seatd for a compositor's access to the screen, polkit; the GNU tools; sndio's aucat
# plays Monolith's sounds straight to OSS; drm-kmod has the graphics drivers; mesa's)
PM_EXTRA_PKGS=(dbus seatd polkit gsed gnugrep findutils gawk sndio drm-kmod mesa-dri xwayland font-dejavu)
PM_SDDM_EXTRA_PKGS=()
PM_SDDM_WAYLAND_DEFAULT=false

declare -gA FBSD_MAP=()
while read -r _name _rest; do
    [ -n "$_name" ] && FBSD_MAP["$_name"]="$_rest"
done < <(sed -e 's/#.*//' "$FBSD_MAP_FILE" | awk 'NF>1{n=$1; $1=""; sub(/^ /,""); print n, $0}')
unset _name _rest
# (names the map doesn't need to know: what PM_EXTRA_PKGS asks for by FreeBSD's own names)
for _p in gsed gnugrep findutils gawk sndio drm-kmod mesa-dri xwayland; do [[ -v FBSD_MAP["$_p"] ]] || FBSD_MAP["$_p"]="$_p"; done
FBSD_MAP["font-dejavu"]="dejavu"
unset _p

# where the links to the GNU tools go (the monolith command looks there too). Not inside
# ~/.local/share/monolith: the installer empties that folder when it copies the shell in
FBSD_GNUBIN="${XDG_DATA_HOME:-$HOME/.local/share}/monolith-gnubin"

# root through doas when there's no sudo: sudo's words carried over
fbsd_root_shim() {
    command -v sudo >/dev/null 2>&1 && [ "$(command -v sudo)" != "$FBSD_GNUBIN/sudo" ] && return 0
    command -v doas >/dev/null 2>&1 || return 0
    # (doas can't be handed a password from the installer's page, right or not: the terminal asks)
    WIZ_PW_PLAIN=true
    mkdir -p "$FBSD_GNUBIN"
    cat > "$FBSD_GNUBIN/sudo" <<'SH'
#!/bin/sh
# Monolith on FreeBSD without sudo: sudo's words done by doas (-n kept; -v is a check; -E, -H, -S dropped)
n=""; u=""
while [ $# -gt 0 ]; do
    case "$1" in
        -n) n="-n"; shift ;;
        -v) shift; exec doas $n true ;;
        -u) u="-u $2"; shift 2 ;;
        -p) shift 2 ;;
        -E|-H|-S|-k) shift ;;
        --) shift; break ;;
        -*) shift ;;
        *) break ;;
    esac
done
[ $# -eq 0 ] && exec doas $n true
exec doas $n $u "$@"
SH
    chmod 755 "$FBSD_GNUBIN/sudo"
    case ":$PATH:" in *":$FBSD_GNUBIN:"*) ;; *) export PATH="$FBSD_GNUBIN:$PATH" ;; esac
}

# sudo or doas set up? A fresh FreeBSD has neither: without one nothing can be installed
fbsd_need_root() {
    [ "$(id -u)" -eq 0 ] && return 0
    command -v sudo >/dev/null 2>&1 && [ "$(command -v sudo)" != "$FBSD_GNUBIN/sudo" ] && return 0
    command -v doas >/dev/null 2>&1 && [ -f /usr/local/etc/doas.conf ] && return 0
    printf '\n\e[31m[ ERROR ]\e[0m Monolith installs its packages with sudo, which isn'"'"'t set up here yet.\n' >&2
    printf 'As root (su -), run:  pkg install -y sudo && echo "%%wheel ALL=(ALL:ALL) ALL" > /usr/local/etc/sudoers.d/wheel\n' >&2
    printf 'and make sure you are in the wheel group (pw groupmod wheel -m %s). Then run the installer again.\n' "$(id -un)" >&2
    exit 1
}

# the GNU tools under their usual names (coreutils, sed, grep, find, xargs, awk), first on PATH
fbsd_gnubin() {
    mkdir -p "$FBSD_GNUBIN" || return 1
    local t g
    for t in stat date cp mv ls ln readlink realpath sha256sum nproc timeout install du df head tail sort cut tr wc \
             mktemp touch chmod basename dirname seq printf env tee od numfmt base64 tac shuf sed grep find xargs awk; do
        case "$t" in awk) g=gawk ;; *) g="g$t" ;; esac
        if command -v "$g" >/dev/null 2>&1; then ln -sf "$(command -v "$g")" "$FBSD_GNUBIN/$t"; fi
    done
    # (setsid: util-linux's, which FreeBSD hasn't. -f: run it in a session of its own, not waited for)
    cat > "$FBSD_GNUBIN/setsid" <<'SH'
#!/bin/sh
# Monolith on FreeBSD: setsid(1) as util-linux has it (-f: in the background; -w: waited for)
wait=false
while [ $# -gt 0 ]; do case "$1" in -f|-c) shift ;; -w) wait=true; shift ;; --) shift; break ;; -*) shift ;; *) break ;; esac; done
[ $# -gt 0 ] || exit 1
if [ "$wait" = true ]; then exec python3 -c 'import os,sys; os.setsid(); os.execvp(sys.argv[1], sys.argv[1:])' "$@"; fi
python3 -c 'import os,sys
if os.fork(): sys.exit(0)
os.setsid(); os.execvp(sys.argv[1], sys.argv[1:])' "$@"
SH
    chmod 755 "$FBSD_GNUBIN/setsid"
    case ":$PATH:" in *":$FBSD_GNUBIN:"*) ;; *) export PATH="$FBSD_GNUBIN:$PATH" ;; esac
}

# The volume keys on OSS (mixer, the base system's), when PipeWire isn't the sound: wpctl is
# PipeWire's. Called after the keymaps are put in place (install.sh)
pm_fix_keys() {
    local f conf="${XDG_CONFIG_HOME:-$HOME/.config}"
    # (a keymap given: that one. Else Monolith's own; niri's only when it's Monolith's: a config of
    # yours that was kept had its kitty and wpctl keys changed, with no copy made)
    local maps=("$HOME/.local/share/monolith/install/niri-keybinds.kdl" "$conf/mango/monolith/keymap.kdl" "$conf/bedrock/keymap.kdl")
    if [ $# -gt 0 ]; then maps=("$@"); elif declare -f niri_ours >/dev/null && niri_ours; then maps+=("$(readlink -f "$conf/niri/config/keybinds.kdl")"); fi
    # (the terminal key on foot: FreeBSD's kitty needs the Linux layer (linux_base, linux64))
    for f in "${maps[@]}"; do
        [ -f "$f" ] && grep -q 'spawn "kitty"' "$f" || continue
        sed -i -e 's/spawn "kitty"/spawn "foot"/' -e 's/Open a Terminal: kitty/Open a Terminal: foot/' "$f"
    done
    for f in "$conf"/mango/monolith/*.conf; do
        [ -f "$f" ] && grep -q 'spawn,kitty$' "$f" && sed -i 's/spawn,kitty$/spawn,foot/' "$f"
    done
    for f in "${maps[@]}"; do
        [ -f "$f" ] && grep -q 'wpctl set-' "$f" || continue
        sed -i -e 's|"wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle"|"mixer -q vol.mute=^"|' \
            -e 's|"wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%-"|"mixer -q vol.volume=-0.05"|' \
            -e 's|"wpctl set-volume -l 1 @DEFAULT_AUDIO_SINK@ 5%+"|"mixer -q vol.volume=+0.05"|' \
            -e 's|"wpctl set-mute @DEFAULT_AUDIO_SOURCE@ toggle"|"mixer -q mic.mute=^"|' "$f"
    done
    for f in "$conf"/mango/monolith/*.conf; do
        [ -f "$f" ] && grep -q 'wpctl set-' "$f" || continue
        sed -i -e 's|wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle|mixer -q vol.mute=^|' \
            -e 's|wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%-|mixer -q vol.volume=-0.05|' \
            -e 's|wpctl set-volume -l 1 @DEFAULT_AUDIO_SINK@ 5%+|mixer -q vol.volume=+0.05|' \
            -e 's|wpctl set-mute @DEFAULT_AUDIO_SOURCE@ toggle|mixer -q mic.mute=^|' "$f"
    done
    return 0
}

fbsd_spec() {
    local name="$1"
    if [[ -v FBSD_MAP["$name"] ]]; then
        local v="${FBSD_MAP[$name]}"
        [ "$v" = "-" ] && v=""
        printf '%s' "$v"
    else
        printf 'unknown:%s' "$name"
    fi
}

fbsd_installed() { pkg info -e "$1" >/dev/null 2>&1; }
fbsd_word_installed() {
    local alt IFS='|'
    for alt in $1; do fbsd_installed "$alt" && return 0; done
    return 1
}
# "a|b": the first one the repository has
fbsd_pick() {
    local w="$1" alt
    [[ "$w" == *"|"* ]] || { echo "$w"; return; }
    local IFS='|'
    for alt in $w; do [ -n "$(pkg rquery '%n' "$alt" 2>/dev/null)" ] && { echo "$alt"; return; }; done
    echo "${w%%|*}"
}

pm_has_pkg() { local s; s="$(fbsd_spec "$1")"; [[ "$s" != unknown:* && "$s" != none ]]; }

pm_is_installed() {
    local spec w
    spec="$(fbsd_spec "$1")"
    case "$spec" in
        unknown:* | none) return 1 ;;
        "") return 0 ;;
    esac
    for w in $spec; do fbsd_word_installed "$w" || return 1; done
    return 0
}

pm_missing_pkgs() {
    local p
    for p in "$@"; do pm_is_installed "$p" || echo "$p"; done
}

fbsd_split() {
    FBSD_PKGS=(); FBSD_NONE=()
    local p spec w
    for p in "$@"; do
        spec="$(fbsd_spec "$p")"
        case "$spec" in
            "" | unknown:*) ;;
            none) FBSD_NONE+=("$p") ;;
            *) for w in $spec; do fbsd_word_installed "$w" || FBSD_PKGS+=("$(fbsd_pick "$w")"); done ;;
        esac
    done
}

# (one pkg install for the lot; one it can't find stops it: then each on its own, so the rest go in)
fbsd_install() {
    local want=() q
    for q in "$@"; do fbsd_installed "$q" || want+=("$q"); done
    set -- "${want[@]}"
    [ $# -gt 0 ] || return 0
    sudo env ASSUME_ALWAYS_YES=yes pkg install -y "$@" && return 0
    local p rc=0
    for p in "$@"; do sudo env ASSUME_ALWAYS_YES=yes pkg install -y "$p" >/dev/null 2>&1 || { echo -e "\e[33m[ WARN ]\e[0m couldn't install $p"; rc=1; }; done
    return $rc
}

pm_prepare_repos() {
    fbsd_need_root
    fbsd_root_shim
    case ":$PATH:" in *":$FBSD_GNUBIN:"*) ;; *) export PATH="$FBSD_GNUBIN:$PATH" ;; esac
    sudo env ASSUME_ALWAYS_YES=yes pkg update >/dev/null 2>&1 || true
}

pm_bootstrap_install() {
    fbsd_split "$@"
    fbsd_install "${FBSD_PKGS[@]}"
    fbsd_gnubin
}

# (coreutils may have been there already: the links made all the same)
pm_bootstrap_helper() { fbsd_gnubin; return 0; }

pm_full_upgrade() {
    echo -e "\n\e[36m[ INFO ]\e[0m $(t "installer.deps.syncing" "cmd=pkg upgrade")"
    sudo env ASSUME_ALWAYS_YES=yes pkg upgrade -y || true
}

PM_BATCH_LEFT=()
pm_install_batch() {
    fbsd_split "$@"
    if [ ${#FBSD_PKGS[@]} -gt 0 ]; then
        echo -e "\e[36m[ INFO ]\e[0m Installing ${#FBSD_PKGS[@]} packages with pkg\n"
        fbsd_install "${FBSD_PKGS[@]}" || true
    fi
    local s
    for s in "${FBSD_NONE[@]}"; do echo -e "\e[33m[ WARN ]\e[0m $s isn't available for FreeBSD"; done
    # (GNU sed, grep, find and awk come in this batch: linked now. FreeBSD's sed -i takes the next
    # word for a backup suffix, so without GNU's every sed -i went wrong)
    fbsd_gnubin
    local left=() p
    for p in $(pm_missing_pkgs "$@"); do [ "$(fbsd_spec "$p")" = none ] || left+=("$p"); done
    PM_BATCH_LEFT=("${left[@]}")
}

pm_install_pkg() {
    local spec
    spec="$(fbsd_spec "$1")"
    case "$spec" in
        "") return 0 ;;
        none) echo "$1 isn't available for FreeBSD"; return 1 ;;
        unknown:*) echo "No FreeBSD package known for $1"; return 1 ;;
        *) fbsd_split "$1"; fbsd_install "${FBSD_PKGS[@]}" && pm_is_installed "$1" ;;
    esac
}

# the lock screen's password check: monolith-auth, built from monolith/native/freebsd/monolith-auth.c
# and installed set-user-ID root (it checks only the password of the user who runs it)
fbsd_build_auth_helper() {
    local src="$1/monolith/native/freebsd/monolith-auth.c" tmp
    [ -f "$src" ] || return 1
    tmp="$(mktemp -d)" || return 1
    if cc -O2 -Wall -o "$tmp/monolith-auth" "$src" -lpam \
        && sudo install -d -o root -g wheel -m 755 /usr/local/libexec \
        && sudo install -o root -g wheel -m 4555 "$tmp/monolith-auth" /usr/local/libexec/monolith-auth; then
        rm -rf "$tmp"; return 0
    fi
    rm -rf "$tmp"; return 1
}

# the login screen's display server: sddm's greeter runs on X here. X with its keyboard and mouse
# driver (libinput) and xauth: the bare server alone drew the login screen with no key or click
# reaching it, so it sat there frozen
pm_sddm_pkgs() { printf "%s\n" xorg-server xf86-input-libinput xauth; }

# Taking out another login manager: switched off is enough (rc.conf), nothing removed
pm_remove_pkg() { return 0; }
pm_remove_conflicting_pkg() { return 0; }
