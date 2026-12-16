#!/usr/bin/env bash
# Monolith installer. Run it from a clone of the repo, through install/get.sh, or with
# `monolith install` once Monolith is installed.

setterm -blank 0 -powerdown 0 2>/dev/null || true

# Finish even if the terminal goes away: an update stops the shell, and older versions opened
# the update terminal inside the shell's process group, so stopping the shell closed the
# terminal mid-update (leaving no shell and dead keybinds).
trap '' HUP

# --update: no menu, just bring an existing install up to date (used by Settings -> About -> Update).
# Keeps your niri config, login screen, wallpapers and settings; installs new dependencies.
UPDATE_ONLY=false
for arg in "$@"; do
    [ "$arg" = "--update" ] && UPDATE_ONLY=true
done

INSTALL_DIR="$(dirname "$(realpath "${BASH_SOURCE[0]}")")"
[ -f "$INSTALL_DIR/source.env" ] && source "$INSTALL_DIR/source.env"
REPO_SLUG="$(printf '%s' "${REPO_SLUG:-apolloKapa/monolith}" | tr -cd 'a-zA-Z0-9_./-')"
# older installs remember the repo under its earlier names
case "$REPO_SLUG" in kasc0b3r/monolith|kasc0b3r/dotfiles) REPO_SLUG="apolloKapa/monolith" ;; esac
MONOLITH_BRANCH="$(printf '%s' "${MONOLITH_BRANCH:-main}" | tr -cd 'a-zA-Z0-9_./-')"
CACHE_REPO="${XDG_CACHE_HOME:-$HOME/.cache}/monolith-installer"
export REPO_SLUG MONOLITH_BRANCH

die() { printf '\e[31m[ ERROR ]\e[0m %s\n' "$1" >&2; exit 1; }

[ "$EUID" -eq 0 ] && die "Run the installer as your normal user, not root (it asks for sudo when needed)."
# NixOS: everything is declared in the system's configuration; Monolith comes as a flake there
[ -e /etc/NIXOS ] \
    && die "This is NixOS: Monolith is installed declaratively there, from its flake (see nix/README.md in the repository), not with this installer."
command -v pacman &>/dev/null || command -v emerge &>/dev/null || command -v dnf &>/dev/null || command -v xbps-install &>/dev/null \
    || { { [ -f /etc/alpine-release ] || grep -qsx 'ID="\?chimera"\?' /etc/os-release; } && command -v apk &>/dev/null; } \
    || { [ "$(uname -s)" = OpenBSD ] && command -v pkg_add &>/dev/null; } \
    || { [ "$(uname -s)" = FreeBSD ] && command -v pkg &>/dev/null; } \
    || die "Monolith's installer supports Arch-based distros (pacman), Gentoo-based distros (Portage), Fedora-based distros (dnf), Void Linux (xbps), Alpine Linux and Chimera Linux (apk), OpenBSD (pkg_add) and FreeBSD (pkg). NixOS has its own way (a flake)."
# Fedora Atomic (Silverblue, Kinoite, Bazzite...): the system is an image, dnf can't change it
[ -e /run/ostree-booted ] \
    && die "This is an image-based system (Fedora Atomic: Silverblue, Kinoite, Bazzite...), which Monolith's installer can't install packages on. Fedora Workstation or another Fedora with dnf works."

# --- find the repo: the one this script is in, or a cached clone of GitHub -------------------
PROJECT_ROOT="$(dirname "$INSTALL_DIR")"
# git that never stops to ask for a password; uses the GitHub CLI login when there is one
# (needed while the repo is private)
gitx() {
    if command -v gh &>/dev/null && gh auth status &>/dev/null; then
        GIT_TERMINAL_PROMPT=0 git -c credential.helper= -c 'credential.helper=!gh auth git-credential' "$@"
    else
        GIT_TERMINAL_PROMPT=0 git "$@"
    fi
}

