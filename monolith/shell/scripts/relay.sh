#!/bin/sh
# relay.sh: from one desktop to another without logging out. A login lasts as long as the program
# it started. That's this script (start-bedrock and `monolith session` become it), so when a
# desktop ends because you picked another (Settings → Extras → Other desktops, monolith switch),
# the other one starts in the same login: no login screen, no password.
#
#   relay.sh start NAME   a desktop, and whatever is picked after it   (monolith session)
#   relay.sh next FROM    the one picked while FROM ran, just ended    (start-bedrock)
#   relay.sh run NAME     that desktop alone, in this process's place
#   relay.sh can          0: this login can change desktops in place
#
# What's picked is a note in the login's own runtime folder, written by the shell: the desktop,
# the one it's picked on, when. A desktop that can't start brings you back to the one you were on,
# and what it said is kept for the shell to show (monolith/switch-failed).
me="$HOME/.local/bin/monolith"; [ -x "$me" ] || me=$(command -v monolith 2>/dev/null)
rt="${XDG_RUNTIME_DIR:-/tmp/run-$(id -u)}"
note="$rt/monolith-next"
state="${XDG_STATE_HOME:-$HOME/.local/state}/monolith"
log="$state/session.log"

# what says that this login can change desktops. niri-session hands the whole environment to
# systemd's user manager, which may outlive the login: a later one, started without this script,
# thought it could, closed your windows and ended at the login screen
OURS="MONOLITH_RELAY MONOLITH_RELAY_CONSOLE MONOLITH_RELAY_FIRST BEDROCK_CURSOR"
leave() {
    # shellcheck disable=SC2086
    [ -d /run/systemd/system ] && command -v systemctl >/dev/null 2>&1 && systemctl --user unset-environment $OURS >/dev/null 2>&1
    exit "$1"
}

known() { case "$1" in bedrock | niri | hyprland | sway | mango | driftwm | umbriel) return 0 ;; esac; return 1; }

# the note, taken once: `to` and `from`. An old one (a computer that went down on the way) doesn't count
take() {
    to=""; from=""
    [ -f "$note" ] && [ -O "$note" ] || return 1
    read -r to from at < "$note" 2>/dev/null
    rm -f "$note"
    case "$at" in "" | *[!0-9]*) to="" ;; esac
    known "$to" || { to=""; return 1; }
    known "$from" || from=""
    age=$(($(date +%s) - at))
    [ "$age" -ge -5 ] && [ "$age" -le 180 ] || { to=""; return 1; }
}

# a desktop's own entry on the login screen: what it starts there, and by which name
entry() {
    for d in ${MONOLITH_SESSIONS_DIR:-/usr/local/share/wayland-sessions /usr/share/wayland-sessions /run/current-system/sw/share/wayland-sessions}; do
        [ -f "$d/$1.desktop" ] && { echo "$d/$1.desktop"; return 0; }
    done
    return 1
}
field() { sed -n "/^\[Desktop Entry\]/,/^\[/s/^$2=//p" "$1" | head -n 1; }

# nothing of the desktop before is left in the environment: a compositor that finds a
# WAYLAND_DISPLAY opens as a window in it, and apps look for one that's gone
clean() {
    unset WAYLAND_DISPLAY DISPLAY XAUTHORITY WAYLAND_SOCKET NIRI_SOCKET HYPRLAND_INSTANCE_SIGNATURE HYPRLAND_CMD SWAYSOCK I3SOCK \
        MANGO_INSTANCE_SIGNATURE BEDROCK_SOCKET UMBRIEL_SOCKET DRIFTWM_SOCKET XDG_CURRENT_DESKTOP XDG_SESSION_DESKTOP DESKTOP_SESSION \
        ELECTRON_OZONE_PLATFORM_HINT BEDROCK_SAFE_WHY
    # (Bedrock's safe mode draws on the processor: not the next desktop too)
    [ -n "${BEDROCK_SAFE:-}" ] && unset BEDROCK_SAFE LIBGL_ALWAYS_SOFTWARE GBM_ALWAYS_SOFTWARE
    # (the cursor start-bedrock chose, not one of your own)
    [ -n "${BEDROCK_CURSOR:-}" ] && unset BEDROCK_CURSOR XCURSOR_THEME XCURSOR_SIZE
    # (systemd's user manager outlives a desktop: its portals and its environment are the old one's)
    if [ -d /run/systemd/system ] && command -v systemctl >/dev/null 2>&1; then
        systemctl --user stop graphical-session.target 'xdg-desktop-portal*.service' >/dev/null 2>&1
        systemctl --user unset-environment WAYLAND_DISPLAY DISPLAY NIRI_SOCKET HYPRLAND_INSTANCE_SIGNATURE SWAYSOCK MANGO_INSTANCE_SIGNATURE \
            BEDROCK_SOCKET UMBRIEL_SOCKET DRIFTWM_SOCKET XDG_CURRENT_DESKTOP XDG_SESSION_DESKTOP $OURS >/dev/null 2>&1
        systemctl --user reset-failed >/dev/null 2>&1
    fi
}

