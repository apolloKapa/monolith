#!/usr/bin/env bash
# Copies the shell, the dotfiles extras and the settings into place.

# (edits of your files, and the record of the ones Monolith made)
source "$(dirname "${BASH_SOURCE[0]}")/edit.sh"

SHELL_HOME="$HOME/.local/share/monolith"
# (where the shell and `monolith` look for it too. It was ~/.local/state whatever XDG_STATE_HOME
# said: OLD_STATE_DIR, read when there's nothing in the right place, and moved over by deploy_shell)
STATE_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/monolith"
OLD_STATE_DIR="$HOME/.local/state/monolith"
VERSION_FILE="$STATE_DIR/version"
SETTINGS_FILE="$HOME/.config/monolith/settings.json"
BIN_DIR="$HOME/.local/bin"

# what couldn't be done, without stopping the install: now, and on the finish page (install_warn,
# ui.sh; plain without it). The sentence, then what goes in its {}
deploy_warn() {
    if declare -f install_warn >/dev/null && declare -f T >/dev/null; then install_warn "$(T "$@")"; return; fi
    local out="$1" a; shift
    for a in "$@"; do out="${out/\{\}/"$a"}"; done
    echo "  [ WARN ] $out"
}

version_file() { if [ -f "$VERSION_FILE" ]; then echo "$VERSION_FILE"; else echo "$OLD_STATE_DIR/version"; fi; }

# (the record alone isn't enough: one left behind by a removal made a new install look like an update)
detect_install_state() {
    if [ -f "$(version_file)" ] && { [ -x "$BIN_DIR/monolith" ] || [ -x "$BIN_DIR/monolithd" ] || [ -e "$SHELL_HOME/bin/monolith" ]; }; then echo "current"; else echo "fresh"; fi
}

installed_version() {
    awk -F= '/^MONOLITH_VERSION=/{gsub(/"/, "", $2); print $2}' "$(version_file)" 2>/dev/null
}

repo_version() {
    cat "$1/monolith/version.txt" 2>/dev/null | xargs
}

repo_commit() {
    # (downloaded without git: install.sh's get_archive wrote it down)
    [ ! -d "$1/.git" ] && [ -s "$1/.commit" ] && { head -n 1 "$1/.commit"; return; }
    git -C "$1" rev-parse --short HEAD 2>/dev/null || echo "local"
}

