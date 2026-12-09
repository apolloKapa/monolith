#!/usr/bin/env bash
# dnf backend (Fedora and Fedora-based distros: Nobara, Ultramarine...). The rest of the installer
# speaks Arch package names; dnf-map.txt turns them into Fedora's. What Fedora doesn't package
# comes the way its own project offers it: Rust and Go tools built from their source (crates.io,
# GitHub, the Go proxy) into /usr/local/bin, LibreWolf from its own repository, Mission Center from
# Flathub. No COPRs: nothing Monolith needs depends on someone's personal repository.
# Fedora Atomic (Silverblue, Kinoite, Bazzite...) can't be changed with dnf: install.sh says so.

DNF_MAP_FILE="$PM_MODULES_DIR/dnf-map.txt"

PM_BOOTSTRAP_TOOLS=(fzf jq curl git pciutils unzip fontconfig python3)   # (python3: the full-screen installer, tui.py)
PM_EXTRA_PKGS=()
PM_SDDM_EXTRA_PKGS=()

declare -gA DNF_MAP=()
while read -r _name _rest; do
    [ -n "$_name" ] && DNF_MAP["$_name"]="$_rest"
done < <(sed -e 's/#.*//' "$DNF_MAP_FILE" | awk 'NF>1{n=$1; $1=""; sub(/^ /,""); print n, $0}')
unset _name _rest

# dnf5 (Fedora 41 and later) or the older dnf: what to say to skip what can't be had
DNF_SKIP=(--skip-broken)
dnf --version 2>/dev/null | head -n 1 | grep -q dnf5 && DNF_SKIP=(--skip-unavailable --skip-broken)

# Fedora, or a distro made from it (Nobara, Ultramarine...); not RHEL itself or its rebuilds (they
# say "fedora" in ID_LIKE too, and have none of what Monolith runs on: no niri, no Hyprland)
pm_supports_os() {
    local f="${OS_RELEASE:-/etc/os-release}"
    grep -qsE '^ID(_LIKE)?="?[^"]*\bfedora\b' "$f" \
        && ! grep -qsE '^ID="?(rhel|centos|almalinux|rocky|ol|circle|eurolinux|navylinux|cloudlinux)"?$' "$f"
}

# Arch name -> what Fedora calls it ("" nothing to install; "src:x", "flatpak:id", "rpm@repo" as in
# the map; "unknown:x" when the map doesn't know it)
dnf_spec() {
    local name="$1"
    if [[ -v DNF_MAP["$name"] ]]; then
        local v="${DNF_MAP[$name]}"
        [ "$v" = "-" ] && v=""
        printf '%s' "$v"
    else
        printf 'unknown:%s' "$name"
    fi
}

dnf_rpm_installed() { rpm -q --whatprovides "$1" &>/dev/null; }

# a built tool: on the PATH, or in /usr/local/bin where Monolith puts it
dnf_src_installed() { command -v "$1" &>/dev/null || [ -x "/usr/local/bin/$1" ]; }

dnf_flatpak_installed() { command -v flatpak &>/dev/null && flatpak info "$1" &>/dev/null; }

# one word of a spec: "a|b" (any of them installed), "rpm@repo", or a package
dnf_word_installed() {
    local w="${1%@*}" alt
    local IFS='|'
    for alt in $w; do dnf_rpm_installed "$alt" && return 0; done
    return 1
}

pm_has_pkg() { [[ "$(dnf_spec "$1")" != unknown:* ]]; }

pm_is_installed() {
    local spec w
    spec="$(dnf_spec "$1")"
    case "$spec" in
        unknown:*) return 1 ;;
        "") return 0 ;;
        src:*) dnf_src_installed "${spec#src:}"; return ;;
        flatpak:*) dnf_flatpak_installed "${spec#flatpak:}"; return ;;
    esac
    for w in $spec; do dnf_word_installed "$w" || return 1; done
    return 0
}

pm_missing_pkgs() {
    local p
    for p in "$@"; do pm_is_installed "$p" || echo "$p"; done
}

# "a|b": the first one Fedora has (asked once each)
declare -gA DNF_AVAIL=()
dnf_available() {
    if [[ ! -v DNF_AVAIL["$1"] ]]; then
        if dnf -q repoquery --latest-limit 1 --qf '%{name}\n' "$1" 2>/dev/null | grep -qx "$1"; then DNF_AVAIL["$1"]=1; else DNF_AVAIL["$1"]=0; fi
    fi
    [ "${DNF_AVAIL[$1]}" = 1 ]
}
dnf_pick() {
    local w="$1" alt
    [[ "$w" == *"|"* ]] || { echo "$w"; return; }
    local IFS='|'
    for alt in $w; do dnf_available "$alt" && { echo "$alt"; return; }; done
    echo "${w%%|*}"
}

