#!/usr/bin/env bash
# Installer UI: a rounded panel in the middle of the screen (the main menu, the login screen's,
# the packages), the install steps, the finish screen.
shopt -s extglob

RESET=$'\e[0m'
BOLD=$'\e[1m'
DIM=$'\e[2m'
C_CYAN=$'\e[36m'
C_GREEN=$'\e[32m'
C_YELLOW=$'\e[33m'
C_RED=$'\e[31m'

# --- effects ---------------------------------------------------------------------------------
# Animations only in a real terminal (not piped, not the --update notification run);
# MONOLITH_NO_ANIM=1 turns them off. Gradients use 24-bit colour when the terminal has it.
ANIM=false
[ -t 1 ] && [ "${TERM:-dumb}" != dumb ] && [ -z "${MONOLITH_NO_ANIM:-}" ] && ANIM=true
TRUECOLOR=false
case "${COLORTERM:-}" in truecolor|24bit) TRUECOLOR=true ;; esac
case "${TERM:-}" in *kitty*|*alacritty*|*foot*|*wezterm*|*ghostty*) TRUECOLOR=true ;; esac
# the gradient: pink -> violet -> cyan
GRAD=(255 140 220  190 140 255  110 200 255)
BANNER_SHOWN=false

nap() { [ "$ANIM" = true ] && sleep "$1"; return 0; }
# the gradient's colour at position i of n, as an escape in $GA (cyan without 24-bit colour);
# grad_at prints it. No subshells in the loops: the logo sweep draws thousands of these.
grad_set() {
    local i=$1 n=$2
    [ "$TRUECOLOR" = true ] || { GA=$C_CYAN; return; }
    [ "$n" -le 1 ] && n=2
    local t=$(( i * 2000 / (n - 1) ))        # 0..2000 over the two halves
    local k=0; [ "$t" -gt 1000 ] && { k=3; t=$(( t - 1000 )); }
    GA=$'\e'"[38;2;$(( GRAD[k] + (GRAD[k+3] - GRAD[k]) * t / 1000 ));$(( GRAD[k+1] + (GRAD[k+4] - GRAD[k+1]) * t / 1000 ));$(( GRAD[k+2] + (GRAD[k+5] - GRAD[k+2]) * t / 1000 ))m"
}
grad_at() { grad_set "$1" "$2"; printf '%s' "$GA"; }
# a line of text in the gradient, in $GL (only the first `upto` characters); grad_line prints it
grad_build() {
    local text=$1 upto=${2:-999999} i n=${#1}
    GL=""
    for (( i = 0; i < n && i < upto; i++ )); do
        grad_set "$i" "$n"; GL+="$GA${text:i:1}"
    done
    GL+=$RESET
}
grad_line() { grad_build "$@"; printf '%s' "$GL"; }
# a full-width rule in the gradient
grad_rule() {
    local w=${1:-80} ch=${2:-─} line="" i
    for (( i = 0; i < w; i++ )); do line+="$ch"; done
    grad_line "$line"
}

# the panel's colours (plainer without 24-bit colour)
if [ "$TRUECOLOR" = true ]; then
    T_BORDER=$'\e[38;2;118;98;160m'
    T_ACC=$'\e[38;2;255;150;225m'
    T_ACC2=$'\e[38;2;150;200;255m'
    T_SEL=$'\e[48;2;62;44;84m'
    T_ON=$'\e[38;2;140;230;160m'
    T_HEAD=$'\e[38;2;175;150;220m'
    T_BTN=$'\e[48;2;44;38;60m'
else
    T_BORDER=$DIM; T_ACC=$C_CYAN; T_ACC2=$C_CYAN; T_SEL=$'\e[7m'; T_ON=$C_GREEN; T_HEAD=$C_CYAN; T_BTN=""
fi

IS_REINSTALL=false
NIRI_MODE=replace
WALLPAPERS=random

OPT_SDDM=true
# another login screen theme is set up already (e.g. Serpantinum's): leave it unless asked
if declare -f sddm_theme_winner >/dev/null; then
    _sddm_theme="$(sddm_theme_winner)"; _sddm_theme="${_sddm_theme#*	}"
    # (but not Ryoku's left over Monolith's, or by a Ryoku that's gone: that one gives way)
    [ -n "$_sddm_theme" ] && [ "$_sddm_theme" != monolith ] && ! { declare -F sddm_ryoku_left >/dev/null && sddm_ryoku_left; } && OPT_SDDM=false
    unset _sddm_theme
fi
# (OpenBSD has no sddm: the desktop starts from the console, `monolith session`)
[ "${PM_NAME:-}" = pkg ] && OPT_SDDM=false
# (true or false once you've picked; until then sddm.sh's replace_dm decides)
REPLACE_DM=""
SDDM_WAYLAND="$PM_SDDM_WAYLAND_DEFAULT"
# the login screen's background (sddm.sh: sddm_save_look): your wallpaper, monochrome, your colours
# or black, moving or still. As set before, on an update
# (read once more by install.sh after python3 is there: without it these are the defaults)
SDDM_LOOK=wallpaper
SDDM_ANIM=true
declare -f sddm_look_load >/dev/null && sddm_look_load

# An update keeps what is there: your niri config, the login screen, other shells, the wallpapers.
# The same for `monolith install --update`, the wizard's Update button and the plain menu of an
# installed Monolith (where each can still be changed). `update_plan off` puts back what was chosen
# before it (Change the setup, picked after Update)
UPDATE_PLAN=()
update_plan() {
    IS_REINSTALL=false
    if [ "$1" = on ]; then
        [ ${#UPDATE_PLAN[@]} -gt 0 ] || UPDATE_PLAN=("$NIRI_MODE" "$OPT_SDDM" "$WALLPAPERS" "$OPT_REPLACE_SHELLS" "$REPLACE_DM")
        NIRI_MODE=keep OPT_SDDM=false WALLPAPERS=none OPT_REPLACE_SHELLS=false REPLACE_DM=false
    elif [ ${#UPDATE_PLAN[@]} -gt 0 ]; then
        NIRI_MODE=${UPDATE_PLAN[0]} OPT_SDDM=${UPDATE_PLAN[1]} WALLPAPERS=${UPDATE_PLAN[2]} OPT_REPLACE_SHELLS=${UPDATE_PLAN[3]} REPLACE_DM=${UPDATE_PLAN[4]}
        UPDATE_PLAN=()
    fi
}

# Monolith is here already: its choices start from what's set up, not from a first install's. "Change
# the setup" for one thing gave niri Monolith's config again, put a login screen moved to X11 back on
# Wayland and set one up for who had none. A reinstall starts from scratch (setup_fresh)
SETUP_FRESH=()
setup_kept() {
    [ "$INSTALL_STATE" = current ] || return 0
    SETUP_FRESH=("$NIRI_MODE" "$OPT_SDDM" "$WALLPAPERS" "$SDDM_WAYLAND")
    WALLPAPERS=none
    ! grep -qs monolith "$NIRI_DIR/config.kdl" "$NIRI_DIR/config/keybinds.kdl" || NIRI_MODE=keep
    sddm_theme_active || sddm_ryoku_left || OPT_SDDM=false
    case "$(sed -n 's/^DisplayServer=//p' "$SDDM_ETC/sddm.conf.d/10-monolith.conf" 2>/dev/null | tail -n 1)" in
        x11*) SDDM_WAYLAND=false ;;
        wayland) SDDM_WAYLAND=true ;;
    esac
}
setup_fresh() {
    [ ${#SETUP_FRESH[@]} -gt 0 ] || return 0
    NIRI_MODE=${SETUP_FRESH[0]} OPT_SDDM=${SETUP_FRESH[1]} WALLPAPERS=${SETUP_FRESH[2]} SDDM_WAYLAND=${SETUP_FRESH[3]}
}

USER_NAME="${USER:-$(whoami)}"
OS_NAME=$(grep '^PRETTY_NAME=' "${OS_RELEASE:-/etc/os-release}" 2>/dev/null | cut -d= -f2 | tr -d "\"'")
# (a BSD has no os-release, /proc/cpuinfo or lspci: its name and release, sysctl's hw.model, and
# the graphics driver's line from the boot messages)
[[ -z "$OS_NAME" ]] && { [ "$(uname -s)" = Linux ] && OS_NAME="Linux" || OS_NAME="$(uname -s) $(uname -r)"; }
CPU_INFO=$(grep -m 1 'model name' /proc/cpuinfo 2>/dev/null | cut -d: -f2 | xargs || true)
[[ -z "$CPU_INFO" ]] && CPU_INFO=$(sysctl -n hw.model 2>/dev/null | xargs || true)
[[ -z "$CPU_INFO" ]] && CPU_INFO="unknown"
GPU_INFO=$(lspci -nn 2>/dev/null | grep -iE 'vga|3d|display' | head -1 | cut -d: -f3 | sed -E 's/ \(rev [0-9a-f]+\)//g; s/\[[0-9a-f:]+\]//g' | xargs)
[[ -z "$GPU_INFO" ]] && GPU_INFO=$( { cat /var/run/dmesg.boot 2>/dev/null || dmesg 2>/dev/null; } | grep -m 1 -E '^(inteldrm|amdgpu|radeondrm|drm)[0-9]+ at .*"' | sed -E 's/^[^"]*"([^"]*)".*/\1/')
[[ -z "$GPU_INFO" ]] && GPU_INFO="unknown"

# --- the screen ------------------------------------------------------------------------------
# The menus draw on the terminal's other screen, so what was there before is back afterwards
TUI_ON=false
tui_begin() {
    [ "$TUI_ON" = true ] && return 0
    PANEL_KEY=""
    printf '\e[?1049h\e[?25l\e[?7l'
    stty -echo 2>/dev/null || true
    TUI_ON=true
}
tui_end() {
    [ "$TUI_ON" = true ] || return 0
    printf '\e[2J\e[H\e[?1049l'
    TUI_ON=false
}
cleanup_terminal() {
    # (the install stopped halfway, an error or Ctrl+C: its last lines, and where the rest is)
    local stopped=$PROG_ON
    progress_end
    declare -f wizard_stop >/dev/null && wizard_stop
    tui_end
    printf "\e[?25h\e[?7h" 2>/dev/null || true
    stty echo icanon 2>/dev/null || true
    if [ "$stopped" = true ]; then
        printf '\n%s%sThe install stopped.%s The last of what it did:\n\n' "$BOLD" "$C_RED" "$RESET"
        log_tail 20 | sed 's/^/  /'
        printf '\n%sEverything it printed: %s%s\n' "$DIM" "$PROG_LOG" "$RESET"
        # (stopped after the shell was: it's back, the desktop isn't left without one)
        if [ "${SHELL_WAS_RUNNING:-false}" = true ] && [ "${MONOLITH_STARTED:-false}" != true ] && declare -f shell_back >/dev/null && ! native_running; then
            SHELL_WAS_RUNNING=false
            shell_back >/dev/null 2>&1 || printf '\n%s\n' "Monolith's shell was stopped for this. Start it again with: monolith start"
        fi
    fi
}
trap 'cleanup_terminal; pm_cleanup' EXIT
trap 'cleanup_terminal; exit 130' INT TERM

# the terminal's size, in $TR rows and $TC columns
term_size() {
    local s
    s=$(stty size 2>/dev/null </dev/tty)
    TR=${s%% *}; TC=${s##* }
    [[ "$TR" =~ ^[0-9]+$ ]] || TR=24
    [[ "$TC" =~ ^[0-9]+$ ]] || TC=80
}
# a text without its colour codes ($SP). (A loop over them, not ${1//pattern/}: an extglob
# substitution took half a second on a gradient line, a code before every letter, and the finish
# screen measures one on every key, so moving between its buttons lagged)
strip_sgr() {
    local s=$1 out=""
    while [[ $s == *$'\e['* ]]; do
        out+=${s%%$'\e['*}; s=${s#*$'\e['}
        if [[ $s =~ ^[0-9\;]*m ]]; then s=${s:${#BASH_REMATCH}}; else out+=$'\e['; fi
    done
    SP=$out$s
}
# how wide a text is on screen ($VL), its colours not counted
vlen() { strip_sgr "$1"; VL=${#SP}; }
# a text made exactly `w` wide ($FT): padded with spaces, or cut with … when it's longer
fit() {
    local text=$1 w=$2
    vlen "$text"
    if (( VL <= w )); then
        printf -v FT '%s%*s' "$text" $(( w - VL )) ''
    else
        strip_sgr "$text"
        FT="${SP:0:$(( w - 1 ))}…"
    fi
}
# a text in lines at most `w` wide (plain text), in the array WRAP
wrap() {
    local text=$1 w=$2 line="" word n=0 v
    WRAP=()
    # (lengths without colour codes: a bold word is no wider on screen)
    for word in $text; do
        v=${word//$'\e'\[*([0-9;])m/}
        if [ -z "$line" ]; then line=$word; n=${#v}
        elif (( n + 1 + ${#v} <= w )); then line+=" $word"; n=$(( n + 1 + ${#v} ))
        else WRAP+=("$line"); line=$word; n=${#v}; fi
    done
    [ -n "$line" ] && WRAP+=("$line")
}
rule_of() { local n=$1 ch=${2:-─} out="" i; for (( i = 0; i < n; i++ )); do out+=$ch; done; printf '%s' "$out"; }

MONO_LOGO=(
" ███╗   ███╗ ██████╗ ███╗   ██╗ ██████╗ ██╗     ██╗████████╗██╗  ██╗"
" ████╗ ████║██╔═══██╗████╗  ██║██╔═══██╗██║     ██║╚══██╔══╝██║  ██║"
" ██╔████╔██║██║   ██║██╔██╗ ██║██║   ██║██║     ██║   ██║   ███████║"
" ██║╚██╔╝██║██║   ██║██║╚██╗██║██║   ██║██║     ██║   ██║   ██╔══██║"
" ██║ ╚═╝ ██║╚██████╔╝██║ ╚████║╚██████╔╝███████╗██║   ██║   ██║  ██║"
" ╚═╝     ╚═╝ ╚═════╝ ╚═╝  ╚═══╝ ╚═════╝ ╚══════╝╚═╝   ╚═╝   ╚═╝  ╚═╝"
)

# The panel: the lines in PL inside a rounded box, `title` in its top edge and `hint` in its
# bottom one, `w` wide, in the middle of the screen; the logo above it when there's room.
panel_draw() {
    local title=$1 hint=$2 w=$3 i
    term_size
    (( w > TC - 2 )) && w=$(( TC - 2 ))
    (( w < 40 )) && w=40
    local inner=$(( w - 4 )) h=$(( ${#PL[@]} + 2 ))
    local logo=false lw=${#MONO_LOGO[0]}
    (( TR >= h + 9 && TC >= lw + 2 )) && logo=true
    local total=$h; [ "$logo" = true ] && total=$(( h + 8 ))
    local top=$(( (TR - total) / 2 + 1 )); (( top < 1 )) && top=1
    local left=$(( (TC - w) / 2 + 1 )); (( left < 1 )) && left=1
    # the screen cleared only when the panel's size or place changed: redrawn over itself
    # otherwise (the install's panel is drawn several times a second), in one synchronised update
    local buf=$'\e[?2026h' key="$TR $TC $w $h $title"
    [ "$key" != "$PANEL_KEY" ] && buf+=$'\e[2J'
    PANEL_KEY=$key
    if [ "$logo" = true ]; then
        local ll=$(( (TC - lw) / 2 + 1 )) r=$top l
        # (the logo's colours worked out once: letter by letter it was half a second of every
        # redraw, so each arrow key on a menu took that long to move the highlight)
        if [ "${LOGO_GL_TC:-}" != "$TRUECOLOR" ] || [ ${#LOGO_GL[@]} -eq 0 ]; then
            LOGO_GL=()
            for l in "${MONO_LOGO[@]}"; do grad_build "$l"; LOGO_GL+=("$GL"); done
            LOGO_GL_TC=$TRUECOLOR
        fi
        for l in "${LOGO_GL[@]}"; do
            buf+=$'\e['"${r};${ll}H${BOLD}${l}"; r=$(( r + 1 ))
        done
        local tag="Pick your distro. Pick your window manager. Keep your desktop :3"
        # (a terminal too narrow for it: left out, not wrapped into the menu under it)
        (( ${#tag} + 2 <= TC )) && buf+=$'\e['"$(( r + 1 ));$(( (TC - ${#tag}) / 2 + 1 ))H${DIM}${tag}${RESET}"
        top=$(( top + 8 ))
    fi
    # the top edge, with its title
    vlen "$title"
    local tl=$VL
    buf+=$'\e['"${top};${left}H${T_BORDER}╭─${RESET} ${BOLD}${T_ACC}${title}${RESET} ${T_BORDER}$(rule_of $(( w - tl - 5 )))╮${RESET}"
    for (( i = 0; i < ${#PL[@]}; i++ )); do
        fit "${PL[$i]}" "$inner"
        buf+=$'\e['"$(( top + 1 + i ));${left}H${T_BORDER}│${RESET} ${FT}${RESET} ${T_BORDER}│${RESET}"
    done
    # the bottom edge, with what the keys do
    vlen "$hint"
    local hl=$VL
    (( hl > w - 6 )) && { hint=""; hl=0; }
    buf+=$'\e['"$(( top + h - 1 ));${left}H${T_BORDER}╰$(rule_of $(( w - hl - 5 ))) ${RESET}${DIM}${hint}${RESET} ${T_BORDER}─╯${RESET}"
    printf '%s\e[?2026l' "$buf"
}

# --- a menu ----------------------------------------------------------------------------------
# Its rows, set by the screen that shows it:
#   MK  kind: head (a heading), item (a choice, its value on the right), btn (a button along the
#       bottom), text (a line of information), gap (an empty line)
#   ML  label   MV  value (items)   MD  what it does (shown under the menu for the one you're on)
#   MA  its action (what the menu returns in $MENU_PICK)
# menu_show TITLE WIDTH: draws it with MENU_CUR on, reads one key; the pick in MENU_PICK ("" if
# none yet), "exit" for q / Esc
menu_reset() { MK=(); ML=(); MV=(); MD=(); MA=(); }
menu_add() { MK+=("$1"); ML+=("$2"); MV+=("${3:-}"); MD+=("${4:-}"); MA+=("${5:-}"); }
MENU_CUR=0
menu_selectable() { MSEL=(); local i; for i in "${!MK[@]}"; do [[ "${MK[$i]}" == item || "${MK[$i]}" == btn ]] && MSEL+=("$i"); done; }
menu_show() {
    local title=$1 w=$2 i
    menu_selectable
    local n=${#MSEL[@]}
    (( MENU_CUR >= n )) && MENU_CUR=$(( n - 1 ))
    (( MENU_CUR < 0 )) && MENU_CUR=0
    local on=${MSEL[$MENU_CUR]}
    term_size
    (( w > TC - 2 )) && w=$(( TC - 2 ))
    local inner=$(( w - 4 ))
    PL=()
    local btns="" btnw=0 onrow=-1
    for i in "${!MK[@]}"; do
        case "${MK[$i]}" in
            gap) PL+=("") ;;
            text) PL+=("${DIM}${ML[$i]}${RESET}") ;;
            line) PL+=("${ML[$i]}") ;;
            head) PL+=("${BOLD}${T_HEAD}${ML[$i]}${RESET}") ;;
            item)
                local left="  ${ML[$i]}" right="${MV[$i]}"
                [ "$i" = "$on" ] && left=" ${T_ACC}▌${RESET}${T_SEL}${BOLD}${ML[$i]}"
                vlen "$left"; local a=$VL; vlen "$right"; local b=$VL
                local gapw=$(( inner - a - b - 2 )); (( gapw < 1 )) && gapw=1
                local line
                printf -v line '%s%*s%s  ' "$left" "$gapw" '' "$right"
                if [ "$i" = "$on" ]; then
                    # (the highlight under the whole row: every colour reset in it puts it back)
                    line="${line//$RESET/$RESET$T_SEL}"
                    fit "$line" "$inner"
                    onrow=${#PL[@]}
                    PL+=("${T_SEL}${FT}${RESET}")
                else
                    PL+=("$line")
                fi ;;
            btn)
                local b
                if [ "$i" = "$on" ]; then b="${T_SEL}${BOLD}${T_ACC} ${ML[$i]} ${RESET}"
                else b="${T_BTN} ${ML[$i]} ${RESET}"; fi
                btns+="$b   "; btnw=$(( btnw + ${#ML[$i]} + 5 )) ;;
        esac
    done
    # (longer than the terminal: the rows around the one you're on, the buttons and what it does always
    # in sight. All that was past the bottom was drawn over the last line)
    local room=$(( TR - 6 )) have=${#PL[@]} from
    [ -n "$btns" ] && room=$(( room - 2 ))
    (( room < 3 )) && room=3
    if (( have > room )); then
        from=$(( onrow < 0 ? have - room : onrow - room / 2 ))
        (( from > have - room )) && from=$(( have - room ))
        (( from < 0 )) && from=0
        PL=("${PL[@]:from:room}")
    fi
    if [ -n "$btns" ]; then
        PL+=("")
        local pad=$(( (inner - btnw + 3) / 2 )); (( pad < 0 )) && pad=0
        PL+=("$(printf '%*s' "$pad" '')${btns}")
    fi
    # what the one you're on does
    PL+=("" "${T_BORDER}$(rule_of "$inner")${RESET}")
    wrap "${MD[$on]}" "$inner"
    local k
    for k in 0 1 2; do PL+=("${T_ACC2}${WRAP[$k]:-}${RESET}"); done
    panel_draw "$title" "↑↓ move   ⏎ choose   q quit" "$w"

    MENU_PICK=""
    local key
    key=$(read_key)
    case "$key" in
        UP|[kK]) MENU_CUR=$(( (MENU_CUR - 1 + n) % n )) ;;
        DOWN|[jJ]) MENU_CUR=$(( (MENU_CUR + 1) % n )) ;;
        LEFT|[hH]) [ "${MK[$on]}" = btn ] && MENU_CUR=$(( (MENU_CUR - 1 + n) % n )) ;;
        RIGHT|[lL]) [ "${MK[$on]}" = btn ] && MENU_CUR=$(( (MENU_CUR + 1) % n )) ;;
        [1-9]) (( key <= n )) && { MENU_CUR=$(( key - 1 )); MENU_PICK="${MA[${MSEL[$MENU_CUR]}]}"; } ;;
        ENTER|SPACE) MENU_PICK="${MA[$on]}" ;;
        ESC|[qQ]) MENU_PICK="exit" ;;
    esac
}
# how a choice's value looks: on (green), off (dim), or a word in the accent
v_on() { [ "$1" = true ] && printf '%s● On%s' "$T_ON" "$RESET" || printf '%s○ Off%s' "$DIM" "$RESET"; }
v_word() { printf '%s%s%s' "$T_ACC2" "$1" "$RESET"; }

read_key() {
    local key=""
    local rest=""
    # (waiting half a second at a time: a terminal made bigger or smaller meanwhile gives RESIZE,
    # and the menu is drawn again in its middle; it stayed where it was until a key was pressed)
    local size0 size1 rc
    size0=$(stty size 2>/dev/null </dev/tty)
    while true; do
        IFS= read -rsn1 -t 0.5 key 2>/dev/null; rc=$?
        [ "$rc" -eq 0 ] && break
        # no more input (closed stdin): behave like Esc so menus exit instead of spinning
        [ "$rc" -le 128 ] && { echo "ESC"; return; }
        size1=$(stty size 2>/dev/null </dev/tty)
        [ "$size1" != "$size0" ] && { echo "RESIZE"; return; }
    done
    if [[ "$key" == $'\x1b' ]]; then
        read -rsn2 -t 0.05 rest 2>/dev/null
        if [[ "$rest" == "[A" || "$rest" == "OA" ]]; then
            echo "UP"
            return
        elif [[ "$rest" == "[B" || "$rest" == "OB" ]]; then
            echo "DOWN"
            return
        elif [[ "$rest" == "[C" || "$rest" == "OC" ]]; then
            echo "RIGHT"
            return
        elif [[ "$rest" == "[D" || "$rest" == "OD" ]]; then
            echo "LEFT"
            return
        elif [[ "$rest" == *"["* ]]; then
            local trailing=""
            while read -rsn1 -t 0.05 trailing 2>/dev/null; do
                [[ -z "$trailing" ]] && break
            done
            echo "ESC"
            return
        elif [[ -z "$rest" ]]; then
            echo "ESC"
            return
        fi
        echo "ESC"
        return
    elif [[ -z "$key" || "$key" == $'\n' || "$key" == $'\r' ]]; then
        echo "ENTER"
        return
    elif [[ "$key" == " " ]]; then
        echo "SPACE"
        return
    fi
    echo "$key"
}

# the login screen: Monolith's SDDM theme, the display manager that's there now (found by
# current_login_manager, sddm.sh), Wayland or X11
manage_sddm_menu() {
    current_login_manager
    local current_dm=$CURRENT_DM others
    others="$(other_dms_named)"
    local keep_cur=$MENU_CUR
    MENU_CUR=0
    while true; do
        menu_reset
        if ! sddm_offered; then
            menu_add text "This system has no SDDM: log in on the first text console, and"
            menu_add text "Monolith's desktop starts there."
            menu_add btn "Done" "" "Back to the main menu." done
            menu_show "Login screen" 76
            case "$MENU_PICK" in done|exit) break ;; esac
            continue
        fi
        sddm_wayland_offered || SDDM_WAYLAND=false
        if [ -n "$current_dm" ]; then menu_add text "You log in with ${others:-$current_dm} now."
        else menu_add text "No login screen (display manager) is set up now."; fi
        menu_add gap
        menu_add item "Monolith's login screen" "$(v_on "$OPT_SDDM")" \
            "SDDM with Monolith's theme: your wallpaper and colours, a clock, your picture. The login screen you see when the PC starts." sddm
        if [ -n "$others" ]; then
            menu_add item "Turn off $others" "$(replace_dm && v_word Yes || printf '%sNo%s' "$DIM" "$RESET")" \
                "$(replace_dm && echo "Only one login screen can run: $others is switched off so Monolith's can start instead. It stays installed." || echo "$others stays your login screen. Monolith's theme is put in place for SDDM, which isn't started.")" rdm
        fi
        local lookname
        case "$SDDM_LOOK" in mono) lookname="Monochrome" ;; colours) lookname="Your colours" ;; black) lookname="Black" ;; *) lookname="Your wallpaper" ;; esac
        menu_add item "Background" "$(v_word "$lookname")" \
            "Your wallpaper, blurred; Monochrome: it in greys, the rest in greys and white; Your colours: soft light in your theme's colours; Black: a dim glow of your accent. Enter goes through them." look
        menu_add item "Moving background" "$(v_on "$SDDM_ANIM")" \
            "The background drifts and zooms very slowly (and shimmers with Your colours and Black). Off: it stays still." anim
        if ! sddm_wayland_offered; then menu_add text "  It runs on X11 here (Wayland needs weston, which isn't installed)."
        else menu_add item "Login screen runs on" "$([ "$SDDM_WAYLAND" = true ] && v_word Wayland || v_word X11)" \
            "Wayland is newer and smoother; X11 works on more graphics drivers. If the login screen stays black, pick X11." way; fi
        menu_add btn "Done" "" "Back to the main menu." done
        menu_show "Login screen" 76
        case "$MENU_PICK" in
            sddm)
                OPT_SDDM=$([ "$OPT_SDDM" = true ] && echo false || echo true)
                # (what you picked about the other one stays picked)
                [ "$OPT_SDDM" = true ] && [ -n "$others" ] && REPLACE_DM=${REPLACE_DM:-true} ;;
            rdm) REPLACE_DM=$(replace_dm && echo false || echo true) ;;
            way) SDDM_WAYLAND=$([ "$SDDM_WAYLAND" = true ] && echo false || echo true) ;;
            look) SDDM_LOOK_PICKED=true; case "$SDDM_LOOK" in wallpaper) SDDM_LOOK=mono ;; mono) SDDM_LOOK=colours ;; colours) SDDM_LOOK=black ;; *) SDDM_LOOK=wallpaper ;; esac ;;
            anim) SDDM_ANIM_PICKED=true; SDDM_ANIM=$([ "$SDDM_ANIM" = true ] && echo false || echo true) ;;
            done|exit) break ;;
        esac
    done
    MENU_CUR=$keep_cur
}

draw_banner() { :; }   # (the logo is drawn above the panel now)

# The Packages page: first the apps Monolith's keys open, one of each group (●: the one picked;
# ←/→, Space or Enter picks the one you're on), then the packages Monolith installs, in groups by
# what they're for, and how each is installed: ←/→ changes it. Gentoo: Compile, Binary (Gentoo's
# prebuilt package when its version and USE match, else compiled) or Off; elsewhere Install or
# Off. Off: Monolith doesn't install it (one it needs can't be turned off). c / b / x set the one
# you're on, C / B / X all of them. Kept in ~/.config/monolith/package-picks (deps.sh) and
# app-picks (apps.sh).
show_package_overview() {
    local names=()
    mapfile -t names < <(all_target_packages "$PROJECT_ROOT" | awk '!seen[$0]++')
    local missing_raw
    pkg_drop_unavailable names
    missing_raw=$(pm_missing_pkgs "${names[@]}" 2>/dev/null)
    declare -A is_missing
    while IFS= read -r p; do
        [[ -n "$p" ]] && is_missing["$p"]=1
    done <<< "$missing_raw"

    # Gentoo: which of them it prebuilds at all (its binhost index); the rest can only compile (°)
    declare -A has_bin=()
    local bin_known=false p
    if [ "$PM_NAME" = portage ] && declare -f pm_binary_pkgs >/dev/null; then
        PL=("" "${DIM}Checking which packages Gentoo prebuilds…${RESET}" "")
        panel_draw "Packages" "" 64
        local got=()
        mapfile -t got < <(pm_binary_pkgs "${names[@]}")
        if [ ${#got[@]} -gt 0 ]; then
            bin_known=true
            for p in "${got[@]}"; do has_bin["$p"]=1; done
        fi
    fi
    no_bin() { $bin_known && [ -z "${has_bin[$1]}" ]; }

    # the page's lines: H:title|about (a heading), A:group:option (an app), P:package
    local list=() g o
    declare -A app_here=()
    for g in "${APP_GROUPS[@]}"; do
        list+=("H:$(app_group_title "$g")|$(app_group_about "$g")")
        for o in $(app_options "$g") none; do
            list+=("A:$g:$o")
            [ "$o" != none ] && app_installed "$g" "$o" && app_here["$g:$o"]=1
        done
    done
    pkg_groups_prepare
    declare -A by=()
    for p in "${names[@]}"; do [[ -n "${is_missing[$p]}" ]] && { pkg_group_r "$p"; by[$REPLY]+="$p "; }; done
    for p in "${names[@]}"; do [[ -z "${is_missing[$p]}" ]] && { pkg_group_r "$p"; by[$REPLY]+="$p "; }; done
    for g in "${PKG_GROUPS[@]}"; do
        [ -n "${by[$g]:-}" ] || continue
        list+=("H:$(pkg_group_title "$g")|$(pkg_group_about "$g")")
        for p in ${by[$g]}; do list+=("P:$p"); done
    done

    local modes labels
    if [ "$PM_NAME" = portage ]; then modes=(c b x); labels=(Compile Binary Off)
    else modes=(c x); labels=(Install Off); fi
    local mcolor=("$T_ON" "$T_ACC2" "$C_RED")
    [ "$PM_NAME" = portage ] || mcolor=("$T_ON" "$C_RED")

    local total=${#list[@]} cur=1 top=0 msg="" i k
    set_pick() {   # set_pick name mode
        if pkg_needed "$1"; then
            msg="$1 is important: the shell needs it to start, so it's always installed$([ "$PM_NAME" = portage ] && echo ", as a binary")"
            return
        fi
        if [ "$2" = b ] && no_bin "$1"; then msg="Gentoo doesn't prebuild $1: it's compiled"; PKG_PICK["$1"]=c; return; fi
        PKG_PICK["$1"]="$2"
    }
    # (the next line that isn't a heading, that way)
    step_to() {   # step_to from direction
        local n=$(( $1 + $2 ))
        while (( n >= 0 && n < total )); do [[ "${list[$n]}" != H:* ]] && { cur=$n; return; }; n=$(( n + $2 )); done
    }
    while true; do
        term_size
        local page=$(( TR - 12 )); (( page < 3 )) && page=3
        (( cur < 0 )) && cur=0; (( cur >= total )) && cur=$(( total - 1 ))
        (( cur < top )) && top=$cur
        (( cur >= top + page )) && top=$(( cur - page + 1 ))
        # (a heading just above the top line: shown with its group)
        (( top > 0 )) && [[ "${list[$(( top - 1 ))]}" == H:* ]] && (( cur - top + 1 < page )) && top=$(( top - 1 ))
        # the counts
        local nc=0 nb=0 nx=0 n_missing=0 n_pk=0 m e
        for e in "${list[@]}"; do
            case "$e" in
                P:*) p=${e#P:}; n_pk=$(( n_pk + 1 ))
                     pick_of_r "$p"; m=$REPLY; [ "$m" = b ] && no_bin "$p" && m=c
                     case $m in c) ((++nc)) ;; b) ((++nb)) ;; x) ((++nx)) ;; esac
                     [[ -n "${is_missing[$p]}" ]] && [ "$m" != x ] && ((++n_missing)) ;;
                A:*) g=${e#A:}; o=${g#*:}; g=${g%%:*}
                     [ "$(app_pick "$g")" = "$o" ] && [ "$o" != none ] && { n_pk=$(( n_pk + 1 )); [ -z "${app_here[$g:$o]:-}" ] && ((++n_missing)); } ;;
            esac
        done
        PL=()
        local counts
        if [ "$PM_NAME" = portage ]; then
            counts="${T_ON}${nc} compile${RESET} · ${T_ACC2}${nb} binary${RESET} · ${C_RED}${nx} off${RESET}"
            PL+=("${BOLD}${n_pk} packages${RESET}: ${C_YELLOW}${n_missing} to install${RESET}     ${counts}")
            PL+=("${DIM}One app of each kind for the keys, then the rest. Binary: Gentoo's prebuilt package when version and USE match. ° not prebuilt.${RESET}")
        else
            counts="${T_ON}${nc} install${RESET} · ${C_RED}${nx} off${RESET}"
            PL+=("${BOLD}${n_pk} packages${RESET}: ${C_YELLOW}${n_missing} to install${RESET}     ${counts}")
            PL+=("${DIM}One app of each kind for the keys, then the rest. Off: Monolith doesn't install it (what it needs can't be off).${RESET}")
        fi
        PL+=("")
        for (( i = top; i < top + page && i < total; i++ )); do
            e=${list[$i]}
            local mark="  " st name opts="" nm
            [ "$i" -eq "$cur" ] && mark="${BOLD}${T_ACC}▶${RESET} "
            case "$e" in
                H:*)
                    local h=${e#H:}
                    fit "${h#*|}" 80; PL+=("${BOLD}${T_ACC}${h%%|*}${RESET}  ${DIM}${FT}${RESET}")
                    continue ;;
                A:*)
                    g=${e#A:}; o=${g#*:}; g=${g%%:*}
                    local on=false; [ "$(app_pick "$g")" = "$o" ] && on=true
                    if [ "$o" = none ]; then st="          "; name="None"
                    else name="$(app_name "$g" "$o")"
                        if [[ -n "${app_here[$g:$o]:-}" ]]; then st="${DIM}installed ${RESET}"; else st="${C_YELLOW}to install${RESET}"; fi
                    fi
                    fit "$name" 34; nm=$FT
                    if [ "$on" = true ]; then PL+=("${mark}${st}  ${T_ON}●${RESET} ${BOLD}${nm}${RESET}  ${T_ON}picked${RESET}")
                    elif [ "$i" -eq "$cur" ]; then PL+=("${mark}${st}  ${DIM}○${RESET} ${BOLD}${nm}${RESET}")
                    else PL+=("${mark}${st}  ${DIM}○ ${nm}${RESET}"); fi
                    continue ;;
            esac
            p=${e#P:}
            pick_of_r "$p"; m=$REPLY
            if [[ -n "${is_missing[$p]}" ]]; then st="${C_YELLOW}to install${RESET}"; else st="${DIM}installed ${RESET}"; fi
            name="$p"; no_bin "$p" && name="$name°"
            # (one Gentoo doesn't prebuild, saved as Binary before: it's compiled)
            no_bin "$p" && [ "$m" = b ] && m=c
            if pkg_needed "$p"; then
                # important: fixed (binary on Gentoo; one Gentoo doesn't prebuild compiles on binaries)
                if [ "$PM_NAME" = portage ]; then
                    no_bin "$p" && opts=" ${BOLD}${T_ON}[Compile]${RESET} ${DIM}on binaries${RESET}" || opts=" ${BOLD}${T_ACC2}[Binary]${RESET}"
                else
                    opts=" ${BOLD}${T_ON}[Install]${RESET}"
                fi
                opts+="  ${C_YELLOW}important${RESET}"
            fi
            pkg_needed "$p" || for k in "${!modes[@]}"; do
                if [ "${modes[$k]}" = b ] && no_bin "$p"; then
                    opts+=" ${DIM} ------ ${RESET}"
                elif [ "${modes[$k]}" = "$m" ]; then
                    opts+=" ${BOLD}${mcolor[$k]}[${labels[$k]}]${RESET}"
                else
                    opts+=" ${DIM} ${labels[$k]} ${RESET}"
                fi
            done
            fit "$name" 28; nm=$FT
            if [ "$i" -eq "$cur" ]; then
                PL+=("${mark}${st}  ${BOLD}${nm}${RESET}${opts}")
            else
                PL+=("${mark}${st}  ${nm}${opts}")
            fi
        done
        PL+=("")
        e=${list[$cur]}
        if [ -n "$msg" ]; then PL+=("${C_YELLOW}${msg}${RESET}")
        elif [[ "$e" == A:* ]]; then PL+=("${DIM}←/→, Space or Enter picks this one   Esc: back${RESET}")
        else PL+=("${DIM}←/→ how it's installed   $([ "$PM_NAME" = portage ] && echo "c/b/x" || echo "c/x") this one, $([ "$PM_NAME" = portage ] && echo "C/B/X" || echo "C/X") all${RESET}"); fi
        msg=""
        panel_draw "Packages" "↑↓ move   ←→ or ⏎ change   Esc back" 104
        local key; key=$(read_key)
        e=${list[$cur]}
        # an app: picked
        if [[ "$e" == A:* ]]; then
            g=${e#A:}; o=${g#*:}; g=${g%%:*}
            case "$key" in
                RIGHT|[lL]|LEFT|[hH]|SPACE|c) app_set "$g" "$o"; continue ;;
                # (Enter picks here and never leaves the page: it read as "Enter does nothing" (left it))
                ENTER) app_set "$g" "$o"; continue ;;
                x) msg="Pick another one, or None"; continue ;;
            esac
        fi
        p=${e#P:}
        local idx=0
        if [[ "$e" == P:* ]]; then
            pick_of_r "$p"; m=$REPLY
            for k in "${!modes[@]}"; do [ "${modes[$k]}" = "$m" ] && idx=$k; done
        fi
        case "$key" in
            UP|[kK]) step_to "$cur" -1 ;;
            DOWN|[jJ]) step_to "$cur" 1 ;;
            SPACE) step_to $(( cur + page - 1 )) 1 ;;
            RIGHT|[lL]|LEFT|[hH]|ENTER)
                [[ "$e" == P:* ]] || continue
                local step=1; [[ "$key" == LEFT || "$key" == [hH] ]] && step=$(( ${#modes[@]} - 1 ))
                local nxt=$(( (idx + step) % ${#modes[@]} ))
                # (no Binary on what Gentoo doesn't prebuild: straight past it)
                [ "${modes[$nxt]}" = b ] && no_bin "$p" && nxt=$(( (nxt + step) % ${#modes[@]} ))
                set_pick "$p" "${modes[$nxt]}" ;;
            c) [[ "$e" == P:* ]] && set_pick "$p" c ;;
            b) [[ "$e" == P:* ]] && [ "$PM_NAME" = portage ] && set_pick "$p" b ;;
            x) [[ "$e" == P:* ]] && set_pick "$p" x ;;
            C|B|X)
                local want=${key,,}
                [ "$want" = b ] && [ "$PM_NAME" != portage ] && continue
                local skipped=0
                for e in "${list[@]}"; do
                    [[ "$e" == P:* ]] || continue
                    p=${e#P:}
                    pkg_needed "$p" && continue
                    if [ "$want" = b ] && no_bin "$p"; then PKG_PICK["$p"]=c; skipped=$((skipped + 1)); continue; fi
                    PKG_PICK["$p"]="$want"
                done
                [ "$want" = x ] && msg="all off but what Monolith needs"
                [ "$want" = b ] && [ "$skipped" -gt 0 ] && msg="$skipped Gentoo doesn't prebuild (°) stay Compile; the binaries' dependencies come prebuilt too" ;;
            g) step_to -1 1 ;;
            G) step_to "$total" -1 ;;
            ESC|[qQ]) break ;;
        esac
    done
    # (kept in memory: install.sh saves them once you've said Install)
}

# What went wrong without stopping the install (a service that wouldn't start, a rebuild left out):
# printed now, and said again on the finish page (completion_msgs), as the install's own output is
# only in its log then. One T sentence (wizard.sh); the same one is kept once
INSTALL_WARNINGS=()
install_warn() {
    local w
    printf '  %s[ WARN ]%s %s\n' "$C_YELLOW" "$RESET" "$(tfill "$1")"
    for w in "${INSTALL_WARNINGS[@]}"; do [ "$w" = "$1" ] && return 0; done
    INSTALL_WARNINGS+=("$1")
}

# --- before the menus ---------------------------------------------------------------------------
# What bootstrap_installer_deps (deps.sh) is about to change, a T sentence a line: the menus need a few
# tools, and the package lists they show may need a repository. Only looks
early_changes() {
    local tools=() x
    mapfile -t tools < <(bootstrap_missing)
    case "$PM_NAME" in
        pacman)
            command -v yay &>/dev/null || command -v paru &>/dev/null || tools+=("yay")
            grep -qsE '^ID(_LIKE)?="?[^"]*\bartix\b' "$OS_RELEASE" && ! { _pm_extra_works && ! _pm_arch_keys_lacking; } \
                && echo "$(T "Repository added: {}" "[extra] (/etc/pacman.conf)")" ;;
        portage)
            portage_atom_installed app-eselect/eselect-repository || tools+=("eselect-repository")
            for x in guru librewolf; do [ -d "/var/db/repos/$x" ] || echo "$(T "Repository added: {}" "$x")"; done
            [ -e /etc/portage/package.use/monolith ] || echo "$(T "Monolith's package settings written in {}" "/etc/portage")" ;;
        xbps)
            x="$(xbps-install -Mnu xbps 2>/dev/null)" && [ -z "$x" ] || echo "$(T "Brought up to date: {}" "xbps")" ;;
        apk)
            if [ "${APK_CHIMERA:-false}" = true ]; then
                apk_pkg_installed chimera-repo-user || echo "$(T "Repository added: {}" "chimera-repo-user")"
            elif apk_community_wanted >/dev/null; then
                echo "$(T "Repository added: {}" "community (/etc/apk/repositories)")"
            fi ;;
    esac
    [ ${#tools[@]} -eq 0 ] || echo "$(T "Installed: {}" "${tools[*]}")"
}
# those changes said first, and asked about (when there's someone to ask; an update was asked for
# already). 1: not wanted. EARLY_DONE, set by early_settle after they're made: the ones that happened
EARLY_WANT=(); EARLY_DONE=()
early_ask() {
    local l a=""
    mapfile -t EARLY_WANT < <(early_changes)
    [ ${#EARLY_WANT[@]} -gt 0 ] && [ "$UPDATE_ONLY" != true ] || return 0
    printf '\n%sBefore its menus can be shown, Monolith'"'"'s installer needs this:%s\n' "$BOLD" "$RESET"
    for l in "${EARLY_WANT[@]}"; do printf '  • %s\n' "$(tfill "$l")"; done
    printf 'Everything else waits until you'"'"'ve made your choices.\n'
    { : < /dev/tty; } 2>/dev/null || return 0
    printf 'Go on? [Y/n] '
    read -r a < /dev/tty || return 0
    case "$a" in [Nn]*) return 1 ;; esac
    return 0
}
early_settle() {
    local l left
    left="$(early_changes)"
    EARLY_DONE=()
    for l in "${EARLY_WANT[@]}"; do grep -qxF -- "$l" <<<"$left" || EARLY_DONE+=("$l"); done
}
# leaving: what was changed all the same, in the terminal
early_said() {
    local l
    [ ${#EARLY_DONE[@]} -gt 0 ] || { [ -z "${1:-}" ] || echo "$1"; return 0; }
    echo "Monolith wasn't installed. This was done before its menus, and stays:"
    for l in "${EARLY_DONE[@]}"; do printf '  • %s\n' "$(tfill "$l")"; done
}

# Reinstall: your settings copied first, the copies compared, and only then the old ones gone
# (init_settings makes fresh ones). A copy that didn't work: they stay as they are
SETTINGS_BACKUP=""
settings_reset() {
    local dir="$HOME/.config/monolith/before-reinstall-$(date +%Y%m%d_%H%M%S)" f had=()
    for f in "$SETTINGS_FILE" "$HOME/.config/monolith/next.json"; do [ -e "$f" ] && had+=("$f"); done
    [ ${#had[@]} -gt 0 ] || return 0
    if ! mkdir -p "$dir"; then f=""; else
        for f in "${had[@]}"; do cp -pL "$f" "$dir/" && cmp -s "$f" "$dir/${f##*/}" || { f=""; break; }; done
    fi
    if [ -z "$f" ]; then
        rm -rf "$dir"
        install_warn "Your settings couldn't be backed up, so Reinstall left them as they are."
        return 1
    fi
    rm -f "${had[@]}"
    SETTINGS_BACKUP="$dir"
    echo "  settings: the old ones are in $dir"
}

on_off() { [ "$1" = true ] && printf "%s[ON]%s" "$C_GREEN" "$RESET" || printf "%s[OFF]%s" "$DIM" "$RESET"; }

# The desktop picked isn't installed: asked whether to install it (0) or go back and pick another (1)
ask_compositor() {
    compositor_present && return 0
    # (Bedrock: Monolith's own, installed with it; nothing to ask)
    [ "$DESKTOP" = bedrock ] && return 0
    local name keep_cur=$MENU_CUR
    name="$(compositor_name)"
    MENU_CUR=0
    while true; do
        menu_reset
        menu_add text "$name isn't installed on this PC."
        menu_add text "Monolith runs on it, so it has to be installed too ($(compositor_packages | sed 's/ $//; s/ /, /g'))."
        menu_add gap
        menu_add btn "Install $name" "" "Install $name with Monolith; your other desktops and their shells are left as they are." yes
        menu_add btn "Pick another desktop" "" "Back to the menu, to pick Bedrock, niri, Hyprland, sway, mango, DriftWM or Umbriel." back
        menu_show "$name isn't installed" 84
        case "$MENU_PICK" in
            yes) MENU_CUR=$keep_cur; return 0 ;;
            back|exit) MENU_CUR=$keep_cur; return 1 ;;
        esac
    done
}

# The main menu: what Monolith sets up, in groups, each choice's value on the right and what it
# does under the menu; Install (or Update / Reinstall) and Exit along the bottom
run_installer_ui() {
    tui_begin
    MENU_CUR=0
    # (come from the wizard, its display gone half way: what was picked there stays)
    [ "$INSTALL_STATE" = current ] && [ "${WIZ_CHOSE:-false}" != true ] && update_plan on
    local cpu=${CPU_INFO// Processor/} gpu=${GPU_INFO#Advanced Micro Devices, Inc. }
    while true; do
        menu_reset
        local ver="Monolith $TARGET_VERSION ($TARGET_COMMIT)"
        [ -n "$OLD_VERSION" ] && ver+="   installed: $OLD_VERSION"
        menu_add text "$ver"
        menu_add text "$USER_NAME · $OS_NAME · $cpu"
        menu_add gap

        menu_add head "Setup"
        local dname ddesc
        case "$DESKTOP" in
            bedrock) dname=Bedrock; ddesc="Monolith's own compositor: Tiling, Hyprland-style and Drift layouts in one (Super+Alt+P). Installed with Monolith; your other desktops stay on the login screen. Enter switches to niri." ;;
            hyprland) dname=Hyprland; ddesc="Monolith runs as Hyprland's shell (your Hyprland config is backed up first). Enter switches to the next desktop." ;;
            sway) dname=sway; ddesc="Monolith runs as sway's shell (your sway config is backed up first; Monolith adds one line to it). Enter switches to the next desktop." ;;
            mango) dname=mango; ddesc="Monolith runs as mango's shell, with Monolith's keys (your mango config is backed up first). Enter switches to the next desktop." ;;
            umbriel) dname=Umbriel; ddesc="Monolith runs as Umbriel's shell (your Umbriel config is backed up first). Enter switches to the next desktop." ;;
            driftwm) dname=DriftWM; ddesc="Monolith runs as DriftWM's shell (your DriftWM config is backed up first). Enter switches to Bedrock." ;;
            *) dname=niri; ddesc="Monolith on niri: a scrolling desktop with Monolith's own keybinds and layout. Enter switches to Hyprland." ;;
        esac
        [ "$DESKTOP" = bedrock ] || compositor_present || ddesc="$dname isn't installed yet: Monolith asks before installing it. ${ddesc}"
        declare -f desktop_built >/dev/null && desktop_built "$DESKTOP" && ddesc="$dname isn't packaged here: Monolith builds it from its source (a few minutes). ${ddesc#*: Monolith asks before installing it. }"
        menu_add item "Desktop" "$(v_word "$dname")" "$ddesc" desktop
        if [ "$DESKTOP" = mango ]; then
            :
        elif [ "$DESKTOP" = sway ]; then
            menu_add item "Keybinds" "$([ "$SWAY_KEYS" = monolith ] && v_word "Monolith's" || v_word "Keep mine")" \
                "$([ "$SWAY_KEYS" = monolith ] && echo "Monolith's keys, the same as on niri. Your other sway keys stay." || echo "Your sway keys stay; Monolith adds its shell's keys where they're free, and your menu key opens its launcher.")" swaykeys
        elif [ "$DESKTOP" = driftwm ]; then
            menu_add item "Keybinds" "$([ "$DRIFT_KEYS" = monolith ] && v_word "Monolith's" || v_word "DriftWM's")" \
                "$([ "$DRIFT_KEYS" = monolith ] && echo "Monolith's keys, the same as on niri; DriftWM's own stay where Monolith has none. Keys in your config win." || echo "DriftWM's own keys; Monolith adds its shell's keys where they're free. Keys in your config win.")" driftkeys
        elif [ "$DESKTOP" = umbriel ]; then
            menu_add item "Keybinds" "$([ "$UMB_KEYS" = monolith ] && v_word "Monolith's" || v_word "Umbriel's")" \
                "$([ "$UMB_KEYS" = monolith ] && echo "Monolith's keys, the same as on niri; Umbriel's own stay where Monolith has none. Keys in your config win." || echo "Umbriel's own keys; Monolith adds its shell's keys where they're free. Keys in your config win.")" umbkeys
        elif [ "$DESKTOP" = hyprland ]; then
            menu_add item "Keybinds" "$([ "$HYPR_KEYS" = monolith ] && v_word "Monolith's" || v_word "Keep mine")" \
                "$([ "$HYPR_KEYS" = monolith ] && echo "Monolith's keys, the same as on niri (your other Hyprland keys are turned off)." || echo "Your own Hyprland keybinds stay as they are.")" hyprkeys
        else
            menu_add item "niri config" "$([ "$NIRI_MODE" = replace ] && v_word "Monolith's" || v_word "Keep mine")" \
                "$([ "$NIRI_MODE" = replace ] && echo "Monolith's keybinds, screens and workspaces for niri. Your config is backed up first." || echo "Your niri config stays; Monolith only adds what it needs.")" niri
        fi
        menu_add item "Packages" "$(v_word "$(app_name terminal "$(app_pick terminal)"), $(app_name browser "$(app_pick browser)"), $(app_name files "$(app_pick files)")…")" \
            "The apps Monolith's keys open (terminal, browser, file manager, task manager), then what else it installs, and how: $([ "$PM_NAME" = portage ] && echo "compiled, as Gentoo's binary, or not at all" || echo "installed or not")." packages

        menu_add gap
        menu_add head "Extras"
        menu_add item "Login screen" "$(v_on "$OPT_SDDM")" \
            "Monolith's login screen (SDDM), with your wallpaper and colours.$([ "$OPT_SDDM" = true ] && [ -n "$OTHER_DMS" ] && { replace_dm && echo " $(other_dms_named) is switched off for it." || echo " $(other_dms_named) stays the one that starts."; }) Enter for its options." sddm
        declare -f vessel_installable >/dev/null && vessel_installable && menu_add item "Vessel" "$(v_on "$OPT_VESSEL")" \
            "Monolith's launcher for the games and apps outside Steam (Proton, Wine or native), in your colours and style. $(vessel_present && echo "On: brought up to date along with Monolith. Off: left as it is this time." || echo "On: installed. Off: not installed; Settings → Extras can add it later.")" vessel
        local wp
        wp=$(wp_name)
        menu_add item "Wallpapers" "$(v_word "$wp")" \
            "10 random wallpapers and 2 live ones (about 80 MB), 20 and 5 (about 200 MB), all of them (about 1.1 GB), or none. Enter goes through them." wallpapers
        # (shells on other desktops: said so, and left alone)
        [ -n "${OTHER_SHELLS_ELSEWHERE:-}" ] && menu_add text "  Left as they are (on another desktop): $OTHER_SHELLS_ELSEWHERE"
        if [ -n "${OTHER_SHELLS_FOUND:-}" ]; then
            menu_add item "Other shells" "$([ "$OPT_REPLACE_SHELLS" = true ] && v_word Remove || v_word Keep)" \
                "$OTHER_SHELLS_FOUND: $([ "$OPT_REPLACE_SHELLS" = true ] && echo "uninstalled, their files backed up, their keybinds become Monolith's." || echo "they stay installed, kept out of Monolith's sessions.")${OTHER_SHELLS_SHARED:+ Another desktop starts it too: $OTHER_SHELLS_SHARED. Remove takes it from there as well.}" replace
        fi

        if [ "$(hdmi_target)" != none ] && patched_rebuild_possible; then
            menu_add gap
            menu_add head "Rebuilds (take a while)"
            menu_add item "HDMI scaling for TVs" "$(v_on "$OPT_HDMI")" \
                "For a TV that cuts off the edges of the picture: rebuilds $(hdmi_target) with Monolith's patch, then Settings → Displays can shrink the picture to fit." hdmi
        fi
        if [ "$DESKTOP" = niri ] && patched_rebuild_possible; then
            menu_add text "  niri extras add what niri lacks for Desktop mode: minimise buttons, windows"
            menu_add text "  tiled when dragged to an edge, shown on both screens while dragged across."
            menu_add text "  niri is built from source for them: the first build can take 10+ minutes."
            menu_add item "niri extras" "$(v_on "$OPT_NIRI_EXTRAS")" \
                "Minimise buttons (X11 apps' too), windows tiled when dragged to a screen's edge, drawn on both screens while dragged across: rebuilds niri and xwayland-satellite with Monolith's patches." niriextras
        fi

        if [ "$INSTALL_STATE" = current ]; then
            menu_add btn "Update" "" "Bring Monolith up to date, keeping your settings." install
            menu_add btn "Reinstall" "" "Install again from scratch, with fresh settings (yours are backed up)." reinstall
        else
            menu_add btn "Install" "" "Install Monolith with these choices." install
        fi
        menu_add btn "Exit" "" "Leave without changing anything." exit

        menu_show "Monolith installer" 84
        case "$MENU_PICK" in
            "") ;;
            desktop) case "$DESKTOP" in bedrock) DESKTOP=niri ;; niri) DESKTOP=hyprland ;; hyprland) DESKTOP=sway ;; sway) DESKTOP=mango ;; mango) DESKTOP=umbriel ;; umbriel) DESKTOP=driftwm ;; *) DESKTOP=bedrock ;; esac
                # (Umbriel and DriftWM: offered where they're installed, or Arch has them; Bedrock on Linux)
                if [ "$DESKTOP" = umbriel ] && ! umb_installable; then DESKTOP=driftwm; fi
                if [ "$DESKTOP" = driftwm ] && ! drift_installable; then DESKTOP=bedrock; fi
                if [ "$DESKTOP" = bedrock ] && ! bedrock_installable; then DESKTOP=niri; fi
                # (one this system has no package for, Hyprland on Void say: offered only when it's there already)
                local _n
                for _n in 1 2 3 4; do
                    declare -f desktop_missing >/dev/null && desktop_missing "$DESKTOP" || break
                    case "$DESKTOP" in hyprland) DESKTOP=sway ;; sway) DESKTOP=mango ;; mango) DESKTOP=niri ;; *) break ;; esac
                done
                # (which other shells are on this desktop: those, and only those, offered for removal)
                other_shells_refresh ;;
            hyprkeys) HYPR_KEYS=$([ "$HYPR_KEYS" = monolith ] && echo mine || echo monolith) ;;
            swaykeys) SWAY_KEYS=$([ "$SWAY_KEYS" = monolith ] && echo own || echo monolith) ;;
            driftkeys) DRIFT_KEYS=$([ "$DRIFT_KEYS" = monolith ] && echo own || echo monolith) ;;
            umbkeys) UMB_KEYS=$([ "$UMB_KEYS" = monolith ] && echo own || echo monolith) ;;
            hdmi) OPT_HDMI=$([ "$OPT_HDMI" = true ] && echo false || echo true) ;;
            niriextras) OPT_NIRI_EXTRAS=$([ "$OPT_NIRI_EXTRAS" = true ] && echo false || echo true) ;;
            vessel) OPT_VESSEL=$([ "$OPT_VESSEL" = true ] && echo false || echo true) ;;
            replace) other_shells_toggle ;;
            packages) show_package_overview ;;
            niri) NIRI_MODE=$([ "$NIRI_MODE" = replace ] && echo keep || echo replace) ;;
            sddm) manage_sddm_menu ;;
            wallpapers)
                WALLPAPERS=$(wiz_next "$WALLPAPERS" random more full none) ;;
            install) ask_compositor || continue; IS_REINSTALL=false; cleanup_terminal; clear; return 0 ;;
            reinstall) ask_compositor || continue; IS_REINSTALL=true; cleanup_terminal; clear; return 0 ;;
            exit) cleanup_terminal; clear; early_said; exit 0 ;;
        esac
    done
}

