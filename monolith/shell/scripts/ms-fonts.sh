#!/bin/sh
# Microsoft's fonts, for documents and pages made with them (Settings -> Extras -> Packs, or
# `monolith fonts`) (#99). For you alone, in ~/.local/share/fonts/monolith-microsoft: no password.
#   ms-fonts.sh install [--yes]   the ones Microsoft gives away (its core fonts, from
#                                 corefonts.sourceforge.net, each file checked; --yes: their licence
#                                 agreed to), free fonts of the same widths for Calibri, Cambria and
#                                 Segoe UI, and the rest from a Windows on this PC, if you say so
#   ms-fonts.sh from FOLDER       the rest from a folder of yours (a Windows' Windows/Fonts)
#   ms-fonts.sh remove            all of it taken out again
#   ms-fonts.sh status            for Settings: "core free yours", how many files of each
# Calibri, Cambria, Candara, Consolas, Constantia, Corbel, Segoe UI, Tahoma, the Lucidas and
# Microsoft Sans Serif come with Windows and Office only: Microsoft doesn't let anyone else hand
# them out, so they aren't downloaded from anywhere.
set -u
home="${XDG_DATA_HOME:-$HOME/.local/share}/fonts/monolith-microsoft"
conf="${XDG_CONFIG_HOME:-$HOME/.config}/fontconfig/conf.d/60-monolith-microsoft.conf"
web="${MONOLITH_FONTS_WEB:-https://downloads.sourceforge.net/corefonts}"
google="https://raw.githubusercontent.com/google/fonts"

core="andale32 0524fe42951adc3a7eb870e32f0920313c71f170c859b5f770d82b4ee111e970
arial32 85297a4d146e9c87ac6f74822734bdee5f4b2a722d7eaa584b7f2cbf76f478f6
arialb32 a425f0ffb6a1a5ede5b979ed6177f4f4f4fdef6ae7c302a7b7720ef332fec0a8
comic32 9c6df3feefde26d4e41d4a4fe5db2a89f9123a772594d7f59afd062625cd204e
courie32 bb511d861655dde879ae552eb86b134d6fae67cb58502e6ff73ec5d9151f3384
georgi32 2c2c7dcda6606ea5cf08918fb7cd3f3359e9e84338dc690013f20cd42e930301
impact32 6061ef3b7401d9642f5dfdb5f2b376aa14663f6275e60a51207ad4facf2fccfb
times32 db56595ec6ef5d3de5c24994f001f03b2a13e37cee27bc25c58f6f43e8f807ab
trebuc32 5a690d9bb8510be1b8b4fe49f1f2319651fe51bbe54775ddddd8ef0bd07fdac9
verdan32 c1cb61255e363166794e47664e2f21af8e3a26cb6346eb8d2ae2fa85dd5aad96
webdin32 64595b5abc1080fba8610c5c34fab5863408e806aafe84653ca8575bed17d75a"
free="605c9f29dd5770762bd7ee8ea8ac4ae7664b2b7b/ofl/carlito/Carlito-Regular.ttf f6418f708baede9789daef5d458c0f53d2a888af9820e8062934e504fedc6595
605c9f29dd5770762bd7ee8ea8ac4ae7664b2b7b/ofl/carlito/Carlito-Bold.ttf bb5d20f79b82599ec72983597437373a80f2d2085fa91fc144fd74e876a594db
605c9f29dd5770762bd7ee8ea8ac4ae7664b2b7b/ofl/carlito/Carlito-Italic.ttf 0b019225e58d702bfedcbd35c21696769f8ee115cb6343f84c2f240312450d1c
605c9f29dd5770762bd7ee8ea8ac4ae7664b2b7b/ofl/carlito/Carlito-BoldItalic.ttf b32928186c119599e03ca6a1ffc680fdcb7fac95772f4b95d989cf6cd3861517
13c010f766052c13fa9cc8c656008cee55fb4775/ofl/caladea/Caladea-Regular.ttf f1e899278b7b4491aba5b6a8253c4b04c050cc59b21865be5c37559a775153cd
13c010f766052c13fa9cc8c656008cee55fb4775/ofl/caladea/Caladea-Bold.ttf ae3cb2dcbc925809dd29d2a44e9802211cab66be541bacbfc9c08c74b27c3742
13c010f766052c13fa9cc8c656008cee55fb4775/ofl/caladea/Caladea-Italic.ttf 4359a8e24f748b6447b1ff6d7a174febe70961d29f8bb8634b56dacd740a3deb
13c010f766052c13fa9cc8c656008cee55fb4775/ofl/caladea/Caladea-BoldItalic.ttf ccabaa7b7e2fdf253d2b1a5fa699dd8a3df8d835a9eb285ad82631a677eb76c0"
selawik="https://github.com/microsoft/Selawik/releases/download/1.01/Selawik_Release.zip"
selawik_sum=3f62c51e05e3b5a1e6241cf92a371f0be2ea1183aa87b30718bbd40832a8d423
# (as Windows names their files: Calibri, Cambria, Candara, Consolas, Constantia, Corbel, Segoe UI,
# Tahoma, Lucida Sans Unicode and Console, Microsoft Sans Serif)
theirs='calibri*.tt[fc] cambria*.tt[fc] candara*.tt[fc] consola*.tt[fc] constan*.tt[fc] corbel*.tt[fc] segoeui*.tt[fc] tahoma*.tt[fc] l_10646.ttf lucon.ttf lsans*.ttf micross.ttf'

