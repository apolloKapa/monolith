#!/usr/bin/env bash
# Bedrock, Monolith's own Wayland compositor (monolith/native/bedrock): the desktop picked first in
# the installer. Tiling, Hyprland-style and Drift layouts in one (Super+Alt+P), and it starts
# Monolith by itself. Linux and FreeBSD (built there: there's no release build for it).
#
# Installed as Strata is (files.sh): the release's build (bedrock-x86_64-linux, checked against its
# .sha256, built on Arch so it runs where the libraries are as new), else built here with cargo.
# Then its login-screen entry (root's: /usr/share/wayland-sessions/bedrock.desktop, starting
# /usr/local/bin/monolith-start-bedrock, which starts the ~/.local/bin/start-bedrock of whoever logs
# in) and Monolith's keys for it. Nothing of another desktop is touched: they stay on the login
# screen beside it.

BEDROCK_BIN="$BIN_DIR/bedrock"
BEDROCK_START="$BIN_DIR/start-bedrock"
BEDROCK_SHARED=/usr/local/bin/monolith-start-bedrock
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
    # (one line: what reads it takes the first. FreeBSD: libudev's stand-in, for input and finding the screens)
    echo "seatd libinput libdisplay-info mesa pixman libxkbcommon libdrm wayland xorg-xwayland xdg-desktop-portal-wlr $([ "${PM_NAME:-}" = fbsd ] && echo "libudev-devd ")"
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
    declare -f pm_musl >/dev/null && pm_musl && return 1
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
    # (Rust: wmsrc.sh)
    wm_need_cargo || return 1
    # (a C compiler and pkg-config: the libraries are found through pkg-config)
    case "$PM_NAME" in
        pacman) pm_pacman_install base-devel >/dev/null || true ;;
        dnf) dnf_install gcc pkgconf-pkg-config >/dev/null || return 1 ;;
        # (openSUSE and Debian: the headers are asked for only here)
        zypper) zypper_install gcc pkgconf-pkg-config seatd-devel libinput-devel systemd-devel libdisplay-info-devel libgbm-devel Mesa-libEGL-devel libpixman-1-0-devel libxkbcommon-devel libdrm-devel wayland-devel >/dev/null || return 1 ;;
        apt) apt_install gcc pkgconf libseat-dev libinput-dev libudev-dev libdisplay-info-dev libgbm-dev libegl-dev libpixman-1-dev libxkbcommon-dev libdrm-dev libwayland-dev >/dev/null || return 1 ;;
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
    # (without the debug information, as the ready-made one: it was 120 to 190 MB of the program)
    if (cd "$src" && set -o pipefail \
        && export CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_STRIP=true \
        && if [ "$lowmem" = true ]; then export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16; fi \
        && CARGO_TARGET_DIR="$target" cargo build --release --locked 2>&1 | tail -n 3); then
        [ -x "$target/release/bedrock" ] && bedrock_put "$target/release/bedrock" && return 0
    fi
    return 1
}

# what the login screen's entry starts: the entry is one for the whole PC, Bedrock is each account's
# own. The entry named the start script of the account that installed Bedrock last, and nobody else
# could log in to it then
bedrock_shared_start() {
    cat <<EOF
#!/bin/sh
$BEDROCK_SESSION_MARK
# Starts the Bedrock of the account that logs in
[ -x "\$HOME/.local/bin/start-bedrock" ] && exec "\$HOME/.local/bin/start-bedrock" "\$@"
said="Bedrock isn't installed for \$(id -un). Install it from another desktop or a text console: monolith install"
echo "\$said" >&2
# (from a login screen: said on the session's own text screen for some seconds, or the login screen
# just came back with nothing said. Text mode asked for while it waits: the screen is in picture mode)
if [ -t 0 ] && ! [ -t 2 ] && (: >&0) 2>/dev/null; then
    printf '\\033[2J\\033[H\\n%s\\n\\nBack to the login screen in 10 seconds.\\n' "\$said" >&0
    if [ "\$(uname -s)" = Linux ] && command -v python3 >/dev/null 2>&1; then
        python3 -c 'import fcntl, time
for _ in range(20):
    try: fcntl.ioctl(0, 0x4B3A, 0)
    except OSError: pass
    time.sleep(0.5)' 2>/dev/null || sleep 10
    else
        sleep 10
    fi
fi
# (not 1: SDDM takes that code for a wrong password and brings no login screen back)
exit 2
EOF
}

# a file of root's put in place whole: written beside, then renamed over (nothing done when it's the
# same already. No install -D: FreeBSD's install has none)
bedrock_put_root() {
    local src="$1" to="$2" mode="$3"
    [ -s "$src" ] || return 1
    cmp -s "$src" "$to" 2>/dev/null && return 0
    sudo mkdir -p "$(dirname "$to")" && sudo install -m "$mode" "$src" "$to.new" && sudo mv -f "$to.new" "$to" && return 0
    sudo rm -f "$to.new" 2>/dev/null
    return 1
}

