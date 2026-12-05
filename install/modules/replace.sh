#!/usr/bin/env bash
# Other shells: Monolith takes their place when asked (the installer's "Other shells" option, on
# whenever one is found; turn it off to keep one installed next to Monolith, as migrate.sh did
# before). For each shell found:
#   - it's stopped, and its packages are uninstalled with a plain `pacman -R` (never `-Rns`: what
#     it pulled in stays, Quickshell among it). On Gentoo it's deselected; on Fedora `rpm -e`.
#   - its own folders (its config, state, cache) are moved into a backup, not deleted:
#     ~/.local/share/monolith/replaced/<shell>-<date>/
#   - its autostart entries and systemd user services are taken away (into the same backup)
#   - its keys become Monolith's: merge_keys.py, run on the niri / Hyprland config afterwards
# Quickshell itself is never touched.

# name | packages (pacman; "illogical-impulse-*": every package with that start) | folders in $HOME | its command
# | the desktops it's made for (when no compositor config says where it's started; empty: any)
SHELL_TABLE=(
    "Noctalia|noctalia-shell noctalia-shell-git noctalia-qs|.config/quickshell/noctalia-shell .config/quickshell/noctalia .config/noctalia .local/share/noctalia .local/state/noctalia .cache/noctalia|noctalia-shell|niri hyprland mango"
    "Caelestia|caelestia-shell caelestia-shell-git caelestia-meta caelestia-cli caelestia-cli-git|.config/quickshell/caelestia .config/caelestia .local/state/caelestia .cache/caelestia|caelestia|hyprland"
    "DankMaterialShell|dms-shell dms-shell-bin dms-shell-git dankmaterialshell dankmaterialshell-git|.config/quickshell/dms .config/DankMaterialShell .local/state/DankMaterialShell .cache/DankMaterialShell|dms|niri hyprland mango"
    "illogical impulse|illogical-impulse-*|.config/quickshell/ii .config/illogical-impulse .local/state/quickshell/user .cache/illogical-impulse||hyprland"
    "HyprPanel|ags-hyprpanel-git hyprpanel hyprpanel-git|.config/hyprpanel|hyprpanel|hyprland"
    "Waybar|waybar waybar-git|.config/waybar|waybar|"
    "Serpantinum|serpantinum serpantinum-git|.local/share/serpantinum .config/serpantinum|serpantinumd|hyprland"
)

_shell_pkgs() {   # the installed packages of a table row's package list
    local list="$1" p
    if command -v pacman &>/dev/null; then
        for p in $list; do
            if [[ "$p" == *'*' ]]; then pacman -Qq 2>/dev/null | grep -E "^${p%\*}" || true
            else pacman -Q "$p" &>/dev/null && echo "$p"; fi
        done
    elif [ "${PM_NAME:-}" = dnf ] && command -v rpm &>/dev/null; then
        # (Fedora: Waybar from Fedora itself, the Quickshell ones from their COPRs, same names)
        for p in $list; do
            if [[ "$p" == *'*' ]]; then rpm -qa --qf '%{NAME}\n' 2>/dev/null | grep -E "^${p%\*}" || true
            else rpm -q "$p" &>/dev/null && echo "$p"; fi
        done
    fi
}

# the other shells on this PC (their names, one a line)
found_shells() {
    local row name pkgs dirs cmd d
    for row in "${SHELL_TABLE[@]}"; do
        IFS='|' read -r name pkgs dirs cmd _ <<<"$row"
        if [ -n "$(_shell_pkgs "$pkgs")" ]; then echo "$name"; continue; fi
        for d in $dirs; do [ -e "$HOME/$d" ] && { echo "$name"; continue 2; }; done
        if [ -n "$cmd" ] && command -v "$cmd" &>/dev/null && [[ "$(command -v "$cmd")" != *monolith* ]]; then echo "$name"; fi
    done
}

# the desktops a shell runs on: the compositors whose config starts it (Hyprland's, niri's,
# mango's), else the ones it's made for (Serpantinum: Hyprland); "any" for one started some other
# way that isn't made for one
shell_desktops() {
    local want="$1" row name pkgs dirs cmd home out=""
    for row in "${SHELL_TABLE[@]}"; do
        IFS='|' read -r name pkgs dirs cmd home <<<"$row"
        [ "$name" = "$want" ] || continue
        # (what names it in a config: its command, or its name's first word)
        local first; first="$(echo "$name" | cut -d' ' -f1 | tr 'A-Z' 'a-z')"
        local d kind
        for kind in hyprland niri mango; do
            case "$kind" in hyprland) d="${XDG_CONFIG_HOME:-$HOME/.config}/hypr" ;; niri) d="${XDG_CONFIG_HOME:-$HOME/.config}/niri" ;; mango) d="${XDG_CONFIG_HOME:-$HOME/.config}/mango" ;; esac
            [ -d "$d" ] || continue
            # (Monolith's own files there don't count, nor lines it turned off)
            if grep -rIi --exclude-dir=monolith --exclude='*monolith*' --exclude='*.before-*' -e "$first" ${cmd:+-e "$cmd"} "$d" 2>/dev/null | grep -viq 'monolith-off'; then out+="$kind "; fi
        done
        [ -n "$out" ] && { echo "${out% }"; return; }
        echo "${home:-any}"
        return
    done
    echo any
}

