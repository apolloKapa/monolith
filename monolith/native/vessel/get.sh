#!/bin/sh
# Vessel, Monolith's launcher for the games and apps you have outside Steam, on its own: for any
# Linux desktop, with or without Monolith.
#
#   curl -fsSL https://raw.githubusercontent.com/apolloKapa/monolith/main/monolith/native/vessel/get.sh | sh
#   … | sh -s -- --remove     take it out again (your library, settings and prefixes stay)
#
# Everything goes in your own folders (~/.local): no password is asked. It takes the newest
# release's build (checked against its checksum); where that can't run (not x86_64, musl, a
# system older than 2022) it builds Vessel from source when Rust is there.
set -eu

REPO=apolloKapa/monolith
BIN_DIR="${XDG_BIN_HOME:-$HOME/.local/bin}"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
CONF="${XDG_CONFIG_HOME:-$HOME/.config}"
BIN="$BIN_DIR/vessel"
ENTRY="$DATA/applications/vessel.desktop"
# (the menu entry's first line: how this install is told from a Vessel of your own; the same
# words as Monolith's installer writes, install/modules/vessel.sh)
MARK="# Made by Monolith (Vessel). monolith vessel remove takes it out."
REMOVE=false
for a in "$@"; do
    case "$a" in
        # (--default: taken as Strata's installer takes it; Vessel has nothing to be the default of)
        --default) ;;
        --remove | --uninstall) REMOVE=true ;;
        -h | --help) sed -n '2,10p' "$0" 2>/dev/null | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "vessel: unknown option $a (--remove)" >&2; exit 2 ;;
    esac
done

say() { printf '%s\n' "$*"; }
[ "$(id -u)" = 0 ] && { say "Run this as yourself, not as root: Vessel goes in your own folders."; exit 1; }

# ---- taking it out ---------------------------------------------------------------------------
if [ "$REMOVE" = true ]; then
    # ("open .exe files with Vessel", when it starts this program: it would open nothing now.
    # Out of the menu and of your defaults, so those files open in what else can)
    open="$DATA/applications/vessel-open.desktop"
    if grep -qsF -e "Exec=$BIN --open" -e "Exec='$BIN' --open" "$open"; then
        rm -f "$open"
        m="$CONF/mimeapps.list"
        if grep -qs 'vessel-open\.desktop' "$m"; then
            awk '{ if (index($0, "vessel-open.desktop")) { gsub(/vessel-open\.desktop;?/, ""); if ($0 ~ /^[^=]*=$/) next } print }' "$m" > "$m.vessel-new" \
                && mv -f "$m.vessel-new" "$m" || rm -f "$m.vessel-new"
        fi
    fi
    rm -f "$BIN" "$BIN_DIR/.vessel.new"
    # (a menu entry that isn't this installer's, a Vessel of your own: left as it is)
    if [ ! -f "$ENTRY" ] || grep -qsF "$MARK" "$ENTRY"; then
        rm -f "$ENTRY" "$DATA/icons/hicolor/scalable/apps/vessel.svg"
    fi
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$DATA/applications" >/dev/null 2>&1 || true
    say "Vessel is removed. Your library and settings stay in $CONF/vessel, your covers and prefixes in $DATA/vessel."
    exit 0
fi

[ "$(uname -s)" = Linux ] || { say "Vessel runs on Linux only (it starts games through Proton and Wine)."; exit 1; }

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT INT TERM

fetch() { # url file
    if command -v curl >/dev/null 2>&1; then
        # (VESSEL_URL: a folder of your own to take the build from, a file:// one too)
        if [ -n "${VESSEL_URL:-}" ]; then curl -fsSL --retry 2 --connect-timeout 15 -o "$2" "$1"
        else curl -fsSL --proto '=https' --retry 2 --connect-timeout 15 -o "$2" "$1"; fi
    elif command -v wget >/dev/null 2>&1; then wget -q -O "$2" "$1"
    else say "Needs curl or wget to download."; return 1; fi
}

put() { # a new build in place, even over a running one (it keeps the old file until it closes)
    mkdir -p "$BIN_DIR"
    cp "$1" "$BIN_DIR/.vessel.new" && chmod 755 "$BIN_DIR/.vessel.new" && mv -f "$BIN_DIR/.vessel.new" "$BIN"
}

