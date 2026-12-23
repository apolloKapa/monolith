#!/usr/bin/env bash
# zypper backend (openSUSE Tumbleweed and Slowroll, and distros made from them). The rest of the
# installer speaks Arch package names; zypper-map.txt turns them into openSUSE's. What openSUSE doesn't
# package comes the way its own project offers it: Rust and C tools built from their source (crates.io,
# GitHub) into /usr/local/bin, LibreWolf, Brave and Mission Center from Flathub. No repository is added
# to the system, Packman neither: what's installed from it stays, and counts.
# Leap and the image-based ones (Aeon, Kalpa, MicroOS) aren't for this: install.sh's pm_detect says so.

ZYPPER_MAP_FILE="$PM_MODULES_DIR/zypper-map.txt"

PM_BOOTSTRAP_TOOLS=(fzf jq curl git pciutils unzip fontconfig python)   # (python: the full-screen installer, tui.py)
PM_EXTRA_PKGS=()
PM_SDDM_EXTRA_PKGS=()

declare -gA ZYPPER_MAP=()
while read -r _name _rest; do
    [ -n "$_name" ] && ZYPPER_MAP["$_name"]="$_rest"
done < <(sed -e 's/#.*//' "$ZYPPER_MAP_FILE" | awk 'NF>1{n=$1; $1=""; sub(/^ /,""); print n, $0}')
unset _name _rest

# installed without what they only recommend: niri, sway and Umbriel recommend bars, notification
# daemons and launchers there (Waybar, mako, Noctalia), which would run beside Monolith's own
ZYPPER_BARE=" niri hyprland sway sway-branding-upstream umbriel "

# has openSUSE a package of this name? (asked once each; what's known already of its repositories,
# not fetched again)
declare -gA ZYPPER_AVAIL=()
zypper_available() {
    if [[ ! -v ZYPPER_AVAIL["$1"] ]]; then
        if zypper --non-interactive --no-refresh search --match-exact -t package "$1" &>/dev/null; then ZYPPER_AVAIL["$1"]=1; else ZYPPER_AVAIL["$1"]=0; fi
    fi
    [ "${ZYPPER_AVAIL[$1]}" = 1 ]
}

# Arch name -> what openSUSE calls it ("" nothing to install; "src:x", "flatpak:id", "none";
# "unknown:x" when the map doesn't know it)
zypper_spec() {
    local name="$1" v
    if [[ -v ZYPPER_MAP["$name"] ]]; then
        v="${ZYPPER_MAP[$name]}"
        [ "$v" = "-" ] && v=""
        # ("a|src:x": the package where there's one (Tumbleweed gets some before Slowroll), else built)
        case "$v" in
            *"|src:"*) if zypper_rpm_installed "${v%%|*}" || zypper_available "${v%%|*}"; then v="${v%%|*}"; else v="${v#*|}"; fi ;;
        esac
        printf '%s' "$v"
    else
        printf 'unknown:%s' "$name"
    fi
}

# (by what a package provides, as zypper takes the names: python3-Pillow is python313-Pillow's)
zypper_rpm_installed() { rpm -q --whatprovides "$1" &>/dev/null; }

# a built tool: on the PATH, or in /usr/local/bin where Monolith puts it
zypper_src_installed() { command -v "$1" &>/dev/null || [ -x "/usr/local/bin/$1" ]; }

zypper_flatpak_installed() { command -v flatpak &>/dev/null && flatpak info "$1" &>/dev/null; }

# one word of a spec: a package, or "a|b" (any of them installed)
zypper_word_installed() {
    local alt
    local IFS='|'
    for alt in $1; do zypper_rpm_installed "$alt" && return 0; done
    return 1
}

pm_has_pkg() { local s; s="$(zypper_spec "$1")"; [[ "$s" != unknown:* && "$s" != none ]]; }

pm_is_installed() {
    local spec w
    spec="$(zypper_spec "$1")"
    case "$spec" in
        unknown:* | none) return 1 ;;
        "") return 0 ;;
        src:*) zypper_src_installed "${spec#src:}"; return ;;
        flatpak:*) zypper_flatpak_installed "${spec#flatpak:}"; return ;;
    esac
    for w in $spec; do zypper_word_installed "$w" || return 1; done
    return 0
}

