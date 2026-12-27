#!/usr/bin/env bash
# "Monolith" on the login screen: one entry for all your desktops. It starts the one you used last,
# and from it you go to another in place (Settings → Extras → Other desktops, monolith switch):
# no login screen, no password. Bedrock's own entry can do that already; niri's, Hyprland's and the
# others' can't, as they start their desktop directly and the login ends with it.
#
#   session.sh --setup    makes the entry (asks before; sudo asks your password)
#   session.sh --remove   takes it out

SESSION_SHARED=/usr/local/bin/monolith-start-session
SESSION_MARK="# Made by Monolith's installer (Monolith's session). monolith remove takes it out."
session_file() {
    if [ "$(uname -s)" = FreeBSD ]; then echo /usr/local/share/wayland-sessions/monolith.desktop
    else echo /usr/share/wayland-sessions/monolith.desktop; fi
}
session_ok() { [ -f "$(session_file)" ] && [ -x "$SESSION_SHARED" ]; }

session_shared_start() {
    cat <<EOF
#!/bin/sh
$SESSION_MARK
# Starts the desktop the account that logs in used last. (Its login profile read first, once, as
# most login screens do: ~/.local/bin and the like)
if [ "\${MONOLITH_LOGIN_REENTRY:-}" != 1 ] && [ -x "\${SHELL:-}" ]; then
    case "\${SHELL##*/}" in
        fish) MONOLITH_LOGIN_REENTRY=1 exec "\$SHELL" -l -c 'exec \$argv' "\$0" ;;
        bash | zsh | sh | dash | ksh) MONOLITH_LOGIN_REENTRY=1 exec "\$SHELL" -l -c 'exec "\$@"' "\$SHELL" "\$0" ;;
    esac
fi
unset MONOLITH_LOGIN_REENTRY
PATH="\$HOME/.local/bin:\$PATH"; export PATH
m="\$HOME/.local/bin/monolith"; [ -x "\$m" ] || m=\$(command -v monolith)
[ -n "\$m" ] && exec "\$m" session --login
echo "Monolith isn't installed for \$(id -un). Pick another desktop on the login screen." >&2
# (not 1: SDDM takes that code for a wrong password and brings no login screen back)
exit 2
EOF
}
session_entry() {
    printf '%s\n' "$SESSION_MARK" "[Desktop Entry]" "Name=Monolith" "Comment=The desktop you used last. Go to another one without logging out" \
        "Exec=$SESSION_SHARED" "Type=Application" "DesktopNames=Monolith"
}
# a file of root's put in place whole
_session_put() {
    cmp -s "$1" "$2" 2>/dev/null && return 0
    sudo mkdir -p "$(dirname "$2")" && sudo install -m "$3" "$1" "$2.new" && sudo mv -f "$2.new" "$2" && return 0
    sudo rm -f "$2.new" 2>/dev/null; return 1
}
session_setup() {
    local f tmp rc=1
    f="$(session_file)"
    if [ -f "$f" ] && ! grep -qsF "$SESSION_MARK" "$f"; then echo "$f is your own; left as it is"; return 1; fi
    tmp="$(mktemp)" || return 1
    session_shared_start > "$tmp" && _session_put "$tmp" "$SESSION_SHARED" 755 \
        && session_entry > "$tmp" && _session_put "$tmp" "$f" 644 && rc=0
    rm -f "$tmp"
    return $rc
}
session_remove() {
    local f
    for f in "$(session_file)" "$SESSION_SHARED"; do grep -qsF "$SESSION_MARK" "$f" && sudo rm -f "$f"; done
    return 0
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
    [ "$(id -u)" -eq 0 ] && { echo "Run it as your normal user, not root (it asks for sudo itself)." >&2; exit 1; }
    [ -e /etc/NIXOS ] && { echo "On NixOS the login screen's entries are set in your system's configuration (programs.monolith)."; exit 0; }
    case "${1:-}" in
        --setup)
            session_ok && { echo "It's there already: pick Monolith on the login screen (its list of desktops)."; exit 0; }
            echo "This adds one entry, Monolith, to your login screen. It starts the desktop you used last,"
            echo "and from it you go to any other without logging out. Your other entries stay."
            echo "Two files: $(session_file) and $SESSION_SHARED. Your password is asked once."
            printf 'Continue? [Y/n] '; read -r a; case "$a" in n* | N*) echo "Nothing was changed."; exit 0 ;; esac
            if session_setup; then echo; echo "Done. At your next login, pick Monolith in the login screen's list of desktops."
            else echo "It couldn't be put there."; exit 1; fi ;;
        --remove) session_remove && echo "Taken out." ;;
        --ok) session_ok ;;
        *) sed -n '2,10p' "$0"; exit 1 ;;
    esac
fi
