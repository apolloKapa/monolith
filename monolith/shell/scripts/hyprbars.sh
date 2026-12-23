#!/bin/sh
# Title bars on every window in Hyprland (Desktop mode, core/Desk.qml): builds the hyprbars plugin
# from the official hyprland-plugins source against the Hyprland headers that come with Hyprland,
# into ~/.local/share/monolith/plugins/hyprbars.so. No root. Run it again after Hyprland updates
# (Settings → Desktop → Desktop mode says when). Monolith loads it while Desktop mode is on.
set -e
dest="${XDG_DATA_HOME:-$HOME/.local/share}/monolith/plugins"
src="${XDG_CACHE_HOME:-$HOME/.cache}/monolith/hyprland-plugins"

for t in git pkg-config make; do
    command -v "$t" >/dev/null || { echo "This needs $t (install it, then run this again)."; exit 1; }
done
command -v g++ >/dev/null || command -v clang++ >/dev/null || { echo "This needs a C++ compiler (g++)."; exit 1; }
pkg-config --exists hyprland || {
    if command -v apt-get >/dev/null; then echo "Hyprland's headers aren't installed. Install them, then run this again: sudo apt install hyprland-dev g++ make pkg-config libgles-dev libpango1.0-dev"
    else echo "Hyprland's headers aren't installed (they come with the hyprland package on Arch and Gentoo)."; fi
    exit 1
}

# the running Hyprland (the plugin must be built for exactly this one)
commit=$(hyprctl version -j 2>/dev/null | sed -n 's/.*"commit": *"\([0-9a-f]*\)".*/\1/p' | head -1)
echo "Hyprland $(pkg-config --modversion hyprland)${commit:+ ($commit)}"

echo "Getting hyprland-plugins…"
if [ -d "$src/.git" ]; then
    git -C "$src" fetch -q origin
    git -C "$src" checkout -q -f origin/main
else
    mkdir -p "$(dirname "$src")"
    git clone -q https://github.com/hyprwm/hyprland-plugins.git "$src"
fi
# the plugins' commit made for this Hyprland, when they list one (hyprpm.toml); else the newest
if [ -n "$commit" ]; then
    pin=$(sed -n "s/.*\[\"$commit\", *\"\([0-9a-f]*\)\"\].*/\1/p" "$src/hyprpm.toml" | head -1)
    if [ -n "$pin" ]; then echo "Using the plugins made for this Hyprland ($pin)"; git -C "$src" checkout -q -f "$pin"; fi
fi

# Monolith's own small change: the double click's speed as a setting (double_click_ms; it was
# 400 ms, fixed: two clicks half a second apart still made a double click). Built without it when
# the plugins have moved on and it no longer fits
patch="$(dirname "$0")/hyprbars-double-click.patch"
if [ -f "$patch" ] && git -C "$src" apply --check "$patch" 2>/dev/null; then
    git -C "$src" apply "$patch" && echo "With Monolith's double-click speed setting" && features="double-click"
else
    echo "(Without the double-click speed setting: it doesn't fit this version)"
fi
# and apps' own minimise buttons working: Hyprland tells windows it can't minimise them, so GTK
# greys its button out and Electron's does nothing. With this the request comes through, and
# Desktop mode puts the window away as with the title bars' own button
patch="$(dirname "$0")/hyprbars-minimize.patch"
if [ -f "$patch" ] && git -C "$src" apply --check "$patch" 2>/dev/null; then
    git -C "$src" apply "$patch" && echo "With apps' own minimise buttons working" && features="${features:+$features }minimize"
else
    echo "(Without apps' own minimise buttons: the change doesn't fit this version)"
fi

echo "Building hyprbars…"
# Lua's headers (Hyprland's config is Lua): some distros keep them in a folder of their own
# (Gentoo: /usr/include/lua5.4), which the plugin's build doesn't look in
luainc=""
for p in lua5.4 lua-5.4 lua54 lua; do
    luainc=$(pkg-config --cflags-only-I "$p" 2>/dev/null | sed 's/-I//g; s/ *$//') && [ -n "$luainc" ] && break
