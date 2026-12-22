#!/usr/bin/env bash

PM_BOOTSTRAP_TOOLS=(fzf jq curl git pciutils unzip fontconfig base-devel python)   # (python: the full-screen installer, tui.py)

# Artix: a service's start script is a package of its own, one for each init (networkmanager-openrc,
# sddm-runit, bluez-dinit...): without it the service can't be switched on (no login screen at
# boot, no network menu)
pm_service_pkgs() {
    grep -qsE '^ID(_LIKE)?="?[^"]*\bartix\b' "${OS_RELEASE:-/etc/os-release}" || return 0
    local init p
    init=$(detect_init_system)
    case "$init" in openrc | runit | dinit | s6) ;; *) return 0 ;; esac
    for p in "$@"; do echo "$p-$init"; done
}

# Nothing Monolith installs needs an extra repository, so pacman.conf is left alone (it used to
# switch multilib on for Steam, which isn't part of the install any more).
# Artix: some of what Monolith uses is only in Arch Linux's [extra] repository (matugen, which the
# colours come from; songrec, wmctrl, Mission Center), which Artix leaves out. Artix's own way to
# have it: its artix-archlinux-support package (Arch's mirror list and keys) and an [extra]
# section after Artix's repositories (wiki.artixlinux.org, "Repositories")
pm_prepare_repos() {
    grep -qsE '^ID(_LIKE)?="?[^"]*\bartix\b' "${OS_RELEASE:-/etc/os-release}" || return 0
    # (there, listing packages, and Arch's keys known: nothing to do. The section alone isn't enough:
    # a setup that stopped halfway left it there, and was never finished)
    _pm_extra_works && ! _pm_arch_keys_lacking && return 0
    echo -e "\n\e[36m[ INFO ]\e[0m Artix: adding Arch Linux's [extra] repository (artix-archlinux-support): matugen, songrec, wmctrl and Mission Center are only there"
    local why=""
    if ! { sudo pacman -S --noconfirm --needed artix-archlinux-support 2>/dev/null \
            || sudo pacman -Sy --noconfirm --needed artix-archlinux-support; }; then
        why="artix-archlinux-support couldn't be installed"
    elif [ ! -s /etc/pacman.d/mirrorlist-arch ]; then why="/etc/pacman.d/mirrorlist-arch isn't there"
    elif ! sudo pacman-key --populate archlinux >/dev/null; then why="Arch Linux's keys couldn't be added (pacman-key --populate archlinux)"
    else _pm_extra_add || why="its package list couldn't be downloaded"; fi
    [ -z "$why" ] && return 0
    install_warn "$(T "Arch Linux's [extra] repository couldn't be set up: {}. matugen and a few other packages come from it; the installer tries again next time." "$why")"
}
_pm_extra_works() { [ -n "$(pacman -Slq extra 2>/dev/null | head -n 1)" ]; }
# (Arch's master keys not in pacman's keyring; a keyring that can't be read isn't taken for one without them)
_pm_arch_keys_lacking() {
    local keys
    keys="$(pacman-key --list-keys 2>/dev/null)" && [ -n "$keys" ] && ! grep -q 'master-key\.archlinux\.org' <<< "$keys"
}
# the [extra] section, when there's none yet, and its package list (for the overview to find those
# packages; the full upgrade follows). A section added here that doesn't work is taken out again: with
# it pacman fails on every refresh
_pm_extra_add() {
    local added=false conf=/etc/pacman.conf
    if ! grep -qE '^[[:space:]]*\[extra\]' "$conf" 2>/dev/null; then
        sudo cp -p "$conf" "$conf.monolith-before" || return 1
        added=true
        printf '\n# Added by the Monolith installer: Arch Linux packages Artix has no own of (artix-archlinux-support)\n[extra]\nInclude = /etc/pacman.d/mirrorlist-arch\n' \
            | sudo tee -a "$conf" >/dev/null
    fi
    if sudo pacman -Sy >/dev/null && _pm_extra_works; then
        [ "$added" = true ] && sudo rm -f "$conf.monolith-before"
        return 0
    fi
    [ "$added" = true ] && sudo mv -f "$conf.monolith-before" "$conf"
    return 1
}

