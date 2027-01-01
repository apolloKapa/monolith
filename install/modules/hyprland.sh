#!/usr/bin/env bash
# Monolith as the shell on Hyprland, only when chosen (the installer's Desktop line, or
# `monolith hyprland on`; `monolith hyprland off` undoes it). It never uninstalls or edits another
# shell's own files. In ~/.config/hypr it backs everything up first, turns off (comments out)
# another shell's start-up lines and keys, and keeps everything of its own in one labelled folder,
# ~/.config/hypr/monolith/ (start, keybinds, workspaces, borders, cursor, and my-keys: yours,
# never changed), loaded by monolith/init with one line at the end of your main config
# (shell/scripts/hypr_files.py). Hyprland reads hyprland.lua when there is one, else hyprland.conf.

HYPR_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/hypr"
HYPR_BACKUP="$HYPR_DIR.before-monolith"
HYPR_MARK="monolith-off: "
HYPR_MODULES="$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")" && pwd)"
. "$HYPR_MODULES/keepsafe.sh"
# Which keys Hyprland gets: "monolith" (Monolith's own layout, the same as on niri, made from its
# niri keymap by hypr_keys.py; every other key in the config is turned off) or "mine" (your
# config's keys stay; another shell's become Monolith's, merge_keys.py). Kept in the keybinds
# file, so an update keeps the choice. Set by the installer's menu.
HYPR_KEYS="${HYPR_KEYS:-}"
# The `monolith` command as a config calls it: the installed one by its full path (a session's PATH
# may lack ~/.local/bin). A system package's (NixOS) by its name: it's on every PATH there, and
# its own path changes with every update.
hypr_monolith_cmd() {
    if [ -x "$HOME/.local/bin/monolith" ] || ! command -v monolith >/dev/null 2>&1; then echo "$HOME/.local/bin/monolith"; else echo monolith; fi
}
# Monolith's folder helper: the copy beside these modules (an installed shell's, or a system
# package's), the installed shell's, or the repo's
hypr_files() {
    local f
    for f in "$HYPR_MODULES/../../shell/scripts/hypr_files.py" "$HOME/.local/share/monolith/shell/scripts/hypr_files.py" "$HYPR_MODULES/../../monolith/shell/scripts/hypr_files.py"; do
        [ -f "$f" ] && { python3 "$f" "$@"; return; }
    done
    return 1
}
hypr_keys_saved() {
    sed -n 's/^[#-]* keys: \([a-z]*\)$/\1/p' "$HYPR_DIR/monolith/keybinds.lua" "$HYPR_DIR/monolith/keybinds.conf" \
        "$HYPR_DIR/monolith.lua" "$HYPR_DIR/monolith.conf" 2>/dev/null | head -1
}
# Monolith's niri keymap: the installed copy, or the repo's
hypr_keys_source() {
    local f
    for f in "$HYPR_MODULES/../niri-keybinds.kdl" "$HOME/.local/share/monolith/install/niri-keybinds.kdl" "$HYPR_MODULES/../../config/niri/config/keybinds.kdl"; do
        [ -f "$f" ] && { echo "$f"; return; }
    done
}
_hypr_keys_choice() {
    local k="${HYPR_KEYS:-$(hypr_keys_saved)}"
    [ "$k" = monolith ] && [ -n "$(hypr_keys_source)" ] && echo monolith || echo mine
}

hypr_present() {
    command -v Hyprland >/dev/null 2>&1 || command -v hyprland >/dev/null 2>&1 || [ -d "$HYPR_DIR" ]
}

