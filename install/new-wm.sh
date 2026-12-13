#!/usr/bin/env bash
# monolith new wm: Monolith on the other desktops (window managers) of this PC that it isn't set
# up on yet. The same shell, the same settings and theme (one shell, one settings file), set up on
# each picked desktop the way the installer would: its config backed up first, Monolith started
# at login there, its keys. A shell another desktop has (Waybar, Noctalia, …) is asked about:
# removed (uninstalled, its files backed up) or kept.
#
# Desktops that aren't installed yet are offered too: installed first (their package, or built from
# their source where the installer would build them), then set up. Your desktop settings (screens,
# keyboard, mouse, touchpad, cursor, gaps, borders) come along from the desktop you're on: saved by
# the shell now, written on each new desktop the first time Monolith runs there (bar/src/carry.rs).
#
#   new-wm.sh            the menu (the installer's full-screen display; plain questions without it)
#   new-wm.sh --list     what it would offer, one desktop a line: name, state, the other shells on it

INSTALL_DIR="$(dirname "$(realpath "${BASH_SOURCE[0]}")")"
MODULES_DIR="$INSTALL_DIR/modules"
die() { printf '\e[31m[ ERROR ]\e[0m %s\n' "$1" >&2; exit 1; }
[ "$EUID" -eq 0 ] && die "Run it as your normal user, not root (it asks for sudo when it needs it)."
[ -e /etc/NIXOS ] && die "This is NixOS: Monolith's desktops are set in your configuration there (programs.monolith)."
[ -f "$MODULES_DIR/replace.sh" ] || die "Monolith's installer files aren't here; run: monolith install"

# (the repository's files, for niri's config: this checkout's, else the installer's download)
PROJECT_ROOT="$(dirname "$INSTALL_DIR")"
[ -d "$PROJECT_ROOT/config/niri" ] || PROJECT_ROOT="${XDG_CACHE_HOME:-$HOME/.cache}/monolith-installer"
[ -f "$INSTALL_DIR/source.env" ] && source "$INSTALL_DIR/source.env"
REPO_SLUG="$(printf '%s' "${REPO_SLUG:-apolloKapa/monolith}" | tr -cd 'a-zA-Z0-9_./-')"
MONOLITH_BRANCH="$(printf '%s' "${MONOLITH_BRANCH:-main}" | tr -cd 'a-zA-Z0-9_./-')"

source "$MODULES_DIR/pm.sh"
source "$MODULES_DIR/deps.sh"
source "$MODULES_DIR/ui.sh"
source "$MODULES_DIR/migrate.sh"
source "$MODULES_DIR/replace.sh"
source "$MODULES_DIR/niri.sh"
source "$MODULES_DIR/hyprland.sh"
source "$MODULES_DIR/mango.sh"
source "$MODULES_DIR/drift.sh"
source "$MODULES_DIR/umbriel.sh"
source "$MODULES_DIR/sway.sh"
source "$MODULES_DIR/wmsrc.sh"
# (Bedrock's files go where the installer puts them: bedrock.sh works its paths out from this as
# it's read, and without it they were /bedrock and /start-bedrock, so installing it always failed)
BIN_DIR="${BIN_DIR:-$HOME/.local/bin}"
source "$MODULES_DIR/bedrock.sh"
source "$MODULES_DIR/wizard.sh"
NIRI_DIR="${NIRI_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/niri}"

ALL_WMS=(niri hyprland sway mango driftwm umbriel bedrock)
wm_name() { case "$1" in hyprland) echo Hyprland ;; driftwm) echo DriftWM ;; umbriel) echo Umbriel ;; bedrock) echo Bedrock ;; *) echo "$1" ;; esac; }
wm_here() { [ "$1" = bedrock ] && { command -v bedrock >/dev/null 2>&1; return; }; desktop_here "$1"; }
# (set up already: Monolith's folder in its config, or its start line in niri's; Bedrock is Monolith's own)
wm_done() {
    case "$1" in
        niri) grep -rqs -e "monolithd" -e '/monolith" "start"' -e 'monolith start' --exclude-dir='*_backup' "$NIRI_DIR" ;;
        hyprland) hypr_switched ;;
        mango) mango_switched ;;
        driftwm) drift_switched ;;
        umbriel) umb_switched ;;
        sway) sway_switched ;;
        bedrock) return 0 ;;
    esac
}
wm_blurb() {
    case "$1" in
        niri) echo "A scrolling desktop: windows side by side on an endless strip." ;;
        hyprland) echo "A tiling desktop with rich animations." ;;
        sway) echo "A tiling desktop, i3's way, steady and light." ;;
        mango) echo "A light, fast tiling desktop." ;;
        driftwm) echo "An endless canvas you pan and zoom around." ;;
        umbriel) echo "Scrolling, tiling and floating layouts in one." ;;
        bedrock) echo "Monolith's own: it starts Monolith by itself." ;;
    esac
}