# the shell: ~/.local/share/monolith/{bin,shell,install}, `monolith` linked into ~/.local/bin.
# The new copy is made next to the one in place and checked first (stage_shell), so a full disk or
# a file that can't be read leaves the Monolith you have as it is; then the two change places.
stage_shell() {
    local project_root="$1" new="$SHELL_HOME.new" f
    # (an install cut off between the two steps below: the old copy goes back in its place)
    [ -e "$SHELL_HOME" ] || [ ! -d "$SHELL_HOME.old" ] || mv "$SHELL_HOME.old" "$SHELL_HOME"
    # (`monolith rollback` cut off between its two: the same)
    [ -e "$SHELL_HOME" ] || [ ! -d "$HOME/.local/share/monolith-before.swap/share" ] || mv "$HOME/.local/share/monolith-before.swap/share" "$SHELL_HOME"
    stage_drop || return 1
    # (a copy of the installer goes with it, so `monolith install` works without the repo around)
    mkdir -p "$new" "$BIN_DIR" \
        && cp -r "$project_root/monolith/bin" "$project_root/monolith/shell" "$project_root/monolith/LICENSE" "$project_root/monolith/version.txt" "$new/" \
        && cp -r "$project_root/install" "$new/install" \
        && printf 'REPO_SLUG="%s"\nMONOLITH_BRANCH="%s"\n' "$REPO_SLUG" "$MONOLITH_BRANCH" > "$new/install/source.env" \
        || { rm -rf "$new"; return 1; }
    # (Strata's own installer: `monolith strata install`, Settings → Extras → Strata)
    cp "$project_root/monolith/native/strata/get.sh" "$new/install/strata-get.sh" 2>/dev/null || true
    # (Vessel's: `monolith vessel install`, Settings → Extras → Vessel)
    cp "$project_root/monolith/native/vessel/get.sh" "$new/install/vessel-get.sh" 2>/dev/null || true
    # (Chisel's: `monolith chisel install`, Settings → Extras → Chisel)
    cp "$project_root/monolith/native/chisel/get.sh" "$new/install/chisel-get.sh" 2>/dev/null || true
    # (this version's login theme, for `monolith login-theme`: login-theme.sh)
    cp -r "$project_root/sddm" "$new/sddm" 2>/dev/null || rm -rf "$new/sddm"
    # Monolith's niri keymap, which Hyprland's key layout is made from (modules/hyprland.sh)
    cp "$project_root/config/niri/config/keybinds.kdl" "$new/install/niri-keybinds.kdl" 2>/dev/null || true
    chmod +x "$new"/bin/* "$new"/install/*.sh "$new"/shell/scripts/* || true
    for f in bin/monolith version.txt install/install.sh install/uninstall.sh install/modules/deploy.sh shell/scripts/app_colours.py; do
        [ -s "$new/$f" ] || { rm -rf "$new"; return 1; }
    done
    sh -n "$new/bin/monolith" 2>/dev/null || { rm -rf "$new"; return 1; }
}

# the new copy away again; one an install was cut off in may hold the backups of replaced shells
stage_drop() {
    local new="$SHELL_HOME.new"
    if [ -d "$new/replaced" ]; then
        [ -d "$SHELL_HOME" ] && [ ! -e "$SHELL_HOME/replaced" ] && mv "$new/replaced" "$SHELL_HOME/replaced" || return 1
    fi
    rm -rf "$new"
}

# The version you have, kept before an update replaces it: `monolith rollback` (Settings → General →
# Updates & about) puts it back. One is kept; the same version installed again leaves it as it is.
# Never a reason for an update to stop
# (made ready before the new program is fetched, and in the old kept one's place only once that's here:
# an update that failed took the version to go back to with it)
BEFORE_DIR="$HOME/.local/share/monolith-before"
keep_before_done() {
    [ -e "$BEFORE_DIR.new/.ready" ] || return 0
    rm -rf "$BEFORE_DIR" && mv "$BEFORE_DIR.new" "$BEFORE_DIR" && rm -f "$BEFORE_DIR/.ready" && : > "$BEFORE_DIR.under-way"
    return 0
}
keep_before_drop() { rm -rf "$BEFORE_DIR.new"; }
keep_before() {
    local project_root="$1" new="$BEFORE_DIR.new" f
    [ -s "$SHELL_HOME/version.txt" ] && [ -x "$BIN_DIR/monolith-bar" ] || return 0
    cmp -s "$SHELL_HOME/version.txt" "$project_root/monolith/version.txt" && { keep_before_drop; return 0; }
    # (cut off just after the new program came: the copy made then is the whole one)
    if [ -e "$new/.ready" ] && ! cmp -s "$BIN_DIR/monolith-bar" "$new/bin/monolith-bar"; then keep_before_done; return 0; fi
    # (an update that was cut off halfway: the program is the new one already, its files are the old
    # ones. The copy from before that try is the whole one, and stays)
    [ -e "$BEFORE_DIR.under-way" ] && [ -x "$BEFORE_DIR/bin/monolith-bar" ] && return 0
    rm -rf "$new"
    if mkdir -p "$new/share" "$new/bin" && cp -a "$SHELL_HOME"/bin "$SHELL_HOME"/shell "$SHELL_HOME"/install "$SHELL_HOME"/version.txt "$new/share/" 2>/dev/null; then
        for f in LICENSE sddm; do [ ! -e "$SHELL_HOME/$f" ] || cp -a "$SHELL_HOME/$f" "$new/share/" || { rm -rf "$new"; return 0; }; done
        for f in monolith-bar bedrock start-bedrock; do
            { [ ! -f "$BIN_DIR/$f" ] || [ -L "$BIN_DIR/$f" ]; } || cp -p "$BIN_DIR/$f" "$new/bin/$f" || { rm -rf "$new"; return 0; }
        done
        # (your settings too: a newer version may have written them its own way)
        [ ! -f "$HOME/.config/monolith/next.json" ] || cp -p "$HOME/.config/monolith/next.json" "$new/next.json" || true
        # (and which version it is on record: `monolith rollback` puts that back too, or the look for
        # updates goes on comparing with the newer one)
        [ ! -f "$(version_file)" ] || cp -p "$(version_file)" "$new/version" || true
        : > "$new/.ready"
    else rm -rf "$new"; fi
    return 0
}

# 1: nothing was changed, the copy you had is still in its place
deploy_shell() {
    local project_root="$1" new="$SHELL_HOME.new" old="$SHELL_HOME.old"
    [ -s "$new/version.txt" ] || stage_shell "$project_root" || return 1
    # (shells Monolith replaced were backed up in here: moved out, to where they're kept now
    # (replace.sh). What couldn't be moved comes along, and is never deleted)
    if declare -f keep_replaced_backups >/dev/null; then keep_replaced_backups || true; fi
    if [ -n "$(ls -A "$SHELL_HOME/replaced" 2>/dev/null)" ]; then
        mv "$SHELL_HOME/replaced" "$new/replaced" || { stage_drop; return 1; }
    fi
    if rm -rf "$old" && { [ ! -e "$SHELL_HOME" ] || mv "$SHELL_HOME" "$old"; } && mv "$new" "$SHELL_HOME"; then
        # (Hyprland's title bars, built here: with the folder that goes they went too, at every update)
        if [ -d "$old/plugins" ] && [ ! -e "$SHELL_HOME/plugins" ]; then mv "$old/plugins" "$SHELL_HOME/plugins" || true; fi
        rm -rf "$old" "$BEFORE_DIR.under-way"
    else
        [ -e "$SHELL_HOME" ] || [ ! -e "$old" ] || mv "$old" "$SHELL_HOME"
        stage_drop
        return 1
    fi
    { ln -sf "$SHELL_HOME/bin/monolith" "$BIN_DIR/monolith" && [ -x "$BIN_DIR/monolith" ]; } || return 1
    # (the records kept in the wrong place before, with an XDG_STATE_HOME of your own)
    if [ "$STATE_DIR" != "$OLD_STATE_DIR" ] && [ -f "$OLD_STATE_DIR/version" ] && mkdir -p "$STATE_DIR"; then
        local f
        for f in version kitty_fastfetch.done; do
            [ -f "$OLD_STATE_DIR/$f" ] || continue
            if [ -e "$STATE_DIR/$f" ]; then rm -f "$OLD_STATE_DIR/$f"; else mv "$OLD_STATE_DIR/$f" "$STATE_DIR/$f"; fi
        done
    fi
    # the fonts that come with Monolith (Settings → Theme → Colours & icons → Font)
    if [ -d "$project_root/monolith/fonts" ]; then
        mkdir -p "${XDG_DATA_HOME:-$HOME/.local/share}/fonts/monolith"
        cp "$project_root"/monolith/fonts/* "${XDG_DATA_HOME:-$HOME/.local/share}/fonts/monolith/"
        command -v fc-cache >/dev/null && fc-cache -f "${XDG_DATA_HOME:-$HOME/.local/share}/fonts/monolith" >/dev/null 2>&1
    fi
    # the icon font every icon in the shell is drawn with (downloaded: it's 15 MB)
    if [ -x "$project_root/monolith/shell/scripts/icon-font.sh" ] || [ -f "$project_root/monolith/shell/scripts/icon-font.sh" ]; then
        sh "$project_root/monolith/shell/scripts/icon-font.sh"
        [ $? -eq 1 ] && echo "Couldn't download the icon font (Material Symbols); the shell will try again when it starts."
    fi
    # the classic shell's daemon and the new shell's trial copy are gone
    rm -f "$BIN_DIR/monolithd" "$BIN_DIR/monolith-next"
    rm -rf "$HOME/.local/share/monolith-next"
    echo -e "  ${C_GREEN}shell:${RESET} installed to $SHELL_HOME"
    return 0
}

# the shell's files couldn't be copied: said, the shell that was running started again, and the end
deploy_failed() {
    local _wiz=$WIZ_ON
    # (its new program may be in place already: the one its files are for, back)
    if [ -e "$BEFORE_DIR.under-way" ] && [ -x "$BEFORE_DIR/bin/monolith-bar" ] && cmp -s "$BEFORE_DIR/share/version.txt" "$SHELL_HOME/version.txt"; then
        cp -p "$BEFORE_DIR/bin/monolith-bar" "$BIN_DIR/.monolith-bar.back" && mv -f "$BIN_DIR/.monolith-bar.back" "$BIN_DIR/monolith-bar" && rm -f "$BEFORE_DIR.under-way"
        rm -f "$BIN_DIR/.monolith-bar.back"
    fi
    progress_end
    [ "$_wiz" = true ] && wizard_failed "Its files could not be copied (a full disk?). The shell you have stays as it was." \
        "$(T "What went wrong is in {}" "${PROG_LOG/#$HOME/\~}")" "Try again later with: monolith install --update"
    wizard_stop
    declare -f tui_end >/dev/null && tui_end
    printf '\n%s%sMonolith was not installed: its files could not be copied to %s.%s\n' "$BOLD" "$C_RED" "$SHELL_HOME" "$RESET"
    printf 'The shell you have stays as it was. What went wrong is in %s\n' "${PROG_LOG:-the output above}"
    printf 'Try again later with: monolith install --update\n'
    if [ "${SHELL_WAS_RUNNING:-false}" = true ]; then shell_back >/dev/null 2>&1; SHELL_WAS_RUNNING=false; fi
    exit 1
}

# icon packs that come with Monolith (config/icons/<pack>) go to ~/.local/share/icons, where
# Settings → Theme → Icons finds them. A pack Monolith put there (it carries .monolith-icon-pack)
# is refreshed on every install/update; a folder of the same name you put there yourself is kept.
install_icon_packs() {
    local project_root="$1" pack name dest new old
    local icons_home="${XDG_DATA_HOME:-$HOME/.local/share}/icons"
    [ -d "$project_root/config/icons" ] || return 0
    mkdir -p "$icons_home"
    for pack in "$project_root"/config/icons/*/; do
        [ -f "$pack/index.theme" ] || continue
        name="$(basename "$pack")"
        dest="$icons_home/$name"
        if [ -e "$dest" ] && [ ! -f "$dest/.monolith-icon-pack" ]; then
            echo -e "  ${C_GREEN}icons:${RESET} $name is already in $icons_home (yours, kept)"
            continue
        fi
        # (the new one made next to it first: the one you have goes only once that's whole)
        new="$icons_home/.$name.monolith-new" old="$icons_home/.$name.monolith-old"
        [ -e "$dest" ] || [ ! -d "$old" ] || mv "$old" "$dest"
        if rm -rf "$new" "$old" && cp -a "$pack" "$new" && [ -s "$new/index.theme" ] && touch "$new/.monolith-icon-pack" \
            && { [ ! -e "$dest" ] || mv "$dest" "$old"; } && mv "$new" "$dest"; then
            rm -rf "$old"
        else
            [ -e "$dest" ] || [ ! -e "$old" ] || mv "$old" "$dest"
            rm -rf "$new"
            deploy_warn "The icon pack {} couldn't be copied (the one there before stays): {}" "$name" "$icons_home"
            continue
        fi
        command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -qf "$dest" 2>/dev/null || true
        echo -e "  ${C_GREEN}icons:${RESET} $name installed to $icons_home"
    done
}

