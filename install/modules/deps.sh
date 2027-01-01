#!/usr/bin/env bash

REQUIRED_PKGS=(
    "cava" "zbar" "tesseract" "tesseract-data-eng" "songrec" "pavucontrol" "alsa-utils"
    "wl-clipboard" "fd" "ripgrep"
    "cliphist" "wl-clip-persist" "jq" "socat" "inotify-tools" "pamixer" "brightnessctl" "ddcutil" "acpi" "iw"
    "bluez" "bluez-utils" "libnotify" "networkmanager" "lm_sensors" "bc" "matugen"
    "pipewire" "wireplumber" "pipewire-pulse" "pipewire-alsa" "libpulse" "python"
    "imagemagick" "wget" "file" "git" "psmisc"
    "procps-ng"          # pgrep, pkill: the installer and the monolith command find the shell with them (a minimal Fedora has none)
    "ttf-jetbrains-mono" # a font the shell can write with, whatever the system's own default is (a Type 1 or
                         # bitmap default sans left the whole shell without a word in it); the terminal's font too
    "fontconfig"         # fc-match, fc-list: how the shell finds fonts
    "ffmpeg" "unzip" "python-websockets" "python-jeepney" "python-pillow"
    "mpv"                # libmpv: live wallpapers played on the graphics card (about 1% of a core; ffmpeg's way without it)
    "grim" "playerctl" "satty" "xdg-desktop-portal-gtk" "slurp" "wmctrl" "power-profiles-daemon" "qt5-wayland" "qt5-quickcontrols" "qt5-quickcontrols2" "qt5-graphicaleffects" "qt6-wayland"
    "qt5ct" "qt6ct" "adwaita-icon-theme" "gpu-screen-recorder" "wf-recorder" "adw-gtk-theme" "wl-gammarelay-rs"
    "wlsunset" "upower"   # night light, and batteries (the battery widgets, a mouse's or headset's)
    "fastfetch" "nano"   # Theme -> Fastfetchlings: the presets, and an editor to write them in
    "zenity"             # the file pickers (a picture for a widget or a fastfetch preset, adding wallpapers, importing a profile)
    "qadwaitadecorations-qt6"   # Desktop mode on niri: Adwaita-like title bars on Qt apps (Qt's own are plain blue). Arch: built by pm/pacman.sh
    "xdg-utils"          # xdg-open / xdg-mime: links, folders and files opened, default apps
    "curl"               # the weather, lyrics, the GitHub widget, downloads (in Arch's base; not everywhere)
)

# what niri + the Monolith keybinds/autostart call ("a|b": use a from the repos, else b from the
# AUR). The apps the keys open (terminal, browser, file manager, task manager) are picked: apps.sh
KEYBIND_PKGS=(
    "niri" "xwayland-satellite" "xdg-desktop-portal-gnome"
    "jq" "cliphist" "wl-clipboard" "playerctl" "brightnessctl"
    "grim" "slurp" "swaylock" "wireplumber"
    "wooz|wooz-git"
    "noto-fonts-cjk" "breeze"
)

# the desktop Monolith runs on: niri (its own setup) or Hyprland (Monolith takes over as its shell,
# see hyprland.sh). Guessed: Hyprland if you're in it now, or Monolith already runs there, or it's
# installed and niri isn't
# a virtual machine (the CPU says so: works with or without systemd)
vm_here() {
    grep -qw hypervisor /proc/cpuinfo 2>/dev/null
}
# a GPU niri can draw with (a render node). Without one (a VM with no 3D acceleration, QXL) niri
# can't start its session: a black screen at login
gpu_node_here() {
    compgen -G "/dev/dri/renderD*" >/dev/null
}

# the desktop picked ($DESKTOP): installed, its name, the packages that install it
compositor_present() {
    case "${DESKTOP:-niri}" in
        hyprland) command -v Hyprland >/dev/null 2>&1 || command -v hyprland >/dev/null 2>&1 || command -v start-hyprland >/dev/null 2>&1 ;;
        mango) command -v mango >/dev/null 2>&1 ;;
        driftwm) command -v driftwm >/dev/null 2>&1 ;;
        umbriel) command -v umbriel >/dev/null 2>&1 ;;
        bedrock) bedrock_present ;;
        sway) command -v sway >/dev/null 2>&1 ;;
        *) command -v niri >/dev/null 2>&1 ;;
    esac
}
compositor_name() { case "${DESKTOP:-niri}" in bedrock) echo Bedrock ;; hyprland) echo Hyprland ;; mango) echo mango ;; driftwm) echo DriftWM ;; umbriel) echo Umbriel ;; sway) echo sway ;; *) echo niri ;; esac; }
compositor_packages() { case "${DESKTOP:-niri}" in bedrock) bedrock_packages ;; hyprland) echo "hyprland xdg-desktop-portal-hyprland " ;; mango) echo "mangowm xdg-desktop-portal-wlr " ;; driftwm) drift_packages ;; umbriel) umb_packages ;; sway) echo "$(sway_pkg) xdg-desktop-portal-wlr " ;; *) echo "niri xwayland-satellite " ;; esac; }

# the same, one a line, with the helpers that aren't a must (niri's screen sharing goes through GNOME's
# portal): what `monolith new wm` installs a desktop with
desktop_packages() { { compositor_packages; [ "${DESKTOP:-niri}" = niri ] && echo xdg-desktop-portal-gnome; } | tr -s ' \t' '\n' | sed '/^$/d'; }