# (not installed: whether this system can have it, by its package or a build from its source)
wm_installable() {
    case "$1" in
        bedrock) bedrock_installable ;;
        driftwm) drift_installable ;;
        umbriel) umb_installable ;;
        *) ! desktop_missing "$1" ;;
    esac
}
wm_get_tag() { if desktop_built "$1"; then echo "Built here"; else echo "Will be installed"; fi; }

# what's offered: the desktops here, which are set up, which are picked (all the new ones), and
# for each the other shells on it and whether they go (kept unless you say). Then the ones this
# PC doesn't have yet, that it can (picked only when you pick them: installing takes a while)
declare -A PICK=() GO=() SHELLS=()
NEW=(); GET=(); NOPE=()
for d in "${ALL_WMS[@]}"; do
    if ! wm_here "$d"; then
        if wm_installable "$d"; then GET+=("$d"); PICK[$d]=0; GO[$d]=0; else NOPE+=("$d"); fi
        continue
    fi
    wm_done "$d" && continue
    NEW+=("$d"); PICK[$d]=1; GO[$d]=0
    SHELLS[$d]="$(DESKTOP=$d shells_on_desktop "$d" | paste -sd ',' - | sed 's/,/, /g')"
done
# (your settings along: the shell saves them, so it has to be running, on this desktop)
MONO="$(command -v monolith 2>/dev/null || echo "$HOME/.local/bin/monolith")"
CARRY=0; pgrep -u "$(id -u)" -x monolith-bar >/dev/null 2>&1 && [ -n "${WAYLAND_DISPLAY:-}" ] && CARRY=1
CAN_CARRY=$CARRY
here_name() {
    if [ -n "${BEDROCK_SOCKET:-}" ]; then echo Bedrock
    elif [ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]; then echo Hyprland
    elif [ -n "${NIRI_SOCKET:-}" ]; then echo niri
    elif [ -n "${SWAYSOCK:-}" ]; then echo sway
    else case "${XDG_CURRENT_DESKTOP:-}" in *[Mm]ango*) echo mango ;; *[Dd]rift*) echo DriftWM ;; *[Uu]mbriel*) echo Umbriel ;; *) echo "this desktop" ;; esac; fi
}
# (the installer's key choices, as last time)
HYPR_KEYS="$(hypr_keys_saved)"; HYPR_KEYS="${HYPR_KEYS:-mine}"
DRIFT_KEYS="$(cat "${XDG_CONFIG_HOME:-$HOME/.config}/driftwm/monolith/keys" 2>/dev/null)"; case "$DRIFT_KEYS" in own) ;; *) DRIFT_KEYS=monolith ;; esac
UMB_KEYS="$(cat "${XDG_CONFIG_HOME:-$HOME/.config}/umbriel/monolith/keys" 2>/dev/null)"; case "$UMB_KEYS" in own) ;; *) UMB_KEYS=monolith ;; esac
SWAY_KEYS="$(cat "${XDG_CONFIG_HOME:-$HOME/.config}/sway/monolith/keys" 2>/dev/null)"; case "$SWAY_KEYS" in own) ;; *) SWAY_KEYS=monolith ;; esac

if [ "${1:-}" = --list ]; then
    for d in "${ALL_WMS[@]}"; do
        wm_here "$d" || continue
        if wm_done "$d"; then echo "$d	set up"; else echo "$d	new	${SHELLS[$d]}"; fi
    done
    for d in "${GET[@]}"; do echo "$d	not installed	$(wm_get_tag "$d")"; done
    exit 0
fi

