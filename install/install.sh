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
# --offline: install the copy downloaded last time, without asking GitHub for a newer one.
UPDATE_ONLY=false
OFFLINE=false
for arg in "$@"; do
    [ "$arg" = "--update" ] && UPDATE_ONLY=true
    [ "$arg" = "--offline" ] && OFFLINE=true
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

# which package manager is this system's: PM_NAME (pacman, portage, dnf, zypper, apt, xbps, apk, pkg = OpenBSD,
# fbsd), else 1 and why in PM_WHY. By what the system says it is (os-release), not by the first tool
# found: pacman can be installed on Fedora or Debian too, and its packages aren't theirs. One that
# doesn't say goes by its tool, when there's only one. (modules/pm.sh reads this function from here)
pm_detect() {
    local all="Monolith's installer supports Arch-based distros (pacman), Gentoo-based distros (Portage), Fedora-based distros (dnf), openSUSE Tumbleweed and Slowroll (zypper), Debian 13 and newer (apt), Void Linux (xbps), Alpine Linux and Chimera Linux (apk), OpenBSD (pkg_add) and FreeBSD (pkg). NixOS has its own way (a flake)."
    local f=/etc/os-release id="" like="" name="" ver="" w want="" why="" tools=()
    PM_NAME=""; PM_WHY=$all
    case "$(uname -s)" in
        OpenBSD) command -v pkg_add >/dev/null && PM_NAME=pkg; [ -n "$PM_NAME" ]; return ;;
        FreeBSD) command -v pkg >/dev/null && PM_NAME=fbsd; [ -n "$PM_NAME" ]; return ;;
    esac
    [ -f "$f" ] || f=/usr/lib/os-release
    if [ -f "$f" ]; then
        id="$(sed -n 's/^ID=//p' "$f" | tr -d "\"'")"
        like="$(sed -n 's/^ID_LIKE=//p' "$f" | tr -d "\"'")"
        name="$(sed -n 's/^PRETTY_NAME=//p' "$f" | tr -d "\"'")"
        ver="$(sed -n 's/^VERSION_ID=//p' "$f" | tr -d "\"'")"
    fi
    # (its own name first, then what it's made from. RHEL and its rebuilds say "fedora" too and have
    # none of what Monolith runs on: no niri, no Hyprland)
    for w in "$id" $like; do
        case "$w" in
            arch | archlinux | artix | manjaro | endeavouros | cachyos | garuda | steamos | parabola | hyperbola | blackarch | chimeraos | omarchy) want=pacman ;;
            gentoo) want=portage ;;
            fedora) want=dnf ;;
            void) want=xbps ;;
            alpine | postmarketos | chimera) want=apk ;;
            opensuse-tumbleweed | opensuse-slowroll) want=zypper ;;
            # (Leap and SUSE's own: a niri from 2024, no Hyprland, older libraries than Bedrock wants)
            opensuse-leap | sles | sled | sle*) want=no; why=" Its packages are too old for Monolith. openSUSE Tumbleweed or Slowroll works." ;;
            *aeon* | *kalpa* | *microos* | sl-micro) want=no; why=" It is an image-based system, which Monolith's installer can't install packages on. openSUSE Tumbleweed or Slowroll works." ;;
            # (Debian: 13 on. testing and unstable have no number)
            debian)
                if [ "$w" != "$id" ]; then want=no; why=" It is made from Debian, but not one Monolith is tried on. Debian 13 or newer works."
                elif [ -n "$ver" ] && [ "${ver%%.*}" -lt 13 ] 2>/dev/null; then want=no; why=" Its libraries and graphics drivers are too old for Monolith. Debian 13 (trixie) or newer works."
                else want=apt; fi ;;
            # (Ubuntu: the one it's been installed on; what's made from it brings other repositories and names)
            ubuntu)
                if [ "$w" != "$id" ]; then want=no; why=" It is made from Ubuntu, but not one Monolith is tried on. Ubuntu 26.04 and Debian 13 or newer work."
                elif [ "$ver" = 26.04 ]; then want=apt
                else want=no; why=" Monolith is tried on Ubuntu 26.04 only, and on Debian 13 or newer."; fi ;;
            suse | opensuse*) want=no ;;
            rhel | centos | almalinux | rocky | ol | circle | eurolinux | navylinux | cloudlinux) [ "$w" = "$id" ] && want=no ;;
        esac
        [ -z "$want" ] || break
    done
    command -v pacman >/dev/null && tools+=(pacman)
    command -v emerge >/dev/null && tools+=(portage)
    command -v dnf >/dev/null && command -v rpm >/dev/null && tools+=(dnf)
    command -v zypper >/dev/null && command -v rpm >/dev/null && tools+=(zypper)
    command -v apt-get >/dev/null && command -v dpkg >/dev/null && tools+=(apt)
    command -v xbps-install >/dev/null && tools+=(xbps)
    command -v apk >/dev/null && { [ "$want" = apk ] || [ -f /etc/alpine-release ]; } && tools+=(apk)
    if [ "$want" = no ]; then PM_WHY="This is ${name:-$id}.${why:- $all}"; return 1; fi
    if [ -n "$want" ]; then
        case " ${tools[*]} " in *" $want "*) PM_NAME=$want; return 0 ;; esac
        PM_WHY="This is ${name:-$id}, but its package manager isn't here. $all"
        return 1
    fi
    case ${#tools[@]} in
        0) return 1 ;;
        # (one made from Debian that doesn't say so: refused as the ones that do)
        1) [ "${tools[0]}" != apt ] || { PM_WHY="This is ${name:-a system made from Debian}. Monolith isn't tried on it. Debian 13 or newer works."; return 1; }
            PM_NAME=${tools[0]}; return 0 ;;
    esac
    PM_WHY="This system (${name:-no name in /etc/os-release}) has more than one package manager (${tools[*]}), and doesn't say which distro it's made from, so it isn't clear which one is its own. $all"
    return 1
}
pm_detect || die "$PM_WHY"
# Fedora Atomic (Silverblue, Kinoite, Bazzite...): the system is an image, dnf can't change it
[ -e /run/ostree-booted ] \
    && die "This is an image-based system (Fedora Atomic: Silverblue, Kinoite, Bazzite...), which Monolith's installer can't install packages on. Fedora Workstation or another Fedora with dnf works."

