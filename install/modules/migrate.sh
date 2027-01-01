#!/usr/bin/env bash
# Other shells on the same PC. Monolith is its own shell with its own files (~/.local/share/monolith,
# ~/.config/monolith, ~/.local/state/monolith, the monolith command): it never stops, moves or edits
# another shell, its files, or the configs of other compositors. When Serpantinum is installed it
# keeps running in its own sessions (e.g. Hyprland) and Monolith runs in niri next to it.

OTHER_SHELL="serpantinum"

other_shell_installed() {
    [ -d "$HOME/.local/share/$OTHER_SHELL" ] || [ -d "$HOME/.config/$OTHER_SHELL" ] \
        || command -v "${OTHER_SHELL}d" &>/dev/null || [ -e "/usr/local/bin/${OTHER_SHELL}d" ] \
        || { command -v pacman &>/dev/null && pacman -Qq "$OTHER_SHELL" "$OTHER_SHELL-git" &>/dev/null; }
}

# Serpantinum themes kitty and cava too (fastfetch is always Monolith's): on a new Monolith settings file, leave those to
# it (Settings -> Theme -> Apps can switch them back on)
share_with_other_shell() {
    other_shell_installed || return 0
    local f="$HOME/.config/monolith/settings.json"
    echo -e "  ${C_CYAN}other shell:${RESET} Serpantinum is installed; it's left as it is"
    [ -f "$f" ] || return 0
    jq -e '.theme.terminalColors != null' "$f" &>/dev/null && return 0
    local tmp
    tmp="$(mktemp)" && jq '.theme = ((.theme // {}) + {terminalColors: false})' "$f" > "$tmp" && [ -s "$tmp" ] && file_write "$f" < "$tmp"
    rm -f "$tmp"
    echo -e "  ${C_CYAN}other shell:${RESET} kitty and cava keep Serpantinum's colours"
}

# Another shell or bar started by systemd (a user service) or by XDG autostart: the configs Monolith
# makes don't start it, but those do, and it ran next to Monolith (two bars, two notification
# daemons). It's kept out of the sessions of the desktops Monolith is set up on only: a systemd
# drop-in (ConditionEnvironment) or NotShowIn= on the autostart entry. Other desktops still start it,
# and deleting the one file put there undoes it. Running now in this session, when it's one of
# those: stopped. Which it is is told by what it runs (other_shells.py), and what was changed is
# noted for `monolith remove`: ~/.local/state/monolith/quieted, tabs between:
#   unit       the drop-in's path
#   autostart  the entry's path   the names Monolith added ("niri;Niri;")   copied (Monolith's copy of the system's) or edited
# (the names uninstall.sh knows an entry of an older install by)
OTHER_SHELLS_RX='noctalia|caelestia|illogical|end-4|dms|dankmaterial|inir|serpantinum|ryoku|hyprpanel|waybar|ags|astal|eww|nwg-panel|nwg-dock|ironbar|yambar|swaync|mako|dunst|fnott|hyprpaper|swww|awww|swaybg|mpvpaper|wpaperd'

# other shells' processes, services and autostart entries, recognised by what they run
# (shell/scripts/other_shells.py: qs -c / --config / -p with Noctalia's, Caelestia's … config, their
# own programs)
MIGRATE_DIR="$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")" && pwd)"
other_shells_py() {
    local f
    for f in "$MIGRATE_DIR/../../monolith/shell/scripts/other_shells.py" "$HOME/.local/share/monolith/shell/scripts/other_shells.py"; do
        [ -f "$f" ] && { python3 "$f" "$@"; return; }
    done
    return 1
}

# the desktops Monolith is the shell of: the one being set up, and the others it was set up on
# before. Other shells are kept out of these sessions only: their own desktop (Serpantinum's
# Hyprland while Monolith goes on niri) is left exactly as it was
monolith_desktops() {
    local out=" ${DESKTOP:-niri} "
    { declare -f hypr_switched >/dev/null && hypr_switched; } && out+="hyprland "
    { declare -f mango_switched >/dev/null && mango_switched; } && out+="mango "
    { declare -f sway_switched >/dev/null && sway_switched; } && out+="sway "
    { declare -f drift_switched >/dev/null && drift_switched; } && out+="driftwm "
    { declare -f umb_switched >/dev/null && umb_switched; } && out+="umbriel "
    # (Bedrock is Monolith's own: it starts nothing else)
    { declare -f bedrock_present >/dev/null && bedrock_present; } && out+="bedrock "
    other_shells_py monolith niri "${XDG_CONFIG_HOME:-$HOME/.config}/niri" 2>/dev/null && out+="niri "
    echo "$out"
}
# how a desktop calls itself in XDG_CURRENT_DESKTOP, a name each (what NotShowIn= goes by), and
# whole, as systemd compares it (a login screen joins them: sway:wlroots)
desktop_session_names() { case "$1" in niri) echo "niri Niri" ;; hyprland) echo Hyprland ;; mango) echo mango ;; sway) echo sway ;; driftwm) echo "driftwm DriftWM" ;; umbriel) echo "Umbriel umbriel" ;; bedrock) echo Bedrock ;; esac; }
desktop_session_whole() { desktop_session_names "$1"; case "$1" in mango) echo mango:wlroots ;; sway) echo "sway:wlroots sway:wlroots:swayfx" ;; esac; }
# the desktop this session is
session_desktop() {
    [ -n "${BEDROCK_SOCKET:-}" ] && { echo bedrock; return; }
    case "${XDG_CURRENT_DESKTOP:-}" in
        *[Bb]edrock*) echo bedrock ;; *[Nn]iri*) echo niri ;; *Hyprland*) echo hyprland ;; *mango*) echo mango ;;
        *[Uu]mbriel*) echo umbriel ;; *[Dd]rift[Ww][Mm]*) echo driftwm ;; *sway*) echo sway ;;
        "") if [ -n "${NIRI_SOCKET:-}" ]; then echo niri
            elif [ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]; then echo hyprland
            elif [ -n "${MANGO_INSTANCE_SIGNATURE:-}" ]; then echo mango
            elif [ -n "${UMBRIEL_SOCKET:-}" ]; then echo umbriel
            elif [ -n "${SWAYSOCK:-}" ]; then echo sway; fi ;;
    esac
}