# sway is set up as SwayFX, sway with round corners (Monolith's corner radius), where the distro
# has it: the AUR (Arch), GURU (Gentoo), Void, Chimera, FreeBSD. Alpine, openSUSE and Debian have none and Fedora only
# third-party COPRs: plain sway there (square corners). SwayFX replaces sway (the same `sway` and
# `swaymsg`), so sway is taken out just before it's installed, and put back if SwayFX can't be
swayfx_offered() {
    [ "${PM_NAME:-}" = pacman ] && return 0
    pm_has_pkg swayfx || return 1
    # (Chimera: in its user repository, which has to be on)
    [ "${PM_NAME:-}" != apk ] || apk_available swayfx
}
swayfx_here() { command -v sway >/dev/null 2>&1 && sway --version 2>/dev/null | grep -qi swayfx; }
sway_pkg() { if swayfx_offered; then echo swayfx; else echo sway; fi; }

# Before SwayFX goes in: plain sway out of its way, once there's a copy of its package here
# (SWAY_SPARE) to put back, and SwayFX is there to be had. 1: neither is sure, so sway stays and
# SwayFX isn't tried. sway_swap_end afterwards, and when the installer ends early (pm_cleanup): with
# no sway at all then, the copy goes back in
SWAY_SPARE=""
sway_make_room() {
    swayfx_here && return 0
    command -v sway >/dev/null 2>&1 || return 0
    [ -z "$SWAY_SPARE" ] || return 0
    # (not from a package of that name: nothing to take out)
    case "${PM_NAME:-}" in
        # (Gentoo: only out of the world set; SwayFX's blocker takes it out as SwayFX goes in, built by then)
        portage)
            portage_atom_installed gui-wm/sway || return 0
            SWAY_SPARE=portage
            sudo emerge --ask=n --deselect gui-wm/sway >/dev/null 2>&1 || true
            return 0 ;;
        pacman) pm_is_installed sway || return 0 ;;
        xbps) xbps_pkg_installed sway || return 0 ;;
        fbsd) fbsd_installed sway || return 0 ;;
        apk) apk_pkg_installed sway || return 0 ;;
        *) return 0 ;;
    esac
    local dir
    dir="$(mktemp -d "${TMPDIR:-/tmp}/monolith-sway.XXXXXX")" || return 1
    echo "  SwayFX takes sway's place: keeping a copy of sway's package first"
    if ! sway_spare_get "$dir" || [ -z "$(ls -A "$dir")" ]; then rm -rf "${dir:?}"; return 1; fi
    SWAY_SPARE="$dir"
    case "$PM_NAME" in
        pacman) sudo pacman -Rdd --noconfirm sway >/dev/null 2>&1 || true ;;
        xbps) sudo xbps-remove -Fy sway >/dev/null 2>&1 || true ;;
        fbsd) sudo pkg delete -fy sway >/dev/null 2>&1 || true ;;
        apk) sudo apk del sway >/dev/null 2>&1 || true ;;
    esac
    return 0
}
# sway's package into the folder $1, and SwayFX asked for; 1 when either can't be had
sway_spare_get() {
    local f
    case "$PM_NAME" in
        pacman)
            pm_sync && pm_bootstrap_helper || return 1
            if command -v yay >/dev/null; then yay -Si swayfx; else paru -Si swayfx; fi >/dev/null 2>&1 || return 1
            _pm_pacman -Sw --noconfirm sway >/dev/null || return 1
            f="$(pacman "${PM_CONF_ARGS[@]}" -Sp --print-format '%l' sway 2>/dev/null | grep '^file://.*/sway-[0-9]' | head -n 1)"
            f="${f#file://}"
            [ -n "$f" ] || f="$(compgen -G '/var/cache/pacman/pkg/sway-[0-9]*.pkg.tar.*' | grep -v '\.sig$' | sort -V | tail -n 1)"
            [ -n "$f" ] && cp "$f" "$1/" ;;
        xbps)
            # (-D: into xbps's own cache, where putting it back finds it)
            xbps-query -MR swayfx >/dev/null 2>&1 && sudo xbps-install -SyfD sway >/dev/null && : > "$1/in-the-cache" ;;
        fbsd)
            # (swayfx downloaded, with what it needs; sway's package made from what's installed)
            sudo pkg fetch -dy swayfx >/dev/null && sudo pkg create -o "$1" sway >/dev/null ;;
        apk) apk_available swayfx && apk fetch -o "$1" sway >/dev/null ;;
    esac
}
sway_swap_end() {
    [ -n "$SWAY_SPARE" ] || return 0
    local dir="$SWAY_SPARE"
    SWAY_SPARE=""
    if [ "$dir" = portage ]; then
        portage_atom_installed gui-wm/swayfx || sudo emerge --ask=n --noreplace gui-wm/sway >/dev/null 2>&1 || true
        return 0
    fi
    if ! command -v sway >/dev/null 2>&1; then
        echo -e "\n\e[33m[ WARN ]\e[0m SwayFX isn't in: putting plain sway back"
        case "$PM_NAME" in
            pacman) sudo pacman -U --noconfirm "$dir"/sway-*.pkg.tar.* ;;
            xbps) sudo xbps-install -y sway ;;
            fbsd) sudo pkg add "$dir"/sway-*.pkg ;;
            # (by its name first: from a file, apk keeps it at that build)
            apk) sudo apk add sway || sudo apk add "$dir"/sway-*.apk ;;
        esac
    fi
    rm -rf "${dir:?}"
    command -v sway >/dev/null 2>&1
}
swayfx_kept_sway() { install_warn "SwayFX couldn't be installed, so plain sway is there instead (windows with square corners)."; }