if [ ${#NEW[@]} -eq 0 ] && [ ${#GET[@]} -eq 0 ]; then
    echo "Monolith is set up on every desktop this PC has already:"
    for d in "${ALL_WMS[@]}"; do wm_here "$d" && echo "  $(wm_name "$d")"; done
    echo "(a desktop installed later: run monolith new wm again)"
    exit 0
fi

keys_row() {
    case "$1" in
        hyprland) row item k_hyprland "Hyprland keybinds" "$([ "$HYPR_KEYS" = monolith ] && echo "Monolith's" || echo "Keep mine")" word \
            "$([ "$HYPR_KEYS" = monolith ] && echo "Monolith's keys, the same as on niri. Your other Hyprland keys are turned off." || echo "Your own Hyprland keybinds stay as they are.")" ;;
        sway) row item k_sway "sway keybinds" "$([ "$SWAY_KEYS" = monolith ] && echo "Monolith's" || echo "Keep mine")" word \
            "$([ "$SWAY_KEYS" = monolith ] && echo "Monolith's keys, the same as on niri. Your other sway keys stay." || echo "Your sway keys stay; Monolith adds its shell's keys where they're free.")" ;;
        driftwm) row item k_driftwm "DriftWM keybinds" "$([ "$DRIFT_KEYS" = monolith ] && echo "Monolith's" || echo "DriftWM's")" word \
            "$([ "$DRIFT_KEYS" = monolith ] && echo "Monolith's keys, the same as on niri; DriftWM's own stay where Monolith has none." || echo "DriftWM's own keys; Monolith adds its shell's keys where they're free.")" ;;
        umbriel) row item k_umbriel "Umbriel keybinds" "$([ "$UMB_KEYS" = monolith ] && echo "Monolith's" || echo "Umbriel's")" word \
            "$([ "$UMB_KEYS" = monolith ] && echo "Monolith's keys, the same as on niri; Umbriel's own stay where Monolith has none." || echo "Umbriel's own keys; Monolith adds its shell's keys where they're free.")" ;;
    esac
}

# the menu: 0 go, 1 no display (plain questions instead), 3 left
menu() {
    wizard_start "wms:Desktops"$'\x1d'"done:Done" 0 || return 1
    local d any
    while true; do
        rows_reset
        [ ${#NEW[@]} -gt 0 ] && row head "" "Desktops on this PC without Monolith"
        for d in "${NEW[@]}"; do
            row card "$d" "$(wm_name "$d")" "${PICK[$d]}" "$([ "${PICK[$d]}" = 1 ] && echo "Will be set up" || echo "Left as it is")" "$(wm_blurb "$d")" "$([ "${PICK[$d]}" = 1 ] || echo warn)"
        done
        if [ ${#GET[@]} -gt 0 ]; then
            row head "" "Not installed yet"
            for d in "${GET[@]}"; do
                row card "$d" "$(wm_name "$d")" "${PICK[$d]}" "$([ "${PICK[$d]}" = 1 ] && wm_get_tag "$d" || echo "Not installed")" "$(wm_blurb "$d")" "$([ "${PICK[$d]}" = 1 ] && echo warn)"
            done
        fi
        any=false
        for d in "${NEW[@]}" "${GET[@]}"; do
            [ "${PICK[$d]}" = 1 ] || continue
            any=true
            keys_row "$d"
            if [ -n "${SHELLS[$d]}" ]; then
                row item "s_$d" "$(T "{}'s shell ({})" "$(wm_name "$d")" "${SHELLS[$d]}")" "$([ "${GO[$d]}" = 1 ] && echo Remove || echo Keep)" word \
                    "$([ "${GO[$d]}" = 1 ] && echo "Uninstalled from this PC, its files backed up; Monolith takes its place." || echo "It stays installed; Monolith takes its place on this desktop.")"
            fi
        done
        if [ "$CAN_CARRY" = 1 ]; then
            row item carry "$(T "Bring my settings from {}" "$(here_name)")" "$([ "$CARRY" = 1 ] && echo Yes || echo No)" word \
                "$([ "$CARRY" = 1 ] && echo "Your screens, keyboard, mouse, touchpad, cursor, gaps and borders, set up there the first time you log in." || echo "Each desktop starts with its own settings.")"
        fi
        local done_list=""
        for d in "${ALL_WMS[@]}"; do wm_here "$d" && wm_done "$d" && done_list+="${done_list:+, }$(wm_name "$d")"; done
        [ -n "$done_list" ] && row text "" "$(T "Set up already: {}" "$done_list")"
        row text "" "The same shell, settings and theme as now. Each desktop's config is backed up before anything is changed."
        row btn go "Set up" "" primary "Set Monolith up on the desktops picked."
        row btn quit "Leave" "" plain "Change nothing."
        [ ${#NOPE[@]} -gt 0 ] && row text "" "$(T "Not available on this system: {}" "$(for d in "${NOPE[@]}"; do printf '%s, ' "$(wm_name "$d")"; done | sed 's/, $//')")"
        form wms wms "New desktops" "Enter picks a desktop, or changes the row you're on." || return 1
        case "$UI_PICK" in
            quit | back) return 3 ;;
            pick) case "$UI_ARG" in
                    go) [ "$any" = true ] && return 0 ;;
                    carry) CARRY=$([ "$CARRY" = 1 ] && echo 0 || echo 1) ;;
                    quit) return 3 ;;
                    k_hyprland) HYPR_KEYS=$([ "$HYPR_KEYS" = monolith ] && echo mine || echo monolith) ;;
                    k_sway) SWAY_KEYS=$([ "$SWAY_KEYS" = monolith ] && echo own || echo monolith) ;;
                    k_driftwm) DRIFT_KEYS=$([ "$DRIFT_KEYS" = monolith ] && echo own || echo monolith) ;;
                    k_umbriel) UMB_KEYS=$([ "$UMB_KEYS" = monolith ] && echo own || echo monolith) ;;
                    s_*) d=${UI_ARG#s_}; GO[$d]=$([ "${GO[$d]}" = 1 ] && echo 0 || echo 1) ;;
                    *) [ -n "${PICK[$UI_ARG]+x}" ] && PICK[$UI_ARG]=$([ "${PICK[$UI_ARG]}" = 1 ] && echo 0 || echo 1) ;;
                esac ;;
        esac
    done
}

