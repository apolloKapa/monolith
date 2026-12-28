#!/usr/bin/env bash
# The installer's full-screen pages. install/tui.py draws them and reads the keys; this file says
# what's on each and what a pick does. One request a line down a named pipe, one answer back:
#
#   ui_send FIELD…          a request (fields joined by \x1f); the answer in UI_PICK, UI_ARG, UI_ARG2
#   row KIND ID LABEL VALUE VKIND DESC EXTRA      a row of the page being built (UI_ROWS)
#   form ID STEP TITLE SUB OPTS                   shows the rows; what was picked in UI_PICK/UI_ARG
#   T "…{}…" VALUE…         a sentence with values in it, so it can be shown in another language
#
# All of it is in English here; tui.py translates what it shows (install/i18n). When python3
# isn't there, the terminal can't do it, or the display stops halfway, the installer goes on with
# the plain menu (ui.sh): wizard_run returns 1, WIZ_ON is false.

WIZ_ON=false
WIZ_DIR=""
WIZ_PID=""
INSTALL_LANG="${INSTALL_LANG:-}"
LANG_PICKED=false
# (a backend whose root can't take a password from a page (OpenBSD's doas) set it true already)
WIZ_PW_PLAIN=${WIZ_PW_PLAIN:-false}
WIZ_CHOSE=false           # (choices made here: the plain menu goes on with them)
WIZ_MODE=install          # install, update or reinstall (what the last page's button says)
WIZ_STEPS="lang:Language"$'\x1d'"welcome:Welcome"$'\x1d'"desktop:Desktop"$'\x1d'"extras:Extras"$'\x1d'"packages:Packages"$'\x1d'"review:Review"$'\x1d'"install:Install"$'\x1d'"done:Done"

T() { local IFS=$'\x1e'; printf '%s' "$*"; }
# a T sentence filled in, in English (the plain screens)
tfill() {
    local IFS=$'\x1e' parts out a
    read -r -a parts <<<"$1"
    out=${parts[0]}
    for a in "${parts[@]:1}"; do out=${out/\{\}/"$a"}; done
    printf '%s' "$out"
}

# the language to start in: Monolith's own when it's set, else the system's
wizard_lang_guess() {
    command -v python3 >/dev/null 2>&1 || { echo en; return; }
    python3 - "$HOME/.config/monolith/next.json" "${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}" 2>/dev/null <<'PY' || echo en
import json, sys
have = ["en", "el", "tr", "es", "cs", "it", "fr", "de", "pt", "pl", "nl", "ro", "uk", "ru", "ja", "ko", "zh-CN"]
lang = ""
try:
    lang = json.load(open(sys.argv[1])).get("general", {}).get("language", "")
except Exception:
    pass
if lang not in have:
    loc = sys.argv[2].split(".")[0].replace("_", "-")
    lang = "zh-CN" if loc.lower().startswith("zh") else loc.split("-")[0].lower()
print(lang if lang in have else "en")
PY
}

# the display started and answering: 0. No python, no terminal for it, MONOLITH_PLAIN or
# MONOLITH_CLASSIC_UI set: 1, and the plain menu is used
# sudo while the full-screen display is up: a password it wants again (the one given at the start
# forgotten, or never remembered: some systems keep it per program, or not at all) is asked of the
# display, which answers with the one it was given or puts its password page up. Before, sudo
# asked on the terminal under the panel: its prompt somewhere on the picture, the keys shared with
# the display, and the step given up as failed after sudo's wait. Only where there is a sudo (a
# function by this name must not make doas systems look as if they had one), and exported, so the
# bash programs an install runs (makepkg) ask the same way
if type -P sudo >/dev/null 2>&1; then
    sudo() {
        if [ -n "${MONOLITH_ASK_SOCK:-}" ] && [ -S "$MONOLITH_ASK_SOCK" ]; then command sudo -A "$@"; else command sudo "$@"; fi
    }
    export -f sudo
fi
# the display can be asked for the password
wiz_asks() { [ "$WIZ_ON" = true ] && [ -n "${MONOLITH_ASK_SOCK:-}" ] && [ -S "$MONOLITH_ASK_SOCK" ]; }
# sudo runs without asking on the terminal: it remembers the password, or the display gives it
sudo_quiet() { command sudo -n true 2>/dev/null || { wiz_asks && sudo true 2>/dev/null; }; }
# this sudo can ask a program for the password (-A): not every one can (older sudo-rs)
sudo_can_ask() {
    type -P sudo >/dev/null 2>&1 || return 1
    local e
    e=$(LC_ALL=C SUDO_ASKPASS=/bin/false command sudo -A -n true 2>&1 </dev/null)
    case "$e" in *[Uu]sage*|*unrecognized*|*"invalid option"*|*unexpected*|*"not supported"*|*"unknown option"*) return 1 ;; esac
    return 0
}