# DriftWM: packaged only in the AUR (Arch: installed through yay or paru, as other AUR packages
# are); on the other Linux systems built from its source (wmsrc.sh: the maps say src:driftwm), and
# on the BSDs offered once it's there. X11 apps go through xwayland-satellite, screen sharing
# through the wlroots portal
wm_buildable() { declare -f wm_src_possible >/dev/null 2>&1 && wm_src_possible; }
# (not offered on Ubuntu, where building it isn't tried: its map says so)
drift_buildable() { wm_buildable && [ "$(pkg_map_spec driftwm)" != none ]; }
drift_installable() { command -v driftwm >/dev/null 2>&1 || drift_buildable; }
drift_packages() { command -v driftwm >/dev/null 2>&1 || ! drift_buildable || printf 'driftwm '; echo "xwayland-satellite xdg-desktop-portal-wlr "; }

# Umbriel: in Arch's own repositories (its own screen-sharing portal and Xwayland come with it),
# Gentoo's GURU; on the other Linux systems built from its source (wmsrc.sh), on the BSDs offered
# once it's there
# (Debian 13's libraries are too old to build it: its map says so)
umb_buildable() { wm_buildable && [ "$(pkg_map_spec umbriel)" != none ]; }
umb_installable() { command -v umbriel >/dev/null 2>&1 || umb_buildable; }
# (xdg-desktop-portal-wlr: screen sharing there, see umb_portals in umbriel.sh)
umb_packages() { command -v umbriel >/dev/null 2>&1 || ! umb_buildable || printf 'umbriel '; echo "xdg-desktop-portal-wlr "; }

# the desktop Monolith was set up on last time (the installer writes it at the end)
DESKTOP_SAVED_FILE="${XDG_STATE_HOME:-$HOME/.local/state}/monolith/desktop"
desktop_saved() { local d; d="$(cat "$DESKTOP_SAVED_FILE" 2>/dev/null)"; case "$d" in bedrock | niri | hyprland | sway | mango | driftwm | umbriel) echo "$d" ;; esac; }

guess_desktop() {
    # (Bedrock: when this runs inside it. It answers Umbriel's requests too, so asked first)
    if [ -n "${BEDROCK_SOCKET:-}" ] || [ "${XDG_CURRENT_DESKTOP:-}" = Bedrock ]; then
        echo bedrock; return
    fi
    # (what it was set up on last time, while that's still there)
    local saved; saved="$(desktop_saved)"
    if [ -n "$saved" ] && desktop_here_now "$saved"; then echo "$saved"; return; fi
    # (inside niri: niri)
    if [ -n "${NIRI_SOCKET:-}" ]; then echo niri; return; fi
    # (Umbriel: when this runs inside it, or Monolith was set up there before)
    if [ -n "${UMBRIEL_SOCKET:-}" ] || { declare -f umb_switched >/dev/null && umb_switched && [ -z "${NIRI_SOCKET:-}" ] && [ -z "$HYPRLAND_INSTANCE_SIGNATURE" ] && [ -z "${MANGO_INSTANCE_SIGNATURE:-}" ] && [ -z "${SWAYSOCK:-}" ] && [ "${XDG_CURRENT_DESKTOP:-}" != driftwm ]; }; then
        echo umbriel; return
    fi
    # (sway: when this runs inside it, or Monolith was set up there before)
    if [ -n "${SWAYSOCK:-}" ] && [ -z "${NIRI_SOCKET:-}" ] && [ -z "$HYPRLAND_INSTANCE_SIGNATURE" ] && [ -z "${MANGO_INSTANCE_SIGNATURE:-}" ] && [ "${XDG_CURRENT_DESKTOP:-}" != driftwm ]; then
        echo sway; return
    fi
    if declare -f sway_switched >/dev/null && sway_switched && [ -z "${NIRI_SOCKET:-}" ] && [ -z "$HYPRLAND_INSTANCE_SIGNATURE" ] && [ -z "${MANGO_INSTANCE_SIGNATURE:-}" ] && [ "${XDG_CURRENT_DESKTOP:-}" != driftwm ]; then
        echo sway; return
    fi
    # (DriftWM: when this runs inside it, or Monolith was set up there before)
    if [ "${XDG_CURRENT_DESKTOP:-}" = driftwm ] || { declare -f drift_switched >/dev/null && drift_switched && [ -z "${MANGO_INSTANCE_SIGNATURE:-}" ] && [ -z "$HYPRLAND_INSTANCE_SIGNATURE" ] && [ -z "${NIRI_SOCKET:-}" ]; }; then
        echo driftwm; return
    fi
    # (mango: when this runs inside it, or Monolith was set up there before)
    if [ -n "${MANGO_INSTANCE_SIGNATURE:-}" ] || { declare -f mango_switched >/dev/null && mango_switched && [ -z "$HYPRLAND_INSTANCE_SIGNATURE" ] && [ -z "${NIRI_SOCKET:-}" ]; }; then
        echo mango; return
    fi
    if [ -n "$HYPRLAND_INSTANCE_SIGNATURE" ] || hypr_switched \
        || { hypr_present && ! command -v niri >/dev/null 2>&1 && [ "${INSTALL_STATE:-}" != fresh ]; }; then echo hyprland; return; fi
    # (Bedrock couldn't be installed last time, and there's no niri instead: Bedrock again)
    if [ "$(cat "$DESKTOP_SAVED_FILE.failed" 2>/dev/null)" = bedrock ] && ! command -v niri >/dev/null 2>&1; then echo bedrock; return; fi
    # (Monolith set up before, on niri (from before the choice was saved): niri still)
    if [ "${INSTALL_STATE:-fresh}" != fresh ]; then echo niri; return; fi
    # (a new install: Bedrock, Monolith's own, where it runs (Linux); niri elsewhere)
    if declare -f bedrock_installable >/dev/null && bedrock_installable; then echo bedrock; else echo niri; fi
}
# (is desktop $1 installed? compositor_present asks about $DESKTOP)
desktop_here_now() { local keep=${DESKTOP:-} rc; DESKTOP=$1; compositor_present; rc=$?; DESKTOP=$keep; return $rc; }

