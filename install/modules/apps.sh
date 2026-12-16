#!/usr/bin/env bash
# The apps Monolith's keys open, one of each, picked on the installer's Packages page:
#   terminal (Mod+C, and terminal apps), web browser (Mod+B, links), file manager (Mod+E, folders),
#   task manager (Mod+Escape). "none": nothing installed for it, the key opens the one you have.
# The keys run `monolith terminal|browser|files|tasks`, which follow Settings (Search → Terminal app,
# Default apps → Web browser / File manager) and, for the task manager, the pick kept in
# ~/.config/monolith/app-picks ("group option" lines; the installer's next run starts from them too).
# What Monolith made the default is kept in ~/.local/state/monolith/app-defaults: a default you
# change yourself afterwards stays, unless you pick another app here again.

APP_GROUPS=(terminal browser files tasks)
APP_PICKS_FILE="${XDG_CONFIG_HOME:-$HOME/.config}/monolith/app-picks"
APP_DEFAULTS_STATE="${XDG_STATE_HOME:-$HOME/.local/state}/monolith/app-defaults"

# group;option;name;package (an Arch name, pm/*-map.txt turns it into the distro's; "a|b" the first
# the repos have, else the AUR; "-" none, Monolith builds it);.desktop ids (the first one there);
# what Settings → Search → Terminal app gets (terminals: the command a program is run in)
APP_CATALOG=(
    "terminal;kitty;kitty;kitty;kitty.desktop;kitty -e"
    "terminal;foot;foot;foot;org.codeberg.dnkl.foot.desktop foot.desktop;foot"
    "terminal;alacritty;Alacritty;alacritty;Alacritty.desktop org.alacritty.Alacritty.desktop;alacritty -e"
    "terminal;ghostty;Ghostty;ghostty;com.mitchellh.ghostty.desktop;ghostty -e"
    "terminal;wezterm;WezTerm;wezterm;org.wezfurlong.wezterm.desktop;wezterm start --"
    "terminal;konsole;Konsole;konsole;org.kde.konsole.desktop;konsole -e"
    "browser;librewolf;LibreWolf;librewolf|librewolf-bin;librewolf.desktop io.gitlab.librewolf-community.desktop;"
    "browser;firefox;Firefox;firefox;firefox.desktop org.mozilla.firefox.desktop;"
    "browser;brave;Brave;brave-bin;brave-browser.desktop com.brave.Browser.desktop;"
    "browser;brave-origin;Brave Origin;brave-origin-bin;brave-origin.desktop;"
    "browser;chromium;Chromium;chromium;chromium.desktop org.chromium.Chromium.desktop;"
    "browser;zen;Zen;zen-browser-bin;zen.desktop app.zen_browser.zen.desktop;"
    "browser;vivaldi;Vivaldi;vivaldi;vivaldi-stable.desktop vivaldi.desktop com.vivaldi.Vivaldi.desktop;"
    "files;strata;Strata, Monolith's own;-;strata.desktop;"
    "files;thunar;Thunar;thunar;thunar.desktop org.xfce.Thunar.desktop;"
    "files;dolphin;Dolphin;dolphin;org.kde.dolphin.desktop;"
    "files;nautilus;Nautilus;nautilus;org.gnome.Nautilus.desktop;"
    "files;nemo;Nemo;nemo;nemo.desktop;"
    "files;pcmanfm-qt;PCManFM-Qt;pcmanfm-qt;pcmanfm-qt.desktop;"
    "tasks;mission-center;Mission Center;mission-center;io.missioncenter.MissionCenter.desktop;"
    "tasks;gnome-system-monitor;GNOME System Monitor;gnome-system-monitor;org.gnome.SystemMonitor.desktop gnome-system-monitor.desktop;"
    "tasks;plasma-systemmonitor;KDE System Monitor;plasma-systemmonitor;org.kde.plasma-systemmonitor.desktop;"
    "tasks;btop;btop;btop;btop.desktop;"
)

