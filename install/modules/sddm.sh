#!/usr/bin/env bash
# (FreeBSD keeps sddm's settings and themes under /usr/local)
if [ "$(uname -s)" = FreeBSD ]; then SDDM_ETC=/usr/local/etc; SDDM_SHARE=/usr/local/share/sddm; else SDDM_ETC=/etc; SDDM_SHARE=/usr/share/sddm; fi
# (other places for tests only: a scratch folder in place of /etc, /usr/share/sddm, the fonts and
# /var/lib/monolith/login)
SDDM_ETC="${MONOLITH_SDDM_ETC:-$SDDM_ETC}"; SDDM_SHARE="${MONOLITH_SDDM_SHARE:-$SDDM_SHARE}"
SDDM_FONTS="${MONOLITH_SDDM_FONTS:-/usr/share/fonts/TTF}"; SDDM_LOOK_DIR="${MONOLITH_SDDM_LOOK_DIR:-/var/lib/monolith/login}"
# SDDM login screen: theme + display manager setup.

resolve_sddm_backend() {
    local requested_wayland="${1:-false}"
    local wayland_cmd="" bin

    if bin="$(find_sddm_binary weston)"; then
        wayland_cmd="$bin --shell=kiosk"
    elif bin="$(find_sddm_binary kwin_wayland)"; then
        wayland_cmd="$bin --no-global-shortcuts --no-lockscreen --locale1"
    fi

    local has_xorg=false
    if sddm_has_xorg; then
        has_xorg=true
    fi

    if [ "$requested_wayland" = true ]; then
        if [ -n "$wayland_cmd" ]; then
            printf 'wayland\n%s\n' "$wayland_cmd"
            return 0
        elif [ "$has_xorg" = true ]; then
            echo -e "  \e[33m[ WARN ]\e[0m $(t "installer.deploy.sddm_no_wayland_compositor")" >&2
            echo "x11"
            return 0
        fi
    else
        if [ "$has_xorg" = true ]; then
            echo "x11"
            return 0
        elif [ -n "$wayland_cmd" ]; then
            echo -e "  \e[33m[ WARN ]\e[0m $(t "installer.deploy.sddm_no_xorg" "compositor=${wayland_cmd%% *}")" >&2
            printf 'wayland\n%s\n' "$wayland_cmd"
            return 0
        fi
    fi

    echo -e "  \e[31m[ ERROR ]\e[0m $(t "installer.deploy.sddm_no_backend")" >&2
    return 1
}

# The pointer for the login screen. Without a CursorTheme SDDM's greeter (and the X server or
# weston under it) had no cursor theme on some PCs, and showed no pointer at all. Picks the
# theme niri uses when it's installed system-wide (SDDM runs as its own user, so ~/.icons
# themes don't count), else a common one, else the first theme that has cursors.
sddm_cursor_theme() {
    local want="" size="" t dir
    local niri_input="$HOME/.config/niri/config/input.kdl"
    if [ -f "$niri_input" ]; then
        want=$(sed -n 's/^[[:space:]]*xcursor-theme[[:space:]]*"\([^"]*\)".*/\1/p' "$niri_input" | head -n 1)
        size=$(sed -n 's/^[[:space:]]*xcursor-size[[:space:]]*\([0-9][0-9]*\).*/\1/p' "$niri_input" | head -n 1)
    fi
    for t in "$want" breeze_cursors Breeze_Light Adwaita; do
        [ -n "$t" ] || continue
        for dir in /usr/share/icons /usr/local/share/icons; do
            if [ -d "$dir/$t/cursors" ]; then
                printf '%s\n%s\n' "$t" "${size:-24}"
                return 0
            fi
        done
    done
    for dir in /usr/share/icons/*/cursors; do
        [ -d "$dir" ] || continue
        t="${dir%/cursors}"; t="${t##*/}"
        [ "$t" = default ] && continue
        printf '%s\n%s\n' "$t" "${size:-24}"
        return 0
    done
    return 1
}