wizard_start() {
    [ "$WIZ_ON" = true ] && return 0
    [ -z "${MONOLITH_CLASSIC_UI:-}" ] || return 1
    tui_ok || return 1
    # (too small for its pages, a phone's terminal: they said only "Make the terminal window bigger", and
    # Ctrl+C didn't leave)
    local rows cols
    read -r rows cols < <(stty size 2>/dev/null < /dev/tty)
    if [ "${cols:-0}" -gt 0 ] && { [ "$cols" -lt 44 ] || [ "${rows:-0}" -lt 12 ]; }; then return 1; fi
    command -v python3 >/dev/null 2>&1 && command -v mkfifo >/dev/null 2>&1 || return 1
    local py="$INSTALL_DIR/tui.py"
    [ -f "$py" ] || return 1
    WIZ_DIR=$(mktemp -d 2>/dev/null) || return 1
    chmod 700 "$WIZ_DIR"
    mkfifo -m 600 "$WIZ_DIR/req" "$WIZ_DIR/rep" 2>/dev/null || { rm -rf "$WIZ_DIR"; return 1; }
    # (read-write on both: opening one end of a pipe alone waits for the other, for ever if the
    # display never starts)
    exec {UI_W}<>"$WIZ_DIR/req" {UI_RD}<>"$WIZ_DIR/rep" || { rm -rf "$WIZ_DIR"; return 1; }
    local ask=()
    if [ "$(id -u)" -ne 0 ] && [ -x "$INSTALL_DIR/askpass.py" ] && sudo_can_ask; then ask=(--ask "$WIZ_DIR/ask"); fi
    python3 "$py" --req "$WIZ_DIR/req" --rep "$WIZ_DIR/rep" --i18n "$INSTALL_DIR/i18n" \
        --shell-i18n "$PROJECT_ROOT/monolith/shell/i18n" --ppid $$ "${ask[@]}" < /dev/tty > /dev/tty 2> "$WIZ_DIR/err" &
    WIZ_PID=$!
    WIZ_ON=true
    if [ ${#ask[@]} -gt 0 ]; then
        # (an askpass program of your own is put back when the display closes)
        WIZ_ASKPASS_WAS=${SUDO_ASKPASS-}; WIZ_ASKPASS_SET=${SUDO_ASKPASS+x}
        export SUDO_ASKPASS="$INSTALL_DIR/askpass.py" MONOLITH_ASK_SOCK="$WIZ_DIR/ask"
    fi
    [ -n "$INSTALL_LANG" ] || INSTALL_LANG="$(wizard_lang_guess)"
    if ! ui_send hello; then return 1; fi
    ui_send init "version=${TARGET_VERSION:-} (${TARGET_COMMIT:-})" "lang=$INSTALL_LANG" "steps=${1:-$WIZ_STEPS}" "intro=${2:-1}" || return 1
    return 0
}

# the display closed and the terminal as it was
wizard_stop() {
    [ "$WIZ_ON" = true ] || return 0
    WIZ_ON=false
    if [ -n "$WIZ_PID" ] && kill -0 "$WIZ_PID" 2>/dev/null; then
        printf 'quit\n' >&"$UI_W" 2>/dev/null
        local i
        for i in 1 2 3 4 5 6 7 8 9 10; do kill -0 "$WIZ_PID" 2>/dev/null || break; sleep 0.05; done
        kill "$WIZ_PID" 2>/dev/null
        wait "$WIZ_PID" 2>/dev/null
    fi
    exec {UI_W}>&- {UI_RD}<&- 2>/dev/null
    if [ -n "${MONOLITH_ASK_SOCK:-}" ]; then
        unset MONOLITH_ASK_SOCK SUDO_ASKPASS
        [ -z "${WIZ_ASKPASS_SET:-}" ] || export SUDO_ASKPASS="$WIZ_ASKPASS_WAS"
    fi
    # (what it said when it stopped by itself, kept for whoever looks into it)
    if [ -s "$WIZ_DIR/err" ]; then mkdir -p "$HOME/.cache/monolith" 2>/dev/null && cp -f "$WIZ_DIR/err" "$HOME/.cache/monolith/installer-display.log" 2>/dev/null; fi
    [ -n "$WIZ_DIR" ] && rm -rf "$WIZ_DIR"
    WIZ_DIR=""; WIZ_PID=""
    # (whatever state it left the terminal in, should it have stopped by itself)
    printf '\e[0m\e[?7h\e[?25h\e[?1049l' > /dev/tty 2>/dev/null || true
    stty sane 2>/dev/null < /dev/tty || true
}

ui_send() {
    [ "$WIZ_ON" = true ] || return 1
    local IFS=$'\x1f' line
    line="$*"
    line=${line//$'\n'/ }
    printf '%s\n' "$line" >&"$UI_W" 2>/dev/null || { wizard_stop; return 1; }
    UI_REPLY=""
    # (an answer can take as long as someone looks at a page: waited for a second at a time, for
    # as long as the display is alive)
    while ! IFS= read -r -t 1 -u "$UI_RD" UI_REPLY; do
        kill -0 "$WIZ_PID" 2>/dev/null || { wizard_stop; return 1; }
    done
    IFS=$'\x1f' read -r UI_PICK UI_ARG UI_ARG2 <<<"$UI_REPLY"
    [ "$UI_PICK" != error ]
}

UI_ROWS=()
rows_reset() { UI_ROWS=(); }
row() { local IFS=$'\x1d' r; r="$*"; UI_ROWS+=("${r//$'\n'/ }"); }
form() { ui_send form "$1" "$2" "$3" "${4:-}" "${5:-}" "${UI_ROWS[@]}"; }

onoff() { [ "$1" = true ] && echo on || echo off; }

# a choice row's next value (Right, Enter), or the one before (Left: the display sends "back"):
# wiz_next <current> <values…>
wiz_next() {
    local cur=$1 i n; shift; n=$#
    local -a o=("$@")
    for (( i = 0; i < n; i++ )); do [ "${o[$i]}" = "$cur" ] && break; done
    [ "$i" -ge "$n" ] && { echo "${o[0]}"; return; }
    if [ "${UI_ARG2:-}" = back ]; then echo "${o[$(( (i + n - 1) % n ))]}"; else echo "${o[$(( (i + 1) % n ))]}"; fi
}

# the wallpaper choice's name
wp_name() { case "$WALLPAPERS" in full) echo "All" ;; more) echo "20 + 5 live" ;; random) echo "10 + 2 live" ;; *) echo "None" ;; esac; }

# leave? 0 when yes (nothing has been changed yet at any point the wizard asks this, but for what
# was needed to show these pages, asked about before them: ui.sh, early_ask)
wiz_leave() {
    local l
    rows_reset
    if [ ${#EARLY_DONE[@]} -gt 0 ]; then
        row text "" "Nothing else has been changed on this PC. This was done before these pages, and stays:"
        for l in "${EARLY_DONE[@]}"; do row text "" "$l"; done
    else row text "" "Nothing has been changed on this PC."; fi
    row btn stay "Stay" "" primary "Back to where you were."
    row btn leave "Leave" "" plain "Close the installer."
    form leave "${1:-welcome}" "Leave the installer?" || return 0
    # (Ctrl+C here too: leave)
    [ "$UI_PICK" = quit ] && return 0
    [ "$UI_PICK" = pick ] && [ "$UI_ARG" = leave ]
}

# --- the pages: 0 on, 2 back, 3 leave, 4 straight to the last page, 1 the display is gone ------
wiz_lang() {
    while true; do
        ui_send langpage "$INSTALL_LANG" || return 1
        case "$UI_PICK" in
            pick)
                local code=$UI_ARG
                [ "$code" = "@next" ] && code=$UI_ARG2
                if [ -n "$code" ] && [ "$code" != "$INSTALL_LANG" ]; then INSTALL_LANG=$code; LANG_PICKED=true; fi
                ui_send lang "$INSTALL_LANG" || return 1
                return 0 ;;
            back) ;;
            quit) return 3 ;;
        esac
    done
}

wiz_welcome() {
    local cpu=${CPU_INFO// Processor/} gpu=${GPU_INFO#Advanced Micro Devices, Inc. } pm
    # (what's left of the card's id when its name was cut at the colon: " [1002")
    gpu=$(sed -E 's/ *\[[0-9a-f]{4}$//' <<<"$gpu")
    case "$PM_NAME" in pacman) pm="pacman and the AUR" ;; portage) pm="Portage" ;; dnf) pm="dnf" ;; zypper) pm="zypper" ;; apt) pm="apt" ;; xbps) pm="xbps" ;; apk) pm="apk" ;; fbsd) pm="pkg" ;; pkg) pm="pkg_add" ;; *) pm=$PM_NAME ;; esac
    while true; do
        rows_reset
        row text "" "Monolith is a desktop: the bar, the menus, the settings, the lock screen and everything around them, on Bedrock, its own compositor, or on niri, Hyprland, sway, mango, DriftWM or Umbriel."
        row gap
        row kv "" "Version" "$TARGET_VERSION ($TARGET_COMMIT)"
        [ -n "$OLD_VERSION" ] && row kv "" "Installed now" "$OLD_VERSION"
        row kv "" "User" "$USER_NAME"
        row kv "" "System" "$OS_NAME"
        row kv "" "Processor" "$cpu"
        row kv "" "Graphics" "$gpu"
        row kv "" "Packages from" "$pm"
        row gap
        if [ ${#EARLY_DONE[@]} -gt 0 ]; then row good "" "Nothing more on this PC is changed until you say so on the last page."
        else row good "" "Nothing on this PC is changed until you say so on the last page."; fi
        if [ "$INSTALL_STATE" = current ]; then
            row btn update "Update" "" primary "Bring Monolith up to date. Your settings and your choices stay as they are."
            row btn setup "Change the setup" "" plain "Go through the choices again: desktop, login screen, wallpapers, packages."
            row btn reinstall "Reinstall" "" danger "Install again from scratch, with fresh settings. Yours are backed up first."
        else
            row btn start "Start" "" primary "Go through a few choices, then install."
        fi
        row btn exit "Exit" "" plain "Leave without changing anything."
        form welcome welcome "Welcome to Monolith" "Pick your distro. Pick your window manager. Keep your desktop :3" || return 1
        case "$UI_PICK" in
            back) return 2 ;;
            quit) return 3 ;;
            pick) case "$UI_ARG" in
                    start) WIZ_MODE=install; update_plan off; return 0 ;;
                    setup) WIZ_MODE=update; WIZ_CHOSE=true; update_plan off; return 0 ;;
                    reinstall) WIZ_MODE=reinstall; WIZ_CHOSE=true; update_plan off; setup_fresh; IS_REINSTALL=true; return 0 ;;
                    update) WIZ_MODE=update; update_plan on; WIZ_PKG_KEY=""; return 4 ;;
                    exit) return 3 ;;
                esac ;;
        esac
    done
}