# --- find the repo: the one this script is in, or a cached clone of GitHub -------------------
PROJECT_ROOT="$(dirname "$INSTALL_DIR")"
# git that never stops to ask for a password; uses the GitHub CLI login when there is one
# (needed while the repo is private)
# (GIT_PLAIN: without your own git settings, get_monolith below. A function, so nothing the installer
# starts, the shell and the terminals opened from it, gets git without them)
GIT_PLAIN="${MONOLITH_GIT_PLAIN:-false}"
git() {
    if [ "$GIT_PLAIN" = true ]; then env GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 git -c http.version=HTTP/1.1 "$@"
    else command git "$@"; fi
}
gitx() {
    if command -v gh &>/dev/null && gh auth status &>/dev/null; then
        GIT_TERMINAL_PROMPT=0 git -c credential.helper= -c 'credential.helper=!gh auth git-credential' "$@"
    else
        GIT_TERMINAL_PROMPT=0 git "$@"
    fi
}

# The newest Monolith into $CACHE_REPO. One try with git was all there was, and whatever went wrong was
# said to be the connection: a git set up to reach GitHub over SSH or through a proxy that's gone, a
# full disk, a moment's hiccup. So: tried again, by turns with your git settings and without them (and
# over HTTP/1.1, which gets through where HTTP/2 is cut off), then as a plain download without git.
# GET_ERR: what was said on the way
GET_ERR=""
get_git() {
    if [ -d "$CACHE_REPO/.git" ]; then
        # (the copy from last time may come from another repo: Monolith v2 after the public one)
        git -C "$CACHE_REPO" remote set-url origin "https://github.com/$REPO_SLUG.git"
        gitx -C "$CACHE_REPO" fetch -q --depth 1 origin "$MONOLITH_BRANCH" \
            && git -C "$CACHE_REPO" reset -q --hard FETCH_HEAD && return 0
    fi
    rm -rf "$CACHE_REPO.new"
    gitx clone -q --depth 1 -b "$MONOLITH_BRANCH" "https://github.com/$REPO_SLUG.git" "$CACHE_REPO.new" && get_place
}
get_place() { rm -rf "$CACHE_REPO" && mv "$CACHE_REPO.new" "$CACHE_REPO"; }
# (GitHub's archive of the branch; which commit it is, is written in it: repo_commit reads .commit)
get_archive() {
    command -v curl >/dev/null 2>&1 || return 1
    local f="$CACHE_REPO.tar.gz" ok=1 id
    rm -rf "$CACHE_REPO.new"
    if mkdir -p "$CACHE_REPO.new" && curl -fsSL --proto '=https' --retry 3 --connect-timeout 15 -o "$f" "https://codeload.github.com/$REPO_SLUG/tar.gz/refs/heads/$MONOLITH_BRANCH" \
        && tar -xzf "$f" -C "$CACHE_REPO.new" --strip-components=1 && [ -f "$CACHE_REPO.new/install/install.sh" ]; then
        id="$(gzip -dc "$f" 2>/dev/null | command git get-tar-commit-id 2>/dev/null | cut -c1-8)"
        printf '%s\n' "${id:-local}" > "$CACHE_REPO.new/.commit" && get_place && ok=0
    fi
    rm -rf "$f" "$CACHE_REPO.new"
    return $ok
}
# does GitHub answer at all? 2: can't tell (no curl yet)
github_answers() {
    command -v curl >/dev/null 2>&1 || return 2
    curl -sS -o /dev/null --connect-timeout 10 --max-time 20 https://github.com/robots.txt
}
get_monolith() {
    local n err first="$GIT_PLAIN"
    mkdir -p "${CACHE_REPO%/*}"
    err="$(mktemp)" || err=/dev/null
    for n in 1 2 3 4; do
        case "$n" in 1 | 3) GIT_PLAIN=$first ;; *) GIT_PLAIN=true ;; esac
        if get_git 2>> "$err"; then
            [ "$err" = /dev/null ] || rm -f "$err"
            export MONOLITH_GIT_PLAIN="$GIT_PLAIN"
            return 0
        fi
        rm -rf "$CACHE_REPO.new"
        # (no answer from GitHub at all, twice: no use going on)
        if [ "$n" -ge 2 ]; then github_answers 2>> "$err"; [ $? -ne 0 ] && [ $? -ne 2 ] && break; fi
        [ "$n" = 1 ] && echo "That didn't work; trying again..."
        sleep "$n"
    done
    GIT_PLAIN=true; export MONOLITH_GIT_PLAIN=true
    if get_archive 2>> "$err"; then [ "$err" = /dev/null ] || rm -f "$err"; return 0; fi
    GET_ERR="$(grep -iE '^(fatal|error|curl|tar|rm|mv|mkdir|ssh)|denied|space left|could not|unable to' "$err" 2>/dev/null | tail -n 1)"
    [ "$err" = /dev/null ] || rm -f "$err"
    return 1
}
# why it couldn't be had: the connection only when it's the connection
get_why() {
    if github_answers 2>/dev/null; then
        echo "Couldn't download the newest Monolith. Your connection is fine: GitHub answers. What went wrong:"
    else
        echo "Couldn't reach GitHub to get the newest Monolith. What was said:"
    fi
    echo "  ${GET_ERR:-(nothing)}"
}

