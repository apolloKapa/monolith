#!/usr/bin/env bash
# Package manager backend: Arch and Arch-based distros (pacman + yay/paru), Gentoo and Gentoo-based
# distros (Portage, everything built from source; see pm/portage.sh), Fedora and Fedora-based
# distros (dnf; see pm/dnf.sh), Void Linux (xbps, glibc or musl; see pm/xbps.sh), Alpine
# Linux and Chimera Linux (apk; see pm/apk.sh), OpenBSD (pkg_add; see pm/pkg.sh) or FreeBSD (pkg;
# see pm/fbsd.sh).

PM_MODULES_DIR="$(dirname "$(realpath "${BASH_SOURCE[0]}")")/pm"
# which distro: /etc/os-release, else /usr/lib/os-release (where the standard says to look next;
# Artix's filesystem package ships only that one)
OS_RELEASE=/etc/os-release
[ -f "$OS_RELEASE" ] || OS_RELEASE=/usr/lib/os-release
if [ "$(uname -s)" = OpenBSD ]; then
    PM_NAME="pkg"
elif [ "$(uname -s)" = FreeBSD ]; then
    PM_NAME="fbsd"
elif command -v pacman &>/dev/null; then
    PM_NAME="pacman"
elif command -v emerge &>/dev/null; then
    PM_NAME="portage"
elif command -v dnf &>/dev/null && command -v rpm &>/dev/null; then
    PM_NAME="dnf"
elif command -v xbps-install &>/dev/null; then
    PM_NAME="xbps"
elif command -v apk &>/dev/null && { [ -f /etc/alpine-release ] || grep -qsxE 'ID="?chimera"?' "$OS_RELEASE"; }; then
    PM_NAME="apk"
else
    PM_NAME="pacman"
fi

PM_EXTRA_PKGS=()
PM_SDDM_EXTRA_PKGS=()
# (the login screen on Wayland to start with (weston, or kwin where it's there); FreeBSD's is on X11,
# its own module says so)
PM_SDDM_WAYLAND_DEFAULT=true

source "$PM_MODULES_DIR/$PM_NAME.sh"
