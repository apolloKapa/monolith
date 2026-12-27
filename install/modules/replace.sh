#!/usr/bin/env bash
# Other shells: Monolith takes their place when asked (the installer's "Other shells" option, on when
# the desktop's own config starts one there and no other desktop does; turn it off to keep one
# installed next to Monolith, as migrate.sh did before). Once Monolith is in place, for each of them:
#   - its folders (its config, state, cache), its autostart entries and systemd user services are
#     moved into a backup, not deleted: ~/.local/share/monolith-replaced/<shell>-<date>/ (outside
#     Monolith's own folder, which every update makes again). Nothing is stopped or uninstalled when
#     that backup can't be made; one that fails halfway is put back
#   - it's stopped, and its packages are uninstalled, those alone (`pacman -R`, never `-Rns`: what
#     it pulled in stays, Quickshell among it)
#   - its keys become Monolith's: merge_keys.py, run on the niri / Hyprland config
# A service or autostart entry is a shell's when that's what it runs (other_shells.py), not when its
# name is somewhere in the line. Quickshell itself is never touched.

REPLACED_DIR="$HOME/.local/share/monolith-replaced"

# name | packages (pacman's names; "illogical-impulse-*": every package with that start) | folders in $HOME | its command
# | the desktops it's made for (when no compositor config says where it's started; empty: any)
SHELL_TABLE=(
    "Noctalia|noctalia-shell noctalia-shell-git noctalia-qs|.config/quickshell/noctalia-shell .config/quickshell/noctalia .config/noctalia .local/share/noctalia .local/state/noctalia .cache/noctalia|noctalia-shell|niri hyprland mango"
    "Caelestia|caelestia-shell caelestia-shell-git caelestia-meta caelestia-cli caelestia-cli-git|.config/quickshell/caelestia .config/caelestia .local/state/caelestia .cache/caelestia|caelestia|hyprland"
    "DankMaterialShell|dms-shell dms-shell-bin dms-shell-git dankmaterialshell dankmaterialshell-git|.config/quickshell/dms .config/DankMaterialShell .local/state/DankMaterialShell .cache/DankMaterialShell|dms|niri hyprland mango"
    "illogical impulse|illogical-impulse-*|.config/quickshell/ii .config/illogical-impulse .local/state/quickshell/user .cache/illogical-impulse||hyprland"
    "HyprPanel|ags-hyprpanel-git hyprpanel hyprpanel-git|.config/hyprpanel|hyprpanel|hyprland"
    "Waybar|waybar waybar-git|.config/waybar|waybar|"
    "Serpantinum|serpantinum serpantinum-git|.local/share/serpantinum .config/serpantinum|serpantinumd|hyprland"
    # (Ryoku: no packages and no folders on purpose. Its package is a whole desktop, not a bar; and
    # with ~/.config/ryoku or its Quickshell folder gone, its own login service lays every one of
    # its files down again, over what Monolith turned off. Its bar's service and its start-up
    # lines and keys are what's taken)
    "Ryoku|||ryoku-shell|hyprland niri umbriel"
)