say() { printf '%s\n' "$*"; }
count() { find "$home/$1" -type f \( -iname '*.ttf' -o -iname '*.ttc' \) 2>/dev/null | wc -l | tr -d ' '; }
fresh() { command -v fc-cache >/dev/null 2>&1 && fc-cache "$home" >/dev/null 2>&1; :; }
sum() { if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1; elif command -v sha256 >/dev/null 2>&1; then sha256 -q "$1"; else openssl dgst -sha256 "$1" | sed 's/.*= //'; fi; }
# a file fetched and checked: get URL SUM PATH
get() {
    if command -v curl >/dev/null 2>&1; then curl -fsSL --retry 2 --max-time 180 -o "$3" "$1"; else wget -q -O "$3" "$1"; fi || { rm -f "$3"; return 1; }
    [ "$(sum "$3")" = "$2" ] || { say "  $(basename "$3") isn't the file it should be: left out." >&2; rm -f "$3"; return 1; }
}
# an archive (a self-extracting .exe, a zip) unpacked: open_up FILE FOLDER
open_up() {
    mkdir -p "$2"
    case "$1" in *.exe) command -v cabextract >/dev/null 2>&1 && cabextract -q -L -d "$2" "$1" >/dev/null 2>&1 && return 0 ;; esac
    for z in 7z 7zz 7za; do command -v "$z" >/dev/null 2>&1 && "$z" x -y -o"$2" "$1" >/dev/null 2>&1 && return 0; done
    for t in bsdtar unzip; do
        command -v "$t" >/dev/null 2>&1 || continue
        case "$t" in bsdtar) bsdtar -xf "$1" -C "$2" 2>/dev/null && return 0 ;; unzip) case "$1" in *.zip) unzip -qo "$1" -d "$2" && return 0 ;; esac ;; esac
    done
    return 1
}
can_open() { for t in cabextract 7z 7zz 7za bsdtar; do command -v "$t" >/dev/null 2>&1 && return 0; done; return 1; }
# only fonts of this folder (in small letters) put beside the others: put_fonts FROM TO
put_fonts() { mkdir -p "$2"; find "$1" -type f -iname '*.ttf' | while IFS= read -r f; do cp "$f" "$2/$(basename "$f" | tr '[:upper:]' '[:lower:]')" && chmod 644 "$2/$(basename "$f" | tr '[:upper:]' '[:lower:]')"; done; }

