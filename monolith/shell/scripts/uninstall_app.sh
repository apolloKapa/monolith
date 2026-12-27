#!/bin/sh
# An app uninstalled from the launcher (right-click → Uninstall), run in a terminal (#55).
#   uninstall_app.sh DESKTOP-FILE NAME
# Finds what brought the app in: a Flatpak, a Snap, an AppImage of yours, or the system's package
# manager (pacman, apt, dnf/rpm, zypper, xbps, apk, Portage, pkg, pkg_add). It says what it'll
# remove and asks first. The package manager asks again (its own [Y/n]) and needs your password.
# On NixOS nothing is removed here: it says where the app is set.
file="$1"
name="${2:-this app}"

ask() { printf '\n%s [y/N] ' "$1"; read -r a; [ "$a" = y ] || [ "$a" = Y ]; }
# as root: sudo, else doas, else su (each asks for the password here)
root() {
    if command -v sudo >/dev/null; then sudo "$@"
    elif command -v doas >/dev/null; then doas "$@"
    else su -c "$(printf "'%s' " "$@")"; fi
}
done_wait() { printf '\nPress Enter to close.'; read -r _; exit "${1:-0}"; }

[ -f "$file" ] || { echo "Can't find the app's launcher file: $file"; done_wait 1; }
real=$(readlink -f "$file" 2>/dev/null || echo "$file")
base=$(basename "$file" .desktop)
echo "Uninstall $name"
echo "($real)"

# a Flatpak (its launcher is in a flatpak exports folder, which is a link into the app's own folder: that
# end of it was looked at alone, and no Flatpak was ever known as one)
case "$real" in
    */flatpak/exports/share/applications/* | */flatpak/app/*/export/share/applications/*)
        scope=--system
        case "$real" in "$HOME"/*) scope=--user ;; esac
        echo "It's a Flatpak: $base"
        ask "Uninstall it?" || done_wait 0
        if [ "$scope" = --user ]; then flatpak uninstall --user "$base"; else flatpak uninstall --system "$base"; fi
        done_wait $? ;;
    /var/lib/snapd/desktop/applications/*)
        snap=${base%%_*}
        echo "It's a Snap: $snap"
        ask "Uninstall it?" || done_wait 0
        root snap remove "$snap"
        done_wait $? ;;
esac

# an AppImage of yours: the launcher starts a .AppImage file in your home
exe=$(sed -n 's/^Exec=//p' "$real" | head -n 1)
# (in quotes: its path may have spaces)
img=$(printf '%s\n' "$exe" | sed -n 's/^[^"]*"\([^"]*\.[Aa]pp[Ii]mage\)".*/\1/p' | head -n 1)
[ -n "$img" ] || img=$(printf '%s\n' "$exe" | grep -o '[^" ]*\.[Aa]pp[Ii]mage' | head -n 1)
case "$img" in
    "$HOME"/*)
        echo "It's an AppImage: $img"
        ask "Delete the AppImage and its launcher?" || done_wait 0
        rm -f -- "$img" && rm -f -- "$file" && echo "Removed."
        done_wait $? ;;
esac

# the system's package manager: which package owns the launcher file
pkg=""
if [ -f /etc/NIXOS ] || command -v nixos-rebuild >/dev/null 2>&1; then
    echo
    echo "On NixOS apps come from your configuration: take it out of"
    echo "environment.systemPackages (or home.packages) and rebuild."
    done_wait 0
# (each only when it knows the app: with dpkg or pacman there too, as a tool, the system's own was never asked)
elif command -v pacman >/dev/null 2>&1 && pkg=$(pacman -Qoq "$real" 2>/dev/null | head -n 1) && [ -n "$pkg" ]; then
    echo "Package: $pkg (pacman)"; ask "Uninstall it and what only it needed?" || done_wait 0; root pacman -Rns "$pkg"; done_wait $?
elif command -v dpkg >/dev/null 2>&1 && pkg=$(dpkg -S "$real" 2>/dev/null | head -n 1 | cut -d: -f1) && [ -n "$pkg" ]; then
    echo "Package: $pkg (apt)"; ask "Uninstall it?" || done_wait 0; root apt remove "$pkg"; done_wait $?
elif command -v rpm >/dev/null 2>&1 && pkg=$(rpm -qf --qf '%{NAME}\n' "$real" 2>/dev/null | head -n 1) && [ -n "$pkg" ]; then
    echo "Package: $pkg (rpm)"
    ask "Uninstall it?" || done_wait 0
    if command -v dnf >/dev/null 2>&1; then root dnf remove "$pkg"
    elif command -v zypper >/dev/null 2>&1; then root zypper remove "$pkg"
    else root rpm -e "$pkg"; fi
    done_wait $?
elif command -v xbps-query >/dev/null 2>&1; then
    pkg=$(xbps-query -o "$real" 2>/dev/null | head -n 1 | cut -d: -f1)
    pkg=${pkg%-*}
    [ -n "$pkg" ] && { echo "Package: $pkg (xbps)"; ask "Uninstall it and what only it needed?" || done_wait 0; root xbps-remove -R "$pkg"; done_wait $?; }
elif command -v apk >/dev/null 2>&1; then
    pkg=$(apk info --who-owns "$real" 2>/dev/null | sed -n 's/.* is owned by //p' | head -n 1)
    pkg=$(printf '%s' "$pkg" | sed 's/-[0-9][^-]*-r[0-9]*$//')
    [ -n "$pkg" ] && { echo "Package: $pkg (apk)"; ask "Uninstall it?" || done_wait 0; root apk del "$pkg"; done_wait $?; }
elif command -v emerge >/dev/null 2>&1; then
    if command -v qfile >/dev/null 2>&1; then pkg=$(qfile -qC "$real" 2>/dev/null | head -n 1)
    else pkg=$(grep -l " $real " /var/db/pkg/*/*/CONTENTS 2>/dev/null | head -n 1 | awk -F/ '{print $5"/"$6}'); fi
    pkg=$(printf '%s' "$pkg" | sed 's/-[0-9].*$//')
    [ -n "$pkg" ] && {
        echo "Package: $pkg (Portage)"
        ask "Take it out of your world set and remove it?" || done_wait 0
        root emerge --deselect "$pkg" && root emerge --ask --depclean "$pkg"
        done_wait $?
    }
elif command -v pkg >/dev/null 2>&1 && [ "$(uname)" = FreeBSD ]; then
    pkg=$(pkg which -q "$real" 2>/dev/null | head -n 1)
    [ -n "$pkg" ] && { echo "Package: $pkg (pkg)"; ask "Uninstall it?" || done_wait 0; root pkg delete "$pkg"; done_wait $?; }
elif command -v pkg_info >/dev/null 2>&1; then
    pkg=$(pkg_info -E "$real" 2>/dev/null | awk 'NF==1 {print; exit}')
    [ -n "$pkg" ] && { echo "Package: $pkg (pkg_add)"; ask "Uninstall it?" || done_wait 0; root pkg_delete "$pkg"; done_wait $?; }
fi

# nothing owns it: a launcher someone made by hand (or a program installed without a package)
echo
echo "No package manager installed this app, so there's nothing to uninstall that way."
case "$real" in
    "$HOME"/*)
        ask "Remove only its launcher entry ($real)?" || done_wait 0
        rm -f -- "$real" && echo "Removed."
        done_wait $? ;;
esac
done_wait 1