# the same, as plain questions
ask_plain() {
    local d a
    echo "Desktops on this PC without Monolith:"
    for d in "${NEW[@]}"; do
        read -r -p "  Set Monolith up on $(wm_name "$d")? [Y/n] " a < /dev/tty
        case "$a" in [nN]*) PICK[$d]=0 ;; esac
        if [ "${PICK[$d]}" = 1 ] && [ -n "${SHELLS[$d]}" ]; then
            read -r -p "    Remove its shell (${SHELLS[$d]}): uninstalled, files backed up? [y/N] " a < /dev/tty
            case "$a" in [yY]*) GO[$d]=1 ;; esac
        fi
    done
    for d in "${GET[@]}"; do
        read -r -p "  Install $(wm_name "$d") and set Monolith up on it? [y/N] " a < /dev/tty
        case "$a" in [yY]*) PICK[$d]=1 ;; esac
    done
    if [ "$CAN_CARRY" = 1 ]; then
        read -r -p "  Bring your settings from $(here_name) (screens, keyboard, mouse, look)? [Y/n] " a < /dev/tty
        case "$a" in [nN]*) CARRY=0 ;; esac
    fi
}

menu; rc=$?
wizard_stop
case $rc in
    3) echo "Nothing was changed."; exit 0 ;;
    1) tui_ok || [ -t 0 ] || die "No terminal to ask in: run monolith new wm in a terminal."
       ask_plain ;;
esac

