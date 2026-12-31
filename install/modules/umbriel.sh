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
. "$UMB_MODULES/keepsafe.sh"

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
    [ -n "$src" ] || { KS_WHY="Monolith's files aren't here"; echo "Monolith's umbriel_conf.py isn't here" >&2; return 1; }
    r="$(python3 "$src" build "$@")"
    case "$r" in
        *'"ok": true'*)
            # (a config.toml changed by hand since it was made: kept, and where)
            KS_KEPT="$(printf '%s' "$r" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("kept", ""))' 2>/dev/null)"
            [ -n "$KS_KEPT" ] && ks_warn "{}: config.toml had changes made by hand; they are kept in {}." Umbriel "$(ks_short "$KS_KEPT")"
            return 0 ;;
    esac
    KS_WHY="$(printf '%s' "$r" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("error", "?"))' 2>/dev/null)"
    KS_WHY="${KS_WHY:-${r:-?}}"
    echo "Umbriel refused the config: $KS_WHY" >&2
    return 1
}

# Screen sharing: the portal (xdg-desktop-portal) picks its screen-capture backend from a file named
# after the desktop, umbriel-portals.conf. Without one it takes the general portals.conf (yours, or
# the system's), which names none that works on Umbriel: browsers and Discord then offer no screen
# to share. Umbriel takes wlroots' capture, so xdg-desktop-portal-wlr's. Written in your config
# folder, where it wins over a general portals.conf of yours; the system's own file for Umbriel,
# when it has one, is what's written. A file of your own there is left alone.
UMB_PORTALS_MARK="# Made by Monolith (monolith umbriel on): screen sharing on Umbriel. \`monolith umbriel off\` removes it."
# Strata's file picker (its own switch, Settings → Files: a line in each of your portals' files) stays
# on: this file is made afresh at every update, and that line went with it (#134).
umb_portals() {
    local d="${XDG_CONFIG_HOME:-$HOME/.config}/xdg-desktop-portal" f s sys="" strata=0
    f="$d/umbriel-portals.conf"
    grep -qsE '^org\.freedesktop\.impl\.portal\.FileChooser=strata' "$d"/*portals.conf && strata=1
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
        elif [ -f /usr/share/xdg-desktop-portal/portals/umbriel.portal ] || [ -f /usr/local/share/xdg-desktop-portal/portals/umbriel.portal ]; then
            # (Umbriel's own portal: single windows and apps' global shortcuts too (#66))
            printf '%s\n' "[preferred]" "default=umbriel;gtk" "org.freedesktop.impl.portal.Secret=gnome-keyring"
        else
            printf '%s\n' "[preferred]" "default=gtk" \
                "org.freedesktop.impl.portal.ScreenCast=wlr" "org.freedesktop.impl.portal.Screenshot=wlr" \
                "org.freedesktop.impl.portal.Secret=gnome-keyring" "org.freedesktop.impl.portal.Inhibit=none"
        fi
    } | umb_strata "$strata" > "$f.monolith-new" && mv "$f.monolith-new" "$f"
}
# (as Strata writes it itself, so that its switch can take it back: chosen.rs)
umb_strata() {
    if [ "$1" != 1 ]; then cat; return; fi
    awk 'BEGIN { k = "org.freedesktop.impl.portal.FileChooser" } { l[NR] = $0; if (index($0, k "=") == 1) has = 1 }
        END { for (i = 1; i <= NR; i++) {
            if (index(l[i], k "=strata") == 1) print l[i]
            else if (index(l[i], k "=") == 1) { w = substr(l[i], length(k) + 2); sub(/;*[ \t]*$/, "", w); print "# before Strata: " l[i]; print k "=strata;" w ";" }
            else { print l[i]; if (!has && l[i] == "[preferred]") { print "# added by Strata:"; print k "=strata;gtk;" } } } }'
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
    ks_try "$UMB_DIR" _umb_switch "$mode"
}
_umb_switch() {
    local mode="${1:-}"
    mkdir -p "$UMB_DIR" || return 1
    if umb_switched; then
        # (an update: the config made again, so it brings Monolith's fixes)
        umb_build ${mode:+--keys "$mode"} 2>/dev/null || { ks_warn "{}: the new config wasn't accepted, so yours is as it was ({})." Umbriel "$KS_WHY"; return 1; }
        umb_portals
        echo -e "  ${C_CYAN}Umbriel:${RESET} Monolith's config is up to date (${UMB_DIR/#$HOME/\~}/config.toml, yours: monolith/my-config.toml)"
        return 0
    fi
    # the whole folder first (an older backup is kept too)
    ks_backup "$UMB_DIR" "$UMB_BACKUP" \
        || { ks_warn "{} couldn't be backed up, so nothing was changed." "$(ks_short "$UMB_DIR")"; return 1; }
    mkdir -p "$UMB_DIR/monolith" || return 1
    # (a my-config.toml from a setup that didn't work out, and a config.toml you changed since: yours
    # as it is now is the one to start from, the older one stays beside it)
    local my="$UMB_DIR/monolith/my-config.toml"
    if [ -f "$my" ] && [ -f "$UMB_DIR/config.toml" ] && ! head -n 1 "$UMB_DIR/config.toml" | grep -q '^# Made by Monolith' \
        && ! ks_same "$my" "$UMB_DIR/config.toml"; then
        mv "$my" "$(ks_free "$my.earlier")" || return 1
    fi
    if [ ! -f "$my" ]; then
        if [ -f "$UMB_DIR/config.toml" ]; then
            ks_copy "$UMB_DIR/config.toml" "$my" || { ks_warn "{} couldn't be backed up, so nothing was changed." "$(ks_short "$UMB_DIR/config.toml")"; return 1; }
        else
            printf '%s\n' "# Your own Umbriel config (same format as config.toml: see docs.noctalia.dev/umbriel)." \
                "# Monolith makes ~/.config/umbriel/config.toml from this file and its own parts; a key bound" \
                "# here wins over Monolith's. Made again at each login, or now with: monolith umbriel on" \
                "# While this file has only comments, the config Umbriel comes with stands in for it." > "$my" || return 1
        fi
    fi
    umb_build --keys "${mode:-monolith}" 2>/dev/null || { ks_warn "{}: the new config wasn't accepted, so yours is as it was ({})." Umbriel "$KS_WHY"; return 1; }
    umb_portals
    # (no D-Bus hint as for DriftWM: Umbriel's own start-umbriel starts a session bus when there's none)
    echo -e "  ${C_GREEN}Umbriel:${RESET} Monolith starts there from your next login. Your config is now ${UMB_DIR/#$HOME/\~}/monolith/my-config.toml"
    echo -e "  (edit that one). Keys: $([ "${mode:-monolith}" = own ] && echo "Umbriel's own" || echo "Monolith's") (monolith umbriel keys own|monolith). Backup: ${UMB_BACKUP/#$HOME/\~}. Undo: monolith umbriel off"
}

# put Umbriel's config back as it was before Monolith took over
umb_undo() {
    if [ -d "$UMB_BACKUP" ]; then
        ks_undo "$UMB_DIR" "$UMB_BACKUP" "$UMB_DIR.with-monolith" || { echo "Umbriel's config couldn't be put back; nothing was changed." >&2; return 1; }
        [ -n "$KS_KEPT" ] && echo "(the config as Monolith left it is in $(ks_short "$KS_KEPT"))"
    else
        [ -d "$UMB_DIR/monolith" ] || { echo "Monolith isn't set up as the Umbriel shell."; return 0; }
        # (no backup: yours back from my-config.toml. First what you changed by hand in config.toml,
        # now and earlier, copied out of Monolith's folder: the folder goes)
        local own=() my="$UMB_DIR/monolith/my-config.toml" new="$UMB_DIR/config.toml.monolith-new" src
        src="$(_umb_conf)"
        # (a config.toml that isn't Monolith's: you put your own back, and it stays; my-config.toml is kept)
        if [ -f "$UMB_DIR/config.toml" ] && ! head -n 1 "$UMB_DIR/config.toml" | grep -q '^# Made by Monolith'; then own=("$my"); fi
        { [ -z "$src" ] || python3 "$src" keep-edited >/dev/null 2>&1; } \
            && ks_keep "$UMB_DIR.kept-from-monolith" "$UMB_DIR"/monolith/config.toml.edited* "$UMB_DIR"/monolith/my-config.toml.earlier* "${own[@]}" \
            || { ks_warn "{}: your own changes couldn't be copied out of Monolith's folder, so {} stays." Umbriel "$(ks_short "$UMB_DIR/monolith")" >&2; return 1; }
        [ -n "$KS_KEPT" ] && echo "  Umbriel: your own changes from Monolith's folder are kept in $(ks_short "$KS_KEPT")" >&2
        # (only comments in it: there was no config of yours, Umbriel's own comes back)
        if [ ${#own[@]} -gt 0 ]; then :
        elif ks_has_lines "$my" '#'; then
            rm -f "$new"
            ks_copy "$my" "$new" && mv -f "$new" "$UMB_DIR/config.toml" \
                || { ks_warn "{}: your config couldn't be put back. It is {}." Umbriel "$(ks_short "$my")" >&2; return 1; }
        else rm -f "$UMB_DIR/config.toml"; fi
        rm -rf "$UMB_DIR/monolith"
    fi
    umb_portals_off
    echo "Umbriel's config is back as it was: your old setup starts there again from your next login."
}