if [ ! -d "$PROJECT_ROOT/monolith/shell" ]; then
    if ! command -v git &>/dev/null; then
        if command -v pacman &>/dev/null; then sudo pacman -Syu --noconfirm --needed git
        elif command -v emerge &>/dev/null; then sudo emerge --ask=n --noreplace dev-vcs/git
        elif command -v xbps-install &>/dev/null; then sudo xbps-install -Sy git
        elif command -v apk &>/dev/null; then { command -v sudo >/dev/null && sudo apk add git; } || doas apk add git
        # (FreeBSD: it fell through to dnf here, "sudo: dnf: command not found", and the download failed)
        elif [ "$(uname -s)" = FreeBSD ] && command -v pkg &>/dev/null; then { command -v sudo >/dev/null && sudo pkg install -y git; } || doas pkg install -y git
        elif [ "$(uname -s)" = OpenBSD ]; then doas pkg_add git
        elif command -v dnf &>/dev/null; then sudo dnf install -y git-core; fi
        command -v git &>/dev/null || die "Monolith needs git to download itself, and it couldn't be installed. Install git, then run this again."
    fi
    if [ -d "$CACHE_REPO/.git" ]; then
        echo "Updating $REPO_SLUG ($MONOLITH_BRANCH)..."
        # (the copy from last time may come from another repo: Monolith v2 after the public one)
        git -C "$CACHE_REPO" remote set-url origin "https://github.com/$REPO_SLUG.git" 2>/dev/null
        gitx -C "$CACHE_REPO" fetch --depth 1 origin "$MONOLITH_BRANCH" 2>/dev/null \
            && git -C "$CACHE_REPO" reset --hard FETCH_HEAD >/dev/null \
            || echo "Couldn't update, using the copy from last time."
    else
        echo "Downloading $REPO_SLUG ($MONOLITH_BRANCH)..."
        rm -rf "$CACHE_REPO"
        gitx clone --depth 1 -b "$MONOLITH_BRANCH" "https://github.com/$REPO_SLUG.git" "$CACHE_REPO" 2>/dev/null \
            || die "Couldn't download $REPO_SLUG. If the repo is private, run 'gh auth login' first."
    fi
    PROJECT_ROOT="$CACHE_REPO"
    INSTALL_DIR="$CACHE_REPO/install"
    # run the installer that came with the download, so an update uses the new installer's
    # steps (and questions), not the copy installed with the old version
    if [ -z "${MONOLITH_INSTALLER_REEXEC:-}" ] && [ -f "$CACHE_REPO/install/install.sh" ]; then
        export MONOLITH_INSTALLER_REEXEC=1
        exec bash "$CACHE_REPO/install/install.sh" "$@"
    fi
fi
MODULES_DIR="$INSTALL_DIR/modules"

# --- modules ------------------------------------------------------------------------------------
source "$MODULES_DIR/pm.sh"
source "$MODULES_DIR/deps.sh"
source "$MODULES_DIR/service.sh"
source "$MODULES_DIR/deploy.sh"
source "$MODULES_DIR/native.sh"
source "$MODULES_DIR/files.sh"
source "$MODULES_DIR/vessel.sh"
source "$MODULES_DIR/apps.sh"
source "$MODULES_DIR/niri.sh"
source "$MODULES_DIR/pam.sh"
source "$MODULES_DIR/sddm.sh"
source "$MODULES_DIR/wallpapers.sh"
source "$MODULES_DIR/migrate.sh"
source "$MODULES_DIR/replace.sh"
source "$MODULES_DIR/hyprland.sh"
source "$MODULES_DIR/mango.sh"
source "$MODULES_DIR/wmsrc.sh"
source "$MODULES_DIR/drift.sh"
source "$MODULES_DIR/umbriel.sh"
source "$MODULES_DIR/bedrock.sh"
source "$MODULES_DIR/sway.sh"
source "$MODULES_DIR/hdmi.sh"
source "$MODULES_DIR/niripatches.sh"
source "$MODULES_DIR/ui.sh"
source "$MODULES_DIR/wizard.sh"
source "$MODULES_DIR/strings.sh"

