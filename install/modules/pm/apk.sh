#!/usr/bin/env bash
# apk backend (Alpine Linux, musl). The rest of the installer speaks Arch package names; apk-map.txt
# turns them into Alpine's (main + community). What Alpine doesn't package is built here into
# /usr/local (matugen, wl-clip-persist with cargo; cliphist with Go; wooz, cava, qt6ct from their
# source), Mission Center comes from Flathub. Services are OpenRC's (service.sh). The shell itself
# is built here: the release's build is a glibc one.
#
# Root: sudo when it's installed, else doas (Alpine's own: setup-alpine sets it up for the user it
# makes), with sudo's words carried over by a small stand-in in ~/.local/share/monolith-gnubin.
# Alpine's ls, sed, grep… are busybox's: GNU's (coreutils, findutils, grep, sed, gawk, util-linux)
# come as packages and take their place.

#
# Chimera Linux: apk too (apk v3), with its own names (chimera-map.txt) and its main and user
# repositories. Its tools are FreeBSD's (chimerautils), with GNU's options the scripts use, except
# sed -i: GNU sed (gsed) is linked as sed in the gnubin folder. Its compiler is clang (base-devel);
# its services are dinit's (service.sh), its seat elogind's; root is doas's (the wheel group).

APK_CHIMERA=false
grep -qsxE 'ID="?chimera"?' "${OS_RELEASE:-/etc/os-release}" && APK_CHIMERA=true
APK_MAP_FILE="$PM_MODULES_DIR/apk-map.txt"
[ "$APK_CHIMERA" = true ] && APK_MAP_FILE="$PM_MODULES_DIR/chimera-map.txt"
APK_GNUBIN="${XDG_DATA_HOME:-$HOME/.local/share}/monolith-gnubin"
APK_OS="Alpine Linux"; [ "$APK_CHIMERA" = true ] && APK_OS="Chimera Linux"

PM_BOOTSTRAP_TOOLS=(fzf jq curl git pciutils unzip fontconfig python)   # (python: the installer's own messages)
# (the GNU tools the scripts are written with; D-Bus, a login session (elogind) and polkit with it;
# seatd for a compositor's access to the screen; Xwayland; mesa's drivers; PAM, which the lock
# screen checks the password with)
PM_EXTRA_PKGS=(dbus elogind polkit coreutils findutils grep sed gawk util-linux diffutils procps-ng psmisc
               bash ncurses seatd xwayland mesa-dri-gallium font-dejavu linux-pam)
# (Chimera: D-Bus, elogind and turnstile run from the start; GNU sed for its -i)
[ "$APK_CHIMERA" = true ] && { PM_BOOTSTRAP_TOOLS+=(sed bash); PM_EXTRA_PKGS=(polkit sed util-linux bash ncurses xwayland mesa-dri-gallium font-dejavu linux-pam); }
PM_SDDM_EXTRA_PKGS=()

declare -gA APK_MAP=()
while read -r _name _rest; do
    [ -n "$_name" ] && APK_MAP["$_name"]="$_rest"
done < <(sed -e 's/#.*//' "$APK_MAP_FILE" | awk 'NF>1{n=$1; $1=""; sub(/^ /,""); print n, $0}')
unset _name _rest

# (Chimera: GNU sed as sed, first on the PATH; the monolith command puts that folder first too)
apk_gnubin() {
    [ "$APK_CHIMERA" = true ] || return 0
    command -v gsed >/dev/null 2>&1 || return 0
    mkdir -p "$APK_GNUBIN" && ln -sf "$(command -v gsed)" "$APK_GNUBIN/sed"
    case ":$PATH:" in *":$APK_GNUBIN:"*) ;; *) export PATH="$APK_GNUBIN:$PATH" ;; esac
}

# the system's own sudo, not the stand-in below: that one is on the PATH from an earlier run, or
# since this file was read
apk_real_sudo() {
    local dir IFS=:
    for dir in $PATH; do
        [ "$dir" != "$APK_GNUBIN" ] && [ -x "$dir/sudo" ] && [ ! "$dir/sudo" -ef "$APK_GNUBIN/sudo" ] && return 0
    done
    return 1
}