# the main config Hyprland reads, and its format: hypr_files.py's answer, which writes the files too
hypr_entry() { hypr_files entry 2>/dev/null; }
hypr_kind() {
    case "$(hypr_entry)" in *.lua) echo lua ;; "") echo none ;; *) echo conf ;; esac
}
# the main config, when it's somewhere else than in ~/.config/hypr (Hyprland started with -c FILE)
_hypr_outside() {
    local e; e="$(hypr_entry)"
    case "$e" in "" | "$HYPR_DIR"/*) return 1 ;; esac
    echo "$e"
}

# Monolith's files are there (by an earlier install: the folder, or an older version's monolith.lua)
hypr_files_here() {
    [ -f "$HYPR_DIR/monolith/init.lua" ] || [ -f "$HYPR_DIR/monolith/init.conf" ] \
        || [ -f "$HYPR_DIR/monolith.lua" ] || [ -f "$HYPR_DIR/monolith.conf" ]
}
# already set up: its files are there, and the config Hyprland reads loads them. (Hyprland's first
# start writes itself a new config, and one put back from a copy has no line for Monolith: the
# files alone passed for "set up", so nothing offered to load them again)
hypr_switched() {
    hypr_files_here || return 1
    hypr_files loaded 2>/dev/null
    [ $? -ne 3 ]
}

# No config yet (Hyprland just installed: it writes its own at its first start): the example
# Hyprland comes with, the one it would write, so Monolith's line has a file to be in. Before, setting
# up stopped here, and the first login was Hyprland's bare default desktop
_hypr_first_config() {
    local kind="" ver d ex="" b
    b="$(command -v Hyprland 2>/dev/null || command -v hyprland 2>/dev/null)"
    ver="$("$b" --version 2>/dev/null | sed -n 's/^Hyprland v\{0,1\}\([0-9]*\)\.\([0-9]*\).*/\1 \2/p' | head -n 1)"
    # (0.55 and later read hyprland.lua)
    if [ -n "$ver" ]; then
        set -- $ver
        if [ "$1" -gt 0 ] || [ "$2" -ge 55 ]; then kind=lua; else kind=conf; fi
    fi
    for d in "$(dirname "$b")/../share/hypr" /usr/share/hypr /usr/local/share/hypr; do
        if [ -z "$kind" ]; then
            if [ -f "$d/hyprland.lua" ]; then kind=lua; elif [ -f "$d/hyprland.conf" ]; then kind=conf; fi
        fi
        [ -n "$kind" ] && [ -f "$d/hyprland.$kind" ] && { ex="$d/hyprland.$kind"; break; }
    done
    kind="${kind:-lua}"
    mkdir -p "$HYPR_DIR" || return 1
    if [ -n "$ex" ]; then cat "$ex" > "$HYPR_DIR/hyprland.$kind"
    elif [ "$kind" = lua ]; then echo "-- Your Hyprland config (Monolith's part is loaded at its end). https://wiki.hypr.land" > "$HYPR_DIR/hyprland.lua"
    else printf '%s\n' "# Your Hyprland config (Monolith's part is loaded at its end). https://wiki.hypr.land" "monitor = , preferred, auto, auto" > "$HYPR_DIR/hyprland.conf"; fi
}

