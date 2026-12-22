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
ICON="$DATA/icons/hicolor/scalable/apps/vessel.svg"
# (the menu entry's first line: how this install is told from a Vessel of your own; the same
# words as Monolith's installer writes, install/modules/vessel.sh)
MARK="# Made by Monolith (Vessel). monolith vessel remove takes it out."
REMOVE=false
ONLY_OURS=false
for a in "$@"; do
    case "$a" in
        # (--default: taken as Strata's installer takes it; Vessel has nothing to be the default of)
        --default) ;;
        --remove | --uninstall) REMOVE=true ;;
        # (with --remove: Monolith going altogether, which leaves a Vessel of your own as it is)
        --ours) ONLY_OURS=true ;;
        -h | --help) sed -n '2,10p' "$0" 2>/dev/null | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "vessel: unknown option $a (--remove)" >&2; exit 2 ;;
    esac
done

say() { printf '%s\n' "$*"; }
[ "$(id -u)" = 0 ] && { say "Run this as yourself, not as root: Vessel goes in your own folders."; exit 1; }

# ---- small tools (Vessel's and Strata's get.sh have the same ones) ----------------------------
# program_of ENTRY NAME: the program an installed menu entry of ours starts (its "# program:"
# line; an entry from before there was one: its Exec line), when it's still there
program_of() {
    [ -f "$1" ] || return 1
    p="$(sed -n 's/^# program: //p' "$1" | head -n 1)"
    [ -n "$p" ] || p="$(sed -n 's/^Exec=\(\/.*\) %[FU]$/\1/p' "$1" | head -n 1)"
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
# mime_drop ID [KEY WAS]: one app (its whole name) out of your lists of what opens what, the others
# in their order. When it was the one in use for KEY, WAS (what was used before it) takes its place
# (Monolith's installer has the same in install/modules/edit.sh)
mime_drop() {
    for m in "$CONF/mimeapps.list" "$CONF"/*-mimeapps.list; do
        [ -f "$m" ] && grep -qF -e "$1" "$m" || continue
        # (a link to one kept elsewhere stays a link)
        m="$(readlink -f "$m" 2>/dev/null || printf '%s\n' "$m")"
        if cp -p "$m" "$m.monolith-new" && MD_ID="$1" MD_KEY="${2:-}" MD_WAS="${3:-}" awk '
            function trim(s) { sub(/^[ \t\r]+/, "", s); sub(/[ \t\r]+$/, "", s); return s }
            BEGIN { id = ENVIRON["MD_ID"]; key = ENVIRON["MD_KEY"]; was = ENVIRON["MD_WAS"] }
            /^[ \t]*\[/ { sec = trim($0); print; next }
            /^[ \t]*#/ || !index($0, "=") || !index($0, id) { print; next }
            {
                p = index($0, "="); n = split(substr($0, p + 1), v, ";")
                first = ""; hit = 0; new = ";"; count = 0
                for (i = 1; i <= n; i++) { v[i] = trim(v[i]); if (v[i] != "" && first == "") first = v[i]; if (v[i] == id) hit = 1 }
                if (!hit) { print; next }
                if (first == id && !done && key != "" && sec == "[Default Applications]" && trim(substr($0, 1, p - 1)) == key) {
                    done = 1; m = split(was, w, ";")
                    for (i = 1; i <= m; i++) { x = trim(w[i]); if (x != "" && x != id && !index(new, ";" x ";")) { new = new x ";"; count++ } }
                }
                for (i = 1; i <= n; i++) if (v[i] != "" && v[i] != id && !index(new, ";" v[i] ";")) { new = new v[i] ";"; count++ }
                if (!count) next
                new = substr(new, 2)
                if (count == 1) new = substr(new, 1, length(new) - 1)
                print substr($0, 1, p) new
            }' "$m" > "$m.monolith-new" && mv -f "$m.monolith-new" "$m"; then :
        else rm -f "$m.monolith-new"; say "Couldn't change $m: $1 is still in it."; fi
    done
}

# (installed before, by this or by Monolith's installer: that program is the one meant, whatever
# XDG_BIN_HOME says now. vessel-unfinished: Monolith's installer couldn't make its menu entry)
UNFINISHED="${XDG_STATE_HOME:-$HOME/.local/state}/monolith/vessel-unfinished"
OURS=false
if grep -qsF "$MARK" "$ENTRY"; then
    OURS=true
    if p="$(program_of "$ENTRY" vessel)"; then BIN="$p"; BIN_DIR="${p%/*}"; fi
elif [ -f "$UNFINISHED" ]; then
    OURS=true
fi

# ---- taking it out ---------------------------------------------------------------------------
if [ "$REMOVE" = true ]; then
    # (a Vessel of your own, or a menu entry you made for it: all of it left as it is)
    if [ "$OURS" = false ]; then
        if [ -e "$BIN" ]; then
            [ "$ONLY_OURS" = false ] || { say "The Vessel in $BIN is your own, so it's left alone."; exit 0; }
            say "The Vessel in $BIN wasn't put there by this installer (it has no menu entry that says so), so it's left alone. To delete it: rm \"$BIN\""
            exit 1
        fi
        [ "$ONLY_OURS" = true ] || say "Vessel isn't installed."
        exit 0
    fi
    # ("open .exe files with Vessel", when it starts this program: it would open nothing now.
    # Out of the menu and of your defaults, so those files open in what else can)
    open="$DATA/applications/vessel-open.desktop"
    if grep -qsF -e "Exec=$(desktop_exec "$BIN") --open" -e "Exec=$BIN --open" -e "Exec=\"$BIN\" --open" -e "Exec='$BIN' --open" "$open"; then
        rm -f "$open"
        mime_drop vessel-open.desktop
    fi
    rm -f "$BIN" "$BIN_DIR"/.vessel.* "$ENTRY" "$ICON" "$UNFINISHED"
    # (what was there before Vessel was installed)
    for f in "$BIN" "$ENTRY" "$ICON"; do back "$f"; done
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
    # (a Vessel of your own there, with a menu entry you made: kept, as the entry is below)
    if [ "$OURS" = false ] && [ -e "$ENTRY" ]; then keep "$BIN" || exit 1; fi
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
    # (its own folder for what it builds: cargo's may be set to somewhere else)
    (cd "$TMP/src/monolith/native/vessel" && CARGO_TARGET_DIR="$TMP/target" cargo build --release --locked)
    put "$TMP/target/release/vessel"
fi

# ---- its menu entry and icon -----------------------------------------------------------------
# (Vessel makes entries of its own as you use it, vessel-open.desktop and a vessel-<id>.desktop
# for each game's shortcut: other files, left alone)
unfinished() { rm -f "$ENTRY.new" "$ICON.new"; say "Vessel is in $BIN, but its menu entry or icon couldn't be made (in $DATA). Put that right and run this again."; exit 1; }
mkdir -p "$DATA/applications" "$DATA/icons/hicolor/scalable/apps" || unfinished
cat > "$ENTRY.new" <<EOF || unfinished
$MARK
# program: $BIN
[Desktop Entry]
Type=Application
Name=Vessel
GenericName=Game launcher
Comment=Play games and run apps from outside Steam with Proton, Wine or natively
Exec=$(desktop_exec "$BIN") %F
Icon=vessel
Terminal=false
Categories=Game;
Keywords=games;launcher;proton;wine;ge-proton;exe;
StartupWMClass=vessel
EOF
cat > "$ICON.new" <<'EOF' || unfinished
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
# (a menu entry or icon of your own there: kept beside it, and back when Vessel is taken out)
if [ "$OURS" = false ]; then
    keep "$ENTRY" || unfinished
    cmp -s "$ICON" "$ICON.new" || keep "$ICON" || unfinished
fi
mv -f "$ICON.new" "$ICON" && mv -f "$ENTRY.new" "$ENTRY" || unfinished
rm -f "$UNFINISHED"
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
# (the last line stays "exit 0": `monolith vessel install` tells by it that a download is whole)
exit 0
