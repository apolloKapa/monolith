#!/usr/bin/env bash
# pkg_add backend (OpenBSD). The rest of the installer speaks Arch package names; pkg-map.txt
# turns them into OpenBSD's. OpenBSD has niri and mango (no Hyprland). Root is doas's (base system):
# the installer's `sudo` is carried over to it, and it needs /etc/doas.conf (OpenBSD ships none).
# The tools the scripts were written with (GNU coreutils, sed, grep, find) come as packages under
# g-names; the installer and the monolith command find them under their usual names in a folder of
# links (pkg_gnubin). The shell is built here with the rust package (the release's build is Linux's).

PKG_MAP_FILE="$PM_MODULES_DIR/pkg-map.txt"

# (GNU grep, sed, find and awk first of all: OpenBSD's own grep has no --include or --exclude-dir,
# which the searches through your desktops' configs use, and its errors read as "nothing found")
PM_BOOTSTRAP_TOOLS=(fzf jq curl git python bash coreutils gnugrep gsed findutils gawk)
PM_EXTRA_PKGS=(dbus seatd)
PM_SDDM_EXTRA_PKGS=()
# (doas can't be handed a password from the installer's page: the terminal asks)
WIZ_PW_PLAIN=true

declare -gA PKG_MAP=()
while read -r _name _rest; do
    [ -n "$_name" ] && PKG_MAP["$_name"]="$_rest"
done < <(sed -e 's/#.*//' "$PKG_MAP_FILE" | awk 'NF>1{n=$1; $1=""; sub(/^ /,""); print n, $0}')
unset _name _rest
# (names the map doesn't need to know)
PKG_MAP[gnugrep]=ggrep; PKG_MAP[gsed]=gsed; PKG_MAP[findutils]=findutils; PKG_MAP[gawk]=gawk

# where the links to the GNU tools go (the monolith command looks there too). Not inside
# ~/.local/share/monolith: the installer empties that folder when it copies the shell in, and the
# cp it does that with is one of these links
PKG_GNUBIN="${XDG_DATA_HOME:-$HOME/.local/share}/monolith-gnubin"

# root through doas: sudo's words carried over (sudo itself, when installed and set up, is used as is)
pkg_root_shim() {
    command -v sudo >/dev/null 2>&1 && [ ! -L "$PKG_GNUBIN/sudo" ] && [ "$(command -v sudo)" != "$PKG_GNUBIN/sudo" ] && return 0
    mkdir -p "$PKG_GNUBIN"
    cat > "$PKG_GNUBIN/sudo" <<'SH'
#!/bin/sh
# Monolith on OpenBSD: sudo's words done by doas (-n kept; -v is a check; -E, -H, -S dropped)
n=""; u=""
while [ $# -gt 0 ]; do
    case "$1" in
        -n) n="-n"; shift ;;
        -v) shift; exec doas $n true ;;
        -u) u="-u $2"; shift 2 ;;
        -E|-H|-S|-k) shift ;;
        --) shift; break ;;
        -*) shift ;;
        *) break ;;
    esac
done
[ $# -eq 0 ] && exec doas $n true
exec doas $n $u "$@"
SH
    chmod 755 "$PKG_GNUBIN/sudo"
}

# the GNU tools under their usual names (coreutils, sed, grep, find, xargs, awk), first on PATH
pkg_gnubin() {
    mkdir -p "$PKG_GNUBIN" || return 1
    local t g
    for t in stat date cp mv ls ln readlink realpath sha256sum nproc timeout install du df head tail sort cut tr wc \
             mktemp touch chmod basename dirname seq printf env tee od numfmt base64 tac shuf sed grep find xargs awk; do
        case "$t" in awk) g=gawk ;; *) g="g$t" ;; esac
        if command -v "$g" >/dev/null 2>&1; then ln -sf "$(command -v "$g")" "$PKG_GNUBIN/$t"; fi
    done
    # (setsid: util-linux's, not OpenBSD's. -f: run it in a session of its own, not waited for)
    cat > "$PKG_GNUBIN/setsid" <<'SH'
#!/bin/sh
# Monolith on OpenBSD: setsid(1) as util-linux has it (-f: in the background; -w: waited for)
wait=false
while [ $# -gt 0 ]; do case "$1" in -f|-c) shift ;; -w) wait=true; shift ;; --) shift; break ;; -*) shift ;; *) break ;; esac; done
[ $# -gt 0 ] || exit 1
if [ "$wait" = true ]; then exec perl -MPOSIX=setsid -e 'setsid(); exec @ARGV or exit 127' -- "$@"; fi
perl -MPOSIX=setsid -e 'fork and exit 0; setsid(); exec @ARGV or exit 127' -- "$@"
SH
    chmod 755 "$PKG_GNUBIN/setsid"
    case ":$PATH:" in *":$PKG_GNUBIN:"*) ;; *) export PATH="$PKG_GNUBIN:$PATH" ;; esac
}

