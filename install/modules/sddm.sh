#!/usr/bin/env bash
# (FreeBSD keeps sddm's settings and themes under /usr/local)
if [ "$(uname -s)" = FreeBSD ]; then SDDM_ETC=/usr/local/etc; SDDM_SHARE=/usr/local/share/sddm; else SDDM_ETC=/etc; SDDM_SHARE=/usr/share/sddm; fi
# (other places for tests only: a scratch folder in place of /etc, /usr/share/sddm, the fonts and
# /var/lib/monolith/login)
SDDM_ETC="${MONOLITH_SDDM_ETC:-$SDDM_ETC}"; SDDM_SHARE="${MONOLITH_SDDM_SHARE:-$SDDM_SHARE}"
SDDM_FONTS="${MONOLITH_SDDM_FONTS:-/usr/share/fonts/TTF}"; SDDM_LOOK_DIR="${MONOLITH_SDDM_LOOK_DIR:-/var/lib/monolith/login}"
# SDDM login screen: theme + display manager setup.

# what SDDM starts its login screen on when that's Wayland: the theme's Wsetup (through sh, so it
# needn't be a program to SELinux and the like)
SDDM_WAYLAND_CMD="/bin/sh $SDDM_SHARE/themes/monolith/Wsetup"

resolve_sddm_backend() {
    local requested_wayland="${1:-false}"
    local wayland_cmd="" bin

    # (never one of them by name: the theme's own starter picks what works here, each time)
    if bin="$(find_sddm_binary weston)" || bin="$(find_sddm_binary kwin_wayland)"; then
        wayland_cmd="$SDDM_WAYLAND_CMD"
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
            echo -e "  \e[33m[ WARN ]\e[0m $(t "installer.deploy.sddm_no_xorg" "compositor=$bin")" >&2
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
    local hypr_cursor="${XDG_CONFIG_HOME:-$HOME/.config}/hypr/monolith/cursor.lua"
    # your own pointer: the one this desktop has now (the shell sets it there), else the one niri's
    # config names, else Hyprland's
    want="${XCURSOR_THEME:-}"; size="${XCURSOR_SIZE:-}"
    if [ -z "$want" ] && [ -f "$niri_input" ]; then
        want=$(sed -n 's/^[[:space:]]*xcursor-theme[[:space:]]*"\([^"]*\)".*/\1/p' "$niri_input" | head -n 1)
        size=$(sed -n 's/^[[:space:]]*xcursor-size[[:space:]]*\([0-9][0-9]*\).*/\1/p' "$niri_input" | head -n 1)
    fi
    if [ -z "$want" ] && [ -f "$hypr_cursor" ]; then
        want=$(sed -n 's/^hl\.env("XCURSOR_THEME", "\([^"]*\)").*/\1/p' "$hypr_cursor" | head -n 1)
        size=$(sed -n 's/^hl\.env("XCURSOR_SIZE", "\([0-9][0-9]*\)").*/\1/p' "$hypr_cursor" | head -n 1)
    fi
    # (a name and a number, nothing else: they go into a settings file)
    case "$want" in *[!A-Za-z0-9._\ -]*) want="" ;; esac
    case "$size" in *[!0-9]*) size="" ;; esac
    [ -n "$size" ] && { [ "$size" -ge 8 ] && [ "$size" -le 256 ]; } 2>/dev/null || size=""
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

# --- the login managers (display managers) ---------------------------------------------------------
# the ones looked for, by their service's name (discovery and setup go by this one list)
LOGIN_MANAGERS=(gdm gdm3 lightdm sddm lxdm lxdm-gtk3 ly greetd emptty plasmalogin cosmic-greeter lemurs xdm slim)

# has this system a service for login manager $1? ($2: detect_init_system's word)
dm_service_here() {
    local n="$1" d sv on
    case "$2" in
        systemd)
            for d in /etc /run /usr/local/lib /usr/lib /lib; do [ -e "$d/systemd/system/$n.service" ] && return 0; done
            return 1 ;;
        # (Gentoo: one "display-manager" service for all of them, told which in its conf.d file)
        openrc) [ -e "/etc/init.d/$n" ] || { [ -e /etc/init.d/display-manager ] && [ -f "/usr/bin/$n" ]; } ;;
        dinit) [ -e "/etc/dinit.d/$n" ] || [ -e "/usr/lib/dinit.d/$n" ] ;;
        runit) read -r sv on <<< "$(runit_dirs)"; [ -d "$sv/$n" ] ;;
        s6) [ -d "/etc/s6/sv/$n" ] || [ -d "/etc/s6/sv/$n-srv" ] ;;
        fbsdrc) [ -e "/etc/rc.d/$n" ] || [ -e "/usr/local/etc/rc.d/$n" ] ;;
        *) return 1 ;;
    esac
}
# Gentoo: the login manager its shared service runs
dm_shared_name() { sed -n 's/^DISPLAYMANAGER="\{0,1\}\([^"]*\)"\{0,1\}[[:space:]]*$/\1/p' /etc/conf.d/display-manager 2>/dev/null | tail -n 1; }

# is login manager $1 set to start at boot?
dm_at_boot() {
    local n="$1" sv on
    case "$2" in
        systemd) case "$(systemctl is-enabled "$n.service" 2>/dev/null)" in enabled | enabled-runtime) return 0 ;; esac; return 1 ;;
        openrc)
            if [ ! -e "/etc/init.d/$n" ] && [ -e /etc/init.d/display-manager ]; then
                [ "$(dm_shared_name)" = "$n" ] || return 1
                n=display-manager
            fi
            rc-update show default 2>/dev/null | awk -v n="$n" '$1 == n { f = 1 } END { exit !f }' ;;
        dinit) [ -e "/etc/dinit.d/boot.d/$n" ] || [ -L "/etc/dinit.d/boot.d/$n" ] ;;
        runit) read -r sv on <<< "$(runit_dirs)"; [ -e "$on/$n" ] && [ ! -e "$sv/$n/down" ] ;;
        s6) s6-rc-db contents default 2>/dev/null | grep -qxE "$n(-srv)?" ;;
        fbsdrc)
            [[ "$n" == *[!a-zA-Z0-9_]* ]] && return 1
            case "$(sysrc -n "${n}_enable" 2>/dev/null)" in [Yy][Ee][Ss] | [Tt][Rr][Uu][Ee] | [Oo][Nn] | 1) return 0 ;; esac
            return 1 ;;
        *) return 1 ;;
    esac
}
dm_running() { if [ "$2" = systemd ]; then systemctl is-active -q "$1.service" 2>/dev/null; else pgrep -x "$1" >/dev/null 2>&1; fi; }

# openSUSE: one service for all of them (display-manager-legacy), which starts the one its
# "alternatives" link picks. That one's name here while it's the one set to start, else ""
DM_LEGACY=""
# the service to switch for login manager $1
dm_unit() { if [ -n "$DM_LEGACY" ] && [ "$1" = "$DM_LEGACY" ]; then echo display-manager-legacy; else echo "$1"; fi; }

# Debian keeps the login manager's program in a file as well (and in debconf, what dpkg-reconfigure
# shows). Every update of one of them points display-manager.service at what the file says: SDDM
# switched on without it was switched back by the next update. NAME PROGRAM; 1: couldn't be written
DM_DEFAULT_FILE="${MONOLITH_DM_DEFAULT_FILE:-/etc/X11/default-display-manager}"
DM_UNIT_DIR="${MONOLITH_DM_UNIT_DIR:-/etc/systemd/system}"
dm_debian_default() { head -n 1 "$DM_DEFAULT_FILE" 2>/dev/null; }
dm_debian_set() {
    local name="$1" prog="$2"
    sudo mkdir -p "$(dirname "$DM_DEFAULT_FILE")" && printf '%s\n' "$prog" | sddm_put_file "$DM_DEFAULT_FILE" || return 1
    printf '%s shared/default-x-display-manager select %s\n' "$name" "$name" | sudo debconf-set-selections >/dev/null 2>&1 || true
    # (as their packages do it: GDM's service there can't be enabled, it's only ever linked)
    if [ -e "/usr/lib/systemd/system/$name.service" ]; then
        sudo ln -sfn "/usr/lib/systemd/system/$name.service" "$DM_UNIT_DIR/display-manager.service" || return 1
        sudo systemctl daemon-reload >/dev/null 2>&1 || true
    fi
    return 0
}