# is this desktop here already? (compositor_present asks about $DESKTOP)
desktop_here() { local keep=$DESKTOP rc; DESKTOP=$1; compositor_present; rc=$?; DESKTOP=$keep; return $rc; }
# not installed, and this system has no package for it (Hyprland on Void, OpenBSD and Chimera):
# shown as Unavailable, not offered. DriftWM and Umbriel are sorted out on their own
# (drift_installable, umb_installable); a "src:" one is built (desktop_built)
desktop_missing() {
    local main
    case "$1" in hyprland) main=hyprland ;; mango) main=mangowm ;; sway) main=sway ;; niri) main=niri ;; *) return 1 ;; esac
    desktop_here "$1" && return 1
    # (only where a package map says it: Arch's AUR and Gentoo's overlays aren't asked here)
    case "$PM_NAME" in xbps | pkg | fbsd | apk | dnf | zypper | apt) ;; *) return 1 ;; esac
    ! pm_has_pkg "$main"
}
# not packaged here, built from its source by the installer (DriftWM and Umbriel outside Arch, mango
# on Fedora, openSUSE, Debian, Void and Chimera, niri on Debian: wmsrc.sh)
desktop_built() {
    local main spec
    case "$1" in mango) main=mangowm ;; driftwm | umbriel | niri) main=$1 ;; *) return 1 ;; esac
    desktop_here "$1" && return 1
    case "$PM_NAME" in
        dnf) spec="$(dnf_spec "$main")" ;;
        zypper) spec="$(zypper_spec "$main")" ;;
        apt) spec="$(apt_spec "$main")" ;;
        xbps) spec="$(xbps_spec "$main")" ;;
        apk) spec="$(apk_spec "$main")" ;;
        portage) spec="$(portage_atoms "$main")" ;;
        *) return 1 ;;
    esac
    [[ "$spec" == src:* ]]
}

wiz_desktop() {
    local d tag extra
    while true; do
        rows_reset
        for d in bedrock niri hyprland sway mango driftwm umbriel; do
            tag="Will be installed"; extra=warn
            desktop_here "$d" && { tag="Installed"; extra=""; }
            desktop_missing "$d" && { tag="Unavailable"; extra=off; }
            desktop_built "$d" && { tag="Built here"; extra=warn; }
            [ "$d" = driftwm ] && ! drift_installable && { tag="Unavailable"; extra=off; }
            [ "$d" = umbriel ] && ! umb_installable && { tag="Unavailable"; extra=off; }
            if [ "$d" = bedrock ]; then
                bedrock_present && { tag="Installed"; extra=""; } || { tag="Recommended"; extra=""; }
                bedrock_installable || { tag="Unavailable"; extra=off; }
            fi
            case $d in
                bedrock) row card bedrock "Bedrock" "$([ "$DESKTOP" = bedrock ] && echo 1)" "$tag" "Monolith's own compositor, made for it. Tiling, Hyprland-style and Drift layouts in one, switched with Super+Alt+P. Your other desktops stay on the login screen." "$extra" ;;
                niri) row card niri "niri" "$([ "$DESKTOP" = niri ] && echo 1)" "$tag" "A scrolling desktop: windows side by side on an endless strip. Monolith's own keys and layout." "$extra" ;;
                hyprland) row card hyprland "Hyprland" "$([ "$DESKTOP" = hyprland ] && echo 1)" "$tag" "A tiling desktop with rich animations. Monolith runs as its shell." "$extra" ;;
                mango) row card mango "mango" "$([ "$DESKTOP" = mango ] && echo 1)" "$tag" "A light, fast tiling desktop. Monolith runs as its shell, with the same keys as on niri." "$extra" ;;
                sway) row card sway "sway" "$([ "$DESKTOP" = sway ] && echo 1)" "$tag" "A tiling desktop, i3's way, steady and light. Monolith runs as its shell." "$extra" ;;
                umbriel) row card umbriel "Umbriel" "$([ "$DESKTOP" = umbriel ] && echo 1)" "$tag" "Scrolling, tiling and floating layouts in one, with blur and smooth animations. Monolith runs as its shell." "$extra" ;;
                driftwm) row card driftwm "DriftWM" "$([ "$DESKTOP" = driftwm ] && echo 1)" "$tag" "An endless canvas you pan and zoom around, made for touchpads. Monolith runs as its shell." "$extra" ;;
            esac
        done
        row gap
        if [ "$DESKTOP" = hyprland ]; then
            row item hyprkeys "Keybinds" "$([ "$HYPR_KEYS" = monolith ] && echo "Monolith's" || echo "Keep mine")" word \
                "$([ "$HYPR_KEYS" = monolith ] && echo "Monolith's keys, the same as on niri. Your other Hyprland keys are turned off." || echo "Your own Hyprland keybinds stay as they are.")"
        elif [ "$DESKTOP" = sway ]; then
            row item swaykeys "Keybinds" "$([ "$SWAY_KEYS" = monolith ] && echo "Monolith's" || echo "Keep mine")" word \
                "$([ "$SWAY_KEYS" = monolith ] && echo "Monolith's keys, the same as on niri. Your other sway keys stay." || echo "Your sway keys stay; Monolith adds its shell's keys where they're free, and your menu key opens its launcher.")"
        elif [ "$DESKTOP" = driftwm ]; then
            row item driftkeys "Keybinds" "$([ "$DRIFT_KEYS" = monolith ] && echo "Monolith's" || echo "DriftWM's")" word \
                "$([ "$DRIFT_KEYS" = monolith ] && echo "Monolith's keys, the same as on niri; DriftWM's own stay where Monolith has none. Keys in your config win." || echo "DriftWM's own keys; Monolith adds its shell's keys where they're free. Keys in your config win.")"
        elif [ "$DESKTOP" = umbriel ]; then
            row item umbkeys "Keybinds" "$([ "$UMB_KEYS" = monolith ] && echo "Monolith's" || echo "Umbriel's")" word \
                "$([ "$UMB_KEYS" = monolith ] && echo "Monolith's keys, the same as on niri; Umbriel's own stay where Monolith has none. Keys in your config win." || echo "Umbriel's own keys; Monolith adds its shell's keys where they're free. Keys in your config win.")"
        elif [ "$DESKTOP" = niri ]; then
            row item niri_mode "niri config" "$([ "$NIRI_MODE" = replace ] && echo "Monolith's" || echo "Keep mine")" word \
                "$([ "$NIRI_MODE" = replace ] && echo "Monolith's keybinds, screens and workspaces for niri. Your config is backed up first." || echo "Your niri config stays. Monolith only adds what it needs.")"
        fi
        if [ "$DESKTOP" = sway ]; then
            if swayfx_offered; then row text "" "sway comes as SwayFX: the same sway, with round window corners. It takes the place of plain sway."
            else row text "" "$(T "SwayFX (sway with round corners) isn't packaged for {}: plain sway is installed, with square window corners." "${OS_NAME:-this system}")"; fi
        fi
        if [ "$DESKTOP" = bedrock ]; then
            if bedrock_present; then row text "" "Bedrock is brought up to date with Monolith. Your other desktops stay on the login screen."
            else row text "" "Bedrock is downloaded with Monolith, or built here when the download doesn't run on this system (a few minutes). It's added to the login screen; your other desktops stay there too."; fi
        elif desktop_built "$DESKTOP"; then
            row warn "" "$(T "{} isn't packaged for {}: Monolith builds it from its source here (a few minutes; it goes in /usr/local). Your other desktops and their shells are left as they are." "$(compositor_name)" "${OS_NAME:-this system}")"
        elif ! compositor_present; then
            local pk; pk="$(compositor_packages | sed 's/ $//; s/ /, /g')"
            row warn "" "$(T "{} isn't installed on this PC. Monolith installs it too ({}). Your other desktops and their shells are left as they are." "$(compositor_name)" "$pk")"
        else
            row text "" "$(T "Your {} config is backed up before anything is changed." "$(compositor_name)")"
        fi
        row btn next "Next" "" primary "On to the extras."
        row btn back "Back" "" plain "Back to the welcome page."
        form desktop desktop "Desktop" "Which desktop Monolith is set up on. Enter picks the one you're on." || return 1
        case "$UI_PICK" in
            back) return 2 ;;
            quit) return 3 ;;
            pick) case "$UI_ARG" in
                    driftwm)
                        # (Unavailable here: not picked)
                        if drift_installable && [ "$DESKTOP" != driftwm ]; then
                            DESKTOP=driftwm; other_shells_refresh; WIZ_PKG_KEY=""
                        fi ;;
                    umbriel)
                        if umb_installable && [ "$DESKTOP" != umbriel ]; then
                            DESKTOP=umbriel; other_shells_refresh; WIZ_PKG_KEY=""
                        fi ;;
                    bedrock)
                        if bedrock_installable && [ "$DESKTOP" != bedrock ]; then
                            DESKTOP=bedrock; other_shells_refresh; WIZ_PKG_KEY=""
                        fi ;;
                    umbkeys) UMB_KEYS=$([ "$UMB_KEYS" = monolith ] && echo own || echo monolith) ;;
                    swaykeys) SWAY_KEYS=$([ "$SWAY_KEYS" = monolith ] && echo own || echo monolith) ;;
                    driftkeys) DRIFT_KEYS=$([ "$DRIFT_KEYS" = monolith ] && echo own || echo monolith) ;;
                    niri|hyprland|mango|sway)
                        if [ "$DESKTOP" != "$UI_ARG" ] && ! desktop_missing "$UI_ARG"; then
                            DESKTOP=$UI_ARG
                            # (which other shells are on this desktop: those, and only those, offered for removal)
                            other_shells_refresh
                            WIZ_PKG_KEY=""
                        fi ;;
                    hyprkeys) HYPR_KEYS=$([ "$HYPR_KEYS" = monolith ] && echo mine || echo monolith) ;;
                    niri_mode) NIRI_MODE=$([ "$NIRI_MODE" = replace ] && echo keep || echo replace) ;;
                    next) return 0 ;;
                    back) return 2 ;;
                esac ;;
        esac
    done
}

