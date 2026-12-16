#!/usr/bin/env bash

SUPPORTED_DISTROS=(
    "arch"
    "endeavouros"
    "manjaro"
    "cachyos"
    "garuda"
    "arcolinux"
    "archcraft"
    "artix"
    "blackarch"
    "rebornos"
    "mabox"
    "blendos"
    "parch"
    "parchlinux"
    "biglinux"
    "archlabs"
    "archman"
    "alci"
    "bluestar"
    "archbang"
    "archex"
    "archstrike"
    "athena"
    "athenaos"
    "chimeraos"
    "ctlos"
    "crystal"
    "hefftorlinux"
    "instantos"
    "nyarch"
    "obarun"
    "hyperbola"
    "parabola"
    "salientos"
    "snal"
    "steamos"
    "holo"
    "stormos"
    "tearch"
    "xerolinux"
    "axyl"
    "omarchy"
)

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
    "grim" "playerctl" "satty" "xdg-desktop-portal-gtk" "slurp" "wmctrl" "power-profiles-daemon" "easyeffects" "lsp-plugins-lv2" "qt5-wayland" "qt5-quickcontrols" "qt5-quickcontrols2" "qt5-graphicaleffects" "qt6-wayland"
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

# sway is set up as SwayFX, sway with round corners (Monolith's corner radius), where the distro
# has it: the AUR (Arch), GURU (Gentoo), Void. Alpine has none and Fedora only third-party COPRs:
# plain sway there (square corners). SwayFX replaces sway (the same `sway` and `swaymsg`), so sway
# is taken out just before it's installed, and put back if SwayFX can't be
swayfx_offered() { case "${PM_NAME:-}" in pacman | portage | xbps | fbsd) return 0 ;; *) return 1 ;; esac; }
swayfx_here() { command -v sway >/dev/null 2>&1 && sway --version 2>/dev/null | grep -qi swayfx; }
sway_pkg() { if swayfx_offered; then echo swayfx; else echo sway; fi; }
# (before SwayFX goes in: plain sway out of its way)
sway_make_room() {
    swayfx_here && return 0
    command -v sway >/dev/null 2>&1 || return 0
    case "${PM_NAME:-}" in
        pacman) sudo pacman -Rdd --noconfirm sway >/dev/null 2>&1 || true ;;
        # (Gentoo: out of the world set; SwayFX's blocker then takes it out as SwayFX goes in)
        portage) sudo emerge --ask=n --deselect gui-wm/sway >/dev/null 2>&1 || true ;;
        xbps) sudo xbps-remove -Fy sway >/dev/null 2>&1 || true ;;
        fbsd) sudo pkg delete -fy sway >/dev/null 2>&1 || true ;;
    esac
}

# DriftWM: packaged only in the AUR (Arch: installed through yay or paru, as other AUR packages
# are); on the other Linux systems built from its source (wmsrc.sh: the maps say src:driftwm), and
# on the BSDs offered once it's there. X11 apps go through xwayland-satellite, screen sharing
# through the wlroots portal
wm_buildable() { declare -f wm_src_possible >/dev/null 2>&1 && wm_src_possible; }
drift_installable() { command -v driftwm >/dev/null 2>&1 || wm_buildable; }
drift_packages() { command -v driftwm >/dev/null 2>&1 || ! wm_buildable || printf 'driftwm '; echo "xwayland-satellite xdg-desktop-portal-wlr "; }

# Umbriel: in Arch's own repositories (its own screen-sharing portal and Xwayland come with it),
# Gentoo's GURU; on the other Linux systems built from its source (wmsrc.sh), on the BSDs offered
# once it's there
umb_installable() { command -v umbriel >/dev/null 2>&1 || wm_buildable; }
# (xdg-desktop-portal-wlr: screen sharing there, see umb_portals in umbriel.sh)
umb_packages() { command -v umbriel >/dev/null 2>&1 || ! wm_buildable || printf 'umbriel '; echo "xdg-desktop-portal-wlr "; }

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
    # (Monolith set up before, on niri (from before the choice was saved): niri still)
    if [ "${INSTALL_STATE:-fresh}" != fresh ]; then echo niri; return; fi
    # (a new install: Bedrock, Monolith's own, where it runs (Linux); niri elsewhere)
    if declare -f bedrock_installable >/dev/null && bedrock_installable; then echo bedrock; else echo niri; fi
}
# (is desktop $1 installed? compositor_present asks about $DESKTOP)
desktop_here_now() { local keep=${DESKTOP:-} rc; DESKTOP=$1; compositor_present; rc=$?; DESKTOP=$keep; return $rc; }