# the cursor packs that come with Monolith (config/cursors/cursors.tar.xz: six themes, as their
# makers ship them): the same way, next to the icon packs, where Settings → Appearance → Cursor
# shows them. One the system has already isn't put there twice
install_cursor_packs() {
    local archive="$1/config/cursors/cursors.tar.xz" box pack name dest old n=0
    local icons_home="${XDG_DATA_HOME:-$HOME/.local/share}/icons"
    [ -f "$archive" ] || return 0
    mkdir -p "$icons_home"
    box="$icons_home/.monolith-cursors-new"
    rm -rf "$box"
    if ! mkdir "$box" || ! { tar -xJf "$archive" -C "$box" 2>/dev/null \
        || python3 -c 'import sys, tarfile; tarfile.open(sys.argv[1]).extractall(sys.argv[2])' "$archive" "$box" 2>/dev/null; }; then
        rm -rf "$box"
        deploy_warn "The cursor packs couldn't be unpacked (the ones there before stay): {}" "$icons_home"
        return 0
    fi
    for pack in "$box"/*/; do
        name="$(basename "$pack")"
        dest="$icons_home/$name" old="$icons_home/.$name.monolith-old"
        [ -e "$dest" ] || [ ! -d "$old" ] || mv "$old" "$dest"
        if [ -e "$dest" ]; then
            [ -f "$dest/.monolith-icon-pack" ] || continue
        elif [ -d "/usr/share/icons/$name/cursors" ] || [ -d "/usr/local/share/icons/$name/cursors" ]; then continue; fi
        if [ -d "$pack/cursors" ] && touch "$pack/.monolith-icon-pack" && rm -rf "$old" \
            && { [ ! -e "$dest" ] || mv "$dest" "$old"; } && mv "${pack%/}" "$dest"; then
            rm -rf "$old"; n=$((n + 1))
        else
            [ -e "$dest" ] || [ ! -e "$old" ] || mv "$old" "$dest"
            deploy_warn "The cursor pack {} couldn't be copied (the one there before stays): {}" "$name" "$icons_home"
        fi
    done
    rm -rf "$box"
    [ "$n" = 0 ] || echo -e "  ${C_GREEN}cursors:${RESET} $n packs installed to $icons_home"
}

# extras next to the shell: the bundled icon and cursor packs, ~/.local/bin on the PATH, kitty's fastfetch
deploy_dotfiles_extras() {
    local project_root="$1"
    mkdir -p "$BIN_DIR" "$HOME/.config"
    install_icon_packs "$project_root"
    install_cursor_packs "$project_root"
    ensure_bin_on_path
    setup_kitty_config "$project_root"
    setup_foot_config "$project_root"
    setup_kitty_fastfetch
    # the Fastfetchlings presets (Settings -> Appearance): the bundled ones that are missing, and
    # the Monolith one in use when you have no fastfetch config of your own
    command -v python3 >/dev/null && python3 "$SHELL_HOME/shell/scripts/fastfetch.py" seed >/dev/null 2>&1 || true
}

# kitty: Monolith's matugen writes ~/.config/kitty/colors.conf, but kitty only reads kitty.conf.
# No kitty.conf: install Monolith's (font, size, colours). One of your own: kept, and only the
# include line for the colours is added when it's missing.
setup_kitty_config() {
    local project_root="$1"
    local dir="${XDG_CONFIG_HOME:-$HOME/.config}/kitty"
    local conf="$dir/kitty.conf" src="$project_root/config/kitty/kitty.conf" rx
    mkdir -p "$dir"
    # (the whole name, at the end of the line: "include colors.conf.old" is another file, and kitty
    # takes no comment after it. ~/.config only when that's where kitty's folder is)
    rx="$(printf '%s' "$dir" | sed 's/[][\.*^$+?(){}|]/\\&/g')/"
    [ "$dir" = "$HOME/.config/kitty" ] && rx="$rx|~/\\.config/kitty/"
    if [ ! -e "$conf" ]; then
        [ -f "$src" ] || return 0
        cp "$src" "$conf"
        echo -e "  ${C_GREEN}kitty:${RESET} config installed ($conf)"
    elif ! grep -qsE "^[[:space:]]*include[[:space:]]+($rx|\\./)?colors\\.conf[[:space:]]*\$" "$conf"; then
        printf '\n# Added by the Monolith installer: colours from your wallpaper\ninclude colors.conf\n' >> "$conf"
        echo -e "  ${C_GREEN}kitty:${RESET} Monolith's colours added to $conf"
    fi
}

# foot: the terminal where kitty can't run (OpenBSD's kitty is X11 only, FreeBSD's needs Linux
# emulation; pm_fix_keys puts it on the terminal key there). Without a foot.ini it opened at
# foot's own 8 pt, tiny next to everything else: Monolith's, as kitty's (JetBrains Mono 14,
# scaled with the screen), and the wallpaper's colours (app_colours.py writes colors.ini). One of
# your own: kept as it is.
setup_foot_config() {
    local project_root="$1"
    command -v foot &>/dev/null || return 0
    local dir="${XDG_CONFIG_HOME:-$HOME/.config}/foot"
    local conf="$dir/foot.ini" src="$project_root/config/foot/foot.ini"
    [ -f "$src" ] || return 0
    mkdir -p "$dir"
    # (foot warns in every window about an include that isn't there)
    [ -e "$dir/colors.ini" ] || : > "$dir/colors.ini"
    # (the colours by the path Monolith writes them to: foot.ini's own says ~/.config, and with an
    # XDG_CONFIG_HOME of yours foot read an old file there, or none)
    local want
    want="$(foot_include "$dir" < "$src")"
    if [ ! -e "$conf" ]; then
        printf '%s\n' "$want" > "$conf" || return 0
        made_note "$conf"
        echo -e "  ${C_GREEN}foot:${RESET} config installed ($conf)"
    # (Monolith's, unchanged: noted, so `monolith remove` knows it, and with the right path)
    elif cmp -s "$src" "$conf" || [ "$(cat "$conf")" = "$want" ]; then
        [ "$(cat "$conf")" = "$want" ] || printf '%s\n' "$want" | file_write "$conf" || return 0
        made_note "$conf"
    # (one you changed: only that line, while it still says ~/.config)
    elif grep -qs '^# foot config from Monolith' "$conf" && [ "$(foot_include "$dir" < "$conf")" != "$(cat "$conf")" ]; then
        file_through "$conf" foot_include "$dir"
    fi
    return 0
}

# foot.ini (in, out) with its colours' line saying this folder, when that isn't ~/.config/foot
foot_include() {
    FOOT_DIR="$1" FOOT_USUAL="$HOME/.config/foot" awk '
        $0 == "include=~/.config/foot/colors.ini" && ENVIRON["FOOT_DIR"] != ENVIRON["FOOT_USUAL"] { $0 = "include=" ENVIRON["FOOT_DIR"] "/colors.ini" }
        { print }'
}

# does a shell's startup file run fastfetch? (a comment that only mentions it doesn't)
runs_fastfetch() { cat "$@" 2>/dev/null | sed -e 's/^[[:space:]]*#.*//' -e 's/[[:space:]]#.*//' | grep -q fastfetch; }

FF_START='# >>> monolith fastfetch'
FF_END='# <<< monolith fastfetch <<<'

# kitty greets you with Monolith's fastfetch: your login shell runs it when it starts inside kitty.
# fish gets its own conf.d file; bash and zsh a marked block at the end of their rc. Done once for
# each shell: if you take it out again, updates leave it out. Skipped while your shell already runs
# fastfetch (that isn't "done": it's looked at again next time).
setup_kitty_fastfetch() {
    local flag="$STATE_DIR/kitty_fastfetch.done" fresh=true
    command -v fastfetch &>/dev/null || return 0
    local login_shell rc
    login_shell="$(basename "$(getent passwd "$USER" 2>/dev/null | cut -d: -f7)")"
    [ -n "$login_shell" ] || login_shell="$(basename "${SHELL:-bash}")"
    case "$login_shell" in mksh | sh) login_shell=ksh ;; esac
    local ff="${XDG_CONFIG_HOME:-$HOME/.config}/fish/conf.d/monolith-fastfetch.fish"
    # (the shells it was set up in, a line each: one with no block any more is one you took it out
    # of. The mark was an empty file before, one for all shells: it stands for the ones that have
    # the block now; when none has, you took it out, of the shell you use)
    if [ -f "$flag" ] && [ ! -s "$flag" ]; then
        {
            grep -qs "^$FF_START" "$HOME/.bashrc" && echo bash
            grep -qs "^$FF_START" "$HOME/.zshrc" && echo zsh
            grep -qs "^$FF_START" "$HOME/.kshrc" && echo ksh
            [ -f "$ff" ] && echo fish
        } > "$flag"
        [ -s "$flag" ] || echo "$login_shell" > "$flag"
    fi
    # (done before: only Monolith's own file or block is brought up to date)
    grep -qsx "$login_shell" "$flag" && fresh=false
    case "$login_shell" in
        fish)
            local fish_dir="${XDG_CONFIG_HOME:-$HOME/.config}/fish" kept=0
            made_same "$ff" || kept=$?
            # (fastfetch that fits the terminal: `monolith fastfetch`; typed without options, the same.
            # A file of yours, or Monolith's that you changed (kept 1), stays)
            if [ -e "$ff" ] && { [ "$kept" = 1 ] || ! grep -qs '^# Added by the Monolith installer' "$ff"; }; then :
            elif [ -e "$ff" ] || { [ "$fresh" = true ] && ! runs_fastfetch "$fish_dir/config.fish" "$fish_dir"/conf.d/*.fish; }; then
                mkdir -p "$fish_dir/conf.d"
                printf '%s\n' "# Added by the Monolith installer: fastfetch when kitty opens (delete this file to stop it)" \
                    "# (sized to the terminal: the preset, with a small logo, or without one)" \
                    "function fastfetch --wraps fastfetch" \
                    "    if test (count \$argv) -eq 0; and test -x ~/.local/bin/monolith" \
                    "        ~/.local/bin/monolith fastfetch" \
                    "    else" \
                    "        command fastfetch \$argv" \
                    "    end" \
                    "end" \
                    "if status is-interactive; and begin; set -q KITTY_WINDOW_ID; or string match -q 'foot*' -- \$TERM; end" "    fastfetch" "end" \
                    | file_write "$ff" || return 0
                made_note "$ff"
                echo -e "  ${C_GREEN}kitty:${RESET} fastfetch shows when kitty opens, sized to the terminal ($ff)"
            else return 0
            fi
            ;;
        bash|zsh)
            rc="$HOME/.${login_shell}rc"
            fastfetch_block "$rc" "$fresh" "# >>> monolith fastfetch (added by the Monolith installer: fastfetch when kitty opens) >>>
if [[ \$- == *i* && ( -n \"\$KITTY_WINDOW_ID\" || \$TERM == foot* ) ]]; then
    if [ -x ~/.local/bin/monolith ]; then ~/.local/bin/monolith fastfetch; else fastfetch; fi
fi
# <<< monolith fastfetch <<<" || return 0
            echo -e "  ${C_GREEN}kitty:${RESET} fastfetch shows when kitty opens (end of $rc)"
            ;;
        ksh)
            # (OpenBSD's own shell: ksh reads ~/.kshrc when ENV names it, from ~/.profile)
            rc="$HOME/.kshrc"
            fastfetch_block "$rc" "$fresh" "# >>> monolith fastfetch (added by the Monolith installer: fastfetch when the terminal opens) >>>
case \$- in *i*)
    if [ -n \"\$KITTY_WINDOW_ID\" ] || case \$TERM in foot*) true ;; *) false ;; esac; then
        if [ -x ~/.local/bin/monolith ]; then ~/.local/bin/monolith fastfetch; else fastfetch; fi
    fi ;;
esac
# <<< monolith fastfetch <<<" || return 0
            if ! grep -qs '^[[:space:]]*\(export[[:space:]]\+\)\?ENV=' "$HOME/.profile"; then
                printf '\n%s\n' 'export ENV=$HOME/.kshrc # added by Monolith' >> "$HOME/.profile"
            fi
            echo -e "  ${C_GREEN}terminal:${RESET} fastfetch shows when the terminal opens (end of $rc)"
            ;;
        *) return 0 ;;
    esac
    grep -qsx "$login_shell" "$flag" || { mkdir -p "$STATE_DIR" && echo "$login_shell" >> "$flag"; }
}

# fastfetch_block RC FRESH BLOCK: BLOCK at the end of RC, in the place of an older one of Monolith's
# (0). 1: RC left as it is: you took the block out, a line of yours runs fastfetch, or the block's
# markers aren't whole any more
fastfetch_block() {
    local rc="$1" had=0
    marked_block "$rc" "$FF_START" "$FF_END" || had=$?
    if [ "$had" = 2 ]; then
        deploy_warn "Monolith's fastfetch lines in {} have lost one of their two marker lines, so the file was left as it is. Take the rest of them out by hand; the next update puts them back" "$rc"
        return 1
    fi
    [ "$had" = 0 ] || [ "$2" = true ] || return 1
    [ "$had" = 1 ] || marked_block_drop "$rc" "$FF_START" "$FF_END" || return 1
    runs_fastfetch "$rc" && return 1
    printf '\n%s\n' "$3" >> "$rc"
}

# niri (via niri-session) gets its PATH from the systemd user manager, which on a fresh PC has
# no ~/.local/bin: `spawn-at-startup "monolith"` found nothing and the shell never started
# (the plain grey niri screen), and every `spawn "monolith" ...` keybind did nothing.
# environment.d puts it on the PATH of everything the session starts, from the next login.
ensure_bin_on_path() {
    local conf="${XDG_CONFIG_HOME:-$HOME/.config}/environment.d/60-monolith-path.conf"
    if [ ! -f "$conf" ]; then
        mkdir -p "$(dirname "$conf")"
        printf '%s\n' '# Added by the Monolith installer: its command (monolith) lives here' 'PATH=$HOME/.local/bin:${PATH}' > "$conf" && made_note "$conf"
        echo -e "  ${C_CYAN}path:${RESET} $BIN_DIR added to the session PATH ($conf)"
    fi
}

# settings.json: kept if you have one, otherwise the repo's defaults with this machine's paths
# (1: it couldn't be made; the shell runs on its own defaults)
init_settings() {
    local project_root="$1"
    local wallpaper_dir="$2" jq_ok=true new="$SETTINGS_FILE.monolith-new"
    # (a jq that's missing or won't start says nothing about the file, so it isn't touched then: it
    # was taken for an empty one, and emptied)
    [ "$(jq -n 1 2>/dev/null)" = 1 ] || jq_ok=false
    if [ -s "$SETTINGS_FILE" ]; then
        # an existing file is kept, unless it's just the empty `{}` the shell's scripts create on first use
        if [ "$jq_ok" = false ] || [ ! -r "$SETTINGS_FILE" ] || jq -e 'length > 0' "$SETTINGS_FILE" >/dev/null 2>&1; then
            echo -e "  ${C_CYAN}settings:${RESET} keeping $SETTINGS_FILE"
            return 0
        fi
        # (one that isn't whole JSON: kept next to the new one)
        if ! jq empty "$SETTINGS_FILE" >/dev/null 2>&1; then
            local broken="$SETTINGS_FILE.broken-$(date +%Y%m%d-%H%M%S)"
            if cp -p "$SETTINGS_FILE" "$broken"; then deploy_warn "Your settings file couldn't be read, so a new one was made; the old one is kept as {}" "$broken"
            else return 1; fi
        fi
    fi
    mkdir -p "$(dirname "$SETTINGS_FILE")"

    local src="$project_root/config/monolith/settings.json" from="defaults"

    # the defaults carry my /home/<user>/ paths: point them at this home first, then set this
    # machine's wallpaper folder and avatar (so those don't get rewritten twice)
    if [ "$jq_ok" = true ] && sed -e "s|/home/[^/\"]*/|$HOME/|g" "$src" \
        | jq --arg user "$USER" --arg wp "$wallpaper_dir" '
            # no location: each person sets their own in Settings -> General
            del(.general.location)
            | .wallpaperDir = $wp
            | (if .general.avatarPath then .general.avatarPath = "/var/lib/AccountsService/icons/\($user)" else . end)
        ' > "$new" && jq -e 'length > 0' "$new" >/dev/null 2>&1 && file_write "$SETTINGS_FILE" < "$new"; then
        rm -f "$new"
        echo -e "  ${C_GREEN}settings:${RESET} created from $from"
        return 0
    fi
    rm -f "$new"
    deploy_warn "Monolith's first settings couldn't be written (is jq installed?): {}" "$SETTINGS_FILE"
    return 1
}

