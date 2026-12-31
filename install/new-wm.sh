#!/usr/bin/env bash
# monolith new wm: Monolith on the other desktops (window managers) of this PC that it isn't set
# up on yet. The same shell, the same settings and theme (one shell, one settings file), set up on
# each picked desktop the way the installer would: its config backed up first, Monolith started
# at login there, its keys. A shell another desktop has (Waybar, Noctalia, …) is asked about, once
# for every desktop that has it: removed (uninstalled, its files backed up; last of all, once
# Monolith is in its place there) or kept.
#
# Desktops that aren't installed yet are offered too: installed first (their package, or built from
# their source where the installer would build them), then set up. Your desktop settings (screens,
# keyboard, mouse, touchpad, cursor, gaps, borders) come along from the desktop you're on: saved by
# the shell now, written on each new desktop the first time Monolith runs there (bar/src/carry.rs).
#
#   new-wm.sh            the menu (the installer's full-screen display; plain questions without it)
#   new-wm.sh NAME       that one alone, no menu (monolith switch, for a desktop that isn't ready)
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

# (OpenBSD: without GNU grep the searches below find nothing, and every desktop looked not set up)
if [ "$PM_NAME" = pkg ] && ! grep --version 2>/dev/null | grep -q GNU; then
    # (--list, asked every few seconds by Settings, installs nothing)
    if command -v ggrep >/dev/null || { [ "${1:-}" != --list ] && pm_prepare_repos && pm_bootstrap_install gnugrep; }; then pkg_gnubin; hash -r; fi
    grep --version 2>/dev/null | grep -q GNU || die "GNU grep is needed to look through your desktops' configs, and it couldn't be installed. Run: doas pkg_add ggrep"
fi