wiz_extras() {
    declare -f current_login_manager >/dev/null && current_login_manager
    local dm; dm="$(other_dms_named)"
    # (Strata off: the file manager it was, else the first other one there is)
    local files_other
    files_other=$(app_pick files)
    [ "$files_other" = strata ] && files_other=$(app_first files thunar dolphin nautilus nemo pcmanfm-qt)
    while true; do
        sddm_wayland_offered || SDDM_WAYLAND=false
        rows_reset
        if app_available files strata; then
            row logo strata "Strata" "" "" \
                "Monolith's own file manager, in your colours and icons. It converts anything: a song into a video, a video small enough to send, photos into one PDF. It opens phones and archives like folders, finds duplicates and shows what fills your disk."
            if [ -x "${STRATA_BIN:-/nonexistent}" ]; then
                row item strata "Install Strata" "" "$(onoff "$([ "$(app_pick files)" = strata ] && echo true || echo false)")" \
                    "$(T "Installed: updated along with Monolith, and Mod+E opens it. Off: {} opens folders instead." "$(app_name files "$files_other")")"
            else
                row item strata "Install Strata" "" "$(onoff "$([ "$(app_pick files)" = strata ] && echo true || echo false)")" \
                    "$(T "On: installed, and Mod+E and your folders open in it. Off: {} is your file manager instead." "$(app_name files "$files_other")")"
            fi
            row gap
        fi
        if declare -f vessel_installable >/dev/null && vessel_installable; then
            row logo vessel "Vessel" "" "" \
                "Monolith's launcher for the games and apps you have outside Steam, in your colours and style. It runs Windows games with Proton or Wine, each in its own prefix, gets GE-Proton by itself, and keeps covers and playtime."
            if vessel_present; then
                row item vessel "Install Vessel" "" "$(onoff "${OPT_VESSEL:-false}")" \
                    "Installed: brought up to date along with Monolith. Off: it's left as it is this time."
            else
                row item vessel "Install Vessel" "" "$(onoff "${OPT_VESSEL:-false}")" \
                    "On: installed, and it's in your app menu. Off: not installed; Settings → Extras can add it later."
            fi
            row gap
        fi
        row head "" "Your desktop"
        row item wallpapers "Wallpapers" "$(wp_name)" word \
            "10 random wallpapers and 2 live ones (about 80 MB), 20 and 5 (about 200 MB), all of them (about 1.1 GB), or none."
        if [ -n "${OTHER_SHELLS_FOUND:-}" ]; then
            row item replace "Other shells" "$([ "$OPT_REPLACE_SHELLS" = true ] && echo Remove || echo Keep)" word \
                "$(T "{}: {}" "$OTHER_SHELLS_FOUND" "$([ "$OPT_REPLACE_SHELLS" = true ] && echo "Uninstalled, their files backed up, their keybinds become Monolith's." || echo "They stay installed, kept out of Monolith's sessions.")")"
        fi
        [ -n "${OTHER_SHELLS_FOUND:-}" ] && [ -n "${OTHER_SHELLS_SHARED:-}" ] && row text "" "$(T "Another desktop starts it too: {}. Remove takes it from there as well." "$OTHER_SHELLS_SHARED")"
        [ -n "${OTHER_SHELLS_ELSEWHERE:-}" ] && row text "" "$(T "Left as they are (on another desktop): {}" "$OTHER_SHELLS_ELSEWHERE")"
        row gap
        row head "" "Login screen"
        if ! sddm_offered; then
            OPT_SDDM=false
            row text "" "This system has no SDDM: log in on the first text console, and Monolith's desktop starts there."
        else row item sddm "Monolith's login screen" "" "$(onoff "$OPT_SDDM")" \
            "SDDM with Monolith's theme: your wallpaper and colours, a clock, your picture. What you see when the PC starts."; fi
        if [ "$OPT_SDDM" = true ]; then
            if [ -n "$dm" ]; then
                row item rdm "$(T "Turn off {}" "$dm")" "$(replace_dm && echo Yes || echo No)" word \
                    "$(replace_dm && T "Only one login screen can run: {} is switched off so Monolith's can start instead." "$dm" || T "{} stays your login screen. Monolith's theme is put in place for SDDM, which isn't started." "$dm")"
            fi
            local look
            case "$SDDM_LOOK" in mono) look="Monochrome" ;; colours) look="Your colours" ;; black) look="Black" ;; *) look="Your wallpaper" ;; esac
            row item look "Background" "$look" word \
                "Your wallpaper, blurred. Monochrome: it in greys. Your colours: soft light in your theme's colours. Black: a dim glow of your accent."
            row item anim "Moving background" "" "$(onoff "$SDDM_ANIM")" \
                "The background drifts and zooms very slowly. Off: it stays still."
            if ! sddm_wayland_offered; then row text "" "The login screen runs on X11 here (Wayland needs weston, which isn't installed)."
            else row item way "Runs on" "$([ "$SDDM_WAYLAND" = true ] && echo Wayland || echo X11)" word \
                "Wayland is newer and smoother. X11 works on more graphics drivers: pick it if the login screen stays black."; fi
        fi
        if [ "$(hdmi_target)" != none ] && patched_rebuild_possible; then
            row gap
            row head "" "Rebuilds (take a while)"
            row item hdmi "HDMI scaling for TVs" "" "$(onoff "$OPT_HDMI")" \
                "$(T "For a TV that cuts off the edges of the picture: rebuilds {} with Monolith's patch, then Settings → Displays can shrink the picture to fit." "$(hdmi_target)")"
            if [ "$DESKTOP" = niri ]; then
                row item niriextras "niri extras" "" "$(onoff "$OPT_NIRI_EXTRAS")" \
                    "Minimise buttons, windows tiled when dragged to a screen's edge, shown on both screens while dragged across. niri is built from source for them: the first build can take 10 minutes or more."
            fi
        fi
        row btn next "Next" "" primary "On to the packages."
        row btn back "Back" "" plain "Back to the desktop."
        form extras extras "Extras" "What else Monolith sets up. Enter changes the one you're on." || return 1
        case "$UI_PICK" in
            back) return 2 ;;
            quit) return 3 ;;
            pick) case "$UI_ARG" in
                    strata) if [ "$(app_pick files)" = strata ]; then app_set files "$files_other"; else app_set files strata; fi ;;
                    vessel) OPT_VESSEL=$([ "$OPT_VESSEL" = true ] && echo false || echo true); WIZ_PKG_KEY="" ;;
                    wallpapers) WALLPAPERS=$(wiz_next "$WALLPAPERS" random more full none) ;;
                    replace) other_shells_toggle ;;
                    sddm)
                        OPT_SDDM=$([ "$OPT_SDDM" = true ] && echo false || echo true); WIZ_PKG_KEY=""
                        # (what you picked about the other one stays picked)
                        [ "$OPT_SDDM" = true ] && [ -n "$dm" ] && REPLACE_DM=${REPLACE_DM:-true} ;;
                    rdm) REPLACE_DM=$(replace_dm && echo false || echo true) ;;
                    look) SDDM_LOOK_PICKED=true; SDDM_LOOK=$(wiz_next "$SDDM_LOOK" wallpaper mono colours black) ;;
                    anim) SDDM_ANIM_PICKED=true; SDDM_ANIM=$([ "$SDDM_ANIM" = true ] && echo false || echo true) ;;
                    way) SDDM_WAYLAND=$([ "$SDDM_WAYLAND" = true ] && echo false || echo true) ;;
                    hdmi) OPT_HDMI=$([ "$OPT_HDMI" = true ] && echo false || echo true) ;;
                    niriextras) OPT_NIRI_EXTRAS=$([ "$OPT_NIRI_EXTRAS" = true ] && echo false || echo true) ;;
                    next) return 0 ;;
                    back) return 2 ;;
                esac ;;
        esac
    done
}