# start (Monolith at login, its environment) and keybinds (in sections), in Monolith's folder
_hypr_write() {
    local kind="$1" c m src keys="" body mine
    m="$(hypr_monolith_cmd)"
    [ "$kind" = lua ] && c="--" || c="#"
    src="$(hypr_keys_source)"
    # (the keys first: without them nothing else is written)
    if [ -z "$src" ]; then :
    elif [ "$(_hypr_keys_choice)" = monolith ]; then
        keys="$(python3 "$HYPR_MODULES/merge_keys.py" layout "$HYPR_DIR" "$src" "$m" "$kind")" || return 1
    else
        keys="$(python3 "$HYPR_MODULES/merge_keys.py" hypr "$HYPR_DIR" "$src" "$m" "$kind" 2>/dev/null)" || return 1
    fi
    if [ "$kind" = lua ]; then
        hypr_files write start <<EOF || return 1
-- Monolith starting at login, and its environment. Rewritten on every update.
-- Qt apps (and the shell) take their icons and colours from qt6ct
hl.env("QT_QPA_PLATFORMTHEME", "qt6ct")
-- ~/.local/bin on the PATH, where the monolith command is: a key of your own that runs
-- "monolith settings" finds it (a login manager's session often starts without it)
local home, path = os.getenv("HOME") or "", os.getenv("PATH") or "/usr/local/bin:/usr/bin:/bin"
if home ~= "" and not (":" .. path .. ":"):find(":" .. home .. "/.local/bin:", 1, true) then
  hl.env("PATH", home .. "/.local/bin:" .. path)
end
-- no switching a screen into HDR when a fullscreen app asks for it (Hyprland's own default, with
-- its experimental-HDR warning). Want it? hl.config({ render = { cm_auto_hdr = 1 } }) in my-keys
hl.config({ render = { cm_auto_hdr = 0 } })
hl.on("hyprland.start", function()
  hl.exec_cmd("$m start --login")
end)
EOF
    else
        hypr_files write start <<EOF || return 1
# Monolith starting at login, and its environment. Rewritten on every update.
env = QT_QPA_PLATFORMTHEME,qt6ct
# no switching a screen into HDR when a fullscreen app asks for it (set it to 1 in my-keys to have it)
render:cm_auto_hdr = 0
exec-once = $m start --login
EOF
    fi
    body="$({
        echo "$c Monolith's keys, in sections. Rewritten on every update: keys of your own go in my-keys"
        echo "$c (a key you set there wins, and Monolith leaves it out of this file)."
        echo "$c keys: $(_hypr_keys_choice)"
        echo ""
        if [ -z "$src" ]; then
            echo "$c (Monolith's keymap wasn't found: no keys)"
        elif [ "$(_hypr_keys_choice)" = monolith ]; then
            echo "$c Monolith's key layout, the same as on niri"
            echo ""
            printf '%s\n' "$keys"
        else
            echo "$c Your config's keys stay as they are; another shell's are Monolith's now"
            echo ""
            printf '%s\n' "$keys"
        fi
    })"
    # (your changes couldn't be put on them: the keys without them, rather than none)
    mine="$(printf '%s\n' "$body" | _hypr_my_changes)" && [ -n "$mine" ] || mine="$body"
    printf '%s\n' "$mine" | hypr_files write keybinds || return 1
    hypr_files loaded
}
# the keys you changed in Settings, put back on the freshly made keybinds (shell/scripts/keys.py)
_hypr_my_changes() {
    local k="$HYPR_MODULES/../../shell/scripts/keys.py"
    [ -f "$k" ] || k="$HOME/.local/share/monolith/shell/scripts/keys.py"
    [ -f "$k" ] || k="$HYPR_MODULES/../../monolith/shell/scripts/keys.py"
    if [ -f "$k" ] && [ -f "$HOME/.config/monolith/keys-hyprland.json" ]; then python3 "$k" hypr-apply --hyprland; else cat; fi
}

