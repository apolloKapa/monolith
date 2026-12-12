#!/usr/bin/env bash
# Wallpapers: pictures copied from a wallpaper repo (default apolloKapa/wallpapers, override with
# WALLPAPER_REPO; Serpantinum's pack if that can't be downloaded), and live wallpapers (videos)
# downloaded from the repo's `live` release into Wallpapers/Live, checked against live/files.tsv.

# installer.sh provides gitx (no password prompts, gh login); plain git when used on its own
declare -f gitx >/dev/null || gitx() { GIT_TERMINAL_PROMPT=0 git "$@"; }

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

get_wallpaper_dir() {
    local user_pics=""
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

# one download: $1 into $2, checked against its size $3 and sha256 $4 ("-": not checked)
wallpaper_fetch_one() {
    local url="$1" dest="$2" size="$3" sum="$4"
    if ! curl -fsSL --connect-timeout 15 --retry 3 --retry-delay 2 -o "$dest.part" "$url"; then
        rm -f "$dest.part"; return 1
    fi
    if [ "$size" != - ] && [ "$(wc -c < "$dest.part" 2>/dev/null | tr -d ' ')" != "$size" ]; then
        rm -f "$dest.part"; return 1
    fi
    if [ "$sum" != - ] && [ "$(sha256sum "$dest.part" | cut -d' ' -f1)" != "$sum" ]; then
        rm -f "$dest.part"; return 1
    fi
    mv -f "$dest.part" "$dest"
}

# Downloads rows "url<TAB>dest<TAB>size<TAB>sha256" ("-": not checked), $WALLPAPER_JOBS (6) at
# once, with the progress bar ($1 its label). A dest already there at its size is kept. The rows
# that couldn't be downloaded are written to the file $2. (One at a time, a big pack took ages:
# each download alone is held back far below what the line can do)
wallpaper_fetch_all() {
    local label="$1" failed="$2"; shift 2
    local jobs="${WALLPAPER_JOBS:-6}" total=$# done_n=0 i=0 row url dest size sum st pid
    local pids=() keep=()
    [[ "$jobs" =~ ^[1-9][0-9]*$ ]] || jobs=6
    st=$(mktemp -d "${TMPDIR:-/tmp}/monolith-wallpapers.XXXXXX") || return 1
    : > "$failed"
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
        if [ -f "$dest" ] && { [ "$size" = - ] || [ "$(wc -c < "$dest" 2>/dev/null | tr -d ' ')" = "$size" ]; }; then
            done_n=$((done_n + 1)); render_wallpaper_progress "$done_n" "$total" "$label"
            continue
        fi
        while [ "${#pids[@]}" -ge "$jobs" ]; do
            _wallpaper_reap
            [ "${#pids[@]}" -ge "$jobs" ] && sleep 0.1
        done
        { wallpaper_fetch_one "$url" "$dest" "$size" "$sum" || printf '%s\n' "$row" > "$st/$i"; } &
        pids+=("$!")
    done
    while [ "${#pids[@]}" -gt 0 ]; do
        _wallpaper_reap
        [ "${#pids[@]}" -gt 0 ] && sleep 0.1
    done
    unset -f _wallpaper_reap
    cat "$st"/* >> "$failed" 2>/dev/null
    rm -rf "$st"
    return 0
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

    mkdir -p "$wallpaper_dir"

    # The pack's list of files first, without the pictures (a few hundred KB), then only the
    # pictures kept, several at once. It used to download the whole pack (over 200 MB, one
    # stream) to keep ten of them. A git without partial clones gets the whole pack, as before
    echo -e "\n\e[36m[ INFO ]\e[0m Looking at the wallpaper pack..."
    rm -rf "$clone_dir"
    local repo="" r
    local tries=("$wallpaper_repo")
    [ -z "${WALLPAPER_REPO:-}" ] && tries+=("$fallback_repo")
    for r in "${tries[@]}"; do
        if gitx clone -q --depth 1 --filter=blob:none --no-checkout "$r" "$clone_dir" 2>/dev/null \
            || { rm -rf "$clone_dir"; gitx clone -q --depth 1 "$r" "$clone_dir" 2>/dev/null; }; then
            repo="$r"; break
        fi
        rm -rf "$clone_dir"
    done
    if [ -z "$repo" ]; then
        echo -e "  ${C_YELLOW}wallpapers:${RESET} couldn't download $wallpaper_repo; put your own in $wallpaper_dir"
        return 0
    fi

    # the pictures in it: "size<TAB>path" (only those under images/ when it has that folder)
    # (no sizes asked for: in a list-only copy git would download every picture to tell them)
    local all=() rec meta path mode type sha size
    while IFS= read -r -d '' rec; do
        meta="${rec%%$'\t'*}"; path="${rec#*$'\t'}"
        read -r mode type sha <<< "$meta"
        [ "$type" = blob ] || continue
        case "${path,,}" in *.jpg|*.jpeg|*.png|*.gif|*.webp) ;; *) continue ;; esac
        all+=("-"$'\t'"$path")
    done < <(git -C "$clone_dir" ls-tree -r -z HEAD 2>/dev/null)
    if printf '%s\n' "${all[@]}" | cut -f2 | grep -q '^images/'; then
        mapfile -t all < <(printf '%s\n' "${all[@]}" | awk -F'\t' '$2 ~ /^images\//')
    fi

    local chosen=()
    if [ "$full_pack" = true ]; then
        chosen=("${all[@]}")
    elif [ -n "$(ls -A "$wallpaper_dir" 2>/dev/null | grep -iE '\.(jpg|jpeg|png|gif|webp)$')" ]; then
        # (it used to skip this silently: the installer seemed to do nothing)
        echo -e "  ${C_YELLOW}wallpapers:${RESET} $wallpaper_dir already has pictures, so no random ones were added. Pick \"All wallpapers\" in the installer's menu to get all of them."
    elif [ "${#all[@]}" -gt 0 ]; then
        mapfile -t chosen < <(printf '%s\n' "${all[@]}" | pick_random "$pics")
    fi

    if [ "${#chosen[@]}" -gt 0 ]; then
        local added=0 row dest have
        for row in "${chosen[@]}"; do
            [ -e "$wallpaper_dir/$(basename "${row#*$'\t'}")" ] || added=$((added + 1))
        done
        # straight from GitHub's file host, at this very commit, several at once; what that
        # couldn't give (or another host's pack) through git, in one go
        local commit gh="" rows=() left=() failed
        commit=$(git -C "$clone_dir" rev-parse HEAD 2>/dev/null)
        case "$repo" in https://github.com/*) gh="${repo#https://github.com/}"; gh="${gh%.git}"; gh="${gh%/}" ;; esac
        failed=$(mktemp "${TMPDIR:-/tmp}/monolith-wallpapers-failed.XXXXXX")
        if [ -n "$gh" ] && [ -n "$commit" ] && command -v curl >/dev/null 2>&1; then
            for row in "${chosen[@]}"; do
                size="${row%%$'\t'*}"; path="${row#*$'\t'}"
                rows+=("https://raw.githubusercontent.com/$gh/$commit/$(wallpaper_urlenc "$path")"$'\t'"$wallpaper_dir/$(basename "$path")"$'\t'"$size"$'\t'"-")
            done
            wallpaper_fetch_all "Installing wallpapers" "$failed" "${rows[@]}"
            echo ""
            while IFS=$'\t' read -r _ dest _ _; do
                [ -n "$dest" ] && left+=("$(printf '%s\n' "${chosen[@]}" | cut -f2 | awk -v b="$(basename "$dest")" -F/ '$NF == b' | head -n 1)")
            done < "$failed"
        else
            for row in "${chosen[@]}"; do left+=("${row#*$'\t'}"); done
        fi
        rm -f "$failed"
        if [ "${#left[@]}" -gt 0 ]; then
            # (git: the files still missing fetched together, then copied)
            git -C "$clone_dir" checkout -q HEAD -- "${left[@]}" 2>/dev/null || true
            local count=0
            for path in "${left[@]}"; do
                [ -f "$clone_dir/$path" ] && cp "$clone_dir/$path" "$wallpaper_dir/" 2>/dev/null
                count=$((count + 1))
                render_wallpaper_progress "$count" "${#left[@]}" "Installing wallpapers"
            done
            echo ""
        fi
        if [ "$full_pack" = true ]; then
            echo -e "  wallpapers: $added new, $((${#chosen[@]} - added)) already there (in $wallpaper_dir)"
        fi
    fi

    # the live wallpapers' list (the videos themselves come from the pack's release)
    git -C "$clone_dir" checkout -q HEAD -- live/files.tsv 2>/dev/null || true
    # the full pack gets every live wallpaper, a random pick that many of them
    if [ "$full_pack" = true ]; then
        install_live_wallpapers "$clone_dir" "$wallpaper_dir/Live" all
    elif [ "$lives" -gt 0 ]; then
        install_live_wallpapers "$clone_dir" "$wallpaper_dir/Live" "$lives"
    fi
}

# Live wallpapers: the videos listed in <clone>/live/files.tsv (name, size, sha256), downloaded
# from the repo's `live` release (they're too big for the repository itself). A file that's
# already there with the right size is kept. $3: "all", or how many random ones (only when the
# Live folder has no videos yet).
install_live_wallpapers() {
    local clone_dir="$1" live_dir="$2" want="${3:-all}"
    local list="$clone_dir/live/files.tsv"
    [ -f "$list" ] || return 0
    command -v curl >/dev/null 2>&1 || { echo -e "  ${C_YELLOW}live wallpapers:${RESET} curl is missing, skipped"; return 0; }
    # https://github.com/OWNER/REPO(.git) -> its live release
    local repo_url
    repo_url=$(git -C "$clone_dir" remote get-url origin 2>/dev/null)
    repo_url="${repo_url%.git}"
    local base="${WALLPAPER_LIVE_URL:-$repo_url/releases/download/live}"
    mkdir -p "$live_dir"

    local rows=()
    while IFS=$'\t' read -r name size sum; do
        # names come from the list: no paths, nothing odd
        [[ -n "$name" && "$name" != */* && "$name" != .* && "$size" =~ ^[0-9]+$ && "$sum" =~ ^[0-9a-f]{64}$ ]] || continue
        rows+=("$name"$'\t'"$size"$'\t'"$sum")
    done < "$list"
    [ "${#rows[@]}" -gt 0 ] || return 0
    if [ "$want" != all ]; then
        # a random pick only for a Live folder without videos (an update doesn't add more)
        find "$live_dir" -maxdepth 1 -type f \( -iname '*.mp4' -o -iname '*.webm' -o -iname '*.mkv' -o -iname '*.mov' \) | grep -q . && return 0
        mapfile -t rows < <(printf '%s\n' "${rows[@]}" | pick_random "$want")
    fi

    fetch_live_wallpapers "$base" "$live_dir" "${rows[@]}"
}

