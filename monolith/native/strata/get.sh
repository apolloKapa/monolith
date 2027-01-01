#!/bin/sh
# Strata, Monolith's file manager, on its own: for any Linux or FreeBSD desktop, with or without
# Monolith.
#
#   curl -fsSL https://raw.githubusercontent.com/apolloKapa/monolith/main/monolith/native/strata/get.sh | sh
#   … | sh -s -- --default    also make it the app your folders open in
#   … | sh -s -- --remove     take it out again (your settings in ~/.config/strata stay)
#
# Everything goes in your own folders (~/.local): no password is asked. It takes the newest
# release's build (checked against its checksum); where that can't run (not x86_64, musl, a
# system older than 2022, FreeBSD) it builds Strata from source when Rust is there (FreeBSD also
# needs pkgconf and wayland: pkg install rust pkgconf wayland).
set -eu

REPO=apolloKapa/monolith
BIN_DIR="${XDG_BIN_HOME:-$HOME/.local/bin}"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
CONF="${XDG_CONFIG_HOME:-$HOME/.config}"
BIN="$BIN_DIR/strata"
ENTRY="$DATA/applications/strata.desktop"
# ("show in folder", which browsers and other apps ask for)
FM1="$DATA/dbus-1/services/org.freedesktop.FileManager1.service"
DEFAULT=false
REMOVE=false
ONLY_OURS=false
for a in "$@"; do
    case "$a" in
        --default) DEFAULT=true ;;
        --remove | --uninstall) REMOVE=true ;;
        --ours) ONLY_OURS=true ;;
        -h | --help) sed -n '2,12p' "$0" 2>/dev/null | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "strata: unknown option $a (--default, --remove)" >&2; exit 2 ;;
    esac
done

say() { printf '%s\n' "$*"; }
[ "$(id -u)" = 0 ] && { say "Run this as yourself, not as root: Strata goes in your own folders."; exit 1; }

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
# a path as a D-Bus service's Exec line wants it (a shell's quotes)
dbus_exec() {
    case "$1" in
        *[!A-Za-z0-9_@%+=:,./-]*) printf "'%s'" "$(printf '%s' "$1" | sed "s/'/'\\\\''/g")" ;;
        *) printf '%s' "$1" ;;
    esac
}
# serves FILE --service|--portal: is this D-Bus service the one that starts this very program?
serves() { grep -qsxF -e "Exec=$(dbus_exec "$BIN") $2" -e "Exec=$BIN $2" "$1"; }

# (installed before: that program is the one meant, whatever XDG_BIN_HOME says now. A menu entry
# of your own for a Strata somewhere else isn't this one's)
if p="$(program_of "$ENTRY" strata)" && { grep -q '^# program: ' "$ENTRY" || [ "$p" = "$HOME/.local/bin/strata" ]; }; then BIN="$p"; BIN_DIR="${p%/*}"; fi
OURS=false
if [ ! -f "$ENTRY" ] || grep -qxF -e "# program: $BIN" -e "Exec=$BIN %U" -e "Exec=strata %U" "$ENTRY"; then OURS=true; fi

