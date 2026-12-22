#!/usr/bin/env bash
# DriftWM and Umbriel built from their source, where the system has no package for them (only Arch
# packages them; Gentoo has Umbriel in GURU), and on Debian niri and its xwayland-satellite too. Linux only: both need Linux's input and session
# libraries. Installed in /usr/local like the mango build: the compositor, its login entry and what
# its own install puts beside it

# where a build is possible: a package manager that brings the headers it needs
wm_src_possible() {
    [ "$(uname -s)" = Linux ] || return 1
    case "${PM_NAME:-}" in pacman | dnf | zypper | apt | xbps | apk | portage) return 0 ;; *) return 1 ;; esac
}

# Rust's cargo, for DriftWM and Bedrock: a rustup one is used when there's one; else the system's.
# 1: none that runs (and what it says)
wm_need_cargo() {
    if ! command -v cargo >/dev/null 2>&1; then
        [ -x "$HOME/.cargo/bin/cargo" ] && PATH="$HOME/.cargo/bin:$PATH"
    fi
    if ! command -v cargo >/dev/null 2>&1; then
        echo "  Rust is needed to build it; installing it"
        if [ "$PM_NAME" = portage ]; then sudo emerge --ask=n --noreplace virtual/rust || return 1
        else pm_install_pkg rust || return 1; fi
        hash -r
    fi
    if cargo --version >/dev/null 2>&1; then
        # (Debian 13: a Rust that's there, but too old)
        if declare -f pm_rust_ready >/dev/null; then pm_rust_ready; return; fi
        return 0
    fi
    # (rustup there with no toolchain chosen: its cargo is only a stub that fails; stable it is)
    if command -v rustup >/dev/null 2>&1; then
        rustup default stable >/dev/null 2>&1 || rustup toolchain install stable --profile minimal
        cargo --version >/dev/null 2>&1 && return 0
    fi
    echo "  Rust's cargo doesn't run here ($(command -v cargo || echo "not found")): $(cargo --version 2>&1 | head -n 1)"
    return 1
}

