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
    "kitty" "cava" "zbar" "tesseract" "tesseract-data-eng" "songrec" "pavucontrol" "alsa-utils"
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

# what niri + the Monolith keybinds/autostart call
# ("a|b": use a from the repos, else b from the AUR)
KEYBIND_PKGS=(
    "niri" "xwayland-satellite" "xdg-desktop-portal-gnome"
    "jq" "cliphist" "wl-clipboard" "playerctl" "brightnessctl"
    "grim" "slurp" "swaylock" "wireplumber"
    "kitty" "thunar" "tumbler" "ffmpegthumbnailer" "mission-center" "librewolf|librewolf-bin" "wooz|wooz-git"
    "noto-fonts-cjk" "breeze"
)

OPT_KEYBIND_APPS=true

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
        sway) command -v sway >/dev/null 2>&1 ;;
        *) command -v niri >/dev/null 2>&1 ;;
    esac
}
compositor_name() { case "${DESKTOP:-niri}" in hyprland) echo Hyprland ;; mango) echo mango ;; driftwm) echo DriftWM ;; umbriel) echo Umbriel ;; sway) echo sway ;; *) echo niri ;; esac; }
compositor_packages() { case "${DESKTOP:-niri}" in hyprland) echo "hyprland xdg-desktop-portal-hyprland " ;; mango) echo "mangowm xdg-desktop-portal-wlr " ;; driftwm) drift_packages ;; umbriel) umb_packages ;; sway) echo "$(sway_pkg) xdg-desktop-portal-wlr " ;; *) echo "niri xwayland-satellite " ;; esac; }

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
# are), so elsewhere it's offered once it's installed; X11 apps go through xwayland-satellite,
# screen sharing through the wlroots portal
drift_installable() { command -v driftwm >/dev/null 2>&1 || [ "${PM_NAME:-}" = pacman ]; }
drift_packages() { [ "${PM_NAME:-}" = pacman ] && printf 'driftwm '; echo "xwayland-satellite xdg-desktop-portal-wlr "; }

# Umbriel: in Arch's own repositories (its own screen-sharing portal and Xwayland come with it), new elsewhere: offered there
# once it's installed (from source, or its Nix flake)
umb_installable() { command -v umbriel >/dev/null 2>&1 || [ "${PM_NAME:-}" = pacman ]; }
# (xdg-desktop-portal-wlr: screen sharing there, see umb_portals in umbriel.sh)
umb_packages() { [ "${PM_NAME:-}" = pacman ] && printf 'umbriel '; echo "xdg-desktop-portal-wlr "; }

guess_desktop() {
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
        || { hypr_present && ! command -v niri >/dev/null 2>&1; }; then echo hyprland; else echo niri; fi
}

FAILED_PKGS=()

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
    if [ "$OPT_KEYBIND_APPS" = true ]; then
        for p in "${KEYBIND_PKGS[@]}"; do [[ "$skip" == *" $p "* ]] || resolve_pkg "$p"; done
    elif [ "$DESKTOP" = niri ]; then
        echo niri
    fi
    # (mango as the desktop: mango itself, Xwayland in it, and the screen-sharing portal)
    [ "$DESKTOP" = mango ] && printf '%s\n' mangowm xdg-desktop-portal-wlr
    # (DriftWM as the desktop: it (from the AUR on Arch), Xwayland's helper and the portal)
    [ "$DESKTOP" = driftwm ] && drift_packages | tr ' ' '\n' | sed '/^$/d'
    # (Umbriel as the desktop: it, with its own portal and Xwayland (Arch))
    [ "$DESKTOP" = umbriel ] && umb_packages | tr ' ' '\n' | sed '/^$/d'
    # (sway as the desktop: sway itself (Xwayland built in) and the wlroots portal)
    [ "$DESKTOP" = sway ] && printf '%s\n' "$(sway_pkg)" xdg-desktop-portal-wlr
    # (Hyprland as the desktop: Hyprland itself, and its portal)
    [ "$DESKTOP" = hyprland ] && printf '%s\n' hyprland xdg-desktop-portal-hyprland
    if [ "$OPT_SDDM" = true ]; then sddm_packages; fi
    for p in "${PM_EXTRA_PKGS[@]}"; do echo "$p"; done
    # (Artix: the services' start scripts, their own packages there)
    if declare -f pm_service_pkgs >/dev/null; then
        pm_service_pkgs networkmanager power-profiles-daemon bluez
        [ "$OPT_SDDM" = true ] && pm_service_pkgs sddm
    fi
}

# the ones to install: those not set to Off (what Monolith needs stays in)
target_packages() {
    local p
    while IFS= read -r p; do
        [ "$(pick_of "$p")" = x ] && ! pkg_needed "$p" && continue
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
        fi

        for pkg in "${MISSING_PKGS[@]}"; do
            echo -e "\n\e[36m=================================================================\e[0m"
            echo -e "\e[34m::\e[0m \e[1m$(t "installer.deps.installing_pkg" "pkg=$pkg")\e[0m"
            echo -e "\e[36m=================================================================\e[0m"

            [ "$pkg" = swayfx ] && sway_make_room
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