# the packages Monolith wants with these choices: WIZ_PKGS (still to install first), which are
# missing (WIZ_MISSING) and, on Gentoo, which it prebuilds (WIZ_HASBIN; WIZ_BIN_KNOWN). Worked
# out again only when a choice that changes the list did
WIZ_PKG_KEY=""
declare -A WIZ_MISSING=() WIZ_HASBIN=() WIZ_APP_HERE=()
WIZ_PKGS=()
WIZ_NOPKG=()
WIZ_BIN_KNOWN=false
wiz_pkg_gather() {
    local key="$DESKTOP $OPT_SDDM $SDDM_WAYLAND ${OPT_VESSEL:-false} ${APP_PICK[*]}"
    [ "$key" = "$WIZ_PKG_KEY" ] && return 0
    ui_send busy "Looking at what's installed" || return 1
    local names=() p missing_raw got=()
    mapfile -t names < <(all_target_packages "$PROJECT_ROOT" | awk '!seen[$0]++')
    # (the ones this system has no package for: said on the last page, not counted as to install)
    if declare -f pkg_drop_unavailable >/dev/null; then pkg_drop_unavailable names; WIZ_NOPKG=("${PKG_UNAVAILABLE[@]}"); fi
    missing_raw=$(pm_missing_pkgs "${names[@]}" 2>/dev/null)
    WIZ_MISSING=(); WIZ_HASBIN=(); WIZ_PKGS=(); WIZ_BIN_KNOWN=false
    while IFS= read -r p; do [[ -n "$p" ]] && WIZ_MISSING["$p"]=1; done <<<"$missing_raw"
    for p in "${names[@]}"; do [[ -n "${WIZ_MISSING[$p]:-}" ]] && WIZ_PKGS+=("$p"); done
    for p in "${names[@]}"; do [[ -z "${WIZ_MISSING[$p]:-}" ]] && WIZ_PKGS+=("$p"); done
    if [ "$PM_NAME" = portage ] && declare -f pm_binary_pkgs >/dev/null; then
        ui_send busy "Checking which packages Gentoo prebuilds" || return 1
        mapfile -t got < <(pm_binary_pkgs "${WIZ_PKGS[@]}")
        if [ ${#got[@]} -gt 0 ]; then
            WIZ_BIN_KNOWN=true
            for p in "${got[@]}"; do WIZ_HASBIN["$p"]=1; done
        fi
    fi
    # (which of the apps offered are here already)
    WIZ_APP_HERE=()
    local g o
    for g in "${APP_GROUPS[@]}"; do
        for o in $(app_options "$g"); do app_installed "$g" "$o" && WIZ_APP_HERE["$g;$o"]=1; done
    done
    WIZ_PKG_KEY=$key
}
wiz_no_bin() { [ "$WIZ_BIN_KNOWN" = true ] && [ -z "${WIZ_HASBIN[$1]:-}" ]; }

wiz_packages() {
    wiz_pkg_gather || return 1
    local modes sub p m ok rows=() changed kv g o st S=$'\x1d'
    if [ "$PM_NAME" = portage ]; then
        modes="c=Compile,b=Binary,x=Off"
        sub="The apps Monolith's keys open, one of each, then everything else it installs. Binary: Gentoo's prebuilt package when its version and USE flags match, else compiled. Off: Monolith doesn't install it."
    else
        modes="c=Install,x=Off"
        sub="The apps Monolith's keys open, one of each, then everything else it installs. Off: it isn't installed (what the shell needs can't be turned off)."
    fi
    # the apps, one of each group (None: nothing installed, the key opens the one you have)
    for g in "${APP_GROUPS[@]}"; do
        rows+=("H$S$(app_group_title "$g")$S$(app_group_about "$g")")
        for o in $(app_options "$g") none; do
            if [ "$o" = none ]; then st=-; elif [ -n "${WIZ_APP_HERE[$g;$o]:-}" ]; then st=i; else st=m; fi
            rows+=("A$S$g$S$o$S$([ "$o" = none ] && echo "None" || app_name "$g" "$o")$S$st$S$([ "$(app_pick "$g")" = "$o" ] && echo 1 || echo 0)")
        done
    done
    # the packages, by what they're for (the apps' own are their picks above)
    pkg_groups_prepare
    local -A by=()
    for p in "${WIZ_PKGS[@]}"; do pkg_group_r "$p"; [ "$REPLY" = apps ] || by[$REPLY]+="$p "; done
    for g in "${PKG_GROUPS[@]}"; do
        [ -n "${by[$g]:-}" ] || continue
        rows+=("H$S$(pkg_group_title "$g")$S$(pkg_group_about "$g")")
        for p in ${by[$g]}; do
            pick_of_r "$p"; m=$REPLY
            wiz_no_bin "$p" && [ "$m" = b ] && m=c
            if pkg_needed "$p"; then ok="!"
            elif [ "$PM_NAME" = portage ]; then ok="cbx"; wiz_no_bin "$p" && ok="cx"
            else ok="cx"; [ "$m" = b ] && m=c; fi
            rows+=("P$S$p$S$([ -n "${WIZ_MISSING[$p]:-}" ] && echo m || echo i)$S$m$S$ok")
        done
    done
    ui_send pkgs "Packages" "$sub" "$modes" "${rows[@]}" || return 1
    changed=$UI_ARG
    if [ -n "$changed" ] && [ "$UI_PICK" != quit ]; then
        local IFS=$'\x1d' apps_changed=false
        for kv in $changed; do
            p=${kv%%=*}; m=${kv##*=}
            # (an app picked: "@group=option")
            if [ "${p:0:1}" = @ ]; then app_set "${p:1}" "$m"; apps_changed=true; continue; fi
            pkg_needed "$p" && continue
            case $m in c|b|x) PKG_PICK["$p"]=$m ;; esac
        done
        unset IFS
        # (kept in memory: install.sh saves them once you've said Install)
        # (other apps: their packages and helpers change, the page is made again from them)
        if [ "$apps_changed" = true ] && [ "$UI_PICK" = done ]; then WIZ_PKG_KEY=""; fi
    fi
    case "$UI_PICK" in done) return 0 ;; back) return 2 ;; quit) return 3 ;; esac
    return 0
}