# a desktop in this process's place, as the login screen would start it
run() {
    export XDG_SESSION_TYPE=wayland MONOLITH_RELAY=1
    # (from a text console: monolith session's own way, which has what a console login lacks)
    if [ -n "${MONOLITH_RELAY_CONSOLE:-}" ]; then exec "$me" session --run "$1"; fi
    if [ "$1" = bedrock ]; then
        [ -x "$HOME/.local/bin/start-bedrock" ] && BEDROCK_LOGIN_REENTRY=1 exec "$HOME/.local/bin/start-bedrock"
        exec "$me" session --run bedrock
    fi
    if e=$(entry "$1"); then
        cmd=$(field "$e" Exec | sed 's/%%/\n/g; s/ *%[a-zA-Z]//g; s/\n/%/g')
        names=$(field "$e" DesktopNames | sed 's/;*$//; s/;/:/g')
        [ -n "$names" ] || names=$(field "$e" Name)
        export XDG_CURRENT_DESKTOP="$names" XDG_SESSION_DESKTOP="$names" DESKTOP_SESSION="$1"
        if [ -n "$cmd" ]; then
            # (no session bus and an entry that starts none: one of its own, as the others have)
            case "$cmd" in *dbus-run-session*) ;; *)
                [ -z "${DBUS_SESSION_BUS_ADDRESS:-}" ] && command -v dbus-run-session >/dev/null 2>&1 && cmd="dbus-run-session -- $cmd" ;;
            esac
            exec sh -c "exec $cmd"
        fi
    fi
    exec "$me" session --run "$1"
}

# a desktop, waited for; a signal that ends the login is passed on
once() {
    t0=$(date +%s); told=""
    exec 4<&0
    ( clean; run "$1" ) <&4 4<&- 5>&- &
    pid=$!
    exec 4<&-
    trap 'told=1; kill -TERM "$pid" 2>/dev/null' HUP TERM INT
    wait "$pid"; code=$?
    while kill -0 "$pid" 2>/dev/null; do wait "$pid"; code=$?; done
    trap - HUP TERM INT
    took=$(($(date +%s) - t0))
}
say() { echo "$(date '+%F %T') $*"; }

relay() {
    mkdir -p "$state" 2>/dev/null
    [ "$(wc -c 2>/dev/null < "$log" || echo 0)" -gt 300000 ] && mv -f "$log" "$log.old"
    export MONOLITH_RELAY=1
    # (its words, and the desktop's, kept: the console's text would show between two desktops. The
    # console itself stays at hand, for why the first one couldn't start)
    con=""; [ -n "${MONOLITH_RELAY_CONSOLE:-}" ] && [ -t 2 ] && exec 5>&2 && con=1
    exec >> "$log" 2>&1
    while :; do
        now=$to; was=$from
        # (nothing to go back to: start-bedrock says itself why it stopped)
        if [ -z "$was" ]; then export MONOLITH_RELAY_FIRST=1; else unset MONOLITH_RELAY_FIRST; fi
        say "== $now starts${was:+ (from $was)}"
        printf '%s\n' "$now" > "$state/session" 2>/dev/null
        lines=$(wc -l < "$log")
        once "$now"
        say "== $now ended after $took s (code $code)"
        [ -n "$told" ] && leave 0
        take && continue
        # (gone at once with nothing picked: it couldn't start. Back to the one before, with why)
        if [ -n "$was" ] && [ "$was" != "$now" ] && { [ "$took" -lt 4 ] || { [ "$took" -lt 15 ] && [ "$code" -ne 0 ]; }; }; then
            esc=$(printf '\033')
            { printf '%s\t%s\t%s\n' "$now" "$was" "$code"
              tail -n "+$((lines + 1))" "$log" | sed "s/${esc}\[[0-9;?]*[a-zA-Z]//g" | grep -v '^[0-9-]* [0-9:]* == ' | tail -n 12
            } > "$state/switch-failed" 2>/dev/null
            say "== $now couldn't start: back to $was"
            to=$was; from=""
            continue
        fi
        if [ -n "$con" ] && [ "$code" -ne 0 ] && [ "$took" -lt 30 ]; then
            esc=$(printf '\033')
            { echo "$now stopped (code $code). The end of what it said, $log:"
              tail -n "+$((lines + 1))" "$log" | sed "s/${esc}\[[0-9;?]*[a-zA-Z]//g" | grep -v '^[0-9-]* [0-9:]* == ' | tail -n 12
              [ "$now" != bedrock ] || echo "More: ${XDG_STATE_HOME:-$HOME/.local/state}/bedrock/bedrock.log"; } >&5
        fi
        # (never 1: SDDM takes that for a wrong password and shows no login screen again)
        [ "$code" = 1 ] && [ -z "${MONOLITH_RELAY_CONSOLE:-}" ] && code=2
        leave "$code"
    done
}

case "${1:-}" in
    can) [ -n "${MONOLITH_RELAY:-}" ] ;;
    run) known "${2:-}" || exit 1; run "$2" ;;
    start) known "${2:-}" || exit 1; to=$2; from=""; rm -f "$note"; relay ;;
    next) take || exit 0; [ -n "$from" ] || from=${2:-}; relay ;;
    *) sed -n '2,15p' "$0"; exit 1 ;;
esac
