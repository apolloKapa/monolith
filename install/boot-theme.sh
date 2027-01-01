#!/usr/bin/env bash
# `monolith boot-animation`: the animation picked in Settings → Lock & login → Boot animation put in
# place (Plymouth). `monolith boot-animation off`: out again. `disable`: Plymouth shows nothing any
# more, with all of it left in place, and `enable`: it does again (the switch in Settings). Says
# everything it will do; sudo asks your password. A start-up image is made again only by the
# system's own tool.

INSTALL_DIR="$(dirname "$(realpath "${BASH_SOURCE[0]}")")"
die() { printf '\e[31m[ ERROR ]\e[0m %s\n' "$1" >&2; exit 1; }
warn() { printf '\e[33m%s\e[0m\n' "$1"; }
ask() { local a; printf '%s [y/N] ' "$1"; read -r a; case "$a" in y | Y | yes | Yes) return 0 ;; esac; return 1; }

[ "$EUID" -eq 0 ] && die "Run it as your normal user, not root (it asks for sudo itself)."
[ -e /etc/NIXOS ] && die "On NixOS the boot animation is set in your system's configuration: boot.plymouth."
[ "$(uname -s)" = Linux ] || die "The boot animation needs Plymouth, which is for Linux."
[ -e /run/ostree-booted ] && die "This system's own files can't be changed (an image-based system), so its boot animation can't be either."
[ -f "$INSTALL_DIR/modules/boot.sh" ] || die "Monolith's installer files aren't here; run: monolith install"
. "$INSTALL_DIR/modules/boot.sh"
command -v sudo >/dev/null 2>&1 || declare -F sudo >/dev/null || die "Neither sudo nor doas is here."

maker=""
# what makes the image, looked for once root's own files can be read
find_maker() { maker="$(boot_maker)"; }
# what would leave this computer without a start, looked at before anything's touched
signed_check() { local why; why="$(boot_refuse "$maker")"; [ -z "$why" ] || die "$why"; }
# copies of all it changes, first: a step that fails, or Ctrl+C, brings them back
begin() {   # images|menu
    trap stopped INT TERM HUP
    local r=0; boot_begin "$1" || r=$?
    [ $r != 2 ] || die "There isn't enough room in /var/lib for copies of your start-up images, which are kept while this runs. Nothing was changed."
    [ $r = 0 ] || die "Copies of your boot files couldn't be made. Nothing was changed."
}
put_back() {
    trap '' INT TERM HUP
    [ "${BOOT_OPEN:-false}" = true ] || return 0
    echo "Putting everything back as it was..."
    boot_back || { warn "Not all of it could be put back (said above). The copies are in $BOOT_BACK: put them back BEFORE you restart this computer."; exit 1; }
}
undone() { put_back; die "$1"; }
stopped() { trap '' INT TERM HUP; echo; put_back; exit 130; }
trap 'exit 130' INT TERM HUP
# why mkinitcpio ended with an error, when it's a module its settings name and a kernel here hasn't got
no_module() {
    [ "$maker" = mkinitcpio ] || return 0
    local m; m="$(boot_modules_missing | awk '{ print $2 " (not in " $1 ")" }' | paste -sd, - | sed 's/,/, /g')"
    [ -z "$m" ] || printf 'The MODULES line in /etc/mkinitcpio.conf names what this computer doesn'"'"'t have: %s. Take it out there, or put a "?" right behind its name, and run this again. ' "$m"
}
make_image() {
    if [ -z "$maker" ]; then warn "What makes this system's start-up image isn't known for sure here: make it again yourself, then the change shows."; return 0; fi
    # (a module named there that the newer kernels here don't have: an error at the end of every image)
    if [ "$maker" = mkinitcpio ]; then boot_modules_ease || undone "mkinitcpio's settings couldn't be changed. Everything is as it was."; fi
    echo "Making the start-up image again ($maker)..."
    boot_rebuild "$maker" || undone "$(no_module)The start-up image couldn't be made again (said above). Everything is as it was, and this computer starts as before."
    if boot_signed; then
        local left; left="$(boot_signed_again)" || undone "These weren't signed again: $(echo $left). Everything is as it was, and this computer starts as before."
        echo "The new start-up image is signed."
    fi
    boot_image_made || warn "No start-up image here looks newer than before: the one this computer uses may have to be made again by hand, then the change shows."
}
enroll() { [ "$where" = limine ] && $BOOT_CHANGED && warn "If you enrolled the checksum of Limine's menu in Limine yourself, enroll it again BEFORE you restart: limine enroll-config"; return 0; }