# a table folder (.config/waybar) where it is here
_shell_path() {
    case "$1" in
        .config/*) echo "${XDG_CONFIG_HOME:-$HOME/.config}/${1#.config/}" ;;
        .local/share/*) echo "${XDG_DATA_HOME:-$HOME/.local/share}/${1#.local/share/}" ;;
        .local/state/*) echo "${XDG_STATE_HOME:-$HOME/.local/state}/${1#.local/state/}" ;;
        .cache/*) echo "${XDG_CACHE_HOME:-$HOME/.cache}/${1#.cache/}" ;;
        *) echo "$HOME/$1" ;;
    esac
}

_shell_pkgs() {   # the installed packages of a table row's package list
    local list="$1" p d
    case "${PM_NAME:-pacman}" in
        pacman)
            command -v pacman &>/dev/null || return 0
            for p in $list; do
                if [[ "$p" == *'*' ]]; then pacman -Qq 2>/dev/null | grep -E "^${p%\*}" || true
                else pacman -Qq "$p" &>/dev/null && echo "$p"; fi
            done ;;
        dnf | zypper)
            # (Fedora: Waybar from Fedora itself, the Quickshell ones from their COPRs, same names; openSUSE too)
            command -v rpm &>/dev/null || return 0
            for p in $list; do
                if [[ "$p" == *'*' ]]; then rpm -qa --qf '%{NAME}\n' 2>/dev/null | grep -E "^${p%\*}" || true
                else rpm -q "$p" &>/dev/null && echo "$p"; fi
            done ;;
        apt)
            command -v dpkg-query &>/dev/null || return 0
            for p in $list; do
                dpkg-query -W -f='${db:Status-Status} ${Package}\n' "$p" 2>/dev/null | sed -n 's/^installed //p'
            done | sort -u ;;
        portage)
            # (Gentoo: in whatever category an overlay has it, as category/name)
            for p in $list; do
                for d in "${PKG_DB_DIR:-/var/db/pkg}"/*/$p-[0-9]*/; do
                    [ -d "$d" ] || continue
                    d="${d%/}"; d="${d#"${PKG_DB_DIR:-/var/db/pkg}"/}"
                    echo "$d" | sed -E 's/-[0-9][^-]*(-r[0-9]+)?$//'
                done
            done | sort -u ;;
        xbps)
            # (Void writes some with a capital: Waybar)
            for p in $list; do
                [[ "$p" == *'*' ]] && continue
                for d in "$p" "${p^}"; do xbps-query "$d" &>/dev/null && echo "$d"; done
            done ;;
        apk) for p in $list; do [[ "$p" == *'*' ]] || { apk info -e "$p" &>/dev/null && echo "$p"; }; done ;;
        fbsd) for p in $list; do [[ "$p" == *'*' ]] || { pkg info -e "$p" &>/dev/null && echo "$p"; }; done ;;
        pkg) for p in $list; do [[ "$p" == *'*' ]] || { pkg_info -e "$p-*" &>/dev/null && echo "$p"; }; done ;;
    esac
    return 0
}

# one of those uninstalled, alone: one something else needs stays
_shell_pkg_remove() {
    case "${PM_NAME:-pacman}" in
        pacman) sudo pacman -R --noconfirm "$1" ;;
        # (rpm -e: that package alone, as pacman -R; dnf remove takes what it pulled in too,
        # zypper remove what needs it)
        dnf | zypper) sudo rpm -e "$1" ;;
        # (dpkg -r: the same; apt takes what needs it along. Its settings stay)
        apt) sudo env DEBIAN_FRONTEND=noninteractive dpkg -r "$1" ;;
        portage) sudo emerge --ask=n --deselect "$1"; sudo emerge --ask=n --depclean "$1" ;;
        xbps) sudo xbps-remove -y "$1" ;;
        apk) sudo apk del "$1" ;;
        # (pkg delete takes what needs it along: only when nothing does)
        fbsd) [ -z "$(pkg query %rn "$1" 2>/dev/null)" ] && sudo pkg delete -y "$1" ;;
        pkg) sudo pkg_delete -I "$1" ;;
        *) return 1 ;;
    esac &>/dev/null
}

# its own program, when there's one on PATH (nothing for Monolith's)
_shell_cmd_here() { local c; [ -n "$1" ] && c="$(command -v "$1" 2>/dev/null)" && [[ "$c" != *monolith* ]] && echo "$c"; }

# the other shells on this PC (their names, one a line)
found_shells() {
    local row name pkgs dirs cmd d
    for row in "${SHELL_TABLE[@]}"; do
        IFS='|' read -r name pkgs dirs cmd _ <<<"$row"
        if [ -n "$(_shell_pkgs "$pkgs")" ]; then echo "$name"; continue; fi
        for d in $dirs; do [ -e "$(_shell_path "$d")" ] && { echo "$name"; continue 2; }; done
        [ -n "$(_shell_cmd_here "$cmd")" ] && echo "$name"
    done
}