FAILED_PKGS=()
PM_BATCH_TRIED=false
# what this system's map says of a package (nothing on Arch, which has no map)
pkg_map_spec() {
    case "${PM_NAME:-}" in
        dnf) dnf_spec "$1" ;;
        zypper) zypper_spec "$1" ;;
        apt) apt_spec "$1" ;;
        xbps) xbps_spec "$1" ;;
        apk) apk_spec "$1" ;;
        portage) portage_atoms "$1" ;;
        pkg) pkg_spec "$1" ;;
        fbsd) fbsd_spec "$1" ;;
    esac
}
# a package this system has only as a build from its source ("src:" in its map)
pkg_is_src() { [[ "$(pkg_map_spec "$1")" == src:* ]]; }
# the ones this system can't have at all ("none" in its map) out of the array named $1, into
# PKG_UNAVAILABLE: nothing to install, and no failure either
PKG_UNAVAILABLE=()
pkg_drop_unavailable() {
    local -n _list="$1"
    local _p _keep=()
    PKG_UNAVAILABLE=()
    for _p in "${_list[@]}"; do
        if [ "$(pkg_map_spec "$_p")" = none ]; then PKG_UNAVAILABLE+=("$_p"); else _keep+=("$_p"); fi
    done
    _list=("${_keep[@]}")
}

# reads a package list file (one per line, # comments allowed)
read_pkg_list() {
    [ -f "$1" ] || return 0
    sed -e 's/#.*//' -e 's/[[:space:]]//g' "$1" | grep -v '^$'
}

# resolves "a|b" alternatives to one real package name
resolve_pkg() {
    local spec="$1"
    [[ "$spec" == *"|"* ]] || { echo "$spec"; return; }
    local repo="${spec%%|*}" aur="${spec##*|}"
    if pm_has_pkg "$repo" || pm_is_installed "$repo"; then echo "$repo"; else echo "$aur"; fi
}

# the full list for the current menu choices
# ── how each package is installed (Packages overview): c compile / install, b binary (Gentoo:
# its prebuilt package from Gentoo's binhost when one matches, else it's compiled), x off (not
# installed by Monolith). Kept in ~/.config/monolith/package-picks, a line per package changed
PKG_PICKS_FILE="${XDG_CONFIG_HOME:-$HOME/.config}/monolith/package-picks"
declare -gA PKG_PICK=()
picks_load() {
    PKG_PICK=()
    [ -f "$PKG_PICKS_FILE" ] || return 0
    local name mode
    while read -r name mode; do
        [[ -n "$name" && "$mode" =~ ^[cbx]$ ]] && PKG_PICK["$name"]="$mode"
    done < "$PKG_PICKS_FILE"
}
picks_save() {
    mkdir -p "$(dirname "$PKG_PICKS_FILE")"
    local name
    {
        echo "# how Monolith installs these (the installer's Packages overview): c compile, b binary, x off"
        for name in "${!PKG_PICK[@]}"; do
            [ "${PKG_PICK[$name]}" != c ] && echo "$name ${PKG_PICK[$name]}"
        done | sort
    } > "$PKG_PICKS_FILE"
}
# pick_of_r NAME sets REPLY (no subshell: the overview asks it for every package on every
# redraw); pick_of NAME prints it
pick_of_r() {
    # (the important ones: always installed, and on Gentoo always as binaries)
    if pkg_needed "$1"; then [ "$PM_NAME" = portage ] && REPLY=b || REPLY=c; return; fi
    REPLY="${PKG_PICK[$1]:-c}"; [ "$PM_NAME" != portage ] && [ "$REPLY" = b ] && REPLY=c
    # (Artix: a service's start script, networkmanager-openrc, goes with its program: that one off,
    # the script is too)
    [[ "$1" =~ ^(.+)-(openrc|runit|dinit|s6)$ ]] && [ "${PKG_PICK[${BASH_REMATCH[1]}]:-c}" = x ] && REPLY=x
    return 0
}
pick_of() { pick_of_r "$1"; echo "$REPLY"; }
# the important ones: what the shell needs to come up working the first time (the scripts'
# python, the palette's matugen, the audio, the clipboard, niri on niri; Qt's Wayland module for
# your Qt apps). Never off, and on Gentoo binaries (with their dependencies), so a compile failure
# can't leave a grey screen. Where Gentoo has no binary (niri), it compiles on binaries of
# everything under it. (The shell itself is one program: modules/native.sh)
# (the list worked out once per desktop choice: this is asked many times, and a subshell each
# time made the overview slow to redraw)
PKG_NEEDED_LIST=""; PKG_NEEDED_FOR="-"
pkg_needed() {
    if [ "$PKG_NEEDED_FOR" != "${DESKTOP:-}" ]; then
        PKG_NEEDED_FOR="${DESKTOP:-}"
        PKG_NEEDED_LIST=" qt6-wayland python matugen jq git wl-clipboard pipewire wireplumber grim procps-ng "
        case "${DESKTOP:-}" in
            # (Hyprland, mango or niri: the desktop itself, and what it needs; installed when it isn't
            # there, which the installer asks about first: ask_compositor)
            *) PKG_NEEDED_LIST+="$(compositor_packages)" ;;
        esac
    fi
    [[ "$PKG_NEEDED_LIST" == *" $1 "* ]]
}
picks_load