PICKED=(); for d in "${NEW[@]}" "${GET[@]}"; do [ "${PICK[$d]}" = 1 ] && PICKED+=("$d"); done
[ ${#PICKED[@]} -gt 0 ] || { echo "Nothing was changed."; exit 0; }

# the shells to remove (each once, whichever desktops asked), then the desktops
GONE=()
for d in "${PICKED[@]}"; do
    [ "${GO[$d]}" = 1 ] || continue
    while read -r s; do [ -n "$s" ] && ! printf '%s\n' "${GONE[@]}" | grep -qxF -- "$s" && GONE+=("$s"); done < <(shells_on_desktop "$d")
done
if [ ${#GONE[@]} -gt 0 ]; then
    printf '\n%sOther shells%s\n' "$BOLD" "$RESET"
    # (the password only when one has packages to uninstall: folders alone are moved, as yours)
    pk=""
    for row in "${SHELL_TABLE[@]}"; do
        IFS='|' read -r n p _ <<<"$row"
        printf '%s\n' "${GONE[@]}" | grep -qxF -- "$n" && pk+="$(_shell_pkgs "$p")"
    done
    if [ -n "$pk" ] && [ "$(id -u)" -ne 0 ] && command -v sudo >/dev/null && ! sudo -n true 2>/dev/null; then
        echo "Removing ${GONE[*]} needs your password (its packages are uninstalled):"
        sudo -v || { echo "No password: the shells stay; the desktops are still set up."; GONE=(); }
    fi
    [ ${#GONE[@]} -gt 0 ] && remove_other_shells "${GONE[@]}"
fi

# (the repository's files, for niri's config and Bedrock's start script: downloaded as the
# installer does when this install doesn't carry them)
need_repo() {
    [ -d "$PROJECT_ROOT/config/niri" ] && [ -d "$PROJECT_ROOT/monolith/native/bedrock/session" ] && return 0
    command -v git >/dev/null || return 1
    PROJECT_ROOT="${XDG_CACHE_HOME:-$HOME/.cache}/monolith-installer"
    echo "  Downloading Monolith's files ($REPO_SLUG)…"
    rm -rf "$PROJECT_ROOT"
    GIT_TERMINAL_PROMPT=0 git clone -q --depth 1 -b "$MONOLITH_BRANCH" "https://github.com/$REPO_SLUG.git" "$PROJECT_ROOT" 2>/dev/null
}

# a desktop this PC doesn't have: its packages (as the installer installs them), or built from its
# source where the installer would build it; Bedrock downloaded, else built
install_desktop() {
    local DESKTOP="$1" list missing p
    read -ra list <<<"$(compositor_packages)"
    mapfile -t missing < <(pm_missing_pkgs "${list[@]}" | sed '/^$/d')
    if [ ${#missing[@]} -gt 0 ]; then
        echo "  Installing: ${missing[*]}"
        [[ " ${missing[*]} " == *" swayfx "* ]] && sway_make_room
        if declare -f pm_install_batch >/dev/null; then
            pm_install_batch "${missing[@]}"
            missing=("${PM_BATCH_LEFT[@]}")
        fi
        for p in "${missing[@]}"; do
            pm_install_pkg "$p" 2 && continue
            # (SwayFX couldn't be: plain sway, so there's a desktop to log in to)
            [ "$p" = swayfx ] && ! command -v sway >/dev/null 2>&1 && pm_install_pkg sway 2 && continue
            echo -e "  ${C_YELLOW}$p couldn't be installed${RESET}"
        done
    fi
    # (Bedrock: its system packages above (seatd, libinput, Xwayland, the wlr portal), as the
    # installer has them, then Bedrock itself, downloaded or built. It went straight to that before,
    # and was set up without them)
    if [ "$1" = bedrock ]; then
        need_repo || { echo -e "  ${C_RED}Bedrock:${RESET} Monolith's files couldn't be downloaded"; return 1; }
        bedrock_install "$PROJECT_ROOT" "$(cat "$(dirname "$INSTALL_DIR")/version.txt" 2>/dev/null)"
        return
    fi
    # (Arch: an AUR package that didn't build; built from its source instead, as the installer does)
    compositor_present || { [ "$PM_NAME" = pacman ] && case "$1" in mango | driftwm | umbriel) wm_build_src "$1" ;; *) false ;; esac; } || true
    compositor_present
}

FAILED=()
TO_GET=(); for d in "${PICKED[@]}"; do wm_here "$d" || TO_GET+=("$d"); done
if [ ${#TO_GET[@]} -gt 0 ]; then
    printf '\n%sInstalling%s %s\n' "$BOLD" "$RESET" "$(for d in "${TO_GET[@]}"; do printf '%s, ' "$(wm_name "$d")"; done | sed 's/, $//')"
    # (the password once, for the packages: Bedrock needs it only for system packages it's missing)
    need_pw=false; br_pkgs=false
    for d in "${TO_GET[@]}"; do
        if [ "$d" != bedrock ]; then need_pw=true
        else read -ra _bl <<<"$(bedrock_packages)"; [ -n "$(pm_missing_pkgs "${_bl[@]}" | sed '/^$/d')" ] && { need_pw=true; br_pkgs=true; }; fi
    done
    if $need_pw && [ "$(id -u)" -ne 0 ] && command -v sudo >/dev/null && ! sudo -n true 2>/dev/null; then
        echo "Installing needs your password:"
        if sudo -v; then
            # (kept fresh while it works: a long build (an AUR package, one from its source) asked
            # again halfway, or failed with nobody there to answer)
            ( while kill -0 "$$" 2>/dev/null; do sudo -n true 2>/dev/null; sleep 60; done ) &
            SUDO_KEEPALIVE=$!
            trap 'kill "$SUDO_KEEPALIVE" 2>/dev/null' EXIT
        else
            echo "No password: nothing is installed."; for d in "${TO_GET[@]}"; do [ "$d" = bedrock ] && ! $br_pkgs && continue; FAILED+=("$(wm_name "$d")"); done
        fi
    fi
    for d in "${TO_GET[@]}"; do
        printf '%s\n' "${FAILED[@]}" | grep -qxF -- "$(wm_name "$d")" && continue
        printf '\n%s%s%s\n' "$BOLD" "$(wm_name "$d")" "$RESET"
        install_desktop "$d" || { echo -e "  ${C_RED}$(wm_name "$d") couldn't be installed${RESET} (what went wrong is above)"; FAILED+=("$(wm_name "$d")"); }
    done
fi

# your settings, saved by the shell for the desktops picked (written there at the first login)
if [ "$CARRY" = 1 ]; then
    want=(); for d in "${PICKED[@]}"; do printf '%s\n' "${FAILED[@]}" | grep -qxF -- "$(wm_name "$d")" || want+=("$d"); done
    if [ ${#want[@]} -gt 0 ]; then
        carry_file="${XDG_STATE_HOME:-$HOME/.local/state}/monolith/carry.json"
        since=$(date +%s)
        "$MONO" carry-save "${want[@]}" >/dev/null 2>&1
        saved=false
        for _ in $(seq 1 30); do
            python3 -c 'import json,sys; sys.exit(0 if json.load(open(sys.argv[1])).get("made", 0) >= int(sys.argv[2]) else 1)' "$carry_file" "$since" 2>/dev/null && { saved=true; break; }
            sleep 0.2
        done
        if [ "$saved" = true ]; then echo -e "\n${C_GREEN}Your settings from $(here_name) are saved:${RESET} they're set up on each new desktop the first time you log in there."
        else echo -e "\n${C_YELLOW}Your settings couldn't be saved${RESET} (the shell didn't answer): the new desktops start with their own."; fi
    fi
fi

for d in "${PICKED[@]}"; do
    printf '%s\n' "${FAILED[@]}" | grep -qxF -- "$(wm_name "$d")" && continue
    printf '\n%s%s%s\n' "$BOLD" "$(wm_name "$d")" "$RESET"
    case "$d" in
        bedrock) echo "  Set up: Bedrock starts Monolith by itself" ;;
        hyprland) hypr_safe_switch ;;
        mango) mango_switch ;;
        driftwm) drift_switch "$DRIFT_KEYS" ;;
        umbriel) umb_switch "$UMB_KEYS" ;;
        sway) sway_switch "$SWAY_KEYS" ;;
        niri)
            # (Monolith's niri config, from the repository: downloaded as the installer does when
            # this install doesn't carry it)
            [ -d "$PROJECT_ROOT/config/niri" ] || need_repo
            if [ -d "$PROJECT_ROOT/config/niri" ]; then
                setup_niri_config "$PROJECT_ROOT" replace && [ -f "$NIRI_DIR/config.kdl" ]
                r=$?
                upgrade_screenshot_binds "$NIRI_DIR/config/keybinds.kdl" >/dev/null 2>&1
                declare -f pm_fix_keys >/dev/null && pm_fix_keys
                # (the setup's own result: the extra key steps above don't decide it)
                [ $r -eq 0 ]
            else
                echo -e "  ${C_RED}niri:${RESET} Monolith's niri config couldn't be downloaded; nothing changed"; false
            fi ;;
    esac || FAILED+=("$(wm_name "$d")")
done
declare -f upgrade_local_bin_commands >/dev/null && upgrade_local_bin_commands >/dev/null 2>&1

echo
ok=(); for d in "${PICKED[@]}"; do printf '%s\n' "${FAILED[@]}" | grep -qxF -- "$(wm_name "$d")" || ok+=("$(wm_name "$d")"); done
[ ${#ok[@]} -gt 0 ] && echo -e "${C_GREEN}Monolith is set up on:${RESET} $(printf '%s, ' "${ok[@]}" | sed 's/, $//')"
[ ${#FAILED[@]} -gt 0 ] && echo -e "${C_RED}Not set up:${RESET} $(printf '%s, ' "${FAILED[@]}" | sed 's/, $//') (what went wrong is above)"
[ ${#ok[@]} -gt 0 ] && echo "Pick one at the login screen: Monolith starts there with your settings and theme."
[ ${#FAILED[@]} -eq 0 ]