# what starts which shell at login, looked up once: the compositors' configs ("niri<TAB>Waybar"; what
# they really start: a comment, a key or a file they don't read is no sign of it), and your services
# and autostart entries, which start it on every desktop ("*<TAB>Waybar")
SHELL_STARTS=""
_shell_starts_load() {
    [ -n "$SHELL_STARTS" ] && return 0
    local kind d s f
    SHELL_STARTS="$(
        for kind in hyprland niri mango sway driftwm umbriel; do
            d="${XDG_CONFIG_HOME:-$HOME/.config}/$kind"; [ "$kind" = hyprland ] && d="${XDG_CONFIG_HOME:-$HOME/.config}/hypr"
            [ -d "$d" ] || continue
            echo "+$kind"
            other_shells_py startup "$kind" "$d" 2>/dev/null | while read -r s; do printf '%s\t%s\n' "$kind" "$s"; done
        done
        if command -v systemctl &>/dev/null; then
            other_shells_py units 2>/dev/null | while IFS=$'\t' read -r _ s _ f _; do [[ "$f" == enabled* ]] && printf '*\t%s\n' "$s"; done
        fi
        for f in "${XDG_CONFIG_HOME:-$HOME/.config}/autostart/"*.desktop; do
            [ -f "$f" ] && s="$(other_shells_py entry "$f" 2>/dev/null)" && printf '*\t%s\n' "$s"
        done
        echo .
    )"
}

# the desktops whose config starts shell $1
_shell_started_on() { _shell_starts_load; awk -F'\t' -v n="$1" '$2 == n && $1 != "*" && !s[$1]++ { print $1 }' <<<"$SHELL_STARTS" | paste -sd ' ' -; }

# the desktops a shell runs on: the compositors whose config starts it, else the ones it's made for
# (Serpantinum: Hyprland); "any" for one started some other way that isn't made for one
shell_desktops() {
    local want="$1" row name home out
    out="$(_shell_started_on "$want")"
    [ -n "$out" ] && { echo "$out"; return; }
    for row in "${SHELL_TABLE[@]}"; do
        IFS='|' read -r name _ _ _ home <<<"$row"
        [ "$name" = "$want" ] && { echo "${home:-any}"; return; }
    done
    echo any
}

# is it plain that shell $1 is desktop $2's, and only its? (its config starts it and no other
# desktop's does; or a service of yours does, and it's the one desktop here that shell is made for.)
# Only then is removing it what the installer suggests: its files and package are every desktop's
shell_only_on() {
    local on kind home here=""
    _shell_starts_load
    on="$(_shell_started_on "$1")"
    [ "$on" = "$2" ] && return 0
    [ -z "$on" ] && grep -qxF -- "*"$'\t'"$1" <<<"$SHELL_STARTS" || return 1
    home=" $(shell_desktops "$1") "
    while read -r kind; do [[ "$home" == *" $kind "* ]] && here+="$kind "; done < <(sed -n 's/^+//p' <<<"$SHELL_STARTS")
    [ "$here" = "$2 " ]
}

# the other desktops whose config starts shell $1, apart from $2 (for a sentence: "sway, niri")
shell_also_on() { _shell_started_on "$1" | tr ' ' '\n' | grep -vxF -- "$2" | sed '/^$/d; s/^hyprland$/Hyprland/; s/^driftwm$/DriftWM/; s/^umbriel$/Umbriel/' | paste -sd ',' - | sed 's/,/, /g'; }

# the shells found that run on desktop $1 (one a line): the ones the installer offers to remove
shells_on_desktop() {
    local name ds
    _shell_starts_load
    while read -r name; do
        [ -n "$name" ] || continue
        ds=" $(shell_desktops "$name") "
        [[ "$ds" == *" $1 "* ]] && echo "$name"
    done < <(found_shells)
}