# the login screen this PC starts now, in CURRENT_DM ("" when none), and in OTHER_DMS every one that
# isn't SDDM and starts at boot (with two of them set to start, both are named)
CURRENT_DM=""; OTHER_DMS=""
current_login_manager() {
    local init n f boot=" " run=""
    init=$(detect_init_system)
    DM_LEGACY=""
    if [ "$init" = systemd ]; then
        # (what "display-manager" stands for is what starts, whatever it's called)
        n="$(readlink /etc/systemd/system/display-manager.service 2>/dev/null)"; n="${n##*/}"; n="${n%.service}"
        if [ "$n" = display-manager-legacy ]; then
            n="$(readlink -f /usr/lib/X11/displaymanagers/default-displaymanager 2>/dev/null)"; n="${n##*/}"
            # (console: none of them)
            [ "$n" = console ] && n=""
            DM_LEGACY="$n"
        fi
        [ -n "$n" ] && boot+="$n "
        # (Ly's newer versions: a service per console)
        for f in /etc/systemd/system/*.wants/ly@*.service; do
            [ -e "$f" ] || [ -L "$f" ] || continue
            n="${f##*/}"; n="${n%.service}"
            [[ "$boot" == *" $n "* ]] || boot+="$n "
        done
    elif [ "$init" = openrc ] && [ -e /etc/init.d/display-manager ]; then
        n="$(dm_shared_name)"
        [ -n "$n" ] && dm_at_boot "$n" openrc && boot+="$n "
    fi
    for n in "${LOGIN_MANAGERS[@]}"; do
        dm_service_here "$n" "$init" || continue
        [[ "$boot" == *" $n "* ]] || { dm_at_boot "$n" "$init" && boot+="$n "; }
        [ -z "$run" ] && dm_running "$n" "$init" && run="$n"
    done
    OTHER_DMS=""
    for n in $boot; do [ "$n" = sddm ] || OTHER_DMS+="${OTHER_DMS:+ }$n"; done
    # (one that runs with none set to start: its own way of starting isn't one known here)
    [ "$boot" = " " ] && [ -n "$run" ] && [ "$run" != sddm ] && OTHER_DMS="$run"
    CURRENT_DM="${OTHER_DMS%% *}"
    if [ -z "$CURRENT_DM" ] && { [[ "$boot" == *" sddm "* ]] || [ "$run" = sddm ]; }; then CURRENT_DM=sddm; fi
    return 0
}
# their names, to show
other_dms_named() { echo "${OTHER_DMS// /, }"; }

# the login manager that's here turned off for SDDM? What you picked (REPLACE_DM true or false).
# Not picked: yes on a new install, where the login screen is part of what's set up; no on a PC that
# has Monolith and still starts the other one
replace_dm() {
    case "${REPLACE_DM:-}" in true) return 0 ;; false) return 1 ;; esac
    [ "${INSTALL_STATE:-fresh}" != current ]
}

# --- what the menus may offer ---
# (OpenBSD has no SDDM: the desktop starts from the first console)
sddm_offered() { [ "${PM_NAME:-}" != pkg ]; }
# (FreeBSD: its packages bring X only, so Wayland is a choice only with weston or kwin there already)
sddm_wayland_offered() {
    [ "${PM_NAME:-}" != fbsd ] || find_sddm_binary weston >/dev/null || find_sddm_binary kwin_wayland >/dev/null
}
# the display server the login screen will really run on with these choices: Wayland or X11
sddm_way_planned() {
    local p
    if [ "$SDDM_WAYLAND" = true ]; then
        if find_sddm_binary weston >/dev/null || find_sddm_binary kwin_wayland >/dev/null; then echo Wayland; return; fi
        for p in $(sddm_packages); do
            case "$p" in weston | sddm-wayland-generic) [ "$(pick_of "$p")" = x ] || { echo Wayland; return; } ;; esac
        done
    fi
    echo X11
}

# --- files under /etc -----------------------------------------------------------------------------
# what was changed, for `monolith remove` (root's own file): lines of
#   conf<tab>FILE<tab>ITS COPY<tab>the copy's checksum     FILE was moved aside
#   theme<tab>FILE<tab>THEME                               FILE picked THEME before Monolith's
#   dm<tab>NAME<tab>PROGRAM                                Debian: the login manager before SDDM
SDDM_RECORD="$(dirname "$SDDM_LOOK_DIR")/sddm-changes"
sddm_note_change() {
    local IFS=$'\t'
    sudo mkdir -p "$(dirname "$SDDM_RECORD")" && printf '%s\n' "$*" | sudo tee -a "$SDDM_RECORD" >/dev/null
}
sddm_sum() { sudo cat "$1" 2>/dev/null | cksum | tr ' ' ':'; }

# standard input into FILE: written beside it, compared, then renamed over it (its owner and mode kept)
sddm_put_file() {
    local f tmp text
    text="$(cat; printf x)"; text="${text%x}"
    f="$(readlink -f "$1")"; [ -n "$f" ] || return 1
    # (a name with a dot first: SDDM doesn't read those)
    tmp="$(dirname "$f")/.$(basename "$f").monolith-new"
    sudo rm -f "$tmp"
    if if [ -e "$f" ]; then sudo cp -p "$f" "$tmp"; else sudo touch "$tmp" && sudo chmod 644 "$tmp"; fi \
        && printf '%s' "$text" | sudo tee "$tmp" >/dev/null \
        && printf '%s' "$text" | sudo cmp -s - "$tmp" \
        && sudo mv -f "$tmp" "$f"; then return 0; fi
    sudo rm -f "$tmp"
    return 1
}

# a copy of FILE at NAME (or NAME-2, … when that's taken by another), compared; prints where it is
sddm_keep_copy() {
    local f="$1" to="$2" n=2
    while sudo test -e "$to"; do
        sudo cmp -s "$f" "$to" && { echo "$to"; return 0; }
        to="$2-$n"; n=$((n + 1))
    done
    sudo cp -pL "$f" "$to" && sudo cmp -s "$f" "$to" && { echo "$to"; return 0; }
    sudo rm -f "$to"
    return 1
}

