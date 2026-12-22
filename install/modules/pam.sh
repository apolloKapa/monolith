#!/usr/bin/env bash
# PAM service the lock screen authenticates against.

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
        printf '%s\n' "$fb" | sudo tee "$target" >/dev/null 2>&1 || true
        sudo chmod 644 "$target" 2>/dev/null || true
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

    local content=""
    if ! grep -qs "pam_fprintd" "$pam_dir/$base"; then
        content+="-auth       sufficient   pam_fprintd.so"$'\n'
    fi
    content+="auth        include      $base"$'\n'
    content+="account     include      ${account:-$base}"$'\n'

    if [ -f "$target" ] && [ "$(cat "$target" 2>/dev/null)" = "${content%$'\n'}" ]; then
        return 0
    fi

    printf '%s' "$content" | sudo tee "$target" >/dev/null 2>&1 || true
    sudo chmod 644 "$target" 2>/dev/null || true
}