# the copy downloaded last time, when GitHub can't be asked for a newer one: only when you say so (it
# used to be installed without a word, and said to be up to date; one older than what you have took
# you back a version). 1: not now
use_old_copy() {
    local cached have older="" a=""
    cached="$(head -n 1 "$CACHE_REPO/monolith/version.txt" 2>/dev/null)"
    have="$(head -n 1 "$PROJECT_ROOT/version.txt" 2>/dev/null)"
    [ -n "$cached" ] && [ -f "$CACHE_REPO/install/install.sh" ] || return 1
    [ -n "$have" ] && [ "$cached" != "$have" ] \
        && [ "$(printf '%s\n%s\n' "$cached" "$have" | sort -t. -k1,1n -k2,2n -k3,3n | head -n 1)" = "$cached" ] && older=", older than the $have you have"
    if [ "$OFFLINE" = true ] && [ -z "$older" ]; then echo "Using the copy from last time ($cached)."; return 0; fi
    { : < /dev/tty; } 2>/dev/null || return 1
    printf 'The copy from last time is %s%s. Install that one? [y/N] ' "$cached" "$older"
    read -r a < /dev/tty || return 1
    case "$a" in y | Y | yes | Yes) return 0 ;; esac
    return 1
}

# One install at a time: two (Settings' update and one in a terminal) empty each other's download and
# build folders. A note left by one that has ended doesn't count. (no flock on the BSDs; the newer
# installer this one hands over to keeps its number)
only_one() {
    local f="${XDG_CACHE_HOME:-$HOME/.cache}/monolith/installing" pid="" cmd=""
    mkdir -p "${f%/*}" 2>/dev/null
    ( set -C; echo $$ > "$f" ) 2>/dev/null && return 0
    read -r pid < "$f" 2>/dev/null
    case "$pid" in '' | *[!0-9]* | $$) ;; *)
        if [ -r "/proc/$pid/cmdline" ]; then cmd="$(tr '\0' ' ' < "/proc/$pid/cmdline" 2>/dev/null)"
        else cmd="$(ps -ww -o command= -p "$pid" 2>/dev/null)"; fi
        case "$cmd" in *install.sh*) return 1 ;; esac ;;
    esac
    echo $$ > "$f" 2>/dev/null
    return 0
}
only_one || die "Monolith is being installed or updated in another window already. Let that one finish first."

if [ ! -d "$PROJECT_ROOT/monolith/shell" ]; then
    # (type -P: the program. `command -v` finds the function git above, so a PC without git was
    # taken for one that has it)
    if ! type -P git &>/dev/null; then
        case "$PM_NAME" in
            pacman) sudo pacman -Syu --noconfirm --needed git ;;
            portage) sudo emerge --ask=n --noreplace dev-vcs/git ;;
            dnf) sudo dnf install -y git-core ;;
            zypper) sudo env ZYPP_LOCK_TIMEOUT=300 zypper --non-interactive install git-core ;;
            apt)
                command -v sudo >/dev/null || die "Monolith installs its packages with sudo, which isn't here. As root (su -): apt install sudo, then /usr/sbin/usermod -aG sudo $(id -un). Log out and in again, and run this again."
                sudo apt-get -o DPkg::Lock::Timeout=300 update; sudo env DEBIAN_FRONTEND=noninteractive apt-get -y -o DPkg::Lock::Timeout=300 --no-install-recommends --no-remove install git ;;
            xbps) sudo xbps-install -Sy git ;;
            # (sudo where it's set up, else doas)
            apk) { command -v sudo >/dev/null && sudo apk add git; } || doas apk add git ;;
            fbsd) { command -v sudo >/dev/null && sudo pkg install -y git; } || doas pkg install -y git ;;
            pkg) { command -v sudo >/dev/null && sudo pkg_add git; } || doas pkg_add git ;;
        esac
        type -P git &>/dev/null || die "Monolith needs git to download itself, and it couldn't be installed. Install git, then run this again."
    fi
    if [ "$OFFLINE" = true ]; then
        use_old_copy || die "There's no copy from last time to install (or it wasn't wanted). Nothing was changed."
    else
        if [ -d "$CACHE_REPO" ]; then echo "Updating $REPO_SLUG ($MONOLITH_BRANCH)..."; else echo "Downloading $REPO_SLUG ($MONOLITH_BRANCH)..."; fi
        get_monolith || { get_why
            use_old_copy || die "Nothing was changed. Try again later; \`monolith install --offline\` installs the copy from last time, when there is one."; }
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
source "$MODULES_DIR/chisel.sh"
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