# ---- taking it out ---------------------------------------------------------------------------
if [ "$REMOVE" = true ]; then
    # (--ours: Monolith going altogether, which leaves a Strata of your own as it is)
    if [ "$ONLY_OURS" = true ] && { [ "$OURS" = false ] || [ ! -f "$ENTRY" ]; }; then
        # (a program called strata without Monolith's menu entry isn't Monolith's: it was deleted)
        [ ! -e "$BIN" ] || say "The Strata in $BIN has no menu entry of Monolith's, so it's left alone."
        exit 0
    fi
    # (apps ask where to save in the window they had before; an older Strata doesn't know this)
    if [ -x "$BIN" ] && "$BIN" --help 2>/dev/null | grep -q -- --chooser; then
        if out="$("$BIN" --chooser off 2>&1)"; then
            # (its first line only says that it's off)
            printf '%s\n' "$out" | sed 1d
        else
            # (Strata has to stay: what's left still asks for it, and it's what takes that back)
            printf '%s\n' "$out"
            say "Strata is still installed, because apps would go on asking it where to open and save files. Put that right, then remove it again."
            exit 1
        fi
    fi
    # what of it runs by itself: "show in folder", the file chooser, mounting drives (a Strata
    # window keeps going till you close it, with what it's copying)
    for p in $(pgrep -u "$(id -u)" -x strata 2>/dev/null); do
        if [ -r "/proc/$p/cmdline" ]; then a="$(tr '\0' ' ' < "/proc/$p/cmdline")"; else a="$(ps -ww -o args= -p "$p" 2>/dev/null)" || continue; fi
        case "${a% }" in "$BIN --automount" | "$BIN --service" | "$BIN --portal") kill "$p" 2>/dev/null || true ;; esac
    done
    # (mounting drives at login. Its switch in Strata's settings stays as you had it)
    f="$CONF/autostart/strata-automount.desktop"
    if grep -qsxF -e "Exec=\"$BIN\" --automount" -e "Exec=\"$BIN (deleted)\" --automount" "$f"; then rm -f "$f"; fi
    if serves "$FM1" --service; then rm -f "$FM1"; back "$FM1"; fi
    f="$DATA/dbus-1/services/org.freedesktop.impl.portal.desktop.strata.service"
    if [ ! -f "$f" ] || serves "$f" --portal; then rm -f "$f" "$DATA/xdg-desktop-portal/portals/strata.portal"; fi
    rm -f "$BIN" "$BIN_DIR"/.strata.*
    back "$BIN"
    # (folders open in what they opened in before: the one Monolith's installer noted, else the
    # next in the list, else your desktop's own)
    if [ "$OURS" = true ]; then
        rm -f "$ENTRY" "$DATA/icons/hicolor/scalable/apps/strata.svg"
        note="${XDG_STATE_HOME:-$HOME/.local/state}/monolith/folders-before"
        mime_drop strata.desktop inode/directory "$(head -n 1 "$note" 2>/dev/null || true)"
        rm -f "$note"
    fi
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$DATA/applications" >/dev/null 2>&1 || true
    say "Strata is removed. Its settings stay in $CONF/strata."
    exit 0
fi

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT INT TERM

fetch() { # url file
    if command -v curl >/dev/null 2>&1; then curl -fsSL --proto '=https' --retry 2 --connect-timeout 15 -o "$2" "$1"
    elif command -v wget >/dev/null 2>&1; then wget -q -O "$2" "$1"
    else say "Needs curl or wget to download."; return 1; fi
}

put() { # a new build in place, even over a running one (it keeps the old file until it closes)
    mkdir -p "$BIN_DIR"
    # (a program of your own called strata there: kept beside it)
    if [ "$OURS" = false ] || [ ! -f "$ENTRY" ]; then keep "$BIN" || exit 1; fi
    cp "$1" "$BIN_DIR/.strata.new" && chmod 755 "$BIN_DIR/.strata.new" && mv -f "$BIN_DIR/.strata.new" "$BIN"
}

# ---- the release's build ---------------------------------------------------------------------
got=false
# (STRATA_BUILD=1: built here even where the release's build would run)
if [ "${STRATA_BUILD:-}" != 1 ] && [ "$(uname -s)" = Linux ] && [ "$(uname -m)" = x86_64 ] && ! ldd --version 2>&1 | grep -qi musl; then
    url="https://github.com/$REPO/releases/latest/download"
    say "Downloading Strata…"
    if fetch "$url/strata-x86_64-linux" "$TMP/strata" && fetch "$url/strata-x86_64-linux.sha256" "$TMP/strata.sha256"; then
        want="$(awk '{print $1; exit}' "$TMP/strata.sha256")"
        have="$(sha256sum "$TMP/strata" 2>/dev/null | awk '{print $1}')"
        if [ -z "$want" ] || [ "$want" != "$have" ]; then
            say "The download didn't match its checksum: not installed."
            exit 1
        fi
        chmod 755 "$TMP/strata"
        if "$TMP/strata" --version >/dev/null 2>&1; then
            put "$TMP/strata"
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
        say "Building Strata needs Rust (1.85 or newer) and git: install them (your distro's \"rust\" or https://rustup.rs) and run this again."
        exit 1
    }
    command -v cargo >/dev/null 2>&1 || PATH="$HOME/.cargo/bin:$PATH"
    command -v git >/dev/null 2>&1 || { say "Building Strata needs git."; exit 1; }
    say "Getting Strata's source…"
    # (only Strata's folder of Monolith's repository)
    git clone -q --depth 1 --filter=blob:none --sparse "https://github.com/$REPO.git" "$TMP/src"
    git -C "$TMP/src" sparse-checkout set monolith/native/strata
    say "Building Strata (a few minutes)…"
    # (its own folder for what it builds: cargo's may be set to somewhere else)
    (cd "$TMP/src/monolith/native/strata" && CARGO_TARGET_DIR="$TMP/target" cargo build --release --locked)
    put "$TMP/target/release/strata"