# read the install state first (later steps create the state folder)
INSTALL_STATE="$(detect_install_state)"
OLD_VERSION="$(installed_version)"
TARGET_VERSION="$(repo_version "$PROJECT_ROOT")"
TARGET_COMMIT="$(repo_commit "$PROJECT_ROOT")"

bootstrap_installer_deps
DESKTOP="$(guess_desktop)"
# Hyprland's keys: what Monolith set up last time, else your own
HYPR_KEYS="$(hypr_keys_saved)"; HYPR_KEYS="${HYPR_KEYS:-mine}"
# (DriftWM: Monolith's keys, or its own with Monolith's shell keys added; as last time)
DRIFT_KEYS="$(cat "${XDG_CONFIG_HOME:-$HOME/.config}/driftwm/monolith/keys" 2>/dev/null)"; case "$DRIFT_KEYS" in own) ;; *) DRIFT_KEYS=monolith ;; esac
# (Umbriel: the same choice)
UMB_KEYS="$(cat "${XDG_CONFIG_HOME:-$HOME/.config}/umbriel/monolith/keys" 2>/dev/null)"; case "$UMB_KEYS" in own) ;; *) UMB_KEYS=monolith ;; esac
# (sway: the same choice; Monolith's keys unless you kept yours last time)
SWAY_KEYS="$(cat "${XDG_CONFIG_HOME:-$HOME/.config}/sway/monolith/keys" 2>/dev/null)"; case "$SWAY_KEYS" in own) ;; *) SWAY_KEYS=monolith ;; esac


# HDMI scaling (the compositor's display code patched): what was chosen before, else off
OPT_HDMI=false
{ hdmi_wanted || hdmi_patched; } && OPT_HDMI=true
# niri's extras (minimise buttons, windows across screens while dragged): niri patched, modules/niripatches.sh
OPT_NIRI_EXTRAS=false
{ niri_extras_wanted || niri_extras_patched; } && OPT_NIRI_EXTRAS=true

# Vessel, the launcher for games and apps outside Steam (modules/vessel.sh): an extra, off unless
# Monolith's is here already (then it's brought up to date along with Monolith)
OPT_VESSEL=false
vessel_present && OPT_VESSEL=true

# other shells on this PC (Noctalia, Caelestia, Waybar …): the ones on the desktop Monolith is
# set up on are replaced unless told not to. One on another desktop (Serpantinum on Hyprland
# while Monolith goes on niri or mango) is left as it is (other_shells_refresh, ui.sh)
other_shells_refresh

if [ "$UPDATE_ONLY" = true ]; then
    NIRI_MODE=keep
    OPT_SDDM=false
    OPT_REPLACE_SHELLS=false   # (an update never uninstalls anything)
    WALLPAPERS=none
    IS_REINSTALL=false
    # (an update: the full-screen display for its progress and its finish page, no questions)
    if ! wizard_start "install:Update"$'\x1d'"done:Done" 0; then
        printf "\n%sUpdating Monolith%s %s -> %s (%s)\n" "$BOLD" "$RESET" "${OLD_VERSION:-?}" "$TARGET_VERSION" "$TARGET_COMMIT"
    fi
else
    # the full-screen wizard (modules/wizard.sh, tui.py); the plain menu when it can't be shown
    if ! { wizard_start && wizard_run; }; then
        wizard_stop
        run_installer_ui
    fi
fi