# an update (no Login screen step): Monolith's login theme, when it's the one installed, gets this
# version's files. Only the theme's own files that changed are copied; your look (theme.conf.user,
# a link to /var/lib/monolith/login), the fonts and SDDM's settings stay as they are. Without this
# a fix to the login screen (its 12-hour clock in 7.1.9) only came with a full `monolith install`
sddm_refresh_theme() {
    local src="$1/sddm/themes/monolith" dest="${MONOLITH_SDDM_THEME_DIR:-$SDDM_SHARE/themes/monolith}" f mode n=0
    [ -f "$dest/Main.qml" ] && [ -d "$src" ] || return 0
    for f in Main.qml metadata.desktop theme.conf Xsetup; do
        [ -f "$src/$f" ] || continue
        cmp -s "$src/$f" "$dest/$f" && continue
        mode=644; [ -x "$src/$f" ] && mode=755
        sudo install -m "$mode" "$src/$f" "$dest/$f" && n=$((n + 1))
    done
    [ "$n" -gt 0 ] && echo -e "  \e[36m[ INFO ]\e[0m Login screen theme updated ($n file(s)); it shows from your next login"
    return 0
}

# Monolith's login theme put in place: the theme's files, its fonts, and the folder your look is
# handed to (yours, SDDM reads it) with the theme's link to it. setup_sddm's theme part, and what
# `monolith login-theme` does (install/login-theme.sh). PROJECT_ROOT: a checkout, or the installed
# copy (its icon font is under shell/ there)
sddm_put_theme() {
    local project_root="$1" f
    local src="$project_root/sddm/themes/monolith" dest="$SDDM_SHARE/themes/monolith"
    [ -d "$src" ] || return 1
    sudo mkdir -p "$dest"
    sudo cp -r "$src/." "$dest/"
    sudo chmod -R 755 "$dest"
    if [ -d "$src/font" ]; then
        sudo mkdir -p "$SDDM_FONTS"
        sudo cp -r "$src/font/"*.ttf "$SDDM_FONTS/" 2>/dev/null || true
        fc-cache -f "$(dirname "$SDDM_FONTS")" >/dev/null 2>&1 || true
    fi
    # the shell's icon font, for the theme's own buttons (loaded by the theme, not installed)
    for f in "$project_root/monolith/shell/fonts/MonolithSymbols-Rounded.ttf" "$project_root/shell/fonts/MonolithSymbols-Rounded.ttf"; do
        [ -f "$f" ] && { sudo cp "$f" "$dest/font/" 2>/dev/null || true; break; }
    done
    # your look, kept up to date by the shell (makepal.rs, scripts/login_sync.py): a folder you
    # own that SDDM can read; the theme reads its settings through the link
    sudo install -d -m 755 -o "$(id -un)" -g "$(id -gn)" "$SDDM_LOOK_DIR"
    sudo chmod 755 "$(dirname "$SDDM_LOOK_DIR")" 2>/dev/null || true
    sudo ln -sfn "$SDDM_LOOK_DIR/theme.conf.user" "$dest/theme.conf.user"
}

# SDDM told to show Monolith's theme, and nothing else (`monolith login-theme`: the display
# server, its compositor and the rest stay as they are; a full install's setup_sddm writes those
# too). An 10-monolith.conf that's there already is kept as it is
sddm_theme_conf() {
    local conf="$SDDM_ETC/sddm.conf.d/10-monolith.conf" out cursor_theme cursor_size
    [ -e "$conf" ] && return 0
    sudo mkdir -p "$SDDM_ETC/sddm.conf.d"
    {
        printf '[Theme]\nCurrent=monolith\nThemeDir=%s\n' "$SDDM_SHARE/themes"
        if out=$(sddm_cursor_theme); then
            { read -r cursor_theme; read -r cursor_size; } <<< "$out"
            printf 'CursorTheme=%s\nCursorSize=%s\n' "$cursor_theme" "$cursor_size"
        fi
    } | sudo tee "$conf" > /dev/null
}