# (what it needs before its menus: said first, ui.sh)
early_ask || { echo "Nothing was changed."; exit 0; }
bootstrap_installer_deps
early_settle
# (python3 may only be here now: your login screen's look read with it)
[ "$SDDM_LOOK_KNOWN" = true ] || sddm_look_load
current_login_manager
setup_kept
DESKTOP="$(guess_desktop)"
# Hyprland's keys: what Monolith set up last time, else your own
HYPR_KEYS="$(hypr_keys_saved)"; HYPR_KEYS="${HYPR_KEYS:-mine}"
# (DriftWM: Monolith's keys, or its own with Monolith's shell keys added; as last time)
DRIFT_KEYS="$(cat "${XDG_CONFIG_HOME:-$HOME/.config}/driftwm/monolith/keys" 2>/dev/null)"; case "$DRIFT_KEYS" in own) ;; *) DRIFT_KEYS=monolith ;; esac
# (Umbriel: the same choice)
UMB_KEYS="$(cat "${XDG_CONFIG_HOME:-$HOME/.config}/umbriel/monolith/keys" 2>/dev/null)"; case "$UMB_KEYS" in own) ;; *) UMB_KEYS=monolith ;; esac
# (sway: the same choice; Monolith's keys unless you kept yours last time)
SWAY_KEYS="$(cat "${XDG_CONFIG_HOME:-$HOME/.config}/sway/monolith/keys" 2>/dev/null)"; case "$SWAY_KEYS" in own) ;; *) SWAY_KEYS=monolith ;; esac


# HDMI scaling (the compositor's display code patched): what was chosen before, on or off; never
# chosen: on when it's patched already. Off where this distro has no rebuild for it (hdmi.sh)
OPT_HDMI="$(patched_choice "$HDMI_STATE_FILE" hdmi_patched)"
# niri's extras (minimise buttons, windows across screens while dragged): niri patched, modules/niripatches.sh
OPT_NIRI_EXTRAS="$(patched_choice "$NIRI_EXTRAS_STATE_FILE" niri_extras_patched)"

# Vessel, the launcher for games and apps outside Steam (modules/vessel.sh): an extra, off unless
# Monolith's is here already (then it's brought up to date along with Monolith)
OPT_VESSEL=false
vessel_present && OPT_VESSEL=true
# Chisel, the autoclicker (modules/chisel.sh): an app of its own since 8.2.8. Brought up to date
# when Monolith's is here; and installed once where the one that was a part of the shell was used
OPT_CHISEL=false
chisel_present && OPT_CHISEL=true
CHISEL_MOVES=false
if [ "$OPT_CHISEL" = false ] && chisel_installable && chisel_was_used; then OPT_CHISEL=true; CHISEL_MOVES=true; fi

# other shells on this PC (Noctalia, Caelestia, Waybar …): the ones only the desktop Monolith is
# set up on starts are replaced unless told not to. One on another desktop (Serpantinum on Hyprland
# while Monolith goes on niri or mango) is left as it is (other_shells_refresh, ui.sh)
other_shells_refresh

if [ "$UPDATE_ONLY" = true ]; then
    update_plan on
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
    # (what was set to Off or picked there, kept from here on: leaving the menus keeps nothing)
    picks_save
fi

# --- install ------------------------------------------------------------------------------------
# the steps it will take, in order (the install panel's list; the plain bars' count)
STEP_PLAN=("Packages")
STEP_PLAN+=("Monolith shell" "Apps")
case "$DESKTOP" in bedrock) STEP_PLAN+=("Bedrock") ;; hyprland) STEP_PLAN+=("Hyprland") ;; mango) STEP_PLAN+=("mango") ;; driftwm) STEP_PLAN+=("DriftWM") ;; umbriel) STEP_PLAN+=("Umbriel") ;; sway) STEP_PLAN+=("sway") ;; *) STEP_PLAN+=("niri") ;; esac
# (the other desktops Monolith is set up on, each a step of its own further down)
set_up_there_too() {
    [ "$DESKTOP" != "$1" ] || return 1
    case "$1" in
        # (Bedrock and Monolith's shell are one version: an update for another desktop left the old one)
        bedrock) [ -x "$BEDROCK_BIN" ] && bedrock_installable ;;
        # (only its keys, and only in an update: its config is made when it's the desktop picked)
        niri) [ "$UPDATE_ONLY" = true ] && command -v niri >/dev/null 2>&1 && grep -qs 'monolith' "$NIRI_DIR/config/keybinds.kdl" ;;
        hyprland) hypr_switched && hypr_present ;;
        mango) mango_switched ;;
        driftwm) drift_switched ;;
        umbriel) umb_switched ;;
        sway) sway_switched ;;
        *) return 1 ;;
    esac
}
for _d in "bedrock Bedrock" "niri niri" "hyprland Hyprland" "mango mango" "driftwm DriftWM" "umbriel Umbriel" "sway sway"; do
    set_up_there_too "${_d%% *}" && STEP_PLAN+=("${_d#* } (Monolith is set up there too)")