FAILED_PKGS=()
PM_BATCH_TRIED=false
# a package this system has only as a build from its source ("src:" in its map)
pkg_is_src() {
    local spec=""
    case "${PM_NAME:-}" in
        dnf) spec="$(dnf_spec "$1")" ;;
        xbps) spec="$(xbps_spec "$1")" ;;
        apk) spec="$(apk_spec "$1")" ;;
        portage) spec="$(portage_atoms "$1")" ;;
    esac
    [[ "$spec" == src:* ]]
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
        pipewire* | wireplumber | libpulse | pavucontrol | alsa-utils | pamixer | easyeffects | lsp-plugins-lv2 \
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

check_supported_os() {
    if [ "$EUID" -eq 0 ]; then
        echo "$(t "installer.os.error_root")" >&2
        exit 1
    fi

    # (OpenBSD has no os-release: its backend knows it)
    if { [ "$PM_NAME" = pkg ] || [ "$PM_NAME" = fbsd ]; } && pm_supports_os; then
        return 0
    fi
    if [ -f "${OS_RELEASE:-/etc/os-release}" ]; then
        local DETECTED_OS
        DETECTED_OS=$(awk -F= '/^ID=/{gsub(/"/, "", $2); print $2}' "${OS_RELEASE:-/etc/os-release}")

        for os in "${SUPPORTED_DISTROS[@]}"; do
            if [ "$DETECTED_OS" = "$os" ]; then
                return 0
            fi
        done

        if declare -f pm_supports_os >/dev/null && pm_supports_os; then
            return 0
        fi

        echo "$(t "installer.os.error_unsupported" "os=$DETECTED_OS")"
        exit 1
    else
        echo "$(t "installer.os.error_not_found")"
        exit 1
    fi
}

