#!/usr/bin/env bash
# xbps backend (Void Linux, glibc or musl). The rest of the installer speaks Arch package names;
# xbps-map.txt turns them into Void's. What Void doesn't package comes the way its own project
# offers it: wooz and mango built from their source into /usr/local, Mission Center and LibreWolf
# from Flathub. Void doesn't package Hyprland (its own choice): niri (packaged) or mango (built
# here with Void's wlroots 0.20 and scenefx) instead. Services are runit's (service.sh), and the
# shell itself comes from the release when it runs here (glibc), else it's built here (musl).

XBPS_MAP_FILE="$PM_MODULES_DIR/xbps-map.txt"

PM_BOOTSTRAP_TOOLS=(fzf jq curl git pciutils unzip fontconfig python)   # (python: the installer's own messages, strings.sh; a Void base has none)
PM_EXTRA_PKGS=(dbus elogind polkit)
PM_SDDM_EXTRA_PKGS=()

declare -gA XBPS_MAP=()
while read -r _name _rest; do
    [ -n "$_name" ] && XBPS_MAP["$_name"]="$_rest"
done < <(sed -e 's/#.*//' "$XBPS_MAP_FILE" | awk 'NF>1{n=$1; $1=""; sub(/^ /,""); print n, $0}')
unset _name _rest

# Void (glibc or musl), or a distro made from it
pm_supports_os() {
    local f="${OS_RELEASE:-/etc/os-release}"
    grep -qsE '^ID(_LIKE)?="?[^"]*\bvoid\b' "$f" || command -v xbps-install &>/dev/null
}

# musl Void: no prebuilt shell from the release (it's a glibc build); native.sh builds it then
xbps_musl() { xbps-uhelper arch 2>/dev/null | grep -q musl; }

# Arch name -> what Void calls it ("" nothing to install; "src:x", "flatpak:id", "none"; "unknown:x"
# when the map doesn't know it)
xbps_spec() {
    local name="$1"
    if [[ -v XBPS_MAP["$name"] ]]; then
        local v="${XBPS_MAP[$name]}"
        [ "$v" = "-" ] && v=""
        printf '%s' "$v"
    else
        printf 'unknown:%s' "$name"
    fi
}

xbps_pkg_installed() { xbps-query "$1" &>/dev/null; }

# a built tool: on the PATH, or in /usr/local/bin where Monolith puts it
xbps_src_installed() { command -v "$1" &>/dev/null || [ -x "/usr/local/bin/$1" ]; }

xbps_flatpak_installed() { command -v flatpak &>/dev/null && flatpak info "$1" &>/dev/null; }

xbps_word_installed() {
    local alt
    local IFS='|'
    for alt in $1; do xbps_pkg_installed "$alt" && return 0; done
    return 1
}

pm_has_pkg() { local s; s="$(xbps_spec "$1")"; [[ "$s" != unknown:* && "$s" != none ]]; }

pm_is_installed() {
    local spec w
    spec="$(xbps_spec "$1")"
    case "$spec" in
        unknown:* | none) return 1 ;;
        "") return 0 ;;
        src:*) xbps_src_installed "${spec#src:}"; return ;;
        flatpak:*) xbps_flatpak_installed "${spec#flatpak:}"; return ;;
    esac
    for w in $spec; do xbps_word_installed "$w" || return 1; done
    return 0
}

pm_missing_pkgs() {
    local p
    for p in "$@"; do pm_is_installed "$p" || echo "$p"; done
}

# "a|b": the first one the repositories have (asked once each)
declare -gA XBPS_AVAIL=()
xbps_available() {
    if [[ ! -v XBPS_AVAIL["$1"] ]]; then
        if xbps-query -R "$1" &>/dev/null; then XBPS_AVAIL["$1"]=1; else XBPS_AVAIL["$1"]=0; fi
    fi
    [ "${XBPS_AVAIL[$1]}" = 1 ]
}
xbps_pick() {
    local w="$1" alt
    [[ "$w" == *"|"* ]] || { echo "$w"; return; }
    local IFS='|'
    for alt in $w; do xbps_available "$alt" && { echo "$alt"; return; }; done
    echo "${w%%|*}"
}