# the headers and tools a build needs, in the package manager's own names
wm_src_deps() {
    local what="$1" p=() opt=() chimera="${APK_CHIMERA:-false}"
    case "$what:$PM_NAME" in
        driftwm:pacman) p=(base-devel git seatd libinput libdisplay-info mesa libxkbcommon libdrm wayland) ;;
        driftwm:dnf) p=(gcc git pkgconf-pkg-config libinput-devel libseat-devel systemd-devel mesa-libgbm-devel mesa-libEGL-devel libdisplay-info-devel libxkbcommon-devel libdrm-devel wayland-devel) ;;
        driftwm:zypper) p=(gcc git-core pkgconf-pkg-config libinput-devel seatd-devel systemd-devel libgbm-devel Mesa-libEGL-devel libdisplay-info-devel libxkbcommon-devel libdrm-devel wayland-devel) ;;
        driftwm:apt) p=(gcc git pkgconf libinput-dev libseat-dev libudev-dev libgbm-dev libegl-dev libdisplay-info-dev libxkbcommon-dev libdrm-dev libwayland-dev libpixman-1-dev) ;;
        # (clang: its libclang makes the bindings to PipeWire and xcb while they build)
        niri:apt) p=(gcc git pkgconf clang libclang-dev libudev-dev libgbm-dev libxkbcommon-dev libegl-dev libwayland-dev libinput-dev libdbus-1-dev libsystemd-dev libseat-dev libpipewire-0.3-dev libpango1.0-dev libdisplay-info-dev libpixman-1-dev) ;;
        xwayland-satellite:apt) p=(gcc git pkgconf clang libclang-dev libxcb1-dev libxcb-cursor-dev xwayland) ;;
        driftwm:xbps) p=(gcc git pkg-config libinput-devel libseat-devel eudev-libudev-devel MesaLib-devel libdisplay-info-devel libxkbcommon-devel libdrm-devel wayland-devel) ;;
        driftwm:apk)
            if [ "$chimera" = true ]; then p=(clang git pkgconf libinput-devel libseat-devel udev-devel mesa-devel libdisplay-info-devel libxkbcommon-devel libdrm-devel wayland-devel)
            else p=(build-base git pkgconf libinput-dev libseat-dev eudev-dev mesa-dev libdisplay-info-dev libxkbcommon-dev libdrm-dev wayland-dev); fi ;;
        driftwm:portage) p=(dev-vcs/git dev-libs/libinput sys-auth/seatd media-libs/libdisplay-info media-libs/mesa x11-libs/libxkbcommon x11-libs/libdrm dev-libs/wayland) ;;
        umbriel:pacman) p=(base-devel git meson ninja wlroots0.20 tomlplusplus nlohmann-json libei lcms2 cairo pango libxcb xcb-util-wm wayland wayland-protocols libdisplay-info libinput seatd jemalloc xorg-xwayland) ;;
        # (Fedora's wlroots is older than 0.20 and its libdisplay-info older than 0.3: those two
        # are built inside Umbriel's build, needing what wlroots itself needs)
        umbriel:dnf) p=(gcc-c++ git meson ninja-build pkgconf-pkg-config wayland-devel wayland-protocols-devel libxkbcommon-devel libinput-devel libeis-devel pixman-devel tomlplusplus-devel json-devel cairo-devel pango-devel libdrm-devel libdisplay-info-devel systemd-devel lcms2-devel libxcb-devel xcb-util-wm-devel xcb-util-renderutil-devel xcb-util-errors-devel mesa-libgbm-devel mesa-libEGL-devel libglvnd-devel libseat-devel libliftoff-devel hwdata-devel jemalloc-devel xorg-x11-server-Xwayland xorg-x11-server-Xwayland-devel) ;;
        umbriel:zypper) p=(gcc-c++ git-core meson ninja pkgconf-pkg-config wayland-devel wayland-protocols-devel libxkbcommon-devel libinput-devel libei-devel libpixman-1-0-devel tomlplusplus-devel nlohmann_json-devel cairo-devel pango-devel libdrm-devel libdisplay-info-devel systemd-devel liblcms2-devel libxcb-devel xcb-util-wm-devel libgbm-devel Mesa-libEGL-devel Mesa-libGLESv2-devel seatd-devel wlroots-devel jemalloc-devel xwayland xwayland-devel) ;;
        # (its wlroots, scenefx for mango: built too where the system has no 0.20)
        umbriel:apt) p=(g++ git meson ninja-build pkgconf libwayland-dev libwayland-bin wayland-protocols libxkbcommon-dev libinput-dev libeis-dev libei-dev libpixman-1-dev libtomlplusplus-dev nlohmann-json3-dev libcairo2-dev libpango1.0-dev libdrm-dev libdisplay-info-dev libudev-dev libsystemd-dev liblcms2-dev libxcb1-dev libxcb-icccm4-dev libxcb-ewmh-dev libxcb-res0-dev libxcb-xinput-dev libxcb-composite0-dev libxcb-render-util0-dev libxcb-errors-dev libgbm-dev libegl-dev libgles-dev libseat-dev libliftoff-dev hwdata libjemalloc-dev xwayland); opt=(libwlroots-0.20-dev) ;;
        umbriel:xbps) p=(gcc git meson ninja pkg-config wayland-devel wayland-protocols libxkbcommon-devel libinput-devel libei-devel pixman-devel tomlplusplus-devel json-c++ cairo-devel pango-devel libdrm-devel libdisplay-info-devel eudev-libudev-devel lcms2-devel libxcb-devel xcb-util-wm-devel MesaLib-devel libglvnd-devel libseat-devel wlroots0.20-devel jemalloc-devel xorg-server-xwayland) ;;
        umbriel:apk)
            # (Chimera has no toml++: it's fetched by the build)
            if [ "$chimera" = true ]; then p=(clang git meson ninja pkgconf cmake wayland-devel wayland-protocols libxkbcommon-devel libinput-devel libei-devel pixman-devel nlohmann-json cairo-devel pango-devel libdrm-devel libdisplay-info-devel udev-devel lcms2-devel libxcb-devel xcb-util-wm-devel mesa-devel libseat-devel wlroots0.20-devel xwayland)
            else p=(build-base git meson samurai pkgconf wayland-dev wayland-protocols libxkbcommon-dev libinput-dev libei-dev pixman-dev tomlplusplus-dev nlohmann-json cairo-dev pango-dev libdrm-dev libdisplay-info-dev eudev-dev lcms2-dev libxcb-dev xcb-util-wm-dev mesa-dev libseat-dev wlroots0.20-dev xwayland); fi ;;
        # (mango: wlroots 0.20 and scenefx 0.5 from the system where it has them (Fedora 44 on,
        # Void), else built inside its build)
        mango:pacman) p=(base-devel git meson ninja wlroots0.20 scenefx libinput libdrm libxkbcommon pixman pcre2 cjson pango libxcb xcb-util-wm wayland wayland-protocols xorg-xwayland) ;;
        mango:dnf) p=(gcc git meson ninja-build pkgconf-pkg-config wayland-devel wayland-protocols-devel libinput-devel libdrm-devel libxkbcommon-devel pixman-devel pcre2-devel cjson-devel pango-devel cairo-devel libglvnd-devel mesa-libgbm-devel mesa-libEGL-devel libxcb-devel xcb-util-wm-devel xcb-util-renderutil-devel xcb-util-errors-devel libseat-devel libdisplay-info-devel libliftoff-devel hwdata-devel systemd-devel xorg-x11-server-Xwayland xorg-x11-server-Xwayland-devel); opt=(wlroots-devel scenefx-devel) ;;
        # (its wlroots-devel is 0.20's; scenefx is built inside mango's build)
        mango:zypper) p=(gcc git-core meson ninja pkgconf-pkg-config wayland-devel wayland-protocols-devel wlroots-devel libinput-devel libdrm-devel libxkbcommon-devel libpixman-1-0-devel pcre2-devel cJSON-devel pango-devel cairo-devel libgbm-devel Mesa-libEGL-devel Mesa-libGLESv2-devel libxcb-devel xcb-util-wm-devel xcb-util-renderutil-devel xcb-util-errors-devel seatd-devel libdisplay-info-devel systemd-devel hwdata xwayland xwayland-devel) ;;
        mango:apt) p=(gcc git meson ninja-build pkgconf libwayland-dev libwayland-bin wayland-protocols libinput-dev libdrm-dev libxkbcommon-dev libpixman-1-dev libpcre2-dev libcjson-dev libpango1.0-dev libcairo2-dev libgbm-dev libegl-dev libgles-dev libxcb1-dev libxcb-icccm4-dev libxcb-ewmh-dev libxcb-res0-dev libxcb-xinput-dev libxcb-composite0-dev libxcb-render-util0-dev libxcb-errors-dev libseat-dev libdisplay-info-dev libliftoff-dev hwdata libudev-dev libsystemd-dev xwayland); opt=(libwlroots-0.20-dev) ;;
        mango:xbps) p=(gcc git meson ninja pkg-config wayland-devel wayland-protocols wlroots0.20-devel scenefx-devel libinput-devel libdrm-devel libxkbcommon-devel pixman-devel pcre2-devel cJSON-devel pango-devel libglvnd-devel libxcb-devel xcb-util-wm-devel xorg-server-xwayland) ;;
        mango:apk)
            if [ "$chimera" = true ]; then p=(clang git meson ninja pkgconf wayland-devel wayland-protocols wlroots0.20-devel libinput-devel libdrm-devel libxkbcommon-devel pixman-devel pcre2-devel cjson-devel pango-devel mesa-devel libxcb-devel xcb-util-wm-devel xcb-util-renderutil-devel libdisplay-info-devel libseat-devel udev-devel xwayland)
            else p=(build-base git meson samurai pkgconf wayland-dev wayland-protocols wlroots0.20-dev libinput-dev libdrm-dev libxkbcommon-dev pixman-dev pcre2-dev cjson-dev pango-dev mesa-dev libxcb-dev xcb-util-wm-dev xwayland); opt=(scenefx-dev); fi ;;
        *) return 0 ;;
    esac
    # (the ones only newer releases have, each on its own: missing is fine, the build brings them)
    local o
    for o in "${opt[@]}"; do
        case "$PM_NAME" in
            dnf) dnf_install "$o" >/dev/null 2>&1 ;;
            apk) apk_install "$o" >/dev/null 2>&1 ;;
            apt) apt_install "$o" >/dev/null 2>&1 ;;
        esac
    done
    case "$PM_NAME" in
        pacman) pm_pacman_install "${p[@]}" >/dev/null ;;
        dnf) dnf_install "${p[@]}" >/dev/null ;;
        zypper) zypper_install "${p[@]}" >/dev/null ;;
        apt) apt_install "${p[@]}" >/dev/null ;;
        xbps) xbps_install "${p[@]}" >/dev/null ;;
        apk) apk_install "${p[@]}" >/dev/null ;;
        portage) sudo emerge --ask=n --noreplace "${p[@]}" >/dev/null ;;
    esac
}