# the shells found that run on desktop $1 (one a line): the ones the installer offers to remove
shells_on_desktop() {
    local name ds
    while read -r name; do
        [ -n "$name" ] || continue
        ds=" $(shell_desktops "$name") "
        [[ "$ds" == *" $1 "* ]] && echo "$name"
    done < <(found_shells)
}

# remove_other_shells [name…]: those (all found when none are named)
remove_other_shells() {
    local row name pkgs dirs cmd d pkg backup any=0 when only=" $* "
    when="$(date +%Y%m%d-%H%M%S)"
    for row in "${SHELL_TABLE[@]}"; do
        IFS='|' read -r name pkgs dirs cmd _ <<<"$row"
        # (only the ones asked for: a shell on another desktop is left alone)
        [ $# -eq 0 ] || [[ "$only" == *" $name "* ]] || continue
        local installed have_dir=0
        installed="$(_shell_pkgs "$pkgs" | tr '\n' ' ')"
        for d in $dirs; do [ -e "$HOME/$d" ] && have_dir=1; done
        [ -n "$installed" ] || [ "$have_dir" = 1 ] || { [ -n "$cmd" ] && command -v "$cmd" &>/dev/null; } || continue
        any=1
        backup="$HOME/.local/share/monolith/replaced/$(echo "$name" | tr ' A-Z' '-a-z')-$when"
        mkdir -p "$backup"

        # stopped (never a shell interpreter, never this installer, never anything of Monolith's):
        # however it was started (qs -c noctalia, qs --config …, qs -p /etc/xdg/quickshell/…),
        # then by its command, as before
        other_shells_py stop --shell "$name" >/dev/null 2>&1
        if [ -n "$cmd" ]; then
            local pid comm
            for pid in $(pgrep -u "$(id -u)" -f -- "(^|/)$cmd( |$)|quickshell.*$cmd|qs .*-c *$cmd" 2>/dev/null); do
                [ "$pid" = "$$" ] && continue
                comm="$(ps -o comm= -p "$pid" 2>/dev/null)"
                case "$comm" in bash|sh|dash|zsh|fish|python*|sudo|"") continue ;; esac
                tr '\0' ' ' < "/proc/$pid/cmdline" 2>/dev/null | grep -q monolith && continue
                kill "$pid" 2>/dev/null
            done
        fi

        # its systemd user services and autostart entries: into the backup
        if command -v systemctl &>/dev/null && systemctl --user show-environment &>/dev/null; then
            local unit exec
            while read -r unit _; do
                [ -n "$unit" ] || continue
                exec="$(systemctl --user show -p ExecStart --value "$unit" 2>/dev/null)"
                { [ -n "$cmd" ] && grep -qi -- "$cmd" <<<"$unit $exec"; } || grep -qi -- "$(echo "$name" | cut -d' ' -f1)" <<<"$unit" || continue
                systemctl --user disable --now "$unit" &>/dev/null
                [ -f "$HOME/.config/systemd/user/$unit" ] && mv "$HOME/.config/systemd/user/$unit" "$backup/" 2>/dev/null
            done < <(systemctl --user list-unit-files --type=service --no-legend 2>/dev/null)
            systemctl --user daemon-reload &>/dev/null
        fi
        local f
        for f in "$HOME/.config/autostart/"*.desktop; do
            [ -f "$f" ] && [ -n "$cmd" ] || continue
            grep -q "^Exec=.*$cmd" "$f" && mv "$f" "$backup/" 2>/dev/null
        done

        # its packages (plain -R, one at a time: one another package needs is left, not the rest)
        if [ -n "$installed" ]; then
            if command -v pacman &>/dev/null; then
                for pkg in $installed; do sudo pacman -R --noconfirm "$pkg" &>/dev/null || true; done
            elif [ "${PM_NAME:-}" = dnf ]; then
                # (rpm -e: that package alone, as pacman -R; dnf remove takes what it pulled in too)
                for pkg in $installed; do sudo rpm -e "$pkg" &>/dev/null || true; done
            elif declare -F pm_remove_pkg &>/dev/null; then
                for pkg in $installed; do pm_remove_pkg "$pkg"; done
            fi
        fi
        # its folders: into the backup
        for d in $dirs; do
            [ -e "$HOME/$d" ] || continue
            mkdir -p "$backup/$(dirname "$d")"
            mv "$HOME/$d" "$backup/$d" 2>/dev/null
        done
        local left
        left="$(_shell_pkgs "$pkgs" | tr '\n' ' ')"
        echo -e "  ${C_GREEN}other shell:${RESET} $name removed${left:+ ${C_YELLOW}(still installed, needed by something else: $left)${RESET}}"
        echo -e "        (its files: ${backup/#$HOME/\~})"
    done
    [ "$any" = 1 ] || echo -e "  ${C_CYAN}other shells:${RESET} none found"
}

# what the installer shows and does about other shells for the desktop picked ($DESKTOP):
# OTHER_SHELLS_FOUND (on it, shown in the menu), OTHER_SHELLS_HERE_LIST (one a line, removed when
# on), OTHER_SHELLS_ELSEWHERE (on other desktops: left alone), OPT_REPLACE_SHELLS (on when there's one)
other_shells_refresh() {
    local all here name else_=""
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
    OPT_REPLACE_SHELLS=false
    [ -n "$OTHER_SHELLS_FOUND" ] && OPT_REPLACE_SHELLS=true
    return 0
}