# --- install ------------------------------------------------------------------------------------
# the steps it will take, in order (the install panel's list; the plain bars' count)
STEP_PLAN=("Packages")
[ "$OPT_REPLACE_SHELLS" = true ] && STEP_PLAN+=("Other shells")
STEP_PLAN+=("Monolith shell" "Apps")
case "$DESKTOP" in bedrock) STEP_PLAN+=("Bedrock") ;; hyprland) STEP_PLAN+=("Hyprland") ;; mango) STEP_PLAN+=("mango") ;; driftwm) STEP_PLAN+=("DriftWM") ;; umbriel) STEP_PLAN+=("Umbriel") ;; sway) STEP_PLAN+=("sway") ;; *) STEP_PLAN+=("niri") ;; esac
[ "$OPT_HDMI" = true ] && [ "$(hdmi_target)" = aquamarine ] && ! hdmi_patched && STEP_PLAN+=("HDMI scaling")
[ "$(hdmi_target)" = niri ] && niri_patches_wanted && ! niri_all_patched && STEP_PLAN+=("niri patches")
[ "$OPT_SDDM" = true ] && STEP_PLAN+=("Login screen")
[ "$WALLPAPERS" != none ] && STEP_PLAN+=("Wallpapers")
STEP_PLAN+=("Settings" "Services")
STEP_TOTAL=${#STEP_PLAN[@]}

# the password once, up front: sudo forgets it after a few minutes, and a long build (Portage can
# take hours) left the next package asking again, halfway through, maybe with no one there. Kept
# fresh every minute until the installer ends
if [ "$(id -u)" -ne 0 ] && command -v sudo >/dev/null; then
    # (in the full-screen display the password has its own page; when sudo still wants one after
    # it, or the page was left, it's asked in the plain terminal as before)
    if [ "$WIZ_ON" = true ] && ! sudo -n true 2>/dev/null; then
        wiz_password; _pw=$?
        if [ "$_pw" -eq 2 ] || [ "$_pw" -eq 3 ]; then wizard_stop; echo "Nothing was changed."; exit 0; fi
        sudo -n true 2>/dev/null || wizard_stop
    fi
    sudo -n true 2>/dev/null || printf '\n%sMonolith needs your password once, to install its packages.%s\n' "$BOLD" "$RESET"
    sudo -v || die "Monolith needs sudo to install its packages."
    ( while kill -0 "$$" 2>/dev/null; do sudo -n true 2>/dev/null; sleep 60; done ) &
    SUDO_KEEPALIVE=$!
    trap 'kill "$SUDO_KEEPALIVE" 2>/dev/null; cleanup_terminal' EXIT
fi

# from here on in the panel (progress, the steps, what it's doing), when the terminal can show it
if [ "$UPDATE_ONLY" = true ]; then progress_begin "Updating Monolith ${OLD_VERSION:-?} → $TARGET_VERSION" "$(T "Updating Monolith {} → {}" "${OLD_VERSION:-?}" "$TARGET_VERSION")"
else progress_begin "Installing Monolith $TARGET_VERSION" "$(T "Installing Monolith {}" "$TARGET_VERSION")"; fi
# (the display couldn't take the install over: closed, the plain bars instead)
[ "$PROG_WIZ" = true ] || wizard_stop

step "Packages"
install_dependencies "$PROJECT_ROOT" "$INSTALL_STATE"

# another shell, replaced: gone before Monolith's keys go into the niri / Hyprland config
if [ "$OPT_REPLACE_SHELLS" = true ]; then
    step "Other shells"
    mapfile -t _here < <(printf '%s\n' "$OTHER_SHELLS_HERE_LIST" | sed '/^$/d')
    [ ${#_here[@]} -gt 0 ] && remove_other_shells "${_here[@]}"
fi

step "Monolith shell"
# the new shell first, while the one you have keeps running: nothing of the old one is removed
# until the new one is in place. Before, the old shell's files went first, and when the download
# and the build both failed (Gentoo without clang, or updating before the release's build was
# uploaded) there was no shell at all, an empty screen
if ! install_native "$PROJECT_ROOT" && [ ! -x "$NATIVE_BIN" ]; then
    _wiz=$WIZ_ON
    progress_end
    [ "$_wiz" = true ] && wizard_failed "Its new shell could not be downloaded or built. The shell you have stays as it was." \
        "$(T "What went wrong is in {}" "${PROG_LOG/#$HOME/\~}")" "Try again later with: monolith install --update"
    wizard_stop
    declare -f tui_end >/dev/null && tui_end
    printf '\n%s%sMonolith was not updated: its new shell could not be downloaded or built.%s\n' "$BOLD" "$C_RED" "$RESET"
    printf 'The shell you have stays as it was. What went wrong is in %s\n' "${PROG_LOG:-the output above}"
    printf 'Try again later with: monolith install --update\n'
    command -v notify-send >/dev/null 2>&1 && notify-send -a Monolith -u critical "Monolith wasn't updated" "Its new shell couldn't be downloaded or built; the one you have stays. monolith install --update tries again" 2>/dev/null
    exit 1
fi
SHELL_WAS_RUNNING=false
# the shell (on older installs the Quickshell one, older still the classic one: stopped too, and the
# program started in their place at the end)
pgrep -f 'quickshell -p [^ ]*/shell/shell\.qml' >/dev/null && SHELL_WAS_RUNNING=true
pgrep -f 'quickshell -p [^ ]*/quickshell/Shell\.qml' >/dev/null && SHELL_WAS_RUNNING=true
# the native shell (beta) too: its keeper first, so its going isn't taken for a crash; started
# again at the end, the new build
if native_running; then
    SHELL_WAS_RUNNING=true
    pkill -u "$(id -u)" -f '^(/bin/)?sh [^ ]*/monolith native-run$' 2>/dev/null || true
    pkill -u "$(id -u)" -x monolith-bar 2>/dev/null || true
fi
pkill -f 'quickshell -p [^ ]*/shell/shell\.qml' 2>/dev/null || true
command -v monolithd >/dev/null 2>&1 && monolithd stop >/dev/null 2>&1 || true
deploy_shell "$PROJECT_ROOT"
step "Apps"
install_apps "$PROJECT_ROOT"
# (Vessel, when it's switched on: downloaded, else built; off, one that's here is left as it is)
if [ "$OPT_VESSEL" = true ]; then vessel_install "$PROJECT_ROOT" "$TARGET_VERSION" || true; fi
ensure_local_bin_path
install_desktop_entry "$PROJECT_ROOT"
deploy_dotfiles_extras "$PROJECT_ROOT"
setup_pam_service
# (OpenBSD: the terminal key on foot, in the keymap the desktops' keys are made from)
declare -f pm_fix_keys >/dev/null && pm_fix_keys

# (the desktop's own package, at the end of its step: built after all (Arch: from its source when
# the AUR package failed), it's no failure; still not there, it's said with the ones that failed)
wm_settle() {
    local kept=() x
    for x in "${FAILED_PKGS[@]}"; do [ "$x" = "$1" ] || kept+=("$x"); done
    FAILED_PKGS=("${kept[@]}")
    compositor_present || FAILED_PKGS+=("$1")
}

if [ "$DESKTOP" = bedrock ]; then
    # Bedrock, Monolith's own compositor: installed (downloaded, else built), on the login screen,
    # Monolith's keys made for it. It starts Monolith by itself; other desktops are left as they are
    step "Bedrock"
    bedrock_install "$PROJECT_ROOT" "$TARGET_VERSION" || true
    upgrade_local_bin_commands
elif [ "$DESKTOP" = hyprland ]; then
    # Monolith as Hyprland's shell (backs up ~/.config/hypr; `monolith hyprland off` undoes it)
    step "Hyprland"
    hypr_safe_switch || true
    upgrade_local_bin_commands
elif [ "$DESKTOP" = mango ]; then
    # Monolith as mango's shell (backs up ~/.config/mango; `monolith mango off` undoes it)
    step "mango"
    # (Arch: an AUR package that didn't build; built from its source instead)
    compositor_present || { [ "$PM_NAME" = pacman ] && wm_build_src mango; } || true
    wm_settle mangowm
    mango_switch || true
    declare -f pm_fix_keys >/dev/null && pm_fix_keys
    upgrade_local_bin_commands
elif [ "$DESKTOP" = driftwm ]; then
    # Monolith as DriftWM's shell (backs up ~/.config/driftwm; `monolith driftwm off` undoes it)
    step "DriftWM"
    # (Arch: an AUR package that didn't build; built from its source instead)
    compositor_present || { [ "$PM_NAME" = pacman ] && wm_build_src driftwm; } || true
    wm_settle driftwm
    drift_switch "$DRIFT_KEYS" || true
    upgrade_local_bin_commands
elif [ "$DESKTOP" = umbriel ]; then
    # Monolith as Umbriel's shell (backs up ~/.config/umbriel; `monolith umbriel off` undoes it)
    step "Umbriel"
    # (Arch: an AUR package that didn't build; built from its source instead)
    compositor_present || { [ "$PM_NAME" = pacman ] && wm_build_src umbriel; } || true
    wm_settle umbriel
    umb_switch "$UMB_KEYS" || true
    upgrade_local_bin_commands
elif [ "$DESKTOP" = sway ]; then
    # Monolith as sway's shell (backs up ~/.config/sway; `monolith sway off` undoes it)
    step "sway"
    sway_switch "$SWAY_KEYS" || true
    upgrade_local_bin_commands
else
step "niri"
setup_niri_config "$PROJECT_ROOT" "$NIRI_MODE"
# screenshot binds -> Monolith's screenshot tool, and let its keys (e.g. Meta+C copy) through niri
upgrade_screenshot_binds "$NIRI_DIR/config/keybinds.kdl" >/dev/null
upgrade_rofi_binds "$NIRI_DIR/config/keybinds.kdl"
upgrade_local_bin_commands
# keeping your own niri config: your keys stay, another shell's become Monolith's
[ "$NIRI_MODE" = keep ] && merge_niri_keys "$PROJECT_ROOT"
declare -f pm_fix_keys >/dev/null && pm_fix_keys
fi
# the other desktops Monolith is set up on: their files written again too, with the keys picked for
# each last time, so an update brings their fixes. Only the desktop picked here was, before: an
# update from Umbriel left Hyprland's keys as an old version wrote them, with the first key of
# each action alone (Super+Z, not Super+Space; #37, #48)
if [ "$DESKTOP" != hyprland ] && hypr_switched && hypr_present; then step "Hyprland (Monolith is set up there too)"; hypr_safe_switch || true; fi
if [ "$DESKTOP" != mango ] && mango_switched; then step "mango (Monolith is set up there too)"; mango_switch || true; fi
if [ "$DESKTOP" != driftwm ] && drift_switched; then step "DriftWM (Monolith is set up there too)"; drift_switch "$DRIFT_KEYS" || true; fi
if [ "$DESKTOP" != umbriel ] && umb_switched; then step "Umbriel (Monolith is set up there too)"; umb_switch "$UMB_KEYS" || true; fi
if [ "$DESKTOP" != sway ] && sway_switched; then step "sway (Monolith is set up there too)"; sway_switch "$SWAY_KEYS" || true; fi
# (the desktop chosen, so the next update starts from it)
mkdir -p "$(dirname "$DESKTOP_SAVED_FILE")" && echo "$DESKTOP" > "$DESKTOP_SAVED_FILE"
# HDMI scaling (aquamarine on Hyprland, niri on niri, patched): chosen in the menu, or patched
# again after an upgrade replaced it
# (on niri it's one of niri's patches: all of them in one build, with the extras, below)
if [ "$OPT_HDMI" = true ] && [ "$(hdmi_target)" = aquamarine ]; then
    hdmi_patched || step "HDMI scaling"
    install_hdmi_scaling "$PROJECT_ROOT"
elif [ "$OPT_HDMI" != true ] && [ -f "$HDMI_STATE_FILE" ]; then
    echo off > "$HDMI_STATE_FILE"
fi
# niri, patched (HDMI scaling, minimise buttons, windows across screens while dragged): every one
# wanted in one build, or patched again after an upgrade replaced it
if [ "$(hdmi_target)" = niri ] && niri_patches_wanted; then
    niri_all_patched || step "niri patches"
    install_niri_patches "$PROJECT_ROOT"
elif [ -f "$NIRI_EXTRAS_STATE_FILE" ] && [ "$OPT_NIRI_EXTRAS" != true ]; then
    echo off > "$NIRI_EXTRAS_STATE_FILE"
fi
# an older config (the classic shell's monolithd, its zoom script) moves over to this shell
"$BIN_DIR/monolith" migrate

# (OpenBSD: no sddm to set up, whatever was picked)
[ "$PM_NAME" = pkg ] && OPT_SDDM=false
if [ "$OPT_SDDM" = true ]; then
    step "Login screen"
    setup_sddm "$PROJECT_ROOT" "$INSTALL_STATE" "$IS_REINSTALL"
fi
# (an update: the login theme's files brought up to date, when it's Monolith's)
[ "$UPDATE_ONLY" = true ] && sddm_refresh_theme "$PROJECT_ROOT"

if [ "$WALLPAPERS" != none ]; then
    step "Wallpapers"
    # (random: 10 pictures and 2 live ones; more: 20 and 5; full: all of them)
    case "$WALLPAPERS" in
        full) install_wallpapers full ;;
        more) install_wallpapers 20 5 ;;
        *) install_wallpapers 10 2 ;;
    esac
else
    # (an update: live wallpapers that couldn't be downloaded before)
    retry_live_wallpapers || true
fi

step "Settings"
[ "$IS_REINSTALL" = true ] && rm -f "$SETTINGS_FILE" "$HOME/.config/monolith/next.json"
init_settings "$PROJECT_ROOT" "$(get_wallpaper_dir)"
# (the language picked on the installer's first page: Monolith's language too)
wizard_save_language
# (the login screen's background, picked in the installer's menu)
[ "$OPT_SDDM" = true ] && sddm_save_look
# another shell (Serpantinum) on this PC: leave it and its app colours alone
share_with_other_shell
quiet_other_shells

step "Services"
setup_services
write_version_state "$PROJECT_ROOT"

# switch over right away when we're inside a niri session (no reboot needed). niri only runs
# spawn-at-startup at login, so a fresh install has to start the shell itself. In any other
# session (Hyprland with Serpantinum, ...) Monolith waits until you log into niri.
if [ -n "$WAYLAND_DISPLAY" ] && [ -n "$NIRI_SOCKET" ] && { [ "$UPDATE_ONLY" != true ] || [ "$SHELL_WAS_RUNNING" = true ]; }; then
    "$BIN_DIR/monolith" start >/dev/null 2>&1 < /dev/null
    MONOLITH_STARTED=true
# (Bedrock, Monolith's own: the shell this install stopped comes back straight away. A new
# Bedrock itself waits for the next login)
elif [ -n "${BEDROCK_SOCKET:-}" ] && [ "$SHELL_WAS_RUNNING" = true ]; then
    "$BIN_DIR/monolith" start >/dev/null 2>&1 < /dev/null
    MONOLITH_STARTED=true
# Hyprland with Monolith as its shell: the shell this install stopped comes back straight away (it
# stayed gone until the next login after every update). Not when another shell is still running
# this session (switching over happens at the next login)
elif [ -n "$HYPRLAND_INSTANCE_SIGNATURE" ] && [ "$SHELL_WAS_RUNNING" = true ] && hypr_switched; then
    "$BIN_DIR/monolith" start >/dev/null 2>&1 < /dev/null
    MONOLITH_STARTED=true
# (mango with Monolith as its shell: the same)
elif [ -n "${MANGO_INSTANCE_SIGNATURE:-}" ] && [ "$SHELL_WAS_RUNNING" = true ] && mango_switched; then
    "$BIN_DIR/monolith" start >/dev/null 2>&1 < /dev/null
    MONOLITH_STARTED=true
# (DriftWM with Monolith as its shell: the same)
elif [ "${XDG_CURRENT_DESKTOP:-}" = driftwm ] && [ "$SHELL_WAS_RUNNING" = true ] && drift_switched; then
    "$BIN_DIR/monolith" start >/dev/null 2>&1 < /dev/null
    MONOLITH_STARTED=true
# (Umbriel with Monolith as its shell: the same)
elif [ -n "${UMBRIEL_SOCKET:-}" ] && [ "$SHELL_WAS_RUNNING" = true ] && umb_switched; then
    "$BIN_DIR/monolith" start >/dev/null 2>&1 < /dev/null
    MONOLITH_STARTED=true
# (sway with Monolith as its shell: the same)
elif [ -n "${SWAYSOCK:-}" ] && [ "$SHELL_WAS_RUNNING" = true ] && sway_switched; then
    "$BIN_DIR/monolith" start >/dev/null 2>&1 < /dev/null
    MONOLITH_STARTED=true
fi

_wiz=$PROG_WIZ
progress_end
if [ "$TUI_ON" = true ] || { [ "$_wiz" = true ] && [ "$WIZ_ON" = true ]; }; then
    # (the finish screen in the panel, updates too: Later / Restart now)
    draw_completion_screen
elif [ "$UPDATE_ONLY" = true ]; then
    printf "\n%s%sMonolith is up to date (%s).%s\n" "$BOLD" "$C_GREEN" "$TARGET_VERSION" "$RESET"
    if [ ${#FAILED_PKGS[@]} -gt 0 ]; then
        printf "%sThese packages failed to install: %s%s\n" "$C_RED" "${FAILED_PKGS[*]}" "$RESET"
    fi
    printf "A restart makes sure everything (keybinds, login screen, services) uses the new version.\n"
    answer=""
    if { : < /dev/tty; } 2>/dev/null; then
        printf "\n%s%sRestart your computer now?%s\n" "$BOLD" "$C_CYAN" "$RESET"
        read -r -p "  [y] restart now   [n] later: " answer < /dev/tty || true
    elif command -v notify-send >/dev/null 2>&1 && { [ -n "${DBUS_SESSION_BUS_ADDRESS:-}" ] || [ -S "${XDG_RUNTIME_DIR:-/run/user/$(id -u)}/bus" ]; }; then
        # no terminal to ask in: ask with a notification instead
        # (only inside a session, where one can be shown: an update run over ssh or from a timer
        # sat here for the quarter of an hour below)
        # (an answer within a quarter of an hour, else "later": with no notification server to show
        # it, notify-send waited for ever and the update never finished)
        answer=$(timeout 900 notify-send -a "Monolith" -u critical -A "y=Restart now" -A "n=Later" --wait \
            "Monolith updated to $TARGET_VERSION" "Restart now so everything uses the new version?" 2>/dev/null)
    fi
    if [[ "$answer" =~ ^[Yy] ]]; then
        enable_later_services
        systemctl reboot 2>/dev/null || loginctl reboot 2>/dev/null || sudo reboot
    else
        printf "OK, the new version is active; restart whenever you like.\n"
        command -v notify-send >/dev/null 2>&1 && notify-send -a "Monolith" "Monolith updated to $TARGET_VERSION" "Restart later so keybinds, login screen and services pick it up." 2>/dev/null || true
    fi
else
    draw_completion_screen
fi

# (runit: the login screen switched on now that the install is over: switching it on starts it)
enable_later_services