ALL_WMS=(niri hyprland sway mango driftwm umbriel bedrock)
wm_name() { case "$1" in hyprland) echo Hyprland ;; driftwm) echo DriftWM ;; umbriel) echo Umbriel ;; bedrock) echo Bedrock ;; *) echo "$1" ;; esac; }
wm_here() { desktop_here "$1"; }
# (set up already: its config starts Monolith; Bedrock, Monolith's own, can be logged in to)
wm_done() { monolith_starts_on "$1"; }
# what a desktop needs that isn't installed: it, and its helpers (Xwayland's, the screen-sharing
# portal), but not the ones turned off in the installer. One that's here counts, wherever it came from
wm_missing() {
    local DESKTOP="$1" p list=() want=() here=false
    mapfile -t list < <(desktop_packages)
    pkg_drop_unavailable list
    compositor_present && here=true
    for p in "${list[@]}"; do
        if [ "$here" = true ]; then
            case "$p" in niri | hyprland | mangowm | driftwm | umbriel | sway | swayfx) continue ;; esac
            # (Bedrock itself runs already: the rest is for building it)
            [ "$DESKTOP" = bedrock ] && case "$p" in xorg-xwayland | xdg-desktop-portal-wlr) ;; *) continue ;; esac
        fi
        pick_of_r "$p"; [ "$REPLY" = x ] || want+=("$p")
    done
    [ ${#want[@]} -gt 0 ] || return 0
    p="$(pm_missing_pkgs "${want[@]}")" && printf '%s\n' "$p" | sed '/^$/d'
}
listed() { paste -sd ',' - | sed 's/,/, /g'; }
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
# for each the other shells on it. Whether a shell goes is asked once for all of them (kept unless
# you say): it's one install, and gone from one desktop it's gone from every one. Then the ones set
# up already that lack something they need, and the ones this PC doesn't have yet, that it can
# (picked only when you pick them: installing takes a while)
declare -A PICK=() GO=() SHELLS=() LACK=()
NEW=(); FIX=(); GET=(); NOPE=()
for d in "${ALL_WMS[@]}"; do
    if ! wm_here "$d"; then
        if wm_installable "$d"; then GET+=("$d"); PICK[$d]=0; else NOPE+=("$d"); fi
        continue
    fi
    if wm_done "$d"; then
        # (--list is asked every few seconds by Settings → Extras, and doesn't say these)
        [ "${1:-}" = --list ] || LACK[$d]="$(wm_missing "$d" | listed)"
        [ -n "${LACK[$d]:-}" ] && { FIX+=("$d"); PICK[$d]=0; }
        continue
    fi
    NEW+=("$d"); PICK[$d]=1
    _shell_starts_load
    SHELLS[$d]="$(shells_on_desktop "$d")"
done
# the shells on the desktops picked, and for one of them those desktops, and the ones not picked
# that start it too
picked_shells() { local d; for d in "${NEW[@]}"; do [ "${PICK[$d]}" = 1 ] && printf '%s\n' "${SHELLS[$d]}"; done | awk 'NF && !s[$0]++'; }
shell_wms() { local d; for d in "${NEW[@]}"; do [ "${PICK[$d]}" = 1 ] && grep -qxF -- "$1" <<<"${SHELLS[$d]}" && wm_name "$d"; done | listed; }
shell_wms_too() { local d; for d in $(_shell_started_on "$1"); do [ "${PICK[$d]:-0}" = 1 ] || wm_name "$d"; done | listed; }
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
        if wm_done "$d"; then echo "$d	set up"; else echo "$d	new	$(listed <<<"${SHELLS[$d]}")"; fi
    done
    for d in "${GET[@]}"; do echo "$d	not installed	$(wm_get_tag "$d")"; done
    exit 0
fi

if [ ${#NEW[@]} -eq 0 ] && [ ${#FIX[@]} -eq 0 ] && [ ${#GET[@]} -eq 0 ]; then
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
    local d any s too
    while true; do
        rows_reset
        [ ${#NEW[@]} -gt 0 ] && row head "" "Desktops on this PC without Monolith"
        for d in "${NEW[@]}"; do
            row card "$d" "$(wm_name "$d")" "${PICK[$d]}" "$([ "${PICK[$d]}" = 1 ] && echo "Will be set up" || echo "Left as it is")" "$(wm_blurb "$d")" "$([ "${PICK[$d]}" = 1 ] || echo warn)"
        done
        if [ ${#FIX[@]} -gt 0 ]; then
            row head "" "Set up, with something missing"
            for d in "${FIX[@]}"; do
                row card "$d" "$(wm_name "$d")" "${PICK[$d]}" "$([ "${PICK[$d]}" = 1 ] && echo "Will be installed" || echo "Left as it is")" "$(T "Not installed, and it needs it: {}" "${LACK[$d]}")" "$([ "${PICK[$d]}" = 1 ] || echo warn)"
            done
        fi
        if [ ${#GET[@]} -gt 0 ]; then
            row head "" "Not installed yet"
            for d in "${GET[@]}"; do
                row card "$d" "$(wm_name "$d")" "${PICK[$d]}" "$([ "${PICK[$d]}" = 1 ] && wm_get_tag "$d" || echo "Not installed")" "$(wm_blurb "$d")" "$([ "${PICK[$d]}" = 1 ] && echo warn)"
            done
        fi
        any=false
        for d in "${FIX[@]}"; do [ "${PICK[$d]}" = 1 ] && any=true; done
        for d in "${NEW[@]}" "${GET[@]}"; do
            [ "${PICK[$d]}" = 1 ] || continue
            any=true
            keys_row "$d"
        done
        while read -r s; do
            [ -n "$s" ] || continue
            too="$(shell_wms_too "$s")"
            row item "s_$s" "$(T "{}'s shell ({})" "$(shell_wms "$s")" "$s")" "$([ "${GO[$s]:-0}" = 1 ] && echo Remove || echo Keep)" word \
                "$([ "${GO[$s]:-0}" = 1 ] && echo "Uninstalled from this PC, its files backed up; Monolith takes its place." || echo "It stays installed; Monolith takes its place on this desktop.")"
            [ -n "$too" ] && row text "" "$(T "Another desktop starts it too: {}. Remove takes it from there as well." "$too")"
        done < <(picked_shells)
        if [ "$CAN_CARRY" = 1 ]; then
            row item carry "$(T "Bring my settings from {}" "$(here_name)")" "$([ "$CARRY" = 1 ] && echo Yes || echo No)" word \
                "$([ "$CARRY" = 1 ] && echo "Your screens, keyboard, mouse, touchpad, cursor, gaps and borders, set up there the first time you log in. Your own shortcuts come along by themselves." || echo "Each desktop starts with its own settings.")"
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
                    s_*) s=${UI_ARG#s_}; GO[$s]=$([ "${GO[$s]:-0}" = 1 ] && echo 0 || echo 1) ;;
                    *) [ -n "${PICK[$UI_ARG]+x}" ] && PICK[$UI_ARG]=$([ "${PICK[$UI_ARG]}" = 1 ] && echo 0 || echo 1) ;;
                esac ;;
        esac
    done
}

# the same, as plain questions. What was picked in a menu that stopped halfway doesn't count: every
# answer is asked again, and what they come to is said before anything is done
ask_plain() {
    local d a s too
    yn() { read -r -p "$1 " a < /dev/tty || return 1; [ -n "$a" ] || a=$2; case "$a" in [yY]*) return 0 ;; *) return 1 ;; esac; }
    GO=()
    for d in "${NEW[@]}" "${FIX[@]}" "${GET[@]}"; do PICK[$d]=0; done
    [ ${#NEW[@]} -gt 0 ] && echo "Desktops on this PC without Monolith:"
    for d in "${NEW[@]}"; do yn "  Set Monolith up on $(wm_name "$d")? [Y/n]" y && PICK[$d]=1; done
    for d in "${FIX[@]}"; do yn "  $(wm_name "$d") is set up, but it needs ${LACK[$d]}. Install that? [y/N]" n && PICK[$d]=1; done
    for d in "${GET[@]}"; do yn "  Install $(wm_name "$d") and set Monolith up on it? [y/N]" n && PICK[$d]=1; done
    while read -r -u 9 s; do
        [ -n "$s" ] || continue
        too="$(shell_wms_too "$s")"
        yn "  Remove $s, the shell of $(shell_wms "$s")${too:+ (and of $too: gone there too)}: uninstalled, files backed up? [y/N]" n && GO[$s]=1
    done 9< <(picked_shells)
    CARRY=0
    if [ "$CAN_CARRY" = 1 ]; then
        yn "  Bring your settings from $(here_name) (screens, keyboard, mouse, look)? [Y/n]" y && CARRY=1
    fi
    printf '%s\n' "${PICK[@]}" | grep -qx 1 || return 0
    echo
    for d in "${NEW[@]}"; do [ "${PICK[$d]}" = 1 ] && echo "  $(wm_name "$d"): Monolith is set up on it"; done
    for d in "${FIX[@]}"; do [ "${PICK[$d]}" = 1 ] && echo "  $(wm_name "$d"): ${LACK[$d]} installed"; done
    for d in "${GET[@]}"; do [ "${PICK[$d]}" = 1 ] && echo "  $(wm_name "$d"): installed, and Monolith set up on it"; done
    while read -r s; do [ -n "$s" ] && echo "  $s: $([ "${GO[$s]:-0}" = 1 ] && echo removed || echo kept)"; done < <(picked_shells)
    [ "$CAN_CARRY" = 1 ] && echo "  Your settings from $(here_name): $([ "$CARRY" = 1 ] && echo "brought along" || echo "not brought along")"
    yn "Go on? [Y/n]" y || { echo "Nothing was changed."; exit 0; }
}

# (one named: that one, its keys as the installer has them, a shell of its own kept)
if [ -n "${1:-}" ]; then
    case " ${NEW[*]} ${FIX[*]} ${GET[*]} " in *" $1 "*) ;; *)
        if wm_here "$1" && wm_done "$1"; then echo "$(wm_name "$1") is set up already."; exit 0; fi
        die "$(wm_name "$1") isn't available on this system." ;;
    esac
    for d in "${NEW[@]}" "${FIX[@]}" "${GET[@]}"; do PICK[$d]=0; done
    PICK[$1]=1; rc=0
else
    menu; rc=$?
    wizard_stop
fi
case $rc in
    3) echo "Nothing was changed."; exit 0 ;;
    1) tui_ok || [ -t 0 ] || die "No terminal to ask in: run monolith new wm in a terminal."
       ask_plain ;;
esac

PICKED=(); for d in "${NEW[@]}" "${FIX[@]}" "${GET[@]}"; do [ "${PICK[$d]}" = 1 ] && PICKED+=("$d"); done
[ ${#PICKED[@]} -gt 0 ] || { echo "Nothing was changed."; exit 0; }
# (the shells to remove, with the desktops each is asked for: worked out now, as setting a desktop up
# takes its shell's start line out of its config)
GONE=(); declare -A GONE_ON=()
while read -r s; do [ -n "$s" ] && [ "${GO[$s]:-0}" = 1 ] && { GONE+=("$s"); GONE_ON[$s]="$(shell_wms "$s")"; }; done < <(picked_shells)

# (the repository's files, for niri's config and Bedrock's start script: downloaded as the
# installer does when this install doesn't carry them)
need_repo() {
    [ -d "$PROJECT_ROOT/config/niri" ] && [ -d "$PROJECT_ROOT/monolith/native/bedrock/session" ] && return 0
    command -v git >/dev/null || return 1
    PROJECT_ROOT="${XDG_CACHE_HOME:-$HOME/.cache}/monolith-installer"
    echo "  Downloading Monolith's files ($REPO_SLUG)…"
    # (an install or update going on works from that folder: left alone then. And in its place only whole)
    local at="$PROJECT_ROOT" new="$PROJECT_ROOT.wm.$$" pid=""
    read -r pid 2>/dev/null < "${XDG_CACHE_HOME:-$HOME/.cache}/monolith/installing"
    case "$pid" in '' | *[!0-9]*) ;; *) case "$(ps -ww -o command= -p "$pid" 2>/dev/null)" in *install.sh*) echo "  Monolith is being installed or updated in another window. Let that one finish first."; return 1 ;; esac ;; esac
    rm -rf "$new"
    GIT_TERMINAL_PROMPT=0 git clone -q --depth 1 -b "$MONOLITH_BRANCH" "https://github.com/$REPO_SLUG.git" "$new" 2>/dev/null \
        || GIT_TERMINAL_PROMPT=0 GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 git -c http.version=HTTP/1.1 clone -q --depth 1 -b "$MONOLITH_BRANCH" "https://github.com/$REPO_SLUG.git" "$new" 2>/dev/null
    if [ -d "$new/install" ]; then rm -rf "$at" && mv "$new" "$at"; else rm -rf "$new"; return 1; fi
}

# Bedrock's release to download: this Monolith's, from the installed copy or from a checkout
wm_version() { cat "$(dirname "$INSTALL_DIR")/version.txt" 2>/dev/null || cat "$(dirname "$INSTALL_DIR")/monolith/version.txt" 2>/dev/null || cat "$PROJECT_ROOT/monolith/version.txt" 2>/dev/null; }

# a desktop's packages that aren't here (as the installer installs them), the desktop itself built
# from its source where the installer would build it; Bedrock downloaded, else built. 1: the desktop
# isn't there after it (a helper that couldn't be installed is looked for at the end)
install_desktop() {
    local DESKTOP="$1" missing=() p tried=false
    mapfile -t missing < <(wm_missing "$1")
    # (its own repository: Gentoo's Hyprland)
    if [ ${#missing[@]} -gt 0 ] && declare -f pm_prepare_desktop >/dev/null; then pm_prepare_desktop || echo -e "  ${C_YELLOW}The repository $(wm_name "$1") comes from couldn't be added${RESET}"; fi
    if [[ " ${missing[*]} " == *" swayfx "* ]] && ! sway_make_room; then
        swayfx_kept_sway
        mapfile -t missing < <(printf '%s\n' "${missing[@]}" | sed '/^swayfx$/d')
    fi
    if [ ${#missing[@]} -gt 0 ]; then
        echo "  Installing: ${missing[*]}"
        if declare -f pm_install_batch >/dev/null; then
            pm_install_batch "${missing[@]}"
            missing=("${PM_BATCH_LEFT[@]}")
            tried=true
        fi
        for p in "${missing[@]}"; do
            # (built from its source in the batch already: a second build would take as long and fail
            # the same way)
            if ! { [ "$tried" = true ] && pkg_is_src "$p"; }; then
                pm_install_pkg "$p" 2 && continue
                # (SwayFX couldn't be: plain sway, so there's a desktop to log in to)
                [ "$p" = swayfx ] && { sway_swap_end; command -v sway >/dev/null 2>&1 || pm_install_pkg sway 2; } && continue
            fi
            echo -e "  ${C_YELLOW}$p couldn't be installed${RESET}"
        done
        sway_swap_end || true
        hash -r
    fi
    # (Bedrock: its system packages above (seatd, libinput, Xwayland, the wlr portal), as the
    # installer has them, then Bedrock itself, downloaded or built. It went straight to that before,
    # and was set up without them)
    if [ "$1" = bedrock ]; then
        bedrock_present && return 0
        need_repo || { echo -e "  ${C_RED}Bedrock:${RESET} Monolith's files couldn't be downloaded"; return 1; }
        bedrock_install "$PROJECT_ROOT" "$(wm_version)"
        return
    fi
    # (Arch: an AUR package that didn't build; built from its source instead, as the installer does)
    compositor_present || { [ "$PM_NAME" = pacman ] && case "$1" in mango | driftwm | umbriel) wm_build_src "$1" ;; *) false ;; esac; } || true
    compositor_present
}

FAILED=()
failed() { printf '%s\n' "${FAILED[@]}" | grep -qxF -- "$(wm_name "$1")"; }
TO_GET=(); for d in "${PICKED[@]}"; do { ! wm_here "$d" || [ -n "$(wm_missing "$d")" ]; } && TO_GET+=("$d"); done
if [ ${#TO_GET[@]} -gt 0 ]; then
    printf '\n%sInstalling%s %s\n' "$BOLD" "$RESET" "$(for d in "${TO_GET[@]}"; do wm_name "$d"; done | listed)"
    # (the password once, for the packages: Bedrock itself needs none for them when it has them all)
    need_pw=false
    for d in "${TO_GET[@]}"; do { [ "$d" != bedrock ] || [ -n "$(wm_missing "$d")" ]; } && need_pw=true; done
    if $need_pw && [ "$(id -u)" -ne 0 ] && command -v sudo >/dev/null && ! sudo -n true 2>/dev/null; then
        echo "Installing needs your password:"
        if sudo -v; then
            # (kept fresh while it works: a long build (an AUR package, one from its source) asked
            # again halfway, or failed with nobody there to answer)
            ( while kill -0 "$$" 2>/dev/null; do sudo -n true 2>/dev/null; sleep 60; done ) &
            SUDO_KEEPALIVE=$!
            trap 'pm_cleanup; kill "$SUDO_KEEPALIVE" 2>/dev/null' EXIT
        else
            # (a desktop that's here can still be set up, without what it lacks)
            echo "No password: nothing is installed."
            left=()
            for d in "${TO_GET[@]}"; do
                if wm_here "$d"; then :
                elif [ "$d" = bedrock ] && [ -z "$(wm_missing bedrock)" ]; then left+=("$d")
                else FAILED+=("$(wm_name "$d")"); fi
            done
            TO_GET=("${left[@]}")
        fi
    fi
    for d in "${TO_GET[@]}"; do
        printf '\n%s%s%s\n' "$BOLD" "$(wm_name "$d")" "$RESET"
        install_desktop "$d" || { echo -e "  ${C_RED}$(wm_name "$d") couldn't be installed${RESET} (what went wrong is above)"; FAILED+=("$(wm_name "$d")"); }
    done
fi

SETUP=(); for d in "${NEW[@]}" "${GET[@]}"; do [ "${PICK[$d]}" = 1 ] && SETUP+=("$d"); done
for d in "${SETUP[@]}"; do
    failed "$d" && continue
    printf '\n%s%s%s\n' "$BOLD" "$(wm_name "$d")" "$RESET"
    case "$d" in
        # (here, but not to log in to: its start script or its place on the login screen made again)
        bedrock) { bedrock_login_ok || { need_repo && bedrock_session "$PROJECT_ROOT"; }; } && echo "  Set up: Bedrock starts Monolith by itself" ;;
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
                # (not in a config of yours that stayed)
                if [ $r -ne 1 ]; then
                    upgrade_screenshot_binds "$NIRI_DIR/config/keybinds.kdl" >/dev/null 2>&1
                    upgrade_local_bin_commands >/dev/null 2>&1
                    declare -f pm_fix_keys >/dev/null && pm_fix_keys
                fi
                # (the setup's own result: the extra key steps above don't decide it)
                [ $r -eq 0 ]
            else
                echo -e "  ${C_RED}niri:${RESET} Monolith's niri config couldn't be downloaded; nothing changed"; false
            fi ;;
    esac && wm_done "$d" || FAILED+=("$(wm_name "$d")")
done

# your settings, saved by the shell for the desktops set up just now (written there at the first
# login). Only once they are: asked for before that, a set-up that failed left them waiting, and a
# later login took them after all. The same for a desktop you say No for
carry_file="${XDG_STATE_HOME:-$HOME/.local/state}/monolith/carry.json"
# which of these desktops have no settings waiting that were saved at $1 or later from desktop $2
# ("": any)
carry_lacks() {
    python3 - "$carry_file" "$@" 2>/dev/null <<'PY' || { shift 2; echo "$*"; }
import json, sys
f, since, come = sys.argv[1:4]
try:
    v = json.load(open(f))
except (OSError, ValueError):
    v = {}
# (a shell from before 8.0.10 wrote one save for a list of desktops)
p = v["pending"] if isinstance(v.get("pending"), dict) else {d: v for d in v.get("to") or []}
print(*[d for d in sys.argv[4:] if not (isinstance(p.get(d), dict) and p[d].get("made", 0) >= int(since) and come in ("", p[d].get("from")))])
PY
}
# settings waiting for these desktops, forgotten: by the shell, else (it isn't running) here
carry_forget() {
    [ -f "$carry_file" ] && [ $# -gt 0 ] || return 0
    [ "$(carry_lacks 0 "" "$@")" = "$*" ] && return 0
    if "$MONO" carry-drop "$@" >/dev/null 2>&1; then
        for _ in 1 2 3 4 5 6 7 8 9 10; do [ "$(carry_lacks 0 "" "$@")" = "$*" ] && return 0; sleep 0.2; done
    fi
    python3 - "$carry_file" "$@" <<'PY' || echo -e "${C_YELLOW}Settings saved earlier still wait for: $*${RESET} (they couldn't be taken out of $carry_file)"
import json, os, sys
f = sys.argv[1]
v = json.load(open(f))
if isinstance(v.get("pending"), dict):
    for d in sys.argv[2:]:
        v["pending"].pop(d, None)
else:
    v["to"] = [d for d in v.get("to") or [] if d not in sys.argv[2:]]
tmp = "%s.%d.new" % (f, os.getpid())
with open(tmp, "w") as o:
    json.dump(v, o, indent=2)
os.replace(tmp, f)
PY
}
here="$(session_desktop)"
want=(); drop=()
for d in "${SETUP[@]}"; do if [ "$CARRY" != 1 ] || failed "$d"; then drop+=("$d"); elif [ "$d" != "$here" ]; then want+=("$d"); fi; done
carry_forget "${drop[@]}"
if [ ${#want[@]} -gt 0 ]; then
    since=$(date +%s)
    "$MONO" carry-save "${want[@]}" >/dev/null 2>&1
    for _ in $(seq 1 30); do
        lacks="$(carry_lacks "$since" "$here" "${want[@]}")"
        [ -n "$lacks" ] || break
        sleep 0.2
    done
    if [ -z "$lacks" ]; then echo -e "\n${C_GREEN}Your settings from $(here_name) are saved:${RESET} they're set up on each new desktop the first time you log in there."
    elif [ "$lacks" = "${want[*]}" ]; then echo -e "\n${C_YELLOW}Your settings couldn't be saved${RESET} (the shell didn't answer): the new desktops start with their own."
    else echo -e "\n${C_YELLOW}Your settings couldn't be saved for $(for d in $lacks; do wm_name "$d"; done | listed)${RESET}: it starts with its own."; fi
fi

# the shells to remove, last: only from desktops where Monolith is in their place now
if [ ${#GONE[@]} -gt 0 ]; then
    printf '\n%sOther shells%s\n' "$BOLD" "$RESET"
    gone=()
    for s in "${GONE[@]}"; do
        stay=""
        while read -r d; do [ -n "$d" ] && printf '%s\n' "${FAILED[@]}" | grep -qxF -- "$d" && stay+="${stay:+, }$d"; done < <(sed 's/, /\n/g' <<<"${GONE_ON[$s]}")
        if [ -n "$stay" ]; then install_warn "$(T "{} stays as it was: Monolith isn't set up on {}" "$s" "$stay")"; else gone+=("$s"); fi
    done
    # (the password only when one has packages to uninstall: folders alone are moved, as yours)
    pk=""
    for row in "${SHELL_TABLE[@]}"; do
        IFS='|' read -r n p _ <<<"$row"
        printf '%s\n' "${gone[@]}" | grep -qxF -- "$n" && pk+="$(_shell_pkgs "$p")"
    done
    if [ -n "$pk" ] && [ "$(id -u)" -ne 0 ] && command -v sudo >/dev/null && ! sudo -n true 2>/dev/null; then
        echo "Removing $(printf '%s\n' "${gone[@]}" | listed) needs your password (its packages are uninstalled):"
        sudo -v || { echo "No password: the shells stay, kept out of Monolith's sessions."; gone=(); }
    fi
    [ ${#gone[@]} -gt 0 ] && remove_other_shells "${gone[@]}"
fi
# the ones that stay, out of the sessions of the desktops Monolith is on
for d in "${SETUP[@]}"; do failed "$d" || { DESKTOP=$d; quiet_other_shells; break; }; done

echo
ok=(); for d in "${SETUP[@]}"; do failed "$d" || ok+=("$(wm_name "$d")"); done
half=()
for d in "${PICKED[@]}"; do
    failed "$d" && continue
    lacks="$(wm_missing "$d" | listed)"
    [ -n "$lacks" ] && half+=("$(wm_name "$d"): $lacks")
done
[ ${#ok[@]} -gt 0 ] && echo -e "${C_GREEN}Monolith is set up on:${RESET} $(printf '%s\n' "${ok[@]}" | listed)"
for d in "${half[@]}"; do echo -e "${C_YELLOW}Still missing on $d${RESET} (X11 apps or screen sharing may not work there; monolith new wm tries again)"; done
[ ${#FAILED[@]} -gt 0 ] && echo -e "${C_RED}Not set up:${RESET} $(printf '%s\n' "${FAILED[@]}" | listed) (what went wrong is above)"
[ ${#ok[@]} -gt 0 ] && echo "Pick one at the login screen: Monolith starts there with your settings and theme."
[ ${#FAILED[@]} -eq 0 ] && [ ${#half[@]} -eq 0 ]