# a line in the list of what was changed, once
_quiet_note() {
    local f="${STATE_DIR:-$HOME/.local/state/monolith}/quieted"
    mkdir -p "$(dirname "$f")" && { grep -qxF -- "$1" "$f" 2>/dev/null || printf '%s\n' "$1" >> "$f"; }
}

quiet_other_shells() {
    local quieted=() mine d n conds="" names="" here=false now conf="${XDG_CONFIG_HOME:-$HOME/.config}"
    mine="$(monolith_desktops)"
    for d in niri hyprland mango sway driftwm umbriel bedrock; do
        [[ "$mine" == *" $d "* ]] || continue
        # (in small letters too: Ryoku hands its services the desktop's name that way at times)
        for n in $(desktop_session_whole "$d"); do
            conds+="ConditionEnvironment=!XDG_CURRENT_DESKTOP=$n"$'\n'
            [ "${n,,}" = "$n" ] || [[ "$conds" == *"=${n,,}"$'\n'* ]] || conds+="ConditionEnvironment=!XDG_CURRENT_DESKTOP=${n,,}"$'\n'
        done
        for n in $(desktop_session_names "$d"); do names+="$n;"; done
    done
    [ -n "$names" ] || return 0
    # (this session: one of Monolith's, so what runs in it now may be stopped)
    now="$(session_desktop)"
    [ -n "$now" ] && [[ "$mine" == *" $now "* ]] && here=true
    # systemd user services
    local unit state active pid dir list
    if command -v systemctl &>/dev/null && systemctl --user show-environment &>/dev/null && list="$(other_shells_py units --wide 2>/dev/null)"; then
        while IFS=$'\t' read -r unit _ _ state active pid; do
            [ -n "$unit" ] && [[ "$state" == enabled* ]] || continue
            dir="$conf/systemd/user/$unit.d"
            if ! { mkdir -p "$dir" && printf '%s\n%s\n%s\n%s' "# Monolith's installer: not started in the sessions where Monolith is the shell (other desktops" \
                "# still start it). Delete this file and run \`systemctl --user daemon-reload\` to undo." "[Unit]" "$conds" > "$dir/monolith-off.conf"; } 2>/dev/null; then
                install_warn "$(T "{} couldn't be kept out of Monolith's sessions: {} can't be written" "$unit" "${dir/#$HOME/\~}")"
                continue
            fi
            _quiet_note "unit"$'\t'"$dir/monolith-off.conf"
            quieted+=("$unit (systemd)")
            # (running in this session: another one's stays)
            [ "$here" = true ] && [ "$active" = active ] && other_shells_py here "$pid" && systemctl --user stop --no-block "$unit" 2>/dev/null
        done <<<"$list"
        # (one kept out by an older version that isn't a shell at all, a clock or a backup of its folder: let back in)
        for dir in "$conf"/systemd/user/*.service.d/monolith-off.conf; do
            [ -f "$dir" ] || continue
            unit="$(basename "$(dirname "$dir")" .d)"
            grep -q "^$(printf '%s' "$unit" | sed 's/[.[*^$\\]/\\&/g')"$'\t' <<<"$list" && continue
            systemctl --user cat "$unit" &>/dev/null || continue
            rm -f "$dir"; rmdir "$(dirname "$dir")" 2>/dev/null
        done
        systemctl --user daemon-reload 2>/dev/null
    fi
    # XDG autostart entries: yours, and the system's you have none of the same name for (yours is
    # what runs then), which get a copy in yours
    local f dst added how
    local -A seen=()
    for f in "$conf/autostart/"*.desktop /etc/xdg/autostart/*.desktop /usr/local/etc/xdg/autostart/*.desktop; do
        [ -f "$f" ] || continue
        n="$(basename "$f")"
        [ -z "${seen[$n]:-}" ] || continue
        seen[$n]=1
        other_shells_py entry "$f" --wide &>/dev/null || continue
        dst="$conf/autostart/$n"; how=edited
        [ "$f" = "$dst" ] || how=copied
        if ! added="$(other_shells_py exclude "$f" "$dst" "$names" 2>/dev/null)"; then
            install_warn "$(T "{} couldn't be kept out of Monolith's sessions: {} can't be written" "$n" "${dst/#$HOME/\~}")"
            continue
        fi
        # (only Monolith's desktops added; ones already there kept)
        [ -n "$added" ] || continue
        _quiet_note "autostart"$'\t'"$dst"$'\t'"$added"$'\t'"$how"
        quieted+=("$n (autostart)")
    done
    # running now in this session, started some other way: stopped. This session's only: one that
    # can't be told to be isn't touched. (Serpantinum keeps running in its own sessions)
    if [ "$here" = true ]; then
        local stopped
        stopped="$(other_shells_py stop --session --except Serpantinum 2>/dev/null)"
        active="$(other_shells_py stop --session --wide --shell ags 2>/dev/null)"; stopped+="${active:+${stopped:+ }$active}"
        [ -n "$stopped" ] && quieted+=("running: $stopped")
    fi
    [ ${#quieted[@]} -eq 0 ] && return 0
    echo -e "  ${C_CYAN}other shells:${RESET} kept out of Monolith's sessions (${names//;/ }): ${quieted[*]}"
}
