#!/bin/sh
# Package cleanup (Settings -> Software): what can go, and cleaning it in a terminal that asks.
#   cleanup.sh status        the checks that apply here, then each one's answer as it comes, a line
#                            each: id<TAB>title<TAB>state<TAB>what<TAB>what its {} stand for…
#                            (state: look being looked at, some, none, list only a list)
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

# the bytes in the files of a folder whose names fit (KiB counted, shown as du does): held DIR NAME…
held() {
    d=$1; shift
    [ -d "$d" ] || { echo 0; return; }
    for n in "$@"; do find "$d" -type f -name "$n" -exec du -k {} + 2>/dev/null; done |
        awk '{ n += $1 } END { if (n < 1) print 0; else if (n < 1024) printf "%dK\n", n; else if (n < 1048576) printf "%.1fM\n", n / 1024; else printf "%.1fG\n", n / 1048576 }'
}

# one check's line: say ID TITLE STATE WHAT ARG…  (STATE: look = being looked at, some, none, list)
say() { id=$1; shift; printf '%s' "$id"; printf '\t%s' "$@"; printf '\n'; }
# …with a number or a size: nothing to clean when it's 0 or empty
found() {
    case "$4" in ''|0|0B|0K) say "$1" "$2" none ;; *) n=$1; t=$2; shift 2; say "$n" "$t" some "$@" ;; esac
}

# (what's there is said first, all of it, so the list stands at once and nothing moves; then each
# one's answer, as it comes: only what the cleaning would really take away is counted)
status() {
    world='Your packages (Portage world set)'; deps='Unneeded dependencies'; src='Source downloads'
    pkgs='Downloaded packages'; aur='AUR build folders'; run='Unused Flatpak runtimes'; data='Leftover Flatpak data'
    here=''
    if command -v emerge >/dev/null; then
        here=portage
        say world "$world" look; say depclean "$deps" look
        [ -d /var/cache/distfiles ] && say distfiles "$src" look
    fi
    if command -v pacman >/dev/null; then
        here="$here pacman"
        say orphans "$deps" look; say pkgcache "$pkgs" look
        { [ -d "$HOME/.cache/yay" ] || [ -d "$HOME/.cache/paru" ]; } && say aurcache "$aur" look
    elif [ -z "$here" ] && command -v dnf >/dev/null; then
        here=dnf; say orphans "$deps" look; say pkgcache "$pkgs" look
    elif native apt; then
        here=apt; say orphans "$deps" look; say pkgcache "$pkgs" look
    elif native zypper; then
        here=zypper; say pkgcache "$pkgs" look
    fi
    command -v flatpak >/dev/null && { say flatunused "$run" look; say flatdata "$data" look; }

    case "$here" in *portage*)
        say world "$world" list '{} packages you installed' "$(grep -c . /var/lib/portage/world 2>/dev/null)"
        if [ -d /var/cache/distfiles ]; then
            if command -v eclean-dist >/dev/null; then
                # (the downloads of packages you still have installed stay: not counted)
                n=$(LC_ALL=C NOCOLOR=true eclean-dist --deep --pretend 2>/dev/null | sed 's/\x1b\[[0-9;]*m//g' | sed -n 's/^ *\[* *\([0-9.,]* *[KMGTB]*\) *\]* *Total space from.*/\1/p' | tail -n 1 | tr -d " ")
            else n=$(held /var/cache/distfiles '*'); fi
            found distfiles "$src" '{} in {}' "$n" /var/cache/distfiles
        fi
        # (emerge works it out, a few seconds; nothing is removed)
        n=$(LC_ALL=C NOCOLOR=true nice emerge --pretend --depclean 2>/dev/null </dev/null | sed -n 's/^Number to remove: *\([0-9]*\).*/\1/p')
        # (emerge couldn't say: Clean… shows why)
        if [ -n "$n" ]; then found depclean "$deps" '{} packages nothing needs' "$n"; else say depclean "$deps" some 'emerge --depclean lists them and asks'; fi ;;
    esac
    case "$here" in
        *pacman*)
            found orphans "$deps" '{} packages nothing needs' "$(pacman -Qdtq 2>/dev/null | grep -c .)"
            c=/var/cache/pacman/pkg
            # (paccache keeps the last two of each: only what it would take)
            if command -v paccache >/dev/null; then n=$(LC_ALL=C paccache -dk2 --nocolor 2>/dev/null | sed -n 's/.*disk space saved: *\([0-9.]*\) *\([KMGT]*\).*/\1\2/p'); else n=$(held "$c" '*.pkg.tar*'); fi
            found pkgcache "$pkgs" '{} in {}' "$n" "$c"
            y=$HOME/.cache/yay; q=$HOME/.cache/paru
            if [ -d "$y" ] && [ -d "$q" ]; then found aurcache "$aur" '{} in {}' "$(du -shc "$y" "$q" 2>/dev/null | tail -n 1 | cut -f1)" '~/.cache/yay, ~/.cache/paru'
            elif [ -d "$y" ]; then found aurcache "$aur" '{} in {}' "$(size "$y")" '~/.cache/yay'
            elif [ -d "$q" ]; then found aurcache "$aur" '{} in {}' "$(size "$q")" '~/.cache/paru'; fi ;;
        dnf)
            c=/var/cache/libdnf5; [ -d "$c" ] || c=/var/cache/dnf
            # (its lists of packages stay there: the packages alone)
            found pkgcache "$pkgs" '{} in {}' "$(held "$c" '*.rpm')" "$c"
            found orphans "$deps" '{} packages nothing needs' "$(dnf -q repoquery --unneeded 2>/dev/null | grep -c .)" ;;
        apt)
            found pkgcache "$pkgs" '{} in {}' "$(held /var/cache/apt/archives '*.deb')" /var/cache/apt/archives
            found orphans "$deps" '{} packages nothing needs' "$(LC_ALL=C apt-get -s autoremove 2>/dev/null | grep -c '^Remv ')" ;;
        # (what zypper calls unneeded has packages people picked in it: not offered)
        zypper) found pkgcache "$pkgs" '{} in {}' "$(held /var/cache/zypp/packages '*.rpm')" /var/cache/zypp/packages ;;
    esac
    if command -v flatpak >/dev/null; then
        # (flatpak says what it would remove and asks; with nobody to ask it takes that for a no)
        n=$(LC_ALL=C flatpak uninstall --unused 2>/dev/null </dev/null | grep -cE '^ *[0-9]+\.[[:space:]]')
        found flatunused "$run" '{} runtimes no app uses' "$n"
        n=0
        if [ -d "$HOME/.var/app" ] && apps=$(flatpak list --app --columns=application 2>/dev/null); then
            for d in "$HOME"/.var/app/*/; do
                [ -d "$d" ] || continue
                id=$(basename "$d")
                printf '%s\n' "$apps" | grep -qx "$id" || n=$((n + 1))
            done
        fi
        found flatdata "$data" '{} folders of apps that are gone' "$n"
    fi
    return 0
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
