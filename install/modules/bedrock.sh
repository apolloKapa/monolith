#!/usr/bin/env bash
# Bedrock, Monolith's own Wayland compositor (monolith/native/bedrock): the desktop picked first in
# the installer. Tiling, Hyprland-style and Drift layouts in one (Super+Alt+P), and it starts
# Monolith by itself. Linux and FreeBSD (built there: there's no release build for it).
#
# Installed as Strata is (files.sh): the release's build (bedrock-x86_64-linux, checked against its
# .sha256, built on Arch so it runs where the libraries are as new), else built here with cargo.
# Then its login-screen entry (root's: /usr/share/wayland-sessions/bedrock.desktop, starting
# ~/.local/bin/start-bedrock) and Monolith's keys for it. Nothing of another desktop is touched:
# they stay on the login screen beside it.

BEDROCK_BIN="$BIN_DIR/bedrock"
BEDROCK_START="$BIN_DIR/start-bedrock"
BEDROCK_ASSET="bedrock-x86_64-linux"
# (the login entry: in /usr/share, which every login manager reads; one made by hand in /usr/local
# before is updated where it is, so there aren't two)
BEDROCK_SESSION_MARK="# Made by Monolith's installer (Bedrock). monolith remove takes it out."

bedrock_present() { [ -x "$BEDROCK_BIN" ] || command -v bedrock >/dev/null 2>&1; }
# (it needs libinput, a seat and the kernel's graphics (DRM): Linux, and FreeBSD with drm-kmod,
# libudev-devd standing in for udev. OpenBSD has no libinput)
bedrock_installable() { case "$(uname -s)" in Linux | FreeBSD) return 0 ;; *) return 1 ;; esac; }
bedrock_session_file() {
    local f
    for f in /usr/local/share/wayland-sessions/bedrock.desktop /usr/share/wayland-sessions/bedrock.desktop; do
        [ -f "$f" ] && { echo "$f"; return; }
    done
    # (FreeBSD: the login screen reads /usr/local; /usr/share is the base system's)
    if [ "$(uname -s)" = FreeBSD ]; then echo /usr/local/share/wayland-sessions/bedrock.desktop
    else echo /usr/share/wayland-sessions/bedrock.desktop; fi
}

# what it needs on the system, Arch's names (the package maps turn them into the distro's; elsewhere
# the headers come with them, as it's usually built there): the seat, input, screens, Xwayland for
# X11 apps, the wlroots portal for screen sharing
bedrock_packages() {
    echo "seatd libinput libdisplay-info mesa pixman libxkbcommon libdrm wayland xorg-xwayland xdg-desktop-portal-wlr "
    # (FreeBSD: libudev's stand-in, for input and finding the screens)
    [ "${PM_NAME:-}" = fbsd ] && echo "libudev-devd "
    return 0
}

# (a running Bedrock keeps going on the old file: the new one goes next to it and is renamed over)
bedrock_put() {
    local src="$1" tmp
    mkdir -p "$BIN_DIR"
    tmp="$(mktemp "$BIN_DIR/.bedrock.XXXXXX")" || return 1
    cp "$src" "$tmp" && chmod 755 "$tmp" && mv -f "$tmp" "$BEDROCK_BIN" || { rm -f "$tmp"; return 1; }
}

# the build that came with this version's release, checked; 1: there isn't one, or it won't start
# here (a library older than Arch's, or missing): then it's built
bedrock_download() {
    local version="$1" dir url ok=1 proto="--proto =https"
    [ "$(uname -m)" = x86_64 ] && [ "$(uname -s)" = Linux ] || return 1
    [ -f /etc/alpine-release ] && return 1
    [ "${APK_CHIMERA:-false}" = true ] && return 1
    [ -n "$version" ] || return 1
    dir="$(mktemp -d)" || return 1
    url="${MONOLITH_NATIVE_URL:-https://github.com/$REPO_SLUG/releases/download/v$version}"
    [ -n "${MONOLITH_NATIVE_URL:-}" ] && proto=""
    if command -v curl >/dev/null 2>&1 \
        && curl -fsSL $proto --retry 2 --connect-timeout 10 -o "$dir/$BEDROCK_ASSET" "$url/$BEDROCK_ASSET" 2>/dev/null \
        && curl -fsSL $proto --retry 2 --connect-timeout 10 -o "$dir/$BEDROCK_ASSET.sha256" "$url/$BEDROCK_ASSET.sha256" 2>/dev/null; then
        ok=0
    elif command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1 \
        && gh release download "v$version" -R "$REPO_SLUG" -p "$BEDROCK_ASSET" -p "$BEDROCK_ASSET.sha256" -D "$dir" >/dev/null 2>&1; then
        ok=0
    fi
    if [ $ok = 0 ]; then
        local want got
        want="$(awk '{print $1; exit}' "$dir/$BEDROCK_ASSET.sha256")"
        got="$(sha256sum "$dir/$BEDROCK_ASSET" | awk '{print $1}')"
        if [ -z "$want" ] || [ "$want" != "$got" ]; then
            echo -e "  ${C_RED:-}Bedrock:${RESET:-} the download didn't match its checksum; building it instead"
            ok=1
        else
            chmod 755 "$dir/$BEDROCK_ASSET"
            # (--version only prints: it doesn't start a desktop. A missing or older library stops it here)
            if ! "$dir/$BEDROCK_ASSET" --version >/dev/null 2>&1; then
                echo "  Bedrock: the downloaded build doesn't run on this system's libraries; building it here"
                ok=1
            else
                bedrock_put "$dir/$BEDROCK_ASSET" || ok=1
            fi
        fi
    fi
    rm -rf "$dir"
    return $ok
}

