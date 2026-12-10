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

sway_present() { command -v sway >/dev/null 2>&1; }

sway_switched() { [ -f "$SWAY_DIR/monolith/keys" ]; }

# Monolith's niri keymap (Settings' changes are in niri's own copy, when there is one)
_sway_keymap() {
    local f
    for f in "${XDG_CONFIG_HOME:-$HOME/.config}/niri/config/keybinds.kdl" "$SWAY_MODULES/../niri-keybinds.kdl" \
             "$SWAY_MODULES/../../config/niri/config/keybinds.kdl" "$HOME/.local/share/monolith/install/niri-keybinds.kdl"; do
        [ -f "$f" ] && { echo "$f"; return; }
    done
}

_sway_monolith() { echo "${BIN_DIR:-$HOME/.local/bin}/monolith"; }

# sway's own check of the config as it is now (sway --validate); no sway: taken as fine
# (it starts a backend first: a headless one, so it works from inside another desktop or a text
# console; it answers 0 even when the config has errors, so they're read from what it says)
_sway_check() {
    sway_present || return 0
    local out rt
    rt="${XDG_RUNTIME_DIR:-}"
    [ -n "$rt" ] && [ -d "$rt" ] || { rt="$(mktemp -d)" || return 0; }
    out="$(XDG_RUNTIME_DIR="$rt" WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
        sway --validate -c "$SWAY_DIR/config" 2>&1)"
    [ "$rt" != "${XDG_RUNTIME_DIR:-}" ] && rm -rf "$rt"
    echo "$out" | grep -qE "Error on line|Error\(s\) loading config|is a directory not a config file|Unable to (read|find) config" || return 0
    echo "$out" | grep -E "Error on line|Error\(s\)|is a directory" | sed 's/^[0-9:.]* *\[ERROR\] *\[[^]]*\] *//' | head -n 5 >&2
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
    local mode="${1:-}" km r
    if ! sway_present; then
        echo -e "  ${C_YELLOW}sway:${RESET} sway isn't installed, nothing changed"
        return 1
    fi
    km="$(_sway_keymap)"
    [ -n "$km" ] || { echo -e "  ${C_RED}sway:${RESET} Monolith's keymap isn't here, nothing changed"; return 1; }
    if sway_switched; then
        # (an update: the keys made again, so they bring Monolith's changes)
        mode="${mode:-$(cat "$SWAY_DIR/monolith/keys" 2>/dev/null)}"
        r="$(python3 "$SWAY_MODULES/sway_conf.py" keys "$SWAY_DIR" "$(_sway_monolith)" "${mode:-monolith}" "$km")" || return 1
        echo -e "  ${C_CYAN}sway:${RESET} Monolith's part is up to date (${SWAY_DIR/#$HOME/\~}/monolith)"
        return 0
    fi
    # the whole folder, once (a later reinstall keeps the first, untouched copy); none: a note that
    # there was none, so undo removes what Monolith made
    local fresh=false had=true
    [ -e "$SWAY_DIR" ] || had=false
    if [ ! -e "$SWAY_BACKUP" ]; then
        mkdir -p "$SWAY_DIR"
        cp -a "$SWAY_DIR" "$SWAY_BACKUP" || { echo -e "  ${C_RED}sway:${RESET} couldn't back up $SWAY_DIR, nothing changed"; return 1; }
        [ -n "$(ls -A "$SWAY_BACKUP")" ] || touch "$SWAY_BACKUP/.was-empty"
        fresh=true
    fi
    r="$(python3 "$SWAY_MODULES/sway_conf.py" on "$SWAY_DIR" "$(_sway_monolith)" "${mode:-monolith}" "$km")"
    if [ $? -ne 0 ] || ! _sway_check; then
        # (put back exactly: the folder as the backup just made has it (sway's default config copied
        # in, when there was none, taken out again), the backup gone; else what Monolith changed undone)
        if [ "$fresh" = true ]; then
            rm -rf "$SWAY_DIR"
            if [ -f "$SWAY_BACKUP/.was-empty" ]; then rm -rf "$SWAY_BACKUP"; [ "$had" = true ] && mkdir -p "$SWAY_DIR"
            else mv "$SWAY_BACKUP" "$SWAY_DIR"; fi
        else
            python3 "$SWAY_MODULES/sway_conf.py" off "$SWAY_DIR" >/dev/null 2>&1
        fi
        echo -e "  ${C_RED}sway:${RESET} sway refused the config; nothing changed (your config is as it was)"
        return 1
    fi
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
