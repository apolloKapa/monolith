#!/usr/bin/env bash
# Monolith as the shell on Umbriel, only when chosen (the installer, or `monolith umbriel on`;
# `monolith umbriel off` undoes it). Umbriel reads one config, and a config of yours replaces the one
# it comes with and wins over anything it includes, so Monolith makes ~/.config/umbriel/config.toml
# (scripts/umbriel_conf.py) from yours, which it keeps as it was in ~/.config/umbriel/monolith/my-config.toml,
# the one to edit from then on. The whole folder is backed up first (~/.config/umbriel.before-monolith).
#
# Keys, two ways (`monolith umbriel keys monolith|own`):
#   monolith  Monolith's layout, the same as on niri, over Umbriel's own (its keys stay where Monolith
#             has nothing on a key). The default.
#   own       Umbriel's keys as they are; Monolith adds only its shell's keys on free ones, and takes
#             over the keys that start Noctalia (the launcher, volume, brightness and media keys).
# Either way a key you bound yourself in my-config.toml wins.

UMB_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/umbriel"
UMB_BACKUP="${XDG_CONFIG_HOME:-$HOME/.config}/umbriel.before-monolith"
UMB_MODULES="$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")" && pwd)"

umb_present() { command -v umbriel >/dev/null 2>&1; }

umb_switched() { [ -f "$UMB_DIR/monolith/keys" ]; }

# Settings' script for Umbriel (scripts/umbriel_conf.py): the repo's, or the installed copy
_umb_conf() {
    local f
    for f in "$UMB_MODULES/../../monolith/shell/scripts/umbriel_conf.py" "$UMB_MODULES/../../shell/scripts/umbriel_conf.py" "$HOME/.local/share/monolith/shell/scripts/umbriel_conf.py"; do
        [ -f "$f" ] && { echo "$f"; return; }
    done
}

# Umbriel's config made again from yours and Monolith's (at each login too: `monolith start --login`)
umb_build() {
    local src r
    src="$(_umb_conf)"
    [ -n "$src" ] || { echo "Monolith's umbriel_conf.py isn't here" >&2; return 1; }
    r="$(python3 "$src" build "$@")"
    case "$r" in *'"ok": true'*) return 0 ;; esac
    echo "$r" | python3 -c 'import json,sys; print("Umbriel refused the config: " + json.load(sys.stdin).get("error", "?"))' 2>/dev/null >&2 || echo "$r" >&2
    return 1
}

# Screen sharing: the portal (xdg-desktop-portal) picks its screen-capture backend from a file named
# after the desktop, umbriel-portals.conf. Without one it takes the general portals.conf (yours, or
# the system's), which names none that works on Umbriel: browsers and Discord then offer no screen
# to share. Umbriel takes wlroots' capture, so xdg-desktop-portal-wlr's. Written in your config
# folder, where it wins over a general portals.conf of yours; the system's own file for Umbriel,
# when it has one, is what's written. A file of your own there is left alone.
UMB_PORTALS_MARK="# Made by Monolith (monolith umbriel on): screen sharing on Umbriel. \`monolith umbriel off\` removes it."
umb_portals() {
    local d="${XDG_CONFIG_HOME:-$HOME/.config}/xdg-desktop-portal" f s sys=""
    f="$d/umbriel-portals.conf"
    if [ -e "$f" ] && ! grep -qsF "# Made by Monolith" "$f"; then return 0; fi
    for s in /etc/xdg/xdg-desktop-portal /etc/xdg-desktop-portal /usr/local/share/xdg-desktop-portal /usr/share/xdg-desktop-portal; do
        [ -f "$s/umbriel-portals.conf" ] && { sys="$s/umbriel-portals.conf"; break; }
    done
    mkdir -p "$d" || return 0
    {
        echo "$UMB_PORTALS_MARK"
        if [ -n "$sys" ]; then
            echo "# (as $sys has it)"
            cat "$sys"
        else
            printf '%s\n' "[preferred]" "default=gtk" \
                "org.freedesktop.impl.portal.ScreenCast=wlr" "org.freedesktop.impl.portal.Screenshot=wlr" \
                "org.freedesktop.impl.portal.Secret=gnome-keyring" "org.freedesktop.impl.portal.Inhibit=none"
        fi
    } > "$f.monolith-new" && mv "$f.monolith-new" "$f"
}
umb_portals_off() {
    local f="${XDG_CONFIG_HOME:-$HOME/.config}/xdg-desktop-portal/umbriel-portals.conf"
    if grep -qsF "# Made by Monolith" "$f"; then rm -f "$f"; fi
}