# Video decoded by the graphics card (VA-API): a live wallpaper and its previews are, and without
# the driver for it the processor decodes them instead: 300 MB of memory and more for a 4K one, and
# a core or two kept busy. Debian and Ubuntu only recommend those drivers (and recommended packages
# aren't installed here), a small Void, Alpine, Fedora or openSUSE has none either. By the cards
# that are here: Mesa's for AMD (and an NVIDIA card on nouveau), Intel's own two for Intel (the
# newer cards' and the older ones': the right one is taken by itself). Arch's Mesa has its own
# built in; NVIDIA's own driver decodes without any of this.
# MONOLITH_GPU_IDS: the cards' vendor ids, for a test ("1002 8086").
video_decode_packages() {
    local id p
    case "$PM_NAME" in apt | pacman | xbps | apk | dnf | zypper) ;; *) return 0 ;; esac
    for id in ${MONOLITH_GPU_IDS-$(lspci -n 2>/dev/null | sed -n 's/^[^ ]* 03[0-9a-f]*: \([0-9a-f]*\):.*/\1/p' | sort -u)}; do
        case "$id" in
            1002) echo libva-mesa-driver ;;
            8086) printf '%s\n' intel-media-driver libva-intel-driver ;;
            10de) [ -d /proc/driver/nvidia ] || echo libva-mesa-driver ;;
        esac
    done | sort -u | while read -r p; do pm_has_pkg "$p" && echo "$p"; done
    return 0
}

# every package Monolith wants, whatever its pick (the overview lists these)
all_target_packages() {
    local project_root="$1" p
    for p in "${REQUIRED_PKGS[@]}"; do echo "$p"; done
    # (Hyprland as the desktop: no niri, its Xwayland helper or its portal; Hyprland brings its own)
    local skip=" "
    { [ "$DESKTOP" = hyprland ] || [ "$DESKTOP" = mango ]; } && skip=" niri xwayland-satellite xdg-desktop-portal-gnome "
    [ "$DESKTOP" = driftwm ] && skip=" niri xdg-desktop-portal-gnome "
    [ "$DESKTOP" = umbriel ] && skip=" niri xwayland-satellite xdg-desktop-portal-gnome "
    [ "$DESKTOP" = sway ] && skip=" niri xwayland-satellite xdg-desktop-portal-gnome "
    # (Bedrock: its own Xwayland, the wlroots portal for sharing)
    [ "$DESKTOP" = bedrock ] && skip=" niri xwayland-satellite xdg-desktop-portal-gnome "
    for p in "${KEYBIND_PKGS[@]}"; do [[ "$skip" == *" $p "* ]] || resolve_pkg "$p"; done
    # (mango as the desktop: mango itself, Xwayland in it, and the screen-sharing portal)
    [ "$DESKTOP" = mango ] && printf '%s\n' mangowm xdg-desktop-portal-wlr
    # (DriftWM as the desktop: it (from the AUR on Arch), Xwayland's helper and the portal)
    [ "$DESKTOP" = driftwm ] && drift_packages | tr ' ' '\n' | sed '/^$/d'
    # (Umbriel as the desktop: it, with its own portal and Xwayland (Arch))
    [ "$DESKTOP" = umbriel ] && umb_packages | tr ' ' '\n' | sed '/^$/d'
    # (sway as the desktop: sway itself (Xwayland built in) and the wlroots portal)
    [ "$DESKTOP" = sway ] && printf '%s\n' "$(sway_pkg)" xdg-desktop-portal-wlr
    # (Bedrock as the desktop: what it needs (it's installed on its own step, downloaded or built))
    [ "$DESKTOP" = bedrock ] && bedrock_packages | tr ' ' '\n' | sed '/^$/d'
    # (Hyprland as the desktop: Hyprland itself, and its portal)
    [ "$DESKTOP" = hyprland ] && printf '%s\n' hyprland xdg-desktop-portal-hyprland
    # (Debian only recommends it, and recommended packages aren't installed here: Hyprland said so at every login)
    [ "$DESKTOP" = hyprland ] && [ "$PM_NAME" = apt ] && pm_has_pkg hyprland-guiutils && echo hyprland-guiutils
    # (Hyprland's headers and a compiler: Desktop mode's title bars are built for the very Hyprland
    # that's there. Arch and Gentoo have them already; elsewhere they're packages of their own)
    [ "$DESKTOP" = hyprland ] && case "$PM_NAME" in apt | dnf | zypper) pm_has_pkg hyprland-dev && echo hyprland-dev ;; esac
    # (video decoded by the graphics card, where its driver is a package of its own)
    video_decode_packages
    if [ "$OPT_SDDM" = true ]; then sddm_packages; fi
    # (the apps picked for the keys, and their helpers: apps.sh)
    declare -f app_packages >/dev/null && app_packages
    # (Vessel switched on: bsdtar, which unpacks an archive dropped on it)
    if [ "${OPT_VESSEL:-false}" = true ] && declare -f vessel_packages >/dev/null; then vessel_packages | tr ' ' '\n' | sed '/^$/d'; fi
    for p in "${PM_EXTRA_PKGS[@]}"; do echo "$p"; done
    # (Artix: the services' start scripts, their own packages there)
    if declare -f pm_service_pkgs >/dev/null; then
        pm_service_pkgs networkmanager power-profiles-daemon bluez
        [ "$OPT_SDDM" = true ] && pm_service_pkgs sddm
    fi
}