# is it on the login screen, with everything the entry starts in place?
bedrock_login_ok() {
    local f starts
    f="$(bedrock_session_file)"
    [ -f "$f" ] || return 1
    # (an entry of your own starts what you gave it)
    grep -qsF "$BEDROCK_SESSION_MARK" "$f" || return 0
    starts="$(sed -n 's/^Exec=//p' "$f" | head -n 1)"
    [ -x "${starts##* }" ] && [ -x "$BEDROCK_START" ]
}

# its start script (your login profile, its log, a session bus) and the login screen's entry for it.
# 1: one of them couldn't be written; the entry only goes in once what it starts is there
bedrock_session() {
    local src="$1/monolith/native/bedrock/session" f tmp rc=0
    mkdir -p "$BIN_DIR"
    if ! { sed "s|\"\$HOME/.local/bin/bedrock\"|\"$BEDROCK_BIN\"|g" "$src/start-bedrock" > "$BEDROCK_START.new" \
            && [ -s "$BEDROCK_START.new" ] && chmod 755 "$BEDROCK_START.new" && mv -f "$BEDROCK_START.new" "$BEDROCK_START" \
            && [ -x "$BEDROCK_START" ]; }; then
        rm -f "$BEDROCK_START.new"
        echo -e "  ${C_RED:-}Bedrock:${RESET:-} its start script couldn't be written ($BEDROCK_START)"
        [ -x "$BEDROCK_START" ] || return 1
        # (an earlier one is still there, and starts the new Bedrock too)
        rc=1
    fi
    f="$(bedrock_session_file)"
    # (one of your own, not Monolith's and not starting this start script: left as it is)
    if [ -f "$f" ] && ! grep -qsF "$BEDROCK_SESSION_MARK" "$f" && ! grep -qs "^Exec=.*start-bedrock" "$f"; then
        echo -e "  ${C_YELLOW:-}Bedrock:${RESET:-} $f is your own; left as it is"
        return $rc
    fi
    tmp="$(mktemp)" || return 1
    if bedrock_shared_start > "$tmp" && bedrock_put_root "$tmp" "$BEDROCK_SHARED" 755 && [ -x "$BEDROCK_SHARED" ] \
        && { echo "$BEDROCK_SESSION_MARK"; sed "s|^Exec=.*|Exec=$BEDROCK_SHARED|" "$src/bedrock.desktop"; } > "$tmp" \
        && grep -qx "Exec=$BEDROCK_SHARED" "$tmp" && bedrock_put_root "$tmp" "$f" 644; then
        echo -e "  ${C_GREEN:-}Bedrock:${RESET:-} on the login screen ($f)"
    else
        echo -e "  ${C_RED:-}Bedrock:${RESET:-} couldn't add it to the login screen ($f)"
        rc=1
    fi
    rm -f "$tmp"
    return $rc
}

# the step: Bedrock installed (downloaded, else built), its login entry, Monolith's keys for it
# 1: it isn't there to log in to
bedrock_install() {
    local root="$1" version="${2:-}" rc=0
    bedrock_installable || { echo -e "  ${C_YELLOW:-}Bedrock:${RESET:-} Linux and FreeBSD only; nothing changed"; return 1; }
    if bedrock_download "$version"; then
        echo -e "  ${C_GREEN:-}Bedrock:${RESET:-} installed ($version)"
    elif bedrock_build "$root"; then
        echo -e "  ${C_GREEN:-}Bedrock:${RESET:-} built and installed"
    elif [ -x "$BEDROCK_BIN" ]; then
        install_warn "This version's Bedrock couldn't be downloaded or built; the one you had stays. monolith install --update tries again."
    else
        echo -e "  ${C_RED:-}Bedrock:${RESET:-} couldn't download or build it. Your other desktops are as they were"
        return 1
    fi
    if ! bedrock_session "$root"; then
        # (what was there before may still do)
        if bedrock_login_ok; then
            install_warn "Bedrock's start script or login entry couldn't be updated (what went wrong is in the install log); the ones from before stay."
        else
            install_warn "Bedrock is installed, but it couldn't be put on the login screen. From a text console: monolith session bedrock. Running the installer again tries once more."
            rc=1
        fi
    fi
    # (Monolith's keys for it, from its keymap: made again at each login too, by `monolith start --login`)
    python3 "$root/install/modules/bedrock_keys.py" >/dev/null 2>&1 || true
    # (screen sharing's files too, there before the first login)
    [ -x "$HOME/.local/bin/monolith" ] && "$HOME/.local/bin/monolith" rock-portals >/dev/null 2>&1 || true
    # (no session_dbus_hint here: start-bedrock makes the D-Bus session itself where there's none)
    return $rc
}