wiz_review() {
    wiz_pkg_gather || return 1
    local p m n_new=0 n_here=0 n_off=0 dname label g o
    pkg_groups_prepare
    for p in "${WIZ_PKGS[@]}"; do
        # (the apps' own packages: counted below as the app picked, as the Packages page counts
        # them. Counted one by one here, the two pages gave different numbers: 19 to install
        # there, 17 here)
        pkg_group_r "$p"; [ "$REPLY" = apps ] && continue
        pick_of_r "$p"; m=$REPLY
        if [ "$m" = x ] && ! pkg_needed "$p"; then n_off=$(( n_off + 1 ))
        elif [ -n "${WIZ_MISSING[$p]:-}" ]; then n_new=$(( n_new + 1 ))
        else n_here=$(( n_here + 1 )); fi
    done
    for g in "${APP_GROUPS[@]}"; do
        o=$(app_pick "$g"); [ "$o" = none ] && continue
        if [ -n "${WIZ_APP_HERE[$g;$o]:-}" ]; then n_here=$(( n_here + 1 )); else n_new=$(( n_new + 1 )); fi
    done
    dname="$(compositor_name)"
    case "$WIZ_MODE" in update) label="Update" ;; reinstall) label="Reinstall" ;; *) label="Install" ;; esac
    while true; do
        rows_reset
        row kv "" "Monolith" "$TARGET_VERSION ($TARGET_COMMIT)"
        if compositor_present; then row kv "" "Desktop" "$dname"
        else row kv "" "Desktop" "$(T "{} (will be installed)" "$dname")" warn; fi
        if [ "$DESKTOP" = sway ]; then row kv "" "Keybinds" "$([ "$SWAY_KEYS" = monolith ] && echo "Monolith's" || echo "Keep mine")"; fi
        if [ "$DESKTOP" = driftwm ]; then row kv "" "Keybinds" "$([ "$DRIFT_KEYS" = monolith ] && echo "Monolith's" || echo "DriftWM's")"; fi
        if [ "$DESKTOP" = umbriel ]; then row kv "" "Keybinds" "$([ "$UMB_KEYS" = monolith ] && echo "Monolith's" || echo "Umbriel's")"; fi
        if [ "$DESKTOP" = hyprland ]; then row kv "" "Keybinds" "$([ "$HYPR_KEYS" = monolith ] && echo "Monolith's" || echo "Keep mine")"
        elif [ "$DESKTOP" = niri ]; then row kv "" "niri config" "$([ "$NIRI_MODE" = replace ] && echo "Monolith's" || echo "Keep mine")"; fi
        row kv "" "Packages" "$(T "{} to install, {} here already, {} off" "$n_new" "$n_here" "$n_off")"
        local g
        for g in "${APP_GROUPS[@]}"; do row kv "" "$(app_group_title "$g")" "$(app_name "$g" "$(app_pick "$g")")"; done
        if [ "$OPT_SDDM" = true ]; then
            local look
            case "$SDDM_LOOK" in mono) look="Monochrome" ;; colours) look="Your colours" ;; black) look="Black" ;; *) look="Your wallpaper" ;; esac
            row kv "" "Login screen" "$(T "{}, on {}" "$look" "$(sddm_way_planned)")"
            [ -n "$OTHER_DMS" ] && row kv "" "$(T "Turn off {}" "$(other_dms_named)")" "$(replace_dm && echo Yes || echo No)"
        elif ! sddm_offered; then row kv "" "Login screen" "The first text console"
        else row kv "" "Login screen" "Off"; fi
        [ "${OPT_VESSEL:-false}" = true ] && row kv "" "Vessel" "On"
        row kv "" "Wallpapers" "$(wp_name)"
        [ -n "${OTHER_SHELLS_FOUND:-}" ] && row kv "" "Other shells" "$([ "$OPT_REPLACE_SHELLS" = true ] && echo Remove || echo Keep)"
        [ "$(hdmi_target)" != none ] && [ "$OPT_HDMI" = true ] && row kv "" "HDMI scaling for TVs" "On"
        [ "$DESKTOP" = niri ] && [ "$OPT_NIRI_EXTRAS" = true ] && row kv "" "niri extras" "On"
        row gap
        if [ "$WIZ_MODE" = reinstall ]; then
            row warn "" "Reinstall: your Monolith settings are backed up, then made fresh."
        elif [ "$WIZ_MODE" = update ]; then
            row good "" "Your settings stay as they are."
        fi
        if [ ${#WIZ_NOPKG[@]} -gt 0 ]; then
            local nopkg; nopkg="$(printf '%s, ' "${WIZ_NOPKG[@]}")"
            row text "" "$(T "Not packaged for {}, so left out: {}. What uses them isn't there or works in a simpler way." "${OS_NAME:-this system}" "${nopkg%, }")"
            [[ " ${WIZ_NOPKG[*]} " == *" matugen "* ]] && row text "" "Without matugen, Monolith makes the colours from your wallpaper itself."
        fi
        row text "" "It asks for your password once, to install packages. Then it runs by itself."
        row btn install "$label" "" primary "Start now."
        row btn back "Back" "" plain "Change something first."
        form review review "Ready" "This is what happens when you go on." || return 1
        case "$UI_PICK" in
            back) return 2 ;;
            quit) return 3 ;;
            pick) case "$UI_ARG" in
                    back) return 2 ;;
                    install)
                        wiz_password; case $? in 0) return 0 ;; 1) return 1 ;; 3) return 3 ;; esac ;;
                esac ;;
        esac
    done
}