# Current= under [Theme] in one file; nothing (and 1) when the file doesn't say
sddm_current_in() {
    awk '/^[[:space:]]*\[/ { s = ($0 ~ /^[[:space:]]*\[Theme\]/) }
         s && /^[[:space:]]*Current[[:space:]]*=/ { sub(/^[^=]*=[[:space:]]*/, ""); sub(/[[:space:]]+$/, ""); v = $0; got = 1 }
         END { if (got) print v; exit !got }' "$1" 2>/dev/null
}
# … set to THEME, the rest of the file as it was ("": the line taken out)
sddm_set_current() {
    local text
    text="$(awk -v v="$2" '
        /^[[:space:]]*\[/ { if (s && !done && v != "") { print "Current=" v; done = 1 }
                            s = ($0 ~ /^[[:space:]]*\[Theme\]/); print; next }
        s && /^[[:space:]]*Current[[:space:]]*=/ { if (v != "" && !done) { print "Current=" v; done = 1 }; next }
        { print }
        END { if (!done && v != "") { if (!s) print "[Theme]"; print "Current=" v } }' "$1")" || return 1
    printf '%s\n' "$text" | sddm_put_file "$1"
}

# the theme SDDM will show and the file that picks it: the last Current= under [Theme] it reads,
# sddm.conf.d's files in name order and then sddm.conf, which wins over them all.
# "FILE<tab>THEME" (THEME empty: SDDM's own), or nothing when no file picks one
sddm_theme_winner() {
    local f t last=""
    for f in "$SDDM_ETC"/sddm.conf.d/* "$SDDM_ETC/sddm.conf"; do
        [ -f "$f" ] || continue
        t="$(sddm_current_in "$f")" && last="$f	$t"
    done
    [ -z "$last" ] || printf '%s\n' "$last"
}
sddm_theme_active() { local w; w="$(sddm_theme_winner)"; [ -n "$w" ] && [ "${w#*	}" = monolith ]; }

# --- the theme's files ----------------------------------------------------------------------------
# folder NEW put in DEST's place by renaming; it didn't work: DEST is as it was
sddm_swap_theme() {
    local new="$1" dest="$2" old
    old="$(dirname "$2")/.$(basename "$2").old"
    sudo rm -rf "$old"
    if [ -e "$dest" ] || [ -L "$dest" ]; then sudo mv "$dest" "$old" || return 1; fi
    if ! sudo mv "$new" "$dest"; then
        [ -e "$old" ] && sudo mv "$old" "$dest"
        return 1
    fi
    sudo rm -rf "$old"
    return 0
}

# an update (no Login screen step): Monolith's login theme, when it's the one installed, gets this
# version's files, all of them or none. Your look (theme.conf.user, a link to
# /var/lib/monolith/login), the fonts and SDDM's settings stay as they are. Without this a fix to the
# login screen (its 12-hour clock in 7.1.9) only came with a full `monolith install`. A theme SDDM is
# set to show with files missing (an install that broke off) is put in place whole
sddm_refresh_theme() {
    local src="$1/sddm/themes/monolith" dest="${MONOLITH_SDDM_THEME_DIR:-$SDDM_SHARE/themes/monolith}" new f mode n=0 ok=true files
    [ -f "$src/Main.qml" ] || return 0
    if [ ! -f "$dest/Main.qml" ]; then
        [ -e "$SDDM_ETC/sddm.conf.d/10-monolith.conf" ] || sddm_theme_active || return 0
        if sddm_put_theme "$1"; then echo -e "  \e[36m[ INFO ]\e[0m Login screen theme repaired; it shows from your next login"; return 0; fi
        install_warn "$(T "The login screen's theme has files missing and couldn't be repaired. Try: {}" "monolith login-theme")"
        return 1
    fi
    # (its designs too: a new one, or a change to one)
    # (and the pictures a design brings: Monolith's desert and slab, the shaders of Slab and Dunes)
    files="Main.qml metadata.desktop theme.conf pointer.conf Xsetup Wsetup grain.png $(cd "$src" && echo designs/*.qml designs/*.png designs/*.qsb)"
    for f in $files; do
        [ -f "$src/$f" ] || continue
        cmp -s "$src/$f" "$dest/$f" && { [[ "$f" != [XW]setup ]] || [ -x "$dest/$f" ]; } || n=$((n + 1))
    done
    sddm_need_qtcore || true
    [ "$n" -gt 0 ] || return 0
    new="$(dirname "$dest")/.monolith.new"
    sudo rm -rf "$new"
    sudo cp -a "$dest" "$new" || ok=false
    { [ "$ok" = true ] && sudo mkdir -p "$new/designs" && sudo chmod 755 "$new/designs"; } || ok=false
    for f in $files; do
        [ "$ok" = true ] && [ -f "$src/$f" ] || continue
        mode=644; [[ "$f" = [XW]setup ]] && mode=755
        sudo install -m "$mode" "$src/$f" "$new/$f" && cmp -s "$src/$f" "$new/$f" || ok=false
    done
    if [ "$ok" = true ] && sddm_swap_theme "$new" "$dest"; then
        echo -e "  \e[36m[ INFO ]\e[0m Login screen theme updated ($n file(s)); it shows from your next login"
        return 0
    fi
    sudo rm -rf "$new"
    install_warn "$(T "The login screen's theme couldn't be updated: the one you have stays. Try: {}" "monolith login-theme")"
    return 1
}

# Monolith's login theme put in place: the theme's files, its fonts, and the folder your look is
# handed to (yours, SDDM reads it) with the theme's link to it. setup_sddm's theme part, and what
# `monolith login-theme` does (install/login-theme.sh). PROJECT_ROOT: a checkout, or the installed
# copy (its icon font is under shell/ there). Made beside the theme that's there and compared before
# it takes its place; 1: it didn't work, and what was there is as it was
sddm_put_theme() {
    local project_root="$1" f
    local src="$project_root/sddm/themes/monolith" dest="$SDDM_SHARE/themes/monolith" new="$SDDM_SHARE/themes/.monolith.new"
    [ -f "$src/Main.qml" ] || return 1
    sudo rm -rf "$new"
    if ! { sudo mkdir -p "$new" && sudo cp -r "$src/." "$new/" && sudo chmod -R 755 "$new"; }; then sudo rm -rf "$new"; return 1; fi
    # the shell's icon font, for the theme's own buttons (loaded by the theme, not installed)
    for f in "$project_root/monolith/shell/fonts/MonolithSymbols-Rounded.ttf" "$project_root/shell/fonts/MonolithSymbols-Rounded.ttf"; do
        [ -f "$f" ] && { sudo mkdir -p "$new/font" && sudo cp "$f" "$new/font/" && sudo chmod 755 "$new/font/${f##*/}" 2>/dev/null || true; break; }
    done
    # your look, kept up to date by the shell (makepal.rs, scripts/login_sync.py): a folder you
    # own that SDDM can read; the theme reads its settings through the link (without it: its own look)
    sudo install -d -m 755 -o "$(id -un)" -g "$(id -gn)" "$SDDM_LOOK_DIR" \
        || echo -e "  \e[33m[ WARN ]\e[0m $SDDM_LOOK_DIR couldn't be made: the login screen keeps its own look" >&2
    sudo chmod 755 "$(dirname "$SDDM_LOOK_DIR")" 2>/dev/null || true
    sudo ln -sfn "$SDDM_LOOK_DIR/theme.conf.user" "$new/theme.conf.user"
    while IFS= read -r f; do
        cmp -s "$src/$f" "$new/$f" || { sudo rm -rf "$new"; return 1; }
    done < <(cd "$src" && find . -type f)
    sddm_swap_theme "$new" "$dest" || { sudo rm -rf "$new"; return 1; }
    if [ -d "$src/font" ]; then
        sudo mkdir -p "$SDDM_FONTS"
        sudo cp -r "$src/font/"*.ttf "$SDDM_FONTS/" 2>/dev/null || true
        fc-cache -f "$(dirname "$SDDM_FONTS")" >/dev/null 2>&1 || true
    fi
    return 0
}

# Debian splits Qt up: the part the login screen keeps your password's length with ("Press Enter for
# me") is a package of its own, which a login screen from before 8.1.3 came without
sddm_need_qtcore() {
    command -v dpkg-query >/dev/null 2>&1 && command -v apt-get >/dev/null 2>&1 || return 0
    [ "$(dpkg-query -W -f '${db:Status-Status}' qml6-module-qtcore 2>/dev/null)" = installed ] && return 0
    sudo env DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends qml6-module-qtcore >/dev/null 2>&1
}