done
[ "$OPT_REPLACE_SHELLS" = true ] && STEP_PLAN+=("Other shells")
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
        if [ "$_pw" -eq 2 ] || [ "$_pw" -eq 3 ]; then wizard_stop; early_said "Nothing was changed."; exit 0; fi
        sudo_quiet || wizard_stop
    fi
    if ! sudo_quiet; then
        if declare -F pm_sudo_asks_root >/dev/null && pm_sudo_asks_root; then
            printf '\n%sMonolith needs root'"'"'s password once, to install its packages (openSUSE'"'"'s sudo asks for root'"'"'s; yours, if you'"'"'ve changed that).%s\n' "$BOLD" "$RESET"
        else
            printf '\n%sMonolith needs your password once, to install its packages.%s\n' "$BOLD" "$RESET"
        fi
    fi
    # (asked only when it's needed: `sudo -v` wants the password of anyone who's also in a group that
    # gives one, with NOPASSWD of their own too, and it asked behind the installer's pages)
    sudo_quiet || sudo -v || { wizard_stop; die "Monolith needs sudo to install its packages."; }
    ( while kill -0 "$$" 2>/dev/null; do sudo -n true 2>/dev/null; sleep 60; done ) &
    SUDO_KEEPALIVE=$!
    trap 'cleanup_terminal; pm_cleanup; kill "$SUDO_KEEPALIVE" 2>/dev/null' EXIT
fi

# from here on in the panel (progress, the steps, what it's doing), when the terminal can show it
if [ "$UPDATE_ONLY" = true ]; then progress_begin "Updating Monolith ${OLD_VERSION:-?} → $TARGET_VERSION" "$(T "Updating Monolith {} → {}" "${OLD_VERSION:-?}" "$TARGET_VERSION")"
else progress_begin "Installing Monolith $TARGET_VERSION" "$(T "Installing Monolith {}" "$TARGET_VERSION")"; fi
# (the display couldn't take the install over: closed, the plain bars instead)
[ "$PROG_WIZ" = true ] || wizard_stop

step "Packages"
install_dependencies "$PROJECT_ROOT" "$INSTALL_STATE"

step "Monolith shell"
# (its files copied next to the ones in place and checked, before anything is swapped: a full disk
# ends it here, with the Monolith you have as it was)
stage_shell "$PROJECT_ROOT" || deploy_failed
keep_before "$PROJECT_ROOT"
# the new shell first, while the one you have keeps running: nothing of the old one is removed
# until the new one is in place. Before, the old shell's files went first, and when the download
# and the build both failed (Gentoo without clang, or updating before the release's build was
# uploaded) there was no shell at all, an empty screen. An older shell already there stops it too: it
# went on with new scripts around the old program, and said the update worked
if ! install_native "$PROJECT_ROOT"; then
    keep_before_drop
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
keep_before_done
SHELL_WAS_RUNNING=false
# the shell (on older installs the Quickshell one, older still the classic one: stopped too, and the
# program started in their place at the end)
pgrep -f 'quickshell -p [^ ]*/shell/shell\.qml' >/dev/null && SHELL_WAS_RUNNING=true
pgrep -f 'quickshell -p [^ ]*/quickshell/Shell\.qml' >/dev/null && SHELL_WAS_RUNNING=true
# the native shell (beta) too: its keeper first, so its going isn't taken for a crash; started
# again at the end, the new build
if native_running; then
    shell_env_keep
    SHELL_WAS_RUNNING=true
    pkill -u "$(id -u)" -f '^(/bin/)?sh [^ ]*/monolith native-run$' 2>/dev/null || true
    pkill -u "$(id -u)" -x monolith-bar 2>/dev/null || true
fi
pkill -f 'quickshell -p [^ ]*/shell/shell\.qml' 2>/dev/null || true
command -v monolithd >/dev/null 2>&1 && monolithd stop >/dev/null 2>&1 || true
deploy_shell "$PROJECT_ROOT" || deploy_failed
# (a reinstall starts the settings afresh: before anything picked now is put in them. It was done
# at the end, and the terminal just picked went with them)
[ "$IS_REINSTALL" = true ] && settings_reset
step "Apps"
install_apps "$PROJECT_ROOT"
# (Vessel, when it's switched on: downloaded, else built; off, one that's here is left as it is)
if [ "$OPT_VESSEL" = true ]; then vessel_install "$PROJECT_ROOT" "$TARGET_VERSION" || true; fi
# (Chisel the same; where it takes the place of the shell's own: what was set there goes with it)
if [ "$OPT_CHISEL" = true ]; then
    if chisel_install "$PROJECT_ROOT" "$TARGET_VERSION"; then [ "$CHISEL_MOVES" = true ] && chisel_carry; fi