# a project's own repository (dnf-map.txt: rpm@repo)
dnf_add_repo() {
    local repo="$1" f url
    f="/etc/yum.repos.d/$repo.repo"
    [ -f "$f" ] && return 0
    case "$repo" in
        librewolf) url="https://repo.librewolf.net/librewolf.repo" ;;
        # (Hyprland: Fedora has none of its own; its Fedora packager's COPR, for this release)
        hyprland) local ver; ver="$(. /etc/os-release 2>/dev/null; echo "${VERSION_ID:-}")"
            [ -n "$ver" ] || return 1
            url="https://copr.fedorainfracloud.org/coprs/sdegler/hyprland/repo/fedora-$ver/sdegler-hyprland-fedora-$ver.repo" ;;
        *) return 1 ;;
    esac
    echo -e "\e[36m[ INFO ]\e[0m Adding $repo's own repository ($url)"
    local tmp
    tmp="$(mktemp)" || return 1
    # (its file, as the project's install page says; only a repo file is accepted)
    if curl -fsSL --proto '=https' --max-time 30 "$url" -o "$tmp" && grep -q '^\[' "$tmp" && grep -q '^baseurl=https://' "$tmp"; then
        sudo install -m 644 "$tmp" "$f"
    fi
    rm -f "$tmp"
    [ -f "$f" ]
}

# what these package names come to: RPM names (DNF_RPMS), tools to build (DNF_SRCS), Flathub
# apps (DNF_FLATPAKS)
dnf_split() {
    DNF_RPMS=(); DNF_SRCS=(); DNF_FLATPAKS=()
    local p spec w
    for p in "$@"; do
        spec="$(dnf_spec "$p")"
        case "$spec" in
            "" | unknown:*) ;;
            src:*) DNF_SRCS+=("${spec#src:}") ;;
            flatpak:*) DNF_FLATPAKS+=("${spec#flatpak:}") ;;
            *)
                for w in $spec; do
                    dnf_word_installed "$w" && continue
                    if [[ "$w" == *@* ]]; then dnf_add_repo "${w#*@}" || { echo -e "\e[33m[ WARN ]\e[0m couldn't add the ${w#*@} repository"; continue; }; w="${w%@*}"; fi
                    DNF_RPMS+=("$(dnf_pick "$w")")
                done
                ;;
        esac
    done
}

dnf_install() {
    [ $# -gt 0 ] || return 0
    sudo dnf install -y "${DNF_SKIP[@]}" "$@"
}

pm_prepare_repos() { return 0; }

pm_bootstrap_install() {
    dnf_split "$@"
    dnf_install "${DNF_RPMS[@]}"
}

# no AUR helper here
pm_bootstrap_helper() { return 0; }

pm_full_upgrade() {
    echo -e "\n\e[36m[ INFO ]\e[0m $(t "installer.deps.syncing" "cmd=dnf upgrade")"
    sudo dnf upgrade -y --refresh "${DNF_SKIP[@]}" || true
}

# everything dnf installs in one go (one transaction resolves it all), then what's built and
# what comes from Flathub. PM_BATCH_LEFT: what's still missing
PM_BATCH_LEFT=()
pm_install_batch() {
    dnf_split "$@"
    local srcs=("${DNF_SRCS[@]}") flatpaks=("${DNF_FLATPAKS[@]}") s
    if [ ${#DNF_RPMS[@]} -gt 0 ]; then
        echo -e "\e[36m[ INFO ]\e[0m Installing ${#DNF_RPMS[@]} packages with dnf\n"
        dnf_install "${DNF_RPMS[@]}" || true
    fi
    for s in "${srcs[@]}"; do dnf_src_installed "$s" || dnf_build_src "$s" "${SAFE_JOBS:-2}" || true; done
    for s in "${flatpaks[@]}"; do dnf_flatpak "$s" || true; done
    mapfile -t PM_BATCH_LEFT < <(pm_missing_pkgs "$@")
}

pm_install_pkg() {
    local spec
    spec="$(dnf_spec "$1")"
    case "$spec" in
        "") return 0 ;;
        unknown:*) echo "No Fedora package known for $1"; return 1 ;;
        src:*) dnf_build_src "${spec#src:}" "${2:-2}" ;;
        flatpak:*) dnf_flatpak "${spec#flatpak:}" ;;
        *) dnf_split "$1"; dnf_install "${DNF_RPMS[@]}" && pm_is_installed "$1" ;;
    esac
}

# a Flathub app, for you (Monolith's own Flathub remote: Fedora's preinstalled one may be its
# filtered copy)
dnf_flatpak() {
    local id="$1"
    dnf_flatpak_installed "$id" && return 0
    command -v flatpak &>/dev/null || dnf_install flatpak || return 1
    flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo \
        && flatpak install --user -y --noninteractive flathub "$id" && return 0
    # (for you it needs your session's D-Bus, which an install from a plain console may not have:
    # then for everyone, which doesn't)
    sudo flatpak remote-add --system --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo \
        && sudo flatpak install --system -y --noninteractive flathub "$id"
}