# from a folder with Windows' fonts: take FOLDER
take() {
    [ -d "$1" ] || { say "There's no folder $1" >&2; return 1; }
    n=0; mkdir -p "$home/yours"
    set -f; for g in $theirs; do set +f
        found="$(find "$1" -maxdepth 1 -type f -iname "$g" 2>/dev/null)"
        while IFS= read -r f; do
            [ -n "$f" ] || continue
            to="$home/yours/$(basename "$f" | tr '[:upper:]' '[:lower:]')"
            cp "$f" "$to" 2>/dev/null && chmod 644 "$to" && n=$((n + 1))
        done <<EOF
$found
EOF
    set -f; done; set +f
    if [ "$n" -gt 0 ]; then say "  $n files copied."; fresh; return 0; fi
    rmdir "$home/yours" 2>/dev/null
    say "  None of them are in $1." >&2; return 1
}
# the Windows folders there are on the disks mounted now
windows() {
    for d in ${MONOLITH_FONTS_LOOK:-/mnt /mnt/* /media/* /media/*/* /run/media/*/*}; do
        for f in "$d"/[Ww][Ii][Nn][Dd][Oo][Ww][Ss]/[Ff]onts; do [ -d "$f" ] && say "$f"; done
    done | sort -u
}

case "${1:-}" in
    status) say "$(count core) $(count free) $(count yours)" ;;
    remove)
        [ -d "$home" ] || [ -f "$conf" ] || { say "They aren't installed."; exit 0; }
        rm -rf "$home"; rm -f "$conf"
        command -v fc-cache >/dev/null 2>&1 && fc-cache >/dev/null 2>&1
        say "Microsoft's fonts are gone from your account."
        ;;
    from) [ -n "${2:-}" ] || { say "monolith fonts from FOLDER   (a Windows' Windows/Fonts)" >&2; exit 1; }; take "$2" || exit 1 ;;
    install)
        can_open || { say "The fonts come in Windows archives. Install cabextract with your package manager first, then try again." >&2; exit 1; }
        tmp="$(mktemp -d)" || exit 1
        trap 'rm -rf "$tmp"' EXIT; trap 'exit 1' INT TERM
        say "Microsoft's core fonts: Andale Mono, Arial, Arial Black, Comic Sans, Courier New, Georgia,"
        say "Impact, Times New Roman, Trebuchet, Verdana and Webdings."; say ""
        # (its licence comes in one of the archives: read before anything is put in place)
        get "$web/webdin32.exe" "$(say "$core" | sed -n 's/^webdin32 //p')" "$tmp/webdin32.exe" && open_up "$tmp/webdin32.exe" "$tmp/w" || { say "They couldn't be downloaded. Is the internet there?" >&2; exit 1; }
        eula="$(find "$tmp/w" -iname 'licen*.txt' | head -1)"
        if [ "${2:-}" != --yes ]; then
            say "They are Microsoft's, free to use under its licence, which you have to agree to."
            while :; do
                printf 'Agree and install? [y]es, [n]o, [r]ead it: '
                read -r a || a=n
                case "$a" in [yY]*) break ;; [rR]*) iconv -f WINDOWS-1252 -t UTF-8 "$eula" 2>/dev/null | fold -s -w 90 | ${PAGER:-more} ;; [nN]*) say "Nothing was installed."; exit 1 ;; esac
            done
        fi
        mkdir -p "$home/core"; cp "$eula" "$home/core/LICENSE-Microsoft.txt" 2>/dev/null
        bad=0
        say "$core" > "$tmp/core"
        while read -r f s; do
            printf '  %s\n' "$f"
            if { [ -f "$tmp/$f.exe" ] || get "$web/$f.exe" "$s" "$tmp/$f.exe"; } && open_up "$tmp/$f.exe" "$tmp/x-$f"; then put_fonts "$tmp/x-$f" "$home/core"; else bad=$((bad + 1)); fi
        done < "$tmp/core"
        say ""; say "Free fonts as wide as Calibri, Cambria and Segoe UI (Carlito, Caladea, Selawik): documents"
        say "keep their lines and pages."
        mkdir -p "$home/free"
        say "$free" > "$tmp/free"
        while read -r f s; do get "$google/$f" "$s" "$tmp/$(basename "$f")" && cp "$tmp/$(basename "$f")" "$home/free/" || bad=$((bad + 1)); done < "$tmp/free"
        if get "$selawik" "$selawik_sum" "$tmp/s.zip" && open_up "$tmp/s.zip" "$tmp/s"; then put_fonts "$tmp/s" "$home/free"; else bad=$((bad + 1)); fi
        # (asked for by the real one's name, the free one answers while the real one isn't there)
        mkdir -p "$(dirname "$conf")"
        {
            say '<?xml version="1.0"?>'; say '<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">'
            say '<!-- Made by Monolith (Settings, Extras, Packs): taken out with the fonts -->'; say '<fontconfig>'
            for l in 'Calibri|Carlito' 'Cambria|Caladea' 'Segoe UI|Selawik'; do say "  <alias binding=\"same\"><family>${l%|*}</family><accept><family>${l#*|}</family></accept></alias>"; done
            say '</fontconfig>'
        } > "$conf"
        w="$(windows)"
        if [ "${2:-}" != --yes ] && [ -n "$w" ]; then
            say ""; say "Calibri, Cambria, Candara, Consolas, Constantia, Corbel, Segoe UI, Tahoma, Lucida and"
            say "Microsoft Sans Serif come only with Windows. There's one on this PC; its licence is yours to check."
            for f in $(say "$w" | sed 's/ /\\040/g'); do
                f="$(printf '%b' "$f")"
                printf 'Copy them from %s? [y/N] ' "$f"; read -r a || a=n
                case "$a" in [yY]*) take "$f" ;; esac
            done
        elif [ -z "$w" ]; then
            say ""; say "The others (Calibri, Consolas, Segoe UI, Tahoma…) come only with Windows. From one of yours:"
            say "  monolith fonts from /path/to/Windows/Fonts"
        fi
        fresh
        say ""
        [ "$bad" = 0 ] && say "Done. Apps opened from now on have them." || { say "$bad of the files couldn't be fetched: run it again for those." >&2; exit 1; }
        ;;
    *) say "monolith fonts install        Microsoft's fonts, for your account (asks about their licence)"
       say "monolith fonts from FOLDER    the ones that only come with Windows, from a folder of yours"
       say "monolith fonts remove         all of them taken out again"; exit 1 ;;
esac
