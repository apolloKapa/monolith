#!/bin/sh
# Wallpapers made for the system this is (Debian's on Debian...), from Monolith's wallpaper pack:
#   distro_walls.sh DIR [ID]
# ID: another system's than this one's, as os-release has it. Prints each picture that's new. One
# already there is never replaced. A system the pack has none for gets those for any Linux. What
# couldn't be downloaded is noted in DIR/.monolith-distro: the installer's Update tries again.
dir=$1 id=${2:-}
base=${WALLPAPER_DISTROS_URL:-https://raw.githubusercontent.com/apolloKapa/wallpapers/main/distros}
[ -n "$dir" ] || { echo "distro_walls.sh: which folder?" >&2; exit 2; }
mkdir -p "$dir" 2>/dev/null && [ -w "$dir" ] || { echo "distro_walls.sh: $dir can't be written" >&2; exit 1; }

if [ -z "$id" ]; then
    for f in /etc/os-release /usr/lib/os-release /var/run/os-release; do
        [ -r "$f" ] && { id=$(sed -n 's/^ID=//p' "$f" | head -n 1 | tr -d "\"'" | tr 'A-Z' 'a-z'); break; }
    done
    [ -n "$id" ] || id=$(uname -s | tr 'A-Z' 'a-z')
fi
# (openSUSE says which one it is: opensuse-tumbleweed, opensuse-leap. The same for Fedora's)
case "$id" in opensuse*) id=opensuse ;; fedora-*) id=fedora ;; esac

missed() { : > "$dir/.monolith-distro" 2>/dev/null; echo "distro_walls.sh: $1" >&2; exit 1; }
get() { curl -fsSL --connect-timeout 15 --max-time 180 --retry 2 -o "$1" "$2"; }
sum() { if command -v sha256sum >/dev/null 2>&1; then sha256sum < "$1" | cut -d' ' -f1; else sha256 -q "$1"; fi; }

command -v curl >/dev/null 2>&1 || missed "curl is missing"
tmp=$(mktemp -d "${TMPDIR:-/tmp}/monolith-distro.XXXXXX") || exit 1
trap 'rm -rf "$tmp"; rm -f "$dir"/.monolith-distro-part' EXIT
trap 'exit 1' INT TERM HUP
get "$tmp/list" "$base/files.tsv" || missed "the list couldn't be downloaded"

tab=$(printf '\t')
awk -F'\t' -v i="$id" '$1 == i' "$tmp/list" > "$tmp/mine"
# (the penguin is Linux's: not for a BSD)
[ -s "$tmp/mine" ] || { [ "$(uname -s)" = Linux ] && awk -F'\t' '$1 == "linux"' "$tmp/list" > "$tmp/mine"; }

bad=0
while IFS="$tab" read -r own name size want; do
    # (names come from the list: no paths, nothing odd)
    case "$own$name" in *[!A-Za-z0-9\ ._-]*) continue ;; esac
    case "$name" in .*) continue ;; *.jpg|*.png|*.webp) ;; *) continue ;; esac
    { [ -e "$dir/$name" ] || [ -L "$dir/$name" ]; } && continue
    part=$dir/.monolith-distro-part
    if get "$part" "$base/$own/$(printf '%s' "$name" | sed 's/ /%20/g')" && [ "$(wc -c < "$part" | tr -d ' ')" = "$size" ] && [ "$(sum "$part")" = "$want" ]; then
        mv "$part" "$dir/$name" && printf '%s\n' "$dir/$name"
    else rm -f "$part"; bad=$((bad + 1)); fi
done < "$tmp/mine"
[ "$bad" = 0 ] || missed "$bad"
rm -f "$dir/.monolith-distro"
