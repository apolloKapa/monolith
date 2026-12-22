#!/usr/bin/env bash
# Small, careful edits to files that are yours too (.bashrc, .profile, mimeapps.list …), and the
# record of the files Monolith made: shared by the installer (deploy.sh) and `monolith remove`.
# Every edit is written next to the file and renamed over it, so one that fails changes nothing.

# the file itself, when this is a link to one kept elsewhere (a dotfiles folder)
real_file() { readlink -f "$1" 2>/dev/null || printf '%s\n' "$1"; }

# file_through FILE COMMAND…: FILE run through a filter (it reads it, and prints the new one).
# Its permissions stay, a link stays a link; 1: it failed, and the file is as it was
file_through() {
    local at tmp
    at="$(real_file "$1")"; shift
    tmp="$at.monolith-new.$$"
    if cp -p "$at" "$tmp" 2>/dev/null && "$@" < "$at" > "$tmp" && mv -f "$tmp" "$at"; then return 0; fi
    rm -f "$tmp"
    return 1
}

# file_write FILE: what comes in becomes FILE, the same way
file_write() {
    local at tmp
    at="$(real_file "$1")"
    tmp="$at.monolith-new.$$"
    { [ ! -e "$at" ] || cp -p "$at" "$tmp" 2>/dev/null; } && cat > "$tmp" && mv -f "$tmp" "$at" && return 0
    rm -f "$tmp"
    return 1
}

# is there a block between these two marker lines (told by how they begin)? 0: whole ones only,
# each opened and closed in order; 1: none; 2: a marker is missing or out of order
marked_block() {
    [ -f "$1" ] || return 1
    MB_START="$2" MB_END="$3" awk '
        BEGIN { s = ENVIRON["MB_START"]; e = ENVIRON["MB_END"] }
        index($0, s) == 1 { if (inside) bad = 1; inside = 1; n++ }
        index($0, e) == 1 { if (!inside) bad = 1; inside = 0 }
        END { exit (bad || inside) ? 2 : (n ? 0 : 1) }' "$1"
}

# marked_block_drop FILE START END: those blocks (and the empty line put before each) taken out.
# 0: gone; 1: there was none; 2: not whole, so nothing is touched (what is yours can't be told from
# what is Monolith's: taking it "to the end" took the rest of the file); 3: it couldn't be written
marked_block_drop() {
    local r=0
    marked_block "$@" || r=$?
    [ "$r" = 0 ] || return "$r"
    MB_START="$2" MB_END="$3" file_through "$1" awk '
        BEGIN { s = ENVIRON["MB_START"]; e = ENVIRON["MB_END"] }
        index($0, s) == 1 { inside = 1; blank = 0; next }
        inside { if (index($0, e) == 1) inside = 0; next }
        { if (blank) print held; blank = 0 }
        /^$/ { blank = 1; held = $0; next }
        { print }
        END { if (blank) print held }' || return 3
}

# --- the files Monolith made ----------------------------------------------------------------------
# (kept with their checksum: `monolith remove` takes away the ones still as it made them, never one
# that was there before, or one you changed since)
MADE_FILES="${XDG_STATE_HOME:-$HOME/.local/state}/monolith/made-files"

made_note() {
    local sum list
    sum="$(cksum < "$1" 2>/dev/null)" && [ -n "$sum" ] && mkdir -p "${MADE_FILES%/*}" || return 1
    list="$(MADE_F="$1" awk -F '\t' '$2 != ENVIRON["MADE_F"]' "$MADE_FILES" 2>/dev/null)"
    printf '%s%s\t%s\n' "${list:+$list
}" "$sum" "$1" | file_write "$MADE_FILES"
}

# 0: Monolith made it, and it's as it was made; 1: changed since; 2: not one Monolith noted
made_same() {
    local sum
    sum="$(MADE_F="$1" awk -F '\t' '$2 == ENVIRON["MADE_F"] { print $1; exit }' "$MADE_FILES" 2>/dev/null)"
    [ -n "$sum" ] || return 2
    [ "$(cksum < "$1" 2>/dev/null)" = "$sum" ]
}

# --- mimeapps.list ----------------------------------------------------------------------------------
# mime_drop ID FILE [KEY WAS]: one app (its whole name) out of every list, the others in their
# order. When it was the one in use for KEY, WAS (what was used before it) takes its place
mime_drop() {
    [ -f "$2" ] && grep -qF -e "$1" "$2" || return 0
    MD_ID="$1" MD_KEY="${3:-}" MD_WAS="${4:-}" file_through "$2" awk '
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
        }'
}
