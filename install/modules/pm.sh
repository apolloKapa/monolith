#!/usr/bin/env bash
# Package manager backend: Arch and Arch-based distros (pacman + yay/paru), Gentoo and Gentoo-based
# distros (Portage, everything built from source; see pm/portage.sh), Fedora and Fedora-based
# distros (dnf; see pm/dnf.sh), openSUSE Tumbleweed and Slowroll (zypper; see pm/zypper.sh),
# Debian 13 and newer (apt; see pm/apt.sh), Void Linux (xbps, glibc or musl; see pm/xbps.sh), Alpine
# Linux and Chimera Linux (apk; see pm/apk.sh), OpenBSD (pkg_add; see pm/pkg.sh) or FreeBSD (pkg;
# see pm/fbsd.sh).

PM_MODULES_DIR="$(dirname "$(realpath "${BASH_SOURCE[0]}")")/pm"
# which distro: /etc/os-release, else /usr/lib/os-release (where the standard says to look next;
# Artix's filesystem package ships only that one)
OS_RELEASE=/etc/os-release
[ -f "$OS_RELEASE" ] || OS_RELEASE=/usr/lib/os-release
# (pm_detect is install.sh's: it needs it before the rest of the installer is downloaded. `monolith
# new wm` reads it from there)
declare -f pm_detect >/dev/null || eval "$(sed -n '/^pm_detect() {/,/^}/p' "$(dirname "$(dirname "$PM_MODULES_DIR")")/install.sh")"
if ! pm_detect; then printf '\e[31m[ ERROR ]\e[0m %s\n' "$PM_WHY" >&2; exit 1; fi

# (when the installer ends, whichever way: ui.sh's and install.sh's exit traps)
pm_cleanup() {
    if declare -f sway_swap_end >/dev/null; then sway_swap_end; fi
    if declare -f pm_backend_cleanup >/dev/null; then pm_backend_cleanup; fi
}

# a system without glibc: the release's programs (built on it) don't run there, they're built here
pm_musl() { case "$PM_NAME" in apk) return 0 ;; xbps) xbps_musl ;; *) return 1 ;; esac; }

# a Flathub app (its id), for you alone. When that fails it isn't installed for every account on the
# PC instead: that's yours to say, and how is said
pm_flatpak_user() {
    local id="$1" run=()
    # (it needs a session D-Bus, which an install from a plain console or over ssh hasn't: one of its own)
    if [ -z "${DBUS_SESSION_BUS_ADDRESS:-}" ] && [ ! -S "${XDG_RUNTIME_DIR:-/run/user/$(id -u)}/bus" ] \
        && command -v dbus-run-session >/dev/null; then run=(dbus-run-session --); fi
    "${run[@]}" flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo \
        && "${run[@]}" flatpak install --user -y --noninteractive flathub "$id" && return 0
    install_warn "$(T "{}, from Flathub, couldn't be installed for you (Flatpak's own error is in the install log). It isn't put on the PC for every account by itself; to do that: sudo flatpak install --system {}" "$id" "https://dl.flathub.org/repo/appstream/$id.flatpakref")"
    return 1
}

PM_EXTRA_PKGS=()
PM_SDDM_EXTRA_PKGS=()
# (the login screen on Wayland to start with (weston, or kwin where it's there); FreeBSD's is on X11,
# its own module says so)
PM_SDDM_WAYLAND_DEFAULT=true

source "$PM_MODULES_DIR/$PM_NAME.sh"
