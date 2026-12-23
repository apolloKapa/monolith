#!/usr/bin/env bash
# One-command install:
#   curl -fsSL https://raw.githubusercontent.com/apolloKapa/monolith/main/install/get.sh | bash
# Downloads the installer and runs it with your terminal as input (so the menu works when piped).
set -e

main() {
    local slug="${REPO_SLUG:-apolloKapa/monolith}"
    local branch="${MONOLITH_BRANCH:-main}"
    # (not a local: the trap runs after this function is over, and found it empty by then)
    dir="$(mktemp -d)"
    trap 'rm -rf "$dir"' EXIT
    mkdir -p "$dir/install"
    # public repo: plain download; private repo: through the GitHub CLI login (gh auth login)
    if ! curl -fsSL --proto '=https' --retry 3 --connect-timeout 15 "https://raw.githubusercontent.com/${slug}/${branch}/install/install.sh" -o "$dir/install/install.sh" 2>/dev/null; then
        if command -v gh >/dev/null && gh auth status >/dev/null 2>&1; then
            gh api "repos/${slug}/contents/install/install.sh?ref=${branch}" -H "Accept: application/vnd.github.raw" > "$dir/install/install.sh"
        else
            echo "Couldn't download the installer from raw.githubusercontent.com. What curl said:" >&2
            curl -sSL -f --proto '=https' -o /dev/null "https://raw.githubusercontent.com/${slug}/${branch}/install/install.sh" || true
            exit 1
        fi
    fi
    export REPO_SLUG="$slug" MONOLITH_BRANCH="$branch"
    if [ -t 0 ]; then
        bash "$dir/install/install.sh" "$@"
    # (opened, not just looked at: without a terminal it's there and can't be read)
    elif { : < /dev/tty; } 2>/dev/null; then
        bash "$dir/install/install.sh" "$@" < /dev/tty
    else
        bash "$dir/install/install.sh" "$@"
    fi
}

main "$@"