# a project's newest release tag (vX.Y or X.Y, the newest by its number), "" when it has none.
# 1: it couldn't be asked (tried three times)
wm_src_tag() {
    local refs try
    for try in 1 2 3; do
        refs="$(GIT_TERMINAL_PROMPT=0 git ls-remote --tags --refs "$1" 2>/dev/null)" && break
        [ "$try" = 3 ] && return 1
        sleep "$((try * 2))"
    done
    sed -n 's|.*refs/tags/\(v\{0,1\}\)\([0-9][0-9.]*\)$|\2 \1\2|p' <<< "$refs" | sort -V | tail -n 1 | cut -d ' ' -f 2
}
# its newest release's source, in a folder; a project with no release yet: its newest source (said)
wm_src_get() {
    local name="$1" url="$2" to="$3" tag
    if ! tag="$(wm_src_tag "$url")"; then
        echo "  $name: its releases couldn't be looked up (no connection to ${url%/*}?); nothing built"
        return 1
    fi
    if [ -n "$tag" ]; then echo "  ($name $tag)"; else echo "  $name: no release found, so its newest source is built, which may be unfinished"; fi
    git -c advice.detachedHead=false clone -q --depth 1 ${tag:+--branch "$tag"} "$url" "$to"
}

# DriftWM from a build whose install stopped halfway: the program is there, but not the session script
# or the login entry it's started by. (Only the one in /usr/local, where the build puts it)
wm_src_partial() {
    [ "$1" = driftwm ] && [ "$(command -v driftwm 2>/dev/null)" = /usr/local/bin/driftwm ] || return 1
    ! { command -v driftwm-session >/dev/null 2>&1 \
        && { [ -f /usr/local/share/wayland-sessions/driftwm.desktop ] || [ -f /usr/share/wayland-sessions/driftwm.desktop ]; }; }
}

