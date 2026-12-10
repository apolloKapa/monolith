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

DRIFT_DIR="$HOME/.config/driftwm"
DRIFT_BACKUP="$HOME/.config/driftwm.before-monolith"
DRIFT_MODULES="$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")" && pwd)"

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
    [ -n "$src" ] || { echo "Monolith's drift_conf.py isn't here" >&2; return 1; }
    r="$(python3 "$src" build "$@")"
    case "$r" in *'"ok": true'*) return 0 ;; esac
    echo "$r" | python3 -c 'import json,sys; print("DriftWM refused the config: " + json.load(sys.stdin).get("error", "?"))' 2>/dev/null >&2 || echo "$r" >&2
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
    mkdir -p "$DRIFT_DIR"
    if drift_switched; then
        # (an update: the config made again, so it brings Monolith's fixes)
        drift_build ${mode:+--keys "$mode"} || return 1
        echo -e "  ${C_CYAN}DriftWM:${RESET} Monolith's config is up to date (${DRIFT_DIR/#$HOME/\~}/config.toml, yours: monolith/my-config.toml)"
        return 0
    fi
    # the whole folder, once (a later reinstall keeps the first, untouched copy); none: a note
    # that there was none, so undo removes what Monolith made
    if [ ! -e "$DRIFT_BACKUP" ]; then
        cp -a "$DRIFT_DIR" "$DRIFT_BACKUP" || { echo -e "  ${C_RED}DriftWM:${RESET} couldn't back up $DRIFT_DIR, nothing changed"; return 1; }
        [ -n "$(ls -A "$DRIFT_BACKUP")" ] || touch "$DRIFT_BACKUP/.was-empty"
    fi
    mkdir -p "$DRIFT_DIR/monolith"
    if [ ! -f "$DRIFT_DIR/monolith/my-config.toml" ]; then
        if [ -f "$DRIFT_DIR/config.toml" ]; then
            cp "$DRIFT_DIR/config.toml" "$DRIFT_DIR/monolith/my-config.toml"
        else
            printf '%s\n' "# Your own DriftWM config (same format as config.toml: see \`driftwm --help\` and its docs)." \
                "# Monolith makes ~/.config/driftwm/config.toml from this file and its own parts; a key bound" \
                "# here wins over Monolith's. Made again at each login, or now with: monolith driftwm on" > "$DRIFT_DIR/monolith/my-config.toml"
        fi
    fi
    if ! drift_build --keys "${mode:-monolith}"; then
        rm -f "$DRIFT_DIR/monolith/keys"
        echo -e "  ${C_RED}DriftWM:${RESET} nothing changed (your config is as it was)"
        return 1
    fi
    session_dbus_hint driftwm
    echo -e "  ${C_GREEN}DriftWM:${RESET} Monolith starts there from your next login. Your config is now ${DRIFT_DIR/#$HOME/\~}/monolith/my-config.toml"
    echo -e "  (edit that one). Keys: $([ "${mode:-monolith}" = own ] && echo "DriftWM's own" || echo "Monolith's") (monolith driftwm keys own|monolith). Backup: ${DRIFT_BACKUP/#$HOME/\~}. Undo: monolith driftwm off"
}

# put DriftWM's config back as it was before Monolith took over
drift_undo() {
    if [ -d "$DRIFT_BACKUP" ]; then
        local keep="$HOME/.config/driftwm.with-monolith"
        rm -rf "$keep"
        mv "$DRIFT_DIR" "$keep" || return 1
        if [ -f "$DRIFT_BACKUP/.was-empty" ]; then rm -rf "$DRIFT_BACKUP"; mkdir -p "$DRIFT_DIR"
        else mv "$DRIFT_BACKUP" "$DRIFT_DIR"; fi
        echo "(the config as Monolith left it is in ${keep/#$HOME/\~})"
    else
        drift_switched || { echo "Monolith isn't set up as the DriftWM shell."; return 0; }
        # (no backup: yours back from my-config.toml)
        if [ -f "$DRIFT_DIR/monolith/my-config.toml" ]; then cp "$DRIFT_DIR/monolith/my-config.toml" "$DRIFT_DIR/config.toml"; else rm -f "$DRIFT_DIR/config.toml"; fi
        rm -rf "$DRIFT_DIR/monolith"
    fi
    echo "DriftWM's config is back as it was: your old setup starts there again from your next login."
}