# what an app brings with it (its helpers: previews, archives, drives)
app_helpers() {
    case "$1" in
        # (archives: 7z; PDF previews and pages: poppler; mounting drives: udisks; phones and
        # cameras: gvfs's MTP and PTP parts. ffmpeg and ImageMagick, for sound, video and
        # pictures, are the shell's already)
        strata) printf '%s\n' 7zip poppler udisks2 gvfs-mtp gvfs-gphoto2 ;;
        thunar) printf '%s\n' tumbler ffmpegthumbnailer ;;
    esac
}

# the catalogue read once: APP_F["group;option;N"] (3 name, 4 package, 5 desktop ids, 6 terminal
# command), APP_OPTS[group] its options in order, APP_PKGSET every option's package names
declare -gA APP_F=() APP_OPTS=()
APP_PKGSET=" "
apps_parse() {
    local l g o n p ids t
    for l in "${APP_CATALOG[@]}"; do
        IFS=';' read -r g o n p ids t <<<"$l"
        APP_F["$g;$o;3"]="$n"; APP_F["$g;$o;4"]="$p"; APP_F["$g;$o;5"]="$ids"; APP_F["$g;$o;6"]="$t"
        APP_OPTS["$g"]+="$o "
        [ "$p" != - ] && APP_PKGSET+="${p//|/ } "
    done
}
apps_parse
app_field() { [[ -v APP_F["$1;$2;$3"] ]] || return 1; printf '%s' "${APP_F[$1;$2;$3]}"; }
app_name() { [ "$2" = none ] && { echo "None"; return; }; app_field "$1" "$2" 3; }

# can it be installed here? (the AUR on Arch; elsewhere the distro's map has to know it)
declare -gA APP_AVAIL=()
app_available() {
    local key="$1;$2" pkg ok=1
    [[ -v APP_AVAIL["$key"] ]] && return "${APP_AVAIL[$key]}"
    pkg="${APP_F[$1;$2;4]:-}"
    if [ "$2" = strata ]; then
        # (Linux: the release's build, or built here. FreeBSD: built here, tried there. OpenBSD
        # isn't tried yet: Thunar)
        case "$(uname -s)" in Linux|FreeBSD) ok=0 ;; esac
    elif [ "$1;$2" = "terminal;kitty" ] && { [ "${PM_NAME:-}" = fbsd ] || [ "${PM_NAME:-}" = pkg ]; }; then
        # (there kitty can't run on Wayland: the maps give foot for it, foot is offered as itself)
        ok=1
    elif [ "${PM_NAME:-}" = pacman ]; then
        ok=0
    elif declare -f pm_has_pkg >/dev/null && pm_has_pkg "${pkg%%|*}"; then
        ok=0
    fi
    APP_AVAIL["$key"]=$ok
    return $ok
}

# the options offered for a group, available ones only
app_options() {
    local o
    for o in ${APP_OPTS[$1]}; do app_available "$1" "$o" && echo "$o"; done
    return 0
}

# the first offered of these
app_first() {
    local g="$1" o; shift
    for o in "$@"; do app_available "$g" "$o" && { echo "$o"; return; }; done
    echo none
}

app_default() {
    case "$1" in
        terminal) app_first terminal kitty foot alacritty konsole ;;
        browser) app_first browser librewolf firefox chromium ;;
        # (an update of an install from before Strata: Thunar, which it had)
        files) if [ "${UPDATE_ONLY:-false}" = true ] && [ ! -x "${STRATA_BIN:-/nonexistent}" ]; then app_first files thunar
               else app_first files strata thunar; fi ;;
        tasks) app_first tasks mission-center gnome-system-monitor btop ;;
    esac
}

