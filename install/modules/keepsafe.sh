#!/usr/bin/env bash
# Safe copies of your config folders, shared by the desktop modules (niri.sh, hyprland.sh, mango.sh,
# drift.sh, umbriel.sh, sway.sh): a copy counts only once it has been compared with the original, a
# folder is swapped by renaming, and a copy that's already there is never deleted to make room.

# a name nothing has yet: $1, else $1-<date>, else $1-<date>-2 …
ks_free() {
    local p="$1" base n=2
    if [ -e "$p" ] || [ -L "$p" ]; then
        base="$1-$(date +%Y%m%d_%H%M%S)"; p="$base"
        while [ -e "$p" ] || [ -L "$p" ]; do p="$base-$n"; n=$((n + 1)); done
    fi
    echo "$p"
}

# the same in contents? two files or two folders ($3…: names at the top of the folders not looked at)
ks_same() {
    python3 - "$@" <<'PY'
import filecmp, os, sys
a, b, skip = sys.argv[1], sys.argv[2], set(sys.argv[3:])
def same(a, b, top=False):
    if not top and (os.path.islink(a) or os.path.islink(b)):
        return os.path.islink(a) and os.path.islink(b) and os.readlink(a) == os.readlink(b)
    if os.path.isdir(a):
        if not os.path.isdir(b):
            return False
        x, y = (set(os.listdir(p)) - (skip if top else set()) for p in (a, b))
        return x == y and all(same(os.path.join(a, n), os.path.join(b, n)) for n in x)
    if os.path.isfile(a):
        return os.path.isfile(b) and filecmp.cmp(a, b, shallow=False)
    return os.path.lexists(a) and os.path.lexists(b)
try:
    sys.exit(0 if same(a, b, True) else 1)
except OSError:
    sys.exit(1)
PY
}

# the files of config folder $1 that fit (find's own words after it), links followed to the file they
# stand for, each once, a NUL after each: a folder kept elsewhere and linked here (stow, a dotfiles
# repo) had nothing found in it, and `sed -i` on a link puts a plain file in its place
ks_files() {
    local d="$1" f
    shift
    find -L "$d" "$@" -type f -print0 2>/dev/null | while IFS= read -r -d '' f; do printf '%s\0' "$(readlink -f "$f")"; done | sort -zu
}

# is this config folder a link, or are there links in it (Monolith's own folder aside)?
ks_linked() { [ -L "$1" ] || [ -n "$(find "$1" -path "$1/monolith" -prune -o -type l -print 2>/dev/null | head -n 1)" ]; }

# a file or folder copied to a name that's free, and compared. A copy that didn't work leaves nothing
ks_copy() {
    local src="$1" dst="$2" tmp="$2.copying-$$"
    [ -e "$src" ] && [ ! -e "$dst" ] || return 1
    mkdir -p "$(dirname "$dst")" && rm -rf "$tmp" || return 1
    if if [ -d "$src" ]; then mkdir "$tmp" && cp -a "$src/." "$tmp/"; else cp -pL "$src" "$tmp"; fi \
        && ks_same "$src" "$tmp" && mv "$tmp" "$dst"; then return 0; fi
    rm -rf "$tmp"
    return 1
}

# folder $2 as its copy $1 has it (the copy stays). It didn't work: $2 is as it was
ks_put_back() {
    local snap="$1" dir="$2" new old
    if [ -L "$dir" ]; then dir="$(cd "$dir" 2>/dev/null && pwd -P)"; [ -n "$dir" ] || return 1; fi
    new="$dir.putting-back-$$" old="$dir.replaced-$$"
    ks_copy "$snap" "$new" || return 1
    if [ -e "$dir" ] && ! mv "$dir" "$old"; then rm -rf "$new"; return 1; fi
    if ! mv "$new" "$dir"; then
        [ -e "$old" ] && mv "$old" "$dir"
        rm -rf "$new"
        return 1
    fi
    rm -rf "$old"
}