# the password, asked on a page of its own and checked there (sudo -S -v): 0 it's in (or none is
# needed), 2 back, 3 leave, 1 the display is gone
wiz_password() {
    [ "$(id -u)" -ne 0 ] && command -v sudo >/dev/null 2>&1 || return 0
    sudo -n true 2>/dev/null && return 0
    [ "$WIZ_PW_PLAIN" = true ] && return 0
    local title="Your password" text="Monolith needs it once, to install its packages and set up the login screen. It goes to sudo and nowhere else."
    # (openSUSE's sudo asks for root's (#68))
    if declare -F pm_sudo_asks_root >/dev/null && pm_sudo_asks_root; then
        title="Root's password"
        text="On openSUSE, sudo asks for root's password (yours, if you've changed that). Monolith needs it once, to install its packages and set up the login screen. It goes to sudo and nowhere else."
    fi
    ui_send auth "$title" "$text" || return 1
    # (plain: this sudo can't be asked from a page; the terminal asks, install.sh)
    case "$UI_PICK" in ok) return 0 ;; plain) WIZ_PW_PLAIN=true; return 0 ;; quit) return 3 ;; *) return 2 ;; esac
}

# The wizard: 0 with every choice made (install.sh goes on), 1 when the display is gone (the plain
# menu takes over); leaving closes the installer here
wizard_run() {
    local pages=(lang welcome desktop extras packages review) i=0 quick=false
    while (( i < ${#pages[@]} )); do
        "wiz_${pages[$i]}"
        case $? in
            0) i=$(( i + 1 )); [ "${pages[$i]:-}" = review ] || quick=false ;;
            2) if [ "$quick" = true ]; then i=1; quick=false; elif (( i > 0 )); then i=$(( i - 1 )); fi ;;
            4) i=5; quick=true ;;
            3) if wiz_leave "${pages[$i]}"; then wizard_stop; early_said; exit 0; fi
               [ "$WIZ_ON" = true ] || return 1 ;;
            *) return 1 ;;
        esac
    done
    ui_send busy "Starting" || return 1
    return 0
}

