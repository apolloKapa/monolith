#!/usr/bin/env bash
# Monolith's shell (monolith/native/bar): one program, the only shell (it replaced the
# Quickshell one). Installed to ~/.local/bin/monolith-bar from the release's own build
# (monolith-bar-x86_64-linux, checked against its .sha256), else built here with cargo (a few
# minutes; Rust and clang are installed for it).

NATIVE_FLAG="${XDG_CONFIG_HOME:-$HOME/.config}/monolith/native"
NATIVE_BIN="$BIN_DIR/monolith-bar"
NATIVE_ASSET="monolith-bar-x86_64-linux"

native_running() { pgrep -u "$(id -u)" -x monolith-bar >/dev/null 2>&1; }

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
    [ -n "$version" ] || return 1
    dir="$(mktemp -d)" || return 1
    # (MONOLITH_NATIVE_URL: somewhere else to download from, for tests)
    url="${MONOLITH_NATIVE_URL:-https://github.com/$REPO_SLUG/releases/download/v$version}"
    if command -v curl >/dev/null 2>&1 \
        && curl -fsSL --retry 2 --connect-timeout 10 -o "$dir/$NATIVE_ASSET" "$url/$NATIVE_ASSET" 2>/dev/null \
        && curl -fsSL --retry 2 --connect-timeout 10 -o "$dir/$NATIVE_ASSET.sha256" "$url/$NATIVE_ASSET.sha256" 2>/dev/null; then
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

native_have_libclang() {
    [ -n "${LIBCLANG_PATH:-}" ] && return 0
    compgen -G "/usr/lib/libclang.so*" >/dev/null || compgen -G "/usr/lib64/libclang.so*" >/dev/null \
        || compgen -G "/usr/lib/llvm/*/lib*/libclang.so*" >/dev/null || compgen -G "/usr/lib/x86_64-linux-gnu/libclang*.so*" >/dev/null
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
        else pm_install_pkg rust || return 1; fi
    fi
    # (the libraries it links: xkbcommon and PAM's headers come with the packages themselves on
    # Arch and Gentoo. PAM's bindings are made at build time with libclang: clang on Arch; on
    # Gentoo that's hours of building, so it's said instead of started)
    if ! native_have_libclang; then
        if [ "$PM_NAME" = portage ]; then
            echo "  native shell: building it needs clang (llvm-core/clang), which isn't installed"
            return 1
        fi
        pm_install_pkg clang || return 1
    fi
    target="${XDG_CACHE_HOME:-$HOME/.cache}/monolith-native-build"
    echo "  native shell: building it (a few minutes)..."
    # (pipefail: the build's own result, not tail's; an older binary left in the target folder
    # isn't taken for a new one)
    if (cd "$src" && set -o pipefail && CARGO_TARGET_DIR="$target" cargo build --release --locked 2>&1 | tail -n 3); then
        [ -x "$target/release/monolith-bar" ] && native_put "$target/release/monolith-bar" && return 0
    fi
    return 1
}

# the step: the release's build, else a build here. Neither: a build already there is kept (an
# older shell beats none), and it's said loudly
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
        command -v notify-send >/dev/null 2>&1 && notify-send -a Monolith -u critical "Monolith's shell wasn't updated" "This version's couldn't be downloaded or built; the one you had stays. monolith installer --update tries again" 2>/dev/null
        return 1
    fi
    echo -e "  ${C_RED:-}shell:${RESET:-} couldn't download or build it: Monolith has no shell until it's installed (monolith installer --update tries again)"
    command -v notify-send >/dev/null 2>&1 && notify-send -a Monolith -u critical "Monolith's shell couldn't be installed" "It couldn't be downloaded or built. monolith installer --update tries again" 2>/dev/null
    return 1
}
