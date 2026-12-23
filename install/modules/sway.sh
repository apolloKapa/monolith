#!/usr/bin/env bash
# Monolith as the shell on sway, only when chosen (the installer, or `monolith sway on`; `monolith
# sway off` undoes it). Your config stays yours: Monolith adds one line at its end that loads its own
# folder (~/.config/sway/monolith: start.conf, keys.conf), and turns off (comments out, marked
# "# monolith-off: ") the bars and other shells it starts. The whole folder is backed up first
# (~/.config/sway.before-monolith). The edits are sway_conf.py's.
#
# Keys, two ways (`monolith sway keys monolith|own`):
#   monolith  Monolith's layout, the same as on niri (the default); your other keys stay
#   own       your sway keys as they are; Monolith adds only its shell's keys on free ones, and
#             takes over the lock, menu, volume, brightness, media and Print keys

SWAY_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/sway"
SWAY_BACKUP="${XDG_CONFIG_HOME:-$HOME/.config}/sway.before-monolith"
SWAY_MODULES="$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")" && pwd)"
. "$SWAY_MODULES/keepsafe.sh"

sway_present() { command -v sway >/dev/null 2>&1; }

# (Monolith's files are there, and the config loads them: one put back from a copy has no line for
# them, and the files alone passed for "set up" while sway never read them)
sway_switched() { [ -f "$SWAY_DIR/monolith/keys" ] && grep -qsE '^[[:space:]]*include[[:space:]].*/monolith/' "$SWAY_DIR/config"; }

# Monolith's niri keymap (Settings' changes are in niri's own copy, when there is one). The installed
# copy before the repo's: on the BSDs it's the one with their volume keys (pm_fix_keys)
_sway_keymap() {
    local f
    # (sway's own copy first: where Settings keeps the shortcuts changed on sway)
    for f in "$SWAY_DIR/monolith/keymap.kdl" "${XDG_CONFIG_HOME:-$HOME/.config}/niri/config/keybinds.kdl" "$SWAY_MODULES/../niri-keybinds.kdl" \
             "$HOME/.local/share/monolith/install/niri-keybinds.kdl" "$SWAY_MODULES/../../config/niri/config/keybinds.kdl"; do
        [ -f "$f" ] && { echo "$f"; return; }
    done
}

_sway_monolith() { echo "${BIN_DIR:-$HOME/.local/bin}/monolith"; }

# sway's own check of the config as it is now (sway --validate), SWAY_SAID being what it said.
# 0: fine (or no sway to ask); 1: errors in the config; 2: it couldn't be checked
# (it starts a backend first: a headless one, so it works from inside another desktop or a text
# console; some versions answer 0 even when the config has errors, so they're read from what it says)
_sway_check() {
    SWAY_SAID=""
    sway_present || return 0
    local out rt rc errs='Error on line|Error\(s\) loading config|is a directory not a config file|Unable to (read|find) config'
    rt="${XDG_RUNTIME_DIR:-}"
    [ -n "$rt" ] && [ -d "$rt" ] || { rt="$(mktemp -d)" || return 2; }
    out="$(XDG_RUNTIME_DIR="$rt" WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
        sway --validate -c "$SWAY_DIR/config" 2>&1)"; rc=$?
    [ "$rt" != "${XDG_RUNTIME_DIR:-}" ] && rm -rf "$rt"
    if echo "$out" | grep -qE "$errs"; then
        SWAY_SAID="$(echo "$out" | grep -E "$errs" | sed 's/^[0-9:.]* *\[ERROR\] *\[[^]]*\] *//')"
        return 1
    fi
    [ "$rc" -eq 0 ] && return 0
    SWAY_SAID="$(echo "$out" | sed -e '/^[[:space:]]*$/d' -e 's/^[0-9:.]* *\[ERROR\] *\[[^]]*\] *//' | tail -n 1)"
    SWAY_SAID="${SWAY_SAID:-sway --validate: $rc}"
    return 2
}
# …after Monolith's change: only an error that wasn't there before ($1, what it said then) is
# one of the change's (a line's number may have moved). Not checkable: said, and gone on
_sway_accepts() {
    local new
    _sway_check
    case $? in
        0) return 0 ;;
        2) ks_warn "sway's own check of its config couldn't run ({}), so the new one isn't checked." "$SWAY_SAID"; return 0 ;;
    esac
    new="$(printf '%s\n' "$SWAY_SAID" | sed 's/ on line [0-9]*//' | grep -vxF -f <(printf '%s\n' "$1" | sed 's/ on line [0-9]*//'))"
    [ -n "$new" ] || return 0
    KS_WHY="$(printf '%s\n' "$SWAY_SAID" | head -n 1)"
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

