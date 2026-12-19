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
BIN="$BIN_DIR/strata"
DEFAULT=false
REMOVE=false
for a in "$@"; do
    case "$a" in
        --default) DEFAULT=true ;;
        --remove | --uninstall) REMOVE=true ;;
        -h | --help) sed -n '2,12p' "$0" 2>/dev/null | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "strata: unknown option $a (--default, --remove)" >&2; exit 2 ;;
    esac
done

say() { printf '%s\n' "$*"; }
[ "$(id -u)" = 0 ] && { say "Run this as yourself, not as root: Strata goes in your own folders."; exit 1; }

# ---- taking it out ---------------------------------------------------------------------------
if [ "$REMOVE" = true ]; then
    # (apps ask where to save in the window they had before; an older Strata doesn't know this)
    if [ -x "$BIN" ] && "$BIN" --help 2>/dev/null | grep -q -- --chooser; then "$BIN" --chooser off >/dev/null 2>&1 || true; fi
    rm -f "$BIN" "$DATA/applications/strata.desktop" "$DATA/icons/hicolor/scalable/apps/strata.svg"
    f="$DATA/dbus-1/services/org.freedesktop.FileManager1.service"
    grep -qs "strata --service" "$f" && rm -f "$f"
    rm -f "$DATA/dbus-1/services/org.freedesktop.impl.portal.desktop.strata.service" "$DATA/xdg-desktop-portal/portals/strata.portal"
    # (folders open in what they opened in before; xdg-mime has no "unset", so the line goes)
    m="${XDG_CONFIG_HOME:-$HOME/.config}/mimeapps.list"
    if grep -qs '^inode/directory=strata.desktop' "$m"; then
        sed -i.strata-bak '/^inode\/directory=strata.desktop/d' "$m" && rm -f "$m.strata-bak"
    fi
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$DATA/applications" >/dev/null 2>&1 || true
    say "Strata is removed. Its settings stay in ${XDG_CONFIG_HOME:-$HOME/.config}/strata."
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
    (cd "$TMP/src/monolith/native/strata" && cargo build --release --locked)
    put "$TMP/src/monolith/native/strata/target/release/strata"
fi

# ---- its menu entry, icon, and "show in folder" for browsers ---------------------------------
mkdir -p "$DATA/applications" "$DATA/icons/hicolor/scalable/apps" "$DATA/dbus-1/services"
cat > "$DATA/applications/strata.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Strata
GenericName=File Manager
Comment=Browse, manage and convert your files
Exec=$BIN %U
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
printf '[D-BUS Service]\nName=org.freedesktop.impl.portal.desktop.strata\nExec=%s --portal\n' "$BIN" > "$DATA/dbus-1/services/org.freedesktop.impl.portal.desktop.strata.service"
mkdir -p "$DATA/xdg-desktop-portal/portals"
printf '[portal]\nDBusName=org.freedesktop.impl.portal.desktop.strata\nInterfaces=org.freedesktop.impl.portal.FileChooser\n' > "$DATA/xdg-desktop-portal/portals/strata.portal"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$DATA/applications" >/dev/null 2>&1 || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && [ -f "$DATA/icons/hicolor/index.theme" ] && gtk-update-icon-cache -q "$DATA/icons/hicolor" >/dev/null 2>&1 || true

if [ "$DEFAULT" = true ]; then
    # (folders open in it, and browsers' "show in folder" asks it)
    printf '[D-BUS Service]\nName=org.freedesktop.FileManager1\nExec=%s --service\n' "$BIN" > "$DATA/dbus-1/services/org.freedesktop.FileManager1.service"
    mkdir -p "${XDG_CONFIG_HOME:-$HOME/.config}"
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
exit 0