# root through doas when there's no sudo: sudo's words carried over (-n kept; -v is a check)
apk_root_shim() {
    # (sudo installed since: the stand-in goes)
    apk_real_sudo && { [ ! -e "$APK_GNUBIN/sudo" ] || rm -f "${APK_GNUBIN:?}/sudo"; return 0; }
    command -v doas >/dev/null 2>&1 || return 0
    # (doas can't be handed a password from the installer's page, right or not: the terminal asks)
    WIZ_PW_PLAIN=true
    mkdir -p "$APK_GNUBIN"
    cat > "$APK_GNUBIN/sudo" <<'SH'
#!/bin/sh
# Monolith on Alpine without sudo: sudo's words done by doas (-n kept; -v is a check; -E, -H, -S dropped)
n=""; u=""
while [ $# -gt 0 ]; do
    case "$1" in
        -n) n="-n"; shift ;;
        -v) shift; exec doas $n true ;;
        -u) u="-u $2"; shift 2 ;;
        -p) shift 2 ;;
        -E|-H|-S|-k) shift ;;
        --) shift; break ;;
        -*) shift ;;
        *) break ;;
    esac
done
[ $# -eq 0 ] && exec doas $n true
exec doas $n $u "$@"
SH
    chmod 755 "$APK_GNUBIN/sudo"
    case ":$PATH:" in *":$APK_GNUBIN:"*) ;; *) export PATH="$APK_GNUBIN:$PATH" ;; esac
}