# A mirror can list a package and still not serve it. CachyOS's cdn77 mirror answers 404 for
# every file with a "+" in its name (qt5-base-5.15.19+kde+r97-1.1...), so each of those printed
# "error: failed retrieving file ... The requested URL returned error: 404" before pacman got it
# from the next mirror, once per package the installer installed. So before a download the
# mirrors are asked whether they have the files pacman is about to fetch, and one that doesn't
# is left out for the rest of this run, through a copy of pacman.conf without it. The system's
# pacman.conf and mirrorlists stay as they are.
PM_CONF=""
PM_CONF_NEW=""
PM_CONF_ARGS=()
PM_BAD_MIRRORS=()

# (when the installer ends, whichever way: its own copy of pacman.conf goes)
pm_backend_cleanup() {
    [ -n "$PM_CONF" ] && rm -f "$PM_CONF"
    [ -n "$PM_CONF_NEW" ] && rm -f "$PM_CONF_NEW"
    PM_CONF=""; PM_CONF_NEW=""; PM_CONF_ARGS=()
}

_pm_pacman() {
    sudo pacman "${PM_CONF_ARGS[@]}" "$@"
}

# pacman.conf with its Include files written out in place, without the mirrors in PM_BAD_MIRRORS.
# 1 when one of them can't be read: a repository may be in it
_pm_emit_conf() {
    local file="$1" depth="$2" line path inc bad found
    while IFS= read -r line || [ -n "$line" ]; do
        if [ "$depth" -lt 4 ] && [[ "$line" =~ ^[[:space:]]*Include[[:space:]]*=[[:space:]]*(.*[^[:space:]]) ]]; then
            path="${BASH_REMATCH[1]}"; found=false
            while IFS= read -r inc; do
                { [ -f "$inc" ] && [ -r "$inc" ] && _pm_emit_conf "$inc" $((depth + 1)); } || return 1
                found=true
            done < <(compgen -G "$path")
            # (a pattern, *.conf, in a folder that can be looked into: nothing there is fine)
            [ "$found" = true ] || { [[ "$path" == *[*?[]* ]] && [ -r "${path%/*}" ] && [ -x "${path%/*}" ]; } || return 1
            continue
        fi
        if [[ "$line" =~ ^[[:space:]]*Server[[:space:]]*=[[:space:]]*[a-z]+://([^/[:space:]]+) ]]; then
            for bad in "${PM_BAD_MIRRORS[@]}"; do
                [ "$bad" = "${BASH_REMATCH[1]}" ] && continue 2
            done
        fi
        printf '%s\n' "$line" || return 1
    done < "$file"
}

# a copy of pacman.conf ($1) that can stand in for the system's: pacman reads it, it has the same
# repositories, and each still has a mirror
_pm_conf_good() {
    local conf="$1" repo was now
    was="$(pacman-conf --repo-list 2>/dev/null)" && now="$(pacman-conf --config "$conf" --repo-list 2>/dev/null)" || return 1
    [ -n "$now" ] && [ "$was" = "$now" ] || return 1
    while IFS= read -r repo; do
        [ -n "$(pacman-conf --config "$conf" --repo="$repo" Server 2>/dev/null)" ] || return 1
    done <<< "$now"
}

# leave this mirror out from now on; refused (and nothing changes) if that would leave a
# repository with no mirror at all, or the copy of pacman.conf without it isn't sound
_pm_drop_mirror() {
    local before=("${PM_BAD_MIRRORS[@]}")
    PM_BAD_MIRRORS+=("$1")
    PM_CONF_NEW="$(mktemp "${TMPDIR:-/tmp}/monolith-pacman.XXXXXX")" || PM_CONF_NEW=""
    if [ -n "$PM_CONF_NEW" ] && _pm_emit_conf /etc/pacman.conf 0 > "$PM_CONF_NEW" 2>/dev/null \
        && chmod 644 "$PM_CONF_NEW" && _pm_conf_good "$PM_CONF_NEW"; then
        [ -n "$PM_CONF" ] && rm -f "$PM_CONF"
        PM_CONF="$PM_CONF_NEW"; PM_CONF_NEW=""
        PM_CONF_ARGS=(--config "$PM_CONF")
        return 0
    fi
    [ -n "$PM_CONF_NEW" ] && rm -f "$PM_CONF_NEW"
    PM_CONF_NEW=""
    PM_BAD_MIRRORS=("${before[@]}")
    return 1
}

# the mirrors that say "no such file" (404) for what this pacman operation would download
_pm_mirrors_missing() {
    local urls=() url host
    while IFS= read -r url; do
        [[ "$url" == http://* || "$url" == https://* ]] && urls+=("$url")
    done < <(pacman "${PM_CONF_ARGS[@]}" "$@" --print --print-format '%l' 2>/dev/null)
    [ ${#urls[@]} -gt 0 ] || return 0

    # one HEAD request per file, sixteen at a time; a mirror is only blamed when it also answers
    # 404 to a real download of the file's first byte. Every file it said 404 for is asked again: the
    # first being there after all says nothing of the others (a server that ignores the byte range
    # isn't downloaded from: --max-filesize)
    local maybe=() seen=" "
    while IFS= read -r url; do maybe+=("$url"); done < <(_pm_urls_404 -I -- "${urls[@]}")
    [ ${#maybe[@]} -gt 0 ] || return 0
    while IFS= read -r url; do
        host="${url#*://}"; host="${host%%/*}"
        [[ "$seen" == *" $host "* ]] && continue
        seen+="$host "
        printf '%s\n' "$host"
    done < <(_pm_urls_404 -r 0-0 --max-filesize 65536 -- "${maybe[@]}")
}
# the ones of these addresses that answer 404: _pm_urls_404 <curl's options> -- <addresses>
_pm_urls_404() {
    local opts=() code num
    while [ "$1" != -- ]; do opts+=("$1"); shift; done
    shift
    local urls=("$@")
    while read -r code num; do
        [ "$code" = "404" ] && [[ "$num" =~ ^[0-9]+$ ]] && printf '%s\n' "${urls[$num]}"
    done < <(printf 'url = "%s"\noutput = "/dev/null"\n' "${urls[@]}" \
        | curl -s -g -L -Z --parallel-max 16 --connect-timeout 5 -m 15 "${opts[@]}" \
            -w '%{http_code} %{urlnum}\n' -K - 2>/dev/null)
}

# pm_check_mirrors <pacman operation>, e.g. -S --needed foo bar, or -Su
pm_check_mirrors() {
    command -v curl &>/dev/null && command -v pacman-conf &>/dev/null || return 0
    local hosts=() host round seen=" " dropped
    for round in 1 2 3 4; do
        mapfile -t hosts < <(_pm_mirrors_missing "$@")
        dropped=false
        for host in "${hosts[@]}"; do
            [[ "$seen" == *" $host "* ]] && continue
            seen+="$host "
            # (refused, a repository has no other: it stays, for this operation; the others are still
            # looked at)
            _pm_drop_mirror "$host" || continue
            dropped=true
            echo -e "\e[36m[ INFO ]\e[0m $(t "installer.deps.mirror_skipped" "mirror=$host")"
        done
        [ "$dropped" = true ] || return 0
    done
    return 0
}

# refresh the package lists ($1: -Sy, or -Syy to fetch them again from scratch), then upgrade
# the system and install the rest of the arguments. Refreshing and upgrading are two commands
# only so the mirrors can be checked in between, with the new lists; they always run together,
# because new lists without the upgrade (-Sy then -S) is the partial upgrade Arch warns can
# break the system.
_pm_sync_upgrade() {
    local refresh="$1"
    shift
    _pm_pacman "$refresh" || return 1
    pm_check_mirrors -Su "$@"
    _pm_pacman -Su --noconfirm "$@"
}

# The package lists are refreshed and the system brought up to date once per run, before
# anything is installed: installing from stale lists asks the mirrors for versions they no
# longer have. When the upgrade fails nothing is installed (1, and said on the finish page): new
# packages on a system that isn't upgraded are Arch's partial upgrade, which can break it.
PM_SYNCED=false
PM_SYNC_FAILED=false
pm_sync() {
    local refresh="${1:--Sy}" err why
    [ "$PM_SYNCED" = true ] && return 0
    [ "$PM_SYNC_FAILED" = true ] && return 1
    echo -e "\n\e[36m[ INFO ]\e[0m $(t "installer.deps.syncing" "cmd=pacman ${refresh}u")"
    _pm_sync_upgrade "$refresh" && { PM_SYNCED=true; return 0; }
    echo -e "\e[33m[ WARN ]\e[0m the system upgrade failed: fetching the package lists again and retrying"
    _pm_pacman -Syy || echo -e "\e[33m[ WARN ]\e[0m some package lists couldn't be fetched: going by the ones here"
    # (upgraded to whatever lists there are now, the system matches them: safe to install from)
    err="$(mktemp "${TMPDIR:-/tmp}/monolith-pacman.XXXXXX")" || err=/dev/null
    pm_check_mirrors -Su
    if _pm_pacman -Su --noconfirm 2> "$err"; then PM_SYNCED=true; else PM_SYNC_FAILED=true; fi
    cat "$err" >&2
    why="$(sed '/^[[:space:]]*$/d' "$err" | tail -n 1)"
    [ "$err" = /dev/null ] || rm -f "$err"
    [ "$PM_SYNCED" = true ] && return 0
    install_warn "$(T "The system upgrade failed ({}), so no packages were installed: new ones on a system that isn't upgraded can break it. Run sudo pacman -Syu, sort out what it says, then run the installer again." "${why:-pacman -Syu}")"
    return 1
}

# Called once with everything that's about to be installed: the mirrors are checked for all of
# it in one go (the packages are then installed one at a time).
pm_prepare_downloads() {
    pm_sync || return 0
    local repo_pkgs=()
    mapfile -t repo_pkgs < <(pacman "${PM_CONF_ARGS[@]}" -Slq 2>/dev/null | grep -Fxf <(printf '%s\n' "$@") | sort -u)
    [ ${#repo_pkgs[@]} -gt 0 ] || return 0
    pm_check_mirrors -S --needed "${repo_pkgs[@]}"
}

# a repo package; a download failing (a mirror behind or ahead of the lists) gets the lists
# fetched again from scratch and one more try, upgrading in the same step
pm_pacman_install() {
    pm_sync || return 1
    _pm_pacman -S --noconfirm --needed "$@" && return 0
    echo -e "\e[33m[ WARN ]\e[0m pacman couldn't get everything: fetching the package lists again and retrying"
    _pm_sync_upgrade -Syy --needed "$@" && return 0
    # (new lists, and neither the package nor the upgrade went in: the system is upgraded to them
    # before the next package)
    PM_SYNCED=false
    return 1
}

pm_bootstrap_install() {
    _pm_sync_upgrade -Sy --needed "$@" && PM_SYNCED=true && return 0
    _pm_sync_upgrade -Syy --needed "$@" && PM_SYNCED=true
}

# yay, for the AUR's packages, when neither it nor paru is here (tried once per run)
PM_AUR_TRIED=false
_pm_aur_here() { command -v yay &>/dev/null || command -v paru &>/dev/null; }
pm_bootstrap_helper() {
    _pm_aur_here && return 0
    [ "$PM_AUR_TRIED" = true ] && return 1
    PM_AUR_TRIED=true
    local cache_build="${XDG_CACHE_HOME:-"$HOME/.cache"}/monolith-yay-bin" why=""
    rm -rf "$cache_build"
    mkdir -p "$cache_build"
    if ! git clone https://aur.archlinux.org/yay-bin.git "$cache_build"; then why="aur.archlinux.org/yay-bin.git couldn't be downloaded"
    elif ! (cd "$cache_build" && makepkg -si --noconfirm); then why="makepkg failed"
    elif ! _pm_aur_here; then why="yay isn't there after its install"; fi
    rm -rf "$cache_build"
    [ -z "$why" ] && return 0
    install_warn "$(T "yay, which installs packages from the AUR, couldn't be set up: {}. Packages that are only in the AUR are left out." "$why")"
    return 1
}

pm_full_upgrade() {
    PM_SYNCED=false
    pm_sync -Syy
}

# (pacman -T: 0 nothing missing, 127 with the missing ones listed. Anything else is a failed check,
# not "all there": every package counts as missing then, pacman's error is shown, and 1)
pm_missing_pkgs() {
    local out rc
    out="$(pacman -T "$@" 2>/dev/null)"; rc=$?
    if [ $rc -eq 0 ] || { [ $rc -eq 127 ] && [ -n "$out" ]; }; then
        [ -z "$out" ] || printf '%s\n' "$out"
        return 0
    fi
    pacman -T "$@" >/dev/null
    printf '%s\n' "$@"
    return 1
}

# is the package in the repos (not the AUR)?
pm_has_pkg() {
    pacman -Si "$1" &>/dev/null
}

pm_is_installed() {
    pacman -Q "$1" &>/dev/null
}

# QAdwaitaDecorations (Desktop mode's Adwaita-like title bars on Qt apps): the Qt 6 plugin built
# here, alone. The AUR's recipe builds the Qt 5 one with it, which needs qt5-wayland-decorations,
# and that conflicts with Arch's qt5-wayland: yay stopped there ("conflicting dependencies") on
# most systems. Same source and commit; a name of its own (it provides qadwaitadecorations-qt6), so
# yay never tries to update it from the AUR's recipe
_pm_build_qadwaita() {
    local safe_jobs="$1"
    local build="${XDG_CACHE_HOME:-"$HOME/.cache"}/monolith-qadwaitadecorations"
    rm -rf "$build" && mkdir -p "$build" || return 1
    cat > "$build/PKGBUILD" <<'PKG'
# built by Monolith's installer: only the Qt 6 half of the AUR's qadwaitadecorations
pkgname=monolith-qadwaitadecorations-qt6
pkgver=0.1.7
pkgrel=1
_commit=22a97da98a8d91021c63600250711adf4ccf11d7
pkgdesc='Qt6 decoration plugin implementing Adwaita-like client-side decorations'
arch=('x86_64' 'x86_64_v3' 'aarch64')
url='https://github.com/FedoraQt/QAdwaitaDecorations'
license=('LGPL-2.1-or-later')
depends=(qt6-base qt6-wayland qt6-svg)
makedepends=(cmake git make)
options=('!debug')
provides=(qadwaitadecorations-qt6)
conflicts=(qadwaitadecorations-qt6)
source=("git+https://github.com/FedoraQt/QAdwaitaDecorations.git#commit=$_commit")
sha256sums=('dab1d24a75ab1efb09153575347db39894b44af8ae80d622e9e2c5f0a36a4b3f')

build() {
  cmake -B build -S QAdwaitaDecorations -DCMAKE_INSTALL_PREFIX=/usr -DUSE_QT6=true
  make -C build
}

package() {
  DESTDIR="$pkgdir" make -C build install
}
PKG
    # (makepkg never asks for root itself: its -s / -i ran their own sudo, whose password prompt
    # the installer's panel drew over. What it needs comes the way every other package does, and
    # the package goes in the same way)
    pm_pacman_install base-devel git cmake qt6-base qt6-wayland qt6-svg || { rm -rf "$build"; return 1; }
    local rc=1 f
    if (cd "$build" && env MAKEFLAGS="-j$safe_jobs" makepkg --noconfirm -f); then
        f=$(ls "$build"/monolith-qadwaitadecorations-qt6-[0-9]*.pkg.tar.* 2>/dev/null | head -1)
        [ -n "$f" ] && _pm_pacman -U --noconfirm --needed "$f" && rc=0
    fi
    rm -rf "$build"
    return $rc
}

pm_install_pkg() {
    local pkg="$1"
    local safe_jobs="$2"

    if [ "$pkg" = qadwaitadecorations-qt6 ] && ! pacman -Si "$pkg" &>/dev/null; then
        _pm_build_qadwaita "$safe_jobs"
        return
    fi

    # (the lists up to date first: an AUR package's dependencies come from the repos too)
    pm_sync || return 1
    # (in the repositories by its own name, or as something one of their packages provides)
    if pacman -Si "$pkg" &>/dev/null || { ! _pm_aur_here && pacman -Sp "$pkg" &>/dev/null; }; then
        pm_pacman_install "$pkg"
        return
    fi
    if ! pm_bootstrap_helper; then
        echo -e "\e[33m[ WARN ]\e[0m $pkg is only in the AUR, and there's no yay or paru to install it with"
        return 1
    fi
    if command -v yay &>/dev/null; then
        env CARGO_BUILD_JOBS="$safe_jobs" MAKEFLAGS="-j$safe_jobs" yay "${PM_CONF_ARGS[@]}" -S --noconfirm --needed "$pkg"
    else
        env CARGO_BUILD_JOBS="$safe_jobs" MAKEFLAGS="-j$safe_jobs" paru "${PM_CONF_ARGS[@]}" -S --noconfirm --needed "$pkg"
    fi
}


pm_remove_pkg() {
    sudo pacman -Rns --noconfirm "$1" >/dev/null 2>&1 || true
}

pm_remove_conflicting_pkg() {
    local pkg="$1"
    if pm_is_installed "$pkg"; then
        yay -R --noconfirm "$pkg" 2>/dev/null || sudo pacman -Rdd --noconfirm "$pkg" 2>/dev/null || true
    fi
}