umb_switch() {
    local mode="${1:-}"
    if ! umb_present; then
        echo -e "  ${C_YELLOW}Umbriel:${RESET} umbriel isn't installed, nothing changed"
        return 1
    fi
    mkdir -p "$UMB_DIR"
    umb_portals
    if umb_switched; then
        # (an update: the config made again, so it brings Monolith's fixes)
        umb_build ${mode:+--keys "$mode"} || return 1
        echo -e "  ${C_CYAN}Umbriel:${RESET} Monolith's config is up to date (${UMB_DIR/#$HOME/\~}/config.toml, yours: monolith/my-config.toml)"
        return 0
    fi
    # the whole folder, once (a later reinstall keeps the first, untouched copy); none: a note
    # that there was none, so undo removes what Monolith made
    if [ ! -e "$UMB_BACKUP" ]; then
        cp -a "$UMB_DIR" "$UMB_BACKUP" || { echo -e "  ${C_RED}Umbriel:${RESET} couldn't back up $UMB_DIR, nothing changed"; return 1; }
        [ -n "$(ls -A "$UMB_BACKUP")" ] || touch "$UMB_BACKUP/.was-empty"
    fi
    mkdir -p "$UMB_DIR/monolith"
    if [ ! -f "$UMB_DIR/monolith/my-config.toml" ]; then
        if [ -f "$UMB_DIR/config.toml" ]; then
            cp "$UMB_DIR/config.toml" "$UMB_DIR/monolith/my-config.toml"
        else
            printf '%s\n' "# Your own Umbriel config (same format as config.toml: see docs.noctalia.dev/umbriel)." \
                "# Monolith makes ~/.config/umbriel/config.toml from this file and its own parts; a key bound" \
                "# here wins over Monolith's. Made again at each login, or now with: monolith umbriel on" \
                "# While this file has only comments, the config Umbriel comes with stands in for it." > "$UMB_DIR/monolith/my-config.toml"
        fi
    fi
    if ! umb_build --keys "${mode:-monolith}"; then
        rm -f "$UMB_DIR/monolith/keys"
        echo -e "  ${C_RED}Umbriel:${RESET} nothing changed (your config is as it was)"
        return 1
    fi
    # (no D-Bus hint as for DriftWM: Umbriel's own start-umbriel starts a session bus when there's none)
    echo -e "  ${C_GREEN}Umbriel:${RESET} Monolith starts there from your next login. Your config is now ${UMB_DIR/#$HOME/\~}/monolith/my-config.toml"
    echo -e "  (edit that one). Keys: $([ "${mode:-monolith}" = own ] && echo "Umbriel's own" || echo "Monolith's") (monolith umbriel keys own|monolith). Backup: ${UMB_BACKUP/#$HOME/\~}. Undo: monolith umbriel off"
}

# put Umbriel's config back as it was before Monolith took over
umb_undo() {
    umb_portals_off
    if [ -d "$UMB_BACKUP" ]; then
        local keep="${XDG_CONFIG_HOME:-$HOME/.config}/umbriel.with-monolith"
        rm -rf "$keep"
        mv "$UMB_DIR" "$keep" || return 1
        if [ -f "$UMB_BACKUP/.was-empty" ]; then rm -rf "$UMB_BACKUP"; mkdir -p "$UMB_DIR"
        else mv "$UMB_BACKUP" "$UMB_DIR"; fi
        echo "(the config as Monolith left it is in ${keep/#$HOME/\~})"
    else
        umb_switched || { echo "Monolith isn't set up as the Umbriel shell."; return 0; }
        # (no backup: yours back from my-config.toml)
        # (only comments in it: there was no config of yours, Umbriel's own comes back)
        if [ -f "$UMB_DIR/monolith/my-config.toml" ] && grep -qv '^[[:space:]]*\(#.*\)\{0,1\}$' "$UMB_DIR/monolith/my-config.toml"; then cp "$UMB_DIR/monolith/my-config.toml" "$UMB_DIR/config.toml"; else rm -f "$UMB_DIR/config.toml"; fi
        rm -rf "$UMB_DIR/monolith"
    fi
    echo "Umbriel's config is back as it was: your old setup starts there again from your next login."
}