# Another shell's lines in the config: its start-up lines and every key that calls it (its
# menus, lock, screenshots, volume, workspaces). Monolith's file binds the same keys again
_hypr_turn_off() {
    local kind="$1" c ext f
    if [ "$kind" = lua ]; then c="-- "; ext="lua"; else c="# "; ext="conf"; fi
    # another shell's keys and start-up lines (its bar, notifications, wallpaper) go first, whatever
    # shell it is (the keys come back as Monolith's in Monolith's file)
    [ -z "$(hypr_keys_source)" ] || { python3 "$HYPR_MODULES/merge_keys.py" hypr "$HYPR_DIR" "$(hypr_keys_source)" "$(hypr_monolith_cmd)" "$kind" >/dev/null 2>&1 || return 1; }
    # Monolith's own key layout: every other key goes too (it would fire alongside), except mouse
    # drags and gestures; whole statements, never half of one (that would break the config).
    # Only when that layout is taken on (the first switch, or a change from your keys to it): a
    # key you added since is yours, and an update turned it off again (Monolith's keys leave it
    # free instead: merge_keys.py layout)
    if [ "$(_hypr_keys_choice)" = monolith ] && [ "${HYPR_KEEP_ADDED:-false}" != true ]; then
        python3 "$HYPR_MODULES/merge_keys.py" hypr-off-all "$HYPR_DIR" "$kind" >/dev/null 2>&1 || return 1
    fi
    # (no keymap to merge with: Serpantinum's lines, the old way)
    if [ -z "$(hypr_keys_source)" ]; then
        while IFS= read -r -d '' f; do
            case "$f" in "$HYPR_DIR/monolith/"*) continue ;; esac
            case "$(basename "$f")" in monolith*) continue ;; esac
            sed -i -E "/^[[:space:]]*(--|#)/! { /serpantinumd?([^a-zA-Z_-]|$)/ s/^([[:space:]]*)/\1${c}${HYPR_MARK}/ }" "$f"
        done < <(ks_files "$HYPR_DIR" -name "*.$ext" -not -path "$HYPR_DIR/monolith/*")
    fi
    # Hyprland's own first-start config says it's autogenerated, and Hyprland shows a warning on
    # screen for as long as that line is there: off too (a whole statement, back with the undo)
    while IFS= read -r -d '' f; do
        case "$f" in "$HYPR_DIR/monolith/"*) continue ;; esac
        if [ "$kind" = lua ]; then
            sed -i -E "s/^([[:space:]]*)(hl\.config\(\{[[:space:]]*autogenerated[[:space:]]*=[[:space:]]*true[[:space:]]*,?[[:space:]]*\}\))/\1${c}${HYPR_MARK}\2/" "$f"
        else
            sed -i -E "s/^([[:space:]]*)(autogenerated[[:space:]]*=[[:space:]]*(1|true|yes|on)([[:space:]]|#|$))/\1${c}${HYPR_MARK}\2/" "$f"
        fi
    done < <(ks_files "$HYPR_DIR" -name "*.$ext" -not -path "$HYPR_DIR/monolith/*")
}

hypr_switch() {
    local kind out saved=false
    kind="$(hypr_kind)"
    if [ "$kind" = none ]; then
        command -v Hyprland >/dev/null 2>&1 || command -v hyprland >/dev/null 2>&1 \
            || { ks_warn "{} isn't installed, so Monolith isn't set up on it." Hyprland; return 1; }
        mkdir -p "$HYPR_DIR" && ks_backup "$HYPR_DIR" "$HYPR_BACKUP" \
            || { ks_warn "{} couldn't be backed up, so nothing was changed." "$(ks_short "$HYPR_DIR")"; return 1; }
        _hypr_first_config || { ks_warn "{}: Monolith's files couldn't be written, so your config is as it was." Hyprland; return 1; }
        saved=true
        kind="$(hypr_kind)"
    fi
    # (a config somewhere else than ~/.config/hypr: its keys and start-up lines are looked at too)
    unset MONOLITH_HYPR_ENTRY
    out="$(_hypr_outside)" && export MONOLITH_HYPR_ENTRY="$out"
    if hypr_switched; then
        # (an older version's files move into the folder; Monolith's are written again, so an
        # update brings its fixes, and a changed key choice applies too)
        local choice keep=false; choice="$(_hypr_keys_choice)"
        [ "$choice" = monolith ] && [ "$(hypr_keys_saved)" = monolith ] && keep=true
        hypr_files migrate && HYPR_KEEP_ADDED="$keep" HYPR_KEYS="$choice" _hypr_turn_off "$kind" \
            && HYPR_KEYS="$choice" _hypr_write "$kind" \
            || { ks_warn "{}: Monolith's files couldn't be written, so your config is as it was." Hyprland; return 1; }
        echo -e "  ${C_CYAN}Hyprland:${RESET} Monolith's files are up to date ($(ks_short "$HYPR_DIR")/monolith/)"
        return 0
    fi
    # the whole folder first
    if [ "$saved" = false ]; then
        ks_backup "$HYPR_DIR" "$HYPR_BACKUP" \
            || { ks_warn "{} couldn't be backed up, so nothing was changed." "$(ks_short "$HYPR_DIR")"; return 1; }
    fi
    if [ -n "$out" ] && [ ! -e "$out.before-monolith" ] && ! ks_copy "$out" "$out.before-monolith"; then
        ks_warn "{} couldn't be backed up, so nothing was changed." "$(ks_short "$out")"; return 1
    fi
    hypr_files_here && hypr_files migrate
    _hypr_turn_off "$kind" && _hypr_write "$kind" || { ks_warn "{}: Monolith's files couldn't be written, so your config is as it was." Hyprland; return 1; }
    echo -e "  ${C_GREEN}Hyprland:${RESET} Monolith starts there from your next login. Its files: $(ks_short "$HYPR_DIR")/monolith/"
    echo -e "  (your own keys go in monolith/my-keys). Backup: $(ks_short "$HYPR_BACKUP"). Undo: monolith hyprland off"
}

