#!/usr/bin/env bash
# Chisel, the autoclicker (monolith/native/chisel): an app of its own, as Strata and Vessel are.
# An extra: installed when it's switched on (Settings → Apps → Extras → Chisel, `monolith chisel
# install`), and once by itself for whoever used the Chisel that was a part of the shell up to
# 8.2.7 (chisel_was_used).
#
# Installed as Vessel is: the release's build (chisel-x86_64-linux, checked against its .sha256),
# else built here with cargo. Then its menu entry and icon. What you set (~/.config/chisel) is
# never touched here.

CHISEL_ASSET="chisel-x86_64-linux"
# (the menu entry's first line: how an install of Monolith's is told from a Chisel of your own)
CHISEL_MARK="# Made by Monolith (Chisel). monolith chisel remove takes it out."

chisel_entry() { echo "${XDG_DATA_HOME:-$HOME/.local/share}/applications/chisel.desktop"; }
chisel_ours() { grep -qsF "$CHISEL_MARK" "$(chisel_entry)"; }
# (the program: where its own installer put it, when that was somewhere else (XDG_BIN_HOME), as
# the menu entry says; the same as its get.sh does)
chisel_program() {
    local p=""
    if chisel_ours; then
        p="$(sed -n 's/^# program: //p' "$(chisel_entry)" | head -n 1)"
    fi
    case "$p" in /*/chisel) [ -f "$p" ] && [ -x "$p" ] && { echo "$p"; return; } ;; esac
    echo "$BIN_DIR/chisel"
}
CHISEL_BIN="$(chisel_program)"
# (there while its menu entry couldn't be made: the next update tries again)
CHISEL_UNFINISHED="${STATE_DIR:-${XDG_STATE_HOME:-$HOME/.local/state}/monolith}/chisel-unfinished"
# Monolith's Chisel is here (its program and its marked menu entry): an update brings it up to date
chisel_present() { [ -x "$CHISEL_BIN" ] && { chisel_ours || [ -f "$CHISEL_UNFINISHED" ]; }; }
# (Linux: its clicks go out through the desktop's virtual pointer, X11 or the kernel's uinput)
chisel_installable() { [ "$(uname -s)" = Linux ]; }
# The Chisel that was a part of the shell (up to 8.2.7) was used here and not taken out: its
# settings are in Monolith's own, under "clicker". Its window, the shortcut and the launcher's
# entry are gone with this version, so the app takes its place once (chisel_moved notes it: taken
# out afterwards, it stays out)
CHISEL_MOVED="${STATE_DIR:-${XDG_STATE_HOME:-$HOME/.local/state}/monolith}/chisel-moved"
chisel_was_used() {
    local conf="${XDG_CONFIG_HOME:-$HOME/.config}/monolith/next.json"
    [ -f "$CHISEL_MOVED" ] && return 1
    [ -f "$conf" ] && command -v python3 >/dev/null 2>&1 || return 1
    python3 - "$conf" <<'PY' 2>/dev/null
import json, sys
try:
    c = json.load(open(sys.argv[1])).get("clicker")
except Exception:
    sys.exit(1)
sys.exit(0 if isinstance(c, dict) and c and c.get("removed") is not True else 1)
PY
}
# what it set there, carried into the app's own settings (only where the app has none yet): the
# time between clicks, the button, how many, the place, its key
chisel_carry() {
    local conf="${XDG_CONFIG_HOME:-$HOME/.config}/monolith/next.json" own="${XDG_CONFIG_HOME:-$HOME/.config}/chisel/settings.json"
    mkdir -p "${CHISEL_MOVED%/*}" && : > "$CHISEL_MOVED"
    [ -f "$conf" ] && [ ! -e "$own" ] && command -v python3 >/dev/null 2>&1 || return 0
    python3 - "$conf" "$own" <<'PY' 2>/dev/null || true
import json, os, sys
try:
    c = json.load(open(sys.argv[1])).get("clicker")
except Exception:
    sys.exit(0)
if not isinstance(c, dict):
    sys.exit(0)
import re
keep = {k: v for k, v in c.items() if k not in ("removed", "had", "key")}
# (its own key, where the app writes it the same way: a letter, a digit, an F-key)
if isinstance(c.get("key"), str) and re.fullmatch(r"[A-Z0-9]|F[0-9]{1,2}", c["key"]):
    keep["key"] = c["key"]
if not keep:
    sys.exit(0)
os.makedirs(os.path.dirname(sys.argv[2]), exist_ok=True)
tmp = sys.argv[2] + ".new"
with open(tmp, "w") as f:
    json.dump(keep, f, indent=2)
    f.write("\n")
os.replace(tmp, sys.argv[2])
PY
}

# (a running Chisel keeps going on the old file: the new one goes next to it and is renamed over)
chisel_put() {
    local src="$1" dir="${CHISEL_BIN%/*}" tmp
    mkdir -p "$dir"
    # (a Chisel of your own there, with a menu entry you made: kept beside it, as the entry is)
    if [ -e "$(chisel_entry)" ] && ! chisel_present; then yours_keep "$CHISEL_BIN" || return 1; fi
    tmp="$(mktemp "$dir/.chisel.XXXXXX")" || return 1
    cp "$src" "$tmp" && chmod 755 "$tmp" && mv -f "$tmp" "$CHISEL_BIN" || { rm -f "$tmp"; return 1; }
}

# the build that came with this version's release, checked; 1: there isn't one (or it won't run here)
chisel_download() {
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
        && curl -fsSL $proto --retry 2 --connect-timeout 10 -o "$dir/$CHISEL_ASSET" "$url/$CHISEL_ASSET" 2>/dev/null \
        && curl -fsSL $proto --retry 2 --connect-timeout 10 -o "$dir/$CHISEL_ASSET.sha256" "$url/$CHISEL_ASSET.sha256" 2>/dev/null; then
        ok=0
    elif command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1 \
        && gh release download "v$version" -R "$REPO_SLUG" -p "$CHISEL_ASSET" -p "$CHISEL_ASSET.sha256" -D "$dir" >/dev/null 2>&1; then
        ok=0
    fi
    if [ $ok = 0 ]; then
        local want got
        want="$(awk '{print $1; exit}' "$dir/$CHISEL_ASSET.sha256")"
        got="$(sha256sum "$dir/$CHISEL_ASSET" | awk '{print $1}')"
        if [ -z "$want" ] || [ "$want" != "$got" ]; then
            echo -e "  ${C_RED:-}Chisel:${RESET:-} the download didn't match its checksum; not installed"
            ok=1
        else
            chmod 755 "$dir/$CHISEL_ASSET"
            # (--version only prints: no window, nothing written)
            if ! "$dir/$CHISEL_ASSET" --version >/dev/null 2>&1; then
                echo -e "  ${C_RED:-}Chisel:${RESET:-} the downloaded build doesn't run on this system"
                ok=1
            else
                chisel_put "$dir/$CHISEL_ASSET" || ok=1
            fi
        fi
    fi
    rm -rf "$dir"
    return $ok
}

# built from this version's source (the shell's step has usually made Rust ready already)
chisel_build() {
    local src="$1/monolith/native/chisel" target
    [ -f "$src/Cargo.toml" ] || return 1
    if ! command -v cargo >/dev/null 2>&1; then
        [ -x "$HOME/.cargo/bin/cargo" ] && PATH="$HOME/.cargo/bin:$PATH"
    fi
    if command -v cargo >/dev/null 2>&1 && ! cargo --version >/dev/null 2>&1 && command -v rustup >/dev/null 2>&1; then
        rustup default stable >/dev/null 2>&1 || rustup toolchain install stable --profile minimal || return 1
    fi
    if ! command -v cargo >/dev/null 2>&1; then
        echo "  Chisel: Rust is needed to build it; installing it"
        if [ "$PM_NAME" = portage ]; then sudo emerge --ask=n --noreplace virtual/rust || return 1
        else pm_install_pkg rust || return 1; fi
    fi
    if declare -f pm_rust_ready >/dev/null && ! pm_rust_ready 95; then return 1; fi
    # (a C compiler for the linker and the parts written in C: Fedora's, Void's and Alpine's Rust
    # don't always bring one)
    case "$PM_NAME" in
        dnf) dnf_install gcc >/dev/null || return 1 ;;
        zypper) zypper_install gcc >/dev/null || return 1 ;;
        apt) apt_install gcc pkgconf >/dev/null || return 1 ;;
        xbps) xbps_install gcc >/dev/null || return 1 ;;
        apk) if [ "${APK_CHIMERA:-false}" = true ]; then apk_install clang >/dev/null || return 1; else apk_install build-base >/dev/null || return 1; fi ;;
    esac
    target="${XDG_CACHE_HOME:-$HOME/.cache}/monolith-chisel-build"
    echo "  Chisel: building it (a few minutes)..."
    local mem_kb=0 lowmem=false
    [ -r /proc/meminfo ] && mem_kb=$(awk '/^MemTotal:/ {print $2}' /proc/meminfo)
    [ "${mem_kb:-0}" -gt 0 ] && [ "$mem_kb" -lt 6291456 ] && lowmem=true
    if (cd "$src" && set -o pipefail \
        && if [ "$lowmem" = true ]; then export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16; fi \
        && CARGO_TARGET_DIR="$target" cargo build --release --locked 2>&1 | tail -n 3); then
        [ -x "$target/release/chisel" ] && chisel_put "$target/release/chisel" && return 0
    fi
    return 1
}

# its menu entry and icon (a menu entry or icon of your own there is kept beside it, and comes back
# when Chisel is taken out)
chisel_integrate() {
    local src="$1/monolith/native/chisel" data="${XDG_DATA_HOME:-$HOME/.local/share}" entry icon
    entry="$(chisel_entry)"; icon="$data/icons/hicolor/scalable/apps/chisel.svg"
    mkdir -p "${CHISEL_UNFINISHED%/*}" "$data/applications" "${icon%/*}"
    # (noted till it's done)
    chisel_ours || : > "$CHISEL_UNFINISHED"
    # (its Exec line has no arguments, so it's written whole: menu_entry looks for "Exec=name ")
    if ! { { echo "$CHISEL_MARK"; echo "# program: $CHISEL_BIN"; sed "s|^Exec=.*|Exec=$(desktop_exec "$CHISEL_BIN" | sed 's/[&|\\]/\\&/g')|" "$src/chisel.desktop"; } > "$entry.new" && menu_entry_ok "$entry.new" \
        && cp "$src/chisel.svg" "$icon.new" && cmp -s "$src/chisel.svg" "$icon.new" \
        && { chisel_ours || { yours_keep "$entry" && { cmp -s "$icon" "$icon.new" || yours_keep "$icon"; }; }; } \
        && mv -f "$icon.new" "$icon" && mv -f "$entry.new" "$entry"; }; then
        rm -f "$entry.new" "$icon.new"
        : > "$CHISEL_UNFINISHED"
        install_warn "$(T "The menu entry of {} couldn't be made. Run the installer again to try once more." "Chisel")"
        return 1
    fi
    rm -f "$CHISEL_UNFINISHED"
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$data/applications" >/dev/null 2>&1
    command -v gtk-update-icon-cache >/dev/null 2>&1 && [ -f "$data/icons/hicolor/index.theme" ] \
        && gtk-update-icon-cache -q "$data/icons/hicolor" >/dev/null 2>&1
    return 0
}

# the step: Chisel installed or brought up to date (downloaded, else built), then its menu entry
chisel_install() {
    local root="$1" version="${2:-}"
    chisel_installable || { echo -e "  ${C_YELLOW:-}Chisel:${RESET:-} Linux only; nothing changed"; return 1; }
    if chisel_download "$version"; then
        echo -e "  ${C_GREEN:-}Chisel:${RESET:-} installed ($version)"
    elif chisel_build "$root"; then
        echo -e "  ${C_GREEN:-}Chisel:${RESET:-} built and installed"
    elif [ -x "$CHISEL_BIN" ]; then
        echo -e "  ${C_RED:-}Chisel:${RESET:-} couldn't install this version's; the one already there stays"
        FAILED_PKGS+=("Chisel")
        return 1
    else
        echo -e "  ${C_RED:-}Chisel:${RESET:-} couldn't download or build it; \`monolith chisel install\` tries again later"
        FAILED_PKGS+=("Chisel")
        return 1
    fi
    chisel_integrate "$root"
}
