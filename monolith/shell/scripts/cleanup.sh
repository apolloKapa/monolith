#!/bin/sh
# Package cleanup (Settings -> Software): what can go, and cleaning it in a terminal that asks.
#   cleanup.sh status        one line per check that applies here: id<TAB>title<TAB>what it found
#   cleanup.sh run ID        the cleaning itself (run inside a terminal; every step asks first)
# Checks: depclean, distfiles, world (Portage); orphans, pkgcache, aurcache (pacman); orphans,
# pkgcache (dnf); orphans, pkgcache (apt); pkgcache (zypper); flatunused, flatdata (Flatpak).
size() { du -sh "$1" 2>/dev/null | cut -f1; }

# apt or zypper is this system's own (either can be installed on another distro, for containers)
native() {
    for o in emerge pacman dnf; do command -v $o >/dev/null && return 1; done
    case "$1" in
        apt) command -v apt-get >/dev/null && [ -s /var/lib/dpkg/status ] ;;
        *) command -v zypper >/dev/null && ! native apt ;;
    esac
}

status() {
    if command -v emerge >/dev/null; then
        printf 'world\tYour packages (Portage world set)\t%s packages you installed\n' "$(grep -c . /var/lib/portage/world 2>/dev/null)"
        printf 'depclean\tUnneeded dependencies\temerge --depclean lists them and asks\n'
        [ -d /var/cache/distfiles ] && printf 'distfiles\tSource downloads\t%s in /var/cache/distfiles\n' "$(size /var/cache/distfiles)"
    fi
    if command -v pacman >/dev/null; then
        printf 'orphans\tUnneeded dependencies\t%s packages nothing needs\n' "$(pacman -Qdtq 2>/dev/null | grep -c .)"
        printf 'pkgcache\tDownloaded packages\t%s in /var/cache/pacman/pkg\n' "$(size /var/cache/pacman/pkg)"
        for h in yay paru; do
            [ -d "$HOME/.cache/$h" ] && printf 'aurcache\tAUR build folders\t%s in ~/.cache/%s\n' "$(size "$HOME/.cache/$h")" "$h"
        done
    fi
    if command -v dnf >/dev/null && ! command -v pacman >/dev/null && ! command -v emerge >/dev/null; then
        printf 'orphans\tUnneeded dependencies\t%s packages nothing needs\n' "$(dnf -q repoquery --unneeded 2>/dev/null | grep -c .)"
        c=/var/cache/libdnf5; [ -d "$c" ] || c=/var/cache/dnf
        printf 'pkgcache\tDownloaded packages\t%s in %s\n' "$(size "$c")" "$c"
    fi
    if native apt; then
        printf 'orphans\tUnneeded dependencies\t%s packages nothing needs\n' "$(LC_ALL=C apt-get -s autoremove 2>/dev/null | grep -c '^Remv ')"
        printf 'pkgcache\tDownloaded packages\t%s in /var/cache/apt/archives\n' "$(size /var/cache/apt/archives)"
    fi
    # (what zypper calls unneeded has packages people picked in it: not offered)
    native zypper && printf 'pkgcache\tDownloaded packages\t%s in /var/cache/zypp/packages\n' "$(size /var/cache/zypp/packages)"
    if command -v flatpak >/dev/null; then
        printf 'flatunused\tUnused Flatpak runtimes\t%s runtimes installed\n' "$(flatpak list --runtime --columns=application 2>/dev/null | grep -c .)"
        n=0; s=0
        if [ -d "$HOME/.var/app" ]; then
            apps=$(flatpak list --app --columns=application 2>/dev/null)
            for d in "$HOME"/.var/app/*/; do
                [ -d "$d" ] || continue
                id=$(basename "$d")
                printf '%s\n' "$apps" | grep -qx "$id" || n=$((n + 1))
            done
        fi
        printf 'flatdata\tLeftover Flatpak data\t%s folders of apps that are gone\n' "$n"
    fi
}

ask() { printf '\n%s [y/N] ' "$1"; read -r a; [ "$a" = y ] || [ "$a" = Y ]; }

# as root: sudo, else doas, else su (each asks for the password here in the terminal)
root() {
    if command -v sudo >/dev/null; then sudo "$@"
    elif command -v doas >/dev/null; then doas "$@"
    else su -c "$(printf '%s ' "$@")"; fi
}

run() {
    case "$1" in
        world)
            echo "Your world set (packages you asked for). Remove one with:"
            echo "  sudo emerge --ask --deselect <name> && sudo emerge --ask --depclean"
            echo
            if [ -r /var/lib/portage/world ]; then
                # (in columns when they fit, so the list isn't one long strip)
                if command -v column >/dev/null; then sort /var/lib/portage/world | column -c "$(tput cols 2>/dev/null || echo 80)"; else sort /var/lib/portage/world; fi
            else echo "No world file (/var/lib/portage/world)."; fi ;;
        # (emerge lists what would go and asks before it removes anything)
        depclean) root emerge --ask --depclean ;;
        distfiles)
            if command -v eclean-dist >/dev/null; then
                # (what would go is shown first, without root; nothing is deleted until you say so.
                # The downloads of packages you still have installed are kept)
                eclean-dist --deep --pretend
                ask "Delete these source downloads?" && root eclean-dist --deep
            else
                ask "eclean-dist (gentoolkit) isn't installed. Delete everything in /var/cache/distfiles ($(size /var/cache/distfiles))?" && root find /var/cache/distfiles -mindepth 1 -delete
            fi ;;
        orphans)
            if command -v pacman >/dev/null; then
                o=$(pacman -Qdtq)
                if [ -n "$o" ]; then root pacman -Rns $o; else echo "Nothing to remove."; fi
            elif native apt; then root apt-get autoremove
            else root dnf autoremove; fi ;;
        pkgcache)
            if command -v pacman >/dev/null; then
                if command -v paccache >/dev/null; then root paccache -rk2; else root pacman -Sc; fi
            elif native apt; then ask "Delete the downloaded packages?" && root apt-get clean
            elif native zypper; then ask "Delete the downloaded packages?" && root zypper clean
            else ask "Delete the downloaded packages?" && root dnf clean packages; fi ;;
        aurcache)
            found=0
            for h in yay paru; do
                [ -d "$HOME/.cache/$h" ] || continue
                found=1
                ask "Delete ~/.cache/$h ($(size "$HOME/.cache/$h"))?" && rm -rf "$HOME/.cache/$h"
            done
            [ "$found" = 1 ] || echo "Nothing to remove." ;;
        # (flatpak lists them and asks)
        flatunused) flatpak uninstall --unused ;;
        flatdata)
            # (the apps you have couldn't be listed: no folder is taken for a leftover)
            if ! apps=$(flatpak list --app --columns=application); then
                echo "flatpak couldn't list your apps: nothing was touched."
                printf '\nDone. Press Enter to close.'; read -r _
                return
            fi
            found=0
            for d in "$HOME"/.var/app/*/; do
                [ -d "$d" ] || continue
                id=$(basename "$d")
                printf '%s\n' "$apps" | grep -qx "$id" && continue
                found=1
                ask "Delete the data of $id ($(size "$d"))?" && rm -rf "$d"
            done
            [ "$found" = 1 ] || echo "Nothing to remove: every folder in ~/.var/app belongs to an app you have." ;;
        *) echo "No such clean-up: $1" ;;
    esac
    printf '\nDone. Press Enter to close.'; read -r _
}

case "$1" in
    status) status ;;
    run) run "$2" ;;
    *) sed -n '2,6p' "$0" ;;
esac
