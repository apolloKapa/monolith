#!/bin/sh
# A snapshot of the system, taken before an update or whenever you like, and the way back to one.
# On Btrfs and ZFS a snapshot is made in a moment and takes no room until things change.
#   snapshot.sh kind                 what this system can do: snapper btrfs bectl zfs nixos none
#   snapshot.sh take [WHY]           one taken (it asks for your password); the last few are kept
#   snapshot.sh before-update        the same, when Settings says so (updates.snapshot)
#   snapshot.sh list                 those taken, the newest first: NAME, when, why (tabs between)
#   snapshot.sh back NAME            the system as it was then, from the next start on
#   snapshot.sh delete NAME          one taken away
# It's the system alone (/, its programs and their settings): your own files, on a /home of their
# own or in the same place, are never put back by `back` without saying so.
# Every step for root is one script run once: the password is asked for once.
set -u
self="$0"
state="${XDG_STATE_HOME:-$HOME/.local/state}/monolith/snapshots"
KEEP=3
have() { command -v "$1" >/dev/null 2>&1; }
say() { printf '%s\n' "$*"; }
die() { printf '%s\n' "$*" >&2; exit 1; }
yes() { printf '%s [y/N] ' "$1"; read -r a || return 1; case "$a" in y | Y | yes) return 0 ;; esac; return 1; }
root() {
    if [ "$(id -u)" = 0 ]; then sh "$self" root "$@"
    elif have sudo; then sudo sh "$self" root "$@"
    elif have doas; then doas sh "$self" root "$@"
    else say "(root's password)"; q=""; for a in "$@"; do q="$q '$(printf %s "$a" | sed "s/'/'\\\\''/g")'"; done; su root -c "sh '$self' root $q"; fi
}
# the file system / is on, where it's from, its options (Linux: /proc/self/mounts, its last line for /)
root_mount() {
    if [ -r /proc/self/mounts ]; then awk '$2 == "/" { t = $3; d = $1; o = $4 } END { print t, d, o }' /proc/self/mounts
    else mount -p 2>/dev/null | awk '$2 == "/" { print $3, $1, $4 }'; fi
}
kind() {
    [ -e /etc/NIXOS ] && { echo nixos; return; }
    # shellcheck disable=SC2046
    set -- $(root_mount)
    case "${1:-}" in
        btrfs) if have snapper && [ -e /etc/snapper/configs/root ]; then echo snapper; elif have btrfs; then echo btrfs; else echo none; fi ;;
        zfs) if have bectl && bectl check >/dev/null 2>&1; then echo bectl; elif have zfs; then echo zfs; else echo none; fi ;;
        *) echo none ;;
    esac
}
good_name() { case "$1" in monolith-[0-9]*-[0-9]*) case "$1" in *[!a-z0-9-]*) return 1 ;; esac; return 0 ;; esac; return 1; }
# (snapper gives its own numbers)
good() { case "$1" in '' | *[!0-9]*) good_name "$1" ;; *) return 0 ;; esac; }