# the theme SDDM will show and the file that picks it: the last Current= under [Theme] it reads,
# sddm.conf.d's files in name order and then sddm.conf, which wins over them all.
# "FILE<tab>THEME", or nothing when no file picks one
sddm_theme_winner() {
    local f t last=""
    for f in "$SDDM_ETC"/sddm.conf.d/* "$SDDM_ETC/sddm.conf"; do
        [ -f "$f" ] || continue
        t=$(awk '/^[[:space:]]*\[/ { s = ($0 ~ /^[[:space:]]*\[Theme\]/) }
                 s && /^[[:space:]]*Current[[:space:]]*=/ { sub(/^[^=]*=[[:space:]]*/, ""); sub(/[[:space:]]+$/, ""); v = $0; got = 1 }
                 END { if (got) print v }' "$f")
        [ -n "$t" ] && last="$f	$t"
    done
    printf '%s\n' "$last"
}

# Current= under [Theme] set to monolith in FILE (another file that SDDM reads after Monolith's),
# a copy of it kept first beside sddm.conf.d, not in it (SDDM reads every file in there)
sddm_theme_take_over() {
    local f="$1" keep="$SDDM_ETC/$(basename "$1").before-monolith"
    [ -e "$keep" ] || sudo cp -a "$f" "$keep" || return 1
    sudo sed -i '/^[[:space:]]*\[Theme\]/,/^[[:space:]]*\[/ s/^\([[:space:]]*Current[[:space:]]*=\).*/\1monolith/' "$f" && printf '%s\n' "$keep"
}