# what these package names come to: Void packages (XBPS_PKGS), tools to build (XBPS_SRCS),
# Flathub apps (XBPS_FLATPAKS); what Void can't have at all is said (XBPS_NONE)
xbps_split() {
    XBPS_PKGS=(); XBPS_SRCS=(); XBPS_FLATPAKS=(); XBPS_NONE=()
    local p spec w
    for p in "$@"; do
        spec="$(xbps_spec "$p")"
        case "$spec" in
            "" | unknown:*) ;;
            none) XBPS_NONE+=("$p") ;;
            src:*) XBPS_SRCS+=("${spec#src:}") ;;
            flatpak:*) XBPS_FLATPAKS+=("${spec#flatpak:}") ;;
            *)
                for w in $spec; do
                    xbps_word_installed "$w" && continue
                    XBPS_PKGS+=("$(xbps_pick "$w")")
                done
                ;;
        esac
    done
}

# (one transaction; a package the repositories don't have stops xbps-install as a whole: then
# each on its own, so the rest still goes in)
xbps_install() {
    # (xbps-install fails on a package that's installed already: those are left out)
    local want=() q
    for q in "$@"; do xbps_pkg_installed "$q" || want+=("$q"); done
    set -- "${want[@]}"
    [ $# -gt 0 ] || return 0
    sudo xbps-install -Sy "$@" && return 0
    local p rc=0
    for p in "$@"; do sudo xbps-install -y "$p" >/dev/null 2>&1 || { echo -e "\e[33m[ WARN ]\e[0m couldn't install $p"; rc=1; }; done
    return $rc
}

pm_prepare_repos() {
    # (xbps itself first: an old one refuses to install from a repository made by a newer one)
    sudo xbps-install -Syu xbps >/dev/null 2>&1 || true
}

pm_bootstrap_install() {
    xbps_split "$@"
    xbps_install "${XBPS_PKGS[@]}"
}

# no AUR helper here
pm_bootstrap_helper() { return 0; }

pm_full_upgrade() {
    echo -e "\n\e[36m[ INFO ]\e[0m $(t "installer.deps.syncing" "cmd=xbps-install -Su")"
    sudo xbps-install -Syu || true
}

PM_BATCH_LEFT=()
pm_install_batch() {
    xbps_split "$@"
    local srcs=("${XBPS_SRCS[@]}") flatpaks=("${XBPS_FLATPAKS[@]}") s
    if [ ${#XBPS_PKGS[@]} -gt 0 ]; then
        echo -e "\e[36m[ INFO ]\e[0m Installing ${#XBPS_PKGS[@]} packages with xbps\n"
        xbps_install "${XBPS_PKGS[@]}" || true
    fi
    for s in "${XBPS_NONE[@]}"; do echo -e "\e[33m[ WARN ]\e[0m $s isn't available for Void Linux"; done
    for s in "${srcs[@]}"; do xbps_src_installed "$s" || xbps_build_src "$s" "${SAFE_JOBS:-2}" || true; done
    for s in "${flatpaks[@]}"; do xbps_flatpak "$s" || true; done
    mapfile -t PM_BATCH_LEFT < <(pm_missing_pkgs "$@")
}

pm_install_pkg() {
    local spec
    spec="$(xbps_spec "$1")"
    case "$spec" in
        "") return 0 ;;
        none) echo "$1 isn't available for Void Linux"; return 1 ;;
        unknown:*) echo "No Void package known for $1"; return 1 ;;
        src:*) xbps_build_src "${spec#src:}" "${2:-2}" ;;
        flatpak:*) xbps_flatpak "${spec#flatpak:}" ;;
        *) xbps_split "$1"; xbps_install "${XBPS_PKGS[@]}" && pm_is_installed "$1" ;;
    esac
}