# ── root's part ──
if [ "${1:-}" = root ]; then
    [ "$(id -u)" = 0 ] || die "That part is root's."
    PATH="$PATH:/usr/sbin:/sbin:/usr/local/sbin"; umask 022
    k=$(kind); act="${2:-}"; name="${3:-}"; why="${4:-}"
    # (what's kept of the system before a way back is Btrfs' own, Snapper or not)
    case "$k:$act:$name" in snapper:delete:before-*) act=delete-at ;; esac
    # shellcheck disable=SC2046
    set -- $(root_mount); dev="${2:-}"; opts="${3:-}"
    top=""
    shut() { [ -z "$top" ] || { umount "$top" 2>/dev/null && rmdir "$top" 2>/dev/null; }; top=""; }
    trap shut EXIT; trap 'exit 1' INT TERM HUP
    # Btrfs: the whole disk, from its top (the system is a part of it, "@" on most)
    open_top() {
        sub=$(printf %s "$opts" | tr ',' '\n' | sed -n 's|^subvol=/*||p' | sed 's|\\040| |g')
        top=$(mktemp -d /run/monolith-snap.XXXXXX 2>/dev/null || mktemp -d) || die "No place to open the disk."
        mount -t btrfs -o subvolid=5 "$dev" "$top" || { rmdir "$top"; top=""; die "The disk couldn't be opened from its top."; }
        box="$top/@monolith-snapshots"
        if [ "$k" = snapper ]; then from="/.snapshots/$name/snapshot"; else from="$box/$name"; fi
    }
    # (Snapper's own way back changes which part the disk starts by default: right where nothing
    # names one, as on openSUSE. Where /etc/fstab does ("@"), its snapshot goes back as Btrfs' own)
    [ "$k" = snapper ] && awk '$1 !~ /^#/ && $2 == "/"' /etc/fstab 2>/dev/null | grep -q 'subvol' && case "$act" in check | back) act="$act-at" ;; esac
    case "$k:$act" in
        btrfs:take)
            open_top; [ ! -e "$box/$name" ] || die "One was taken a moment ago."
            mkdir -p "$box" && chmod 700 "$box" && btrfs subvolume snapshot -r "$top/$sub" "$box/$name" >/dev/null || die "Btrfs couldn't take it."
            # (only the ones made here, the oldest first)
            ls -1 "$box" | grep '^monolith-[0-9]' | sort -r | tail -n "+$((KEEP + 1))" | while read -r o; do btrfs subvolume delete "$box/$o" >/dev/null && echo "gone $o"; done
            echo "made $name" ;;
        btrfs:delete | snapper:delete-at)
            open_top
            case "$name" in before-*) d="$top/$sub.$name" ;; *) d="$box/$name" ;; esac
            [ -d "$d" ] || { echo "gone $name"; exit 0; }
            btrfs subvolume delete "$d" >/dev/null || die "Btrfs couldn't take it away (something is kept inside it: btrfs subvolume list / says what)."
            echo "gone $name" ;;
        btrfs:check | snapper:check-at)
            # what going back runs into, a line each: "stop …" it can't, "note …" to know first
            open_top; [ -d "$from" ] || { echo "stop That snapshot isn't there any more."; exit 0; }
            [ -n "$sub" ] || echo "stop The system is the top of the disk here, not a part of it (\"@\"): it can't be changed for another. The snapshot is there to copy files from."
            if grep -qE '(^|[ ,=])subvolid=[0-9]+' /proc/cmdline 2>/dev/null || awk '$1 !~ /^#/ && $2 == "/"' /etc/fstab 2>/dev/null | grep -q 'subvolid='; then
                echo "stop This system starts from a part of the disk by its number (subvolid=, in /etc/fstab or the boot menu), not by its name: take that out first."; fi
            m="$from/lib/modules"; [ -d "$m" ] || m="$from/usr/lib/modules"
            [ -d "$m/$(uname -r)" ] || echo "note The kernel in use now isn't in it. If /boot is a disk of its own, start the older kernel from the boot menu."
            for h in /home /var; do [ "$(stat -c %d "$h" 2>/dev/null)" = "$(stat -c %d /)" ] && echo "note $h is part of the system here: it goes back too. The way it is now is kept, see below."; done
            : ;;
        btrfs:back | snapper:back-at)
            open_top; [ -d "$from" ] && [ -n "$sub" ] || die "That can't be gone back to."
            now="before-$(date +%Y%m%d-%H%M%S)"; new="$top/$sub.monolith-new"
            [ ! -e "$new" ] || btrfs subvolume delete "$new" >/dev/null || die "Something is left of an earlier try: $sub.monolith-new"
            id() { btrfs subvolume show "$1" 2>/dev/null | sed -n 's/^[[:space:]]*Subvolume ID:[[:space:]]*//p'; }
            old_id=$(id "$top/$sub"); def=$(btrfs subvolume get-default "$top" | awk '{ print $2 }')
            btrfs subvolume snapshot "$from" "$new" >/dev/null || die "Btrfs couldn't make it ready. Nothing has changed."
            mv -T "$top/$sub" "$top/$sub.$now" || { btrfs subvolume delete "$new" >/dev/null; die "It couldn't be changed over. Nothing has changed."; }
            mv -T "$new" "$top/$sub" || { mv -T "$top/$sub.$now" "$top/$sub"; btrfs subvolume delete "$new" >/dev/null; die "It couldn't be changed over: put back as it was."; }
            # (parts of the disk inside the system, containers' and virtual machines': they go along)
            btrfs subvolume list -o "$top/$sub.$now" 2>/dev/null | sed 's/^.* path //' | while read -r p; do
                p="${p#"$sub.$now"/}"; [ -d "$top/$sub.$now/$p" ] || continue
                rmdir "$top/$sub/$p" 2>/dev/null; mkdir -p "$(dirname "$top/$sub/$p")"; [ -e "$top/$sub/$p" ] || mv -T "$top/$sub.$now/$p" "$top/$sub/$p"
            done
            # (a disk that starts whatever it has as its default: that's the new one now)
            [ "$old_id" != "$def" ] || btrfs subvolume set-default "$(id "$top/$sub")" "$top"
            sync; echo "kept $now" ;;
        snapper:take)
            n=$(snapper -c root create --type single --cleanup-algorithm number --print-number --description "Monolith: ${why:-$name}") || die "Snapper couldn't take it."
            echo "made $n" ;;
        snapper:delete) snapper -c root delete "$name" && echo "gone $name" ;;
        snapper:check) snapper -c root list --columns number 2>/dev/null | grep -qw "$name" || echo "stop That snapshot isn't there any more." ;;
        snapper:back) snapper -c root rollback "$name" && echo "kept snapper" ;;
        bectl:take)
            bectl create "$name" || die "It couldn't be taken."
            bectl list -H | cut -f1 | grep '^monolith-[0-9]' | grep -vx "$(bectl list -H | awk '$2 ~ /[NR]/ { print $1; exit }')" | sort -r | tail -n "+$((KEEP + 1))" | while read -r o; do bectl destroy -o "$o" >/dev/null 2>&1 && echo "gone $o"; done
            echo "made $name" ;;
        bectl:delete) bectl destroy -o "$name" && echo "gone $name" ;;
        bectl:check) bectl list -H | cut -f1 | grep -qx "$name" || echo "stop That snapshot isn't there any more." ;;
        bectl:back) bectl activate "$name" >/dev/null && echo "kept bectl" ;;
        zfs:take)
            zfs snapshot "$dev@$name" || die "ZFS couldn't take it."
            zfs list -H -t snapshot -o name -d 1 "$dev" | sed 's/^.*@//' | grep '^monolith-[0-9]' | sort -r | tail -n "+$((KEEP + 1))" | while read -r o; do zfs destroy "$dev@$o" && echo "gone $o"; done
            echo "made $name" ;;
        zfs:delete) zfs destroy "$dev@$name" && echo "gone $name" ;;
        *) die "Nothing here can do that ($k)." ;;
    esac
    exit
