#!/usr/bin/env bash
# Vessel, Monolith's launcher for the games and apps you have outside Steam (monolith/native/vessel:
# Proton, Wine or native, in the shell's colours and style). An extra: installed only when it's
# switched on (the installer's Extras page, Settings → Extras → Vessel, `monolith vessel install`).
#
# Installed as Strata is (files.sh): the release's build (vessel-x86_64-linux, checked against its
# .sha256), else built here with cargo. Then its menu entry and icon. Your library, settings,
# covers and prefixes (~/.config/vessel, ~/.local/share/vessel) are never touched here.

VESSEL_BIN="$BIN_DIR/vessel"
VESSEL_ASSET="vessel-x86_64-linux"
# (the menu entry's first line: how an install of Monolith's is told from a Vessel of your own)
VESSEL_MARK="# Made by Monolith (Vessel). monolith vessel remove takes it out."

vessel_entry() { echo "${XDG_DATA_HOME:-$HOME/.local/share}/applications/vessel.desktop"; }
# Monolith's Vessel is here (its program and its marked menu entry): an update brings it up to date
vessel_present() { [ -x "$VESSEL_BIN" ] && grep -qsF "$VESSEL_MARK" "$(vessel_entry)"; }
# (Linux: it runs games through Proton and Wine, and reads /proc)
vessel_installable() { [ "$(uname -s)" = Linux ]; }
# what it uses from the system, Arch's names (the package maps turn them into the distro's):
# bsdtar, to unpack an archive dropped on it
vessel_packages() { echo "libarchive"; }

# (a running Vessel keeps going on the old file: the new one goes next to it and is renamed over)
vessel_put() {
    local src="$1" tmp
    mkdir -p "$BIN_DIR"
    tmp="$(mktemp "$BIN_DIR/.vessel.XXXXXX")" || return 1
    cp "$src" "$tmp" && chmod 755 "$tmp" && mv -f "$tmp" "$VESSEL_BIN" || { rm -f "$tmp"; return 1; }
}

# the build that came with this version's release, checked; 1: there isn't one (or it won't run here)
vessel_download() {
    local version="$1" dir url ok=1 proto="--proto =https"
    [ "$(uname -m)" = x86_64 ] && [ "$(uname -s)" = Linux ] || return 1
    # (a glibc build: musl systems build their own)
    [ -f /etc/alpine-release ] && return 1
    [ "${APK_CHIMERA:-false}" = true ] && return 1
    [ -n "$version" ] || return 1
    dir="$(mktemp -d)" || return 1
    url="${MONOLITH_NATIVE_URL:-https://github.com/$REPO_SLUG/releases/download/v$version}"
    [ -n "${MONOLITH_NATIVE_URL:-}" ] && proto=""
    if command -v curl >/dev/null 2>&1 \
        && curl -fsSL $proto --retry 2 --connect-timeout 10 -o "$dir/$VESSEL_ASSET" "$url/$VESSEL_ASSET" 2>/dev/null \
        && curl -fsSL $proto --retry 2 --connect-timeout 10 -o "$dir/$VESSEL_ASSET.sha256" "$url/$VESSEL_ASSET.sha256" 2>/dev/null; then
        ok=0
    elif command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1 \
        && gh release download "v$version" -R "$REPO_SLUG" -p "$VESSEL_ASSET" -p "$VESSEL_ASSET.sha256" -D "$dir" >/dev/null 2>&1; then
        ok=0
    fi
    if [ $ok = 0 ]; then
        local want got
        want="$(awk '{print $1; exit}' "$dir/$VESSEL_ASSET.sha256")"
        got="$(sha256sum "$dir/$VESSEL_ASSET" | awk '{print $1}')"
        if [ -z "$want" ] || [ "$want" != "$got" ]; then
            echo -e "  ${C_RED:-}Vessel:${RESET:-} the download didn't match its checksum; not installed"
            ok=1
        else
            chmod 755 "$dir/$VESSEL_ASSET"
            # (--version only prints: no window, nothing written)
            if ! "$dir/$VESSEL_ASSET" --version >/dev/null 2>&1; then
                echo -e "  ${C_RED:-}Vessel:${RESET:-} the downloaded build doesn't run on this system"
                ok=1
            else
                vessel_put "$dir/$VESSEL_ASSET" || ok=1
            fi
        fi
    fi
    rm -rf "$dir"
    return $ok
}