sway_switch() {
    local mode="${1:-}"
    if ! sway_present; then
        echo -e "  ${C_YELLOW}sway:${RESET} sway isn't installed, nothing changed"
        return 1
    fi
    ks_try "$SWAY_DIR" _sway_switch "$mode"
}
_sway_switch() {
    local mode="${1:-}" km r before
    km="$(_sway_keymap)"
    [ -n "$km" ] || { echo -e "  ${C_RED}sway:${RESET} Monolith's keymap isn't here, nothing changed"; return 1; }
    before=""; [ -f "$SWAY_DIR/config" ] && { _sway_check; before="$SWAY_SAID"; }
    mode="${mode:-$(cat "$SWAY_DIR/monolith/keys" 2>/dev/null)}"
    if sway_switched; then
        # (an update: the keys made again, so they bring Monolith's changes)
        r="$(python3 "$SWAY_MODULES/sway_conf.py" keys "$SWAY_DIR" "$(_sway_monolith)" "${mode:-monolith}" "$km" 2>&1)" \
            || { ks_warn "{}: the new config wasn't accepted, so yours is as it was ({})." sway "$(printf '%s\n' "$r" | tail -n 1)"; return 1; }
        _sway_accepts "$before" || { ks_warn "{}: the new config wasn't accepted, so yours is as it was ({})." sway "$KS_WHY"; return 1; }
        echo -e "  ${C_CYAN}sway:${RESET} Monolith's part is up to date (${SWAY_DIR/#$HOME/\~}/monolith)"
        return 0
    fi
    # the whole folder first (an older backup is kept too)
    mkdir -p "$SWAY_DIR" && ks_backup "$SWAY_DIR" "$SWAY_BACKUP" \
        || { ks_warn "{} couldn't be backed up, so nothing was changed." "$(ks_short "$SWAY_DIR")"; return 1; }
    r="$(python3 "$SWAY_MODULES/sway_conf.py" on "$SWAY_DIR" "$(_sway_monolith)" "${mode:-monolith}" "$km" 2>&1)" \
        || { ks_warn "{}: the new config wasn't accepted, so yours is as it was ({})." sway "$(printf '%s\n' "$r" | tail -n 1)"; return 1; }
    _sway_accepts "$before" || { ks_warn "{}: the new config wasn't accepted, so yours is as it was ({})." sway "$KS_WHY"; return 1; }
    session_dbus_hint sway
    echo -e "  ${C_GREEN}sway:${RESET} Monolith starts there from your next login (${r#ok: })."
    echo -e "  Keys: $([ "${mode:-monolith}" = own ] && echo "your own" || echo "Monolith's") (monolith sway keys own|monolith). Backup: ${SWAY_BACKUP/#$HOME/\~}. Undo: monolith sway off"
}

# Monolith's part out of sway's config: the include line, its folder; the lines it turned off on again
sway_undo() {
    sway_switched || [ -d "$SWAY_DIR/monolith" ] || { echo "Monolith isn't set up as the sway shell."; return 0; }
    python3 "$SWAY_MODULES/sway_conf.py" off "$SWAY_DIR" >/dev/null || return 1
    [ -d "$SWAY_BACKUP" ] && echo "(your sway config from before Monolith is still in ${SWAY_BACKUP/#$HOME/\~})"
    echo "sway's config is back as it was: your old setup starts there again from your next login."
}