fi

# ── yours ──
no_way() {
    case "$1" in
        nixos) say "NixOS keeps every version of the system by itself: pick an older one in the boot menu, or sudo nixos-rebuild switch --rollback." ;;
        *) say "The system is on $(root_mount | cut -d' ' -f1), which can't take snapshots: Btrfs and ZFS can." ;;
    esac
}
# (what root's part said: kept in the list, or taken off it)
note() {
    mkdir -p "$(dirname "$state")"; touch "$state"
    while read -r w n; do
        case "$w" in
            made) printf '%s\t%s\t%s\n' "$n" "$(date '+%Y-%m-%d %H:%M')" "$why" >> "$state" ;;
            gone) awk -F '\t' -v n="$n" '$1 != n' "$state" > "$state.new" && mv "$state.new" "$state" ;;
        esac
    done
}
take() {
    k=$(kind); case "$k" in none | nixos) no_way "$k"; return 2 ;; esac
    why=$(printf %s "$1" | tr '\t\n' '  ' | cut -c1-80)
    say "Taking a snapshot of the system ($k)…"
    out=$(root take "monolith-$(date +%Y%m%d-%H%M%S)" "$why") || return 1
    printf '%s\n' "$out" | note
    say "Taken. \`monolith snapshot\` lists them, and goes back to one."
}
case "${1:-list}" in
    kind) kind ;;
    take) take "${2:-Taken by hand}" ;;
    before-update)
        f="${XDG_CONFIG_HOME:-$HOME/.config}/monolith/next.json"
        python3 -c 'import json,sys; sys.exit(0 if (json.load(open(sys.argv[1])).get("updates") or {}).get("snapshot") is True else 1)' "$f" 2>/dev/null || exit 0
        case "$(kind)" in none | nixos) exit 0 ;; esac
        take "Before the update from ${2:-?}" && exit 0
        [ -t 0 ] || exit 0
        yes "No snapshot was taken. Update without one?" || { say "Nothing was updated."; exit 1; } ;;
    list) [ -s "$state" ] && sort -t "$(printf '\t')" -k2,2r -k1,1r "$state"; exit 0 ;;
    delete)
        n="${2:-}"; case "$n" in before-[0-9]*) case "$n" in *[!a-z0-9-]*) die "No such snapshot." ;; esac ;; *) good "$n" || die "usage: monolith snapshot delete NAME" ;; esac
        say "The snapshot $n, taken away for good."; yes "Go on?" || exit 1
        why=""; out=$(root delete "$n") && printf '%s\n' "$out" | note && say "Gone." ;;
    back)
        n="${2:-}"; good "$n" || die "usage: monolith snapshot back NAME   (monolith snapshot: their names)"
        k=$(kind)
        case "$k" in
            none | nixos) no_way "$k"; exit 1 ;;
            zfs) say "ZFS goes back from the outside: start a rescue system (or an older entry of ZFSBootMenu) and run"; say "    zfs rollback -r $(root_mount | cut -d' ' -f2)@$n"; say "Everything on that dataset since then is lost by it. One file alone is under /.zfs/snapshot/$n."; exit 0 ;;
        esac
        out=$(root check "$n") || exit 1
        printf '%s\n' "$out" | grep -q '^stop ' && { printf '%s\n' "$out" | sed -n 's/^stop //p'; exit 1; }
        say "The system goes back to $(awk -F '\t' -v n="$n" '$1 == n { print $2 " (" $3 ")"; f = 1 } END { if (!f) print n }' "$state" 2>/dev/null || echo "$n")."
        say "Programs installed or updated since are as they were then. It counts from the next start."
        printf '%s\n' "$out" | sed -n 's/^note /! /p'
        yes "Go on?" || { say "Nothing has changed."; exit 1; }
        out=$(root back "$n") || exit 1
        b=$(printf '%s\n' "$out" | sed -n 's/^kept \(before-.*\)/\1/p')
        say "Done. Restart the computer to be in it."
        [ -z "$b" ] || say "The system as it is now is kept: \`monolith snapshot delete $b\` takes it away once all is well." ;;
    *) die "usage: monolith snapshot [list | take [WHY] | back NAME | delete NAME]" ;;
esac