# built from this version's source (the shell's step has usually made Rust ready already)
vessel_build() {
    local src="$1/monolith/native/vessel" target
    [ -f "$src/Cargo.toml" ] || return 1
    if ! command -v cargo >/dev/null 2>&1; then
        [ -x "$HOME/.cargo/bin/cargo" ] && PATH="$HOME/.cargo/bin:$PATH"
    fi
    if command -v cargo >/dev/null 2>&1 && ! cargo --version >/dev/null 2>&1 && command -v rustup >/dev/null 2>&1; then
        rustup default stable >/dev/null 2>&1 || rustup toolchain install stable --profile minimal || return 1
    fi
    if ! command -v cargo >/dev/null 2>&1; then
        echo "  Vessel: Rust is needed to build it; installing it"
        if [ "$PM_NAME" = portage ]; then sudo emerge --ask=n --noreplace virtual/rust || return 1
        else pm_install_pkg rust || return 1; fi
    fi
    # (a C compiler for the linker and the parts written in C: Fedora's, Void's and Alpine's Rust
    # don't always bring one)
    case "$PM_NAME" in
        dnf) dnf_install gcc >/dev/null || return 1 ;;
        xbps) xbps_install gcc >/dev/null || return 1 ;;
        apk) if [ "${APK_CHIMERA:-false}" = true ]; then apk_install clang >/dev/null || return 1; else apk_install build-base >/dev/null || return 1; fi ;;
    esac
    target="${XDG_CACHE_HOME:-$HOME/.cache}/monolith-vessel-build"
    echo "  Vessel: building it (a few minutes)..."
    local mem_kb=0 lowmem=false
    [ -r /proc/meminfo ] && mem_kb=$(awk '/^MemTotal:/ {print $2}' /proc/meminfo)
    [ "${mem_kb:-0}" -gt 0 ] && [ "$mem_kb" -lt 6291456 ] && lowmem=true
    if (cd "$src" && set -o pipefail \
        && if [ "$lowmem" = true ]; then export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16; fi \
        && CARGO_TARGET_DIR="$target" cargo build --release --locked 2>&1 | tail -n 3); then
        [ -x "$target/release/vessel" ] && vessel_put "$target/release/vessel" && return 0
    fi
    return 1
}

# its menu entry and icon. Vessel makes entries of its own as you use it (vessel-open.desktop for
# "open .exe files with Vessel", vessel-<id>.desktop for a game's shortcut): other files, left alone
vessel_integrate() {
    local src="$1/monolith/native/vessel" data="${XDG_DATA_HOME:-$HOME/.local/share}"
    mkdir -p "$data/applications" "$data/icons/hicolor/scalable/apps"
    # (the program by its full path: the app menu may not have ~/.local/bin in its PATH)
    { echo "$VESSEL_MARK"; sed "s|^Exec=vessel |Exec=$VESSEL_BIN |" "$src/data/vessel.desktop"; } > "$(vessel_entry)"
    cp "$src/vessel.svg" "$data/icons/hicolor/scalable/apps/vessel.svg"
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$data/applications" >/dev/null 2>&1
    command -v gtk-update-icon-cache >/dev/null 2>&1 && [ -f "$data/icons/hicolor/index.theme" ] \
        && gtk-update-icon-cache -q "$data/icons/hicolor" >/dev/null 2>&1
    return 0
}

# the step: Vessel installed or brought up to date (downloaded, else built), then its menu entry
vessel_install() {
    local root="$1" version="${2:-}"
    vessel_installable || { echo -e "  ${C_YELLOW:-}Vessel:${RESET:-} Linux only; nothing changed"; return 1; }
    if vessel_download "$version"; then
        echo -e "  ${C_GREEN:-}Vessel:${RESET:-} installed ($version)"
    elif vessel_build "$root"; then
        echo -e "  ${C_GREEN:-}Vessel:${RESET:-} built and installed"
    elif [ -x "$VESSEL_BIN" ]; then
        echo -e "  ${C_RED:-}Vessel:${RESET:-} couldn't install this version's; the one already there stays"
        return 1
    else
        echo -e "  ${C_RED:-}Vessel:${RESET:-} couldn't download or build it; \`monolith vessel install\` tries again later"
        return 1
    fi
    vessel_integrate "$root"
}

# Vessel taken out: the program, its menu entry and icon. Your library, settings, covers and
# prefixes stay; so do the shortcuts you made for your games (they work again once it's back).
# A Vessel open now keeps going till you close it
vessel_remove() {
    local data="${XDG_DATA_HOME:-$HOME/.local/share}" conf="${XDG_CONFIG_HOME:-$HOME/.config}" entry open tmp
    entry="$(vessel_entry)"
    open="$data/applications/vessel-open.desktop"
    # ("open .exe files with Vessel", when it starts this program: it would open nothing now.
    # Out of the menu and of your defaults, so those files open in what else can)
    if grep -qsF -e "Exec=$VESSEL_BIN --open" -e "Exec='$VESSEL_BIN' --open" "$open"; then
        rm -f "$open"
        if grep -qs 'vessel-open\.desktop' "$conf/mimeapps.list" && tmp="$(mktemp "$conf/.mimeapps.XXXXXX")"; then
            awk '{ if (index($0, "vessel-open.desktop")) { gsub(/vessel-open\.desktop;?/, ""); if ($0 ~ /^[^=]*=$/) next } print }' \
                "$conf/mimeapps.list" > "$tmp" && mv -f "$tmp" "$conf/mimeapps.list" || rm -f "$tmp"
        fi
    fi
    rm -f "$VESSEL_BIN" "$BIN_DIR"/.vessel.*
    # (a menu entry that isn't Monolith's, a Vessel of your own: left as it is)
    if [ ! -f "$entry" ] || grep -qsF "$VESSEL_MARK" "$entry"; then
        rm -f "$entry" "$data/icons/hicolor/scalable/apps/vessel.svg"
    fi
    rm -rf "${XDG_CACHE_HOME:-$HOME/.cache}/monolith-vessel-build"
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$data/applications" >/dev/null 2>&1
    return 0
}