write_version_state() {
    local project_root="$1"
    mkdir -p "$STATE_DIR"
    cat > "$VERSION_FILE" <<EOF
MONOLITH_VERSION="$(repo_version "$project_root")"
MONOLITH_COMMIT="$(repo_commit "$project_root")"
SELECTED_COMPOSITORS="${DESKTOP:-niri}"
EOF
}

# "Monolith Settings" and "AppImages" in the app launcher
# the `monolith` command (in ~/.local/bin) works when typed: that folder on PATH for bash, zsh
# and fish (Arch's shells don't add it). One marked line per file, only if it isn't there yet.
# (Compositor configs call Monolith by its full path, so they never depend on this.)
ensure_local_bin_path() {
    local line='[ -d "$HOME/.local/bin" ] && case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) export PATH="$HOME/.local/bin:$PATH" ;; esac  # added by Monolith'
    local f
    for f in "$HOME/.bashrc" "$HOME/.zshrc"; do
        # (bash always; zsh when it's there)
        [ "$f" = "$HOME/.zshrc" ] && ! command -v zsh >/dev/null 2>&1 && [ ! -f "$f" ] && continue
        [ -f "$f" ] && grep -q "added by Monolith" "$f" && continue
        printf '\n%s\n' "$line" >> "$f"
    done
    if command -v fish >/dev/null 2>&1; then
        f="${XDG_CONFIG_HOME:-$HOME/.config}/fish/conf.d/monolith.fish"
        mkdir -p "$(dirname "$f")"
        [ -f "$f" ] || { printf '# added by Monolith: the monolith command\nfish_add_path -g %s/.local/bin\n' "$HOME" > "$f" && made_note "$f"; }
    fi
}

