#!/usr/bin/env bash
# `monolith login-theme`: Monolith's login screen theme put in place for the SDDM this computer
# has already (Settings → Lock & idle → Login screen → Set it up). Only the theme: its files and
# fonts, the folder the shell hands your look to, and SDDM told to use it
# (sddm.conf.d/10-monolith.conf). Other display managers, services and the rest of SDDM's settings
# are left as they are, and nothing is removed. Asks before doing anything; sudo asks your password.

INSTALL_DIR="$(dirname "$(realpath "${BASH_SOURCE[0]}")")"
[ -f "$INSTALL_DIR/source.env" ] && source "$INSTALL_DIR/source.env"
REPO_SLUG="$(printf '%s' "${REPO_SLUG:-apolloKapa/monolith}" | tr -cd 'a-zA-Z0-9_./-')"
case "$REPO_SLUG" in kasc0b3r/monolith|kasc0b3r/dotfiles) REPO_SLUG="apolloKapa/monolith" ;; esac
MONOLITH_BRANCH="$(printf '%s' "${MONOLITH_BRANCH:-main}" | tr -cd 'a-zA-Z0-9_./-')"
CACHE_REPO="${XDG_CACHE_HOME:-$HOME/.cache}/monolith-installer"

die() { printf '\e[31m[ ERROR ]\e[0m %s\n' "$1" >&2; exit 1; }
ask() { local a; printf '%s [y/N] ' "$1"; read -r a; case "$a" in y | Y | yes | Yes) return 0 ;; esac; return 1; }

[ "$EUID" -eq 0 ] && die "Run it as your normal user, not root (it asks for sudo itself)."
[ -e /etc/NIXOS ] && die "On NixOS, Monolith's login screen is set in your system's configuration: programs.monolith.loginScreen."
[ -f "$INSTALL_DIR/modules/sddm.sh" ] || die "Monolith's installer files aren't here; run: monolith install"
source "$INSTALL_DIR/modules/sddm.sh"

# (SDDM itself is the system's: installed with its package manager, never here)
sddm_found=false
for b in sddm sddm-greeter-qt6 sddm-greeter; do
    command -v "$b" >/dev/null 2>&1 && { sddm_found=true; break; }
    for d in /usr/bin /usr/sbin /usr/local/bin /usr/local/sbin; do [ -x "$d/$b" ] && { sddm_found=true; break 2; }; done
done
# (MONOLITH_SDDM=yes|no: for tests, as the shell has it)
case "${MONOLITH_SDDM:-}" in yes) sddm_found=true ;; no) sddm_found=false ;; esac
[ "$sddm_found" = true ] || die "SDDM isn't installed. Install it from your distribution first (or pick Login screen in: monolith install)."

# the theme's files: beside this script (a checkout), else the installer's download, else
# downloaded as `monolith install` does
root=""
for r in "$(dirname "$INSTALL_DIR")" "$CACHE_REPO"; do
    [ -f "$r/sddm/themes/monolith/Main.qml" ] && { root="$r"; break; }
done

echo "This puts Monolith's login theme in place. Your password is asked once."
echo "SDDM's other settings, your display manager and its services stay as they are."
ask "Continue?" || { echo "Nothing was changed."; exit 0; }

if [ -z "$root" ]; then
    command -v git >/dev/null 2>&1 || die "The login theme's files aren't on this computer, and git (to download them) isn't installed."
    echo "Downloading Monolith's login theme ($REPO_SLUG, $MONOLITH_BRANCH)..."
    if [ -d "$CACHE_REPO/.git" ]; then
        git -C "$CACHE_REPO" remote set-url origin "https://github.com/$REPO_SLUG.git" 2>/dev/null
        GIT_TERMINAL_PROMPT=0 git -C "$CACHE_REPO" fetch --depth 1 origin "$MONOLITH_BRANCH" 2>/dev/null \
            && git -C "$CACHE_REPO" reset --hard FETCH_HEAD >/dev/null
    elif [ ! -e "$CACHE_REPO" ]; then
        GIT_TERMINAL_PROMPT=0 git clone --depth 1 -b "$MONOLITH_BRANCH" "https://github.com/$REPO_SLUG.git" "$CACHE_REPO" 2>/dev/null
    fi
    [ -f "$CACHE_REPO/sddm/themes/monolith/Main.qml" ] && root="$CACHE_REPO" \
        || die "Couldn't download the login theme. Nothing was changed."
fi

sudo -v || die "No password given. Nothing was changed."
sddm_put_theme "$root" || die "The login theme couldn't be copied."
sddm_theme_conf || die "SDDM couldn't be told to use it ($SDDM_ETC/sddm.conf.d/10-monolith.conf)."

# another file SDDM reads after Monolith's may pick its own theme (KDE's kde_settings.conf,
# sddm.conf): changed only when you say so, a copy kept
win="$(sddm_theme_winner)"
wfile="${win%%	*}"; wtheme="${win#*	}"
if [ -n "$win" ] && [ "$wtheme" != monolith ]; then
    echo
    echo "SDDM reads $wfile after Monolith's settings, and it picks the theme \"$wtheme\"."
    if ask "Change it to Monolith's there? A copy of the file is kept first."; then
        keep="$(sddm_theme_take_over "$wfile")" && echo "Changed; the old file is kept as $keep" \
            || echo "Couldn't change it: set Current=monolith under [Theme] in $wfile yourself."
    else
        echo "Left as it is: Monolith's theme shows once Current=monolith is set under [Theme] in $wfile."
    fi
fi

echo
echo -e "\e[32mMonolith's login theme is in place.\e[0m It shows the next time you log in."
echo "Its settings: Settings → Lock & idle → Login screen."