fi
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
    # (half of it there, from a build whose install stopped, isn't there: it can't be logged in to)
    { compositor_present && ! wm_src_partial "$1"; } || FAILED_PKGS+=("$1")
}

# (the desktops whose setup didn't work: the finish page says so, wizard.sh)
SETUP_FAILED=()
if [ "$DESKTOP" = bedrock ]; then
    # Bedrock, Monolith's own compositor: installed (downloaded, else built), on the login screen,
    # Monolith's keys made for it. It starts Monolith by itself; other desktops are left as they are
    step "Bedrock"
    bedrock_install "$PROJECT_ROOT" "$TARGET_VERSION" || FAILED_PKGS+=("Bedrock")
elif [ "$DESKTOP" = hyprland ]; then
    # Monolith as Hyprland's shell (backs up ~/.config/hypr; `monolith hyprland off` undoes it)
    step "Hyprland"
    hypr_safe_switch || SETUP_FAILED+=(hyprland)
elif [ "$DESKTOP" = mango ]; then
    # Monolith as mango's shell (backs up ~/.config/mango; `monolith mango off` undoes it)
    step "mango"
    # (Arch: an AUR package that didn't build; built from its source instead)
    compositor_present || { [ "$PM_NAME" = pacman ] && wm_build_src mango; } || true
    wm_settle mangowm
    mango_switch || SETUP_FAILED+=(mango)
    declare -f pm_fix_keys >/dev/null && pm_fix_keys
elif [ "$DESKTOP" = driftwm ]; then
    # Monolith as DriftWM's shell (backs up ~/.config/driftwm; `monolith driftwm off` undoes it)
    step "DriftWM"
    # (Arch: an AUR package that didn't build; built from its source instead. Anywhere: one whose
    # install stopped halfway before, put in again)
    if wm_src_partial driftwm || { ! compositor_present && [ "$PM_NAME" = pacman ]; }; then wm_build_src driftwm || true; fi
    wm_settle driftwm
    drift_switch "$DRIFT_KEYS" || SETUP_FAILED+=(driftwm)
elif [ "$DESKTOP" = umbriel ]; then
    # Monolith as Umbriel's shell (backs up ~/.config/umbriel; `monolith umbriel off` undoes it)
    step "Umbriel"
    # (Arch: an AUR package that didn't build; built from its source instead)
    compositor_present || { [ "$PM_NAME" = pacman ] && wm_build_src umbriel; } || true
    wm_settle umbriel
    umb_switch "$UMB_KEYS" || SETUP_FAILED+=(umbriel)
elif [ "$DESKTOP" = sway ]; then
    # Monolith as sway's shell (backs up ~/.config/sway; `monolith sway off` undoes it)
    step "sway"
    compositor_present || wm_settle "$(sway_pkg)"
    sway_switch "$SWAY_KEYS" || SETUP_FAILED+=(sway)
else
step "niri"
setup_niri_config "$PROJECT_ROOT" "$NIRI_MODE"; _niri=$?
[ $_niri -eq 0 ] || SETUP_FAILED+=(niri)
# (1: your own config stayed, as it was: nothing more is done to it)
if [ $_niri -ne 1 ]; then
# screenshot binds -> Monolith's screenshot tool, and let its keys (e.g. Meta+C copy) through niri
upgrade_screenshot_binds "$NIRI_DIR/config/keybinds.kdl" >/dev/null
upgrade_rofi_binds "$NIRI_DIR/config/keybinds.kdl"
upgrade_local_bin_commands
# keeping your own niri config: your keys stay, another shell's become Monolith's
if [ "$NIRI_MODE" = keep ]; then merge_niri_keys "$PROJECT_ROOT" "$([ "$UPDATE_ONLY" = true ] && echo update)" || SETUP_FAILED+=(niri); fi
declare -f pm_fix_keys >/dev/null && pm_fix_keys
fi
fi
# the other desktops Monolith is set up on: their files written again too, with the keys picked for
# each last time, so an update brings their fixes. Only the desktop picked here was, before: an
# update from Umbriel left Hyprland's keys as an old version wrote them, with the first key of
# each action alone (Super+Z, not Super+Space; #37, #48)
if set_up_there_too bedrock; then step "Bedrock (Monolith is set up there too)"; bedrock_install "$PROJECT_ROOT" "$TARGET_VERSION" || FAILED_PKGS+=("Bedrock"); fi
if set_up_there_too niri; then
    step "niri (Monolith is set up there too)"
    upgrade_screenshot_binds "$NIRI_DIR/config/keybinds.kdl" >/dev/null
    upgrade_rofi_binds "$NIRI_DIR/config/keybinds.kdl"
    upgrade_local_bin_commands
    merge_niri_keys "$PROJECT_ROOT" update || SETUP_FAILED+=(niri)
