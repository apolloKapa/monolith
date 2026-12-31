#!/usr/bin/env bash
# Monolith's shell (monolith/native/bar): one program, the only shell (it replaced the
# Quickshell one). Installed to ~/.local/bin/monolith-bar from the release's own build
# (monolith-bar-x86_64-linux, checked against its .sha256), else built here with cargo (a few
# minutes; Rust is installed for it).

NATIVE_FLAG="${XDG_CONFIG_HOME:-$HOME/.config}/monolith/native"
NATIVE_BIN="$BIN_DIR/monolith-bar"
NATIVE_ASSET="monolith-bar-x86_64-linux"

native_running() { pgrep -u "$(id -u)" -x monolith-bar >/dev/null 2>&1; }

# the running shell's own surroundings (which desktop it's in), before it's stopped: to start it there
# again from anywhere (no /proc on some BSDs: by this terminal's then)
SHELL_ENV=()
shell_env_keep() {
    local p e; SHELL_ENV=()
    for p in $(pgrep -u "$(id -u)" -x monolith-bar 2>/dev/null); do
        tr '\0' '\n' < "/proc/$p/environ" 2>/dev/null | grep -qE '^(WAYLAND_DISPLAY|DISPLAY)=.' || continue
        while IFS= read -r -d '' e; do SHELL_ENV+=("$e"); done < "/proc/$p/environ"
        return 0
    done
}
shell_back() {
    [ -x "$BIN_DIR/monolith" ] || return 1
    if [ ${#SHELL_ENV[@]} -gt 0 ]; then ( cd "$HOME" && env -i "${SHELL_ENV[@]}" "$BIN_DIR/monolith" start ) < /dev/null
    else "$BIN_DIR/monolith" start < /dev/null; fi
}

# (a running copy keeps going on the old file: the new one goes next to it and is renamed over)
native_put() {
    local src="$1" tmp
    mkdir -p "$BIN_DIR"
    tmp="$(mktemp "$BIN_DIR/.monolith-bar.XXXXXX")" || return 1
    cp "$src" "$tmp" && chmod 755 "$tmp" && mv -f "$tmp" "$NATIVE_BIN" || { rm -f "$tmp"; return 1; }
}

# the build that came with this version's release (vX.Y.Z), checked; 1: there isn't one
native_download() {
    local version="$1" dir url ok=1
    [ "$(uname -m)" = x86_64 ] || return 1
    # (the release's build is Linux's: OpenBSD and FreeBSD build their own below)
    [ "$(uname -s)" = Linux ] || return 1
    # (and a glibc one: musl systems (Alpine, Chimera, musl Void) build their own)
    declare -f pm_musl >/dev/null && pm_musl && return 1
    [ -f /etc/alpine-release ] && return 1
    [ "${APK_CHIMERA:-false}" = true ] && return 1
    [ -n "$version" ] || return 1
    dir="$(mktemp -d)" || return 1
    # (MONOLITH_NATIVE_URL: somewhere else to download from, for tests)
    url="${MONOLITH_NATIVE_URL:-https://github.com/$REPO_SLUG/releases/download/v$version}"
    # (a program that will run as you: fetched over https only, wherever a redirect points.
    # MONOLITH_NATIVE_URL, a test's own server, is taken as it is)
    local proto="--proto =https"
    [ -n "${MONOLITH_NATIVE_URL:-}" ] && proto=""
    if command -v curl >/dev/null 2>&1 \
        && curl -fsSL $proto --retry 2 --connect-timeout 10 -o "$dir/$NATIVE_ASSET" "$url/$NATIVE_ASSET" 2>/dev/null \
        && curl -fsSL $proto --retry 2 --connect-timeout 10 -o "$dir/$NATIVE_ASSET.sha256" "$url/$NATIVE_ASSET.sha256" 2>/dev/null; then
        ok=0
    elif command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1 \
        && gh release download "v$version" -R "$REPO_SLUG" -p "$NATIVE_ASSET" -p "$NATIVE_ASSET.sha256" -D "$dir" >/dev/null 2>&1; then
        ok=0
    fi
    if [ $ok = 0 ]; then
        # (the sum file is "<sum>  <name>"; only its sum is compared)
        local want got
        want="$(awk '{print $1; exit}' "$dir/$NATIVE_ASSET.sha256")"
        got="$(sha256sum "$dir/$NATIVE_ASSET" | awk '{print $1}')"
        if [ -z "$want" ] || [ "$want" != "$got" ]; then
            echo -e "  ${C_RED:-}native shell:${RESET:-} the download didn't match its checksum; not installed"
            ok=1
        else
            # (it has to run here at all: 0 or 1 are its answers, anything else is it failing)
            local rc
            chmod 755 "$dir/$NATIVE_ASSET"
            "$dir/$NATIVE_ASSET" check --json >/dev/null 2>&1; rc=$?
            if [ $rc -gt 1 ]; then
                echo -e "  ${C_RED:-}native shell:${RESET:-} the downloaded build doesn't run on this system"
                ok=1
            else
                native_put "$dir/$NATIVE_ASSET" || ok=1
            fi
        fi
    fi
    rm -rf "$dir"
    return $ok
}

# built from this version's source (Rust: rustup's or the system's cargo)
native_build() {
    local project_root="$1" src="$1/monolith/native/bar" target
    [ -f "$src/Cargo.toml" ] || return 1
    if ! command -v cargo >/dev/null 2>&1; then
        [ -x "$HOME/.cargo/bin/cargo" ] && PATH="$HOME/.cargo/bin:$PATH"
    fi
    # (rustup there with no toolchain chosen: its cargo is only a stub that fails; stable it is)
    if command -v cargo >/dev/null 2>&1 && ! cargo --version >/dev/null 2>&1 && command -v rustup >/dev/null 2>&1; then
        echo "  native shell: rustup has no Rust chosen yet; using stable"
        rustup default stable >/dev/null 2>&1 || rustup toolchain install stable --profile minimal || return 1
    fi
    if ! command -v cargo >/dev/null 2>&1; then
        echo "  native shell: Rust is needed to build it; installing it"
        # (as the installer gets Rust elsewhere: pacman's rust, Portage's virtual/rust)
        if [ "$PM_NAME" = portage ]; then sudo emerge --ask=n --noreplace virtual/rust || return 1
        # (OpenBSD: its room in /usr/local looked at first)
        else pm_install_pkg rust || return 1; fi
    fi
    if declare -f pm_rust_ready >/dev/null && ! pm_rust_ready; then return 1; fi
    # (the libraries it links, xkbcommon and PAM: their headers come with the packages themselves
    # on Arch and Gentoo; Fedora, openSUSE and Debian keep them in packages of their own, with the C compiler for the build
    # scripts. No clang: PAM is called directly, not through bindings made at build time)
    if [ "$PM_NAME" = dnf ]; then
        dnf_install gcc pkgconf-pkg-config pam-devel libxkbcommon-devel >/dev/null || return 1
    fi
    if [ "$PM_NAME" = zypper ]; then
        zypper_install gcc pkgconf-pkg-config pam-devel libxkbcommon-devel >/dev/null || return 1
    fi
    if [ "$PM_NAME" = apt ]; then
        apt_install gcc pkgconf libpam0g-dev libxkbcommon-dev >/dev/null || return 1
    fi
    # (Void keeps them in -devel packages too; on musl Void this is the only way to the shell)
    if [ "$PM_NAME" = xbps ]; then
        xbps_install gcc pkg-config pam-devel libxkbcommon-devel >/dev/null || return 1
    fi
    # (Alpine: the same, its names; the shell is always built here, musl)
    if [ "$PM_NAME" = apk ] && [ "${APK_CHIMERA:-false}" = true ]; then
        # (Chimera: -devel, and its compiler is clang (base-devel installs none))
        apk_install clang pkgconf linux-pam-devel libxkbcommon-devel >/dev/null || return 1
    elif [ "$PM_NAME" = apk ]; then
        apk_install build-base pkgconf linux-pam-dev libxkbcommon-dev >/dev/null || return 1
    fi
    # (FreeBSD: rust's package brings cargo; PAM is the base system's (OpenPAM), whose password
    # check needs root there: monolith-auth, built below, does it)
    if [ "$PM_NAME" = fbsd ]; then
        fbsd_install rust pkgconf libxkbcommon >/dev/null || return 1
        fbsd_build_auth_helper "$project_root" || echo "  native shell: monolith-auth couldn't be built; the lock screen can't check a password"
    fi
    # (OpenBSD: rust's package brings cargo; xkbcommon comes with the X sets. No PAM there: the lock
    # asks BSD Auth through monolith-auth, built below)
    if [ "$PM_NAME" = pkg ]; then
        pm_install_pkg rust >/dev/null || return 1
        pkg_build_auth_helper "$project_root" || echo "  native shell: monolith-auth couldn't be built; the lock screen can't check a password"
    fi
    target="${XDG_CACHE_HOME:-$HOME/.cache}/monolith-native-build"
    echo "  native shell: building it (a few minutes on a recent PC, longer on an older one)..."
    # (pipefail: the build's own result, not tail's; an older binary left in the target folder
    # isn't taken for a new one)
    # (OpenBSD: a login's memory for a program is 1.5 GB by default (login.conf's datasize), less
    # than rustc needs for the shell's one-unit LTO build. Raised to what the class allows; when that
    # is under 4 GB, the build is made in pieces without LTO, which needs far less)
    local lowmem=false
    if [ "$PM_NAME" = pkg ]; then
        ulimit -d "$(ulimit -H -d)" 2>/dev/null || true
        local d; d=$(ulimit -d)
        [ "$d" != unlimited ] && [ "$d" -lt 4194304 ] 2>/dev/null && lowmem=true
    fi
    # (a PC with under 6 GB of memory (an older laptop): the same lighter build, as one-unit LTO
    # there takes the better part of an hour and can run it out of memory)
    local mem_kb=0
    if [ -r /proc/meminfo ]; then mem_kb=$(awk '/^MemTotal:/ {print $2}' /proc/meminfo)
    else mem_kb=$(( $(sysctl -n hw.physmem 2>/dev/null || echo 0) / 1024 )); fi
    [ "${mem_kb:-0}" -gt 0 ] && [ "$mem_kb" -lt 6291456 ] && lowmem=true
    [ "$lowmem" = true ] && echo "  (a lighter build for this PC's memory; on an older processor it can still take 15 minutes or more)"
    # (the capture menu's text reader needs Rust 1.94; with an older one the shell is built without it,
    # and tesseract reads the text)
    local plain="" minor
    minor="$(cargo --version 2>/dev/null | sed -n 's/^cargo 1\.\([0-9]*\).*/\1/p')"
    if [ -n "$minor" ] && [ "$minor" -lt 94 ]; then
        plain="--no-default-features"
        echo "  (Rust 1.$minor: built without the new text reader, which needs 1.94; tesseract reads text instead)"
    fi
    if (cd "$src" && set -o pipefail \
        && if [ "$lowmem" = true ]; then export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16; fi \
        && CARGO_TARGET_DIR="$target" cargo build --release --locked $plain 2>&1 | tail -n 3); then
        [ -x "$target/release/monolith-bar" ] && native_put "$target/release/monolith-bar" && return 0
    fi
    return 1
}

# the step: the release's build, else a build here. Neither: a build already there is kept (an
# older shell beats none), and it's said loudly; none there at all: 1, and the installer stops
# (install.sh runs this before it removes anything of the old shell)
install_native() {
    local project_root="$1" version
    version="$(repo_version "$project_root")"
    # (the old switch: there's nothing to switch between now)
    rm -f "$NATIVE_FLAG"
    if native_download "$version"; then
        echo -e "  ${C_GREEN:-}shell:${RESET:-} installed ($version)"
        return 0
    fi
    if native_build "$project_root"; then
        echo -e "  ${C_GREEN:-}shell:${RESET:-} built and installed"
        return 0
    fi
    if [ -x "$NATIVE_BIN" ]; then
        echo -e "  ${C_RED:-}shell:${RESET:-} couldn't install this version's; the one already there stays"
        command -v notify-send >/dev/null 2>&1 && notify-send -a Monolith -u critical "Monolith's shell wasn't updated" "This version's couldn't be downloaded or built; the one you had stays. monolith install --update tries again" 2>/dev/null
        return 1
    fi
    # (none there yet: the installer stops before anything of the old shell is removed, and says so)
    echo -e "  ${C_RED:-}shell:${RESET:-} couldn't download or build it"
    return 1
}