# The libraries a compositor needs that the system lacks or has too old (Fedora 43: wlroots 0.20,
# libdisplay-info 0.3; Chimera: scenefx 0.5), built once into a folder of Monolith's own, apart from
# the system's: the compositor finds them there (its run path), nothing else sees them. Built inside
# each compositor's build instead, Umbriel's build refused them and mango's two copies of wlroots
# clashed. Their settings go in WM_SUB_OPTS
WM_LIBS=/usr/local/lib/monolith-wm
wm_lib() {
    local build="$1" name="$2" url="$3" rev="$4" b="$1/lib-$2"
    shift 4
    echo "  ($name: building it too, this system's is missing or too old)"
    git -c advice.detachedHead=false clone -q --depth 1 --branch "$rev" "$url" "$b/src" \
        && meson setup "$b/build" "$b/src" --prefix "$WM_LIBS" --libdir lib --buildtype release \
            -Dc_link_args="-Wl,-rpath,$WM_LIBS/lib" -Dcpp_link_args="-Wl,-rpath,$WM_LIBS/lib" "$@" >"$b/setup.log" 2>&1 \
        && ninja -j "${WM_JOBS:-2}" -C "$b/build" >"$b/build.log" 2>&1 \
        && sudo meson install -C "$b/build" >"$b/install.log" 2>&1 && return 0
    tail -n 15 "$b/setup.log" "$b/build.log" "$b/install.log" 2>/dev/null | sed 's/^/    /'
    return 1
}
wm_libs() {
    local build="$1" want_fx="${2:-false}" tag
    export PKG_CONFIG_PATH="$WM_LIBS/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
    WM_SUB_OPTS=()
    if ! pkg-config --atleast-version=0.3.0 libdisplay-info 2>/dev/null; then
        wm_lib "$build" libdisplay-info https://gitlab.freedesktop.org/emersion/libdisplay-info.git 0.3.0 || return 1
    fi
    if ! pkg-config --atleast-version=0.20.1 wlroots-0.20 2>/dev/null; then
        tag=$(git ls-remote --tags --refs https://gitlab.freedesktop.org/wlroots/wlroots.git 2>/dev/null | sed -n 's|.*refs/tags/\(0\.20\.[0-9]*\)$|\1|p' | sort -V | tail -n 1)
        wm_lib "$build" wlroots https://gitlab.freedesktop.org/wlroots/wlroots.git "${tag:-0.20.2}" \
            -Dexamples=false -Drenderers=gles2 -Dbackends=drm,libinput -Dxwayland=enabled || return 1
    fi
    # (scenefx's headers use glibc's __always_inline, which musl (Chimera, Alpine) hasn't: given
    # to it and to mango, which reads them)
    local fx_c=()
    [ "$want_fx" = true ] && ldd --version 2>&1 | grep -qi musl && fx_c=("-Dc_args=-D__always_inline=__attribute__((always_inline))inline")
    if [ "$want_fx" = true ] && ! pkg-config --atleast-version=0.5.0 scenefx-0.5 2>/dev/null; then
        wm_lib "$build" scenefx https://github.com/wlrfx/scenefx.git 0.5 -Dexamples=false "${fx_c[@]}" || return 1
    fi
    WM_SUB_OPTS+=("${fx_c[@]}")
    # (the compositor finds them in Monolith's folder)
    wm_rpath
    return 0
}

# (once: the compositor finds what's in Monolith's folder)
wm_rpath() {
    [ -d "$WM_LIBS/lib" ] || return 0
    [[ " ${WM_SUB_OPTS[*]} " == *" -Dcpp_link_args="* ]] && return 0
    WM_SUB_OPTS+=(-Dc_link_args="-Wl,-rpath,$WM_LIBS/lib" -Dcpp_link_args="-Wl,-rpath,$WM_LIBS/lib")
}

# configured, built and installed in /usr/local (its settings in /etc); what went wrong shown
wm_meson() {
    local build="$1" src="$2"; shift 2
    if meson setup "$build/build" "$src" --prefix /usr/local --sysconfdir /etc --buildtype release \
            "${WM_SUB_OPTS[@]}" "$@" >"$build/setup.log" 2>&1 \
        && ninja -j "${WM_JOBS:-2}" -C "$build/build" >"$build/build.log" 2>&1 \
        && sudo meson install -C "$build/build" --skip-subprojects >"$build/install.log" 2>&1; then
        return 0
    fi
    tail -n 15 "$build/setup.log" "$build/build.log" "$build/install.log" 2>/dev/null | sed 's/^/    /'
    return 1
}

wm_build_src() {
    local name="$1" jobs="${2:-${SAFE_JOBS:-2}}" build rc=1 had=false
    wm_src_possible || return 1
    [ -e "/usr/local/bin/$name" ] && had=true
    WM_JOBS=$jobs WM_SUB_OPTS=()
    # (Monolith's folder of libraries is searched only inside this build: one build after another
    # (Umbriel, then DriftWM) linked DriftWM to a library it then couldn't find)
    local PKG_CONFIG_PATH="${PKG_CONFIG_PATH:-}"
    export PKG_CONFIG_PATH
    build="${XDG_CACHE_HOME:-$HOME/.cache}/monolith-src/$name"
    rm -rf "$build" && mkdir -p "$build" || return 1
    case "$name" in
        driftwm)
            echo "  DriftWM: building it from its source (a few minutes)..."
            wm_src_deps driftwm || { echo "  DriftWM: what it needs to build couldn't be installed"; rm -rf "$build"; return 1; }
            wm_need_cargo || { rm -rf "$build"; return 1; }
            if wm_src_get DriftWM https://github.com/malbiruk/driftwm.git "$build/src"; then
                # (Monolith's fixes, each when it still applies to this version: a client sending fast
                # (a high-rate mouse) was dropped at 4 KB of events; the resize arrows stuck over the shell;
                # its shortcuts ran even while Settings recorded a new one's keys (inhibit patch))
                local fix
                for fix in "$MODULES_DIR"/patches/driftwm-*.patch; do
                    [ -f "$fix" ] && (cd "$build/src" && git apply --check "$fix" 2>/dev/null && git apply "$fix")
                done
                local lowmem=false mem_kb=0
                [ -r /proc/meminfo ] && mem_kb=$(awk '/^MemTotal:/ {print $2}' /proc/meminfo)
                [ "${mem_kb:-0}" -gt 0 ] && [ "$mem_kb" -lt 6291456 ] && lowmem=true
                if (cd "$build/src" && set -o pipefail \
                    && if [ "$lowmem" = true ]; then export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16; fi \
                    && CARGO_BUILD_JOBS="$jobs" CARGO_TARGET_DIR="$build/target" cargo build --release --locked 2>&1 | tail -n 3) \
                    && [ -x "$build/target/release/driftwm" ]; then
                    # (what its `make install` puts in place, without needing make. The program last: it's
                    # what says DriftWM is installed, and with it first, a copy that failed after it left
                    # a DriftWM that counted as there and couldn't be logged in to)
                    local s="$build/src/resources"
                    sudo install -Dm755 "$s/driftwm-session" /usr/local/bin/driftwm-session \
                        && sudo install -Dm644 "$s/driftwm.desktop" /usr/local/share/wayland-sessions/driftwm.desktop \
                        && sudo install -Dm644 "$s/driftwm-portals.conf" /usr/local/share/xdg-desktop-portal/driftwm-portals.conf \
                        && sudo install -Dm644 "$s/driftwm.service" /usr/local/lib/systemd/user/driftwm.service \
                        && sudo install -Dm644 "$s/driftwm-shutdown.target" /usr/local/lib/systemd/user/driftwm-shutdown.target \
                        && sudo install -Dm644 "$build/src/config.reference.toml" /etc/driftwm/config.reference.toml \
                        && sudo install -Dm755 "$build/target/release/driftwm" /usr/local/bin/driftwm \
                        && rc=0
                    [ $rc = 0 ] || echo "  DriftWM: built, but its files couldn't all be put in /usr/local"
                fi
            fi
            ;;
        niri | xwayland-satellite)
            echo "  $name: building it from its source (a few minutes)..."
            wm_src_deps "$name" || { echo "  $name: what it needs to build couldn't be installed"; rm -rf "$build"; return 1; }
            wm_need_cargo || { rm -rf "$build"; return 1; }
            local url=https://github.com/YaLTeR/niri.git
            [ "$name" = niri ] || url=https://github.com/Supreeeme/xwayland-satellite.git
            if wm_src_get "$name" "$url" "$build/src"; then
                local lowmem=false mem_kb=0
                [ -r /proc/meminfo ] && mem_kb=$(awk '/^MemTotal:/ {print $2}' /proc/meminfo)
                [ "${mem_kb:-0}" -gt 0 ] && [ "$mem_kb" -lt 6291456 ] && lowmem=true
                if (cd "$build/src" && set -o pipefail \
                    && if [ "$lowmem" = true ]; then export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16; fi \
                    && CARGO_BUILD_JOBS="$jobs" CARGO_TARGET_DIR="$build/target" cargo build --release --locked 2>&1 | tail -n 3) \
                    && [ -x "$build/target/release/$name" ]; then
                    # (niri: what its own packages put in place; the program last, as DriftWM's)
                    local s="$build/src/resources"
                    { [ "$name" != niri ] \
                        || { sudo install -Dm755 "$s/niri-session" /usr/local/bin/niri-session \
                            && sudo install -Dm644 "$s/niri.desktop" /usr/local/share/wayland-sessions/niri.desktop \
                            && sudo install -Dm644 "$s/niri-portals.conf" /usr/local/share/xdg-desktop-portal/niri-portals.conf \
                            && sudo install -Dm644 "$s/niri.service" /usr/local/lib/systemd/user/niri.service \
                            && sudo install -Dm644 "$s/niri-shutdown.target" /usr/local/lib/systemd/user/niri-shutdown.target; }; } \
                        && sudo install -Dm755 "$build/target/release/$name" "/usr/local/bin/$name" \
                        && rc=0
                    [ $rc = 0 ] || echo "  $name: built, but its files couldn't all be put in /usr/local"
                fi
            fi
            ;;
        umbriel)
            echo "  Umbriel: building it from its source (a few minutes)..."
            wm_src_deps umbriel || { echo "  Umbriel: what it needs to build couldn't be installed"; rm -rf "$build"; return 1; }
            command -v meson >/dev/null 2>&1 || { echo "  Umbriel: meson is needed to build it"; rm -rf "$build"; return 1; }
            if wm_src_get Umbriel https://github.com/noctalia-dev/umbriel.git "$build/src"; then
                local src="$build/src" opts=()
                wm_libs "$build" || { rm -rf "$build"; return 1; }
                # (Chimera has no toml++)
                if ! pkg-config --exists tomlplusplus 2>/dev/null; then
                    wm_lib "$build" tomlplusplus https://github.com/marzer/tomlplusplus.git v3.4.0 || { rm -rf "$build"; return 1; }
                fi
                if ! pkg-config --exists nlohmann_json 2>/dev/null; then
                    wm_lib "$build" nlohmann_json https://github.com/nlohmann/json.git v3.12.0 || { rm -rf "$build"; return 1; }
                fi
                wm_rpath
                # (jemalloc is for glibc builds only)
                ldd --version 2>&1 | grep -qi musl && opts+=(-Djemalloc=disabled)
                wm_meson "$build" "$src" -Dtests=disabled -Dharness=disabled "${opts[@]}" && rc=0
            fi
            ;;
        mango)
            echo "  mango: building it from its source (a few minutes)..."
            wm_src_deps mango || { echo "  mango: what it needs to build couldn't be installed"; rm -rf "$build"; return 1; }
            command -v meson >/dev/null 2>&1 || { echo "  mango: meson is needed to build it"; rm -rf "$build"; return 1; }
            if wm_src_get mango https://github.com/mangowm/mango.git "$build/src"; then
                local src="$build/src" opts=()
                # (scenefx too, its look (blur, shadows, round corners): Chimera and older Fedoras have none)
                wm_libs "$build" true || { rm -rf "$build"; return 1; }
                wm_meson "$build" "$src" "${opts[@]}" && rc=0
            fi
            ;;
        *) rm -rf "$build"; return 1 ;;
    esac
    rm -rf "$build"
    [ $rc = 0 ] && [ -x "/usr/local/bin/$name" ] && return 0
    # (an install that stopped halfway leaves no program that counts as installed)
    if [ "$had" = false ] && [ -e "/usr/local/bin/$name" ]; then sudo rm -f "/usr/local/bin/$name"; fi
    return 1
}