done
[ -z "$luainc" ] && for d in /usr/include/lua5.4 /usr/include/lua54 /usr/include/lua; do [ -f "$d/lua.h" ] && luainc=$d && break; done
[ -n "$luainc" ] && export CPATH="$luainc${CPATH:+:$CPATH}"
# The libraries Hyprland was built against, by its own headers. Debian's have moved on since (its
# Hyprland 0.55.2 was built with hyprutils 0.13.1, its hyprutils headers are 0.14.4): the plugin
# either didn't build, or was laid out for another library than the Hyprland that loads it. Where
# they differ, that library's own headers of that version, just for this build
hdr=""
for d in $(pkg-config --cflags-only-I hyprland 2>/dev/null | sed 's/-I//g'); do
    case "$d" in */hyprland/src) [ -f "$d/version.h" ] && hdr="$d/version.h" && break ;; esac
done
hinc=""
for l in hyprutils hyprlang hyprcursor hyprgraphics aquamarine; do
    [ -n "$hdr" ] || break
    was=$(sed -n "s/^#define $(echo "$l" | tr a-z A-Z)_VERSION  *\"\([0-9][0-9.]*\)\".*/\1/p" "$hdr" | head -1)
    now=$(pkg-config --modversion "$l" 2>/dev/null || true)
    if [ -z "$was" ] || [ -z "$now" ] || [ "$was" = "$now" ]; then continue; fi
    inc="${src%/*}/$l-$was"
    if [ ! -d "$inc/include" ]; then
        rm -rf "$inc"
        git -c advice.detachedHead=false clone -q --depth 1 -b "v$was" "https://github.com/hyprwm/$l.git" "$inc" 2>/dev/null || rm -rf "$inc"
    fi
    if [ -d "$inc/include" ]; then
        echo "With $l $was's headers, as Hyprland was built ($now is installed)"
        hinc="$inc/include${hinc:+:$hinc}"
    else
        echo "(Hyprland was built with $l $was, $now is installed, and that version's headers couldn't be fetched)"
    fi
done
[ -n "$hinc" ] && export CPATH="$hinc${CPATH:+:$CPATH}"
make -C "$src/hyprbars" clean >/dev/null 2>&1 || true
make -C "$src/hyprbars"
mkdir -p "$dest"
cp "$src/hyprbars/hyprbars.so" "$dest/hyprbars.so.new"
mv -f "$dest/hyprbars.so.new" "$dest/hyprbars.so"
# which Hyprland it's for (Monolith only loads it into that one)
printf '%s\n' "${commit:-$(pkg-config --modversion hyprland)}" > "$dest/hyprbars.for"
# what Hyprland's headers said it was built against (Hyprland built again against newer libraries,
# from the same source, takes no plugin made before: Monolith asks for a new build then)
if [ -n "$hdr" ]; then { printf '%s\n' "$hdr"; grep '_VERSION ' "$hdr"; } > "$dest/hyprbars.abi"; else rm -f "$dest/hyprbars.abi"; fi
# (a Hyprland that has refused the old build keeps it in memory and refuses every later one too,
# until it starts anew: Monolith doesn't ask it again meanwhile)
relogin=""
if [ -f "$dest/hyprbars.failed" ] && [ "$(cat "$dest/hyprbars.failed")" = "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]; then relogin=1; else rm -f "$dest/hyprbars.failed"; fi
# (what this build can do beyond the plugin's own: Settings asks for a new build otherwise)
printf '%s\n' "${features:-}" > "$dest/hyprbars.features"
echo
if [ -n "$relogin" ]; then
    echo "Built. The Hyprland that's running refused the old build and takes no other until it starts"
    echo "again: log out and back in, and windows get their title bars."
else
    echo "Done: windows get title bars while Desktop mode is on."
fi