declare -gA APP_PICK=() APP_TOUCHED=()
apps_load() {
    local g o
    for g in "${APP_GROUPS[@]}"; do APP_PICK["$g"]="$(app_default "$g")"; done
    [ -f "$APP_PICKS_FILE" ] || return 0
    while read -r g o; do
        [[ " ${APP_GROUPS[*]} " == *" $g "* ]] || continue
        if [ "$o" = none ] || app_available "$g" "$o"; then APP_PICK["$g"]="$o"; fi
    done < <(grep -v '^#' "$APP_PICKS_FILE")
}
apps_save() {
    mkdir -p "$(dirname "$APP_PICKS_FILE")"
    {
        echo "# the apps Monolith's keys open (the installer's Packages page): group, then the app"
        local g; for g in "${APP_GROUPS[@]}"; do echo "$g ${APP_PICK[$g]:-none}"; done
    } > "$APP_PICKS_FILE"
}
app_pick() { echo "${APP_PICK[$1]:-none}"; }
# a pick made on the page (it's then made the default even over one you'd set yourself)
app_set() { APP_PICK["$1"]="$2"; APP_TOUCHED["$1"]=1; }

# the group's title and what it's for
app_group_title() { case "$1" in terminal) echo "Terminal" ;; browser) echo "Web browser" ;; files) echo "File manager" ;; tasks) echo "Task manager" ;; esac; }
app_group_about() {
    case "$1" in
        terminal) echo "Mod+C opens it, and apps that run in a terminal." ;;
        browser) echo "Mod+B opens it, and links." ;;
        files) echo "Mod+E opens it, and folders." ;;
        tasks) echo "Mod+Escape opens it." ;;
    esac
}

# the packages the picks install (Arch names), helpers included
app_packages() {
    local g o pkg
    for g in "${APP_GROUPS[@]}"; do
        o="${APP_PICK[$g]:-none}"; [ "$o" = none ] && continue
        pkg="$(app_field "$g" "$o" 4)"
        if [ -n "$pkg" ] && [ "$pkg" != - ]; then
            if declare -f resolve_pkg >/dev/null; then resolve_pkg "$pkg"; else echo "${pkg%%|*}"; fi
        fi
        app_helpers "$o"
    done
}
# a package that's an app option's, or its helper (the Packages page shows these with the apps)
app_package_of() { [[ "$APP_PKGSET" == *" $1 "* ]]; }

# where .desktop files are (yours first, the system's, Flatpak's)
app_dirs() {
    printf '%s\n' "${XDG_DATA_HOME:-$HOME/.local/share}" $(printf '%s' "${XDG_DATA_DIRS:-/usr/local/share:/usr/share}" | tr ':' ' ') \
        "${XDG_DATA_HOME:-$HOME/.local/share}/flatpak/exports/share" /var/lib/flatpak/exports/share
}
app_desktop_file() {
    local d
    while IFS= read -r d; do [ -f "$d/applications/$1" ] && { echo "$d/applications/$1"; return 0; }; done < <(app_dirs)
    return 1
}
# the option's .desktop id on this system, once it's installed
app_desktop_id() {
    local id
    for id in $(app_field "$1" "$2" 5); do app_desktop_file "$id" >/dev/null && { echo "$id"; return 0; }; done
    return 1
}
# a .desktop id's category is this one (FileManager, WebBrowser)
app_is_a() {
    local f; f="$(app_desktop_file "$1")" || return 1
    grep -qsE "^Categories=.*$2" "$f"
}
# is it installed (for the page's New / Installed)?
app_installed() {
    [ "$2" = strata ] && { [ -x "${STRATA_BIN:-$HOME/.local/bin/strata}" ]; return; }
    app_desktop_id "$1" "$2" >/dev/null
}

# what Monolith made each default before (app-defaults; Strata's earlier file read too)
app_last() {
    local v
    v="$(awk -v g="$1" '$1 == g { $1 = ""; sub(/^ /, ""); print; exit }' "$APP_DEFAULTS_STATE" 2>/dev/null)"
    [ -z "$v" ] && [ "$1" = files ] && v="$(cat "${XDG_STATE_HOME:-$HOME/.local/state}/monolith/files-default" 2>/dev/null)"
    printf '%s' "$v"
}
app_remember() {
    mkdir -p "$(dirname "$APP_DEFAULTS_STATE")"
    { grep -v "^$1 " "$APP_DEFAULTS_STATE" 2>/dev/null; echo "$1 $2"; } > "$APP_DEFAULTS_STATE.tmp" && mv -f "$APP_DEFAULTS_STATE.tmp" "$APP_DEFAULTS_STATE"
}