fi

# ---- its menu entry, icon, and "show in folder" for browsers ---------------------------------
mkdir -p "$DATA/applications" "$DATA/icons/hicolor/scalable/apps" "$DATA/dbus-1/services"
cat > "$ENTRY" <<EOF
# program: $BIN
[Desktop Entry]
Type=Application
Name=Strata
GenericName=File Manager
Comment=Browse, manage and convert your files
Exec=$(desktop_exec "$BIN") %U
Icon=strata
Terminal=false
Categories=System;FileTools;FileManager;Utility;
MimeType=inode/directory;
StartupWMClass=strata
Keywords=files;folders;browser;explorer;convert;
EOF
cat > "$DATA/icons/hicolor/scalable/apps/strata.svg" <<'EOF'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <rect x="6" y="6" width="52" height="52" rx="14" fill="#1d1b20"/>
  <path d="M14 23.5 32 15l18 8.5L32 32z" fill="#d0bcff"/>
  <path d="M14 32.5 32 41l18-8.5-5-2.4L32 36.3l-13-6.2z" fill="#a78bda"/>
  <path d="M14 41.5 32 50l18-8.5-5-2.4L32 45.3l-13-6.2z" fill="#7a62b3"/>
</svg>
EOF
# (the file chooser apps get through the desktop portal: used only where the portal's settings
# pick it: Settings → Files → Other apps, or `strata --chooser on`)
printf '[D-BUS Service]\nName=org.freedesktop.impl.portal.desktop.strata\nExec=%s --portal\n' "$(dbus_exec "$BIN")" > "$DATA/dbus-1/services/org.freedesktop.impl.portal.desktop.strata.service"
mkdir -p "$DATA/xdg-desktop-portal/portals"
printf '[portal]\nDBusName=org.freedesktop.impl.portal.desktop.strata\nInterfaces=org.freedesktop.impl.portal.FileChooser\n' > "$DATA/xdg-desktop-portal/portals/strata.portal"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$DATA/applications" >/dev/null 2>&1 || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && [ -f "$DATA/icons/hicolor/index.theme" ] && gtk-update-icon-cache -q "$DATA/icons/hicolor" >/dev/null 2>&1 || true

if [ "$DEFAULT" = true ]; then
    # (folders open in it, and browsers' "show in folder" asks it)
    # (a service of your own there: kept beside it, and back when Strata is taken out)
    serves "$FM1" --service || keep "$FM1"
    printf '[D-BUS Service]\nName=org.freedesktop.FileManager1\nExec=%s --service\n' "$(dbus_exec "$BIN")" > "$FM1"
    mkdir -p "$CONF"
    if command -v xdg-mime >/dev/null 2>&1; then xdg-mime default strata.desktop inode/directory
    else say "(xdg-mime isn't installed: open a folder's \"Open with\" in your old file manager to pick Strata)"; fi
fi

say "Strata $("$BIN" --version 2>/dev/null | awk '{print $NF}') is installed: it's in your app menu, or run \`strata\`."
case ":$PATH:" in *":$BIN_DIR:"*) ;; *) say "($BIN_DIR isn't in your PATH: the menu entry works anyway)";; esac
[ "$DEFAULT" = true ] || say "To make it the app folders open in: run this again with --default."

# ---- what converting can use -----------------------------------------------------------------
missing=""
for p in ffmpeg:"sound and video" magick:"more picture formats" 7z:"archives" pdftoppm:"PDF pages (poppler)" tesseract:"text from pictures" potrace:"traced SVGs" udisksctl:"drives (udisks2; bsdisks on FreeBSD)"; do
    command -v "${p%%:*}" >/dev/null 2>&1 || missing="$missing
  ${p%%:*}: ${p#*:}"
done
[ -n "$missing" ] && say "Strata converts more with these (from your distro's packages):$missing"
# (the last line stays "exit 0": `monolith strata install` tells by it that a download is whole)
exit 0