fi
if set_up_there_too hyprland; then step "Hyprland (Monolith is set up there too)"; hypr_safe_switch || SETUP_FAILED+=(hyprland); fi
if set_up_there_too mango; then step "mango (Monolith is set up there too)"; mango_switch || SETUP_FAILED+=(mango); fi
if set_up_there_too driftwm; then step "DriftWM (Monolith is set up there too)"; drift_switch "$DRIFT_KEYS" || SETUP_FAILED+=(driftwm); fi
if set_up_there_too umbriel; then step "Umbriel (Monolith is set up there too)"; umb_switch "$UMB_KEYS" || SETUP_FAILED+=(umbriel); fi
if set_up_there_too sway; then step "sway (Monolith is set up there too)"; sway_switch "$SWAY_KEYS" || SETUP_FAILED+=(sway); fi
# (the desktop chosen, so the next update starts from it; one that couldn't be installed isn't: the
# one from before stays, and it's noted to be tried again (guess_desktop))
mkdir -p "$(dirname "$DESKTOP_SAVED_FILE")"
if compositor_present; then echo "$DESKTOP" > "$DESKTOP_SAVED_FILE"; rm -f "$DESKTOP_SAVED_FILE.failed"
else echo "$DESKTOP" > "$DESKTOP_SAVED_FILE.failed"; fi
# another shell, replaced: only now that Monolith is in its place and starts on this desktop. It went
# first before, and an install that failed after it left no shell at all
if [ "$OPT_REPLACE_SHELLS" = true ]; then
    step "Other shells"
    mapfile -t _here < <(printf '%s\n' "$OTHER_SHELLS_HERE_LIST" | sed '/^$/d')
    if [ ${#_here[@]} -eq 0 ]; then :
    elif [ -x "$NATIVE_BIN" ] && compositor_present && monolith_starts_on "$DESKTOP"; then remove_other_shells "${_here[@]}" || true
    else install_warn "$(T "{} stays as it was: Monolith isn't set up on {}" "$OTHER_SHELLS_FOUND" "$(compositor_name)")"; fi
fi
# HDMI scaling (aquamarine on Hyprland, niri on niri, patched): chosen in the menu, or patched
# again after an upgrade replaced it
# (on niri it's one of niri's patches: all of them in one build, with the extras, below)
if [ "$OPT_HDMI" = true ] && [ "$(hdmi_target)" = aquamarine ]; then
    hdmi_patched || step "HDMI scaling"
    install_hdmi_scaling "$PROJECT_ROOT"
elif [ "$OPT_HDMI" != true ]; then
    patched_choice_off "$HDMI_STATE_FILE" hdmi_patched "HDMI scaling" "$([ "$(hdmi_target)" = aquamarine ] && echo aquamarine || echo niri)"
fi
# niri, patched (HDMI scaling, minimise buttons, windows across screens while dragged): every one
# wanted in one build, or patched again after an upgrade replaced it
if [ "$(hdmi_target)" = niri ] && niri_patches_wanted; then
    niri_all_patched || step "niri patches"
    install_niri_patches "$PROJECT_ROOT"
fi
[ "$OPT_NIRI_EXTRAS" = true ] || patched_choice_off "$NIRI_EXTRAS_STATE_FILE" niri_extras_patched "niri extras" niri
# an older config (the classic shell's monolithd, its zoom script) moves over to this shell
# (niri's files alone: a desktop that isn't niri leaves them be)
[ "$DESKTOP" != niri ] || "$BIN_DIR/monolith" migrate

# (OpenBSD: no sddm to set up, whatever was picked)
[ "$PM_NAME" = pkg ] && OPT_SDDM=false
if [ "$OPT_SDDM" = true ]; then
    step "Login screen"
    setup_sddm "$PROJECT_ROOT" "$INSTALL_STATE" "$IS_REINSTALL"
    # ("Monolith" in its list of desktops: the one used last, and from it to any other without
    # logging out. Bedrock's own entry does that by itself)
    if [ "$DESKTOP" != bedrock ] && [ -f "$MODULES_DIR/session.sh" ]; then
        . "$MODULES_DIR/session.sh"
        session_setup || install_warn "$(T "The login screen has no Monolith entry: going to another desktop shows the login screen each time. Try: {}" "monolith session --setup")"
        mkdir -p "${XDG_STATE_HOME:-$HOME/.local/state}/monolith" && printf '%s\n' "$DESKTOP" > "${XDG_STATE_HOME:-$HOME/.local/state}/monolith/session"
    fi
# (an update: the login theme's files brought up to date, when it's Monolith's)
elif [ "$INSTALL_STATE" = current ]; then
    # (Ryoku's login screen left over Monolith's, or by a Ryoku that's gone: Monolith's again)
    [ "$PM_NAME" = pkg ] || sddm_ryoku_takeover "$PROJECT_ROOT" || true
    sddm_refresh_theme "$PROJECT_ROOT"
    sddm_mend_conf || true
    sddm_mend_pointer || true
    sddm_mend_drawn || true
fi
# (whatever the login screen is: a setting of SDDM's that names a program that's gone, left by a
# shell that was removed, ends every login at once. Turned off, with a copy kept)
if [ -d "$SDDM_ETC/sddm.conf.d" ] || [ -f "$SDDM_ETC/sddm.conf" ]; then sddm_mend_dead || true; fi

if [ "$WALLPAPERS" != none ]; then
    step "Wallpapers"
    # (random: 10 pictures and 2 live ones; more: 20 and 5; full: all of them)
    case "$WALLPAPERS" in
        full) install_wallpapers full ;;
        more) install_wallpapers 20 5 ;;
        *) install_wallpapers 10 2 ;;
    esac
    # (after them: a random pick is only for a folder with no pictures in it yet)
    logo_wallpapers
    distro_wallpapers
