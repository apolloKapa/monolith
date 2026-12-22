#!/usr/bin/env bash
# Monolith as the shell on DriftWM, only when chosen (the installer, or `monolith driftwm on`;
# `monolith driftwm off` undoes it). DriftWM reads one file, ~/.config/driftwm/config.toml, with no
# includes, so Monolith makes that file (scripts/drift_conf.py) from yours, which it keeps as it
# was in ~/.config/driftwm/monolith/my-config.toml, the one to edit from then on. The whole folder
# is backed up first (~/.config/driftwm.before-monolith).
#
# Keys, two ways (`monolith driftwm keys monolith|own`):
#   monolith  Monolith's layout, the same as on niri, over DriftWM's own (its zoom, panning and
#             bookmarks stay where Monolith has nothing on a key). The default.
#   own       DriftWM's keys as they are; Monolith adds only its shell's keys on free ones, and
#             takes over the lock, volume, brightness, media and Print keys (its launcher key opens
#             Monolith's launcher).
# Either way a key in your my-config.toml wins.

DRIFT_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/driftwm"
DRIFT_BACKUP="$DRIFT_DIR.before-monolith"
DRIFT_MODULES="$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")" && pwd)"
. "$DRIFT_MODULES/keepsafe.sh"

drift_present() { command -v driftwm >/dev/null 2>&1; }

drift_switched() { [ -f "$DRIFT_DIR/monolith/keys" ]; }

# Settings' script for DriftWM (scripts/drift_conf.py): the repo's, or the installed copy
_drift_conf() {
    local f
    for f in "$DRIFT_MODULES/../../monolith/shell/scripts/drift_conf.py" "$DRIFT_MODULES/../../shell/scripts/drift_conf.py" "$HOME/.local/share/monolith/shell/scripts/drift_conf.py"; do
        [ -f "$f" ] && { echo "$f"; return; }
    done
}

# DriftWM's config made again from yours and Monolith's (at each login too: `monolith start --login`)
drift_build() {
    local src r
    src="$(_drift_conf)"
    [ -n "$src" ] || { KS_WHY="Monolith's files aren't here"; echo "Monolith's drift_conf.py isn't here" >&2; return 1; }
    r="$(python3 "$src" build "$@")"
    case "$r" in
        *'"ok": true'*)
            # (a config.toml changed by hand since it was made: kept, and where)
            KS_KEPT="$(printf '%s' "$r" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("kept", ""))' 2>/dev/null)"
            [ -n "$KS_KEPT" ] && ks_warn "{}: config.toml had changes made by hand; they are kept in {}." DriftWM "$(ks_short "$KS_KEPT")"
            return 0 ;;
    esac
    KS_WHY="$(printf '%s' "$r" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("error", "?"))' 2>/dev/null)"
    KS_WHY="${KS_WHY:-${r:-?}}"
    echo "DriftWM refused the config: $KS_WHY" >&2
    return 1
}

# Without systemd, a desktop's login entry (wayland-sessions/*.desktop) starting it bare leaves it
# with no D-Bus session: Monolith makes one for itself and the portals, but what the desktop's keys
# start doesn't know it, and apps using libdbus (browsers, Discord) start a bus of their own. Screen
# sharing then goes nowhere. Said, with the line that wraps the entry in dbus-run-session (root's)
session_dbus_hint() {
    local name="$1" f
    [ -d /run/systemd/system ] && return 0
    for f in /usr/local/share/wayland-sessions/"$name".desktop /usr/share/wayland-sessions/"$name".desktop; do
        [ -f "$f" ] || continue
        grep -q '^Exec=.*dbus-run-session' "$f" && return 0
        echo -e "  ${C_YELLOW}[ WARN ]${RESET} The login screen starts ${name} without a D-Bus session (no systemd here): sound works"
        echo -e "         (Monolith makes one), but screen sharing in browsers and Discord won't. To fix it, run:"
        echo -e "         ${C_BOLD:-}sudo sed -i 's|^Exec=|Exec=dbus-run-session -- |' $f${RESET}"
        return 0
    done
}