# a default someone set (your mimeapps.list, the desktop's own one first). Not what xdg-mime
# answers when none is set: then it's any app that opens the type, Firefox merely installed say
app_user_default() {
    local conf="${XDG_CONFIG_HOME:-$HOME/.config}" d f v
    for d in $(printf '%s' "${XDG_CURRENT_DESKTOP:-}" | tr ':' ' ' | tr '[:upper:]' '[:lower:]'); do
        f="$conf/$d-mimeapps.list"
        [ -f "$f" ] && v="$(app_mimeapps_get "$f" "$1")" && [ -n "$v" ] && { echo "$v"; return 0; }
    done
    f="$conf/mimeapps.list"
    [ -f "$f" ] && app_mimeapps_get "$f" "$1"
    return 0
}
app_mimeapps_get() {
    awk -v m="$2" '/^\[/ { s = ($0 == "[Default Applications]") } s && index($0, m "=") == 1 { v = substr($0, length(m) + 2); sub(/;.*/, "", v); print v; exit }' "$1"
}

# the current defaults, and setting them
app_cur() {
    case "$1" in
        files) app_user_default inode/directory ;;
        browser) app_user_default x-scheme-handler/https ;;
        terminal) python3 - "${XDG_CONFIG_HOME:-$HOME/.config}/monolith/next.json" 2>/dev/null <<'PY'
import json, sys
try:
    v = json.load(open(sys.argv[1])).get("search", {}).get("terminal", "")
    print(v if isinstance(v, str) else "")
except Exception:
    print("")
PY
        ;;
    esac
}
app_write() {
    mkdir -p "${XDG_CONFIG_HOME:-$HOME/.config}"
    case "$1" in
        files)
            # (the one you had set for folders, noted once: `monolith remove` puts it back. Your
            # mimeapps.list is every desktop's, KDE Plasma's too)
            local mime="${XDG_CONFIG_HOME:-$HOME/.config}/mimeapps.list" note="${XDG_STATE_HOME:-$HOME/.local/state}/monolith/folders-before"
            if [ ! -f "$note" ] && mkdir -p "${note%/*}" 2>/dev/null; then
                sed -n '/^\[Default Applications\]/,/^\[/{s/^inode\/directory=//p}' "$mime" 2>/dev/null | head -n 1 > "$note"
            fi
            xdg-mime default "$2" inode/directory 2>/dev/null ;;
        browser) xdg-settings set default-web-browser "$2" 2>/dev/null \
                     || xdg-mime default "$2" x-scheme-handler/http x-scheme-handler/https text/html 2>/dev/null ;;
        terminal) python3 - "${XDG_CONFIG_HOME:-$HOME/.config}/monolith/next.json" "$2" <<'PY'
import json, os, sys
path, cmd = sys.argv[1:3]
try:
    data = json.load(open(path))
except Exception:
    data = {}
s = data.get("search") if isinstance(data.get("search"), dict) else {}
s["terminal"] = cmd
data["search"] = s
os.makedirs(os.path.dirname(path), exist_ok=True)
tmp = path + ".tmp"
with open(tmp, "w") as f:
    json.dump(data, f, indent=2)
    f.write("\n")
os.replace(tmp, path)
PY
        ;;
    esac
}
# would the current default be left as it is? (one that's there and of the right kind, which
# Monolith didn't set: you picked it)
app_keeps() {
    local g="$1" cur="$2" last="$3"
    [ -n "$cur" ] || return 1
    [ "$cur" = "$last" ] && return 1
    case "$g" in
        # (Thunar: what Monolith set up before Strata, so not counted as yours)
        files) case "$cur" in thunar.desktop | Thunar.desktop | org.xfce.Thunar.desktop | strata.desktop) return 1 ;; esac
               app_is_a "$cur" FileManager ;;
        browser) app_is_a "$cur" WebBrowser ;;
        # (a terminal that's not there any more doesn't count)
        terminal) command -v "${cur%% *}" >/dev/null 2>&1 ;;
        *) return 1 ;;
    esac
}

