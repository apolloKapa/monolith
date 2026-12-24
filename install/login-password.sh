#!/usr/bin/env bash
# `monolith login-password off|on|status`: does the login screen (SDDM) ask for your password? off:
# you're in with Enter alone; on: it asks, as before. For your account only, and only there: the lock
# screen, sudo, consoles and ssh still ask, and the password itself stays as it is. Settings → Lock &
# idle → Login screen runs it in a terminal (--yes: the warning was read there). sudo asks your password.

INSTALL_DIR="$(dirname "$(realpath "${BASH_SOURCE[0]}")")"
die() { printf '\e[31m[ ERROR ]\e[0m %s\n' "$1" >&2; exit 1; }
ask() { local a; printf '%s [y/N] ' "$1"; read -r a; case "$a" in y | Y | yes | Yes) return 0 ;; esac; return 1; }

what="${1:-status}"; yes=false; [ "${2:-}" = --yes ] && yes=true
[ "$EUID" -eq 0 ] && die "Run it as your normal user, not root (it asks for sudo itself)."
[ -e /etc/NIXOS ] && die "On NixOS the login screen's rules are part of your system's configuration (security.pam.services.sddm)."
[ -f "$INSTALL_DIR/modules/sddm.sh" ] || die "Monolith's installer files aren't here; run: monolith install"
source "$INSTALL_DIR/modules/sddm.sh"

me="$(id -un)"
# (the name goes into a rule: nothing in it that could mean something there)
[[ "$me" =~ ^[A-Za-z0-9_][A-Za-z0-9_.-]*$ ]] || die "Your user name has characters this can't write safely into SDDM's rules. Nothing was changed."

case "$what" in
    status)
        if sddm_nopass_on "$me"; then echo "The login screen lets $me in without a password (monolith login-password on: it asks again)."
        else echo "The login screen asks $me for the password (monolith login-password off: it doesn't)."; fi
        exit 0 ;;
    off)
        sddm_nopass_on "$me" && { sddm_nopass_tell; echo "The login screen lets you in without a password already."; exit 0; }
        sddm_pam_from >/dev/null || die "SDDM's sign-in rules ($SDDM_PAM) aren't here: is SDDM installed? Nothing was changed."
        # (a home that only opens with the password: without it there's nothing to log in to)
        grep -q "^$me:" /etc/passwd || die "Your account isn't one of this computer's own (systemd-homed or a network account), and those need the password to log in. Nothing was changed."
        [ -e "$HOME/.ecryptfs" ] && die "Your home folder is encrypted with your password, so logging in needs it. Nothing was changed."
        sddm_nopass_can || die "This system's PAM has no pam_succeed_if, which this needs. Nothing was changed."
        echo -e "\e[33mNo password at the login screen: anyone who can get to this computer can get into it.\e[0m"
        echo "They need only press Enter to have your files, your browser and everything you're signed in to."
        echo "The lock screen, sudo and the console still ask. A keyring (saved passwords) may ask after you log in."
        echo
        [ "$yes" = true ] || ask "Log in without a password from now on?" || { echo "Nothing was changed."; exit 0; }
        echo "Your password once more, to change SDDM's rules:"
        sudo -v || die "No password given. Nothing was changed."
        sddm_nopass_add "$me" || die "SDDM's rules ($SDDM_PAM) couldn't be changed. The login screen asks as before."
        sddm_nopass_tell
        echo -e "\e[32mDone.\e[0m From the next login, Enter is enough. Your password back: the same place in Settings, or monolith login-password on" ;;
    on)
        sddm_nopass_on "$me" || { sddm_nopass_tell; echo "The login screen asks for your password already."; exit 0; }
        sudo -v || die "No password given. Nothing was changed."
        sddm_nopass_del "$me" || die "Couldn't change $SDDM_PAM. Take this line out of it: $(sddm_nopass_line "$me")"
        sddm_nopass_tell
        echo -e "\e[32mDone.\e[0m The login screen asks for your password again." ;;
    *) echo "monolith login-password off | on | status"; exit 1 ;;
esac