# --- no password at the login screen --------------------------------------------------------------
# One line in SDDM's own sign-in rules (PAM) for each account that logs in without a password, at the
# login screen only: the lock screen, sudo, consoles and ssh have rules of their own and still ask.
# The password itself stays as it is.
SDDM_PAM="${MONOLITH_SDDM_PAM:-$SDDM_ETC/pam.d/sddm}"
SDDM_PAM_SAYS="# Monolith: in without a password at the login screen (off again: monolith login-password on)"
sddm_nopass_line() { printf 'auth        sufficient  pam_succeed_if.so quiet user = %s\n' "$1"; }
sddm_nopass_on() { grep -qxF "$(sddm_nopass_line "$1")" "$SDDM_PAM" 2>/dev/null; }
# the rules in use: yours in /etc, else the ones the package keeps elsewhere (openSUSE, Alpine)
sddm_pam_from() {
    local f
    for f in "$SDDM_PAM" ${MONOLITH_SDDM_PAM_VENDOR:-/usr/lib/pam.d/sddm /usr/etc/pam.d/sddm /usr/share/pam.d/sddm}; do
        [ -f "$f" ] && { echo "$f"; return 0; }
    done
    return 1
}
# (Linux's PAM has the check this goes by; FreeBSD's doesn't)
sddm_nopass_can() {
    local f
    [ -n "${MONOLITH_SDDM_PAM:-}" ] && return 0
    for f in /lib/security /lib64/security /usr/lib/security /usr/lib64/security /lib/*/security /usr/lib/*/security; do
        [ -e "$f/pam_succeed_if.so" ] && return 0
    done
    return 1
}
# account $1 in without a password: the line goes before the first rule that asks for one, after the
# ones that keep people out (logins closed for everybody, never root)
sddm_nopass_add() {
    local from text
    sddm_nopass_on "$1" && return 0
    from="$(sddm_pam_from)" || return 1
    text="$(awk -v says="$SDDM_PAM_SAYS" -v line="$(sddm_nopass_line "$1")" '
        !done && (/^-?auth[ \t]/ || /^@include[ \t]+common-auth/) && !/pam_nologin\.so/ && !/user != root/ { print says; print line; done = 1 }
        $0 == says { next }
        { print }
        END { exit !done }' "$from")" || return 1
    printf '%s\n' "$text" | sddm_put_file "$SDDM_PAM" && sddm_nopass_on "$1"
}
# … asked for again. A file that only held our lines over the package's own goes away with them
sddm_nopass_del() {
    local text f
    sddm_nopass_on "$1" || return 0
    text="$(awk -v says="$SDDM_PAM_SAYS" -v line="$(sddm_nopass_line "$1")" '
        $0 == line { next }
        $0 == says { held = 1; next }
        { if (held) { if ($0 ~ /pam_succeed_if\.so quiet user = /) print says; held = 0 } print }' "$SDDM_PAM")" || return 1
    for f in ${MONOLITH_SDDM_PAM_VENDOR:-/usr/lib/pam.d/sddm /usr/etc/pam.d/sddm /usr/share/pam.d/sddm}; do
        [ -f "$f" ] && [ "$(cat "$f")" = "$text" ] && { sudo rm -f "$SDDM_PAM"; ! sddm_nopass_on "$1"; return; }
    done
    printf '%s\n' "$text" | sddm_put_file "$SDDM_PAM" && ! sddm_nopass_on "$1"
}
# the login screen told (it can't read those rules itself): login_sync.py's line, brought up to date
sddm_nopass_tell() {
    local f="$SDDM_LOOK_DIR/theme.conf.user" text names
    [ -f "$f" ] && [ -w "$f" ] || return 0
    names="$(sed -n 's/^auth  *sufficient  pam_succeed_if\.so quiet user = //p' "$SDDM_PAM" 2>/dev/null | tr '\n' ' ')"; names="${names% }"
    text="$(grep -v '^nopass=' "$f")"
    { printf '%s\n' "$text"; [ -z "$names" ] || printf 'nopass=%s\n' "$names"; } > "$f"
}

# --- SDDM's settings ------------------------------------------------------------------------------
# what 10-monolith.conf says: the theme, and with a display server given (wayland or x11, and
# wayland's compositor) what SDDM runs on
sddm_conf_text() {
    local server="${1:-}" compositor="${2:-}" out cursor_theme cursor_size
    printf '[Theme]\nCurrent=monolith\nThemeDir=%s\n' "$SDDM_SHARE/themes"
    if out=$(sddm_cursor_theme); then
        { read -r cursor_theme; read -r cursor_size; } <<< "$out"
        printf 'CursorTheme=%s\nCursorSize=%s\n' "$cursor_theme" "$cursor_size"
    fi
    if [ "$server" = wayland ] || [ "$server" = x11 ]; then
        printf '\n[General]\nDisplayServer=%s\nGreeterEnvironment=QT_WAYLAND_DISABLE_WINDOWDECORATION=1%s\nInputMethod=\n' "$server" "${cursor_theme:+,XCURSOR_PATH=$(sddm_pointer_path)}"
        # (with X11 too: an SDDM that was on Wayland makes one more login screen on it, at the next
        # log out, and its own command for that is a weston that may not start: a black screen)
        printf '\n[Wayland]\nCompositorCommand=%s\n' "${compositor:-$SDDM_WAYLAND_CMD}"
    fi
    if [ "$server" = x11 ]; then
        printf '\n[X11]\n# %s\n' "the login screen on one monitor only (the biggest; none changed in a VM): see the theme's Xsetup"
        printf 'DisplayCommand=%s\n' "$SDDM_SHARE/themes/monolith/Xsetup"
    fi
}

# SDDM told to show Monolith's theme, and nothing else (`monolith login-theme`: the display
# server, its compositor and the rest stay as they are; a full install's setup_sddm writes those
# too). A 10-monolith.conf that's there already is kept, and gets the theme's line when it has none
sddm_theme_conf() {
    local conf="$SDDM_ETC/sddm.conf.d/10-monolith.conf"
    [ "$(sddm_current_in "$conf")" = monolith ] && return 0
    sudo mkdir -p "$SDDM_ETC/sddm.conf.d" || return 1
    if [ -s "$conf" ]; then sddm_set_current "$conf" monolith; else sddm_conf_text | sddm_put_file "$conf"; fi
}

# an [ INFO ] line with its {} filled in (said in English; `monolith login-theme` has no T of its own)
sddm_info() {
    local out="$1"; shift
    while [ $# -gt 0 ]; do out="${out/\{\}/"$1"}"; shift; done
    echo -e "  \e[36m[ INFO ]\e[0m $out"
}

# an update: a login screen Monolith put on Wayland before 8.2.0, with one program named for it. One
# that didn't start (Gentoo's weston has no kiosk part) left a black screen with a blinking _ after a
# log out, whatever the desktop. It gets the theme's own starter; Gentoo, where an X server always
# comes with it, goes to X11. Settings that aren't those very lines are yours, and stay
sddm_mend_conf() {
    local conf="$SDDM_ETC/sddm.conf.d/10-monolith.conf" server=wayland text
    [ -f "$conf" ] && [ -f "${MONOLITH_SDDM_THEME_DIR:-$SDDM_SHARE/themes/monolith}/Wsetup" ] || return 0
    case "$(sed -n 's/^CompositorCommand=//p' "$conf" | tail -n 1)" in
        */weston\ --shell=kiosk | */kwin_wayland\ --no-global-shortcuts\ --no-lockscreen\ --locale1) ;;
        *) return 0 ;;
    esac
    [ "${PM_NAME:-}" = portage ] && sddm_has_xorg && server=x11
    # (Alpine: weston's parts it was installed without, pm/apk.sh)
    if [ "${PM_NAME:-}" = apk ] && [ "${APK_CHIMERA:-false}" != true ] && find_sddm_binary weston >/dev/null; then
        sudo apk add -q "${APK_WESTON_PARTS[@]}" || install_warn "$(T "The login screen needs {}, which couldn't be installed. Try: {}" "${APK_WESTON_PARTS[*]}" "sudo apk add ${APK_WESTON_PARTS[*]}")"
    fi
    # (those lines alone: what you added to the file stays)
    text="$(sed -e "s|^CompositorCommand=.*|CompositorCommand=$SDDM_WAYLAND_CMD|" -e "s|^DisplayServer=wayland\$|DisplayServer=$server|" "$conf")"
    if [ "$server" = x11 ] && ! grep -q '^DisplayCommand=' "$conf"; then
        text+=$'\n\n[X11]\nDisplayCommand='"$SDDM_SHARE/themes/monolith/Xsetup"
    fi
    if printf '%s\n' "$text" | sddm_put_file "$conf"; then
        sddm_info "The login screen's settings are repaired: after a log out it could stay black. From the next restart it runs on {}" "$([ "$server" = x11 ] && echo X11 || echo Wayland)"
        return 0
    fi
    install_warn "$(T "The login screen's settings couldn't be repaired: after a log out it may stay black. Try: {}" "monolith install")"
    return 1
}