# --- while it installs, and after --------------------------------------------------------------
# what the finish page says: DONE_KIND (text, warn, good) and DONE_TEXT (T sentences), the same
# for the full-screen page and the plain one
completion_msgs() {
    DONE_KIND=(); DONE_TEXT=()
    local k
    msg() { DONE_KIND+=("$1"); DONE_TEXT+=("$2"); }
    # (running on the desktop that was set up, or on the one you're logged in to now: STARTED_ON)
    local started=false here=""
    if [ "$MONOLITH_STARTED" = true ]; then
        if [ "${STARTED_ON:-$DESKTOP}" = "$DESKTOP" ]; then started=true
        else here=$(DESKTOP=$STARTED_ON; compositor_name); fi
    fi
    if [ ${#FAILED_PKGS[@]} -gt 0 ]; then
        msg warn "$(T "These packages failed to install: {}" "${FAILED_PKGS[*]}")"
    fi
    for k in "${INSTALL_WARNINGS[@]}"; do msg warn "$k"; done
    # (a desktop that's here, but whose config couldn't be made or was refused: why is in the warnings
    # above. One that isn't installed has its own words below)
    local unset_here=false again
    for k in "${SETUP_FAILED[@]}"; do
        (DESKTOP=$k; compositor_present) || continue
        [ "$k" = niri ] && again="monolith install" || again="monolith $k on"
        msg warn "$(T "Monolith couldn't be set up on {} (what went wrong is above). To try again: {}" "$(DESKTOP=$k; compositor_name)" "$again")"
        [ "$k" = "$DESKTOP" ] && unset_here=true
    done
    [ -n "$here" ] && msg good "$(T "Monolith is running again here, on {}." "$here")"
    [ -n "${SETTINGS_BACKUP:-}" ] && msg text "$(T "Your settings from before are in {}. To have them back: Settings → Profiles → Bring back from a file, and pick next.json there." "${SETTINGS_BACKUP/#$HOME/\~}")"
    if [ "$UPDATE_ONLY" = true ]; then
        msg text "A restart makes sure everything (keybinds, login screen, services) uses the new version."
    elif [ "$unset_here" = true ]; then :
    elif [ "$DESKTOP" = bedrock ] && [ "$started" = true ]; then
        msg good "Monolith is running again on Bedrock, updated."
        msg text "A new Bedrock (when there is one) starts at your next login."
    elif [ "$DESKTOP" = bedrock ]; then
        # (not on the login screen: bedrock_install has said so, in the warnings above)
        if bedrock_present && ! bedrock_login_ok; then :
        elif bedrock_present; then
            msg text "Log out and pick Bedrock on the login screen: it starts Monolith by itself."
            msg text "Super+Alt+P switches its layout: Tiling, Hyprland-style or Drift. Your other desktops are still on the login screen."
        else
            msg warn "Bedrock couldn't be downloaded or built (what went wrong is in the install log). Run the installer again, or pick another desktop."
        fi
    elif [ "$DESKTOP" = sway ] && [ "$started" = true ]; then
        msg good "Monolith is running again on sway, updated."
        msg text "Your keys are in the welcome tour (monolith welcome). \`monolith sway off\` takes Monolith's part out of your sway config."
    elif [ "$DESKTOP" = sway ]; then
        if command -v sway >/dev/null 2>&1; then
            msg text "Log out and pick sway on the login screen: Monolith starts there."
            msg text "Your sway config stays yours: Monolith's part is one line at its end. \`monolith sway off\` takes it out."
        else
            msg warn "sway isn't installed (it couldn't be installed from your distribution's packages). Install sway, then run \`monolith sway on\`."
        fi
    elif [ "$DESKTOP" = umbriel ] && [ "$started" = true ]; then
        msg good "Monolith is running again on Umbriel, updated."
        msg text "Your keys are in the welcome tour (monolith welcome). \`monolith umbriel off\` puts your old config back."
    elif [ "$DESKTOP" = umbriel ]; then
        if command -v umbriel >/dev/null 2>&1; then
            msg text "Log out and pick Umbriel on the login screen: Monolith starts there."
            msg text "Your Umbriel config is now ~/.config/umbriel/monolith/my-config.toml: edit that one. \`monolith umbriel off\` undoes the switch."
        else
            msg warn "Umbriel isn't installed (it couldn't be installed). Install Umbriel, then run \`monolith umbriel on\`."
        fi
    elif [ "$DESKTOP" = driftwm ] && [ "$started" = true ]; then
        msg good "Monolith is running again on DriftWM, updated."
        msg text "Your keys are in the welcome tour (monolith welcome). \`monolith driftwm off\` puts your old config back."
    elif [ "$DESKTOP" = driftwm ]; then
        if command -v driftwm >/dev/null 2>&1 && ! wm_src_partial driftwm; then
            msg text "Log out and pick DriftWM on the login screen: Monolith starts there."
            msg text "Your DriftWM config is now ~/.config/driftwm/monolith/my-config.toml: edit that one. \`monolith driftwm off\` undoes the switch."
        else
            msg warn "DriftWM isn't installed (it couldn't be installed). Install DriftWM, then run \`monolith driftwm on\`."
        fi
    elif [ "$DESKTOP" = mango ] && [ "$started" = true ]; then
        msg good "Monolith is running again on mango, updated."
        msg text "Your keys are in the welcome tour (monolith welcome). \`monolith mango off\` puts your old config back."
    elif [ "$DESKTOP" = mango ]; then
        if command -v mango >/dev/null 2>&1; then
            msg text "Log out and pick Mango on the login screen: Monolith starts there, with the same keys as on niri."
            msg text "Your own keys go in ~/.config/mango/monolith/my-keys.conf. \`monolith mango off\` undoes the switch."
        else
            msg warn "mango isn't installed (it couldn't be installed from your distribution's packages). Install mango (mangowm), then run \`monolith mango on\`."
        fi
    elif [ "$DESKTOP" = hyprland ] && [ "$started" = true ]; then
        msg good "Monolith is running again on Hyprland, updated."
        msg text "Your keys are in the welcome tour (monolith welcome). \`monolith hyprland off\` puts your old config back."
    elif [ "$DESKTOP" = hyprland ]; then
        msg text "Log out of Hyprland and back in: Monolith starts there instead of your old shell."
        msg text "Your keys are in the welcome tour (monolith welcome). \`monolith hyprland off\` undoes the switch."
    elif [ "$PM_NAME" = pkg ] && [ "$started" != true ]; then
        # (OpenBSD: no login screen; and seatd's group counts from the next login)
        msg text "Log out, log in again on the text console and run \`monolith session\` to start the desktop."
        msg text "Super+Space opens the hub: search, settings and everything else."
    elif [ "$started" = true ]; then
        msg good "Monolith is running now. Next time you log in, pick niri for Monolith's keybinds and layout."
        msg text "Super+Space opens the hub: search, settings and everything else."
    else
        msg text "Log in to niri and Monolith starts by itself."
        msg text "Super+Space opens the hub: search, settings and everything else."
    fi
    # (FreeBSD: the login screen is X11's, and may not come up on a new graphics card; the text
    # console always does)
    if [ "${PM_NAME:-}" = fbsd ]; then
        msg text "From the text console: log in and run \`monolith session\`. It lists the desktops installed here to pick from (Enter starts the one you used last)."
    fi
    # niri chosen, Hyprland here too: Hyprland is left as it was (its own default config)
    if [ "$UPDATE_ONLY" != true ] && [ "$DESKTOP" = niri ] && hypr_present && ! hypr_switched; then
        msg text "Monolith is set up on niri only. Hyprland is left as it was, so logging in to it shows Hyprland's own default config. To use Monolith there too: \`monolith hyprland on\` (it backs up ~/.config/hypr first)."
    fi
    # niri can't draw without a GPU: a black screen at login (a VM without 3D acceleration)
    if [ "$DESKTOP" = niri ] && ! gpu_node_here; then
        if vm_here; then
            msg warn "This virtual machine has no 3D acceleration: niri needs it, and logging in to niri shows a black screen without it. Turn on 3D acceleration in the VM's settings (GNOME Boxes: Preferences → 3D acceleration; VirtualBox: Display → Enable 3D acceleration; virt-manager: Video Virtio with 3D, OpenGL display), then restart the VM."
        else
            msg warn "No graphics driver found (nothing in /dev/dri): niri needs one, and logging in to niri shows a black screen without it. Install your GPU's driver, then restart."
        fi
    elif [ "$DESKTOP" = niri ] && vm_here; then
        msg text "In a virtual machine: if niri shows a black screen, turn on 3D acceleration in the VM's settings."
    fi
    [ "$UPDATE_ONLY" = true ] || msg text "Run \`monolith install\` any time to update or change these choices."
    unset -f msg
}

# the finish page in the full-screen display: 0 with DONE_PICK later or reboot; 1 when it couldn't
wizard_done() {
    [ "$WIZ_ON" = true ] || return 1
    completion_msgs
    local i title sub
    if [ "$UPDATE_ONLY" = true ]; then title="Monolith is up to date"; else title="Monolith is installed"; fi
    sub="$TARGET_VERSION ($TARGET_COMMIT)"
    ui_send endprogress || return 1
    rows_reset
    for i in "${!DONE_TEXT[@]}"; do row "${DONE_KIND[$i]}" "" "${DONE_TEXT[$i]}"; row gap; done
    row btn later "Later" "" primary "Close the installer and keep going. Restart whenever you like."
    row btn reboot "Restart now" "" plain "Restart the computer now, so everything starts with the new version."
    while true; do
        form done done "$title" "$sub" "cursor=later" || return 1
        case "$UI_PICK" in
            pick) case "$UI_ARG" in later|reboot) DONE_PICK=$UI_ARG; return 0 ;; esac ;;
            quit) DONE_PICK=later; return 0 ;;
        esac
    done
}

# the install stopped: said on a page (the lines given), closed with a key; then the plain text
wizard_failed() {
    [ "$WIZ_ON" = true ] || return 1
    ui_send endprogress fail || return 1
    rows_reset
    local l
    for l in "$@"; do row warn "" "$l"; row gap; done
    row btn close "Close" "" primary "Close the installer."
    form failed done "Monolith wasn't installed" "" || return 1
    return 0
}

# the language picked, into Monolith's settings (general.language): the shell speaks it from its
# first start. Only when one was picked here, or the settings have none yet
wizard_save_language() {
    [ -n "$INSTALL_LANG" ] || return 0
    command -v python3 >/dev/null 2>&1 || return 0
    local f="$HOME/.config/monolith/next.json"
    mkdir -p "$(dirname "$f")"
    python3 - "$f" "$INSTALL_LANG" "$LANG_PICKED" <<'PY' || { [ $? = 3 ] && next_json_unreadable; true; }
import json, os, sys
path, lang, picked = sys.argv[1:4]
try:
    data = json.load(open(path))
except FileNotFoundError:
    data = {}
except (OSError, ValueError):
    data = None
if not isinstance(data, dict):
    sys.exit(3)  # (can't be read: left as it is, and said)
general = data.get("general") if isinstance(data.get("general"), dict) else {}
if picked == "true" or "language" not in general:
    # (English on a system in English: left to follow the system, as the shell's own default)
    if not (picked != "true" and lang == "en"):
        general["language"] = lang
        data["general"] = general
        tmp = path + ".tmp"
        with open(tmp, "w") as f:
            json.dump(data, f, indent=2)
            f.write("\n")
        os.replace(tmp, path)
PY
}