# The terminal key on foot, not kitty, and the volume keys on sndio: OpenBSD's kitty is built for X11 only (no Wayland), so on
# niri or mango it can't open a window, and it needs OpenGL 3.1, which older Intel graphics lack.
# foot is Wayland's own and draws on the processor. Called after the keymaps are put in place
# (install.sh): every copy Monolith keeps of them, and the keys mango was given from them
pm_fix_keys() {
    local f conf="${XDG_CONFIG_HOME:-$HOME/.config}"
    # (a keymap given: that one. Else Monolith's own; niri's only when it's Monolith's: a config of
    # yours that was kept had its kitty and wpctl keys changed, with no copy made)
    local maps=("$HOME/.local/share/monolith/install/niri-keybinds.kdl" "$conf/mango/monolith/keymap.kdl" "$conf/bedrock/keymap.kdl")
    if [ $# -gt 0 ]; then maps=("$@"); elif declare -f niri_ours >/dev/null && niri_ours; then maps+=("$(readlink -f "$conf/niri/config/keybinds.kdl")"); fi
    for f in "${maps[@]}"; do
        [ -f "$f" ] && grep -q 'spawn "kitty"' "$f" || continue
        sed -i -e 's/spawn "kitty"/spawn "foot"/' -e 's/Open a Terminal: kitty/Open a Terminal: foot/' "$f"
    done
    # (the volume keys on sndio, OpenBSD's sound: wpctl is PipeWire's, which doesn't run there)
    for f in "${maps[@]}"; do
        [ -f "$f" ] && grep -q 'wpctl set-' "$f" || continue
        sed -i -e 's|"wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle"|"sndioctl -q output.mute=!"|' \
            -e 's|"wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%-"|"sndioctl -q output.level=-0.05"|' \
            -e 's|"wpctl set-volume -l 1 @DEFAULT_AUDIO_SINK@ 5%+"|"sndioctl -q output.level=+0.05"|' \
            -e 's|"wpctl set-mute @DEFAULT_AUDIO_SOURCE@ toggle"|"sndioctl -q input.mute=!"|' "$f"
    done
    for f in "$conf"/mango/monolith/*.conf; do
        [ -f "$f" ] && grep -q 'wpctl set-' "$f" || continue
        sed -i -e 's|wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle|sndioctl -q output.mute=!|' \
            -e 's|wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%-|sndioctl -q output.level=-0.05|' \
            -e 's|wpctl set-volume -l 1 @DEFAULT_AUDIO_SINK@ 5%+|sndioctl -q output.level=+0.05|' \
            -e 's|wpctl set-mute @DEFAULT_AUDIO_SOURCE@ toggle|sndioctl -q input.mute=!|' "$f"
    done
    for f in "$conf"/mango/monolith/*.conf; do
        [ -f "$f" ] && grep -q 'spawn,kitty$' "$f" && sed -i 's/spawn,kitty$/spawn,foot/' "$f"
    done
    return 0
}

# doas set up? OpenBSD ships no /etc/doas.conf: without one nothing can be installed
pkg_need_doas() {
    [ "$(id -u)" -eq 0 ] && return 0
    command -v sudo >/dev/null 2>&1 && [ "$(command -v sudo)" != "$PKG_GNUBIN/sudo" ] && return 0
    [ -f /etc/doas.conf ] && return 0
    printf '\n\e[31m[ ERROR ]\e[0m Monolith installs its packages with doas, which isn'"'"'t set up here yet.\n' >&2
    printf 'As root (su -), run:  echo "permit persist :wheel" > /etc/doas.conf\n' >&2
    printf 'and make sure you are in the wheel group (usermod -G wheel %s). Then run the installer again.\n' "$(id -un)" >&2
    exit 1
}

pkg_spec() {
    local name="$1"
    if [[ -v PKG_MAP["$name"] ]]; then
        local v="${PKG_MAP[$name]}"
        [ "$v" = "-" ] && v=""
        printf '%s' "$v"
    else
        printf 'unknown:%s' "$name"
    fi
}

# installed? (a name with a flavour or branch: its stem)
pkg_installed() {
    local stem="${1%%%*}"; stem="${stem%--}"
    pkg_info -q -e "$stem-*" >/dev/null 2>&1
}
pkg_word_installed() {
    local alt IFS='|'
    for alt in $1; do pkg_installed "$alt" && return 0; done
    return 1
}

pm_has_pkg() { local s; s="$(pkg_spec "$1")"; [[ "$s" != unknown:* && "$s" != none ]]; }

pm_is_installed() {
    local spec w
    spec="$(pkg_spec "$1")"
    case "$spec" in
        unknown:* | none) return 1 ;;
        "") return 0 ;;
    esac
    for w in $spec; do pkg_word_installed "$w" || return 1; done
    return 0
}

pm_missing_pkgs() {
    local p
    for p in "$@"; do pm_is_installed "$p" || echo "$p"; done
}

pkg_split() {
    PKG_PKGS=(); PKG_NONE=()
    local p spec w
    for p in "$@"; do
        spec="$(pkg_spec "$p")"
        case "$spec" in
            "" | unknown:*) ;;
            none) PKG_NONE+=("$p") ;;
            *) for w in $spec; do pkg_word_installed "$w" || PKG_PKGS+=("${w%%|*}"); done ;;
        esac
    done
}

# (one pkg_add for the lot; one it can't find stops it: then each on its own, so the rest go in)
pkg_install() {
    local want=() q
    for q in "$@"; do pkg_installed "$q" || want+=("$q"); done
    set -- "${want[@]}"
    [ $# -gt 0 ] || return 0
    sudo pkg_add -I "$@" && return 0
    local p rc=0
    for p in "$@"; do sudo pkg_add -I "$p" >/dev/null 2>&1 || { echo -e "\e[33m[ WARN ]\e[0m couldn't install $p"; rc=1; }; done
    return $rc
}

pm_prepare_repos() {
    pkg_need_doas
    pkg_root_shim
    case ":$PATH:" in *":$PKG_GNUBIN:"*) ;; *) export PATH="$PKG_GNUBIN:$PATH" ;; esac
}

pm_bootstrap_install() {
    pkg_split "$@"
    pkg_install "${PKG_PKGS[@]}"
    pkg_gnubin
}

# (coreutils may have been there already: the links made all the same)
pm_bootstrap_helper() { pkg_gnubin; return 0; }

pm_full_upgrade() {
    echo -e "\n\e[36m[ INFO ]\e[0m $(t "installer.deps.syncing" "cmd=pkg_add -u")"
    sudo pkg_add -Iu || true
}

PM_BATCH_LEFT=()
pm_install_batch() {
    pkg_split "$@"
    if [ ${#PKG_PKGS[@]} -gt 0 ]; then
        echo -e "\e[36m[ INFO ]\e[0m Installing ${#PKG_PKGS[@]} packages with pkg_add\n"
        pkg_install "${PKG_PKGS[@]}" || true
    fi
    local s
    for s in "${PKG_NONE[@]}"; do echo -e "\e[33m[ WARN ]\e[0m $s isn't available for OpenBSD"; done
    # (what OpenBSD has no package for was said above, once: not tried again one by one and called a failure)
    local left=() p
    for p in $(pm_missing_pkgs "$@"); do [ "$(pkg_spec "$p")" = none ] || left+=("$p"); done
    PM_BATCH_LEFT=("${left[@]}")
}

pm_install_pkg() {
    local spec
    spec="$(pkg_spec "$1")"
    case "$spec" in
        "") return 0 ;;
        none) echo "$1 isn't available for OpenBSD"; return 1 ;;
        unknown:*) echo "No OpenBSD package known for $1"; return 1 ;;
        *)
            if [ "$1" = rust ]; then pkg_rust_room || return 1; fi
            pkg_split "$1"; pkg_install "${PKG_PKGS[@]}" && pm_is_installed "$1" ;;
    esac
}
# Rust's package takes about 1.5 GB in /usr/local, and OpenBSD's automatic disk layout gives a small
# disk a small /usr/local: looked at before it's downloaded
pkg_rust_room() {
    pkg_installed rust && return 0
    local free_kb
    free_kb=$(df -k /usr/local 2>/dev/null | awk 'NR==2{print $4}')
    [ -n "$free_kb" ] && [ "$free_kb" -lt 1800000 ] || return 0
    install_warn "$(T "Rust, which builds Monolith here, needs about 1.8 GB free in /usr/local, and it has {} MB. Make room there (or grow it), then run the installer again." "$((free_kb / 1024))")" >&2
    return 1
}

# the lock screen's password check (BSD Auth only answers the auth group): monolith-auth, built
# from monolith/native/openbsd/monolith-auth.c and installed set-group-ID auth, root's file
pkg_build_auth_helper() {
    local src="$1/monolith/native/openbsd/monolith-auth.c" tmp
    [ -f "$src" ] || return 1
    tmp="$(mktemp -d)" || return 1
    if cc -O2 -Wall -o "$tmp/monolith-auth" "$src" \
        && sudo install -d -o root -g wheel -m 755 /usr/local/libexec \
        && sudo install -o root -g auth -m 2555 "$tmp/monolith-auth" /usr/local/libexec/monolith-auth; then
        rm -rf "$tmp"; return 0
    fi
    rm -rf "$tmp"; return 1
}

# no login manager here (no sddm in OpenBSD's packages)
pm_sddm_pkgs() { :; }
pm_remove_pkg() { return 0; }
pm_remove_conflicting_pkg() { return 0; }