# Downloads live wallpapers (rows "name<TAB>size<TAB>sha256") from $1 into $2. The ones that fail
# are noted in $2/.monolith-retry (the address on its first line), and the installer's Update
# downloads them then (retry_live_wallpapers). It used to say "try again with Update", but Update
# skips the wallpapers, so they never came.
fetch_live_wallpapers() {
    local base="$1" live_dir="$2"; shift 2
    local retry="$live_dir/.monolith-retry" rows=() row name size sum failed bad=()
    for row in "$@"; do
        IFS=$'\t' read -r name size sum <<< "$row"
        rows+=("$base/$(wallpaper_urlenc "$name")"$'\t'"$live_dir/$name"$'\t'"$size"$'\t'"$sum")
    done
    # (several at once, as the pictures: one at a time, 800 MB of videos took ages)
    failed=$(mktemp "${TMPDIR:-/tmp}/monolith-live-failed.XXXXXX")
    wallpaper_fetch_all "Installing live wallpapers" "$failed" "${rows[@]}"
    echo ""
    while IFS=$'\t' read -r _ dest size sum; do
        [ -n "$dest" ] && bad+=("$(basename "$dest")"$'\t'"$size"$'\t'"$sum")
    done < "$failed"
    rm -f "$failed"
    if [ "${#bad[@]}" -eq 0 ]; then
        rm -f "$retry"
    else
        { printf 'base\t%s\n' "$base"; printf '%s\n' "${bad[@]}"; } > "$retry"
        echo -e "  ${C_YELLOW}live wallpapers:${RESET} ${#bad[@]} couldn't be downloaded; the next Update (monolith install --update) tries them again"
    fi
}

# Update: the live wallpapers an earlier install couldn't download, downloaded now
retry_live_wallpapers() {
    local live_dir retry base rows=() name size sum
    live_dir="$(get_wallpaper_dir)/Live"
    retry="$live_dir/.monolith-retry"
    [ -s "$retry" ] || return 0
    command -v curl >/dev/null 2>&1 || return 0
    base=$(head -n 1 "$retry" | cut -f2)
    [[ "$base" =~ ^https://[^[:space:]]+$ ]] || { rm -f "$retry"; return 0; }
    while IFS=$'\t' read -r name size sum; do
        [[ -n "$name" && "$name" != */* && "$name" != .* && "$size" =~ ^[0-9]+$ && "$sum" =~ ^[0-9a-f]{64}$ ]] || continue
        rows+=("$name"$'\t'"$size"$'\t'"$sum")
    done < <(tail -n +2 "$retry")
    [ "${#rows[@]}" -gt 0 ] || { rm -f "$retry"; return 0; }
    echo -e "\n\e[36m[ INFO ]\e[0m Downloading the live wallpapers that didn't come last time"
    fetch_live_wallpapers "$base" "$live_dir" "${rows[@]}"
}