# --- the pointer ----------------------------------------------------------------------------------
# On X11 the login window (Qt) doesn't look at the CursorTheme SDDM hands it: it takes the theme
# called "default", and where there's none (Gentoo, a bare install) the X server's own arrow, 8 by 14
# pixels whatever the screen: easy to lose on a big one. So the login screen gets a "default" of its
# own, in the folder the shell hands your look to: one file that says which theme it is. Only the
# login screen is told where (XCURSOR_PATH, in GreeterEnvironment): nothing of the system's changes.
sddm_pointer_path() {
    local p="$SDDM_LOOK_DIR/icons" d
    for d in ${MONOLITH_SDDM_ICONS:-/usr/share/icons /usr/local/share/icons /usr/share/pixmaps}; do [ -d "$d" ] && p="$p:$d"; done
    printf '%s' "$p"
}
sddm_pointer_default() {
    local d="$SDDM_LOOK_DIR/icons/default"
    mkdir -p "$d" 2>/dev/null || return 1
    printf '[Icon Theme]\nName=Default\nComment=The pointer of the login screen (written by Monolith)\nInherits=%s\n' "$1" > "$d/index.theme" || return 1
    chmod 755 "$SDDM_LOOK_DIR/icons" "$d" 2>/dev/null; chmod 644 "$d/index.theme" 2>/dev/null
    return 0
}
# KEY under [SECTION] as SDDM will read it: the last one in the files it reads (the package's own
# folder, sddm.conf.d by name, then sddm.conf). "FILE<tab>VALUE", or nothing
sddm_setting() {
    local f v last=""
    for f in "${MONOLITH_SDDM_VENDOR:-/usr/lib/sddm/sddm.conf.d}"/* "$SDDM_ETC"/sddm.conf.d/* "$SDDM_ETC/sddm.conf"; do
        [ -f "$f" ] || continue
        v="$(awk -v sec="$1" -v key="$2" '
            /^[[:space:]]*\[/ { t = $0; gsub(/^[[:space:]]*\[|\][[:space:]]*$/, "", t); s = (t == sec) }
            s && $0 ~ "^[[:space:]]*" key "[[:space:]]*=" { sub(/^[^=]*=[[:space:]]*/, ""); sub(/[[:space:]]+$/, ""); v = $0; got = 1 }
            END { if (got) print v; exit !got }' "$f" 2>/dev/null)" && last="$f	$v"
    done
    [ -z "$last" ] || printf '%s\n' "$last"
}
# KEY=VALUE under [SECTION] of FILE: its line changed, or added (the section too). The rest stays
sddm_set_line() {
    local text
    text="$(awk -v sec="$2" -v key="$3" -v v="$4" '
        function flush() { while (held > 0) { print ""; held-- } }
        /^[[:space:]]*$/ { held++; next }
        /^[[:space:]]*\[/ { if (s && !done) { print key "=" v; done = 1 }
                            flush(); t = $0; gsub(/^[[:space:]]*\[|\][[:space:]]*$/, "", t); s = (t == sec); print; next }
        s && $0 ~ "^[[:space:]]*" key "[[:space:]]*=" { flush(); if (!done) { print key "=" v; done = 1 }; next }
        { flush(); print }
        END { if (!done) { if (!s) { print ""; print "[" sec "]" } print key "=" v } }' "$1")" || return 1
    printf '%s\n' "$text" | sddm_put_file "$1"
}
# A command in SDDM's settings that names a program that's gone: its line is turned off, in whichever
# file it's in, so SDDM uses its own again. Another shell's installer points SDDM at its own programs
# (Ryoku: SessionCommand=/usr/share/ryoku/…/ryoku-wayland-session, read after Monolith's file); with
# that shell removed every login, on any desktop, ended at once and showed the login screen again.
# A copy of the file is kept beside sddm.conf.d first. Said once; 1: one couldn't be changed
SDDM_DEAD_KEYS='SessionCommand|CompositorCommand|DisplayCommand|DisplayStopCommand|ServerPath|XephyrPath|XauthPath'
sddm_dead_lines() {   # FILE: the line numbers of its settings whose program isn't there
    local f="$1" n key val prog
    while IFS=$'\t' read -r n key val; do
        prog="${val%% *}"
        case "$prog" in
            "") continue ;;
            /*) [ -e "${MONOLITH_SDDM_ROOT:-}$prog" ] && continue ;;
            *) PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin command -v "$prog" >/dev/null 2>&1 && continue ;;
        esac
        echo "$n"
    done < <(awk -v keys="^[[:space:]]*(${SDDM_DEAD_KEYS})[[:space:]]*=" '
        $0 ~ keys { k = $0; sub(/[[:space:]]*=.*/, "", k); gsub(/[[:space:]]/, "", k); v = $0; sub(/^[^=]*=[[:space:]]*/, "", v); sub(/[[:space:]]+$/, "", v); print NR "\t" k "\t" v }' "$f" 2>/dev/null)
}
sddm_mend_dead() {
    local f lines text keep rc=0 said=false
    for f in "$SDDM_ETC"/sddm.conf.d/* "$SDDM_ETC/sddm.conf"; do
        [ -f "$f" ] || continue
        case "$(basename "$f")" in .*) continue ;; esac
        lines="$(sddm_dead_lines "$f" | paste -sd ' ' -)"
        [ -n "$lines" ] || continue
        keep="$(sddm_keep_copy "$f" "$SDDM_ETC/$(basename "$f").before-monolith")" || { rc=1; continue; }
        text="$(awk -v at=" $lines " 'index(at, " " NR " ") { print "# monolith-off (this program is gone): " $0; next } { print }' "$f")" || { rc=1; continue; }
        # (not noted in the record of changes: its line in the file says what was done, and the
        # uninstaller takes a record that exists for a whole one)
        if printf '%s\n' "$text" | sddm_put_file "$f"; then said=true; else rc=1; fi
    done
    [ "$said" = false ] || sddm_info "A login setting that pointed at a removed program was turned off: logging in works again from the next restart"
    return $rc
}

# --- Ryoku's login screen, left behind -----------------------------------------------------------
# Ryoku sets its own login screen up in files SDDM reads after Monolith's (99-ryoku.conf,
# zz-ryoku.conf, and 10-ryoku-wayland.conf: its theme with its picture, and its own program to show
# it with) and, where sddm.conf names a theme, in a block of its own there. They went on picking
# Ryoku's login screen over Monolith's at every install and update, with Ryoku removed too. Known
# as Ryoku's by the names and the marks its installer writes
SDDM_RYOKU_FILES="99-ryoku.conf zz-ryoku.conf 10-ryoku-wayland.conf"
SDDM_RYOKU_MARK="ryoku-shell-install greeter selection"
sddm_ryoku_block() { grep -qsF "# BEGIN $SDDM_RYOKU_MARK" "$SDDM_ETC/sddm.conf" && grep -qsF "# END $SDDM_RYOKU_MARK" "$SDDM_ETC/sddm.conf"; }
sddm_ryoku_here() {
    local f
    for f in $SDDM_RYOKU_FILES; do [ -f "$SDDM_ETC/sddm.conf.d/$f" ] && return 0; done
    sddm_ryoku_block
}
# left behind: over a login screen that was Monolith's (its 10-monolith.conf is there), or by a
# Ryoku that's gone (none of its programs left). A Ryoku that is installed, on a PC whose login
# screen was never Monolith's, keeps its own: that one is asked about (the installer's Login
# screen switch, `monolith login-theme`)
sddm_ryoku_left() {
    sddm_ryoku_here || return 1
    [ -s "$SDDM_ETC/sddm.conf.d/10-monolith.conf" ] && return 0
    ! command -v ryoku-shell >/dev/null 2>&1 && ! command -v ryoku-host >/dev/null 2>&1
}
# its files moved out of SDDM's way and its block taken out of sddm.conf, a copy of each kept first
# beside sddm.conf.d (NAME.before-monolith; not in it: SDDM reads every file in there). 1: one
# couldn't be, and is as it was
sddm_ryoku_out() {
    local f p text rc=0 any=false
    for f in $SDDM_RYOKU_FILES; do
        p="$SDDM_ETC/sddm.conf.d/$f"
        [ -f "$p" ] || continue
        if sddm_keep_copy "$p" "$SDDM_ETC/$f.before-monolith" >/dev/null && sudo rm -f "$p"; then any=true; else rc=1; fi
    done
    p="$SDDM_ETC/sddm.conf"
    if sddm_ryoku_block; then
        text="$(awk -v m="$SDDM_RYOKU_MARK" 'index($0, "# BEGIN " m) { off = 1; next } index($0, "# END " m) { off = 0; next } !off { print }' "$p")"
        if sddm_keep_copy "$p" "$p.before-monolith" >/dev/null && printf '%s\n' "$text" | sddm_put_file "$p"; then any=true; else rc=1; fi
    fi
    [ "$any" = false ] || sddm_info "Ryoku's login screen settings were moved out of the way (copies kept: {})" "$SDDM_ETC/*.before-monolith"
    return $rc
}
# an update, or an install that leaves the login screen as it is: Ryoku's left-behind login screen
# gives way to Monolith's (its theme's files, and 10-monolith.conf picking it). Nothing where SDDM
# isn't installed, or where nothing of Ryoku's is left behind
sddm_ryoku_takeover() {
    sddm_ryoku_left || return 0
    find_sddm_binary sddm >/dev/null || return 0
    if ! sddm_ryoku_out; then
        install_warn "$(T "Ryoku's login screen settings couldn't be moved out of the way. Try: {}" "monolith login-theme")"
        return 1
    fi
    if sddm_put_theme "$1" && sddm_theme_conf; then
        sddm_info "Monolith's login screen takes the place of Ryoku's; it shows from your next login"
        return 0
    fi
    install_warn "$(T "Ryoku's login screen is out of the way, but Monolith's couldn't be put in its place. Try: {}" "monolith login-theme")"
    return 1
}

# The pointer put right, for a new login screen and for one set up before this (an update, `monolith
# login-theme`): a theme named when nothing SDDM reads names one, the login screen's own "default",
# and the login window told where it is. Another file's settings aren't touched; one that wins
# over Monolith's keeps the last word
sddm_mend_pointer() {
    local conf="$SDDM_ETC/sddm.conf.d/10-monolith.conf" out theme="" size="" win f past=false later=false env path said=false
    [ -f "$conf" ] && [ "$(sddm_current_in "$conf")" = monolith ] || return 0
    win="$(sddm_setting Theme CursorTheme)"; theme="${win#*	}"
    if [ -z "$theme" ]; then
        out="$(sddm_cursor_theme)" || return 0
        { read -r theme; read -r size; } <<< "$out"
        [ -n "$theme" ] || return 0
        sddm_set_line "$conf" Theme CursorTheme "$theme" || return 1
        win="$(sddm_setting Theme CursorSize)"
        [ -n "${win#*	}" ] || [ -z "$size" ] || sddm_set_line "$conf" Theme CursorSize "$size" || return 1
        said=true
    fi
    sddm_pointer_default "$theme" || return 0
    # (told once; a file read after Monolith's that sets the login window's environment keeps it)
    win="$(sddm_setting General GreeterEnvironment)"; env="${win#*	}"
    case ",$env," in *,XCURSOR_PATH=*) ;; *)
        for f in "$SDDM_ETC"/sddm.conf.d/* "$SDDM_ETC/sddm.conf"; do
            [ "$past" = true ] && [ "$f" = "${win%%	*}" ] && later=true
            [ "$f" = "$conf" ] && past=true
        done
        if [ "$later" = false ]; then
            path="$(sddm_pointer_path)"
            sddm_set_line "$conf" General GreeterEnvironment "${env:+$env,}XCURSOR_PATH=$path" || return 1
            said=true
        fi ;;
    esac
    [ "$said" = false ] || sddm_info "The login screen shows your pointer ({}) from the next restart" "$theme"
    return 0
}

# On newer AMD cards (RX 7000 and 9000) the card's own pointer can stay invisible under X: clicks land,
# nothing is seen (the owner's 9070 XT, 29 December 2026). The login screen's X server is told to draw
# it itself: the theme's pointer.conf, given to that server alone (ServerArguments), so an X desktop
# you have stays as it is. Not where you have an xorg.conf of your own, or gave the server a -config
# or arguments in a file SDDM reads after Monolith's. (A file that isn't there is no harm: X says so
# and starts without it.)
sddm_amd_card() {
    local d
    for d in "${MONOLITH_DRM:-/sys/class/drm}"/card*/device/driver; do
        [ "$(basename "$(readlink -f "$d" 2>/dev/null)")" = amdgpu ] && return 0
    done
    return 1
}
sddm_mend_drawn() {
    local conf="$SDDM_ETC/sddm.conf.d/10-monolith.conf" file="$SDDM_SHARE/themes/monolith/pointer.conf" win args f past=false
    [ -f "$conf" ] && [ "$(sddm_current_in "$conf")" = monolith ] && [ -f "$file" ] || return 0
    win="$(sddm_setting General DisplayServer)"
    case "${win#*	}" in ""|x11) ;; *) return 0 ;; esac
    sddm_amd_card || return 0
    [ ! -e "${MONOLITH_XORG_CONF:-/etc/X11/xorg.conf}" ] || return 0
    win="$(sddm_setting X11 ServerArguments)"; args="${win#*	}"
    case " $args " in *" -config "*) return 0 ;; esac
    for f in "$SDDM_ETC"/sddm.conf.d/* "$SDDM_ETC/sddm.conf"; do
        [ "$past" = true ] && [ "$f" = "${win%%	*}" ] && return 0
        [ "$f" = "$conf" ] && past=true
    done
    # (with none set anywhere: SDDM's own, which a line here takes the place of)
    sddm_set_line "$conf" X11 ServerArguments "${args:--nolisten tcp} -config $file" || return 1
    sddm_info "The login screen draws its pointer itself from the next restart: on some AMD cards it was invisible"
}

# Current= under [Theme] set to monolith in FILE (another file that SDDM reads after Monolith's). A
# copy of it is kept first beside sddm.conf.d, not in it (SDDM reads every file in there): the first
# time as FILE.before-monolith, later ones with the date. Prints the copy made this time
sddm_theme_take_over() {
    local f="$1" was keep="$SDDM_ETC/$(basename "$1").before-monolith"
    [ -e "$keep" ] && ! sudo cmp -s "$f" "$keep" && keep="$keep.$(date +%Y%m%d_%H%M%S)"
    keep="$(sddm_keep_copy "$f" "$keep")" || return 1
    was="$(sddm_current_in "$f")"
    sddm_note_change theme "$f" "$was" && sddm_set_current "$f" monolith && printf '%s\n' "$keep"
}

# a full install's settings: 10-monolith.conf written, and an sddm.conf (which would win over it)
# moved aside, once its copy has been compared. SERVER COMPOSITOR ASIDE(true: sddm.conf too).
# 1: nothing was changed
sddm_write_conf() {
    local conf="$SDDM_ETC/sddm.conf.d/10-monolith.conf" main="$SDDM_ETC/sddm.conf" keep=""
    sudo mkdir -p "$SDDM_ETC/sddm.conf.d" || return 1
    if [ "$3" = true ] && [ -f "$main" ]; then
        keep="$(sddm_keep_copy "$main" "$main.backup.$(date +%Y%m%d_%H%M%S)")" || return 1
        sddm_note_change conf "$main" "$keep" "$(sddm_sum "$keep")" && sudo rm -f "$main" || return 1
        echo "  $main -> $keep"
    fi
    # (lines of yours in Monolith's own file, an autologin say: it's written anew, so a copy, and said)
    if [ -s "$conf" ] && grep -vE '^[[:space:]]*(#|;|$|\[(Theme|General|Wayland|X11)\]|(Current|ThemeDir|CursorTheme|CursorSize|DisplayServer|GreeterEnvironment|InputMethod|CompositorCommand|DisplayCommand)[[:space:]]*=)' "$conf" | grep -q .; then
        local mine
        mine="$(sddm_keep_copy "$conf" "$SDDM_ETC/10-monolith.conf.backup.$(date +%Y%m%d_%H%M%S)")" || return 1
        install_warn "$(T "You had lines of your own in {}: they're in the copy {}. Put yours in a file of their own beside it, such as {}." "$conf" "$mine" "$SDDM_ETC/sddm.conf.d/20-mine.conf")"
    fi
    # (left by a removal, on a PC without an X server: this says it again)
    sudo rm -f "$SDDM_ETC/sddm.conf.d/10-wayland.conf" "$SDDM_ETC/sddm-wayland-start"
    sddm_conf_text "$1" "$2" | sddm_put_file "$conf" && return 0
    [ -n "$keep" ] && sudo cp -p "$keep" "$main"
    return 1
}

setup_sddm() {
    local project_root="$1"
    local install_state="${2:-$INSTALL_STATE}"
    local is_reinstall="${3:-$IS_REINSTALL}"

    if [ "$OPT_SDDM" != true ]; then
        return 0
    fi

    # (its package didn't install: nothing is touched, or the PC would start with no login screen)
    if ! find_sddm_binary sddm >/dev/null; then
        install_warn "SDDM isn't installed, so Monolith's login screen isn't set up. The one you have stays."
        return 0
    fi

    local sddm_display_server=""
    local sddm_compositor_cmd=""
    local backend_output=""
    if ! backend_output=$(resolve_sddm_backend "$SDDM_WAYLAND"); then
        install_warn "$(t "installer.deploy.sddm_skipped")"
        return 0
    fi

    {
        read -r sddm_display_server
        read -r sddm_compositor_cmd || true
    } <<< "$backend_output"

    local aside=true
    if [[ "$install_state" == "current" && "$is_reinstall" != "true" ]]; then
        aside=false
    fi

    echo -e "\n\e[36m[ INFO ]\e[0m $(t "installer.deploy.configuring_sddm")"

    if ! sddm_put_theme "$project_root"; then
        install_warn "Monolith's login theme couldn't be copied. The login screen you have stays."
        return 0
    fi
    # (Monolith's login screen was asked for: Ryoku's settings for its own, read after Monolith's,
    # would keep the last word)
    if sddm_ryoku_here; then sddm_ryoku_out || true; fi
    if ! sddm_write_conf "$sddm_display_server" "$sddm_compositor_cmd" "$aside"; then
        install_warn "SDDM's settings couldn't be backed up or written. The login screen you have stays."
        return 0
    fi
    sddm_mend_pointer || true
    sddm_mend_drawn || true
    local win
    if ! sddm_theme_active; then
        win="$(sddm_theme_winner)"
        install_warn "$(T "{} picks another login theme after Monolith's settings. To use Monolith's: {}" "${win%%	*}" "monolith login-theme")"
    fi
    sddm_switch_on
}

# proven to start at boot? (runit switches it on at the very end of the install: queued, and there)
sddm_set_to_start() {
    case "$1" in
        runit) dm_at_boot sddm runit || { dm_service_here sddm runit && [[ " ${SVC_LATER[*]} " == *" sddm "* ]]; } ;;
        # (asked for again: both say 0 only when the set with sddm in it is whole)
        s6) if command -v s6 >/dev/null 2>&1; then { sudo s6 set enable sddm && sudo s6 set commit; } >/dev/null 2>&1; else dm_at_boot sddm s6; fi ;;
        *) dm_at_boot sddm "$1" ;;
    esac
}

# SDDM set to start at boot, and only once that's certain the login manager that was, switched off (its
# package stays). Told to keep that one: nothing about what starts is changed
sddm_switch_on() {
    local init dm conf_dm="" on=false
    init=$(detect_init_system)
    current_login_manager
    if [ -n "$OTHER_DMS" ] && ! replace_dm; then
        echo -e "  \e[36m[ INFO ]\e[0m Monolith's login theme is in place. $(other_dms_named) stays your login manager."
        return 0
    fi
    if dm_service_here sddm "$init"; then
        [ -f /etc/conf.d/display-manager ] && conf_dm="$(cat /etc/conf.d/display-manager)"
        # (at the next boot: "Restart now" at the end; started now it took the screen mid-install)
        enable_system_service sddm "$init" later
        if sddm_set_to_start "$init"; then
            on=true
            for dm in $OTHER_DMS; do
                echo "  $(t "installer.deploy.disabling_dm" "dm=$dm")"
                disable_system_service "$(dm_unit "$dm")" "$init" later
                # (on record, so that taking Monolith out can name it. Debian's has a line of its own)
                [ "${PM_NAME:-}" = apt ] || sddm_note_change olddm "$dm" "$init"
            done
            # (switching the old one off took SDDM's with it? once more)
            if [ -n "$OTHER_DMS" ] && ! sddm_set_to_start "$init"; then
                enable_system_service sddm "$init" later
                sddm_set_to_start "$init" || on=false
            fi
        fi
    fi
    if [ "$on" = true ]; then
        if [ "${PM_NAME:-}" = apt ]; then
            local prog was
            prog="$(find_sddm_binary sddm)"; was="$(dm_debian_default)"
            if [ -n "$prog" ] && [ "$was" != "$prog" ]; then
                [ -n "$was" ] && [ -n "$CURRENT_DM" ] && [ "$CURRENT_DM" != sddm ] && sddm_note_change dm "$CURRENT_DM" "$was"
                dm_debian_set sddm "$prog" || install_warn "$(T "{} couldn't be written: the next update of a login manager's package may switch SDDM off again." "$DM_DEFAULT_FILE")"
            fi
        fi
        echo -e "  \e[32m$(t "installer.deploy.sddm_success")\e[0m"
        return 0
    fi
    if [ -n "$OTHER_DMS" ]; then
        # the one that was, back as it was
        disable_system_service sddm "$init" later
        for dm in $OTHER_DMS; do enable_system_service "$(dm_unit "$dm")" "$init" later; done
        [ "${PM_NAME:-}" = apt ] && [ -n "$(dm_debian_default)" ] && dm_debian_set "$CURRENT_DM" "$(dm_debian_default)"
        [ -n "$conf_dm" ] && [ "$(cat /etc/conf.d/display-manager)" != "$conf_dm" ] && printf '%s\n' "$conf_dm" | sddm_put_file /etc/conf.d/display-manager
        install_warn "$(T "SDDM couldn't be set to start at boot: {} stays your login screen." "$(other_dms_named)")"
    else
        install_warn "SDDM couldn't be set to start at boot. Switch its service on yourself, or log in on the text console."
    fi
    return 0
}

# --- taken out again (`monolith remove`) ----------------------------------------------------------
# sddm.conf put back from the copy the installer made, every file that picks Monolith's theme back
# to the one it had, then the theme and Monolith's settings gone. Only what's on record is put
# back; other copies in /etc are somebody else's
sddm_undo() {
    local dest="$SDDM_SHARE/themes/monolith" main="$SDDM_ETC/sddm.conf" kind f a b was keep="" sum="" found
    say_ok() { if declare -f done_ >/dev/null; then done_ "$1"; else echo "  $1"; fi; }
    say_note() { if declare -f note >/dev/null; then note "$1"; else echo "  $1"; fi; }
    # (no password at the login screen goes with Monolith: nothing would say it's on, or turn it off)
    a="$(id -un)"
    if sddm_nopass_on "$a"; then
        if sddm_nopass_del "$a"; then say_ok "the login screen asks for your password again"
        else say_note "the login screen still lets you in without a password: take the line \"$(sddm_nopass_line "$a")\" out of $SDDM_PAM"; fi
    fi
    # (how long your password is, learnt for "Press Enter for me": in SDDM's own folder)
    a="$(getent passwd sddm 2>/dev/null | cut -d: -f6)"
    [ -n "$a" ] && [ "$a" != / ] && sudo rm -f "$a/monolith-login.conf"
    # (SDDM on Wayland where there's no X server: by itself it starts one that isn't here, and nothing
    # shows. The starter stays, as SDDM's own)
    if grep -qs '^DisplayServer=wayland' "$SDDM_ETC/sddm.conf.d/10-monolith.conf" && ! sddm_has_xorg && [ -f "$dest/Wsetup" ]; then
        if sudo cp "$dest/Wsetup" "$SDDM_ETC/sddm-wayland-start" && printf '[General]\nDisplayServer=wayland\nInputMethod=\n\n[Wayland]\nCompositorCommand=/bin/sh %s\n' "$SDDM_ETC/sddm-wayland-start" | sddm_put_file "$SDDM_ETC/sddm.conf.d/10-wayland.conf"; then
            say_note "the login screen goes on running on Wayland (there's no X server here): $SDDM_ETC/sddm.conf.d/10-wayland.conf"
        else say_note "the login screen needs an X server now, and there's none here: install xorg-server before you restart"; fi
    fi
    sudo rm -f "$SDDM_ETC/sddm.conf.d/10-monolith.conf"
    if [ ! -e "$main" ]; then
        # (moved aside more than once: the last one is the newest of your settings)
        while IFS=$'\t' read -r kind f a b; do [ "$kind" = conf ] && [ "$f" = "$main" ] && { keep="$a"; sum="$b"; }; done < <(sudo cat "$SDDM_RECORD" 2>/dev/null)
        if [ -z "$keep" ] && ! sudo test -e "$SDDM_RECORD"; then
            # (an install from before the record: the copy it made is named by date and time. More than one: not guessed)
            found=()
            for f in "$main".backup.[0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9]_[0-9][0-9][0-9][0-9][0-9][0-9]; do [ -f "$f" ] && found+=("$f"); done
            if [ ${#found[@]} -eq 1 ]; then keep="${found[0]}"; sum="$(sddm_sum "$keep")"
            elif [ ${#found[@]} -gt 1 ]; then say_note "$main isn't there, and there are ${#found[@]} copies of it: ${found[*]}. If one is yours to use, copy it back"; fi
        fi
        if [ -n "$keep" ]; then
            if sudo test -f "$keep" && [ "$(sddm_sum "$keep")" = "$sum" ] && sudo cp -p "$keep" "$main" && sudo cmp -s "$keep" "$main"; then
                say_ok "$main put back as it was before Monolith (its copy stays: $keep)"
            else say_note "$main couldn't be put back from $keep (gone, or changed since)"; fi
        fi
    fi
    for f in "$SDDM_ETC"/sddm.conf.d/* "$main"; do
        [ -f "$f" ] && [ "$(sddm_current_in "$f")" = monolith ] || continue
        was=""
        while IFS=$'\t' read -r kind a b; do [ "$kind" = theme ] && [ "$a" = "$f" ] && [ "$b" != monolith ] && was="$b"; done < <(sudo cat "$SDDM_RECORD" 2>/dev/null)
        [ -n "$was" ] || was="$(sddm_current_in "$SDDM_ETC/$(basename "$f").before-monolith")"
        # (a theme that's gone too: the line out, and SDDM shows its own)
        [ -n "$was" ] && [ "$was" != monolith ] && [ -d "$SDDM_SHARE/themes/$was" ] || was=""
        if sddm_set_current "$f" "$was"; then [ -n "$was" ] || was="SDDM's own theme"; say_ok "$f picks $was again"
        else say_note "$f still picks Monolith's theme: set Current= under [Theme] there"; fi
    done
    # (Debian: the login manager from before SDDM, while it's still installed and SDDM is still the one
    # picked. The first on record: what was there before Monolith)
    b=""
    while IFS=$'\t' read -r kind a f; do [ "$kind" = dm ] && [ -z "$b" ] && { was="$a"; b="$f"; }; done < <(sudo cat "$SDDM_RECORD" 2>/dev/null)
    if [ -n "$b" ] && [[ "$(dm_debian_default)" == */sddm ]]; then
        if [ -x "$b" ] && dm_service_here "$was" systemd && dm_debian_set "$was" "$b"; then say_ok "$was is your login screen again, from the next start of the PC"
        else say_note "the login screen from before Monolith ($was) isn't installed any more: SDDM stays"; fi
    fi
    was=""; while IFS=$'\t' read -r kind a f; do [ "$kind" = olddm ] && [ -z "$was" ] && was="$a"; done < <(sudo cat "$SDDM_RECORD" 2>/dev/null)
    if [ -n "$was" ]; then
        if [ -d /run/systemd/system ]; then say_note "SDDM stays your login screen. The one from before is $was: sudo systemctl disable sddm && sudo systemctl enable $was"
        else say_note "SDDM stays your login screen. The one from before is $was: switch its service on and SDDM's off to have it back"; fi
    fi
    if [ -e "$dest" ]; then sudo rm -rf "$dest" && say_ok "login screen theme removed"; fi
    sudo rm -f "$SDDM_RECORD"
    unset -f say_ok say_note
}