# ---- the release's build ---------------------------------------------------------------------
got=false
# (VESSEL_BUILD=1: built here even where the release's build would run)
if [ "${VESSEL_BUILD:-}" != 1 ] && [ "$(uname -m)" = x86_64 ] && ! ldd --version 2>&1 | grep -qi musl; then
    url="${VESSEL_URL:-https://github.com/$REPO/releases/latest/download}"
    say "Downloading Vessel…"
    if fetch "$url/vessel-x86_64-linux" "$TMP/vessel" && fetch "$url/vessel-x86_64-linux.sha256" "$TMP/vessel.sha256"; then
        want="$(awk '{print $1; exit}' "$TMP/vessel.sha256")"
        have="$(sha256sum "$TMP/vessel" 2>/dev/null | awk '{print $1}')"
        if [ -z "$want" ] || [ "$want" != "$have" ]; then
            say "The download didn't match its checksum: not installed."
            exit 1
        fi
        chmod 755 "$TMP/vessel"
        if "$TMP/vessel" --version >/dev/null 2>&1; then
            put "$TMP/vessel"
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
        say "Building Vessel needs Rust (1.85 or newer), a C compiler and git: install them (your distro's \"rust\" or https://rustup.rs) and run this again."
        exit 1
    }
    command -v cargo >/dev/null 2>&1 || PATH="$HOME/.cargo/bin:$PATH"
    command -v git >/dev/null 2>&1 || { say "Building Vessel needs git."; exit 1; }
    say "Getting Vessel's source…"
    # (only Vessel's folder of Monolith's repository)
    git clone -q --depth 1 --filter=blob:none --sparse "https://github.com/$REPO.git" "$TMP/src"
    git -C "$TMP/src" sparse-checkout set monolith/native/vessel
    say "Building Vessel (a few minutes)…"
    (cd "$TMP/src/monolith/native/vessel" && cargo build --release --locked)
    put "$TMP/src/monolith/native/vessel/target/release/vessel"
fi

# ---- its menu entry and icon -----------------------------------------------------------------
# (Vessel makes entries of its own as you use it, vessel-open.desktop and a vessel-<id>.desktop
# for each game's shortcut: other files, left alone)
mkdir -p "$DATA/applications" "$DATA/icons/hicolor/scalable/apps"
cat > "$ENTRY" <<EOF
$MARK
[Desktop Entry]
Type=Application
Name=Vessel
GenericName=Game launcher
Comment=Play games and run apps from outside Steam with Proton, Wine or natively
Exec=$BIN %F
Icon=vessel
Terminal=false
Categories=Game;
Keywords=games;launcher;proton;wine;ge-proton;exe;
StartupWMClass=vessel
EOF
cat > "$DATA/icons/hicolor/scalable/apps/vessel.svg" <<'EOF'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs>
    <linearGradient id="tile" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#22202e"/>
      <stop offset="1" stop-color="#121118"/>
    </linearGradient>
    <linearGradient id="liquid" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#5ee7df"/>
      <stop offset="0.55" stop-color="#7f8cff"/>
      <stop offset="1" stop-color="#b06cff"/>
    </linearGradient>
    <radialGradient id="glow" cx="0.5" cy="0.62" r="0.5">
      <stop offset="0" stop-color="#7f8cff" stop-opacity="0.45"/>
      <stop offset="1" stop-color="#7f8cff" stop-opacity="0"/>
    </radialGradient>
  </defs>
  <rect x="2" y="2" width="60" height="60" rx="14" fill="url(#tile)"/>
  <circle cx="32" cy="39" r="24" fill="url(#glow)"/>
  <!-- the liquid, with a gentle wave on top -->
  <path d="M17.46 32 C22 29.5 26 34.5 32 32 C38 29.5 42 34.5 46.54 32 A16.5 16.5 0 1 1 17.46 32 Z" fill="url(#liquid)"/>
  <!-- the flask -->
  <path d="M27 9 H37 V22.5 A18 18 0 1 1 27 22.5 Z" fill="none" stroke="#e8e8f2" stroke-width="3" stroke-linejoin="round"/>
  <rect x="24.5" y="7" width="15" height="4" rx="2" fill="#e8e8f2"/>
  <!-- play -->
  <path d="M28.5 36.5 L39.5 43 L28.5 49.5 Z" fill="#ffffff" stroke="#ffffff" stroke-width="1.5" stroke-linejoin="round"/>
  <!-- a highlight on the glass -->
  <path d="M19.2 29.5 A14 14 0 0 1 24.5 25" fill="none" stroke="#ffffff" stroke-opacity="0.55" stroke-width="2" stroke-linecap="round"/>
</svg>
EOF
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$DATA/applications" >/dev/null 2>&1 || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && [ -f "$DATA/icons/hicolor/index.theme" ] && gtk-update-icon-cache -q "$DATA/icons/hicolor" >/dev/null 2>&1 || true

say "Vessel $("$BIN" --version 2>/dev/null | awk '{print $NF}') is installed: it's in your app menu, or run \`vessel\`."
case ":$PATH:" in *":$BIN_DIR:"*) ;; *) say "($BIN_DIR isn't in your PATH: the menu entry works anyway)";; esac

# ---- what it can use -------------------------------------------------------------------------
missing=""
for p in bsdtar:"archives dropped on it (libarchive)" winetricks:"extras in a game's prefix" gamescope:"games in their own screen" mangohud:"the frame counter" gamemoderun:"GameMode"; do
    command -v "${p%%:*}" >/dev/null 2>&1 || missing="$missing
  ${p%%:*}: ${p#*:}"
done
[ -n "$missing" ] && say "Vessel does more with these (from your distro's packages):$missing"
exit 0