# 1: the list of what's installed can't be read (rpm doesn't even find itself), so everything is asked for
pm_missing_pkgs() {
    local p
    if ! rpm -q rpm >/dev/null; then printf '%s\n' "$@"; return 1; fi
    for p in "$@"; do pm_is_installed "$p" || echo "$p"; done
}

zypper_pick() {
    local w="$1" alt
    [[ "$w" == *"|"* ]] || { echo "$w"; return; }
    local IFS='|'
    for alt in $w; do zypper_available "$alt" && { echo "$alt"; return; }; done
    echo "${w%%|*}"
}

# what these package names come to: openSUSE packages (ZYPPER_RPMS), tools to build (ZYPPER_SRCS),
# Flathub apps (ZYPPER_FLATPAKS); what it can't have at all (ZYPPER_NONE)
zypper_split() {
    ZYPPER_RPMS=(); ZYPPER_SRCS=(); ZYPPER_FLATPAKS=(); ZYPPER_NONE=()
    local p spec w
    for p in "$@"; do
        spec="$(zypper_spec "$p")"
        case "$spec" in
            "" | unknown:*) ;;
            none) ZYPPER_NONE+=("$p") ;;
            src:*) ZYPPER_SRCS+=("${spec#src:}") ;;
            flatpak:*) ZYPPER_FLATPAKS+=("${spec#flatpak:}") ;;
            *)
                for w in $spec; do
                    zypper_word_installed "$w" && continue
                    ZYPPER_RPMS+=("$(zypper_pick "$w")")
                done
                ;;
        esac
    done
}

# zypper as root, no questions. The desktop's update checker (PackageKit) often has the packages locked:
# asked to let go, then waited for, instead of failing at once. 100 to 103, 106 and 107 are notes
# (updates there, a restart is needed, a repository left out, a package's own script failed), not failures
zypper_run() {
    local rc dm="/usr/lib/X11/displaymanagers/default-displaymanager" had now
    had="$(readlink -f "$dm" 2>/dev/null)"
    if pgrep -x packagekitd >/dev/null 2>&1; then
        sudo busctl --timeout=5 call org.freedesktop.PackageKit /org/freedesktop/PackageKit org.freedesktop.PackageKit SuggestDaemonQuit >/dev/null 2>&1 || true
    fi
    sudo env ZYPP_LOCK_TIMEOUT=300 zypper --non-interactive "$@"
    rc=$?
    # (SDDM's package made SDDM the login screen just by going in: the one you had stays, until
    # the installer's own step switches it over, or doesn't: "keep mine")
    now="$(readlink -f "$dm" 2>/dev/null)"
    if [ -n "$had" ] && [ -e "$had" ] && [ "$now" != "$had" ]; then
        case "${had##*/}" in console | xdm) ;; *) sudo update-alternatives --set default-displaymanager "$had" >/dev/null 2>&1 || true ;; esac
    fi
    case $rc in 100 | 101 | 102 | 103 | 106 | 107) return 0 ;; esac
    return $rc
}