# hypr_switch, with a safety net: when it doesn't work out, or when inside a Hyprland session
# Hyprland reports config errors that it didn't have before, the config goes back to how it was a
# moment ago. The copy for that is deleted only once it isn't needed any more.
hypr_safe_switch() {
    local snap="" before="" after="" rc live=false out bad=""
    [ -n "$HYPRLAND_INSTANCE_SIGNATURE" ] && command -v hyprctl >/dev/null 2>&1 && live=true
    # (the running Hyprland's log doesn't say which file it read: the usual one is taken)
    if [ "$live" = true ] && [ -f "$HYPR_DIR/hyprland.lua" ] && [ -f "$HYPR_DIR/hyprland.conf" ] && [ -z "$(hypr_files running 2>/dev/null)" ]; then
        ks_warn "Hyprland: both hyprland.lua and hyprland.conf are in {}, and the running Hyprland doesn't say which one it reads. Monolith is set up in {}." "$(ks_short "$HYPR_DIR")" "$(basename "$(hypr_entry)")"
    fi
    out="$(_hypr_outside)"
    if [ -d "$HYPR_DIR" ]; then
        snap="$(mktemp -d "$HYPR_DIR.a-moment-ago-XXXXXX")" && ks_copy "$HYPR_DIR" "$snap/hypr" && ks_links_copy "$HYPR_DIR" "$snap/linked" && { [ -z "$out" ] || ks_copy "$out" "$snap/main-config"; } || {
            [ -n "$snap" ] && rm -rf "$snap"
            ks_warn "{} couldn't be backed up, so nothing was changed." "$(ks_short "$HYPR_DIR")"; return 1
        }
    fi
    [ "$live" = true ] && before="$(hyprctl configerrors 2>/dev/null)"
    hypr_switch; rc=$?
    if [ "$rc" -eq 0 ] && [ "$live" = true ]; then
        hyprctl reload >/dev/null 2>&1
        sleep 1.5
        after="$(hyprctl configerrors 2>/dev/null)"
        if [ "$after" != "$before" ] && [ -n "$(printf '%s' "$after" | tr -d '[:space:]')" ] && ! printf '%s' "$after" | grep -qix "no errors"; then
            rc=1; bad="$(printf '%s\n' "$after" | sed '/^[[:space:]]*$/d' | head -n 1)"
        fi
    fi
    if [ "$rc" -ne 0 ]; then
        # (a link: the file it stands for is put back, the link stays)
        if [ -n "$out" ] && [ -L "$out" ]; then out="$(readlink -f "$out")"; fi
        if [ -z "$snap" ]; then rm -rf "$HYPR_DIR"
        elif ! ks_put_back "$snap/hypr" "$HYPR_DIR" || ! ks_links_back "$snap/linked" || { [ -n "$out" ] && ! { cp -p "$snap/main-config" "$out.monolith-new" && mv "$out.monolith-new" "$out"; }; }; then
            ks_warn "{} couldn't be put back as it was. A copy of it is in {}." "$(ks_short "$HYPR_DIR")" "$(ks_short "$snap")"
            return 1
        fi
        [ "$live" = true ] && hyprctl reload >/dev/null 2>&1
        [ -n "$bad" ] && ks_warn "Hyprland found an error in the new config, so yours was put back as it was: {}" "$bad"
    fi
    [ -n "$snap" ] && rm -rf "$snap"
    return $rc
}