drift_switch() {
    local mode="${1:-}"
    if ! drift_present; then
        echo -e "  ${C_YELLOW}DriftWM:${RESET} driftwm isn't installed, nothing changed"
        return 1
    fi
    ks_try "$DRIFT_DIR" _drift_switch "$mode"
}
_drift_switch() {
    local mode="${1:-}"
    mkdir -p "$DRIFT_DIR" || return 1
    if drift_switched; then
        # (an update: the config made again, so it brings Monolith's fixes)
        drift_build ${mode:+--keys "$mode"} 2>/dev/null || { ks_warn "{}: the new config wasn't accepted, so yours is as it was ({})." DriftWM "$KS_WHY"; return 1; }
        echo -e "  ${C_CYAN}DriftWM:${RESET} Monolith's config is up to date (${DRIFT_DIR/#$HOME/\~}/config.toml, yours: monolith/my-config.toml)"
        return 0
    fi
    # the whole folder first (an older backup is kept too)
    ks_backup "$DRIFT_DIR" "$DRIFT_BACKUP" \
        || { ks_warn "{} couldn't be backed up, so nothing was changed." "$(ks_short "$DRIFT_DIR")"; return 1; }
    mkdir -p "$DRIFT_DIR/monolith" || return 1
    # (a my-config.toml from a setup that didn't work out, and a config.toml you changed since: yours
    # as it is now is the one to start from, the older one stays beside it)
    local my="$DRIFT_DIR/monolith/my-config.toml"
    if [ -f "$my" ] && [ -f "$DRIFT_DIR/config.toml" ] && ! head -n 1 "$DRIFT_DIR/config.toml" | grep -q '^# Made by Monolith' \
        && ! ks_same "$my" "$DRIFT_DIR/config.toml"; then
        mv "$my" "$(ks_free "$my.earlier")" || return 1
    fi
    if [ ! -f "$my" ]; then
        if [ -f "$DRIFT_DIR/config.toml" ]; then
            ks_copy "$DRIFT_DIR/config.toml" "$my" || { ks_warn "{} couldn't be backed up, so nothing was changed." "$(ks_short "$DRIFT_DIR/config.toml")"; return 1; }
        else
            printf '%s\n' "# Your own DriftWM config (same format as config.toml: see \`driftwm --help\` and its docs)." \
                "# Monolith makes ~/.config/driftwm/config.toml from this file and its own parts; a key bound" \
                "# here wins over Monolith's. Made again at each login, or now with: monolith driftwm on" > "$my" || return 1
        fi
    fi
    drift_build --keys "${mode:-monolith}" 2>/dev/null || { ks_warn "{}: the new config wasn't accepted, so yours is as it was ({})." DriftWM "$KS_WHY"; return 1; }
    session_dbus_hint driftwm
    echo -e "  ${C_GREEN}DriftWM:${RESET} Monolith starts there from your next login. Your config is now ${DRIFT_DIR/#$HOME/\~}/monolith/my-config.toml"
    echo -e "  (edit that one). Keys: $([ "${mode:-monolith}" = own ] && echo "DriftWM's own" || echo "Monolith's") (monolith driftwm keys own|monolith). Backup: ${DRIFT_BACKUP/#$HOME/\~}. Undo: monolith driftwm off"
}

# put DriftWM's config back as it was before Monolith took over
drift_undo() {
    if [ -d "$DRIFT_BACKUP" ]; then
        ks_undo "$DRIFT_DIR" "$DRIFT_BACKUP" "$DRIFT_DIR.with-monolith" || { echo "DriftWM's config couldn't be put back; nothing was changed." >&2; return 1; }
        [ -n "$KS_KEPT" ] && echo "(the config as Monolith left it is in $(ks_short "$KS_KEPT"))"
    else
        [ -d "$DRIFT_DIR/monolith" ] || { echo "Monolith isn't set up as the DriftWM shell."; return 0; }
        # (no backup: yours back from my-config.toml. First what you changed by hand in config.toml,
        # now and earlier, copied out of Monolith's folder: the folder goes)
        local own=() my="$DRIFT_DIR/monolith/my-config.toml" new="$DRIFT_DIR/config.toml.monolith-new" src
        src="$(_drift_conf)"
        # (a config.toml that isn't Monolith's: you put your own back, and it stays; my-config.toml is kept)
        if [ -f "$DRIFT_DIR/config.toml" ] && ! head -n 1 "$DRIFT_DIR/config.toml" | grep -q '^# Made by Monolith'; then own=("$my"); fi
        { [ -z "$src" ] || python3 "$src" keep-edited >/dev/null 2>&1; } \
            && ks_keep "$DRIFT_DIR.kept-from-monolith" "$DRIFT_DIR"/monolith/config.toml.edited* "$DRIFT_DIR"/monolith/my-config.toml.earlier* "${own[@]}" \
            || { ks_warn "{}: your own changes couldn't be copied out of Monolith's folder, so {} stays." DriftWM "$(ks_short "$DRIFT_DIR/monolith")" >&2; return 1; }
        [ -n "$KS_KEPT" ] && echo "  DriftWM: your own changes from Monolith's folder are kept in $(ks_short "$KS_KEPT")" >&2
        if [ ${#own[@]} -gt 0 ]; then :
        elif [ -f "$my" ]; then
            rm -f "$new"
            ks_copy "$my" "$new" && mv -f "$new" "$DRIFT_DIR/config.toml" \
                || { ks_warn "{}: your config couldn't be put back. It is {}." DriftWM "$(ks_short "$my")" >&2; return 1; }
        else rm -f "$DRIFT_DIR/config.toml"; fi
        rm -rf "$DRIFT_DIR/monolith"
    fi
    echo "DriftWM's config is back as it was: your old setup starts there again from your next login."
}
