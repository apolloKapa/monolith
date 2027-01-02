#!/usr/bin/env bash
# Wallpapers: pictures copied from a wallpaper repo (default apolloKapa/wallpapers, override with
# WALLPAPER_REPO; Serpantinum's pack if that can't be downloaded), and live wallpapers (videos)
# downloaded from the repo's `live` release into Wallpapers/Live, checked against live/files.tsv.

# installer.sh provides gitx (no password prompts, gh login); plain git when used on its own
declare -f gitx >/dev/null || gitx() { GIT_TERMINAL_PROMPT=0 git "$@"; }

# what couldn't be done, said now and on the finish page (install_warn, ui.sh), or only printed
# when this file is used on its own. $1 the text, the rest what goes in its {}
wallpaper_warn() {
    if declare -f install_warn T >/dev/null 2>&1; then install_warn "$(T "$@")"; return; fi
    local s="$1"; shift
    while [ $# -gt 0 ]; do s="${s/\{\}/"$1"}"; shift; done
    echo "  wallpapers: $s"
}

render_wallpaper_progress() {
    local current="$1"
    local total="$2"
    local label="${3:-Installing wallpapers}"
    local bar_width=30
    local percent=0
    if [ "$total" -gt 0 ]; then
        percent=$(( current * 100 / total ))
    fi
    local filled=0
    if [ "$total" -gt 0 ]; then
        filled=$(( current * bar_width / total ))
    fi
    local empty=$(( bar_width - filled ))
    local bar_fill=""
    local bar_empty=""
    if [ "$filled" -gt 0 ]; then
        bar_fill=$(printf "%*s" "$filled" "" | tr ' ' '=')
    fi
    if [ "$empty" -gt 0 ]; then
        bar_empty=$(printf "%*s" "$empty" "" | tr ' ' ' ')
    fi
    printf "\r\e[36m[ INFO ]\e[0m %s \e[32m[%s%s]\e[0m %3d%% (%d/%d)" "$label" "$bar_fill" "$bar_empty" "$percent" "$current" "$total"
}

# the wallpapers folder: the one set in Monolith, as its picker finds it (wallpick.rs dir(); new
# wallpapers went to Pictures/Wallpapers whatever was set, where the picker didn't show them). None
# set, or settings about to be made fresh (a reinstall): Wallpapers in the Pictures folder
get_wallpaper_dir() {
    local user_pics="" set_dir="" conf="$HOME/.config/monolith"
    if [ "${IS_REINSTALL:-false}" != true ] && command -v jq >/dev/null 2>&1; then
        set_dir=$(jq -r '.wallpaper.dir // empty | strings' "$conf/next.json" 2>/dev/null)
        [ -n "$set_dir" ] || set_dir=$(jq -r 'if length > 0 then (.wallpaperDir // empty | strings) else empty end' "$conf/settings.json" 2>/dev/null)
        if [[ "$set_dir" == /* ]]; then echo "${set_dir%/}"; return; fi
    fi
    if [ -f "$HOME/.config/user-dirs.dirs" ]; then
        user_pics=$(grep '^XDG_PICTURES_DIR' "$HOME/.config/user-dirs.dirs" 2>/dev/null | cut -d= -f2 | tr -d '"' | sed "s|\$HOME|$HOME|g")
    fi
    if [[ -z "$user_pics" || "$user_pics" == "$HOME" ]]; then
        if command -v xdg-user-dir &>/dev/null; then
            user_pics="$(xdg-user-dir PICTURES 2>/dev/null || true)"
        fi
    fi
    if [[ -z "$user_pics" || "$user_pics" == "$HOME" ]]; then
        user_pics="$HOME/Pictures"
    fi
    user_pics="${user_pics%/}"
    echo "$user_pics/Wallpapers"
}

# a random $1 of the lines it's given: shuf, else GNU's gshuf (OpenBSD), else awk (no GNU tools at
# all). On OpenBSD a missing shuf gave no wallpapers whatsoever, the random picks coming back empty
pick_random() {
    if command -v shuf >/dev/null 2>&1; then shuf -n "$1"
    elif command -v gshuf >/dev/null 2>&1; then gshuf -n "$1"
    else awk -v n="$1" 'BEGIN { srand() } { l[NR] = $0 } END { for (i = NR; i > 1; i--) { j = int(rand() * i) + 1; t = l[i]; l[i] = l[j]; l[j] = t } for (i = 1; i <= NR && i <= n; i++) print l[i] }'
    fi
}

# a path made safe for a URL (each byte that isn't plain, as %XX)
wallpaper_urlenc() {
    local LC_ALL=C s="$1" out="" c i
    for ((i = 0; i < ${#s}; i++)); do
        c="${s:i:1}"
        case "$c" in
            [A-Za-z0-9/._~-]) out+="$c" ;;
            *) printf -v c '%%%02X' "'$c"; out+="$c" ;;
        esac
    done
    printf '%s' "$out"
}

# one download: $1 into $2, checked against its size $3 and sha256 $4 ("-": not checked). A file
# that's at $2 by then is never replaced
wallpaper_fetch_one() {
    local url="$1" dest="$2" size="$3" sum="$4"
    if ! curl -fsSL --connect-timeout 15 --retry 3 --retry-delay 2 -o "$dest.part" "$url"; then
        rm -f "$dest.part"; return 1
    fi
    wallpaper_same "$dest.part" "$size" "$sum" || { rm -f "$dest.part"; return 1; }
    wallpaper_put "$dest.part" "$dest"
}
# is $1 the file of size $2 and sha256 $3 ("-": not checked)?
wallpaper_same() {
    [ -s "$1" ] || return 1
    [ "$2" = - ] || [ "$(wc -c < "$1" 2>/dev/null | tr -d ' ')" = "$2" ] || return 1
    [ "$3" = - ] || [ "$(sha256sum "$1" 2>/dev/null | cut -d' ' -f1)" = "$3" ]
}
# $1 (a finished .part) becomes $2, unless something is there (mv -n leaves $1 where it was then)
wallpaper_put() {
    mv -n "$1" "$2" 2>/dev/null
    [ -e "$1" ] || return 0
    rm -f "$1"; return 1
}

# Downloads rows "url<TAB>dest<TAB>size<TAB>sha256" ("-": not checked), $WALLPAPER_JOBS (6) at
# once, with the progress bar ($1 its label). A dest already there is kept (whoever calls this
# looked at what it is). WP_FAILED: the rows that didn't come, all of them when it couldn't even
# begin. (One at a time, a big pack took ages: each download alone is held back far below what the
# line can do)
wallpaper_fetch_all() {
    local label="$1"; shift
    local jobs="${WALLPAPER_JOBS:-6}" total=$# done_n=0 i=0 row url dest size sum st pid
    local pids=() keep=()
    WP_FAILED=()
    [ "$total" -gt 0 ] || return 0
    [[ "$jobs" =~ ^[1-9][0-9]*$ ]] || jobs=6
    st=$(mktemp -d "${TMPDIR:-/tmp}/monolith-wallpapers.XXXXXX") || { WP_FAILED=("$@"); return 1; }
    render_wallpaper_progress 0 "$total" "$label"
    # (the downloads finished since last looked: counted, the bar moved on)
    _wallpaper_reap() {
        keep=()
        for pid in "${pids[@]}"; do
            if kill -0 "$pid" 2>/dev/null; then keep+=("$pid")
            else wait "$pid" 2>/dev/null; done_n=$((done_n + 1)); render_wallpaper_progress "$done_n" "$total" "$label"; fi
        done
        pids=("${keep[@]}")
    }
    for row in "$@"; do
        i=$((i + 1))
        IFS=$'\t' read -r url dest size sum <<< "$row"
        if [ -e "$dest" ]; then
            : > "$st/$i"
            done_n=$((done_n + 1)); render_wallpaper_progress "$done_n" "$total" "$label"
            continue
        fi
        while [ "${#pids[@]}" -ge "$jobs" ]; do
            _wallpaper_reap
            [ "${#pids[@]}" -ge "$jobs" ] && sleep 0.1
        done
        # (each one that came leaves its number; the others are the ones that didn't)
        { wallpaper_fetch_one "$url" "$dest" "$size" "$sum" && : > "$st/$i"; } &
        pids+=("$!")
    done
    while [ "${#pids[@]}" -gt 0 ]; do
        _wallpaper_reap
        [ "${#pids[@]}" -gt 0 ] && sleep 0.1
    done
    unset -f _wallpaper_reap
    echo ""
    i=0
    for row in "$@"; do i=$((i + 1)); [ -e "$st/$i" ] || WP_FAILED+=("$row"); done
    rm -rf "$st"
    return 0
}

# What didn't come, kept for the next time: a file ".monolith-retry" in the wallpapers folder (the
# pictures, "repo<TAB>path in it") and in its Live folder (the videos, "address<TAB>name<TAB>size
# <TAB>sha256", or "list<TAB>repo<TAB>all or how many" when the pack's list of them didn't come).
# This one prints what's in the file $1 (until 8.0.13 the videos' address was a first line "base<TAB>address")
wallpaper_queue() {
    [ -s "$1" ] || return 0
    awk -F'\t' -v OFS='\t' '$1 == "base" { b = $2; next } $1 == "list" { print; next } b != "" { print b, $0; next } NF > 1' "$1"
}
# $1 the file, then the rows tried now, "--", and the ones of them that failed: those are in it
# afterwards, the ones that came aren't, any other row stays
wallpaper_queue_update() {
    local f="$1" tried=(); shift
    while [ $# -gt 0 ] && [ "$1" != -- ]; do tried+=("$1"); shift; done
    shift
    [ -s "$f" ] || [ $# -gt 0 ] || return 0
    if { wallpaper_queue "$f" | awk -F'\t' 'NR == FNR { t[$1 FS $2] = 1; next } !(($1 FS $2) in t)' <(printf '%s\n' "${tried[@]}") - \
            && { [ $# -eq 0 ] || printf '%s\n' "$@"; }; } > "$f.new" 2>/dev/null; then
        if [ -s "$f.new" ]; then mv -f "$f.new" "$f"; else rm -f "$f.new" "$f"; fi
    else rm -f "$f.new"; return 1; fi
}

# The pack's list of files, without the pictures (a few hundred KB): the first of the repos $2…
# that can be downloaded, into $1. WP_REPO that repo (fails when none could be), WP_ALL its
# pictures (their paths), WP_NAME[path] each one's name in the wallpapers folder
wallpaper_pack() {
    local clone_dir="$1" r; shift
    WP_REPO=""; WP_ALL=()
    unset WP_NAME; declare -gA WP_NAME=()
    rm -rf "$clone_dir"
    # (a git without partial clones gets the whole pack)
    for r in "$@"; do
        if gitx clone -q --depth 1 --filter=blob:none --no-checkout -- "$r" "$clone_dir" 2>/dev/null \
            || { rm -rf "$clone_dir"; gitx clone -q --depth 1 -- "$r" "$clone_dir" 2>/dev/null; }; then
            WP_REPO="$r"; break
        fi
        rm -rf "$clone_dir"
    done
    [ -n "$WP_REPO" ] || return 1

    # (only those under images/ when it has that folder. No sizes asked for: in a list-only copy
    # git would download every picture to tell them)
    local rec meta path mode type sha images=()
    while IFS= read -r -d '' rec; do
        meta="${rec%%$'\t'*}"; path="${rec#*$'\t'}"
        read -r mode type sha <<< "$meta"
        [ "$type" = blob ] || continue
        case "${path,,}" in *$'\t'* | *$'\n'*) continue ;; *.jpg|*.jpeg|*.png|*.gif|*.webp) ;; *) continue ;; esac
        WP_ALL+=("$path")
        [[ "$path" == images/* ]] && images+=("$path")
    done < <(git -C "$clone_dir" ls-tree -r -z HEAD 2>/dev/null)
    [ "${#images[@]}" -gt 0 ] && WP_ALL=("${images[@]}")

    # its name: the file's own. Two of one name in different folders have the folders in it
    # (day/sky.jpg: day-sky.jpg); both were saved as sky.jpg, one over the other
    local -A count=() used=()
    local name n
    for path in "${WP_ALL[@]}"; do name="${path##*/}"; count["${name,,}"]=$(( ${count["${name,,}"]:-0} + 1 )); done
    for path in "${WP_ALL[@]}"; do
        name="${path##*/}"
        if [ "${count["${name,,}"]}" -gt 1 ]; then
            name="${path#images/}"; name="${name//\//-}"
            # (that name taken as well: a number)
            n=2; r="$name"
            while [ -n "${used["${name,,}"]:-}" ] || [ "${count["${name,,}"]:-0}" -eq 1 ]; do name="${r%.*}-$n.${r##*.}"; n=$((n + 1)); done
        fi
        used["${name,,}"]=1
        WP_NAME["$path"]="$name"
    done
}

# The pack's pictures $3… (paths in the pack wallpaper_pack opened at $1) into $2: the ones that
# aren't there yet, none of what's there replaced. WP_ADDED, WP_THERE: how many came, how many were
# there. The ones that didn't come are noted for the next time
wallpaper_pictures() {
    local clone_dir="$1" dir="$2" path dest commit gh="" rows=() left=() tried=() bad=() want=() row count=0
    local -A of=()
    shift 2
    WP_THERE=0; WP_ADDED=0
    for path in "$@"; do
        dest="$dir/${WP_NAME["$path"]}"
        tried+=("$WP_REPO"$'\t'"$path")
        if [ -e "$dest" ] || [ -L "$dest" ]; then WP_THERE=$((WP_THERE + 1)); else want+=("$path"); of["$dest"]="$path"; fi
    done
    # straight from GitHub's file host, at this very commit, several at once; what that couldn't
    # give (or another host's pack) through git, in one go
    commit=$(git -C "$clone_dir" rev-parse HEAD 2>/dev/null)
    case "$WP_REPO" in https://github.com/*) gh="${WP_REPO#https://github.com/}"; gh="${gh%.git}"; gh="${gh%/}" ;; esac
    if [ -n "$gh" ] && [ -n "$commit" ] && command -v curl >/dev/null 2>&1; then
        for path in "${want[@]}"; do
            rows+=("https://raw.githubusercontent.com/$gh/$commit/$(wallpaper_urlenc "$path")"$'\t'"$dir/${WP_NAME["$path"]}"$'\t-\t-')
        done
        wallpaper_fetch_all "Installing wallpapers" "${rows[@]}"
        for row in "${WP_FAILED[@]}"; do IFS=$'\t' read -r _ dest _ <<< "$row"; left+=("${of["$dest"]}"); done
    else left=("${want[@]}"); fi
    if [ "${#left[@]}" -gt 0 ]; then
        git -C "$clone_dir" checkout -q HEAD -- "${left[@]}" 2>/dev/null || true
        for path in "${left[@]}"; do
            dest="$dir/${WP_NAME["$path"]}"
            if ! { [ -s "$clone_dir/$path" ] && cp "$clone_dir/$path" "$dest.part" 2>/dev/null && wallpaper_put "$dest.part" "$dest"; }; then
                rm -f "$dest.part"; bad+=("$WP_REPO"$'\t'"$path")
            fi
            count=$((count + 1))
            render_wallpaper_progress "$count" "${#left[@]}" "Installing wallpapers"
        done
        echo ""
    fi
    WP_ADDED=$(( ${#want[@]} - ${#bad[@]} ))
    wallpaper_queue_update "$dir/.monolith-retry" "${tried[@]}" -- "${bad[@]}"
    [ "${#bad[@]}" -eq 0 ] || wallpaper_warn "Some wallpapers couldn't be downloaded ({}). The next update (monolith install --update) tries them again." "${#bad[@]}"
}

# $1: "full" (every picture and live wallpaper), or how many random pictures, $2 how many random
# live ones ("true"/"false": the full pack / the old 3 + 1, from before the counts)
install_wallpapers() {
    local full_pack=false pics="${1:-full}" lives="${2:-1}"
    case "$pics" in full|true) full_pack=true ;; false) pics=3; lives=1 ;; esac
    [[ "$pics" =~ ^[0-9]+$ ]] || pics=10
    [[ "$lives" =~ ^[0-9]+$ ]] || lives=2
    local wallpaper_dir
    wallpaper_dir=$(get_wallpaper_dir)
    # Monolith's own pack; Serpantinum's public one if it can't be downloaded
    local wallpaper_repo="${WALLPAPER_REPO:-https://github.com/apolloKapa/wallpapers.git}"
    local fallback_repo="https://github.com/ilyamiro/shell-wallpapers.git"
    local clone_dir="${XDG_CACHE_HOME:-"$HOME/.cache"}/monolith-wallpapers"

    if ! mkdir -p "$wallpaper_dir" 2>/dev/null || [ ! -w "$wallpaper_dir" ]; then
        wallpaper_warn "The wallpapers folder {} can't be written, so no wallpapers were downloaded." "$wallpaper_dir"
        return 0
    fi

    # The pack's list of files first, then only the pictures kept, several at once. It used to
    # download the whole pack (over 200 MB, one stream) to keep ten of them
    echo -e "\n\e[36m[ INFO ]\e[0m Looking at the wallpaper pack..."
    local tries=("$wallpaper_repo")
    [ -z "${WALLPAPER_REPO:-}" ] && tries+=("$fallback_repo")
    if ! wallpaper_pack "$clone_dir" "${tries[@]}"; then
        echo -e "  ${C_YELLOW}wallpapers:${RESET} couldn't download $wallpaper_repo; put your own in $wallpaper_dir"
        return 0
    fi

    # (the pictures picked at random before that didn't come: those are what's missing now)
    local chosen=() missing=() r path
    while IFS=$'\t' read -r r path; do
        [ "$r" = "$WP_REPO" ] && [ -n "$path" ] && [ -n "${WP_NAME["$path"]:-}" ] && missing+=("$path")
    done < <(wallpaper_queue "$wallpaper_dir/.monolith-retry")
    if [ "$full_pack" = true ]; then
        chosen=("${WP_ALL[@]}")
    elif [ "${#missing[@]}" -gt 0 ]; then
        chosen=("${missing[@]}")
    elif [ -n "$(ls -A "$wallpaper_dir" 2>/dev/null | grep -iE '\.(jpg|jpeg|png|gif|webp)$')" ]; then
        # (it used to skip this silently: the installer seemed to do nothing)
        echo -e "  ${C_YELLOW}wallpapers:${RESET} $wallpaper_dir already has pictures, so no random ones were added. Pick \"All wallpapers\" in the installer's menu to get all of them."
    elif [ "${#WP_ALL[@]}" -gt 0 ]; then
        mapfile -t chosen < <(printf '%s\n' "${WP_ALL[@]}" | pick_random "$pics")
    fi
    if [ "${#chosen[@]}" -gt 0 ]; then
        wallpaper_pictures "$clone_dir" "$wallpaper_dir" "${chosen[@]}"
        echo -e "  wallpapers: $WP_ADDED new, $WP_THERE already there (in $wallpaper_dir)"
    fi

    # the full pack gets every live wallpaper, a random pick that many of them
    [ "$full_pack" = true ] && lives=all
    [ "$lives" = 0 ] || install_live_wallpapers "$clone_dir" "$wallpaper_dir/Live" "$lives"
}

# Your system's own: a wallpaper in each of five looks with its logo, made here by the shell (4K,
# a second or two; nothing to download), into the wallpapers folder. One that's there stays as it is
# (a shell from before 8.3.0 doesn't know the word and would start: looked for in it first)
logo_wallpapers() {
    local dir bar="$HOME/.local/bin/monolith-bar" made
    [ -x "$bar" ] && LC_ALL=C grep -qa 'logo-walls' "$bar" 2>/dev/null || return 0
    dir=$(get_wallpaper_dir)
    if made=$(nice -n 10 "$bar" logo-walls "$dir" 2>&1); then
        echo -e "  wallpapers: $(printf '%s\n' "$made" | wc -l | tr -d ' ') with your system's logo"
    else
        echo -e "  ${C_YELLOW:-}wallpapers:${RESET:-} the ones with your system's logo couldn't be made: $made"
    fi
    return 0
}

# Those made for your system that the pack has (Debian's on Debian...), all of them: distro_walls.sh.
# What doesn't come is noted, and the next update tries again
distro_wallpapers() {
    local dir got why script="${BASH_SOURCE[0]%/*}/../../monolith/shell/scripts/distro_walls.sh"
    [ -f "$script" ] || return 0
    dir=$(get_wallpaper_dir)
    why=$(mktemp "${TMPDIR:-/tmp}/monolith-walls.XXXXXX") || return 0
    got=$(sh "$script" "$dir" 2> "$why") \
        || wallpaper_warn "Some wallpapers couldn't be downloaded ({}). The next update (monolith install --update) tries them again." "$(sed -n 's/^distro_walls.sh: //p' "$why" | tail -n 1)"
    rm -f "$why"
    [ -z "$got" ] || echo -e "  wallpapers: $(printf '%s\n' "$got" | wc -l | tr -d ' ') made for your system"
    return 0
}

# Live wallpapers: the videos listed in <clone>/live/files.tsv (name, size, sha256), downloaded
# from the repo's `live` release (they're too big for the repository itself). What's already there
# is kept (fetch_live_wallpapers). $3: "all", or how many random ones (only when the Live folder
# has no videos yet). <clone>: the pack wallpaper_pack opened (WP_REPO)
install_live_wallpapers() {
    local clone_dir="$1" live_dir="$2" want="${3:-all}"
    local list="$clone_dir/live/files.tsv"
    # (a pack without that list has no live wallpapers)
    git -C "$clone_dir" rev-parse -q --verify HEAD >/dev/null 2>&1 && [ -z "$(git -C "$clone_dir" ls-tree HEAD -- live/files.tsv 2>/dev/null)" ] && return 0
    mkdir -p "$live_dir" 2>/dev/null
    # (its list is there but didn't come: noted, or nothing would ever ask for the videos again)
    if ! git -C "$clone_dir" checkout -q HEAD -- live/files.tsv 2>/dev/null || [ ! -s "$list" ]; then
        wallpaper_queue_update "$live_dir/.monolith-retry" "list"$'\t'"$WP_REPO" -- "list"$'\t'"$WP_REPO"$'\t'"$want"
        wallpaper_warn "The list of live wallpapers couldn't be downloaded. The next update (monolith install --update) tries again."
        return 0
    fi
    wallpaper_queue_update "$live_dir/.monolith-retry" "list"$'\t'"$WP_REPO" --
    command -v curl >/dev/null 2>&1 || { echo -e "  ${C_YELLOW}live wallpapers:${RESET} curl is missing, skipped"; return 0; }
    # https://github.com/OWNER/REPO(.git) -> its live release
    local repo_url="${WP_REPO%.git}"
    local base="${WALLPAPER_LIVE_URL:-$repo_url/releases/download/live}"

    local rows=() name size sum
    while IFS=$'\t' read -r name size sum; do
        # names come from the list: no paths, nothing odd
        [[ -n "$name" && "$name" != */* && "$name" != .* && "$size" =~ ^[0-9]+$ && "$sum" =~ ^[0-9a-f]{64}$ ]] || continue
        rows+=("$name"$'\t'"$size"$'\t'"$sum")
    done < "$list"
    [ "${#rows[@]}" -gt 0 ] || return 0
    if [ "$want" != all ]; then
        # a random pick only for a Live folder without videos (an update doesn't add more)
        # (but the ones picked before that didn't come do)
        find "$live_dir" -maxdepth 1 -type f \( -iname '*.mp4' -o -iname '*.webm' -o -iname '*.mkv' -o -iname '*.mov' \) | grep -q . \
            && { retry_live_wallpapers "$live_dir"; return 0; }
        mapfile -t rows < <(printf '%s\n' "${rows[@]}" | pick_random "$want")
    fi

    fetch_live_wallpapers "$base" "$live_dir" "${rows[@]}"
}

# where the pack's video $1 (size $3, sha256 $4) goes in $2: WP_DEST, free or that very video. Under
# its own name, or as NAME-monolith.mp4 when another file has it: a video of yours, or a damaged one
# (nothing tells the two apart, so neither is replaced). Fails when both names are taken
live_dest() {
    local n
    for n in "$1" "${1%.*}-monolith.${1##*.}"; do
        WP_DEST="$2/$n"
        [ -e "$WP_DEST" ] || [ -L "$WP_DEST" ] || return 0
        wallpaper_same "$WP_DEST" "$3" "$4" && return 0
    done
    return 1
}

# Downloads live wallpapers (rows "name<TAB>size<TAB>sha256") from $1 into $2. The ones that fail
# are noted in $2/.monolith-retry, and the installer's Update downloads them then
# (retry_live_wallpapers). It used to say "try again with Update", but Update skips the
# wallpapers, so they never came.
fetch_live_wallpapers() {
    local base="$1" live_dir="$2"; shift 2
    local rows=() tried=() bad=() beside=false row name size sum dest
    local -A of=()
    for row in "$@"; do
        IFS=$'\t' read -r name size sum <<< "$row"
        tried+=("$base"$'\t'"$row")
        live_dest "$name" "$live_dir" "$size" "$sum" || continue
        of["$WP_DEST"]="$base"$'\t'"$row"
        [ -e "$WP_DEST" ] || [ "$WP_DEST" = "$live_dir/$name" ] || beside=true
        rows+=("$base/$(wallpaper_urlenc "$name")"$'\t'"$WP_DEST"$'\t'"$size"$'\t'"$sum")
    done
    # (several at once, as the pictures: one at a time, 800 MB of videos took ages)
    wallpaper_fetch_all "Installing live wallpapers" "${rows[@]}"
    for row in "${WP_FAILED[@]}"; do IFS=$'\t' read -r _ dest _ <<< "$row"; bad+=("${of["$dest"]}"); done
    wallpaper_queue_update "$live_dir/.monolith-retry" "${tried[@]}" -- "${bad[@]}"
    [ "$beside" = false ] || wallpaper_warn "A file in {} has the name of one of Monolith's live wallpapers. It's kept; Monolith's is beside it, with -monolith in its name." "$live_dir"
    [ "${#bad[@]}" -eq 0 ] || wallpaper_warn "Some wallpapers couldn't be downloaded ({}). The next update (monolith install --update) tries them again." "${#bad[@]}"
}

# The live wallpapers an earlier install couldn't download, downloaded now (into $1)
retry_live_wallpapers() {
    local live_dir="${1:-$(get_wallpaper_dir)/Live}" retry queue=() bases=() rows=() row base name size sum
    retry="$live_dir/.monolith-retry"
    [ -s "$retry" ] || return 0
    command -v curl >/dev/null 2>&1 || return 0
    mapfile -t queue < <(wallpaper_queue "$retry")
    # (the pack's list didn't come: asked for again, and what was wanted of it)
    for row in "${queue[@]}"; do
        IFS=$'\t' read -r base name size <<< "$row"
        [ "$base" = list ] && [[ "$size" =~ ^(all|[0-9]+)$ ]] || continue
        wallpaper_pack "${XDG_CACHE_HOME:-"$HOME/.cache"}/monolith-wallpapers" "$name" \
            && install_live_wallpapers "${XDG_CACHE_HOME:-"$HOME/.cache"}/monolith-wallpapers" "$live_dir" "$size"
    done
    mapfile -t bases < <(printf '%s\n' "${queue[@]}" | cut -f1 | grep -E '^https://[^[:space:]]+$' | sort -u)
    for base in "${bases[@]}"; do
        rows=()
        while IFS=$'\t' read -r _ name size sum; do
            [[ -n "$name" && "$name" != */* && "$name" != .* && "$size" =~ ^[0-9]+$ && "$sum" =~ ^[0-9a-f]{64}$ ]] || continue
            rows+=("$name"$'\t'"$size"$'\t'"$sum")
        done < <(printf '%s\n' "${queue[@]}" | awk -F'\t' -v b="$base" '$1 == b')
        [ "${#rows[@]}" -gt 0 ] || continue
        echo -e "\n\e[36m[ INFO ]\e[0m Downloading the live wallpapers that didn't come last time"
        fetch_live_wallpapers "$base" "$live_dir" "${rows[@]}"
    done
}

# Update: the wallpapers an earlier install couldn't download, pictures and live ones
retry_wallpapers() {
    local dir repo path repos=() paths=()
    dir="$(get_wallpaper_dir)"
    if [ -s "$dir/.monolith-retry" ]; then
        mapfile -t repos < <(wallpaper_queue "$dir/.monolith-retry" | cut -f1 | grep -E '^(https://|/)[^[:space:]]+$' | sort -u)
        for repo in "${repos[@]}"; do
            echo -e "\n\e[36m[ INFO ]\e[0m Downloading the wallpapers that didn't come last time"
            wallpaper_pack "${XDG_CACHE_HOME:-"$HOME/.cache"}/monolith-wallpapers" "$repo" || continue
            # (one the pack no longer has: forgotten)
            paths=()
            while IFS= read -r path; do
                if [ -n "$path" ] && [ -n "${WP_NAME["$path"]:-}" ]; then paths+=("$path")
                else wallpaper_queue_update "$dir/.monolith-retry" "$repo"$'\t'"$path" --; fi
            done < <(wallpaper_queue "$dir/.monolith-retry" | awk -F'\t' -v r="$repo" '$1 == r { print $2 }')
            [ "${#paths[@]}" -gt 0 ] && wallpaper_pictures "${XDG_CACHE_HOME:-"$HOME/.cache"}/monolith-wallpapers" "$dir" "${paths[@]}"
        done
    fi
    [ ! -e "$dir/.monolith-distro" ] || distro_wallpapers
    retry_live_wallpapers "$dir/Live"
}
