#!/usr/bin/env bash
# Strata, Monolith's own file manager (monolith/native/strata: the shell's colours and icon set, it
# converts files), when it's the file manager picked (apps.sh): the release's build
# (strata-x86_64-linux, checked against its .sha256), else built here with cargo, as the shell is
# (always on FreeBSD: there's no release build for it).

STRATA_BIN="$BIN_DIR/strata"
STRATA_ASSET="strata-x86_64-linux"
# (org.freedesktop.FileManager1, the "show in folder" browsers and the shell ask for: yours, in your
# data folder, wins over Thunar's in the system's)
STRATA_FM1="${XDG_DATA_HOME:-$HOME/.local/share}/dbus-1/services/org.freedesktop.FileManager1.service"

# --- shared with vessel.sh (both get.sh have the same ones, in plain sh) ----------------------
# a program's path as a menu entry's Exec line wants it: quoted when it has to be, a % written
# twice, a \ too (GLib can't find a program with a % in its path, so env starts that one)
desktop_exec() {
    local e=""
    [[ "$1" == *%* && "$1" != *=* ]] && e="env "
    case "$1" in
        *[!A-Za-z0-9_@%+=:,./-]*) printf '%s"%s"' "$e" "$(printf '%s' "$1" | sed -e 's/%/%%/g' -e 's/["`$\\]/\\&/g' -e 's/\\/\\\\/g')" ;;
        *) printf '%s%s' "$e" "$(printf '%s' "$1" | sed 's/%/%%/g')" ;;
    esac
}
# menu_entry TEMPLATE NAME PROGRAM: a program's .desktop file, with its full path in it (an app
# that starts it may not have ~/.local/bin in its PATH) and a line that says which program it is
menu_entry() {
    local l exec
    exec="$(desktop_exec "$3")"
    echo "# program: $3"
    while IFS= read -r l || [ -n "$l" ]; do
        case "$l" in "Exec=$2 "*) l="Exec=$exec ${l#"Exec=$2 "}" ;; esac
        printf '%s\n' "$l"
    done < "$1"
}
# is this a menu entry an app menu can use? (whole, and starting something)
menu_entry_ok() { grep -qx '\[Desktop Entry\]' "$1" && grep -q '^Name=.' "$1" && grep -q '^Exec=.' "$1"; }
# a file of yours where one of ours goes: copied beside it first (yours_back: put back when ours goes)
yours_keep() {
    local k="$1.before-monolith"
    [ -e "$1" ] || return 0
    if [ -e "$k" ]; then
        cmp -s "$1" "$k" && return 0
        k="$k.$(date +%Y%m%d%H%M%S)"
    fi
    cp -pRP "$1" "$k" && cmp -s "$1" "$k" && return 0
    rm -f "$k"
    return 1
}
yours_back() { [ ! -e "$1.before-monolith" ] || mv -f "$1.before-monolith" "$1"; }

# (a running Strata keeps going on the old file: the new one goes next to it and is renamed over)
strata_put() {
    local src="$1" tmp
    mkdir -p "$BIN_DIR"
    # (a program of your own called strata there: kept beside it; Monolith's has its menu entry)
    grep -qsxF -e "# program: $STRATA_BIN" -e "Exec=$STRATA_BIN %U" -e "Exec=strata %U" "${XDG_DATA_HOME:-$HOME/.local/share}/applications/strata.desktop" || yours_keep "$STRATA_BIN" || return 1
    tmp="$(mktemp "$BIN_DIR/.strata.XXXXXX")" || return 1
    cp "$src" "$tmp" && chmod 755 "$tmp" && mv -f "$tmp" "$STRATA_BIN" || { rm -f "$tmp"; return 1; }
}

# the build that came with this version's release, checked; 1: there isn't one (or it won't run here)
strata_download() {
    local version="$1" dir url ok=1 proto="--proto =https"
    [ "$(uname -m)" = x86_64 ] && [ "$(uname -s)" = Linux ] || return 1
    # (a glibc build: musl systems build their own)
    declare -f pm_musl >/dev/null && pm_musl && return 1
    [ -f /etc/alpine-release ] && return 1
    [ "${APK_CHIMERA:-false}" = true ] && return 1
    [ -n "$version" ] || return 1
    dir="$(mktemp -d)" || return 1
    url="${MONOLITH_NATIVE_URL:-https://github.com/$REPO_SLUG/releases/download/v$version}"
    [ -n "${MONOLITH_NATIVE_URL:-}" ] && proto=""
    if command -v curl >/dev/null 2>&1 \
        && curl -fsSL $proto --retry 2 --connect-timeout 10 -o "$dir/$STRATA_ASSET" "$url/$STRATA_ASSET" 2>/dev/null \
        && curl -fsSL $proto --retry 2 --connect-timeout 10 -o "$dir/$STRATA_ASSET.sha256" "$url/$STRATA_ASSET.sha256" 2>/dev/null; then
        ok=0
    elif command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1 \
        && gh release download "v$version" -R "$REPO_SLUG" -p "$STRATA_ASSET" -p "$STRATA_ASSET.sha256" -D "$dir" >/dev/null 2>&1; then
        ok=0
    fi
    if [ $ok = 0 ]; then
        local want got
        want="$(awk '{print $1; exit}' "$dir/$STRATA_ASSET.sha256")"
        got="$(sha256sum "$dir/$STRATA_ASSET" | awk '{print $1}')"
        if [ -z "$want" ] || [ "$want" != "$got" ]; then
            echo -e "  ${C_RED:-}Strata:${RESET:-} the download didn't match its checksum; not installed"
            ok=1
        else
            chmod 755 "$dir/$STRATA_ASSET"
            if ! "$dir/$STRATA_ASSET" --version >/dev/null 2>&1; then
                echo -e "  ${C_RED:-}Strata:${RESET:-} the downloaded build doesn't run on this system"
                ok=1
            else
                strata_put "$dir/$STRATA_ASSET" || ok=1
            fi
        fi
    fi
    rm -rf "$dir"
    return $ok
}

# built from this version's source (the shell's step has usually made Rust ready already)
strata_build() {
    local src="$1/monolith/native/strata" target
    [ -f "$src/Cargo.toml" ] || return 1
    # (Linux and FreeBSD. FreeBSD: its drives come from getmntinfo, and bsdisks (udisks' stand-in)
    # when it's there; the other BSDs aren't tried yet, skipped rather than minutes of building)
    case "$(uname -s)" in
        Linux | FreeBSD) ;;
        *) echo "  Strata: Linux and FreeBSD only for now"; return 1 ;;
    esac
    if ! command -v cargo >/dev/null 2>&1; then
        [ -x "$HOME/.cargo/bin/cargo" ] && PATH="$HOME/.cargo/bin:$PATH"
    fi
    if command -v cargo >/dev/null 2>&1 && ! cargo --version >/dev/null 2>&1 && command -v rustup >/dev/null 2>&1; then
        rustup default stable >/dev/null 2>&1 || rustup toolchain install stable --profile minimal || return 1
    fi
    if ! command -v cargo >/dev/null 2>&1; then
        echo "  Strata: Rust is needed to build it; installing it"
        if [ "$PM_NAME" = portage ]; then sudo emerge --ask=n --noreplace virtual/rust || return 1
        else pm_install_pkg rust || return 1; fi
    fi
    if declare -f pm_rust_ready >/dev/null && ! pm_rust_ready 95; then return 1; fi
    # (a C compiler for the linker: Fedora's, Void's and Alpine's Rust don't always bring one)
    case "$PM_NAME" in
        dnf) dnf_install gcc >/dev/null || return 1 ;;
        zypper) zypper_install gcc >/dev/null || return 1 ;;
        apt) apt_install gcc >/dev/null || return 1 ;;
        xbps) xbps_install gcc >/dev/null || return 1 ;;
        apk) if [ "${APK_CHIMERA:-false}" = true ]; then apk_install clang >/dev/null || return 1; else apk_install build-base >/dev/null || return 1; fi ;;
        # (FreeBSD: cc is the base system's; rust brings cargo; the window needs Wayland's library
        # (found through pkg-config), xkbcommon and EGL)
        fbsd) fbsd_install rust pkgconf wayland libxkbcommon mesa-libs >/dev/null || return 1 ;;
    esac
    target="${XDG_CACHE_HOME:-$HOME/.cache}/monolith-strata-build"
    echo "  Strata: building it (a few minutes)..."
    local mem_kb=0 lowmem=false
    if [ -r /proc/meminfo ]; then mem_kb=$(awk '/^MemTotal:/ {print $2}' /proc/meminfo)
    else mem_kb=$(( $(sysctl -n hw.physmem 2>/dev/null || echo 0) / 1024 )); fi
    [ "${mem_kb:-0}" -gt 0 ] && [ "$mem_kb" -lt 6291456 ] && lowmem=true
    if (cd "$src" && set -o pipefail \
        && if [ "$lowmem" = true ]; then export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16; fi \
        && CARGO_TARGET_DIR="$target" cargo build --release --locked 2>&1 | tail -n 3); then
        [ -x "$target/release/strata" ] && strata_put "$target/release/strata" && return 0
    fi
    return 1
}

# its launcher entry and icon
strata_integrate() {
    local src="$1/monolith/native/strata/data" data="${XDG_DATA_HOME:-$HOME/.local/share}" entry
    entry="$data/applications/strata.desktop"
    mkdir -p "$data/applications" "$data/icons/hicolor/scalable/apps"
    if ! { menu_entry "$src/strata.desktop" strata "$STRATA_BIN" > "$entry.new" && menu_entry_ok "$entry.new" && mv -f "$entry.new" "$entry" \
        && cp "$src/strata.svg" "$data/icons/hicolor/scalable/apps/strata.svg"; }; then
        rm -f "$entry.new"
        install_warn "$(T "The menu entry of {} couldn't be made. Run the installer again to try once more." "Strata")"
        return 1
    fi
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$data/applications" >/dev/null 2>&1
    command -v gtk-update-icon-cache >/dev/null 2>&1 && [ -f "$data/icons/hicolor/index.theme" ] \
        && gtk-update-icon-cache -q "$data/icons/hicolor" >/dev/null 2>&1
    return 0
}

# a path as a D-Bus service's Exec line wants it (a shell's quotes)
dbus_exec() {
    case "$1" in
        *[!A-Za-z0-9_@%+=:,./-]*) printf "'%s'" "$(printf '%s' "$1" | sed "s/'/'\\\\''/g")" ;;
        *) printf '%s' "$1" ;;
    esac
}
# is the "show in folder" service there the one that starts Monolith's Strata?
strata_serves() { grep -qsxF -e "Exec=$(dbus_exec "$STRATA_BIN") --service" -e "Exec=$STRATA_BIN --service" "$STRATA_FM1"; }

# Strata answers "show in folder", where folders open in it. A service of your own stays, unless
# you picked Strata on the installer's page ($1 = picked): then it's kept beside it, and comes back
# with another file manager
strata_service() {
    if [ -e "$STRATA_FM1" ] && ! strata_serves; then
        if [ "${1:-}" != picked ]; then echo "  Show in folder: your own service stays ($STRATA_FM1)"; return 0; fi
        yours_keep "$STRATA_FM1" || { echo "  Show in folder: your own service couldn't be copied, so it stays"; return 1; }
        echo "  Show in folder: Strata now; your own service is kept in $STRATA_FM1.before-monolith"
    fi
    mkdir -p "${STRATA_FM1%/*}" \
        && printf '[D-BUS Service]\nName=org.freedesktop.FileManager1\nExec=%s --service\n' "$(dbus_exec "$STRATA_BIN")" > "$STRATA_FM1.new" \
        && mv -f "$STRATA_FM1.new" "$STRATA_FM1"
}
# out of the way again (yours, else Thunar's, the system's, answers)
strata_unservice() {
    if strata_serves; then rm -f "$STRATA_FM1"; yours_back "$STRATA_FM1"; fi
    return 0
}