setup_sddm() {
    local project_root="$1"
    local install_state="${2:-$INSTALL_STATE}"
    local is_reinstall="${3:-$IS_REINSTALL}"

    if [ "$OPT_SDDM" != true ]; then
        return 0
    fi

    local sddm_display_server=""
    local sddm_compositor_cmd=""
    local backend_output=""
    if ! backend_output=$(resolve_sddm_backend "$SDDM_WAYLAND"); then
        echo -e "  \e[33m[ WARN ]\e[0m $(t "installer.deploy.sddm_skipped")" >&2
        return 0
    fi

    {
        read -r sddm_display_server
        read -r sddm_compositor_cmd || true
    } <<< "$backend_output"

    local is_update=false
    if [[ "$install_state" == "current" && "$is_reinstall" != "true" ]]; then
        is_update=true
    fi

    local init_sys="generic"
    if declare -f detect_init_system >/dev/null; then
        init_sys=$(detect_init_system)
    fi

    echo -e "\n\e[36m[ INFO ]\e[0m $(t "installer.deploy.configuring_sddm")"

    if [ "$is_update" != true ] && [ "$REPLACE_DM" = true ]; then
        local dms=("gdm" "gdm3" "lightdm" "lxdm" "lxdm-gtk3" "ly" "greetd" "emptty")
        for dm in "${dms[@]}"; do
            if declare -f pm_disable_display_manager >/dev/null; then
                pm_disable_display_manager "$dm" "$init_sys"
            elif declare -f disable_system_service >/dev/null; then
                disable_system_service "$dm" "$init_sys"
            fi
            if pm_is_installed "$dm"; then
                echo "  $(t "installer.deploy.disabling_dm" "dm=$dm")"
                pm_remove_pkg "$dm"
            fi
        done
    fi

    sudo rm -rf $SDDM_SHARE/themes/monolith
    sudo rm -f $SDDM_ETC/sddm.conf.d/10-monolith.conf

    if [ "$is_update" != true ] && [ -f $SDDM_ETC/sddm.conf ]; then
        sudo cp -a $SDDM_ETC/sddm.conf "$SDDM_ETC/sddm.conf.backup.$(date +%Y%m%d_%H%M%S)" 2>/dev/null || true
        sudo rm -f $SDDM_ETC/sddm.conf
    fi

    local sddm_theme_dest="$SDDM_SHARE/themes/monolith"
    sddm_put_theme "$project_root" || true

    sudo mkdir -p $SDDM_ETC/sddm.conf.d

    if [ "$sddm_display_server" = "wayland" ]; then
        cat <<EOF | sudo tee $SDDM_ETC/sddm.conf.d/10-monolith.conf > /dev/null
[Theme]
Current=monolith
ThemeDir=$SDDM_SHARE/themes

[General]
DisplayServer=wayland
GreeterEnvironment=QT_WAYLAND_DISABLE_WINDOWDECORATION=1
InputMethod=

[Wayland]
CompositorCommand=$sddm_compositor_cmd
EOF
    else
        cat <<EOF | sudo tee $SDDM_ETC/sddm.conf.d/10-monolith.conf > /dev/null
[Theme]
Current=monolith
ThemeDir=$SDDM_SHARE/themes

[General]
DisplayServer=x11
InputMethod=

[X11]
# the login screen on one monitor only (the biggest; none changed in a VM): see the theme's Xsetup
DisplayCommand=$sddm_theme_dest/Xsetup
EOF
    fi

    local cursor_out cursor_theme cursor_size
    if cursor_out=$(sddm_cursor_theme); then
        { read -r cursor_theme; read -r cursor_size; } <<< "$cursor_out"
        sudo sed -i "/^\[Theme\]/a CursorTheme=$cursor_theme\nCursorSize=$cursor_size" $SDDM_ETC/sddm.conf.d/10-monolith.conf
    fi

    if declare -f pm_enable_display_manager >/dev/null; then
        pm_enable_display_manager "sddm" "$init_sys"
    elif declare -f enable_system_service >/dev/null; then
        # (at the next boot: "Restart now" at the end; started now it took the screen mid-install)
        enable_system_service "sddm" "$init_sys" later
    else
        case "$init_sys" in
            systemd)
                sudo systemctl enable --now sddm.service 2>/dev/null || sudo systemctl enable -f sddm.service 2>/dev/null || sudo systemctl enable sddm 2>/dev/null || true
                ;;
            openrc)
                sudo rc-update add sddm default 2>/dev/null || true
                sudo rc-service sddm start 2>/dev/null || true
                ;;
            dinit)
                sudo dinitctl enable sddm 2>/dev/null || sudo dinitctl start sddm 2>/dev/null || true
                ;;
            runit)
                if [ -d "/etc/sv/sddm" ]; then
                    sudo ln -sf "/etc/sv/sddm" /var/service/ 2>/dev/null || true
                fi
                ;;
            s6)
                sudo s6-rc-bundle-update -b add default sddm 2>/dev/null || true
                ;;
            *)
                sudo systemctl enable sddm.service -f 2>/dev/null || true
                ;;
        esac
    fi

    echo -e "  \e[32m$(t "installer.deploy.sddm_success")\e[0m"
}

# the login screen's background, picked in the installer, into Monolith's settings (login.background,
# login.animated): the shell hands it to the login screen with the rest of your look
# (core/LoginSync.qml, scripts/login_sync.py). After the settings are made, which a reinstall starts afresh
sddm_save_look() {
    local f="$HOME/.config/monolith/next.json"
    mkdir -p "$(dirname "$f")"
    python3 - "$f" "${SDDM_LOOK:-wallpaper}" "${SDDM_ANIM:-true}" <<'PY' || true
import json, os, sys
path, look, anim = sys.argv[1:4]
try:
    data = json.load(open(path))
except Exception:
    data = {}
login = data.get("login") if isinstance(data.get("login"), dict) else {}
login["background"] = look if look in ("wallpaper", "mono", "colours", "black") else "wallpaper"
login["animated"] = anim != "false"
data["login"] = login
tmp = path + ".tmp"
with open(tmp, "w") as f:
    json.dump(data, f, indent=2)
    f.write("\n")
os.replace(tmp, path)
PY
}