# put Hyprland's config back as it was before Monolith took over
hypr_undo() {
    local out c
    out="$(_hypr_outside)" || out=""
    # (links to files kept elsewhere: the backup has the links, not what was in them, so Monolith's part
    # comes out of the files themselves)
    if [ ! -d "$HYPR_BACKUP" ] || ks_linked "$HYPR_DIR"; then
        # no backup (made by hand?): just remove Monolith's part and turn the lines it turned off back on
        # (its folder gone but lines still turned off, after a switch that went wrong: those too)
        hypr_files_here || [ -d "$HYPR_DIR/monolith" ] || ks_files "$HYPR_DIR" -name "*.*" | xargs -0 grep -qsF -- "$HYPR_MARK" || { echo "Monolith isn't set up as the Hyprland shell."; return 0; }
        # (your own keys are in Monolith's folder: a copy of them first, the folder goes)
        local keep=()
        for c in "$HYPR_DIR/monolith/my-keys.lua" "$HYPR_DIR/monolith/my-keys.conf"; do
            case "$c" in *.lua) ks_has_lines "$c" '--' ;; *) ks_has_lines "$c" '#' ;; esac && keep+=("$c")
        done
        ks_keep "$HYPR_DIR.kept-from-monolith" "${keep[@]}" \
            || { ks_warn "Your own keys ({}) couldn't be copied out of Monolith's folder, so it stays." "$(ks_short "$HYPR_DIR")/monolith/my-keys" >&2; return 1; }
        [ -n "$KS_KEPT" ] && echo "  Hyprland: your own keys (my-keys) are kept in $(ks_short "$KS_KEPT")" >&2
        hypr_files remove || return 1
        rm -f "$HYPR_DIR/monolith.lua" "$HYPR_DIR/monolith.conf"
        [ ! -f "$HYPR_DIR/hyprland.lua" ] || sed -i '/^require("monolith")$/d' "$(readlink -f "$HYPR_DIR/hyprland.lua")"
        [ ! -f "$HYPR_DIR/hyprland.conf" ] || sed -i "\|^source = $HYPR_DIR/monolith.conf$|d" "$(readlink -f "$HYPR_DIR/hyprland.conf")"
        while IFS= read -r -d '' c; do
            sed -i -E "s/^([[:space:]]*)(-- |# )${HYPR_MARK}/\1/" "$c"
        # (and a start-up call turned off inside a line: --[[ monolith-off: hl.exec_cmd("…") ]])
            case "$c" in *.lua) sed -i -E 's/--\[\[ '"${HYPR_MARK}"'(([^]]|\][^]])*) \]\]/\1/g' "$c" ;; esac
        done < <(ks_files "$HYPR_DIR" \( -name "*.lua" -o -name "*.conf" \))
    else
        # (a main config from another place: Monolith's line out of it while its folder is still here)
        [ -z "$out" ] || hypr_files unhook || return 1
        ks_undo "$HYPR_DIR" "$HYPR_BACKUP" "$HYPR_DIR.with-monolith" || { echo "Hyprland's config couldn't be put back; nothing was changed." >&2; return 1; }
        [ -n "$KS_KEPT" ] && echo "(the config as Monolith left it is in $(ks_short "$KS_KEPT"))"
        # (there was no config before Monolith: Hyprland makes its own again)
        rmdir "$HYPR_DIR" 2>/dev/null
    fi
    [ -z "$out" ] || sed -i -E -e "s/^([[:space:]]*)(-- |# )${HYPR_MARK}/\1/" -e 's/--\[\[ '"${HYPR_MARK}"'(([^]]|\][^]])*) \]\]/\1/g' "$out"
    echo "Hyprland's config is back as it was: your old shell starts there again from your next login."
}