# a Flathub app, for you (for everyone when there's no session bus to do it for you)
xbps_flatpak() {
    local id="$1"
    xbps_flatpak_installed "$id" && return 0
    command -v flatpak &>/dev/null || xbps_install flatpak || return 1
    flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo \
        && flatpak install --user -y --noninteractive flathub "$id" && return 0
    sudo flatpak remote-add --system --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo \
        && sudo flatpak install --system -y --noninteractive flathub "$id"
}

# --- what Void doesn't package, built from its source ---------------------------------------------
xbps_build_src() {
    local name="$1" jobs="${2:-2}" build root rc=1
    build="${XDG_CACHE_HOME:-$HOME/.cache}/monolith-src/$name"
    root="$build/root"
    rm -rf "$build" && mkdir -p "$root/bin" || return 1
    case "$name" in
        wooz)
            xbps_install gcc meson ninja pkg-config wayland-devel wayland-protocols git >/dev/null || return 1
            git clone --depth 1 https://github.com/negrel/wooz.git "$build/src" \
                && meson setup "$build/build" "$build/src" --prefix "$root" --bindir bin --buildtype release \
                && ninja -C "$build/build" && ninja -C "$build/build" install && rc=0
            ;;
        mango)
            # (mango, the compositor: Void has wlroots 0.20 and scenefx 0.5. More than one program:
            # mango, mmsg, its login entry, its config in /etc/mango, its portal file, so its own
            # install puts them in /usr/local)
            xbps_install gcc meson ninja pkg-config git wayland-devel wayland-protocols wlroots0.20-devel scenefx-devel \
                libinput-devel libdrm-devel libxkbcommon-devel pixman-devel pcre2-devel cJSON-devel pango-devel \
                libglvnd-devel libxcb-devel xcb-util-wm-devel xorg-server-xwayland >/dev/null 2>&1
            if ! pkg-config --atleast-version=0.20.0 wlroots-0.20 2>/dev/null || ! pkg-config --atleast-version=0.5.0 scenefx-0.5 2>/dev/null; then
                echo "mango needs wlroots 0.20 and scenefx 0.5, which couldn't be installed."
                rm -rf "$build"; return 1
            fi
            local tag
            tag=$(git ls-remote --tags --refs https://github.com/mangowm/mango.git 2>/dev/null \
                | sed -n 's|.*refs/tags/\([0-9][0-9.]*\)$|\1|p' | sort -V | tail -n 1)
            git clone --depth 1 ${tag:+--branch "$tag"} https://github.com/mangowm/mango.git "$build/src" \
                && meson setup "$build/build" "$build/src" --prefix /usr/local --sysconfdir /etc --buildtype release \
                && ninja -j "$jobs" -C "$build/build" && sudo ninja -C "$build/build" install >/dev/null && rc=0
            rm -rf "$build"
            [ $rc = 0 ] && [ -x /usr/local/bin/mango ]
            return
            ;;
        *) rm -rf "$build"; return 1 ;;
    esac
    [ $rc = 0 ] && [ -x "$root/bin/$name" ] && sudo install -m 755 "$root/bin/$name" "/usr/local/bin/$name" || rc=1
    rm -rf "$build"
    return $rc
}

# the login screen's display server: Void's sddm runs its greeter on X (xorg-server), or on weston
pm_sddm_pkgs() {
    if [ "${SDDM_WAYLAND:-false}" = true ]; then echo weston; else echo xorg-server; fi
}

# Taking out another login manager: only when nothing else needs it (switched off is enough then)
pm_remove_pkg() {
    local spec w
    spec="$(xbps_spec "$1")"
    case "$spec" in "" | none | unknown:* | src:* | flatpak:*) return 0 ;; esac
    for w in $spec; do
        w="${w%%|*}"
        xbps_pkg_installed "$w" || continue
        [ -z "$(xbps-query -X "$w" 2>/dev/null)" ] || continue
        sudo xbps-remove -y "$w" >/dev/null 2>&1 || true
    done
}

pm_remove_conflicting_pkg() { return 0; }