# the group a package is shown in on the Packages page (what it's for). The ones the shell needs
# first; the apps picked are shown as the picks (apps), their helpers on their own (helpers)
# (pkg_group_r sets REPLY, no subshell: the page asks it for each package; pkg_groups_prepare first)
PKG_LOGIN_LIST=" "
pkg_groups_prepare() {
    PKG_LOGIN_LIST=" "
    [ "${OPT_SDDM:-false}" = true ] && PKG_LOGIN_LIST=" $(sddm_packages | tr '\n' ' ') "
    return 0
}
pkg_group() { pkg_group_r "$1"; echo "$REPLY"; }
pkg_group_r() {
    local p="$1"
    if pkg_needed "$p"; then REPLY=needed; return; fi
    if declare -f app_package_of >/dev/null && app_package_of "$p"; then REPLY=apps; return; fi
    case "$p" in
        tumbler | ffmpegthumbnailer | 7zip | poppler | udisks2 | libarchive) REPLY=helpers; return ;;
    esac
    [[ "$PKG_LOGIN_LIST" == *" $p "* ]] && { REPLY=login; return; }
    REPLY=other
    case "$p" in
        niri | xwayland-satellite | xdg-desktop-portal* | hyprland | mangowm | driftwm | umbriel | sway | swayfx \
            | swaylock | wooz* | wmctrl | qt5-wayland | qt6-wayland | qadwaitadecorations-qt6 \
            | xorg-xwayland | xwayland | libinput | libdisplay-info | mesa* | pixman | libxkbcommon | libdrm \
            | wayland | drm-kmod) REPLY=desktop ;;
        polkit* | dbus* | seatd | elogind | sndio | gsed | gnugrep | findutils | gawk | coreutils | diffutils) REPLY=system ;;
        pipewire* | wireplumber | libpulse | pavucontrol | alsa-utils | pamixer \
            | cava | songrec | playerctl | mpv) REPLY=sound ;;
        grim | slurp | satty | gpu-screen-recorder | wf-recorder | cliphist | wl-clip-persist | wl-clipboard \
            | zbar | tesseract*) REPLY=screen ;;
        networkmanager | bluez* | iw | power-profiles-daemon | upower | acpi | brightnessctl | ddcutil \
            | lm_sensors | wl-gammarelay-rs | wlsunset) REPLY=hardware ;;
        ttf-* | fontconfig | noto-fonts* | adwaita-icon-theme | adw-gtk-theme | qt5ct | qt6ct | breeze \
            | matugen | qt5-* | qt6-*) REPLY=looks ;;
        jq | socat | inotify-tools | bc | fd | ripgrep | file | psmisc | procps-ng | wget | curl | git | python \
            | python-* | imagemagick | ffmpeg | unzip | libnotify | xdg-utils | zenity | fastfetch | nano) REPLY=tools ;;
        *) REPLY=other ;;
    esac
}
# the groups, in the page's order, with their titles and what they're for
PKG_GROUPS=(needed helpers desktop sound screen hardware looks tools system login other)
pkg_group_title() {
    case "$1" in
        needed) echo "Needed" ;; helpers) echo "For the apps you picked" ;; desktop) echo "Desktop" ;; sound) echo "Sound and media" ;;
        screen) echo "Screenshots and clipboard" ;; hardware) echo "Network, Bluetooth and power" ;;
        looks) echo "Fonts and looks" ;; tools) echo "Tools the shell uses" ;; login) echo "Login screen" ;;
        system) echo "System services" ;;
        *) echo "Other" ;;
    esac
}
pkg_group_about() {
    case "$1" in
        needed) echo "The shell can't start without these, so they're always installed." ;;
        helpers) echo "Previews, archives, PDFs and drives in the file manager." ;;
        desktop) echo "The desktop Monolith runs on, and what it needs." ;;
        sound) echo "Volume, the sound panel, music controls and song recognition." ;;
        screen) echo "Screenshots, recording, the clipboard history, text from the screen." ;;
        hardware) echo "Wi-Fi, Bluetooth, batteries, brightness, night light." ;;
        looks) echo "Fonts, icons, and your colours on GTK and Qt apps." ;;
        tools) echo "Small programs the shell's widgets and scripts run." ;;
        login) echo "Monolith's login screen." ;;
        system) echo "Background services: the admin password prompt (polkit), D-Bus, seatd." ;;
        *) echo "Anything else Monolith uses that fits none of the groups above." ;;
    esac
}

# the ones to install: those not set to Off (what Monolith needs stays in)
target_packages() {
    local p
    while IFS= read -r p; do
        # (an app picked for the keys is installed: it's left out by picking None)
        [ "$(pick_of "$p")" = x ] && ! pkg_needed "$p" && ! { declare -f app_package_of >/dev/null && app_package_of "$p"; } && continue
        echo "$p"
    done < <(all_target_packages "$@")
}

suppress_tty_sleep() {
    setterm -blank 0 -powerdown 0 2>/dev/null || true
    printf '\033[9;0]' 2>/dev/null || true
}

bootstrap_installer_deps() {
    suppress_tty_sleep
    pm_prepare_repos

    local missing=()
    mapfile -t missing < <(bootstrap_missing)
    [ ${#missing[@]} -gt 0 ] && pm_bootstrap_install "${missing[@]}"
    pm_bootstrap_helper

    # (looked for again, whatever the package manager answered)
    mapfile -t missing < <(bootstrap_missing)
    [ ${#missing[@]} -gt 0 ] || return 0
    printf '\n\e[33m[ WARN ]\e[0m %s\n' "These couldn't be installed (why is above): ${missing[*]}. They're tried again with the other packages."
    if ! command -v python3 &>/dev/null; then
        echo "         Without Python the installer's full-screen pages can't be shown: its plain menu is, with the same choices."
    fi
    # (time to read it, before the menu takes the screen)
    if [ "${UPDATE_ONLY:-false}" != true ] && [ -t 0 ]; then read -r -t 30 -p "         Enter goes on, Ctrl+C stops here: " || true; echo; fi
    return 1
}

# the bootstrap tools that aren't here, one a line. PM_BOOTSTRAP_TOOLS mixes commands and packages
# (pciutils, fontconfig, base-devel, the BSDs' GNU tools under g-names), so each is looked for the
# right way instead of `command -v` on a package name
bootstrap_missing() {
    local tool cmd
    for tool in "${PM_BOOTSTRAP_TOOLS[@]}"; do
        cmd="$tool"
        case "$tool" in
            base-devel) { pacman -Q base-devel || pacman -Qg base-devel; } &>/dev/null || echo "$tool"; continue ;;
            pciutils) cmd=lspci ;;
            fontconfig) cmd=fc-cache ;;
            python) cmd=python3 ;;
            coreutils) cmd=gcp ;;
            gnugrep) cmd=ggrep ;;
            findutils) cmd=gfind ;;
        esac
        # (the program itself: install.sh has a function called git, which `command -v` took for it,
        # and git was never installed)
        type -P "$cmd" &>/dev/null || echo "$tool"
    done
}

