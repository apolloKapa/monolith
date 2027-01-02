#!/bin/sh
# Monolith's updater, for Settings → About, the update notification and the bar's update icon.
#   updates.sh check DIR    what's new, one change per line (nothing: up to date). The first line
#                           is "@<version> <commit>" of what GitHub has. A change's line is its
#                           title, then (when it has one) a tab and the rest of its description,
#                           its line breaks written \n (and a backslash \\)
#   updates.sh update DIR   bring it up to date (run in a terminal: it may ask for your password
#                           when a new package is needed), then restart the shell
# DIR is the shell folder. In a git checkout (development) that's git fetch / pull --ff-only.
# Installed by the Monolith installer it compares the installed commit with GitHub's branch
# and updates through the installer (`monolith installer --update`).
dir="$2"
state="${XDG_STATE_HOME:-$HOME/.local/state}/monolith/version"
src="$HOME/.local/share/monolith/install/source.env"
git_auth() {
    if command -v gh >/dev/null && gh auth status >/dev/null 2>&1; then
        GIT_TERMINAL_PROMPT=0 git -c credential.helper= -c 'credential.helper=!gh auth git-credential' "$@"
    else GIT_TERMINAL_PROMPT=0 git "$@"; fi
}

# commits' messages (GitHub's compare JSON on stdin, or with "raw" git's NUL-separated ones) →
# one line each: the title (cut at 200), and a tab and the rest of it when there's more
changes='import json,re,sys
# (not for the reader: who signed a commit off or wrote it along, a tool that says it made it)
credit = re.compile(r"(?i)\s*([a-z]+-)+by:|.*Generated with \[")
def line(m):
    m = m.strip()
    if not m: return
    t, _, b = m.partition("\n")
    t = t if len(t) <= 200 else t[:199].rstrip() + "\u2026"
    b = "\n".join(l for l in b.split("\n") if not credit.match(l)).strip()
    print(t + ("\t" + b.replace("\\", "\\\\").replace("\t", " ").replace("\n", "\\n") if b else ""))
try:
    if sys.argv[1:] == ["raw"]:
        for m in sys.stdin.read().split("\0"): line(m)
    else:
        for c in json.load(sys.stdin).get("commits", []): line(c["commit"]["message"])
except Exception: pass'

# a git checkout of Monolith: plain git. (Not a home folder that is a repository itself, with Monolith
# installed somewhere in it: its owner's own commits came as Monolith's updates, and Update pulled those)
if git -C "$dir" ls-files --error-unmatch scripts/updates.sh >/dev/null 2>&1; then
    case "$1" in
        check)
            git -C "$dir" fetch -q 2>/dev/null || { curl -sS -o /dev/null --max-time 20 https://github.com/robots.txt 2>/dev/null && exit 3; exit 2; }                # (unreachable: the last answer stands, #924)
            n=$(git -C "$dir" rev-list --count HEAD..@{u} 2>/dev/null) && [ "$n" = 0 ] && exit 0   # (up to date)
            [ "${n:-0}" -gt 0 ] && echo "@git $(git -C "$dir" rev-parse --short @{u})" && git -C "$dir" log -z --format=%B HEAD..@{u} 2>/dev/null | python3 -c "$changes" raw
            ;;
        update) git -C "$dir" pull --ff-only && exec "$dir/../bin/monolith" restart ;;
    esac
    exit
fi

REPO_SLUG=apolloKapa/monolith; MONOLITH_BRANCH=main
[ -f "$src" ] && . "$src"
# the branch it follows; one that isn't on GitHub (any more) means main
# (with your git settings, then without them: one that sends GitHub over SSH, or a proxy that's gone,
# said "check your connection" on a PC that was online; then without git at all)
branch_head() {
    u="https://github.com/$REPO_SLUG.git"
    h=$(git_auth ls-remote "$u" "refs/heads/$1" 2>/dev/null | cut -c1-40)
    [ -n "$h" ] || h=$(GIT_TERMINAL_PROMPT=0 GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 git -c http.version=HTTP/1.1 ls-remote "$u" "refs/heads/$1" 2>/dev/null | cut -c1-40)
    [ -n "$h" ] || h=$(curl -fsSL --max-time 20 "$u/info/refs?service=git-upload-pack" 2>/dev/null | tr -d '\000' | sed -n "s|^....\([0-9a-f]\{40\}\) refs/heads/$1\$|\1|p" | head -n 1)
    printf '%s' "$h"
}
# GitHub answers (it's not the connection)
github_answers() { curl -sS -o /dev/null --connect-timeout 10 --max-time 20 https://github.com/robots.txt 2>/dev/null; }

case "$1" in
    check)
        have=$(sed -n 's/^MONOLITH_COMMIT="\(.*\)"/\1/p' "$state" 2>/dev/null)
        remote=$(branch_head "$MONOLITH_BRANCH")
        if [ -z "$remote" ] && [ "$MONOLITH_BRANCH" != main ]; then MONOLITH_BRANCH=main; remote=$(branch_head main); fi
        # (2: GitHub can't be reached; 3: it can, so it's something else, not the connection)
        if [ -z "$remote" ]; then github_answers && exit 3; exit 2; fi
        [ -n "$have" ] && [ "$(printf %s "$remote" | cut -c1-${#have})" = "$have" ] && exit 0   # up to date
        # the same newest version as the last look: what it said then (checking every minute, the
        # list of changes, from GitHub's API, would run out of its 60 requests an hour)
        cache="${XDG_CACHE_HOME:-$HOME/.cache}/monolith/update-check"
        # (the "+": kept with the changes' whole messages; one kept before that is asked again)
        if [ -f "$cache" ] && [ "$(head -n 1 "$cache")" = "$have $remote +" ]; then tail -n +2 "$cache"; exit 0; fi
        # what changed: the version, then GitHub's list of commits between yours and the newest.
        # (No comment inside the $( ) below: OpenBSD's sh reads an apostrophe in one there as an
        # open quote, said "no closing quote" and never checked at all. A test in the shell's
        # updates.rs keeps them out)
        out="$(
        ver=$(curl -fsSL --max-time 15 "https://raw.githubusercontent.com/$REPO_SLUG/$remote/monolith/version.txt" 2>/dev/null | head -1)
        echo "@${ver:-new} $(printf %s "$remote" | cut -c1-7)"
        if [ -n "$have" ]; then
            curl -fsSL --max-time 20 "https://api.github.com/repos/$REPO_SLUG/compare/$have...$remote" 2>/dev/null \
                | python3 -c "$changes" 2>/dev/null
        fi
        )"
        printf '%s\n' "$out"
        # (kept only when complete: the version and the list of changes; a refused or failed one is
        # asked again next time)
        if [ "$(printf '%s\n' "$out" | wc -l)" -gt 1 ] && ! printf '%s' "$out" | head -n 1 | grep -q '^@new '; then
            mkdir -p "$(dirname "$cache")" && printf '%s\n%s\n' "$have $remote +" "$out" > "$cache"
        fi
        ;;
    update)
        # the installer's update (it uses the new version's own steps), on the branch that exists
        # (only when GitHub says that branch is gone, not when it couldn't be asked)
        if [ "$MONOLITH_BRANCH" != main ] && [ -z "$(branch_head "$MONOLITH_BRANCH")" ] && [ -n "$(branch_head main)" ] && [ -f "$src" ]; then
            sed -i 's/^MONOLITH_BRANCH=.*/MONOLITH_BRANCH="main"/' "$src"
        fi
        exec "$dir/../bin/monolith" installer --update
        ;;
esac