# the kernel's options, in words
said_words() {   # on|off
    local do='adds "splash" to the kernel'"'"'s options'
    [ "$1" = off ] && do='adds "plymouth.enable=0" to the kernel'"'"'s options and takes "splash" out'
    [ "$1" = on ] && [ "${dark:-false}" = true ] && do='takes "plymouth.enable=0" out of the kernel'"'"'s options and adds "splash"'
    case "$where" in
        grub) echo "  - $do in /etc/default/grub (a copy is kept) and makes GRUB's menu again" ;;
        grubby) echo "  - $do (grubby)" ;;
        cmdline) echo "  - $do in /etc/kernel/cmdline (a copy is kept)" ;;
        entries) echo "  - $do in the boot menu's entries (copies are kept)" ;;
        limine) echo "  - $do in Limine's menu, $(boot_limine_conf) (a copy is kept), for this system's entries"
            echo "    (if you enrolled that file's checksum in Limine yourself, it has to be enrolled again after this)" ;;
        limine-tool) echo "  - $do in $(boot_limine_sets | tr '\n' ' ')(a copy is kept), and has Limine's menu written again from it" ;;
        refind) echo "  - $do in $BOOT_REFIND (a copy is kept)" ;;
    esac
}
# where the word goes when this can't put it there
by_hand() {   # on|off
    boot_limine_tool || return 0
    local l again; l="$(boot_limine_line "$1")" || return 0; again="$(boot_limine_again)"
    printf '\n  Limine'"'"'s menu here is written by limine-entry-tool, and no kernel options are set for it (it takes the ones this start used).\n  Add this line to /etc/default/limine, then run: sudo %s\n    %s' "$again" "$l"
}
dark=false; boot_is_off && dark=true
BOOT_CHANGED=false; BOOT_AGAIN=false; boot_cut_short && BOOT_AGAIN=true

if [ "$1" = disable ] || { [ "$1" = enable ] && boot_has plymouthd && { $dark || boot_splash_on || [ -d "$BOOT_THEME" ]; }; }; then
    to=off; [ "$1" = enable ] && to=on
    [ $to = on ] || boot_has plymouthd || { echo "Plymouth isn't installed here, so this computer starts without it already."; exit 0; }
    # (cut short last time, by the power say: it's done again, whatever it looks like)
    if ! $BOOT_AGAIN; then
        if [ $to = off ]; then $dark && { echo "Plymouth is off already. If it still showed when you started this computer, it won't the next time."; exit 0; }
        elif ! $dark && { boot_splash_on || [ "$(cat "$BOOT_SAYS" 2>/dev/null)" = on ]; }; then echo "Plymouth is on already."; exit 0; fi
    fi
    if [ $to = off ]; then echo "This turns Plymouth off: this computer starts and shuts down with plain text. Nothing is uninstalled, and your boot animation stays ready."
    else echo "This turns Plymouth on again: it shows when this computer starts and shuts down."; fi
    echo
    # (which boot menu it is, only root can see on some systems)
    sudo -v || die "No password given. Nothing was changed."
    find_maker
    where="$(boot_splash_where)"
    word='"plymouth.enable=0"'; [ $to = on ] && word='"splash"'
    hand="$(by_hand $to)"
    [ -n "$where" ] || [ -z "$hand" ] || die "Nothing was changed.$hand"
    [ -n "$where" ] || die "The boot menu on this computer isn't one Monolith knows, so nothing was changed. By hand: the word $word among the kernel's options does it."
    case "$where" in cmdline | limine-tool) signed_check ;; esac
    echo "What it does:"; said_words $to
    case "$where" in cmdline | limine-tool) [ -n "$maker" ] && echo "  - makes the start-up image again ($maker), which can take a minute" ;; esac
    case "$where" in cmdline | limine-tool) begin images ;; *) begin menu ;; esac
    boot_switch "$where" $to || undone "The boot menu couldn't be changed (or, where it has to be signed, it wasn't signed again). It's as it was before, and this computer starts as before."
    [ "$BOOT_LEFT" = image ] && make_image
    boot_say $to
    boot_end
    echo
    if [ $to = off ]; then printf '\e[32m%s\e[0m\n' "Plymouth is off from the next start on."; echo "On again: the switch in Settings → Lock & login → Boot animation, or monolith boot-animation enable"
    else printf '\e[32m%s\e[0m\n' "Plymouth is on from the next start on."; fi
    enroll
    exit 0
fi
case "${1:-}" in "" | on | enable | off) ;; *) die "monolith boot-animation [off | enable | disable]" ;; esac

if [ "$1" = off ]; then
    [ -d "$BOOT_THEME" ] || { echo "Monolith's boot animation isn't in place here."; exit 0; }
    echo "This takes Monolith's boot animation out and brings back the start you had before it."
    ask "Continue?" || { echo "Nothing was changed."; exit 0; }
    sudo -v || die "No password given. Nothing was changed."
    find_maker; signed_check
    where="$(sudo sed -n 's/^splash //p' "$BOOT_KEEP/added" 2>/dev/null | head -n 1)"
    begin images
    BOOT_SIGN_LATER=true   # (with the image, after this)
    boot_undo || undone "The boot animation couldn't be changed. Everything is as it was."
    make_image
    boot_end
    if [ -n "$BOOT_STAYS" ]; then warn "These couldn't be taken out by themselves: $BOOT_STAYS. They do no harm. Copies of the files as they were: $BOOT_KEEP"; else boot_forget; fi
    if $BOOT_TEXT; then echo "Done. This computer starts with plain text again, as before. Plymouth itself stays installed."
    else echo "Done. Plymouth shows \"$BOOT_WAS\" again, and Plymouth itself stays installed."; fi
    enroll
    $dark && echo "(It's off now, as you set it. On: monolith boot-animation enable)"
    exit 0
