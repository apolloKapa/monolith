#!/usr/bin/env bash
# `monolith login-theme`: Monolith's login screen theme put in place for the SDDM this computer
# has already (Settings → Lock & login → Login screen → Set it up). Only the theme: its files and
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
# (the installer's way of saying things, for the parts it shares with this)
T() { local out="$1"; shift; while [ $# -gt 0 ]; do out="${out/\{\}/"$1"}"; shift; done; printf '%s' "$out"; }
install_warn() { printf '  \e[33m[ WARN ]\e[0m %s\n' "$1" >&2; }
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

# the theme's files: beside this script (a checkout, or the installed Monolith's own copy). An older
# install has none: the installer's download then, when it's the version that's installed,
# else downloaded as `monolith install` does
root=""; r="$(dirname "$INSTALL_DIR")"
[ -f "$r/sddm/themes/monolith/Main.qml" ] && root="$r"
have="$(head -n 1 "$r/version.txt" 2>/dev/null)"
have_commit="$(sed -n 's/^MONOLITH_COMMIT="\{0,1\}\([^"]*\)"\{0,1\}$/\1/p' "$HOME/.local/state/monolith/version" 2>/dev/null)"
cached="$(head -n 1 "$CACHE_REPO/monolith/version.txt" 2>/dev/null)"
[ -f "$CACHE_REPO/sddm/themes/monolith/Main.qml" ] || cached=""
if [ -z "$root" ] && [ -n "$cached" ] && [ "$cached" = "$have" ]; then
    [ -n "$have_commit" ] && [ "$(git -C "$CACHE_REPO" rev-parse --short HEAD 2>/dev/null)" = "$have_commit" ] && root="$CACHE_REPO"
fi

echo "This puts Monolith's login theme in place. Your password is asked once."
echo "SDDM's other settings, your display manager and its services stay as they are."
ask "Continue?" || { echo "Nothing was changed."; exit 0; }

if [ -z "$root" ]; then
    command -v git >/dev/null 2>&1 || [ -n "$cached" ] || die "The login theme's files aren't on this computer, and git (to download them) isn't installed."
    got=false
    # (a second try without your own git settings: one that sends GitHub over SSH or a proxy that's gone fails)
    git() { GIT_TERMINAL_PROMPT=0 command git "$@" || env GIT_TERMINAL_PROMPT=0 GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 git -c http.version=HTTP/1.1 "$@"; }
    echo "Downloading Monolith's login theme ($REPO_SLUG, $MONOLITH_BRANCH)..."
    if [ -d "$CACHE_REPO/.git" ]; then
        git -C "$CACHE_REPO" remote set-url origin "https://github.com/$REPO_SLUG.git" 2>/dev/null
        GIT_TERMINAL_PROMPT=0 git -C "$CACHE_REPO" fetch --depth 1 origin "$MONOLITH_BRANCH" 2>/dev/null \
            && git -C "$CACHE_REPO" reset --hard FETCH_HEAD >/dev/null && got=true
    elif [ ! -e "$CACHE_REPO" ]; then
        GIT_TERMINAL_PROMPT=0 git clone --depth 1 -b "$MONOLITH_BRANCH" "https://github.com/$REPO_SLUG.git" "$CACHE_REPO" 2>/dev/null && got=true
    fi
    [ -f "$CACHE_REPO/sddm/themes/monolith/Main.qml" ] || die "Couldn't download the login theme. Nothing was changed."
    if [ "$got" != true ]; then
        echo "Couldn't get the newest one from GitHub. The copy from last time is Monolith ${cached:-of an unknown version}'s${have:+; you have $have}."
        ask "Use that one?" || { echo "Nothing was changed."; exit 0; }
    fi
    root="$CACHE_REPO"
fi

sudo -v || die "No password given. Nothing was changed."
# (Ryoku's own login screen settings, read after Monolith's: out of the way, copies kept)
if sddm_ryoku_here; then sddm_ryoku_out || echo "Some of Ryoku's login screen settings couldn't be moved out of the way."; fi
sddm_put_theme "$root" || die "The login theme couldn't be copied. The login screen you have stays as it is."
sddm_need_qtcore || true
sddm_mend_conf || true
sddm_mend_dead || true
sddm_theme_conf || die "The theme's files are in place, but SDDM couldn't be told to use it ($SDDM_ETC/sddm.conf.d/10-monolith.conf). The login screen you have stays."
sddm_mend_pointer || true
sddm_mend_drawn || true

# another file SDDM reads after Monolith's may pick its own theme (KDE's kde_settings.conf,
# sddm.conf): changed only when you say so, a copy kept
win="$(sddm_theme_winner)"
wfile="${win%%	*}"; wtheme="${win#*	}"
if [ -n "$win" ] && [ "$wtheme" != monolith ]; then
    echo
    echo "SDDM reads $wfile after Monolith's settings, and it picks ${wtheme:+the theme }\"${wtheme:-its own theme}\"."
    if ask "Change it to Monolith's there? A copy of the file is kept first."; then
        keep="$(sddm_theme_take_over "$wfile")" && echo "Changed; the old file is kept as $keep" \
            || echo "Couldn't change it: set Current=monolith under [Theme] in $wfile yourself."
    else
        echo "Left as it is: Monolith's theme shows once Current=monolith is set under [Theme] in $wfile."
    fi
fi

# (what SDDM will really show, looked at again)
echo
if ! sddm_theme_active; then
    echo -e "\e[33mMonolith's login theme is copied, but it isn't the one that shows:\e[0m SDDM is still set to another one, as said above."
    exit 1
fi
echo -e "\e[32mMonolith's login theme is in place.\e[0m It shows the next time you log in."
echo "Its settings: Settings → Lock & login → Login screen."