# --- its look -------------------------------------------------------------------------------------
# the login screen's background and movement as set before, into SDDM_LOOK and SDDM_ANIM.
# SDDM_LOOK_KNOWN: read, or there's nothing to read yet; false (no python3, a damaged file): what's
# shown is the default, and saving writes only what you picked (SDDM_LOOK_PICKED, SDDM_ANIM_PICKED)
SDDM_LOOK_PICKED=false; SDDM_ANIM_PICKED=false
sddm_look_load() {
    local out f="$HOME/.config/monolith/next.json"
    SDDM_LOOK=wallpaper; SDDM_ANIM=true; SDDM_LOOK_KNOWN=false
    [ -e "$f" ] || { SDDM_LOOK_KNOWN=true; return 0; }
    out="$(python3 -c '
import json, sys
l = json.load(open(sys.argv[1], encoding="utf-8")).get("login")
l = l if isinstance(l, dict) else {}
look = l.get("background", "wallpaper")
print(look if look in ("wallpaper", "mono", "colours", "black") else "wallpaper", "false" if l.get("animated") is False else "true")
' "$f" 2>/dev/null)" && [ -n "$out" ] || return 0
    read -r SDDM_LOOK SDDM_ANIM <<< "$out"
    SDDM_LOOK_KNOWN=true
}