fi

bar="${MONOLITH_BAR:-}"
for b in "$HOME/.local/bin/monolith-bar" "$(command -v monolith-bar 2>/dev/null)"; do [ -n "$bar" ] || { [ -x "$b" ] && bar="$b"; }; done
[ -n "$bar" ] || die "Monolith's shell isn't installed for this user."

work="$(mktemp -d)" || die "No room for a temporary folder."
trap 'rm -rf "$work"' EXIT
made="$("$bar" boot-art settled "$work/monolith" 2>"$work/err")" || die "The animation couldn't be made: $(cat "$work/err")"
IFS='|' read -r what size <<< "$made"

need=""; boot_ready || need="$(boot_install_cmd)"
boot_ready || [ -n "$need" ] || die "Plymouth (it shows the animation) isn't installed, and this system's package manager isn't known here. Install Plymouth first, then run this again."

echo "This puts Monolith's boot animation in place: $what, made for $size."
echo
sudo -v || die "No password given. Nothing was changed."
find_maker; signed_check
where=""; { ! $dark && boot_splash_on; } || where="$(boot_splash_where)"
echo "What it does:"
[ -n "$need" ] && echo "  - installs Plymouth, which shows it: $need"
echo "  - copies the animation to $BOOT_THEME and tells Plymouth to use it"
[ "$maker" = mkinitcpio ] && for f in $(boot_modules_files); do echo "  - marks modules newer kernels no longer have as \"only where it's there\" in $f (a copy is kept)"; done
[ "$maker" = mkinitcpio ] && for f in $(boot_hook_files); do echo "  - adds plymouth to HOOKS in $f (a copy is kept)"; done
said_words on
[ -n "$maker" ] && echo "  - makes the start-up image again ($maker), which can take a minute"
ask "Continue?" || { echo "Nothing was changed."; exit 0; }

if [ -n "$need" ]; then
    # shellcheck disable=SC2086
    boot_root $need || die "Plymouth couldn't be installed. Nothing else was changed."
    boot_ready || die "Plymouth is installed, but not the part that runs animations like this (script.so)."
    [ -n "$maker" ] || find_maker
    # (the package may have filled /boot, or brought the tool that makes the image)
    signed_check
fi
begin images
was="$(boot_theme_now)"
# the boot menu first: when it can't be changed it's put back, and the rest goes on with the word left to
# do by hand. (Gentoo's kernel makes GRUB's menu again by itself only when installkernel is told to: here always)
hand=false; BOOT_SIGN_LATER=true
if [ -n "$where" ]; then
    if ! boot_switch "$where" on; then
        warn "The boot menu couldn't be changed by itself."
        put_back; begin images; hand=true; BOOT_CHANGED=false
    elif $BOOT_CHANGED && ! $dark; then boot_added "splash $where"; fi
elif $dark || ! boot_splash_on; then hand=true; fi
sudo mkdir -p "$BOOT_KEEP" "$BOOT_THEMES" || undone "No folder could be made in /var/lib/monolith."
[ -n "$was" ] && [ "$was" != monolith ] && printf '%s\n' "$was" | sudo tee "$BOOT_KEEP/theme" >/dev/null
sudo rm -rf "$BOOT_THEME.new" && sudo cp -r "$work/monolith" "$BOOT_THEME.new" && sudo chown -R 0:0 "$BOOT_THEME.new" && sudo chmod -R u=rwX,go=rX "$BOOT_THEME.new" \
    && sudo rm -rf "$BOOT_THEME" && sudo mv "$BOOT_THEME.new" "$BOOT_THEME" || undone "The animation couldn't be copied to $BOOT_THEME. Everything is as it was."
boot_theme_set monolith || undone "Plymouth couldn't be told to use it. Everything is as it was."
hooks=""
if [ "$maker" = mkinitcpio ]; then
    boot_hook_add || undone "The hook couldn't be added for mkinitcpio. Everything is as it was."
    hooks="$(boot_hook_left)"
fi
make_image
$hand || boot_say on
boot_end

echo
printf '\e[32m%s\e[0m\n' "The boot animation is in place: $what. It shows the next time this computer starts, and when it shuts down."
[ -z "$hooks" ] || warn "One thing is left: mkinitcpio makes the image without Plymouth. Add \"plymouth\" to HOOKS, right after \"systemd\" or \"udev\", in: $(echo $hooks). Then: sudo mkinitcpio -P"
if $hand; then
    warn "One thing is left: add the word \"splash\" to the kernel's options in your boot menu. Without it Plymouth shows nothing.$(by_hand on)"
fi
enroll
echo "Another one: Settings → Lock & login → Boot animation. Out again: monolith boot-animation off"