# doas lets you in? By its own reading of its rules (doas -C, no password), when they can be read
apk_doas_ready() {
    command -v doas >/dev/null 2>&1 || return 1
    doas -n true >/dev/null 2>&1 && return 0
    local f unread=false
    for f in /etc/doas.conf /etc/doas.d/*.conf; do
        [ -f "$f" ] || continue
        case "$(doas -C "$f" true 2>/dev/null)" in permit*) return 0 ;; deny) ;; *) unread=true ;; esac
    done
    # (rules only root can read: set up, then. Chimera's let the wheel group in)
    [ "$unread" = true ] || return 1
    [ "$APK_CHIMERA" != true ] || id -Gn | tr ' ' '\n' | grep -qx wheel
}

# neither sudo nor doas set up: nothing can be installed
apk_need_root() {
    [ "$(id -u)" -eq 0 ] && return 0
    apk_real_sudo && return 0
    apk_doas_ready && return 0
    printf '\n\e[31m[ ERROR ]\e[0m Monolith installs its packages with sudo or doas, and neither is set up here.\n' >&2
    if [ "$APK_CHIMERA" = true ]; then
        printf 'Chimera lets the wheel group use doas: as root (su -), run:  usermod -a -G wheel %s\n' "$(id -un)" >&2
        printf 'then log in again and run the installer again.\n' >&2
    else
        printf 'As root (su -), run:  apk add doas && echo "permit persist :wheel" > /etc/doas.d/wheel.conf\n' >&2
        printf 'and make sure you are in the wheel group (addgroup %s wheel). Then run the installer again.\n' "$(id -un)" >&2
    fi
    exit 1
}
apk_root_shim

# Arch name -> what Alpine calls it ("" nothing to install; "src:x", "flatpak:id", "none";
# "unknown:x" when the map doesn't know it)
apk_spec() {
    local name="$1"
    if [[ -v APK_MAP["$name"] ]]; then
        local v="${APK_MAP[$name]}"
        [ "$v" = "-" ] && v=""
        printf '%s' "$v"
    else
        printf 'unknown:%s' "$name"
    fi
}

apk_pkg_installed() { apk info -e "$1" &>/dev/null; }

# a built tool: on the PATH, or in /usr/local/bin where Monolith puts it
apk_src_installed() { command -v "$1" &>/dev/null || [ -x "/usr/local/bin/$1" ]; }

apk_flatpak_installed() { command -v flatpak &>/dev/null && flatpak info "$1" &>/dev/null; }

apk_word_installed() {
    local alt
    local IFS='|'
    for alt in $1; do apk_pkg_installed "$alt" && return 0; done
    return 1
}

pm_has_pkg() { local s; s="$(apk_spec "$1")"; [[ "$s" != unknown:* && "$s" != none ]]; }

pm_is_installed() {
    local spec w
    spec="$(apk_spec "$1")"
    case "$spec" in
        unknown:* | none) return 1 ;;
        "") return 0 ;;
        src:*) apk_src_installed "${spec#src:}"; return ;;
        flatpak:*) apk_flatpak_installed "${spec#flatpak:}"; return ;;
    esac
    for w in $spec; do apk_word_installed "$w" || return 1; done
    return 0
}

pm_missing_pkgs() {
    local p
    for p in "$@"; do pm_is_installed "$p" || echo "$p"; done
}

# "a|b": the first one the repositories have (asked once each)
declare -gA APK_AVAIL=()
apk_available() {
    if [[ ! -v APK_AVAIL["$1"] ]]; then
        if [ -n "$(apk search -x -q "$1" 2>/dev/null | head -n 1)" ]; then APK_AVAIL["$1"]=1; else APK_AVAIL["$1"]=0; fi
    fi
    [ "${APK_AVAIL[$1]}" = 1 ]
}
apk_pick() {
    local w="$1" alt
    [[ "$w" == *"|"* ]] || { echo "$w"; return; }
    local IFS='|'
    for alt in $w; do apk_available "$alt" && { echo "$alt"; return; }; done
    echo "${w%%|*}"
}

# what these package names come to: Alpine packages (APK_PKGS), tools to build (APK_SRCS),
# Flathub apps (APK_FLATPAKS); what Alpine can't have at all is said (APK_NONE)
apk_split() {
    APK_PKGS=(); APK_SRCS=(); APK_FLATPAKS=(); APK_NONE=()
    local p spec w
    for p in "$@"; do
        spec="$(apk_spec "$p")"
        case "$spec" in
            "" | unknown:*) ;;
            none) APK_NONE+=("$p") ;;
            src:*) APK_SRCS+=("${spec#src:}") ;;
            flatpak:*) APK_FLATPAKS+=("${spec#flatpak:}") ;;
            *)
                for w in $spec; do
                    apk_word_installed "$w" && continue
                    APK_PKGS+=("$(apk_pick "$w")")
                done
                ;;
        esac
    done
}

# (one transaction; a package the repositories don't have stops apk as a whole: then each on its
# own, so the rest still goes in)
apk_install() {
    local want=() q
    for q in "$@"; do apk_pkg_installed "$q" || want+=("$q"); done
    set -- "${want[@]}"
    [ $# -gt 0 ] || return 0
    sudo apk add "$@" && return 0
    local p rc=0
    for p in "$@"; do sudo apk add "$p" >/dev/null 2>&1 || { echo -e "\e[33m[ WARN ]\e[0m couldn't install $p"; rc=1; }; done
    return $rc
}

# apk's lists of what the repositories have, fetched again; its own error shown when that fails
apk_update() {
    local out
    out="$(sudo apk update 2>&1)" && return 0
    printf '%s\n' "$out" | tail -n 5
    return 1
}

pm_prepare_repos() {
    apk_need_root
    apk_root_shim
    # (Chimera: its user repository too, where niri, librewolf and more are; a package turns it on)
    if [ "$APK_CHIMERA" = true ]; then
        local why=""
        # (its package comes from main, whose list a fresh system may not have yet)
        apk_pkg_installed chimera-repo-user || sudo apk add chimera-repo-user >/dev/null 2>&1 \
            || { apk_update; sudo apk add chimera-repo-user; } || why="chimera-repo-user couldn't be installed"
        apk_update || [ -n "$why" ] || why="its package list couldn't be downloaded (apk update)"
        # (niri is only there: the way to see it's really on)
        [ -n "$why" ] || apk_available niri || why="its packages aren't found"
        APK_AVAIL=()
        apk_gnubin
        [ -n "$why" ] && install_warn "$(T "Chimera's user repository couldn't be turned on: {}. niri, SwayFX, LibreWolf and more come from it and can't be installed without it." "$why")"
        return 0
    fi
    apk_community_on
    apk_update || install_warn "The package lists couldn't be downloaded (apk update), so some packages may not be found. apk's own error is above, or in the install log."
}

# every repository apk reads, a line each, as "address/name": /etc/apk/repositories, and the folders
# of .list files apk 3 has too, where a line can be an address and then its repositories' names
# ("https://…/v3.23 main community"). A line with an @tag isn't one: it's only for packages asked for
# by that tag
apk_repo_lines() {
    local files=() x
    for x in /etc/apk/repositories /etc/apk/repositories.d/*.list /usr/lib/apk/repositories.d/*.list; do [ -f "$x" ] && files+=("$x"); done
    [ ${#files[@]} -gt 0 ] || return 0
    cat "${files[@]}" | awk '/^[[:space:]]*(#|@|set[[:space:]]|$)/ {next}
        { i = 1; if ($1 ~ /^(ndx|v2|v3)$/) i = 2; u = $i; sub(/\/+$/, "", u)
          if (i == NF) print u; else for (k = i + 1; k <= NF; k++) print u "/" $k }'
}
# Alpine's community repository, when it isn't on yet: its address (most of what Monolith wants is
# there, and setup-alpine leaves it commented out unless asked). It's the one next to main, of the same
# release, from whichever mirror. 1: it's on; 2: no main to go by
apk_community_wanted() {
    local main rel
    main="$(apk_repo_lines | grep '/main$' | head -n 1)"
    if [ -z "$main" ]; then apk_repo_lines | grep -q '/community$' && return 1; return 2; fi
    main="${main%/main}"; rel="${main##*/}"
    apk_repo_lines | grep '/community$' | awk -F/ -v r="$rel" '$(NF-1) == r {f = 1} END {exit !f}' && return 1
    echo "$main/community"
}
apk_community_on() {
    local f=/etc/apk/repositories want re
    want="$(apk_community_wanted)"
    case $? in
        1) return 0 ;;
        2) install_warn "Alpine's community repository couldn't be found or turned on (no main repository in apk's lists to go by). Many of Monolith's packages are only there: add it to /etc/apk/repositories, then run the installer again."
           return 1 ;;
    esac
    echo -e "\e[36m[ INFO ]\e[0m turning on Alpine's community repository"
    re="${want//./\\.}/?"
    if grep -qsE "^#[[:space:]]*$re\$" "$f"; then
        # (its own line, commented out: the # taken off)
        sudo sed -i -E "s|^#[[:space:]]*($re)\$|\1|" "$f"
    else
        { [ ! -s "$f" ] || [ -z "$(tail -c 1 "$f")" ] || echo; echo "$want"; } | sudo tee -a "$f" >/dev/null
    fi
    apk_community_wanted >/dev/null || return 0
    install_warn "Alpine's community repository couldn't be turned on in /etc/apk/repositories. Many of Monolith's packages are only there."
    return 1
}

