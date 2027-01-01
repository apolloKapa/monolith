#!/bin/sh
# Switch the icon pack everywhere: GTK apps (gsettings and settings.ini), Qt apps (qt6ct and
# qt5ct, which the shell uses too) and KDE apps (kdeglobals). Only gsettings was set before,
# so the shell and Qt apps kept the old icons. Qt reads its icon theme once when it starts,
# so the shell then restarts and opens Settings → Appearance again.
#   icon_theme.sh <name> [--no-restart]
name="$1"
[ -n "$name" ] || { echo "usage: icon_theme.sh <name> [--no-restart]" >&2; exit 2; }
here=$(cd "$(dirname "$0")/../.." && pwd)
cfg="${XDG_CONFIG_HOME:-$HOME/.config}"

# your icon settings from before Monolith first changed them, noted once: `monolith remove` puts
# them back. kdeglobals is KDE Plasma's own, so without this Plasma kept Monolith's pack, which
# the uninstaller deletes: no icons on Plasma after it
st="${XDG_STATE_HOME:-$HOME/.local/state}/monolith"
before="$st/icons-before"
ini_get() {   # file section key: its value, or nothing
    [ -f "$1" ] || return 0
    awk -v s="[$2]" -v k="$3" '/^\[.*\]$/ { in_s = ($0 == s); next } in_s && index($0, k "=") == 1 { print substr($0, length(k) + 2); exit }' "$1"
}
if [ ! -f "$before" ] && mkdir -p "$st" 2>/dev/null; then
    {
        printf 'gsettings\t%s\n' "$(gsettings get org.gnome.desktop.interface icon-theme 2>/dev/null | tr -d "'")"
        for q in qt6ct qt5ct; do printf '%s\t%s\n' "$q" "$(ini_get "$cfg/$q/$q.conf" Appearance icon_theme)"; done
        for g in gtk-3.0 gtk-4.0; do printf '%s\t%s\n' "$g" "$(ini_get "$cfg/$g/settings.ini" Settings gtk-icon-theme-name)"; done
        printf 'kdeglobals\t%s\n' "$(ini_get "$cfg/kdeglobals" Icons Theme)"
    } > "$before.new" && mv "$before.new" "$before"
fi

# (and the pack set here last: only places still showing it are put back, never a later choice of yours)
mkdir -p "$st" 2>/dev/null && printf '%s\n' "$name" > "$st/icons-set"

gsettings set org.gnome.desktop.interface icon-theme "$name" 2>/dev/null

# key=value in [section] of an ini file: replaced, added under the section, or a new section
ini_set() {
    file="$1" section="$2" key="$3" value="$4"
    mkdir -p "$(dirname "$file")"
    # (a link, dotfiles kept in a repository: the file it stands for, the link stays)
    [ ! -L "$file" ] || file=$(readlink -f "$file") || return 0
    [ -f "$file" ] || : > "$file"
    awk -v s="[$section]" -v k="$key" -v v="$value" '
        BEGIN { in_s = 0; done = 0 }
        /^\[.*\]$/ { if (in_s && !done) { print k "=" v; done = 1 } in_s = ($0 == s) }
        in_s && index($0, k "=") == 1 { if (!done) { print k "=" v; done = 1 } next }
        { print }
        END { if (!done) { if (!in_s) { if (NR > 0) print ""; print s } print k "=" v } }
    ' "$file" > "$file.tmp.$$" && mv "$file.tmp.$$" "$file"
}

for q in qt6ct qt5ct; do ini_set "$cfg/$q/$q.conf" Appearance icon_theme "$name"; done
for g in gtk-3.0 gtk-4.0; do ini_set "$cfg/$g/settings.ini" Settings gtk-icon-theme-name "$name"; done
ini_set "$cfg/kdeglobals" Icons Theme "$name"

[ "$2" = "--no-restart" ] && exit 0
# (outside of the shell that runs this: it could go down with it before the new one was started)
command -v setsid >/dev/null 2>&1 && exec setsid -f "$here/bin/monolith" restart
exec "$here/bin/monolith" restart