# --- the install, in the panel ---------------------------------------------------------------
# While it installs: a bar, the steps (✓ done and how long it took, a spinner on the one it's
# on, ○ still to come) and the last lines of what it's doing, drawn by a little loop of its own
# (progress_loop) several times a second. Everything the install prints goes to $PROG_LOG; if it
# stops halfway, cleanup_terminal shows that log's last lines. Plain output instead (step's own
# bars) with no terminal, MONOLITH_PLAIN=1, or a sudo that asks every time (a password asked for
# behind the panel couldn't be seen).
PROG_ON=false
PROG_LOG="${PROG_LOG:-$HOME/.cache/monolith/install.log}"
STEP_PLAN=()        # the steps it will take (install.sh), for the list
STEP_DONE=()        # the ones it's been through, in order (the last is the one it's on)
STEP_TIMES=()       # when each started
STEP_N=0
STEP_TOTAL=${STEP_TOTAL:-0}

tui_ok() { [ -t 0 ] && [ -t 1 ] && [ "${TERM:-dumb}" != dumb ] && [ -z "${MONOLITH_PLAIN:-}" ]; }
now_s() { printf -v NOW '%(%s)T' -1; }
mmss() { printf '%d:%02d' $(( $1 / 60 )) $(( $1 % 60 )); }