pm_bootstrap_install() {
    apk_split "$@"
    apk_install "${APK_PKGS[@]}"
    apk_gnubin
}

# no AUR helper here (Chimera: gsed linked, it may have been there already)
pm_bootstrap_helper() { apk_gnubin; return 0; }

pm_full_upgrade() {
    echo -e "\n\e[36m[ INFO ]\e[0m $(t "installer.deps.syncing" "cmd=apk upgrade")"
    sudo apk upgrade -U || true
}

PM_BATCH_LEFT=()
pm_install_batch() {
    apk_split "$@"
    local srcs=("${APK_SRCS[@]}") flatpaks=("${APK_FLATPAKS[@]}") s
    if [ ${#APK_PKGS[@]} -gt 0 ]; then
        echo -e "\e[36m[ INFO ]\e[0m Installing ${#APK_PKGS[@]} packages with apk\n"
        apk_install "${APK_PKGS[@]}" || true
    fi
    for s in "${APK_NONE[@]}"; do echo -e "\e[33m[ WARN ]\e[0m $s isn't available for $APK_OS"; done
    for s in "${srcs[@]}"; do apk_src_installed "$s" || apk_build_src "$s" "${SAFE_JOBS:-2}" || true; done
    for s in "${flatpaks[@]}"; do apk_flatpak "$s" || true; done
    # (Chimera: GNU sed may have come in this batch)
    apk_gnubin
    # (what Alpine has no package for was said above, once: not tried again one by one and called a failure)
    local left=() p
    for p in $(pm_missing_pkgs "$@"); do [ "$(apk_spec "$p")" = none ] || left+=("$p"); done
    PM_BATCH_LEFT=("${left[@]}")
}

pm_install_pkg() {
    local spec
    spec="$(apk_spec "$1")"
    case "$spec" in
        "") return 0 ;;
        none) echo "$1 isn't available for $APK_OS"; return 1 ;;
        unknown:*) echo "No $APK_OS package known for $1"; return 1 ;;
        src:*) apk_build_src "${spec#src:}" "${2:-2}" ;;
        flatpak:*) apk_flatpak "${spec#flatpak:}" ;;
        *) apk_split "$1"; apk_install "${APK_PKGS[@]}" && pm_is_installed "$1" ;;
    esac
}