elif [ "$UPDATE_ONLY" = true ]; then
    # (an update: wallpapers that couldn't be downloaded before. Not when None was picked in the
    # installer: they stay noted for the next update)
    retry_wallpapers || true
fi

step "Settings"
init_settings "$PROJECT_ROOT" "$(get_wallpaper_dir)" || true
# (the dock's first apps: the ones picked)
app_dock
# (the language picked on the installer's first page: Monolith's language too)
wizard_save_language
# (the login screen's background, picked in the installer's menu)
[ "$OPT_SDDM" = true ] && sddm_save_look
# another shell (Serpantinum) on this PC: leave it and its app colours alone
share_with_other_shell
quiet_other_shells

step "Services"
setup_services
# (the desktop in it: one that's there)
if compositor_present; then write_version_state "$PROJECT_ROOT"
else DESKTOP="$(desktop_saved)" write_version_state "$PROJECT_ROOT"; fi

# switch over right away when we're inside a niri session (no reboot needed). niri only runs
# spawn-at-startup at login, so a fresh install has to start the shell itself. In any other
# session (Hyprland with Serpantinum, ...) Monolith waits until you log into niri. Another desktop
# picked from inside niri: only a shell that ran here comes back.
# start_shell DESKTOP: started, and looked for until it's there (STARTED_ON: where)
start_shell() {
    local log="$HOME/.cache/monolith/start.log" i
    mkdir -p "${log%/*}"
    # ("back": in the session it ran in, whatever terminal this is)
    if [ "$1" = back ]; then shell_back > "$log" 2>&1
    else "$BIN_DIR/monolith" start > "$log" 2>&1 < /dev/null; fi
    for i in {1..40}; do
        # (there, and still there a moment later: not one that stops at once)
        native_running && sleep 1 && native_running && { MONOLITH_STARTED=true; STARTED_ON="${1/#back/$DESKTOP}"; return 0; }
        sleep 0.25
    done
    [ -s "$log" ] && sed 's/^/  /' "$log"
    install_warn "$(T "Monolith's shell didn't start. Try again with: {}. What went wrong is in {}" "monolith start" "~/.local/state/monolith/shell.log")"
}
if [ -n "$WAYLAND_DISPLAY" ] && [ -n "$NIRI_SOCKET" ] && { [ "$SHELL_WAS_RUNNING" = true ] || { [ "$UPDATE_ONLY" != true ] && [ "$DESKTOP" = niri ]; }; }; then
    start_shell niri
# (Bedrock, Monolith's own: the shell this install stopped comes back straight away. A new
# Bedrock itself waits for the next login)
elif [ -n "${BEDROCK_SOCKET:-}" ] && [ "$SHELL_WAS_RUNNING" = true ]; then
    start_shell bedrock
# Hyprland with Monolith as its shell: the shell this install stopped comes back straight away (it
# stayed gone until the next login after every update). Not when another shell is still running
# this session (switching over happens at the next login)
elif [ -n "$HYPRLAND_INSTANCE_SIGNATURE" ] && [ "$SHELL_WAS_RUNNING" = true ] && hypr_switched; then
    start_shell hyprland
# (mango with Monolith as its shell: the same)
elif [ -n "${MANGO_INSTANCE_SIGNATURE:-}" ] && [ "$SHELL_WAS_RUNNING" = true ] && mango_switched; then
    start_shell mango
# (DriftWM with Monolith as its shell: the same)
elif [ "${XDG_CURRENT_DESKTOP:-}" = driftwm ] && [ "$SHELL_WAS_RUNNING" = true ] && drift_switched; then
    start_shell driftwm
# (Umbriel with Monolith as its shell: the same)
elif [ -n "${UMBRIEL_SOCKET:-}" ] && [ "$SHELL_WAS_RUNNING" = true ] && umb_switched; then
    start_shell umbriel
# (sway with Monolith as its shell: the same)
elif [ -n "${SWAYSOCK:-}" ] && [ "$SHELL_WAS_RUNNING" = true ] && sway_switched; then
    start_shell sway
# (an update over ssh, in a text console, in a tmux from an earlier login: this terminal knows of no
# desktop, and the one that lost its shell stayed without, with "the new version is active" said here)
elif [ "$SHELL_WAS_RUNNING" = true ] && [ "$UPDATE_ONLY" = true ]; then
    start_shell back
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