# does desktop $1's config start Monolith at login? (Bedrock is Monolith's own: it does once it can be
# started)
monolith_starts_on() {
    case "$1" in
        niri) other_shells_py monolith niri "${NIRI_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/niri}" 2>/dev/null ;;
        hyprland) hypr_switched ;;
        mango) mango_switched ;;
        driftwm) drift_switched ;;
        umbriel) umb_switched ;;
        sway) sway_switched ;;
        bedrock) bedrock_present && bedrock_login_ok ;;
        *) return 1 ;;
    esac
}

# the backups kept inside Monolith's own folder before 8.1.0 moved out of it (deploy.sh, before that
# folder is made again: an update deleted them with it). 1: one is still in there
keep_replaced_backups() {
    local old="${SHELL_HOME:-$HOME/.local/share/monolith}/replaced" b to n left=0
    [ -d "$old" ] || return 0
    for b in "$old"/* "$old"/.[!.]*; do
        [ -e "$b" ] || [ -L "$b" ] || continue
        to="$REPLACED_DIR/$(basename "$b")"; n=1
        while [ -e "$to" ] || [ -L "$to" ]; do n=$((n + 1)); to="$REPLACED_DIR/$(basename "$b").$n"; done
        mkdir -p "$REPLACED_DIR" 2>/dev/null && mv "$b" "$to" 2>/dev/null && [ -e "$to" ] || left=1
    done
    [ "$left" = 0 ] && rmdir "$old" 2>/dev/null
    return "$left"
}

# something of a shell's ($1) into its backup ($backup) as $2, noted in MOVED; 1: it's still where it was
_shell_move() {
    local to="$backup/$2"
    mkdir -p "$(dirname "$to")" 2>/dev/null && mv "$1" "$to" 2>/dev/null || return 1
    MOVED+=("$1"$'\t'"$to")
    printf 'moved: %s -> %s\n' "$1" "$2" >> "$backup/what-changed.txt"
}

# those back where they were, last first; 1: one couldn't be
_shell_unmove() {
    local i src to rc=0
    for (( i = ${#MOVED[@]} - 1; i >= 0; i-- )); do
        IFS=$'\t' read -r src to <<<"${MOVED[$i]}"
        # (something new is there since (the shell wrote its settings as it closed): yours goes back beside it)
        { [ ! -e "$src" ] || mv "$src" "$src.new-$when" 2>/dev/null; } && mv "$to" "$src" 2>/dev/null || rc=1
    done
    return $rc
}

# remove_other_shells [name…]: those (all found when none are named). SHELLS_REMOVED and SHELLS_KEPT:
# which went and which stayed; 1 when one that was asked for stayed
SHELLS_REMOVED=(); SHELLS_KEPT=()
remove_other_shells() {
    local row name pkgs dirs cmd d pkg backup any=0 when only=" $* " installed left gone path conf
    local MOVED units u file state active stuck f has
    SHELLS_REMOVED=(); SHELLS_KEPT=()
    conf="${XDG_CONFIG_HOME:-$HOME/.config}"
    when="$(date +%Y%m%d-%H%M%S)"
    for row in "${SHELL_TABLE[@]}"; do
        IFS='|' read -r name pkgs dirs cmd _ <<<"$row"
        # (only the ones asked for: a shell on another desktop is left alone)
        [ $# -eq 0 ] || [[ "$only" == *" $name "* ]] || continue
        installed="$(_shell_pkgs "$pkgs" | paste -sd ' ' -)"
        has=0
        for d in $dirs; do [ -e "$(_shell_path "$d")" ] && has=1; done
        [ -n "$installed" ] || [ "$has" = 1 ] || [ -n "$(_shell_cmd_here "$cmd")" ] || continue
        any=1

        # the backup first: with nowhere to put its files, nothing of it is touched
        backup="$REPLACED_DIR/$(echo "$name" | tr ' A-Z' '-a-z')-$when"
        if ! { mkdir -p "$backup" && printf 'What Monolith changed when it took the place of %s, %s\n' "$name" "$when" > "$backup/what-changed.txt"; } 2>/dev/null \
            || [ ! -s "$backup/what-changed.txt" ]; then
            install_warn "$(T "{} was left as it is: its backup couldn't be made in {}" "$name" "${REPLACED_DIR/#$HOME/\~}")"
            SHELLS_KEPT+=("$name")
            continue
        fi

        # what starts it: its services and autostart entries, by what they run
        MOVED=(); units=(); stuck=""
        if command -v systemctl &>/dev/null; then mapfile -t units < <(other_shells_py units --shell "$name" 2>/dev/null); fi
        for u in "${units[@]}"; do
            IFS=$'\t' read -r u _ file state active _ <<<"$u"
            echo "  $name: its service $u is turned off"
            [[ "$state" == enabled* ]] && systemctl --user disable "$u" &>/dev/null
            [ "$active" = active ] && systemctl --user stop "$u" &>/dev/null
            printf 'service turned off: %s (%s, %s)\n' "$u" "$state" "$active" >> "$backup/what-changed.txt"
        done
        # stopped, however it was started (qs -c noctalia, qs -p /etc/xdg/quickshell/…), and gone
        # before its folders are (it writes there as it closes)
        other_shells_py stop --shell "$name" &>/dev/null
        for _ in 1 2 3 4 5 6 7 8 9 10; do [ -n "$(other_shells_py list --shell "$name" 2>/dev/null)" ] || break; sleep 0.2; done

        for u in "${units[@]}"; do
            IFS=$'\t' read -r u _ file _ <<<"$u"
            { [ -f "$conf/systemd/user/$u" ] || [ -L "$conf/systemd/user/$u" ]; } || continue
            [ -n "$stuck" ] || _shell_move "$conf/systemd/user/$u" ".config/systemd/user/$u" || stuck="$conf/systemd/user/$u"
        done
        for f in "$conf/autostart/"*.desktop; do
            [ -z "$stuck" ] && [ -f "$f" ] && [ "$(other_shells_py entry "$f" 2>/dev/null)" = "$name" ] || continue
            _shell_move "$f" ".config/autostart/$(basename "$f")" || stuck="$f"
        done
        for d in $dirs; do
            path="$(_shell_path "$d")"
            [ -z "$stuck" ] && [ -e "$path" ] || continue
            _shell_move "$path" "$d" || stuck="$path"
        done
        # one couldn't be moved: everything as it was, its packages untouched
        if [ -n "$stuck" ]; then
            f="$(_shell_unmove && echo ok)"
            command -v systemctl &>/dev/null && systemctl --user daemon-reload &>/dev/null
            for u in "${units[@]}"; do
                IFS=$'\t' read -r u _ _ state active _ <<<"$u"
                [[ "$state" == enabled* ]] && systemctl --user enable "$u" &>/dev/null
                [ "$active" = active ] && systemctl --user start "$u" &>/dev/null
            done
            if [ "$f" = ok ]; then
                rm -f "$backup/what-changed.txt"; find "$backup" -depth -type d -exec rmdir {} \; 2>/dev/null
                install_warn "$(T "{} was left as it is: {} couldn't be moved to a backup" "$name" "${stuck/#$HOME/\~}")"
            else
                install_warn "$(T "{} was left installed, but some of its files couldn't be put back: they are in {}" "$name" "${backup/#$HOME/\~}")"
            fi
            SHELLS_KEPT+=("$name")
            continue
        fi
        [ ${#units[@]} -gt 0 ] && systemctl --user daemon-reload &>/dev/null

        # its packages, one at a time: one another package needs is left, not the rest
        for pkg in $installed; do _shell_pkg_remove "$pkg"; done
        hash -r 2>/dev/null
        left="$(_shell_pkgs "$pkgs" | paste -sd ' ' -)"
        gone=""
        for pkg in $installed; do [[ " $left " == *" $pkg "* ]] || { gone+="${gone:+ }$pkg"; printf 'package uninstalled: %s\n' "$pkg" >> "$backup/what-changed.txt"; }; done
        path="$(_shell_cmd_here "$cmd")"
        if [ -z "$pkgs" ] && [ -z "$dirs" ]; then
            # (one that is only turned off, Ryoku: its program staying is no failure)
            echo -e "  ${C_GREEN}other shell:${RESET} $name turned off (it stays installed; its bar no longer starts)"
            SHELLS_REMOVED+=("$name")
        elif [ -n "$left" ]; then
            install_warn "$(T "{}: its files are out of the way, but it is still installed (needed by something else, or it couldn't be uninstalled): {}" "$name" "$left")"
            SHELLS_KEPT+=("$name")
        elif [ -n "$path" ]; then
            install_warn "$(T "{}: its files are out of the way, but its program is still here, from no package Monolith knows: {}" "$name" "$path")"
            SHELLS_KEPT+=("$name")
        else
            echo -e "  ${C_GREEN}other shell:${RESET} $name removed${gone:+ (uninstalled: $gone)}"
            SHELLS_REMOVED+=("$name")
        fi
        echo -e "        (its files: ${backup/#$HOME/\~})"
    done
    SHELL_STARTS=""
    [ "$any" = 1 ] || echo -e "  ${C_CYAN}other shells:${RESET} none found"
    [ ${#SHELLS_KEPT[@]} -eq 0 ]
}

# what the installer shows and does about other shells for the desktop picked ($DESKTOP):
# OTHER_SHELLS_FOUND (on it, shown in the menu), OTHER_SHELLS_HERE_LIST (one a line, removed when
# on), OTHER_SHELLS_ELSEWHERE (on other desktops: left alone), OTHER_SHELLS_SHARED (those on it that
# another desktop starts too: "Waybar (sway)"), OPT_REPLACE_SHELLS (what you chose for them; before
# that, on only when every one of them is plainly this desktop's alone)
declare -gA SHELL_CHOICE=()   # name: keep or remove, once you said so (on any desktop: it's one install)
other_shells_refresh() {
    local all here name else_="" also
    _shell_starts_load
    all="$(found_shells)"
    here="$(shells_on_desktop "${DESKTOP:-niri}")"
    OTHER_SHELLS_HERE_LIST="$here"
    OTHER_SHELLS_FOUND="$(printf '%s\n' "$here" | sed '/^$/d' | paste -sd ',' - | sed 's/,/, /g')"
    while read -r name; do
        [ -n "$name" ] || continue
        grep -qxF -- "$name" <<<"$here" && continue
        else_+="${else_:+, }$name ($(shell_desktops "$name" | sed 's/hyprland/Hyprland/; s/ /, /g'))"
    done <<<"$all"
    OTHER_SHELLS_ELSEWHERE="$else_"
    OTHER_SHELLS_SHARED=""
    OPT_REPLACE_SHELLS=false
    [ -n "$OTHER_SHELLS_FOUND" ] || return 0
    OPT_REPLACE_SHELLS=true
    while read -r name; do
        also="$(shell_also_on "$name" "${DESKTOP:-niri}")"
        [ -n "$also" ] && OTHER_SHELLS_SHARED+="${OTHER_SHELLS_SHARED:+, }$name ($also)"
        case "${SHELL_CHOICE[$name]:-}" in
            remove) ;;
            keep) OPT_REPLACE_SHELLS=false ;;
            *) shell_only_on "$name" "${DESKTOP:-niri}" || OPT_REPLACE_SHELLS=false ;;
        esac
    done <<<"$here"
    return 0
}
# Remove or Keep, picked in the menu: remembered for these shells, whichever desktop is looked at next
other_shells_toggle() {
    local name
    OPT_REPLACE_SHELLS=$([ "$OPT_REPLACE_SHELLS" = true ] && echo false || echo true)
    while read -r name; do
        [ -n "$name" ] && SHELL_CHOICE["$name"]=$([ "$OPT_REPLACE_SHELLS" = true ] && echo remove || echo keep)
    done <<<"${OTHER_SHELLS_HERE_LIST:-}"
}