# a Flathub app, for you (pm.sh)
apk_flatpak() {
    apk_flatpak_installed "$1" && return 0
    command -v flatpak &>/dev/null || apk_install flatpak || return 1
    pm_flatpak_user "$1"
}

# --- what Alpine doesn't package, built from its source -------------------------------------------
apk_build_src() {
    local name="$1" jobs="${2:-2}" build root rc=1
    build="${XDG_CACHE_HOME:-$HOME/.cache}/monolith-src/$name"
    root="$build/root"
    rm -rf "$build" && mkdir -p "$root/bin" || return 1
    case "$name" in
        mango | driftwm | umbriel)
            # (compositors, built in /usr/local with what they need: wmsrc.sh)
            rm -rf "$build"
            wm_build_src "$name" "$jobs"
            return
            ;;
        matugen)
            # (a Rust crate: cargo builds the newest release; --locked, with the versions it was tested with)
            if [ "$APK_CHIMERA" = true ]; then apk_install clang rust cargo pkgconf >/dev/null || return 1
            else apk_install build-base rust cargo pkgconf >/dev/null || return 1; fi
            CARGO_BUILD_JOBS="$jobs" cargo install --locked --root "$root" matugen && rc=0
            ;;
        wl-clip-persist)
            # (not on crates.io: from its repository)
            apk_install build-base rust cargo pkgconf wayland-dev git >/dev/null || return 1
            CARGO_BUILD_JOBS="$jobs" cargo install --locked --root "$root" --git https://github.com/Linus789/wl-clip-persist wl-clip-persist && rc=0
            ;;
        cliphist)
            apk_install go >/dev/null || return 1
            GOBIN="$root/bin" GOPATH="$build/go" GOFLAGS=-modcacherw go install go.senan.xyz/cliphist@latest && rc=0
            ;;
        wooz)
            apk_install build-base meson ninja pkgconf wayland-dev wayland-protocols git >/dev/null || return 1
            git clone --depth 1 https://github.com/negrel/wooz.git "$build/src" \
                && meson setup "$build/build" "$build/src" --prefix "$root" --bindir bin --buildtype release \
                && ninja -C "$build/build" && ninja -C "$build/build" install && rc=0
            ;;
        cava)
            # (its newest release; PipeWire and PulseAudio input, FFTW for the bars)
            apk_install build-base autoconf automake libtool pkgconf git fftw-dev iniparser-dev pipewire-dev \
                pulseaudio-dev alsa-lib-dev >/dev/null || return 1
            local tag
            tag=$(git ls-remote --tags --refs https://github.com/karlstav/cava.git 2>/dev/null \
                | sed -n 's|.*refs/tags/\([0-9][0-9.]*\)$|\1|p' | sort -V | tail -n 1)
            git clone --depth 1 ${tag:+--branch "$tag"} https://github.com/karlstav/cava.git "$build/src" \
                && ( cd "$build/src" && ./autogen.sh >/dev/null && ./configure --prefix="$root" >/dev/null \
                    && make -j "$jobs" >/dev/null && make install >/dev/null ) && rc=0
            ;;
        qt6ct)
            # (Qt's theme settings for Qt 6 apps: the trialuser02 project, which Arch's qt6ct is)
            apk_install build-base cmake samurai git qt6-qtbase-dev qt6-qtbase-private-dev qt6-qttools-dev >/dev/null || return 1
            git clone --depth 1 https://www.opencode.net/trialuser/qt6ct.git "$build/src" 2>/dev/null \
                || git clone --depth 1 https://github.com/trialuser02/qt6ct.git "$build/src" || { rm -rf "$build"; return 1; }
            # (Alpine's Qt names its tools' places per build type only (IMPORTED_LOCATION_RELWITHDEBINFO):
            # qt6ct asks for the plain one and finds nothing. LOCATION gives whichever there is)
            sed -i 's/\(Qt6::[a-z]*\) IMPORTED_LOCATION)/\1 LOCATION)/' "$build/src/CMakeLists.txt"
            local lrel=""
            [ -x /usr/lib/qt6/bin/lrelease ] && lrel=/usr/lib/qt6/bin/lrelease
            PATH="/usr/lib/qt6/bin:$PATH" cmake -S "$build/src" -B "$build/build" -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX=/usr/local \
                ${lrel:+-DQT_LRELEASE_EXECUTABLE="$lrel"} >/dev/null \
                && cmake --build "$build/build" -j "$jobs" >/dev/null && sudo cmake --install "$build/build" >/dev/null && rc=0
            rm -rf "$build"
            [ $rc = 0 ] && [ -x /usr/local/bin/qt6ct ]
            return
            ;;
        *) rm -rf "$build"; return 1 ;;
    esac
    [ $rc = 0 ] && [ -x "$root/bin/$name" ] && sudo install -m 755 "$root/bin/$name" "/usr/local/bin/$name" || rc=1
    rm -rf "$build"
    return $rc
}

# the login screen's display server: Alpine's sddm runs its greeter on X (xorg-server), or on weston
# (Alpine's weston is only its middle: the part that draws on a screen and the one that shows a single
# window are packages of their own. Without them the login screen never came, only a black one)
APK_WESTON_PARTS=(weston-backend-drm weston-shell-kiosk)
pm_sddm_pkgs() {
    if [ "${SDDM_WAYLAND:-false}" != true ]; then echo xorg-server; return; fi
    echo weston
    [ "${APK_CHIMERA:-false}" = true ] || printf '%s\n' "${APK_WESTON_PARTS[@]}"
}

# Taking out another login manager: only when nothing else needs it (switched off is enough then)
pm_remove_pkg() {
    local spec w
    spec="$(apk_spec "$1")"
    case "$spec" in "" | none | unknown:* | src:* | flatpak:*) return 0 ;; esac
    for w in $spec; do
        w="${w%%|*}"
        apk_pkg_installed "$w" || continue
        # ("x was required by:" and nothing after it: nothing needs it)
        [ -z "$(apk info -r "$w" 2>/dev/null | sed '1d;/^$/d')" ] || continue
        sudo apk del "$w" >/dev/null 2>&1 || true
    done
}

pm_remove_conflicting_pkg() { return 0; }