# the font's main styles, in both its families: is the set in folder $1 a whole one?
iosevka_whole() {
    local fam st
    for fam in IosevkaNerdFont IosevkaNerdFontPropo; do
        for st in Regular Bold Italic BoldItalic; do [ -s "$1/$fam-$st.ttf" ] || return 1; done
    done
}
# here, all of it: marked by the install that put every file in. One from before the mark (54 files)
# counts by its main styles and how many there are, and is marked
iosevka_here() {
    local dir="$1" n
    n=$(find "$dir" -name '*.ttf' 2>/dev/null | wc -l)
    [ "$n" -gt 0 ] && [ -f "$dir/.monolith-complete" ] && return 0
    [ "$n" -ge 50 ] && iosevka_whole "$dir" && : > "$dir/.monolith-complete"
}

install_fonts() {
    local target_fonts_dir="$HOME/.local/share/fonts/IosevkaNerdFont"
    if ! iosevka_here "$target_fonts_dir"; then
        local font_cache="${XDG_CACHE_HOME:-"$HOME/.cache"}/monolith-fonts"
        rm -rf "${font_cache:?}"
        mkdir -p "$font_cache/new"
        echo -e "\n\e[36m[ INFO ]\e[0m Downloading Iosevka Nerd Font..."
        if ! curl -f -# -L --connect-timeout 15 --retry 3 "https://github.com/ryanoasis/nerd-fonts/releases/latest/download/Iosevka.zip" -o "$font_cache/Iosevka.zip"; then
            echo -e "\e[33m[ WARN ]\e[0m Failed to download fonts, skipping..."
        else
            echo -e "\e[36m[ INFO ]\e[0m Unpacking fonts..."
            # (unpacked whole here, then moved: marked only once every file is in, so one stopped
            # halfway is done again. Only these files' permissions are set, not your other fonts')
            if unzip -qo "$font_cache/Iosevka.zip" -d "$font_cache/new" -x '*Mono*' \
                && iosevka_whole "$font_cache/new" && chmod 644 "$font_cache"/new/*.ttf \
                && mkdir -p "$target_fonts_dir" && chmod 755 "$target_fonts_dir" \
                && mv -f "$font_cache"/new/*.ttf "$target_fonts_dir/" && : > "$target_fonts_dir/.monolith-complete"; then
                sudo mkdir -p /usr/share/fonts/IosevkaNerdFont
                sudo cp -r "$target_fonts_dir"/*.ttf /usr/share/fonts/IosevkaNerdFont/ 2>/dev/null || true
            else
                install_warn "The Iosevka font couldn't be unpacked whole (a broken download, or no room left). The next install or update tries again."
            fi
        fi
        rm -rf "${font_cache:?}"
    fi

    if command -v fc-cache &>/dev/null; then
        fc-cache -f "$HOME/.local/share/fonts" >/dev/null 2>&1 || true
    fi
}

configure_qt_icon_theme() {
    local icon_theme="Adwaita"
    local config_home="${XDG_CONFIG_HOME:-$HOME/.config}"
    local qtct

    for qtct in qt5ct qt6ct; do
        local conf="$config_home/$qtct/$qtct.conf"
        [ -d "$config_home/$qtct" ] || mkdir -p "$config_home/$qtct" 2>/dev/null || continue
        # (a link, dotfiles kept in a repository: the file it stands for, the link stays)
        [ ! -L "$conf" ] || conf="$(readlink -f "$conf")" || continue
        if [ ! -f "$conf" ]; then
            printf '[Appearance]\nicon_theme=%s\n' "$icon_theme" > "$conf"
        elif grep -q '^icon_theme=.\+' "$conf"; then
            continue
        elif grep -q '^icon_theme=' "$conf"; then
            sed -i "s|^icon_theme=.*|icon_theme=$icon_theme|" "$conf"
        elif grep -q '^\[Appearance\]' "$conf"; then
            sed -i "/^\[Appearance\]/a icon_theme=$icon_theme" "$conf"
        else
            printf '\n[Appearance]\nicon_theme=%s\n' "$icon_theme" >> "$conf"
        fi
    done

    # (Qt apps follow qt6ct only in Monolith's sessions: each desktop's config sets it (niri's
    # env.kdl, Hyprland's, mango's, DriftWM's and Umbriel's own, sway's start part and keys), and
    # `monolith start`. Older installs set it for every login in environment.d, which took KDE
    # Plasma's and others' own theming away: that file of Monolith's taken out, when it's still as
    # Monolith wrote it)
    local old_env="$config_home/environment.d/monolith-qt.conf"
    if [ -f "$old_env" ] && [ "$(cat "$old_env")" = "QT_QPA_PLATFORMTHEME=qt6ct" ]; then
        rm -f "$old_env"
    fi
}

find_sddm_binary() {
    local name="$1" dir
    local IFS=:
    for dir in ${SDDM_SEARCH_PATH:-/usr/local/bin:/usr/bin:/bin}; do
        if [ -x "$dir/$name" ]; then
            echo "$dir/$name"
            return 0
        fi
    done
    return 1
}

sddm_has_xorg() {
    find_sddm_binary Xorg >/dev/null || find_sddm_binary X >/dev/null
}

sddm_packages() {
    printf '%s\n' sddm qt6-declarative qt6-svg "${PM_SDDM_EXTRA_PKGS[@]}"
    # (on X11 the theme's Xsetup puts the login screen on one monitor with xrandr: where nothing
    # brought it, Gentoo and a bare Arch, every monitor showed it)
    if [ "$SDDM_WAYLAND" != true ]; then case "${PM_NAME:-pacman}" in pacman | portage) echo xorg-xrandr ;; esac; fi
    # (Fedora: the greeter's display server is a package of its own, pm/dnf.sh)
    if declare -f pm_sddm_pkgs >/dev/null; then pm_sddm_pkgs; return; fi
    # (Xorg being there is no reason to leave it out: the login screen then ran on X11, picked or not)
    if [ "$SDDM_WAYLAND" = true ] \
        && ! find_sddm_binary kwin_wayland >/dev/null \
        && ! find_sddm_binary weston >/dev/null; then
        echo weston
    fi
}

install_dependencies() {
    local project_root="$1"
    local install_state="$2"

    # (the desktop's own repository, now that it's picked: Gentoo's Hyprland)
    if declare -f pm_prepare_desktop >/dev/null; then pm_prepare_desktop || true; fi

    local target_list=() pkg
    mapfile -t target_list < <(target_packages "$project_root" | awk '!seen[$0]++')
    pkg_drop_unavailable target_list
    [ ${#PKG_UNAVAILABLE[@]} -gt 0 ] && echo -e "\e[36m[ INFO ]\e[0m Not available for ${OS_NAME:-this system}, so left out: ${PKG_UNAVAILABLE[*]}"

    if [[ "$install_state" == "fresh" ]]; then
        pm_full_upgrade
    fi

    # Portage: installed packages pick up the USE flags Monolith needs
    if declare -f pm_apply_use >/dev/null; then pm_apply_use || true; fi

    local missing_raw
    if ! missing_raw=$(pm_missing_pkgs "${target_list[@]}"); then
        install_warn "What's installed here already couldn't be looked up, so every package was asked for again. The package manager's own error is in the install log."
    fi

    local MISSING_PKGS=()
    while IFS= read -r pkg; do
        [[ -n "$pkg" ]] && MISSING_PKGS+=("$pkg")
    done <<< "$missing_raw"

    FAILED_PKGS=()
    # (the desktop picked, neither here nor to be had)
    for pkg in "${PKG_UNAVAILABLE[@]}"; do
        case "$pkg" in niri | hyprland | mangowm | sway) compositor_present || FAILED_PKGS+=("$pkg") ;; esac
    done

    if [ ${#MISSING_PKGS[@]} -eq 0 ]; then
        echo -e "\n\e[32m  $(t "installer.deps.all_installed")\e[0m\n"
    else
        echo -e "\n\e[33m  $(t "installer.deps.missing_count" "count=${#MISSING_PKGS[@]}")\e[0m"
        echo -e "\n\e[36m[ INFO ]\e[0m $(t "installer.deps.installing_title")\n"

        local SAFE_JOBS=$(( $(nproc) / 2 ))
        [[ $SAFE_JOBS -lt 1 ]] && SAFE_JOBS=1
        [[ $SAFE_JOBS -gt 4 ]] && SAFE_JOBS=4

        # pacman: leave out a mirror that doesn't have the files, before the downloads start
        if declare -f pm_prepare_downloads >/dev/null; then pm_prepare_downloads "${MISSING_PKGS[@]}" || true; fi

        if declare -f pm_install_batch >/dev/null; then
            if [[ " ${MISSING_PKGS[*]} " == *" swayfx "* ]] && ! sway_make_room; then
                swayfx_kept_sway
                local kept=()
                for pkg in "${MISSING_PKGS[@]}"; do [ "$pkg" = swayfx ] || kept+=("$pkg"); done
                MISSING_PKGS=("${kept[@]}")
            fi
            pm_install_batch "${MISSING_PKGS[@]}"
            MISSING_PKGS=("${PM_BATCH_LEFT[@]}")
            PM_BATCH_TRIED=true
        fi

        for pkg in "${MISSING_PKGS[@]}"; do
            echo -e "\n\e[36m=================================================================\e[0m"
            echo -e "\e[34m::\e[0m \e[1m$(t "installer.deps.installing_pkg" "pkg=$pkg")\e[0m"
            echo -e "\e[36m=================================================================\e[0m"

            if [ "$pkg" = swayfx ] && ! sway_make_room; then swayfx_kept_sway; continue; fi
            # (a program built from its source was tried in the batch already: a second build would
            # take as long and fail the same way)
            if [ "$PM_BATCH_TRIED" = true ] && pkg_is_src "$pkg"; then
                echo -e "\n\e[31m[ FAILED ] $(t "installer.deps.install_failed" "pkg=$pkg")\e[0m"
                FAILED_PKGS+=("$pkg")
                continue
            fi
            if pm_install_pkg "$pkg" "$SAFE_JOBS"; then
                echo -e "\n\e[32m[ OK ] $(t "installer.deps.install_ok" "pkg=$pkg")\e[0m"
            elif [ "$pkg" = swayfx ] && { sway_swap_end; command -v sway >/dev/null 2>&1 || pm_install_pkg sway "$SAFE_JOBS"; }; then
                # (SwayFX couldn't be installed: plain sway back, so there's a desktop to log in to)
                swayfx_kept_sway
            else
                echo -e "\n\e[31m[ FAILED ] $(t "installer.deps.install_failed" "pkg=$pkg")\e[0m"
                FAILED_PKGS+=("$pkg")
            fi
            sleep 0.2
        done
        sway_swap_end || true
    fi
    if declare -f pm_check_use >/dev/null; then pm_check_use || true; fi

    install_fonts
    configure_qt_icon_theme
}
