#!/bin/sh
# Chisel, the autoclicker, on its own: for any Linux desktop, with or without Monolith.
#
#   curl -fsSL https://raw.githubusercontent.com/apolloKapa/monolith/main/monolith/native/chisel/get.sh | sh
#   … | sh -s -- --remove     take it out again (what you set stays)
#
# Everything goes in your own folders (~/.local): no password is asked. It takes the newest
# release's build (checked against its checksum); where that can't run (not x86_64, musl, a
# system older than 2022) it builds Chisel from source when Rust is there.
set -eu

REPO=apolloKapa/monolith
BIN_DIR="${XDG_BIN_HOME:-$HOME/.local/bin}"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
CONF="${XDG_CONFIG_HOME:-$HOME/.config}"
BIN="$BIN_DIR/chisel"
ENTRY="$DATA/applications/chisel.desktop"
ICON="$DATA/icons/hicolor/scalable/apps/chisel.svg"
# (the menu entry's first line: how this install is told from a Chisel of your own; the same
# words as Monolith's installer writes, install/modules/chisel.sh)
MARK="# Made by Monolith (Chisel). monolith chisel remove takes it out."
REMOVE=false
ONLY_OURS=false
for a in "$@"; do
    case "$a" in
        # (--default: taken as Strata's installer takes it; Chisel has nothing to be the default of)
        --default) ;;
        --remove | --uninstall) REMOVE=true ;;
        # (with --remove: Monolith going altogether, which leaves a Chisel of your own as it is)
        --ours) ONLY_OURS=true ;;
        -h | --help) sed -n '2,9p' "$0" 2>/dev/null | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "chisel: unknown option $a (--remove)" >&2; exit 2 ;;
    esac
done

say() { printf '%s\n' "$*"; }
[ "$(id -u)" = 0 ] && { say "Run this as yourself, not as root: Chisel goes in your own folders."; exit 1; }