# the pick made the default (Mod+C/B/E and what opens links and folders follow it)
app_apply() {
    local g="$1" o="${APP_PICK[$1]:-none}" want cur last
    [ "$o" = none ] && return 0
    case "$g" in
        terminal) want="$(app_field terminal "$o" 6)" ;;
        files | browser) command -v xdg-mime >/dev/null 2>&1 || return 0
                         want="$(app_desktop_id "$g" "$o")" || { echo "  $(app_name "$g" "$o"): not found after installing; not made the default"; return 0; } ;;
        *) return 0 ;;
    esac
    cur="$(app_cur "$g")"; last="$(app_last "$g")"
    if [ "$cur" = "$want" ]; then app_remember "$g" "$want"; return 0; fi
    if [ -z "${APP_TOUCHED[$g]:-}" ] && app_keeps "$g" "$cur" "$last"; then
        echo "  $(app_group_title "$g"): ${cur%.desktop} stays (Settings changes it)"
        return 0
    fi
    app_write "$g" "$want" && app_remember "$g" "$want"
    return 0
}

# the dock's first apps (before you pin your own): the terminal, file manager and browser picked
app_dock() {
    local f="$HOME/.config/monolith/settings.json" g o id file icon name entries=()
    [ -f "$f" ] || return 0
    for g in terminal files browser; do
        o="${APP_PICK[$g]:-none}"; [ "$o" = none ] && continue
        id="$(app_desktop_id "$g" "$o")" || continue
        file="$(app_desktop_file "$id")"
        icon="$(sed -n 's/^Icon=//p' "$file" | head -n1)"
        name="$(app_name "$g" "$o")"
        entries+=("${id%.desktop}" "$name" "${icon:-${id%.desktop}}")
    done
    [ ${#entries[@]} -gt 0 ] || return 0
    python3 - "$f" "${entries[@]}" <<'PY' || true
import json, os, sys
path, rest = sys.argv[1], sys.argv[2:]
data = json.load(open(path))
dock = data.get("dock") if isinstance(data.get("dock"), dict) else {}
dock["apps"] = [{"name": rest[i + 1], "comment": "", "desktop_id": rest[i], "icon": rest[i + 2]} for i in range(0, len(rest), 3)]
data["dock"] = dock
tmp = path + ".tmp"
with open(tmp, "w") as f:
    json.dump(data, f, indent=2)
    f.write("\n")
os.replace(tmp, path)
PY
}

# the step, after the packages and the shell: Strata (built or downloaded), then the defaults
install_apps() {
    local project_root="$1" version
    if [ "${APP_PICK[files]:-}" = strata ]; then
        version="$(repo_version "$project_root")"
        if strata_download "$version"; then
            echo -e "  ${C_GREEN:-}Strata:${RESET:-} installed ($version)"
        elif strata_build "$project_root"; then
            echo -e "  ${C_GREEN:-}Strata:${RESET:-} built and installed"
        elif [ -x "$STRATA_BIN" ]; then
            echo -e "  ${C_RED:-}Strata:${RESET:-} couldn't install this version's; the one already there stays"
        else
            # (no file manager at all would leave Mod+E doing nothing: Thunar, as before Strata)
            echo -e "  ${C_RED:-}Strata:${RESET:-} couldn't download or build it; Thunar instead"
            APP_PICK[files]=thunar
            pm_install_pkg thunar >/dev/null 2>&1 || true
        fi
    fi
    if [ "${APP_PICK[files]:-}" = strata ]; then strata_integrate "$project_root"
    elif [ "${APP_PICK[files]:-none}" != none ]; then strata_unservice; fi
    local g
    for g in "${APP_GROUPS[@]}"; do app_apply "$g"; done
    app_dock
    apps_save
    return 0
}

apps_load