# in one transaction; the ones in ZYPPER_BARE in one of their own, before it. One name that isn't
# there, or a conflict, stops zypper as a whole: then without the unknown ones, then each on its own,
# so the rest still goes in
# (busybox's diffutils, which small installs and the container images come with, keeps the real one
# out, and with it sddm and the -devel packages: every such install failed. Swapped in one go)
zypper_diffutils() {
    rpm -q busybox-diffutils >/dev/null 2>&1 || return 0
    zypper_run install -- diffutils -busybox-diffutils || true
}
zypper_install() {
    local bare=() rest=() p rc=0
    [ $# -eq 0 ] || zypper_diffutils
    for p in "$@"; do if [[ "$ZYPPER_BARE" == *" $p "* ]]; then bare+=("$p"); else rest+=("$p"); fi; done
    [ ${#bare[@]} -eq 0 ] || zypper_install_set --no-recommends "${bare[@]}" || rc=1
    [ ${#rest[@]} -eq 0 ] || zypper_install_set "" "${rest[@]}" || rc=1
    return $rc
}
zypper_install_set() {
    local how="$1" p gone rc=0 keep=(); shift
    zypper_run install ${how:+"$how"} "$@" && return 0
    [ $# -gt 1 ] || return 1
    # (a try that changes nothing, for the names it doesn't know)
    gone="$(sudo env LC_ALL=C ZYPP_LOCK_TIMEOUT=300 zypper --non-interactive install --dry-run "$@" 2>&1 | sed -n "s/^No provider of '\(.*\)' found\.\$/\1/p")"
    if [ -n "$gone" ]; then
        for p in "$@"; do
            if grep -qxF -- "$p" <<< "$gone"; then echo -e "\e[33m[ WARN ]\e[0m $p isn't in openSUSE's repositories here"; rc=1; else keep+=("$p"); fi
        done
        set -- "${keep[@]}"
        [ $# -gt 0 ] || return 1
        zypper_run install ${how:+"$how"} "$@" && return $rc
    fi
    for p in "$@"; do
        zypper_rpm_installed "$p" && continue
        zypper_run install ${how:+"$how"} "$p" || { echo -e "\e[33m[ WARN ]\e[0m couldn't install $p"; rc=1; }
    done
    return $rc
}

# sudo here asks for root's password, not yours (openSUSE's default, unless this package is there)
pm_sudo_asks_root() { ! rpm -q sudo-policy-wheel-auth-self >/dev/null 2>&1; }

pm_prepare_repos() {
    # (a small install can be without sudo, which everything here goes through)
    if [ "$(id -u)" -ne 0 ] && ! command -v sudo >/dev/null 2>&1; then
        printf '\n\e[31m[ ERROR ]\e[0m Monolith installs its packages with sudo, which is not here. Install it as root first:\n  su -c "zypper install sudo"\n' >&2
        exit 1
    fi
    # (known from here on, in every subshell too)
    zypper_available umbriel || true
}

pm_bootstrap_install() {
    local p
    for p in "$@"; do pm_has_pkg "$p" || echo -e "\e[33m[ WARN ]\e[0m $p isn't in the package map (zypper-map.txt): not installed"; done
    zypper_split "$@"
    zypper_install "${ZYPPER_RPMS[@]}"
}

# no AUR helper here
pm_bootstrap_helper() { return 0; }

# (dup, openSUSE's own way to bring a rolling release up to date: `zypper update` leaves it half done)
pm_full_upgrade() {
    echo -e "\n\e[36m[ INFO ]\e[0m $(t "installer.deps.syncing" "cmd=zypper dup")"
    zypper_run dup || true
}

# everything zypper installs in one go, then what's built and what comes from Flathub.
# PM_BATCH_LEFT: what's still missing
PM_BATCH_LEFT=()
pm_install_batch() {
    zypper_split "$@"
    local srcs=("${ZYPPER_SRCS[@]}") flatpaks=("${ZYPPER_FLATPAKS[@]}") s
    if [ ${#ZYPPER_RPMS[@]} -gt 0 ]; then
        echo -e "\e[36m[ INFO ]\e[0m Installing ${#ZYPPER_RPMS[@]} packages with zypper\n"
        zypper_install "${ZYPPER_RPMS[@]}" || true
    fi
    for s in "${ZYPPER_NONE[@]}"; do echo -e "\e[33m[ WARN ]\e[0m $s isn't available for openSUSE"; done
    for s in "${srcs[@]}"; do zypper_src_installed "$s" || zypper_build_src "$s" "${SAFE_JOBS:-2}" || true; done
    for s in "${flatpaks[@]}"; do zypper_flatpak "$s" || true; done
    # (what openSUSE has no package for was said above, once: not tried again and called a failure)
    local left=() p
    for p in $(pm_missing_pkgs "$@"); do [ "$(zypper_spec "$p")" = none ] || left+=("$p"); done
    PM_BATCH_LEFT=("${left[@]}")
}

pm_install_pkg() {
    local spec
    spec="$(zypper_spec "$1")"
    case "$spec" in
        "") return 0 ;;
        none) echo "$1 isn't available for openSUSE"; return 1 ;;
        unknown:*) echo "No openSUSE package known for $1"; return 1 ;;
        src:*) zypper_build_src "${spec#src:}" "${2:-2}" ;;
        flatpak:*) zypper_flatpak "${spec#flatpak:}" ;;
        *) zypper_split "$1"; zypper_install "${ZYPPER_RPMS[@]}" && pm_is_installed "$1" ;;
    esac
}

# a Flathub app, for you (pm.sh)
zypper_flatpak() {
    zypper_flatpak_installed "$1" && return 0
    command -v flatpak &>/dev/null || zypper_install flatpak || return 1
    pm_flatpak_user "$1"
}

# --- what openSUSE doesn't package, built from its source and put in /usr/local/bin ---------------
# (/usr/local/bin is on every PATH, niri's own spawns and the login screen's sessions too; the
# build itself runs as you, in ~/.cache)
zypper_build_src() {
    local name="$1" jobs="${2:-2}" build root rc=1
    build="${XDG_CACHE_HOME:-$HOME/.cache}/monolith-src/$name"
    root="$build/root"
    rm -rf "$build" && mkdir -p "$root/bin" || return 1
    case "$name" in
        matugen | wl-clip-persist | wl-gammarelay-rs | satty)
            local deps=(rust cargo gcc pkgconf-pkg-config) from=("$name") tag
            # (satty is a GTK 4 / libadwaita app drawing with OpenGL)
            [ "$name" = satty ] && deps+=(gtk4-devel libadwaita-devel libepoxy-devel fontconfig-devel)
            # (wl-clip-persist isn't on crates.io: its newest release from GitHub)
            if [ "$name" = wl-clip-persist ]; then
                tag=$(git ls-remote --tags --refs https://github.com/Linus789/wl-clip-persist.git 2>/dev/null \
                    | sed -n 's|.*refs/tags/\(v[0-9][0-9.]*\)$|\1|p' | sort -V | tail -n 1)
                from=(--git https://github.com/Linus789/wl-clip-persist.git ${tag:+--tag "$tag"} wl-clip-persist)
            fi
            # (your own Rust, rustup's, when that's what is here)
            command -v cargo >/dev/null 2>&1 && deps=("${deps[@]:2}")
            zypper_install "${deps[@]}" >/dev/null || return 1
            env CARGO_BUILD_JOBS="$jobs" CARGO_TARGET_DIR="$build/target" \
                cargo install --locked --root "$root" "${from[@]}" && rc=0
            ;;
        wooz)
            zypper_install gcc git-core meson ninja pkgconf-pkg-config wayland-devel wayland-protocols-devel >/dev/null || return 1
            git clone --depth 1 https://github.com/negrel/wooz.git "$build/src" \
                && meson setup "$build/build" "$build/src" --prefix "$root" --bindir bin --buildtype release \
                && ninja -C "$build/build" && ninja -C "$build/build" install && rc=0
            ;;
        mango | driftwm | umbriel)
            # (compositors, built in /usr/local with what they need: wmsrc.sh)
            rm -rf "$build"
            wm_build_src "$name" "$jobs"
            return
            ;;
        *) rm -rf "$build"; return 1 ;;
    esac
    [ $rc = 0 ] && [ -x "$root/bin/$name" ] && sudo install -m 755 "$root/bin/$name" "/usr/local/bin/$name" || rc=1
    rm -rf "$build"
    return $rc
}

# Taking out another login manager: that package alone, and only when nothing else needs it
# (`zypper remove` would take what needs it along; switched off is enough then)
pm_remove_pkg() {
    local spec w
    spec="$(zypper_spec "$1")"
    case "$spec" in "" | none | unknown:* | src:* | flatpak:*) return 0 ;; esac
    for w in $spec; do
        w="${w%%|*}"
        rpm -q "$w" &>/dev/null && sudo rpm -e "$w" >/dev/null 2>&1 || true
    done
}

# (a package another would conflict with: an AUR thing; nothing like it here)
pm_remove_conflicting_pkg() { return 0; }
