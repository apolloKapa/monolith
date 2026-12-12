#!/usr/bin/env bash
# monolith new wm: Monolith on the other desktops (window managers) of this PC that it isn't set
# up on yet. The same shell, the same settings and theme (one shell, one settings file), set up on
# each picked desktop the way the installer would: its config backed up first, Monolith started
# at login there, its keys. A shell another desktop has (Waybar, Noctalia, …) is asked about:
# removed (uninstalled, its files backed up) or kept.
#
#   new-wm.sh            the menu (the installer's full-screen display; plain questions without it)
#   new-wm.sh --list     what it would offer, one desktop a line: name, state, the other shells on it
#
# Nothing is installed: only desktops already on the PC are offered.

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

# what's offered: the desktops here, which are set up, which are picked (all the new ones), and
# for each the other shells on it and whether they go (kept unless you say)
declare -A PICK=() GO=() SHELLS=()
NEW=()
for d in "${ALL_WMS[@]}"; do
    wm_here "$d" || continue
    wm_done "$d" && continue
    NEW+=("$d"); PICK[$d]=1; GO[$d]=0
    SHELLS[$d]="$(DESKTOP=$d shells_on_desktop "$d" | paste -sd ',' - | sed 's/,/, /g')"
done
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
    exit 0
fi

if [ ${#NEW[@]} -eq 0 ]; then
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
        row head "" "Desktops on this PC without Monolith"
        for d in "${NEW[@]}"; do
            row card "$d" "$(wm_name "$d")" "${PICK[$d]}" "$([ "${PICK[$d]}" = 1 ] && echo "Will be set up" || echo "Left as it is")" "$(wm_blurb "$d")" "$([ "${PICK[$d]}" = 1 ] || echo warn)"
        done
        any=false
        for d in "${NEW[@]}"; do
            [ "${PICK[$d]}" = 1 ] || continue
            any=true
            keys_row "$d"
            if [ -n "${SHELLS[$d]}" ]; then
                row item "s_$d" "$(T "{}'s shell ({})" "$(wm_name "$d")" "${SHELLS[$d]}")" "$([ "${GO[$d]}" = 1 ] && echo Remove || echo Keep)" word \
                    "$([ "${GO[$d]}" = 1 ] && echo "Uninstalled from this PC, its files backed up; Monolith takes its place." || echo "It stays installed; Monolith takes its place on this desktop.")"
            fi
        done
        local done_list=""
        for d in "${ALL_WMS[@]}"; do wm_here "$d" && wm_done "$d" && done_list+="${done_list:+, }$(wm_name "$d")"; done
        [ -n "$done_list" ] && row text "" "$(T "Set up already: {}" "$done_list")"
        row text "" "The same shell, settings and theme as now. Each desktop's config is backed up before anything is changed."
        row btn go "Set up" "" primary "Set Monolith up on the desktops picked."
        row btn quit "Leave" "" plain "Change nothing."
        form wms wms "New desktops" "Enter picks a desktop, or changes the row you're on." || return 1
        case "$UI_PICK" in
            quit | back) return 3 ;;
            pick) case "$UI_ARG" in
                    go) [ "$any" = true ] && return 0 ;;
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
}

menu; rc=$?
wizard_stop
case $rc in
    3) echo "Nothing was changed."; exit 0 ;;
    1) tui_ok || [ -t 0 ] || die "No terminal to ask in: run monolith new wm in a terminal."
       ask_plain ;;
esac

PICKED=(); for d in "${NEW[@]}"; do [ "${PICK[$d]}" = 1 ] && PICKED+=("$d"); done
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

FAILED=()
for d in "${PICKED[@]}"; do
    printf '\n%s%s%s\n' "$BOLD" "$(wm_name "$d")" "$RESET"
    case "$d" in
        hyprland) hypr_safe_switch ;;
        mango) mango_switch ;;
        driftwm) drift_switch "$DRIFT_KEYS" ;;
        umbriel) umb_switch "$UMB_KEYS" ;;
        sway) sway_switch "$SWAY_KEYS" ;;
        niri)
            # (Monolith's niri config, from the repository: downloaded as the installer does when
            # this install doesn't carry it)
            if [ ! -d "$PROJECT_ROOT/config/niri" ] && command -v git >/dev/null; then
                echo "  Downloading Monolith's niri config ($REPO_SLUG)…"
                rm -rf "$PROJECT_ROOT"
                GIT_TERMINAL_PROMPT=0 git clone -q --depth 1 -b "$MONOLITH_BRANCH" "https://github.com/$REPO_SLUG.git" "$PROJECT_ROOT" 2>/dev/null
            fi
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