# --- what Fedora doesn't package, built from its source and put in /usr/local/bin ---------------
# (/usr/local/bin is on every PATH, niri's own spawns and the login screen's sessions too; the
# build itself runs as you, in ~/.cache)
dnf_build_src() {
    local name="$1" jobs="${2:-2}" build root rc=1
    build="${XDG_CACHE_HOME:-$HOME/.cache}/monolith-src/$name"
    root="$build/root"
    rm -rf "$build" && mkdir -p "$root/bin" || return 1
    case "$name" in
        matugen | wl-clip-persist | wl-gammarelay-rs | satty)
            local deps=(rust cargo gcc) from=("$name") tag
            # (satty is a GTK 4 / libadwaita app drawing with OpenGL)
            [ "$name" = satty ] && deps+=(gtk4-devel libadwaita-devel libepoxy-devel fontconfig-devel)
            # (wl-clip-persist isn't on crates.io: its newest release from GitHub)
            if [ "$name" = wl-clip-persist ]; then
                tag=$(git ls-remote --tags --refs https://github.com/Linus789/wl-clip-persist.git 2>/dev/null \
                    | sed -n 's|.*refs/tags/\(v[0-9][0-9.]*\)$|\1|p' | sort -V | tail -n 1)
                from=(--git https://github.com/Linus789/wl-clip-persist.git ${tag:+--tag "$tag"} wl-clip-persist)
            fi
            dnf_install "${deps[@]}" >/dev/null || return 1
            env CARGO_BUILD_JOBS="$jobs" CARGO_TARGET_DIR="$build/target" \
                cargo install --locked --root "$root" "${from[@]}" && rc=0
            ;;
        cliphist)
            command -v go &>/dev/null || dnf_install golang >/dev/null || return 1
            env GOBIN="$root/bin" GOPATH="$build/go" GOCACHE="$build/go-cache" GOFLAGS=-modcacherw \
                go install go.senan.xyz/cliphist@latest && rc=0
            ;;
        wooz)
            dnf_install gcc meson ninja-build wayland-devel wayland-protocols-devel >/dev/null || return 1
            git clone --depth 1 https://github.com/negrel/wooz.git "$build/src" \
                && meson setup "$build/build" "$build/src" --prefix "$root" --bindir bin --buildtype release \
                && ninja -C "$build/build" && ninja -C "$build/build" install && rc=0
            ;;
        mango)
            # (mango, the compositor: not packaged for Fedora. It's drawn with Fedora's own wlroots
            # 0.20 and scenefx 0.5, there from Fedora 44 on; an older Fedora has no way to it.
            # Unlike the tools above it's more than one program: mango, mmsg, its login entry,
            # its default config in /etc/mango and its portal file, so its own install puts them
            # in /usr/local)
            dnf_install gcc meson ninja-build git-core wayland-devel wayland-protocols-devel wlroots-devel scenefx-devel \
                libinput-devel libdrm-devel libxkbcommon-devel pixman-devel pcre2-devel cjson-devel pango-devel \
                libglvnd-devel libxcb-devel xcb-util-wm-devel xorg-x11-server-Xwayland >/dev/null 2>&1
            if ! pkg-config --atleast-version=0.20.0 wlroots-0.20 2>/dev/null || ! pkg-config --atleast-version=0.5.0 scenefx-0.5 2>/dev/null; then
                echo "mango needs wlroots 0.20 and scenefx 0.5, which this Fedora doesn't have (Fedora 44 and later do)."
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

# the login screen's display server: Fedora's sddm needs one of its greeter packages (weston for a
# Wayland login screen, Xorg for X11); left to itself dnf picked the KWin one, all of Plasma's
# window manager
pm_sddm_pkgs() {
    if [ "${SDDM_WAYLAND:-false}" = true ]; then echo sddm-wayland-generic; else echo sddm-x11; fi
}
DNF_MAP[sddm-wayland-generic]="sddm-wayland-generic"
DNF_MAP[sddm-x11]="sddm-x11"

# Taking out another login manager: only when nothing else needs it. On Fedora Workstation GDM is
# part of GNOME (gnome-shell needs it), and dnf would take GNOME with it; switched off is enough
pm_remove_pkg() {
    local spec w
    spec="$(dnf_spec "$1")"
    case "$spec" in "" | unknown:* | src:* | flatpak:*) return 0 ;; esac
    for w in $spec; do
        w="${w%@*}"; w="${w%%|*}"
        dnf_rpm_installed "$w" || continue
        [ -z "$(rpm -q --whatrequires "$w" 2>/dev/null | grep -v '^no package requires')" ] || continue
        sudo dnf remove -y "$w" >/dev/null 2>&1 || true
    done
}

# (a package another would conflict with: an AUR thing; nothing like it here)
pm_remove_conflicting_pkg() { return 0; }