# the log's last lines, readable: progress bars' carriage returns as new lines, colours and other
# terminal codes taken out, empty lines left out
log_tail() {
    tail -c 24000 "$PROG_LOG" 2>/dev/null | tr '\r\t' '\n ' \
        | LC_ALL=C sed -e 's/\x1b\[[0-9;?<=>]*[ -\/]*[@-~]//g' -e 's/\x1b.//g' -e 's/[[:cntrl:]]//g' \
        | grep -v '^[[:space:]]*$' | tail -n "$1"
}

# the steps, for the loop that draws them: "d name seconds", "c name started", "p name"
steps_write() {
    local i n=${#STEP_DONE[@]} out="" p seen
    for (( i = 0; i < n; i++ )); do
        if (( i < n - 1 )); then out+="d ${STEP_TIMES[$((i + 1))]} $(( STEP_TIMES[i + 1] - STEP_TIMES[i] )) ${STEP_DONE[$i]}"$'\n'
        else out+="c ${STEP_TIMES[$i]} 0 ${STEP_DONE[$i]}"$'\n'; fi
    done
    for p in "${STEP_PLAN[@]}"; do
        seen=false
        for (( i = 0; i < n; i++ )); do [ "${STEP_DONE[$i]}" = "$p" ] && seen=true; done
        [ "$seen" = false ] && out+="p 0 0 $p"$'\n'
    done
    printf '%s' "$out" > "$PROG_DIR/steps.new" && mv -f "$PROG_DIR/steps.new" "$PROG_DIR/steps"
}

# progress_begin TITLE: the install's output into the log from here on, the screen showing the
# steps instead. In the full-screen display when it's up (PROG_WIZ), else the panel drawn here
PROG_WIZ=false
progress_begin() {
    tui_ok || return 0
    if [ "$(id -u)" -ne 0 ] && command -v sudo >/dev/null && ! sudo -n true 2>/dev/null && ! { declare -F sudo_quiet >/dev/null && sudo_quiet; }; then return 0; fi
    mkdir -p "${PROG_LOG%/*}" && : > "$PROG_LOG" || return 0
    PROG_DIR=$(mktemp -d 2>/dev/null) || return 0
    PROG_TITLE=$1
    PROG_TTY=$(tty 2>/dev/null); PROG_TTY=${PROG_TTY#/dev/}
    now_s; PROG_T0=$NOW
    : > "$PROG_DIR/steps"
    if [ "${WIZ_ON:-false}" = true ] && ui_send progress "${2:-$1}" "$PROG_LOG" "$PROG_TTY" "$(IFS=$'\x1d'; printf '%s' "${STEP_PLAN[*]}")"; then
        PROG_WIZ=true
        exec 3>&1 4>&2 >>"$PROG_LOG" 2>&1
        PROG_ON=true
        PROG_PID=""
        return 0
    fi
    tui_begin
    exec 3>&1 4>&2 >>"$PROG_LOG" 2>&1
    PROG_ON=true
    ( trap - EXIT INT TERM; progress_loop ) >&3 2>/dev/null &
    PROG_PID=$!
}
progress_end() {
    [ "$PROG_ON" = true ] || return 0
    PROG_ON=false
    PROG_WIZ=false
    if [ -n "$PROG_PID" ]; then kill "$PROG_PID" 2>/dev/null; wait "$PROG_PID" 2>/dev/null; fi
    exec 1>&3 2>&4 3>&- 4>&-
    rm -rf "$PROG_DIR"
}

progress_loop() {
    local f=0 spin=(⠋ ⠙ ⠹ ⠸ ⠼ ⠴ ⠦ ⠧ ⠇ ⠏)
    while true; do
        # something on the installer's terminal waiting to be typed to (a password sudo asks for,
        # a question): its prompt is under the panel, so the panel says so. A program reading the
        # terminal sleeps in the kernel's tty read (wait_woken, n_tty_read); nothing else of the
        # install does. Twice a second
        if (( f % 4 == 0 )) && [ -n "$PROG_TTY" ]; then
            PROG_WAITING=$(ps -t "$PROG_TTY" -o wchan:32=,comm= 2>/dev/null | awk '$1 == "wait_woken" || $1 == "n_tty_read" { print $2; exit }')
        fi
        progress_frame "${spin[$(( f % 10 ))]}"
        f=$(( f + 1 ))
        sleep 0.12
    done
}
progress_frame() {
    local sp=$1 rows=() r st t0 dur name i d=0 cur=0 n
    mapfile -t rows < "$PROG_DIR/steps" 2>/dev/null
    n=${#rows[@]}; (( n < 1 )) && n=1
    for r in "${rows[@]}"; do case ${r:0:1} in d) d=$(( d + 1 )) ;; c) cur=1 ;; esac; done
    now_s
    term_size
    local w=84; (( w > TC - 2 )) && w=$(( TC - 2 ))
    local inner=$(( w - 4 ))
    # the bar: half a step for the one it's on
    local right; right="  $d of $n   $(mmss $(( NOW - PROG_T0 )))"
    local bw=$(( inner - ${#right} )) fill line="" k
    (( bw < 10 )) && bw=10
    fill=$(( (2 * d + cur) * bw / (2 * n) ))
    for (( k = 0; k < bw; k++ )); do
        if (( k < fill )); then grad_set "$k" "$bw"; line+="$GA━"; else line+="${RESET}${DIM}─"; fi
    done
    PL=("${line}${RESET}${DIM}${right}${RESET}" "")
    for r in "${rows[@]}"; do
        read -r st t0 dur name <<<"$r"
        local left rt=""
        case $st in
            d) left="  ${T_ON}✓${RESET} ${name}"; rt="${DIM}$(mmss "$dur")${RESET}" ;;
            c) left="  ${BOLD}${T_ACC}${sp}${RESET} ${BOLD}${name}${RESET}"; rt="${T_ACC2}$(mmss $(( NOW - t0 )))${RESET}" ;;
            *) left="  ${DIM}○ ${name}${RESET}" ;;
        esac
        vlen "$left"; local a=$VL; vlen "$rt"
        printf -v line '%s%*s%s' "$left" $(( inner - a - VL - 1 )) '' "$rt"
        PL+=("$line")
    done
    # what it's doing: as many of the log's last lines as fit (room left for the logo when it can)
    local base=$(( ${#PL[@]} + 4 )) nl
    nl=$(( TR - base - 10 )); (( nl < 5 )) && nl=$(( TR - base - 1 ))
    (( nl > 12 )) && nl=12; (( nl < 2 )) && nl=2
    PL+=("" "${T_BORDER}$(rule_of "$inner")${RESET}")
    if [ -n "${PROG_WAITING:-}" ]; then
        case "$PROG_WAITING" in
            sudo|sudo-rs|su|doas|run0|pkexec) PL+=("${BOLD}${C_YELLOW}⚠ ${PROG_WAITING} wants your password: type it (it stays hidden), then Enter${RESET}") ;;
            *) PL+=("${BOLD}${C_YELLOW}⚠ ${PROG_WAITING} is waiting for an answer: type it, then Enter${RESET}") ;;
        esac
        nl=$(( nl - 1 )); (( nl < 1 )) && nl=1
    fi
    local logs=()
    mapfile -t logs < <(log_tail "$nl")
    for (( i = 0; i < nl; i++ )); do PL+=("${DIM}${logs[$i]:-}${RESET}"); done
    panel_draw "$PROG_TITLE" "log: ${PROG_LOG/#$HOME/\~}" "$w"
}

# each install step: in the panel, the list moves on; plain, "3/7", a bar that fills up to it
# (animated from the last one) and its name
step() {
    STEP_N=$(( STEP_N + 1 ))
    local total=$STEP_TOTAL; [ "$total" -lt "$STEP_N" ] && total=$STEP_N
    if [ "$PROG_ON" = true ]; then
        now_s
        STEP_DONE+=("$1"); STEP_TIMES+=("$NOW")
        steps_write
        printf '\n==> %s\n' "$1"
        if [ "$PROG_WIZ" = true ] && ! ui_send step "$1" >&3 2>&4; then
            # (the full-screen display stopped halfway: the install goes on in the panel)
            PROG_WIZ=false
            tui_begin >&3
            ( trap - EXIT INT TERM; progress_loop ) >&3 2>/dev/null &
            PROG_PID=$!
        fi
        return 0
    fi
    local w=30 from=$(( (STEP_N - 1) * 30 / total )) to=$(( STEP_N * 30 / total )) f i bar
    printf "\n"
    for (( f = from; f <= to; f++ )); do
        bar=""
        for (( i = 0; i < w; i++ )); do
            if [ "$i" -lt "$f" ]; then grad_set "$i" "$w"; bar+="$GA━"; else bar+="$DIM─$RESET"; fi
        done
        printf "\r\e[K %s%s%d/%d%s  %s%s  %s%s%s" "$BOLD" "$(grad_at "$STEP_N" "$((total + 1))")" "$STEP_N" "$total" "$RESET" "$bar" "$RESET" "$BOLD" "$1" "$RESET"
        nap 0.02
    done
    printf "\n"
}

# a panel printed where the text is (the plain finish screen), in the middle across: the lines in PL
panel_inline() {
    local title=$1 w=$2 i
    term_size
    (( w > TC - 2 )) && w=$(( TC - 2 ))
    local inner=$(( w - 4 )) margin=$(( (TC - w) / 2 )); (( margin < 0 )) && margin=0
    local m; printf -v m '%*s' "$margin" ''
    vlen "$title"
    printf '%s%s╭─%s %s%s%s%s %s%s╮%s\n' "$m" "$T_BORDER" "$RESET" "$BOLD" "$T_ACC" "$title" "$RESET" "$T_BORDER" "$(rule_of $(( w - VL - 5 )))" "$RESET"
    for (( i = 0; i < ${#PL[@]}; i++ )); do
        fit "${PL[$i]}" "$inner"
        printf '%s%s│%s %s%s %s│%s\n' "$m" "$T_BORDER" "$RESET" "$FT" "$RESET" "$T_BORDER" "$RESET"
    done
    printf '%s%s╰%s╯%s\n' "$m" "$T_BORDER" "$(rule_of $(( w - 2 )))" "$RESET"
    INLINE_MARGIN=$m
}

# what the finish screen says, in DONE_LINES (formatted lines; the messages wrapped to `inner`)
completion_lines() {
    local inner=$1 line k
    DONE_LINES=("")
    if [ "$UPDATE_ONLY" = true ]; then grad_build "Monolith is up to date: $TARGET_VERSION ($TARGET_COMMIT)."
    else grad_build "Monolith $TARGET_VERSION ($TARGET_COMMIT) is installed."; fi
    # (the slogan only where the panel has room for it: cut off with "…" it says nothing)
    local tag="Pick your distro. Pick your window manager. Keep your desktop :3"
    if (( ${#tag} <= inner )); then DONE_LINES+=("${BOLD}${GL}" "${DIM}${tag}${RESET}" "")
    else DONE_LINES+=("${BOLD}${GL}" ""); fi
    if [ ${#FAILED_PKGS[@]} -gt 0 ]; then
        DONE_LINES+=("${BOLD}${C_RED}These packages failed to install:${RESET}")
        for k in "${FAILED_PKGS[@]}"; do DONE_LINES+=("  ${C_YELLOW}• ${k}${RESET}"); done
        DONE_LINES+=("")
    fi
    completion_msgs
    local i
    for i in "${!DONE_TEXT[@]}"; do
        [ "${DONE_KIND[$i]}" = warn ] && [[ "${DONE_TEXT[$i]}" == "These packages failed"* ]] && continue
        line="$(tfill "${DONE_TEXT[$i]}")"
        case "${DONE_KIND[$i]}" in warn) line="${C_YELLOW}⚠ ${line}${RESET}" ;; good) line="${T_ON}✓${RESET} ${line}" ;; esac
        wrap "$line" "$inner"
        for k in "${WRAP[@]}"; do DONE_LINES+=("$k"); done
        DONE_LINES+=("")
    done
}

do_reboot() { declare -f enable_later_services >/dev/null && enable_later_services; systemctl reboot 2>/dev/null || loginctl reboot 2>/dev/null || sudo reboot; }

# The finish screen: in the panel (Later / Restart now) after the install ran in it, else printed
draw_completion_screen() {
    local w=84
    if [ "${WIZ_ON:-false}" = true ] && wizard_done; then
        local pick=$DONE_PICK
        cleanup_terminal
        if [ "$UPDATE_ONLY" = true ]; then
            printf '%s%sMonolith is up to date (%s).%s\n' "$BOLD" "$C_GREEN" "$TARGET_VERSION" "$RESET"
        else
            printf '%s%sMonolith %s is installed.%s\n' "$BOLD" "$C_GREEN" "$TARGET_VERSION" "$RESET"
        fi
        [ ${#FAILED_PKGS[@]} -gt 0 ] && printf '%sThese packages failed to install: %s%s\n' "$C_RED" "${FAILED_PKGS[*]}" "$RESET"
        printf '%sWhat the install printed: %s%s\n' "$DIM" "$PROG_LOG" "$RESET"
        if [ "$pick" = reboot ]; then do_reboot
        elif [ "$UPDATE_ONLY" = true ] && command -v notify-send >/dev/null 2>&1; then
            notify-send -a "Monolith" "Monolith updated to $TARGET_VERSION" "Restart later so keybinds, login screen and services pick it up." 2>/dev/null || true
        fi
        return 0
    fi
    if [ "$TUI_ON" = true ]; then
        term_size
        (( w > TC - 2 )) && w=$(( TC - 2 ))
        completion_lines $(( w - 4 ))
        # (keys pressed while it installed thrown away: a stray Enter mustn't restart the PC)
        while read -rsn1 -t 0.05 _ 2>/dev/null; do :; done
        MENU_CUR=0
        local pick="" l
        while true; do
            menu_reset
            for l in "${DONE_LINES[@]}"; do menu_add line "$l"; done
            menu_add btn "Later" "" "Close the installer and keep going; restart whenever you like." later
            menu_add btn "Restart now" "" "Restart the computer now, so everything starts with the new version." reboot
            menu_show "$([ "$UPDATE_ONLY" = true ] && echo Updated || echo Done)" "$w"
            case "$MENU_PICK" in later|exit|reboot) pick=$MENU_PICK; break ;; esac
        done
        cleanup_terminal
        if [ "$UPDATE_ONLY" = true ]; then
            printf '%s%sMonolith is up to date (%s).%s\n' "$BOLD" "$C_GREEN" "$TARGET_VERSION" "$RESET"
        else
            printf '%s%sMonolith %s is installed.%s\n' "$BOLD" "$C_GREEN" "$TARGET_VERSION" "$RESET"
        fi
        [ ${#FAILED_PKGS[@]} -gt 0 ] && printf '%sThese packages failed to install: %s%s\n' "$C_RED" "${FAILED_PKGS[*]}" "$RESET"
        printf '%sWhat the install printed: %s%s\n' "$DIM" "$PROG_LOG" "$RESET"
        if [ "$pick" = reboot ]; then do_reboot
        elif [ "$UPDATE_ONLY" = true ] && command -v notify-send >/dev/null 2>&1; then
            notify-send -a "Monolith" "Monolith updated to $TARGET_VERSION" "Restart later so keybinds, login screen and services pick it up." 2>/dev/null || true
        fi
        return 0
    fi

    cleanup_terminal
    printf "\n"
    term_size
    (( w > TC - 2 )) && w=$(( TC - 2 ))
    completion_lines $(( w - 4 ))
    PL=("${DONE_LINES[@]}")
    panel_inline "Done" "$w"
    printf "\n"
    local choice=""
    if [ -t 0 ]; then
        read -r -p "${INLINE_MARGIN}  Restart your computer now? [y/N] " choice
    elif [ -e /dev/tty ]; then
        { read -r -p "${INLINE_MARGIN}  Restart your computer now? [y/N] " choice; } 2>/dev/null < /dev/tty
    fi
    [[ "$choice" =~ ^[Yy]$ ]] && do_reboot
    return 0
}