# the login screen's background, picked in the installer, into Monolith's settings (login.background,
# login.animated): the shell hands it to the login screen with the rest of your look
# (core/LoginSync.qml, scripts/login_sync.py). After the settings are made, which a reinstall starts afresh
sddm_save_look() {
    local f="$HOME/.config/monolith/next.json" look="${SDDM_LOOK:-wallpaper}" anim="${SDDM_ANIM:-true}" rc
    # (the ones you had couldn't be read when the menus came up: only what you picked there is written)
    if [ "${SDDM_LOOK_KNOWN:-true}" != true ]; then
        [ "$SDDM_LOOK_PICKED" = true ] || look=""
        [ "$SDDM_ANIM_PICKED" = true ] || anim=""
        [ -n "$look$anim" ] || return 0
    fi
    mkdir -p "$(dirname "$f")"
    python3 - "$f" "$look" "$anim" <<'PY'
import json, os, sys
path, look, anim = sys.argv[1:4]
path = os.path.realpath(path)   # (a link, from a folder of dotfiles, stays one)
data = {}
if os.path.exists(path):
    # (settings that can't be read are left as they are, never written over: 3)
    try:
        data = json.load(open(path, encoding="utf-8"))
        assert isinstance(data, dict)
    except Exception:
        sys.exit(3)
login = data.get("login") if isinstance(data.get("login"), dict) else {}
if look:
    login["background"] = look if look in ("wallpaper", "mono", "colours", "black") else "wallpaper"
if anim:
    login["animated"] = anim != "false"
data["login"] = login
tmp = path + ".tmp"
mode = os.stat(path).st_mode & 0o777 if os.path.exists(path) else 0o600
with open(os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, mode), "w", encoding="utf-8") as f:
    json.dump(data, f, indent=2)
    f.write("\n")
os.replace(tmp, path)
PY
    rc=$?
    [ "$rc" -ne 3 ] || next_json_unreadable
    return 0
}