# built from this version's source (the shell's step has usually made Rust ready already)
bedrock_build() {
    local src="$1/monolith/native/bedrock" target
    [ -f "$src/Cargo.toml" ] || return 1
    if ! command -v cargo >/dev/null 2>&1; then
        [ -x "$HOME/.cargo/bin/cargo" ] && PATH="$HOME/.cargo/bin:$PATH"
    fi
    if command -v cargo >/dev/null 2>&1 && ! cargo --version >/dev/null 2>&1 && command -v rustup >/dev/null 2>&1; then
        rustup default stable >/dev/null 2>&1 || rustup toolchain install stable --profile minimal || return 1
    fi
    if ! command -v cargo >/dev/null 2>&1; then
        echo "  Bedrock: Rust is needed to build it; installing it"
        if [ "$PM_NAME" = portage ]; then sudo emerge --ask=n --noreplace virtual/rust || return 1
        else pm_install_pkg rust || return 1; fi
    fi
    # (a C compiler and pkg-config: the libraries are found through pkg-config)
    case "$PM_NAME" in
        pacman) sudo pacman -S --needed --noconfirm base-devel >/dev/null 2>&1 || true ;;
        dnf) dnf_install gcc pkgconf-pkg-config >/dev/null || return 1 ;;
        xbps) xbps_install gcc pkg-config >/dev/null || return 1 ;;
        apk) if [ "${APK_CHIMERA:-false}" = true ]; then apk_install clang pkgconf >/dev/null || return 1; else apk_install build-base pkgconf >/dev/null || return 1; fi ;;
        # (FreeBSD: cc is the base system's; the libraries and their .pc files come in one package each)
        fbsd) fbsd_install pkgconf libudev-devd libinput libdisplay-info mesa-libs pixman libxkbcommon libdrm wayland seatd >/dev/null || return 1 ;;
    esac
    target="${XDG_CACHE_HOME:-$HOME/.cache}/monolith-bedrock-build"
    echo "  Bedrock: building it (a few minutes)..."
    local mem_kb=0 lowmem=false
    if [ -r /proc/meminfo ]; then mem_kb=$(awk '/^MemTotal:/ {print $2}' /proc/meminfo)
    else mem_kb=$(( $(sysctl -n hw.physmem 2>/dev/null || echo 0) / 1024 )); fi
    [ "${mem_kb:-0}" -gt 0 ] && [ "$mem_kb" -lt 6291456 ] && lowmem=true
    if (cd "$src" && set -o pipefail \
        && if [ "$lowmem" = true ]; then export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16; fi \
        && CARGO_TARGET_DIR="$target" cargo build --release --locked 2>&1 | tail -n 3); then
        [ -x "$target/release/bedrock" ] && bedrock_put "$target/release/bedrock" && return 0
    fi
    return 1
}

# its start script (your login profile, its log, a session bus) and the login screen's entry for it
bedrock_session() {
    local src="$1/monolith/native/bedrock/session" f tmp
    mkdir -p "$BIN_DIR"
    sed "s|\"\$HOME/.local/bin/bedrock\"|\"$BEDROCK_BIN\"|g" "$src/start-bedrock" > "$BEDROCK_START.new" \
        && chmod 755 "$BEDROCK_START.new" && mv -f "$BEDROCK_START.new" "$BEDROCK_START"
    f="$(bedrock_session_file)"
    # (one of your own, not Monolith's and not starting this start script: left as it is)
    if [ -f "$f" ] && ! grep -qsF "$BEDROCK_SESSION_MARK" "$f" && ! grep -qs "^Exec=.*start-bedrock" "$f"; then
        echo -e "  ${C_YELLOW:-}Bedrock:${RESET:-} $f is your own; left as it is"
        return 0
    fi
    tmp="$(mktemp)" || return 1
    {
        echo "$BEDROCK_SESSION_MARK"
        sed "s|^Exec=.*|Exec=$BEDROCK_START|" "$src/bedrock.desktop"
    } > "$tmp"
    if cmp -s "$tmp" "$f" 2>/dev/null; then rm -f "$tmp"; return 0; fi
    # (no install -D: FreeBSD's install has none)
    if sudo mkdir -p "$(dirname "$f")" && sudo install -m 644 "$tmp" "$f"; then
        echo -e "  ${C_GREEN:-}Bedrock:${RESET:-} on the login screen ($f)"
    else
        echo -e "  ${C_RED:-}Bedrock:${RESET:-} couldn't add it to the login screen ($f); \`monolith session bedrock\` starts it from a text console"
    fi
    rm -f "$tmp"
    return 0
}

# the step: Bedrock installed (downloaded, else built), its login entry, Monolith's keys for it
bedrock_install() {
    local root="$1" version="${2:-}"
    bedrock_installable || { echo -e "  ${C_YELLOW:-}Bedrock:${RESET:-} Linux and FreeBSD only; nothing changed"; return 1; }
    if bedrock_download "$version"; then
        echo -e "  ${C_GREEN:-}Bedrock:${RESET:-} installed ($version)"
    elif bedrock_build "$root"; then
        echo -e "  ${C_GREEN:-}Bedrock:${RESET:-} built and installed"
    elif [ -x "$BEDROCK_BIN" ]; then
        echo -e "  ${C_RED:-}Bedrock:${RESET:-} couldn't install this version's; the one already there stays"
    else
        echo -e "  ${C_RED:-}Bedrock:${RESET:-} couldn't download or build it. Your other desktops are as they were"
        return 1
    fi
    bedrock_session "$root"
    # (Monolith's keys for it, from its keymap: made again at each login too, by `monolith start --login`)
    python3 "$root/install/modules/bedrock_keys.py" >/dev/null 2>&1 || true
    declare -f session_dbus_hint >/dev/null && session_dbus_hint bedrock
    return 0
}