install_desktop_entry() {
    local apps_dir="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
    mkdir -p "$apps_dir"
    # "AppImages" in the launcher: the window you drop AppImages on
    printf '%s\n' "[Desktop Entry]" "Type=Application" "Name=AppImages" "GenericName=AppImage installer" \
        "Comment=Drop an AppImage and it's set up like an installed app, with its own icon" \
        "Exec=\"$BIN_DIR/monolith\" appimages" "Icon=application-x-executable" "Categories=System;Utility;" \
        "Keywords=appimage;install;apps;" > "$apps_dir/monolith-appimages.desktop"
    printf '%s\n' "[Desktop Entry]" "Type=Application" "Name=Monolith Settings" \
        "Comment=Appearance, displays, keyboard and mouse, startup apps and more" \
        "Exec=\"$BIN_DIR/monolith\" settings" "Icon=preferences-system" "Categories=Settings;" \
        > "$apps_dir/monolith-settings.desktop"
    # "Clips": the last moments of the screen you saved
    printf '%s\n' "[Desktop Entry]" "Type=Application" "Name=Clips" "GenericName=Screen clips" \
        "Comment=Watch, cut and share the clips you saved of your screen" "Comment[es]=Mira, corta y comparte los clips de tu pantalla" \
        "Exec=\"$BIN_DIR/monolith\" clips" "Icon=video-x-generic" "Categories=AudioVideo;Utility;" \
        "Keywords=clip;replay;record;game;grabar;juego;" > "$apps_dir/monolith-clips.desktop"
    # "Phone screen": your Android phone in a window (scrcpy), or the page that says what's missing
    printf '%s\n' "[Desktop Entry]" "Type=Application" "Name=Phone screen" "Name[es]=Pantalla del teléfono" \
        "Comment=Your Android phone's screen in a window" "Exec=\"$BIN_DIR/monolith\" phone" "Icon=phone" \
        "Categories=Utility;" "Keywords=android;scrcpy;mirror;phone;móvil;teléfono;" > "$apps_dir/monolith-phone.desktop"
    # (Chisel was a part of the shell up to 8.2.7, with this menu entry; it's an app of its own
    # now, with its own entry when it's installed: modules/chisel.sh)
    rm -f "$apps_dir/monolith-clicker.desktop"
    # (its command without quotes: xdg-open on a desktop that isn't GNOME, KDE and the like (niri,
    # Hyprland, Bedrock, …) takes the first word as it stands, quotes and all, finds no such program
    # and hands the link to the web browser. Chromium-like browsers open links with it, so Direct
    # install on the website only opened a new, empty window. Quoted only for a path with something
    # in it that needs them)
    local bar="$BIN_DIR/monolith-bar"
    case "$bar" in *[!a-zA-Z0-9/._+-]*) bar="\"$bar\"" ;; esac
    printf '%s\n' "[Desktop Entry]" "Type=Application" "Name=Monolith Community" \
        "Exec=$bar install-theme %u" "NoDisplay=true" "Terminal=false" \
        "MimeType=x-scheme-handler/monolith;" > "$apps_dir/monolith-theme.desktop"
    command -v update-desktop-database >/dev/null && update-desktop-database "$apps_dir" >/dev/null 2>&1
    return 0
}