bootstrap_installer_deps() {
    suppress_tty_sleep
    pm_prepare_repos

    # PM_BOOTSTRAP_TOOLS mixes commands and packages (pciutils, fontconfig, base-devel),
    # so check each the right way instead of `command -v` on a package name
    local missing=()
    for tool in "${PM_BOOTSTRAP_TOOLS[@]}"; do
        case "$tool" in
            base-devel) { pacman -Q base-devel || pacman -Qg base-devel; } &>/dev/null || missing+=("$tool") ;;
            pciutils) command -v lspci &>/dev/null || missing+=("$tool") ;;
            fontconfig) command -v fc-cache &>/dev/null || missing+=("$tool") ;;
            python) command -v python3 &>/dev/null || missing+=("$tool") ;;
            *) command -v "$tool" &>/dev/null || missing+=("$tool") ;;
        esac
    done

    if [ ${#missing[@]} -gt 0 ]; then
        pm_bootstrap_install "${missing[@]}"
    fi

    pm_bootstrap_helper
}

install_fonts() {
    local target_fonts_dir="$HOME/.local/share/fonts/IosevkaNerdFont"
    if [ ! -d "$target_fonts_dir" ] || [ -z "$(ls -A "$target_fonts_dir" 2>/dev/null | grep -i "\.ttf")" ]; then
        local font_cache="${XDG_CACHE_HOME:-"$HOME/.cache"}/monolith-fonts"
        mkdir -p "$font_cache" "$target_fonts_dir"
        echo -e "\n\e[36m[ INFO ]\e[0m Downloading Iosevka Nerd Font..."
        if curl -# -L --connect-timeout 15 --retry 3 "https://github.com/ryanoasis/nerd-fonts/releases/latest/download/Iosevka.zip" -o "$font_cache/Iosevka.zip"; then
            if [ -f "$font_cache/Iosevka.zip" ]; then
                echo -e "\e[36m[ INFO ]\e[0m Unpacking fonts..."
                unzip -qo "$font_cache/Iosevka.zip" -d "$font_cache/" 2>/dev/null || true
                mv "$font_cache"/*.ttf "$target_fonts_dir/" 2>/dev/null || true
                rm -f "$target_fonts_dir/"*Mono*.ttf 2>/dev/null || true
                sudo mkdir -p /usr/share/fonts/IosevkaNerdFont
                sudo cp -r "$target_fonts_dir/"* /usr/share/fonts/IosevkaNerdFont/ 2>/dev/null || true
            fi
        else
            echo -e "\e[33m[ WARN ]\e[0m Failed to download fonts, skipping..."
        fi
        rm -rf "$font_cache"
    fi

    find "$HOME/.local/share/fonts" -type f -exec chmod 644 {} \; 2>/dev/null || true
    find "$HOME/.local/share/fonts" -type d -exec chmod 755 {} \; 2>/dev/null || true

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
    # (Fedora: the greeter's display server is a package of its own, pm/dnf.sh)
    if declare -f pm_sddm_pkgs >/dev/null; then pm_sddm_pkgs; return; fi
    if [ "$SDDM_WAYLAND" = true ] \
        && ! find_sddm_binary kwin_wayland >/dev/null \
        && ! find_sddm_binary weston >/dev/null \
        && ! sddm_has_xorg; then
        echo weston
    fi
}

install_dependencies() {
    local project_root="$1"
    local install_state="$2"

    local target_list=()
    mapfile -t target_list < <(target_packages "$project_root" | awk '!seen[$0]++')

    if [[ "$install_state" == "fresh" ]]; then
        pm_full_upgrade
    fi

    # Portage: installed packages pick up the USE flags Monolith needs
    if declare -f pm_apply_use >/dev/null; then pm_apply_use; fi

    local missing_raw
    missing_raw=$(pm_missing_pkgs "${target_list[@]}")

    local MISSING_PKGS=()
    while IFS= read -r pkg; do
        [[ -n "$pkg" ]] && MISSING_PKGS+=("$pkg")
    done <<< "$missing_raw"

    FAILED_PKGS=()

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
            [[ " ${MISSING_PKGS[*]} " == *" swayfx "* ]] && sway_make_room
            pm_install_batch "${MISSING_PKGS[@]}"
            MISSING_PKGS=("${PM_BATCH_LEFT[@]}")
            PM_BATCH_TRIED=true
        fi

        for pkg in "${MISSING_PKGS[@]}"; do
            echo -e "\n\e[36m=================================================================\e[0m"
            echo -e "\e[34m::\e[0m \e[1m$(t "installer.deps.installing_pkg" "pkg=$pkg")\e[0m"
            echo -e "\e[36m=================================================================\e[0m"

            [ "$pkg" = swayfx ] && sway_make_room
            # (a program built from its source was tried in the batch already: a second build would
            # take as long and fail the same way)
            if [ "$PM_BATCH_TRIED" = true ] && pkg_is_src "$pkg"; then
                echo -e "\n\e[31m[ FAILED ] $(t "installer.deps.install_failed" "pkg=$pkg")\e[0m"
                FAILED_PKGS+=("$pkg")
                continue
            fi
            if pm_install_pkg "$pkg" "$SAFE_JOBS"; then
                echo -e "\n\e[32m[ OK ] $(t "installer.deps.install_ok" "pkg=$pkg")\e[0m"
            elif [ "$pkg" = swayfx ] && ! command -v sway >/dev/null 2>&1 && pm_install_pkg sway "$SAFE_JOBS"; then
                # (SwayFX couldn't be installed: plain sway back, so there's a desktop to log in to)
                echo -e "\n\e[33m[ WARN ] SwayFX couldn't be installed, so plain sway is (windows with square corners)\e[0m"
            else
                echo -e "\n\e[31m[ FAILED ] $(t "installer.deps.install_failed" "pkg=$pkg")\e[0m"
                FAILED_PKGS+=("$pkg")
            fi
            sleep 0.2
        done
    fi

    install_fonts
    configure_qt_icon_theme
}
