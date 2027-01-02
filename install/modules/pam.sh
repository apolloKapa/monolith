#!/usr/bin/env bash
# PAM service the lock screen authenticates against.

# the service's file written: beside it first, then in its place. Cut short (the disk full) it had no line
# that checks a password, and the lock screen took none
pam_put() {   # TEXT
    local t=/etc/pam.d/monolith n=/etc/pam.d/.monolith.new
    if printf '%s\n' "$1" | sudo tee "$n" >/dev/null 2>&1 && [ "$(sudo cat "$n" 2>/dev/null)" = "$1" ] \
        && sudo chmod 644 "$n" && sudo mv -f "$n" "$t"; then return 0; fi
    sudo rm -f "$n" 2>/dev/null
    echo "  The lock screen's own password file (/etc/pam.d/monolith) couldn't be written: it's as it was." >&2
}
# does this one still work: a line that checks who you are, and all it includes is there
pam_works() {   # FILE
    local i
    grep -qE '^[[:space:]]*(-?auth[[:space:]]|@include)' "$1" 2>/dev/null || return 1
    for i in $(awk '$1 == "@include" { print $2 } $1 ~ /^-?(auth|account)$/ && $2 ~ /^(include|substack)$/ { print $3 }' "$1"); do
        [ -f "/etc/pam.d/$i" ] || [ -f "/usr/lib/pam.d/$i" ] || return 1
    done
}

setup_pam_service() {
    local pam_dir="/etc/pam.d"
    local target="$pam_dir/monolith"
    local base=""

    [ -d "$pam_dir" ] || return 0
    [ -e /etc/NIXOS ] && return 0

    # (FreeBSD: OpenPAM, which has no "-auth" lines; the password only, as the lock needs. Checked
    # by monolith-auth, which runs as root there)
    if [ "$(uname -s)" = FreeBSD ]; then
        local fb="auth        required     pam_unix.so   no_warn try_first_pass"$'\n'"account     required     pam_unix.so"
        [ "$(cat "$target" 2>/dev/null)" = "$fb" ] && return 0
        # (changed by you: kept)
        pam_works "$target" && return 0
        pam_put "$fb"
        return 0
    fi

    # (openSUSE: the system's own files are in /usr/lib/pam.d, /etc/pam.d has only what was changed;
    # and what everything there checks a password with is split in two, common-auth and common-account)
    local vendor=/usr/lib/pam.d account="" d
    if [ ! -f "$pam_dir/system-auth" ]; then
        for d in "$pam_dir" "$vendor"; do
            [ -f "$d/common-auth" ] && [ -f "$d/common-account" ] && { base=common-auth; account=common-account; pam_dir="$d"; break; }
        done
    fi
    [ -n "$base" ] || for candidate in system-auth login; do
        if [ -f "$pam_dir/$candidate" ]; then
            base="$candidate"
            break
        fi
    done
    [ -n "$base" ] || return 0

    local plain finger="-auth       sufficient   pam_fprintd.so" now
    plain="auth        include      $base"$'\n'"account     include      ${account:-$base}"
    now="$(cat "$target" 2>/dev/null)"
    # (the password alone. Monolith's own used to ask the fingerprint reader first (pam_fprintd): with a
    # finger enrolled, a typed password then waited half a minute for a finger, or for ever (#145). The lock
    # screen listens to the reader itself now (Settings → Lock screen → Unlock with your fingerprint). One you
    # changed yourself (a security key, your own fingerprint line) stays as you have it, as long as it works)
    if pam_works "$target" && [ "$now" != "$finger"$'\n'"$plain" ]; then
        return 0
    fi
    pam_put "$plain"
}