# the files elsewhere that links in config folder $1 stand for, copied into $2: a copy of the folder has
# only the links, and what's changed through them stayed changed when the folder was put back
ks_links_copy() {
    local dir="$1" to="$2" real f n=0
    real="$(cd "$dir" 2>/dev/null && pwd -P)" && mkdir -p "$to" && : > "$to/list" || return 1
    while IFS= read -r -d '' f; do
        case "$f" in "$real"/*) continue ;; esac
        n=$((n + 1))
        cp -p "$f" "$to/$n" && printf '%s\0' "$f" >> "$to/list" || return 1
    done < <(ks_files "$dir" -size -4096)
}
# and back into those files
ks_links_back() {
    local from="$1" f n=0 ok=0
    [ -f "$from/list" ] || return 0
    while IFS= read -r -d '' f; do
        n=$((n + 1))
        cmp -s "$from/$n" "$f" && continue
        cp -p "$from/$n" "$f.monolith-new" && mv -f "$f.monolith-new" "$f" || { rm -f "$f.monolith-new"; ok=1; }
    done < "$from/list"
    return $ok
}

# COMMAND ($2…) changes folder $1; when it doesn't work out (it says why), the folder goes back to how
# it was a moment ago
ks_try() {
    local dir="$1" snap rc
    shift
    if [ ! -d "$dir" ]; then
        "$@"; rc=$?
        [ "$rc" -eq 0 ] || rm -rf "$dir"
        return "$rc"
    fi
    snap="$(mktemp -d "$dir.a-moment-ago-XXXXXX")" && ks_copy "$dir" "$snap/config" && ks_links_copy "$dir" "$snap/linked" || {
        [ -n "$snap" ] && rm -rf "$snap"
        ks_warn "{} couldn't be backed up, so nothing was changed." "$(ks_short "$dir")"
        return 1
    }
    "$@"; rc=$?
    if [ "$rc" -ne 0 ] && ! { ks_put_back "$snap/config" "$dir" && ks_links_back "$snap/linked"; }; then
        ks_warn "{} couldn't be put back as it was. A copy of it is in {}." "$(ks_short "$dir")" "$(ks_short "$snap")"
        return "$rc"
    fi
    rm -rf "$snap"
    return "$rc"
}

# folder $1 backed up to $2 before Monolith changes it, KS_BACKUP saying where the copy is. A backup
# from an earlier time is kept: untouched since, it's this one; else it moves to a name with the
# date, and the folder as it is now is the backup (what undo puts back). When the folder still has
# Monolith's marks (a setup that broke off), the older backup is the clean one: it stays the
# backup, and the folder as it is now goes beside it. An empty folder is noted (.was-empty), so undo leaves none
ks_backup() {
    local dir="$1" b="$2" extra
    KS_BACKUP="$b"
    if [ ! -e "$b" ]; then
        ks_copy "$dir" "$b" || return 1
        [ -n "$(ls -A "$b")" ] || touch "$b/.was-empty"
        return
    fi
    ks_same "$dir" "$b" .was-empty monolith && return 0
    extra="$(ks_free "$b")"
    if [ -d "$dir/monolith" ] || grep -rqs -e 'monolith-off: ' -e 'monolith-key-off: ' "$dir"; then
        KS_BACKUP="$extra"
        ks_copy "$dir" "$extra"
        return
    fi
    ks_copy "$dir" "$b.new-$$" || return 1
    [ -n "$(ls -A "$b.new-$$")" ] || touch "$b.new-$$/.was-empty"
    mv "$b" "$extra" && mv "$b.new-$$" "$b" && return 0
    [ -e "$b" ] || mv "$extra" "$b"
    rm -rf "$b.new-$$"
    return 1
}

# undo: folder $1 moved to a free name like $3 (KS_KEPT says which) and its backup $2 in its place.
# It didn't work: everything is where it was
ks_undo() {
    local dir="$1" b="$2"
    KS_KEPT=""
    if [ -e "$dir" ] || [ -L "$dir" ]; then
        KS_KEPT="$(ks_free "$3")"
        mv "$dir" "$KS_KEPT" || { KS_KEPT=""; return 1; }
    fi
    if [ -f "$b/.was-empty" ]; then mkdir -p "$dir" && rm -rf "$b"; else mv "$b" "$dir"; fi && return 0
    [ -n "$KS_KEPT" ] && { rmdir "$dir" 2>/dev/null; [ -e "$dir" ] || mv "$KS_KEPT" "$dir"; KS_KEPT=""; }
    return 1
}

# files of yours in Monolith's folder ($2…), copied out before the folder goes: into a new folder
# named like $1 (KS_KEPT, empty when there was nothing to keep). 1: a copy didn't work, so nothing may be deleted
ks_keep() {
    local base="$1" d="" f
    shift; KS_KEPT=""
    for f in "$@"; do
        [ -s "$f" ] || continue
        [ -n "$d" ] || d="$(ks_free "$base")"
        ks_copy "$f" "$d/$(basename "$f")" || return 1
        KS_KEPT="$d"
    done
    return 0
}

# does this file have a line of yours (not empty, not a comment)? $2: how a comment starts
ks_has_lines() { [ -f "$1" ] && grep -v "^[[:space:]]*$2" "$1" | grep -q '[^[:space:]]'; }

# a home folder's path the short way
ks_short() { case "$1" in "$HOME"/*) printf '~%s' "${1#"$HOME"}" ;; *) printf '%s' "$1" ;; esac; }

# what went wrong, as a sentence with {} for each value: on the installer's finish page too
# (install_warn, ui.sh); `monolith hyprland on` and the like run without that file, printed there
ks_warn() {
    if declare -f install_warn T >/dev/null 2>&1; then install_warn "$(T "$@")"; return; fi
    local out="$1" a
    shift
    for a in "$@"; do out="${out%%"{}"*}$a${out#*"{}"}"; done
    printf '  %s[ WARN ]%s %s\n' "${C_YELLOW:-}" "${RESET:-}" "$out"
}