# ---- small tools (Vessel's and Strata's get.sh have the same ones) ----------------------------
# program_of ENTRY NAME: the program an installed menu entry of ours starts (its "# program:"
# line), when it's still there
program_of() {
    [ -f "$1" ] || return 1
    p="$(sed -n 's/^# program: //p' "$1" | head -n 1)"
    case "$p" in /*/"$2") [ -f "$p" ] && [ -x "$p" ] && printf '%s\n' "$p" ;; *) return 1 ;; esac
}
# a program's path as a menu entry's Exec line wants it: quoted when it has to be, a % written
# twice, a \ too (GLib can't find a program with a % in its path, so env starts that one)
desktop_exec() {
    e=""
    case "$1" in *%*) case "$1" in *=*) ;; *) e="env " ;; esac ;; esac
    case "$1" in
        *[!A-Za-z0-9_@%+=:,./-]*) printf '%s"%s"' "$e" "$(printf '%s' "$1" | sed -e 's/%/%%/g' -e 's/["`$\\]/\\&/g' -e 's/\\/\\\\/g')" ;;
        *) printf '%s%s' "$e" "$(printf '%s' "$1" | sed 's/%/%%/g')" ;;
    esac
}
# a file of yours where one of ours goes: copied beside it first (back: put back when ours goes)
keep() {
    [ -e "$1" ] || return 0
    k="$1.before-monolith"
    if [ -e "$k" ]; then
        cmp -s "$1" "$k" && return 0
        k="$k.$(date +%Y%m%d%H%M%S)"
    fi
    cp -pRP "$1" "$k" && cmp -s "$1" "$k" && return 0
    rm -f "$k"
    say "Couldn't make a copy of your $1, so nothing was put in its place."
    return 1
}
back() { if [ -e "$1.before-monolith" ]; then mv -f "$1.before-monolith" "$1" && say "Your own $1 is back."; fi; }

# (installed before, by this or by Monolith's installer: that program is the one meant, whatever
# XDG_BIN_HOME says now. chisel-unfinished: Monolith's installer couldn't make its menu entry)
UNFINISHED="${XDG_STATE_HOME:-$HOME/.local/state}/monolith/chisel-unfinished"
OURS=false
if grep -qsF "$MARK" "$ENTRY"; then
    OURS=true
    if p="$(program_of "$ENTRY" chisel)"; then BIN="$p"; BIN_DIR="${p%/*}"; fi
elif [ -f "$UNFINISHED" ]; then
    OURS=true
fi

# ---- taking it out ---------------------------------------------------------------------------
if [ "$REMOVE" = true ]; then
    # (a Chisel of your own, or a menu entry you made for it: all of it left as it is)
    if [ "$OURS" = false ]; then
        if [ -e "$BIN" ]; then
            [ "$ONLY_OURS" = false ] || { say "The Chisel in $BIN is your own, so it's left alone."; exit 0; }
            say "The Chisel in $BIN wasn't put there by this installer (it has no menu entry that says so), so it's left alone. To delete it: rm \"$BIN\""
            exit 1
        fi
        [ "$ONLY_OURS" = true ] || say "Chisel isn't installed."
        exit 0
    fi
    # (one that's open or clicking: told to stop, so no click goes on from a program that's gone)
    [ -x "$BIN" ] && "$BIN" stop >/dev/null 2>&1 || true
    rm -f "$BIN" "$BIN_DIR"/.chisel.* "$ENTRY" "$ICON" "$UNFINISHED"
    # (what was there before Chisel was installed)
    for f in "$BIN" "$ENTRY" "$ICON"; do back "$f"; done
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$DATA/applications" >/dev/null 2>&1 || true
    say "Chisel is removed. What you set stays in $CONF/chisel."
    exit 0
fi

[ "$(uname -s)" = Linux ] || { say "Chisel runs on Linux only."; exit 1; }

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT INT TERM

fetch() { # url file
    if command -v curl >/dev/null 2>&1; then
        # (CHISEL_URL: a folder of your own to take the build from, a file:// one too)
        if [ -n "${CHISEL_URL:-}" ]; then curl -fsSL --retry 2 --connect-timeout 15 -o "$2" "$1"
        else curl -fsSL --proto '=https' --retry 2 --connect-timeout 15 -o "$2" "$1"; fi
    elif command -v wget >/dev/null 2>&1; then wget -q -O "$2" "$1"
    else say "Needs curl or wget to download."; return 1; fi
}

put() { # a new build in place, even over a running one (it keeps the old file until it closes)
    mkdir -p "$BIN_DIR"
    # (a Chisel of your own there: kept beside it, as its menu entry is below)
    if [ "$OURS" = false ]; then keep "$BIN" || exit 1; fi
    cp "$1" "$BIN_DIR/.chisel.new" && chmod 755 "$BIN_DIR/.chisel.new" && mv -f "$BIN_DIR/.chisel.new" "$BIN"
}

# ---- the release's build ---------------------------------------------------------------------
got=false
# (CHISEL_BUILD=1: built here even where the release's build would run. CHISEL_SRC: from that
# folder of source, not GitHub's)
if [ "${CHISEL_BUILD:-}" != 1 ] && [ -z "${CHISEL_SRC:-}" ] && [ "$(uname -m)" = x86_64 ] && ! ldd --version 2>&1 | grep -qi musl; then
    url="${CHISEL_URL:-https://github.com/$REPO/releases/latest/download}"
    say "Downloading Chisel…"
    if fetch "$url/chisel-x86_64-linux" "$TMP/chisel" && fetch "$url/chisel-x86_64-linux.sha256" "$TMP/chisel.sha256"; then
        want="$(awk '{print $1; exit}' "$TMP/chisel.sha256")"
        have="$(sha256sum "$TMP/chisel" 2>/dev/null | awk '{print $1}')"
        if [ -z "$want" ] || [ "$want" != "$have" ]; then
            say "The download didn't match its checksum: not installed."
            exit 1
        fi
        chmod 755 "$TMP/chisel"
        if "$TMP/chisel" --version >/dev/null 2>&1; then
            put "$TMP/chisel"
            got=true
        else
            say "The release's build doesn't run on this system (an older one?): building it instead."
        fi
    else
        say "Couldn't download the release's build: building it instead."
    fi
fi

# ---- else built here -------------------------------------------------------------------------
if [ "$got" = false ]; then
    command -v cargo >/dev/null 2>&1 || [ -x "$HOME/.cargo/bin/cargo" ] || {
        say "Building Chisel needs Rust (1.85 or newer), a C compiler and git: install them (your distro's \"rust\" or https://rustup.rs) and run this again."
        exit 1
    }
    command -v cargo >/dev/null 2>&1 || PATH="$HOME/.cargo/bin:$PATH"
    # (run from a copy of Monolith's source: that copy's Chisel is the one built)
    here="$(cd "$(dirname "$0")" 2>/dev/null && pwd)" || here=""
    if [ -n "${CHISEL_SRC:-}" ]; then
        src="$CHISEL_SRC"
        [ -f "$src/Cargo.toml" ] || { say "No Chisel source in $src."; exit 1; }
    elif [ -n "$here" ] && [ -f "$here/src/engine.rs" ] && grep -qsx 'name = "chisel"' "$here/Cargo.toml"; then
        src="$here"
    else
        command -v git >/dev/null 2>&1 || { say "Building Chisel needs git."; exit 1; }
        say "Getting Chisel's source…"
        # (only Chisel's folder of Monolith's repository)
        git clone -q --depth 1 --filter=blob:none --sparse "https://github.com/$REPO.git" "$TMP/src"
        git -C "$TMP/src" sparse-checkout set monolith/native/chisel
        src="$TMP/src/monolith/native/chisel"
    fi
    say "Building Chisel (a few minutes)…"
    # (its own folder for what it builds: cargo's may be set to somewhere else)
    (cd "$src" && CARGO_TARGET_DIR="${CHISEL_TARGET:-$TMP/target}" cargo build --release --locked)
    put "${CHISEL_TARGET:-$TMP/target}/release/chisel"
fi

# ---- its menu entry and icon -----------------------------------------------------------------
unfinished() { rm -f "$ENTRY.new" "$ICON.new"; say "Chisel is in $BIN, but its menu entry or icon couldn't be made (in $DATA). Put that right and run this again."; exit 1; }
mkdir -p "$DATA/applications" "$DATA/icons/hicolor/scalable/apps" || unfinished
cat > "$ENTRY.new" <<EOF || unfinished
$MARK
# program: $BIN
[Desktop Entry]
Type=Application
Name=Chisel
GenericName=Autoclicker
Comment=Clicks the mouse for you, as often as you like
Exec=$(desktop_exec "$BIN")
Icon=chisel
Terminal=false
Categories=Utility;
Keywords=autoclicker;clicker;mouse;click;auto;macro;
StartupWMClass=chisel
EOF
cat > "$ICON.new" <<'EOF' || unfinished
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <rect x="6" y="6" width="52" height="52" rx="14" fill="#1d1b20"/>
  <g transform="translate(3.2 -3.2) rotate(45 32 32)">
    <rect x="26" y="9" width="12" height="17" rx="4.5" fill="#d0bcff"/>
    <rect x="27.5" y="27.2" width="9" height="3.6" rx="1.3" fill="#7a62b3"/>
    <path d="M29 32h6v5.5l3.6 4.5v5H25.400v-5l3.600-4.500z" fill="#a78bda"/>
    <path d="M25.400 47h13.200v4.600H25.400z" fill="#efe6ff"/>
  </g>
  <g stroke="#d0bcff" stroke-width="2.600" stroke-linecap="round" fill="none">
    <path d="M14.200 39.400v4.200"/>
    <path d="M15.800 48.200l-0 0"/>
    <path d="M20.400 49.800h4.200"/>
  </g>
</svg>
EOF
# (a menu entry or icon of your own there: kept beside it, and back when Chisel is taken out)
if [ "$OURS" = false ]; then
    keep "$ENTRY" || unfinished
    cmp -s "$ICON" "$ICON.new" || keep "$ICON" || unfinished
fi
mv -f "$ICON.new" "$ICON" && mv -f "$ENTRY.new" "$ENTRY" || unfinished
rm -f "$UNFINISHED"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$DATA/applications" >/dev/null 2>&1 || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && [ -f "$DATA/icons/hicolor/index.theme" ] && gtk-update-icon-cache -q "$DATA/icons/hicolor" >/dev/null 2>&1 || true

say "Chisel $("$BIN" --version 2>/dev/null | awk '{print $NF}') is installed: it's in your app menu, or run \`chisel\`."
case ":$PATH:" in *":$BIN_DIR:"*) ;; *) say "($BIN_DIR isn't in your PATH: the menu entry works anyway)";; esac
# (the last line stays "exit 0": `monolith chisel install` tells by it that a download is whole)
exit 0
