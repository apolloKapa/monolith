#!/usr/bin/env bash
# The boot animation (Plymouth): what `monolith boot-animation` and the uninstaller share.
# Everything here is about this computer's start: a file is changed only with a copy kept, and an
# image the computer starts from is made only by the system's own tool for it.

BOOT_THEMES=/usr/share/plymouth/themes
BOOT_THEME="$BOOT_THEMES/monolith"
BOOT_KEEP=/var/lib/monolith/boot        # what was there before: the theme's name, copies of files
BOOT_ETC="${BOOT_ETC:-/etc}"
BOOT_PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
command -v sudo >/dev/null 2>&1 || { command -v doas >/dev/null 2>&1 && sudo() { [ "$1" = -v ] && { doas true; return; }; [ "$1" = -n ] && shift; doas "$@"; }; }

# (root's programs, whatever your PATH has; and your own wrappers of them in /usr/local first)
boot_root() { sudo env PATH="$BOOT_PATH" "$@"; }
boot_has() { PATH="$BOOT_PATH:$PATH" command -v "$1" >/dev/null 2>&1; }

boot_plugin() {   # the folder with Plymouth's parts
    local d; d="$(PATH="$BOOT_PATH:$PATH" plymouth --get-splash-plugin-path 2>/dev/null)"
    [ -n "$d" ] && [ -d "$d" ] && { printf '%s' "${d%/}"; return; }
    for d in /usr/lib/plymouth /usr/lib64/plymouth /usr/lib/*-linux-gnu/plymouth; do [ -d "$d" ] && { printf '%s' "$d"; return; }; done
}
boot_ready() { boot_has plymouthd && [ -f "$(boot_plugin)/script.so" ]; }

# the packages that bring it, by the package manager here; none: not known. (Said and asked
# before anything is done, so it doesn't ask again; emerge does: it may want your USE flags changed)
boot_install_cmd() {
    if boot_has pacman; then echo "pacman -S --needed --noconfirm plymouth"
    elif boot_has apt-get; then echo "apt-get install -y plymouth plymouth-themes"
    elif boot_has dnf; then echo "dnf install -y plymouth plymouth-plugin-script plymouth-scripts"
    elif boot_has zypper; then echo "zypper --non-interactive install plymouth plymouth-plugin-script plymouth-scripts plymouth-dracut"
    elif boot_has xbps-install; then echo "xbps-install -Sy plymouth"
    # (OpenRC's part of it is in Gentoo's testing branch only: on a stable system emerge shows the
    # one keyword it needs and goes on when you say yes, instead of stopping at "masked")
    elif boot_has emerge; then if [ -d /run/systemd/system ]; then echo "emerge --ask --noreplace sys-boot/plymouth"; else echo "emerge --ask --autounmask=y --autounmask-continue=y --noreplace sys-boot/plymouth sys-boot/plymouth-openrc-plugin"; fi
    elif boot_has apk; then echo "apk add plymouth"
    fi
}

# what makes the image the computer starts from. "" when that isn't known: then none is made here
boot_maker() {
    local -a have=(); local by t
    if boot_has emerge && boot_gentoo_kernel >/dev/null; then echo gentoo; return; fi
    # (openSUSE with systemd-boot, or GRUB's newer way: this tool puts the images where the menu finds them)
    if boot_has sdbootutil && boot_root sdbootutil is-installed >/dev/null 2>&1; then echo sdbootutil; return; fi
    boot_has mkinitcpio && compgen -G "$BOOT_ETC/mkinitcpio.d/*.preset" >/dev/null && have+=(mkinitcpio)
    if boot_has dracut-rebuild; then have+=(dracut-rebuild); elif boot_has dracut; then have+=(dracut); fi
    boot_has update-initramfs && have+=(initramfs-tools)
    by=""; for t in booster genkernel ugrd mkinitfs tinyramfs bliss-initramfs; do boot_has $t && by=more; done
    if [ ${#have[@]} = 1 ] && [ -z "$by" ]; then echo "${have[0]}"; return; fi
    # (more than one tool here: the one that made the image running now. The other's would be an image
    # without what this computer needs to start, over the one that works)
    if [ ${#have[@]} -gt 0 ]; then
        by="$(boot_made_by "$(boot_image_now)")"
        # (Debian and Ubuntu with dracut: its own update-initramfs knows what the image is called there)
        if [ "$by" = dracut ] && boot_has update-initramfs; then
            grep -qs dracut "$(PATH="$BOOT_PATH:$PATH" command -v update-initramfs)" && by=initramfs-tools || by=""
        fi
        for t in "${have[@]}"; do [ -n "$by" ] && [ "${t%-rebuild}" = "$by" ] && { echo "$t"; return; }; done
        return 0
    fi
    # (nothing known makes the image, but Limine's tool is here: it writes its menu at least)
    if [ -z "$(for t in booster genkernel ugrd mkinitfs tinyramfs bliss-initramfs; do boot_has $t && echo $t; done)" ] && boot_limine_makes; then echo limine; fi
}
# every start-up image there is (its real file, once)
boot_images() {
    boot_root sh -c 'for f in /boot/initramfs* /boot/initrd* /boot/*/*/initramfs* /boot/*/*/initrd* /efi/*/*/initramfs* /efi/*/*/initrd* /boot/efi/*/*/initramfs* /boot/efi/*/*/initrd* \
        /boot/EFI/Linux/*.efi /efi/EFI/Linux/*.efi /boot/efi/EFI/Linux/*.efi; do [ -f "$f" ] || continue; case "$f" in *.sig | *.monolith-new) continue ;; esac; readlink -f "$f"; done' 2>/dev/null | awk '!seen[$0]++'
}
# the one this start used: by what the boot menu told the kernel, else by the kernel's name
boot_image_now() {
    local v k w; v="${BOOT_UNAME:-$(uname -r)}"; k=""
    local -a try=()
    for w in $(cat "${BOOT_PROC:-/proc/cmdline}" 2>/dev/null); do
        case "$w" in
            initrd=*) w="${w#initrd=}"; w="${w//\\//}"; case "$w" in *ucode*) ;; *) try+=("/boot/${w#/}" "/efi/${w#/}" "/boot/efi/${w#/}") ;; esac ;;
            BOOT_IMAGE=*) k="${w##*/}"; k="${k#*)}"; case "$k" in vmlinuz-*) k="${k#vmlinuz-}" ;; *) k="" ;; esac ;;
        esac
    done
    [ -n "$k" ] || k="$(cat "/usr/lib/modules/$v/pkgbase" 2>/dev/null)"
    for w in "$k" "$v"; do [ -n "$w" ] && try+=("/boot/initramfs-$w.img" "/boot/initrd.img-$w" "/boot/initrd-$w" "/boot/initrd-$w.img"); done
    [ ${#try[@]} -gt 0 ] || return 0
    boot_root sh -c 'for f; do [ -f "$f" ] && { echo "$f"; exit; }; done' _ "${try[@]}" 2>/dev/null
}
boot_made_by() {   # IMAGE -> mkinitcpio, dracut, initramfs-tools or nothing
    [ -n "$1" ] || return 0
    local t l
    for t in lsinitrd lsinitcpio lsinitramfs; do
        boot_has $t || continue
        l="$(boot_root $t "$1" 2>/dev/null)"
        case "$l" in
            *lib/dracut/* | *dracut-cmdline* | *"dracut modules:"*) echo dracut; return ;;
            *buildconfig*) echo mkinitcpio; return ;;
            *scripts/init-top/ORDER*) echo initramfs-tools; return ;;
        esac
    done
}
# (Gentoo's own kernels are put in /boot by installkernel, with whatever hooks you have there: a
# signature, a menu made again. So by the kernel's package, never by dracut alone)
boot_gentoo_kernel() {
    # (the package's version as the kernel says it: 7.3.11_p1 runs as "7.3.11-p1-gentoo-dist". With
    # 7.3.11 installed beside it, the longest one that fits is the one that runs)
    local k n v best="" len=0; v="${BOOT_UNAME:-$(uname -r)}"
    for k in "${BOOT_PKGDB:-/var/db/pkg}"/sys-kernel/gentoo-kernel{,-bin}-[0-9]*; do
        [ -d "$k" ] || continue
        n="$(basename "$k" | sed 's/^gentoo-kernel\(-bin\)\{0,1\}-//; s/-r[0-9]*$//; s/_/-/g')"
        case "$v" in "$n" | "$n"-*) [ ${#n} -gt $len ] && { len=${#n}; best="=sys-kernel/$(basename "$k")"; } ;; esac
    done
    [ -n "$best" ] && echo "$best"
}
# a GRUB that checks signatures starts nothing that isn't signed again
boot_signed() { boot_root sh -c 'for f in /boot/*.sig /boot/grub/*.sig /boot/grub2/*.sig; do [ -e "$f" ] && exit 0; done; exit 1' 2>/dev/null; }
boot_sign_hook() { grep -rqsiE 'gpg|\.sig' "$BOOT_ETC/kernel/postinst.d" "$BOOT_ETC/kernel/install.d" 2>/dev/null; }
# images whose signature is older than they are (none: all good)
boot_unsigned() { boot_root sh -c 'for f in /boot/*.sig /boot/grub/grub.cfg.sig /boot/grub2/grub.cfg.sig; do [ -e "$f" ] || continue; i="${f%.sig}"; [ -e "$i" ] && [ "$i" -nt "$f" ] && echo "$i"; done' 2>/dev/null; }

# Secure Boot starts only signed files: do one-file images get their signature from the tool that makes them?
boot_secure() { [ "$(od -An -tx1 -j4 -N1 "$BOOT_EFI/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c" 2>/dev/null | tr -d ' \n')" = 01 ]; }
boot_ukis() { boot_root sh -c 'for f in /boot/EFI/Linux/*.efi /efi/EFI/Linux/*.efi /boot/efi/EFI/Linux/*.efi; do [ -f "$f" ] && exit 0; done; exit 1' 2>/dev/null; }
boot_ukis_signed() {   # MAKER
    local f
    case "$1" in
        dracut | dracut-rebuild) grep -rqsE '^[[:space:]]*uefi_secureboot_key=' "$BOOT_ETC/dracut.conf" "$BOOT_ETC/dracut.conf.d" /usr/lib/dracut/dracut.conf.d ;;
        mkinitcpio) for f in /usr/lib/initcpio/post/* "$BOOT_ETC"/initcpio/post/*; do [ -f "$f" ] && [ -x "$f" ] && grep -qsiE 'sbctl|sbsign|ukify' "$f" && return 0; done
            grep -qsE '^[[:space:]]*SecureBootPrivateKey=' "$BOOT_ETC/kernel/uki.conf" ;;
        *) return 0 ;;   # (the kernel's own way in, with whatever signs there)
    esac
}
# Limine's menu kept by hand can hold a checksum of the image: with another image it stops there
boot_limine_sums() { boot_root cat "$1" 2>/dev/null | grep -qiE '^[[:space:]]*(module_path|kernel_path|path)[[:space:]]*[:=].*(init|\.efi).*#[0-9a-f]{64,}[[:space:]]*$'; }
# where the images are, what's free there: one line for each place that hasn't room to make them again
# (an image grows by Plymouth and the graphics driver, and is made beside the old one)
boot_room() {   # MAKER
    # (Gentoo makes the kernel you run again, and only that one: its kernel and image, beside the ones there.
    # Counted with every old kernel's image it asked for 660 MB on a /boot with ten of them)
    if [ "${1:-}" = gentoo ]; then
        boot_image_now | head -n 1 | boot_root sh -c 'IFS= read -r f || exit 0; [ -f "$f" ] || exit 0
            need=40; for x in "$f" "${f%/*}/vmlinuz-$1"; do [ -f "$x" ] && need=$((need + $(wc -c < "$x") / 1048576 + 1)); done
            df -Pm "$f" | awk -v need="$need" "NR == 2 && \$4 < need { print \$NF \" has only \" \$4 \" MB free, and making the start-up image there needs up to \" need \" MB. Old kernels you no longer use may be taking it up\" }"' _ "${BOOT_UNAME:-$(uname -r)}"
        return
    fi
    { echo /boot; boot_images; } | boot_root sh -c 'while IFS= read -r f; do df -Pm "$f" 2>/dev/null | awk -v f="$f" "NR == 2 { print \$NF, \$4, (f == \"/boot\" ? 0 : 1) }"; done' \
        | awk '{ fr[$1] = $2; n[$1] += $3 } END { for (m in fr) { need = 100 + (n[m] > 1 ? 40 * (n[m] - 1) : 0); if (fr[m] < need) print m " has only " fr[m] " MB free, and making the start-up image" (n[m] > 1 ? "s" : "") " there needs up to " need " MB" } }'
}

# why no start-up image may be made here: this computer wouldn't start from it. Nothing: it may
boot_refuse() {   # MAKER
    local f
    if boot_signed && ! { [ "$1" = gentoo ] && boot_sign_hook; }; then
        echo "The boot menu on this computer starts only signed files, and nothing here signs a new start-up image by itself. It would not start any more, so nothing was changed."; return
    fi
    [ -n "$1" ] || return 0
    if boot_secure && boot_ukis && ! boot_limine_makes && ! boot_ukis_signed "$1"; then
        echo "Secure Boot is on, and $1 isn't set to sign the start-up image it makes. This computer would not start any more, so nothing was changed."; return
    fi
    f="$(boot_limine_conf)"
    if [ -n "$f" ] && ! boot_limine_makes && ! grep -qs 'BOOT_IMAGE=' "${BOOT_PROC:-/proc/cmdline}" && boot_limine_here "$(boot_loader_now)" "$f" && boot_limine_sums "$f"; then
        echo "Limine's menu ($f) holds a checksum of the start-up image, and a new one would be refused. Nothing was changed. Take the \"#...\" off the end of its path there first, then run this again."; return
    fi
    f="$(boot_room "$1")"; [ -z "$f" ] || echo "$f. Nothing was changed."
}

# ── all of it, or nothing: copies of whatever is about to change, put back when a step fails or is stopped ──
BOOT_BACK="${BOOT_BACK:-/var/lib/monolith/boot-undo}"
boot_undo_files() {   # images|menu
    if [ "$1" = images ]; then
        boot_images
        boot_signed && boot_root sh -c 'for f in /boot/vmlinuz* /boot/kernel-*; do [ -f "$f" ] && case "$f" in *.sig) ;; *) readlink -f "$f" ;; esac; done' 2>/dev/null
    fi
    boot_root sh -c 'e="$1"; r="$2"; for f in /boot/grub/grub.cfg /boot/grub2/grub.cfg /boot/loader/entries/*.conf /efi/loader/entries/*.conf /boot/efi/loader/entries/*.conf "$r" \
            "$e/default/grub" "$e/kernel/cmdline" "$e/mkinitcpio.conf" "$e"/mkinitcpio.conf.d/*.conf "$e/limine-entry-tool.conf" "$e"/limine-entry-tool.d/*.conf "$e/default/limine"; do [ -f "$f" ] && readlink -f "$f"; done
        find /boot -name "*.sig" -type f 2>/dev/null' _ "$BOOT_ETC" "$BOOT_REFIND" 2>/dev/null
    boot_limine_confs
    [ "$1" = images ] && boot_has mkinitcpio && boot_hook_configs
    # (these may not be there yet: then they go again)
    printf '%s\n' "$BOOT_ETC/plymouth/plymouthd.conf" "$BOOT_KEEP/theme" "$BOOT_KEEP/added" "$BOOT_SAYS"
}
boot_begin() {   # images|menu. 2: no room for the copies
    sudo mkdir -p "$BOOT_KEEP" || return 1
    BOOT_WAS_THEME="$(boot_theme_now)"
    boot_undo_files "$1" | awk 'NF && !seen[$0]++' | boot_root sh -c '
        u="$1"; t="$2"; umask 077
        # (left from a time that was cut short, or that could not put them back: they may be the only good
        # ones, and what is there now is copied next. They were deleted here)
        if [ -f "$u/list" ]; then k="$u-$(date +%Y%m%d-%H%M%S)"; mv "$u" "$k" || exit 1
            echo "The last time this did not come to its end. The copies of your start-up files from before it are kept in $k until a new start-up image is made." >&2; fi
        rm -rf "$u"; mkdir -p "$u" || exit 1
        cat > "$u/files"; mb=0
        while IFS= read -r f; do [ -f "$f" ] && mb=$((mb + $(wc -c < "$f") / 1048576 + 1)); done < "$u/files"
        free="$(df -Pm "$u" | awk "NR == 2 { print \$4 }")"; [ -z "$free" ] || [ "$free" -gt $((mb + 50)) ] || { rm -rf "$u"; exit 2; }
        n=0; while IFS= read -r f; do n=$((n + 1))
            if [ -f "$f" ]; then cp -p "$f" "$u/$n" || exit 1; echo "$n $f"; else echo "- $f"; fi
        done < "$u/files" > "$u/new" || exit 1
        if [ -d "$t" ]; then cp -Rp "$t" "$u/theme" || exit 1; fi
        touch "$u/stamp"; sync; mv "$u/new" "$u/list"' _ "$BOOT_BACK" "$BOOT_THEME" || { local r=$?; sudo rm -rf "$BOOT_BACK"; return $r; }
    BOOT_OPEN=true
}
# done. (copies kept from a time before that was cut short: gone too, once there's a new image)
boot_end() { BOOT_OPEN=false; if boot_image_made; then boot_root sh -c 'rm -rf "$1"-[0-9]*' _ "$BOOT_BACK"; fi; sudo rm -rf "$BOOT_BACK"; }
boot_cut_short() { local d; for d in "$BOOT_BACK" "$BOOT_BACK"-[0-9]*; do [ -d "$d" ] && return 0; done; return 1; }   # the last time never came to its end (the power went, say)
# everything as it was. "boot": only what this computer starts from
boot_back() {
    [ "${BOOT_OPEN:-false}" = true ] || return 0
    local ok=true
    boot_root sh -c '
        u="$1"; bad=0; [ -f "$u/list" ] || exit 1
        same() { if command -v cmp >/dev/null 2>&1; then cmp -s "$1" "$2"; else [ -f "$2" ] && [ "$(cksum < "$1")" = "$(cksum < "$2")" ]; fi; }
        while IFS= read -r l; do n="${l%% *}"; f="${l#* }"
            [ "$2" != boot ] || case "$f" in /boot/* | /efi/* | /limine*) ;; *) continue ;; esac
            if [ "$n" = - ]; then rm -f "$f"; continue; fi
            if same "$u/$n" "$f"; then touch -r "$u/$n" "$f"; continue; fi
            # (beside it first. No room for both: over the one that is no good)
            cp -p "$u/$n" "$f.monolith-new" 2>/dev/null && same "$u/$n" "$f.monolith-new" && mv -f "$f.monolith-new" "$f" && continue
            rm -f "$f.monolith-new"; cat "$u/$n" > "$f"; touch -r "$u/$n" "$f"; same "$u/$n" "$f" || { bad=1; echo "Not put back: $f (its copy: $u/$n)" >&2; }
        done < "$u/list"
        sync; exit $bad' _ "$BOOT_BACK" "${1:-}" || ok=false
    if [ "${1:-}" != boot ]; then
        sudo rm -rf "$BOOT_THEME"
        if sudo test -d "$BOOT_BACK/theme"; then sudo cp -Rp "$BOOT_BACK/theme" "$BOOT_THEME" || ok=false
        elif boot_debian_way; then
            [ -n "$BOOT_WAS_THEME" ] && [ -d "$BOOT_THEMES/$BOOT_WAS_THEME" ] && boot_root update-alternatives --quiet --set default.plymouth "$BOOT_THEMES/$BOOT_WAS_THEME/$BOOT_WAS_THEME.plymouth" 2>/dev/null
            boot_root update-alternatives --quiet --remove default.plymouth "$BOOT_THEME/monolith.plymouth" 2>/dev/null
        fi
    fi
    # (the copies stay when one couldn't be put back)
    if $ok; then BOOT_OPEN=false; sudo rm -rf "$BOOT_BACK"; else BOOT_OPEN=false; return 1; fi
}
# what was signed is signed again: nothing without its signature, none older than its file, none left from before
boot_signed_again() {
    local left
    left="$(boot_root sh -c '
        u="$1"; while IFS= read -r l; do n="${l%% *}"; s="${l#* }"; case "$s" in *.sig) ;; *) continue ;; esac; [ "$n" != - ] || continue
            f="${s%.sig}"; [ -e "$f" ] || continue
            if [ ! -s "$s" ] || [ "$f" -nt "$s" ]; then echo "$f"; continue; fi
            while IFS= read -r k; do [ "${k#* }" = "$f" ] && ! cksum < "$u/${k%% *}" | grep -qxF -- "$(cksum < "$f")" && [ "$(cksum < "$u/$n")" = "$(cksum < "$s")" ] && echo "$f"; done < "$u/list"
        done < "$u/list"' _ "$BOOT_BACK" 2>/dev/null; boot_unsigned)"
    [ -z "$left" ] || { printf '%s\n' "$left" | awk '!seen[$0]++'; return 1; }
}
# was any start-up image really made since the copies were taken?
boot_image_made() { boot_images | boot_root sh -c 'while IFS= read -r f; do [ -n "$(find "$f" -cnewer "$1" 2>/dev/null)" ] && exit 0; done; exit 1' _ "$BOOT_BACK/stamp"; }

# what was added here, so that "off" takes out that and no more
boot_added() { sudo grep -qxsF -- "$1" "$BOOT_KEEP/added" || printf '%s\n' "$1" | sudo tee -a "$BOOT_KEEP/added" >/dev/null; }

boot_keep_copy() {   # FILE: a copy of it as it was, once
    local to="$BOOT_KEEP/$(printf '%s' "$1" | tr / _)"
    sudo mkdir -p "$BOOT_KEEP" && { sudo test -e "$to" || sudo cp -p "$1" "$to"; }
}
boot_write() {   # FILE < its new text: put there whole, or not at all
    local f t n; n="$(cat; echo .)"; n="${n%.}"; [ -n "$n" ] || return 1
    # (a link stays one: what it points to is changed. The new file starts as a copy, for its owner and rights)
    f="$(boot_root readlink -f "$1")"; [ -n "$f" ] || return 1; t="$f.monolith-new"
    if sudo cp -p "$f" "$t" && printf '%s' "$n" | sudo tee "$t" >/dev/null && [ "$(sudo cat "$t"; echo .)" = "$n." ]; then sync; sudo mv -f "$t" "$f" && return 0; fi
    sudo rm -f "$t"; return 1
}

# ── "splash" among the kernel's options: without it Plymouth shows nothing ──
boot_splash_on() { grep -qwE 'splash|rhgb|splash=silent' "${BOOT_PROC:-/proc/cmdline}" 2>/dev/null; }
boot_splash_where() {   # grub, grubby, cmdline, entries, limine, limine-tool, refind, or nothing
    local now lim grub=false
    # (GRUB leaves its mark on what it starts, whatever menu came before it: without it, its settings
    # here are only left over, unless nothing else is found)
    [ -f "$BOOT_ETC/default/grub" ] && grep -qs 'BOOT_IMAGE=' "${BOOT_PROC:-/proc/cmdline}" && grub=true
    if ! $grub; then
        now="$(boot_loader_now)"; lim="$(boot_limine_conf)"
        if [ -n "$lim" ] && boot_limine_here "$now" "$lim"; then
            # (with limine-entry-tool the menu is written from its settings, and by hand it would
            # be written over: the settings are changed. None there: it goes by /etc/kernel/cmdline)
            if ! boot_limine_tool; then echo limine
            elif [ -n "$(boot_limine_sets)" ]; then echo limine-tool
            elif [ -f "$BOOT_ETC/kernel/cmdline" ]; then echo cmdline; fi
            return
        fi
        if boot_root test -f "$BOOT_REFIND" && boot_refind_here "$now"; then echo refind; return; fi
    fi
    if ! $grub; then
        [ -f "$BOOT_ETC/kernel/cmdline" ] && { echo cmdline; return; }
        boot_entries_there && { echo entries; return; }
        [ "$now" != systemd-boot ] || return 0
    fi
    [ -f "$BOOT_ETC/default/grub" ] && { { boot_has grubby && [ -d /boot/loader/entries ] && echo grubby; } || echo grub; return; }
}
# ── which boot menu this start came from ──
BOOT_EFI="${BOOT_EFI:-/sys/firmware/efi/efivars}"
boot_loader_now() {   # limine, refind, grub, systemd-boot or nothing: by the name of the entry the firmware started
    local g=8be4df61-93ca-11d2-aa0d-00e098032b8c b t
    b="$(od -An -tx1 -j4 -N2 "$BOOT_EFI/BootCurrent-$g" 2>/dev/null)" || return 0
    # shellcheck disable=SC2086
    set -- $b; [ $# = 2 ] || return 0
    t="$(tr -d '\0' < "$BOOT_EFI/Boot${2^^}${1^^}-$g" 2>/dev/null | tr 'A-Z' 'a-z')"
    case "$t" in *limine*) echo limine ;; *refind*) echo refind ;; *grub*) echo grub ;; *systemd* | *"linux boot manager"*) echo systemd-boot ;; esac
}
# (lines of kernel options without the two words this changes: a menu already changed, not yet
# started from, is still known for the one this start came from)
boot_plain() { awk -v no="$BOOT_NO" '{ o = ""; for (i = 1; i <= NF; i++) if ($i != "splash" && $i != no) o = o (o == "" ? "" : " ") $i; print o }'; }
boot_proc_line() { tr -s ' \t\n' '   ' < "${BOOT_PROC:-/proc/cmdline}" 2>/dev/null | boot_plain; }
boot_entries_there() { boot_root sh -c 'for f in /boot/loader/entries/*.conf /efi/loader/entries/*.conf /boot/efi/loader/entries/*.conf; do grep -q "^options" "$f" 2>/dev/null && exit 0; done; exit 1'; }

# ── Limine ──
# every limine.conf there is (limine.cfg: Limine before 8), in the order Limine looks for it
boot_limine_confs() {
    boot_root sh -c 'for d in /boot /efi /boot/efi /limine ""; do for p in /EFI/limine /EFI/BOOT /boot/limine /boot /limine ""; do for n in limine.conf limine.cfg; do
        [ -f "$d$p/$n" ] && echo "$d$p/$n"; done; done; done' 2>/dev/null | awk '!seen[$0]++'
}
# the kernel options in it, one entry a line (its text on stdin)
boot_limine_lines() { awk 'tolower($0) ~ /^[ \t]*(kernel_)?cmdline[ \t]*[:=]/ { sub(/^[^:=]*[:=][ \t]*/, ""); gsub(/[ \t]+/, " "); sub(/ $/, ""); print }'; }
# the one this start was read from: the one that holds the options running now, else the first
boot_limine_conf() {
    local f first="" now; now="$(boot_proc_line)"
    while IFS= read -r f <&3; do
        [ -n "$first" ] || first="$f"
        [ -n "$now" ] && boot_root cat "$f" | boot_limine_lines | boot_plain | grep -qxF -- "$now" && { echo "$f"; return; }
    done 3< <(boot_limine_confs)
    [ -n "$first" ] && echo "$first"
}
boot_limine_here() {   # what the firmware said, the file: did Limine start this system?
    case "$1" in limine) return 0 ;; grub | systemd-boot | refind) return 1 ;; esac
    # (the firmware doesn't say: an old BIOS, or its "fallback" entry)
    local now; now="$(boot_proc_line)"
    [ -n "$now" ] && boot_root cat "$2" | boot_limine_lines | boot_plain | grep -qxF -- "$now" && return 0
    [ ! -f "$BOOT_ETC/default/grub" ] && ! boot_entries_there
}
# limine-entry-tool (CachyOS, Omarchy, Arch with limine-mkinitcpio-hook): it writes Limine's menu
boot_limine_tool() { boot_has limine-entry-tool && [ -n "$(boot_limine_again)" ]; }
# what writes its menu again (and makes the start-up image, each for its own maker)
boot_limine_again() { local c; for c in limine-mkinitcpio limine-dracut limine-update; do boot_has $c && { echo $c; return; }; done; }
# does it make the start-up image too? (Not when GRUB started this system: its mark is on the options)
boot_limine_makes() { boot_limine_tool && ! grep -qs 'BOOT_IMAGE=' "${BOOT_PROC:-/proc/cmdline}"; }
# no kernel options are set for the tool (it takes the ones this start used): the line that sets them
boot_limine_line() {   # on|off
    local now; now="$(boot_proc_line)"; [ -n "$now" ] || return 1
    if [ "$1" = off ]; then printf 'KERNEL_CMDLINE[default]="%s %s"\n' "$now" "$BOOT_NO"; else printf 'KERNEL_CMDLINE[default]="%s splash"\n' "$now"; fi
}
# (no backslashes in these: awk is handed them as they are)
BOOT_LT='^[[:space:]]*KERNEL_CMDLINE[[][^]]*[]][[:space:]]*[+]?='
BOOT_LT_NOT='^[[:space:]]*KERNEL_CMDLINE[[]["'"'"']?fallback'
# its settings files that give kernel options, the one read first first (the last one wins)
boot_limine_sets() {
    local f; for f in "$BOOT_ETC"/limine-entry-tool.conf "$BOOT_ETC"/limine-entry-tool.d/*.conf "$BOOT_ETC"/default/limine; do
        [ -f "$f" ] && grep -E "$BOOT_LT" "$f" 2>/dev/null | grep -qvE "$BOOT_LT_NOT" && echo "$f"
    done
}
# the kernels it gives options for in a file ("default" for all the others), not the fallback ones
boot_limine_keys() { awk -v on="$BOOT_LT" -v not="$BOOT_LT_NOT" '$0 ~ on && $0 !~ not { k = $0; sub(/^[^[]*\[/, "", k); sub(/\].*$/, "", k); gsub(/["'"'"' \t]/, "", k); if (!s[k]++) print k }' "$1"; }
# a settings file with a word on the last line of each of those kernels (its text on stdin)
boot_limine_add() {   # WORD, "KERNEL KERNEL…"
    awk -v w="$1" -v keys=" $2 " -v on="$BOOT_LT" -v not="$BOOT_LT_NOT" -v sq="'" '
        { l[NR] = $0 }
        $0 ~ on && $0 !~ not { k = $0; sub(/^[^[]*\[/, "", k); sub(/\].*$/, "", k); gsub(/["'"'"' \t]/, "", k); if (index(keys, " " k " ")) last[k] = NR }
        END { for (k in last) at[last[k]] = 1
            for (i = 1; i <= NR; i++) { s = l[i]
                if (i in at) { p = index(s, "="); head = substr(s, 1, p); v = substr(s, p + 1); q = v; sub(/^[ \t]+/, "", q); q = substr(q, 1, 1)
                    if (q == "\"" || q == sq) {   # inside its quotes, before the last one (a comment may follow it)
                        a = index(v, q); e = 0; for (j = length(v); j > a; j--) if (substr(v, j, 1) == q) { e = j; break }
                        if (e) { in_ = substr(v, a + 1, e - a - 1); sub(/[ \t]+$/, "", in_); v = substr(v, 1, a) in_ (in_ == "" ? "" : " ") w substr(v, e) }
                        else { sub(/[ \t]+$/, "", v); v = v " " w }   # (the value goes on over the next lines)
                    } else {   # no quotes: before a comment, if one follows
                        c = match(v, /[ \t]+#/); tail = ""; if (c) { tail = substr(v, c); v = substr(v, 1, c - 1) }
                        sub(/[ \t]+$/, "", v); t2 = v; sub(/^[ \t]+/, "", t2); v = v (t2 == "" ? "" : " ") w tail }
                    s = head v }
                print s } }'
}
# Limine's own menu with the kernel options changed (its text on stdin). Only this system's
# entries: ones that start Linux (protocol: linux), not another system's (another root=), not a
# fallback or rescue one. 3: none was found
boot_limine_text() {   # on|off|out, this system's root= word
    awk -v to="$1" -v root="$2" -v no="$BOOT_NO" '
        function drop(v, w,   r, a, b) { v = " " v " "; r = w; gsub(/\./, "[.]", r)
            while (match(v, "[ \t]" r "[ \t]")) { a = substr(v, 1, RSTART); b = substr(v, RSTART + RLENGTH); sub(/[ \t]+$/, " ", a); v = a b }
            sub(/^ /, "", v); sub(/ $/, "", v); return v }
        function has(v, w) { return index(" " v " ", " " w " ") > 0 }
        { l[NR] = $0; low = tolower($0)
          if ($0 ~ /^[ \t]*[\/:]/) { n++; if (low ~ /fallback|rescue|recovery|snapshot/) skip[n] = 1 }
          else if (low ~ /^[ \t]*[a-z_]*path[ \t]*[:=]/ && low ~ /fallback|rescue/) skip[n] = 1
          else if (low ~ /^[ \t]*protocol[ \t]*[:=]/) { v = low; sub(/^[^:=]*[:=]/, "", v); gsub(/[ \t]/, "", v); proto[n] = v }
          ent[NR] = n
          if (low ~ /^[ \t]*(kernel_)?cmdline[ \t]*[:=]/) { opt[NR] = 1; v = $0; sub(/^[^:=]*[:=]/, "", v)
              if (root != "" && v ~ /(^|[ \t])root=/ && !has(v, root)) skip[n] = 1 } }
        END { for (i = 1; i <= NR; i++) { s = l[i]
                if (opt[i] && !skip[ent[i]] && proto[ent[i]] == "linux") { p = match(s, /[:=][ \t]*/); head = substr(s, 1, p + RLENGTH - 1); v = substr(s, p + RLENGTH)
                    if (to != "out") v = drop(v, no)
                    if (to != "on") v = drop(v, "splash")
                    w = to == "off" ? no : to == "on" ? "splash" : ""
                    if (w != "" && !has(v, w)) v = v (v == "" ? "" : " ") w
                    s = head v; done++ }
                # (a word kept in a macro of the file: taken out there too)
                else if (to == "off" && s ~ /^[ \t]*\$\{[A-Za-z0-9_]+\}[ \t]*=/) { p = index(s, "="); s = substr(s, 1, p) drop(substr(s, p + 1), "splash") }
                print s }
            if (!done) exit 3 }'
}
boot_root_word() { tr ' ' '\n' < "${BOOT_PROC:-/proc/cmdline}" 2>/dev/null | grep -m1 '^root='; }

# ── rEFInd starting the kernel itself: the first line of refind_linux.conf is what it uses ──
BOOT_REFIND="${BOOT_REFIND:-/boot/refind_linux.conf}"
boot_refind_here() {   # what the firmware said
    case "$1" in refind) return 0 ;; limine | grub | systemd-boot) return 1 ;; esac
    [ ! -f "$BOOT_ETC/default/grub" ] && [ ! -f "$BOOT_ETC/kernel/cmdline" ] && ! boot_entries_there
}
boot_refind_text() {   # on|off, the file on stdin. 3: no line with options in it
    awk -v to="$1" -v no="$BOOT_NO" '
        function drop(v, w,   r, a, b) { v = " " v " "; r = w; gsub(/\./, "[.]", r)
            while (match(v, "[ \t]" r "[ \t]")) { a = substr(v, 1, RSTART); b = substr(v, RSTART + RLENGTH); sub(/[ \t]+$/, " ", a); v = a b }
            sub(/^ /, "", v); sub(/ $/, "", v); return v }
        !done && $0 ~ /^[ \t]*"[^"]*"[ \t]+"[^"]*"[ \t]*$/ {
            s = $0; sub(/"[ \t]*$/, "", s); p = match(s, /"[^"]*$/); head = substr(s, 1, p); v = substr(s, p + 1)
            if (to != "out") v = drop(v, no)
            if (to != "on") v = drop(v, "splash")
            w = to == "off" ? no : to == "on" ? "splash" : ""
            if (w != "" && index(" " v " ", " " w " ") == 0) v = v (v == "" ? "" : " ") w
            $0 = head v "\""; done = 1 }
        { print }
        END { if (!done) exit 3 }'
}

# GRUB's settings with a word among the kernel's options (their text on stdin)
boot_grub_text() {   # [WORD]
    awk -v w="${1:-splash}" 'BEGIN { q = sprintf("%c", 39); r = w; gsub(/\./, "[.]", r) }
        /^[[:space:]]*GRUB_CMDLINE_LINUX_DEFAULT=/ { seen = 1; if (w == "splash") gsub(/nosplash/, "splash")
            if ($0 !~ ("[\" =" q "]" r "([\" =" q "]|$)")) {
                if ($0 ~ /="[^"]*"/) sub(/"[[:space:]]*(#.*)?$/, " " w "\"")
                else if ($0 ~ ("=" q)) sub(q "[[:space:]]*(#.*)?$", " " w q)
                else { sub(/=[[:space:]]*/, "=\""); sub(/[[:space:]]*$/, " " w "\"") }
                sub(/=" +/, "=\""); sub("=" q " +", "=" q) } }
        { print }
        END { if (!seen) print "GRUB_CMDLINE_LINUX_DEFAULT=\"" (w == "splash" ? "quiet " : "") w "\"" }'
}
# text without a word: only where kernel options are, and only the whole word ("splash=silent" stays)
boot_drop() {   # WORD, the lines it's looked for in, [those of them left alone]
    awk -v w="$1" -v on="$2" -v not="${3:-}" 'BEGIN { q = sprintf("%c", 39); r = w; gsub(/\./, "[.]", r); re = "(^|[\" \t=" q "])" r "([\" \t" q "]|$)" }
        $0 ~ on && (not == "" || $0 !~ not) { while (match($0, re)) {
            a = substr($0, 1, RSTART - 1); b = substr($0, RSTART)
            if (substr(b, 1, length(w)) == w) b = substr(b, length(w) + 1); else { a = a substr(b, 1, 1); b = substr(b, length(w) + 2) }
            if (a ~ /[ \t]$/ && (b == "" || b ~ ("^[ \t\"" q "]"))) sub(/[ \t]+$/, "", a)
            else if (b ~ /^[ \t]/ && (a == "" || a ~ ("[\"" q "]$"))) sub(/^[ \t]+/, "", b)
            $0 = a b } }
        { print }'
}
# the kernel's options as they should be for Plymouth to show, or not to. (Off is said twice: Arch
# starts Plymouth from its "udev" hook without looking, and there only a missing "splash" keeps it dark)
BOOT_NO="plymouth.enable=0"
boot_words_grub() {   # on|off|out, /etc/default/grub on stdin
    local o='^[[:space:]]*GRUB_CMDLINE_LINUX(_DEFAULT)?='
    if [ "$1" = out ]; then boot_drop splash "$o"
    elif [ "$1" = off ]; then boot_drop splash "$o" | boot_drop "$BOOT_NO" "$o" | boot_grub_text "$BOOT_NO"; else boot_drop "$BOOT_NO" "$o" | boot_grub_text; fi
}
boot_words_line() {   # on|off|out, the lines with options, the text on stdin
    [ "$1" = out ] && { boot_drop splash "$2"; return; }
    local add=splash; [ "$1" = off ] && add="$BOOT_NO"
    { if [ "$1" = off ]; then boot_drop splash "$2"; else cat; fi; } | boot_drop "$BOOT_NO" "$2" \
        | awk -v w="$add" -v on="$2" '$0 ~ on && !done[FILENAME]++ && $0 !~ ("(^|[ \t])" w "([ \t]|$)") { sub(/[ \t]*$/, " " w) } { print }'
}
# every option GRUB would give the kernel, one a line, without the words this changes: as the shell
# reads the file, since that is how GRUB's tool does (quotes in quotes, a value over several lines)
boot_grub_opts() { env -i PATH="$BOOT_PATH" LC_ALL=C sh -c 'set -e; . "$1" >/dev/null 2>&1; printf "%s\n" "$GRUB_CMDLINE_LINUX $GRUB_CMDLINE_LINUX_DEFAULT"' _ "$1" 2>/dev/null | tr -s ' \t' '\n\n' | grep .; }
boot_grub_right() {   # on|off|out, the file, its new text on stdin: the word is in (or out), all else is the same
    local t a b n w=splash r=0; t="$(mktemp)" || return 1; cat > "$t"
    [ "$1" = off ] && w="$BOOT_NO"
    env -i PATH="$BOOT_PATH" sh -c '. "$1"' _ "$2" >/dev/null 2>&1 && env -i PATH="$BOOT_PATH" sh -c '. "$1"' _ "$t" >/dev/null 2>&1 || r=1
    n="$(boot_grub_opts "$t")"
    a="$(boot_grub_opts "$2" | grep -vxF -e splash -e nosplash -e quiet -e "$BOOT_NO")"; b="$(printf '%s\n' "$n" | grep -vxF -e splash -e nosplash -e quiet -e "$BOOT_NO")"
    [ "$a" = "$b" ] || r=1
    if [ "$1" = out ]; then printf '%s\n' "$n" | grep -qxF splash && r=1; else printf '%s\n' "$n" | grep -qxF -- "$w" || r=1; fi
    rm -f "$t"; return $r
}
# the menu made has the word on its kernels' lines (a menu that keeps those in files of their own: not looked at)
boot_grub_has() { boot_root awk -v w="$2" '/^[ \t]*linux/ { n++; for (i = 2; i <= NF; i++) if ($i == w) ok = 1 } END { exit n && !ok }' "$1"; }
boot_grub_menu() {   # the menu made again, where it is
    boot_has update-grub && { boot_root update-grub; return; }
    local m c; for m in grub-mkconfig grub2-mkconfig; do
        boot_has $m || continue
        for c in /boot/grub/grub.cfg /boot/grub2/grub.cfg; do boot_root test -f $c && { boot_root $m -o $c; return; }; done
    done
    return 1
}
# the menu GRUB reads
boot_grub_cfg() { local c; for c in /boot/grub/grub.cfg /boot/grub2/grub.cfg; do boot_root test -f $c && { echo $c; return; }; done; return 1; }
# prints what else has to be done for it ("menu": GRUB's menu made again; "image": the start-up image)
# ("changed": it wasn't so before)
boot_words() {   # grubby|grub|cmdline|entries|limine|limine-tool|refind, on|off|out
    local f="$BOOT_ETC/default/grub" n
    case "$1" in
        grubby)
            boot_root grubby --info=ALL 2>/dev/null | grep '^args=' | grep -qwF splash || echo changed
            if [ "$2" = out ]; then boot_root grubby --update-kernel=ALL --remove-args="splash" >&2
            elif [ "$2" = off ]; then boot_root grubby --update-kernel=ALL --remove-args="splash" --args="$BOOT_NO" >&2
            else boot_root grubby --update-kernel=ALL --remove-args="$BOOT_NO" --args=splash >&2; fi ;;
        grub)
            n="$(boot_words_grub "$2" < "$f")"
            [ -n "$n" ] || return 1
            [ "$n" != "$(cat "$f")" ] || return 0
            printf '%s\n' "$n" | boot_grub_right "$2" "$f" || return 1
            boot_keep_copy "$f" && printf '%s\n' "$n" | boot_write "$f" && echo changed menu ;;
        cmdline)
            f="$BOOT_ETC/kernel/cmdline"; n="$(boot_words_line "$2" . < "$f")"
            # (the menu's own entries are written from it only with the next kernel: those there now too)
            boot_entries_there && { boot_words entries "$2" || return 1; }
            [ -n "$n" ] && [ "$n" != "$(cat "$f")" ] || return 0
            boot_keep_copy "$f" && printf '%s\n' "$n" | boot_write "$f" && echo changed image ;;
        entries)
            local e
            # (the list on a line of its own: sudo passes on what it's given to read, and would eat it)
            while IFS= read -r e <&3; do
                n="$(boot_root cat "$e" | boot_words_line "$2" '^options[[:space:]]')"
                [ -n "$n" ] && [ "$n" != "$(boot_root cat "$e")" ] || continue
                boot_root test -e "$e.before-splash" || boot_root cp -p "$e" "$e.before-splash"
                printf '%s\n' "$n" | boot_write "$e" || return 1
                echo changed
            done 3< <(boot_root sh -c 'ls /boot/loader/entries/*.conf /efi/loader/entries/*.conf /boot/efi/loader/entries/*.conf 2>/dev/null') ;;
        limine)
            f="$(boot_limine_conf)"; [ -n "$f" ] || return 1
            n="$(boot_root cat "$f" | boot_limine_text "$2" "$(boot_root_word)")" || return 1
            [ -n "$n" ] && [ "$n" != "$(boot_root cat "$f")" ] || return 0
            boot_keep_copy "$f" && printf '%s\n' "$n" | boot_write "$f" && echo changed ;;
        limine-tool)
            # (the word goes where each kernel's options are given last: that line has the last say)
            local s k add w=splash; local -a sets=(); local -A last=()
            [ "$2" = off ] && w="$BOOT_NO"
            while IFS= read -r s <&3; do sets+=("$s"); for k in $(boot_limine_keys "$s"); do last[$k]="$s"; done; done 3< <(boot_limine_sets)
            [ ${#sets[@]} -gt 0 ] || return 1
            for s in "${sets[@]}"; do
                add=""; for k in "${!last[@]}"; do [ "${last[$k]}" = "$s" ] && add="$add $k"; done
                if [ "$2" = out ]; then n="$(boot_drop splash "$BOOT_LT" "$BOOT_LT_NOT" < "$s")"
                else n="$(boot_drop splash "$BOOT_LT" "$BOOT_LT_NOT" < "$s" | boot_drop "$BOOT_NO" "$BOOT_LT" "$BOOT_LT_NOT" | boot_limine_add "$w" "$add")"; fi
                [ -n "$n" ] && [ "$n" != "$(cat "$s")" ] || continue
                boot_keep_copy "$s" && printf '%s\n' "$n" | boot_write "$s" || return 1
                echo changed
            done
            echo image ;;
        refind)
            f="$BOOT_REFIND"
            n="$(boot_root cat "$f" | boot_refind_text "$2")" || return 1
            [ -n "$n" ] && [ "$n" != "$(boot_root cat "$f")" ] || return 0
            boot_keep_copy "$f" && printf '%s\n' "$n" | boot_write "$f" && echo changed ;;
    esac
}

# ── off and on, without taking anything out: `monolith boot-animation disable` / `enable` ──
BOOT_SAYS="${BOOT_SAYS:-/var/lib/monolith/plymouth}"   # "on" or "off", for Settings to read (the boot menu's own files are root's)
boot_say() { sudo mkdir -p "$(dirname "$BOOT_SAYS")" && sudo chmod 755 "$(dirname "$BOOT_SAYS")" && printf '%s\n' "$1" | sudo tee "$BOOT_SAYS" >/dev/null && sudo chmod 644 "$BOOT_SAYS"; }
boot_is_off() {
    local w='(^|[" =[:space:]])plymouth\.enable=0(["[:space:]]|$)'
    grep -qsE '^[[:space:]]*GRUB_CMDLINE_LINUX(_DEFAULT)?=.*plymouth\.enable=0' "$BOOT_ETC/default/grub" && return 0
    grep -qsE "$w" "$BOOT_ETC/kernel/cmdline" && return 0
    grep -sE "$BOOT_LT" "$BOOT_ETC/default/limine" | grep -vE "$BOOT_LT_NOT" | grep -qE "$w" && return 0
    case "$(cat "$BOOT_SAYS" 2>/dev/null)" in off) return 0 ;; on) return 1 ;; esac
    grep -qsE "$w" "${BOOT_PROC:-/proc/cmdline}"
}
# the options changed and the boot menu made from them (between boot_begin and boot_end: 1 = put it back).
# (A GRUB that checks signatures: the menu has to be signed again too)
boot_switch() {   # WHERE, on|off|out -> sets BOOT_LEFT ("image": that's left to do) and BOOT_CHANGED
    local c="" left w=splash
    BOOT_LEFT=""; BOOT_CHANGED=false; [ "$2" = off ] && w="$BOOT_NO"
    if [ "$1" = grub ]; then c="$(boot_grub_cfg)" || return 1; fi
    left="$(boot_words "$1" "$2")" || return 1
    case "$left" in *changed*) BOOT_CHANGED=true ;; esac
    # (changed before and cut short there: the settings have it, what's made from them may not)
    if [ "$1" = grub ] && [ "$2" != out ]; then boot_grub_has "$c" "$w" || left="$left menu"
    elif ${BOOT_AGAIN:-false}; then case "$1" in cmdline | limine-tool) left="$left image" ;; esac; fi
    case "$left" in
        *image*) BOOT_LEFT=image ;;
        *menu*)
            boot_grub_menu || return 1
            # (settings read after these can have the last word: then it isn't in the menu)
            [ "$2" = out ] || boot_grub_has "$c" "$w" || return 1
            # (BOOT_SIGN_LATER: an image is made after this, and what signs that signs the menu too)
            ${BOOT_SIGN_LATER:-false} || { ! boot_root test -e "$c.sig" && ! sudo grep -qE "^[0-9]+ $c\.sig$" "$BOOT_BACK/list"; } || boot_signed_again >/dev/null || return 1 ;;
    esac
}

# ── Plymouth's own choice of a theme ──
boot_theme_now() { boot_has plymouth-set-default-theme && PATH="$BOOT_PATH:$PATH" plymouth-set-default-theme 2>/dev/null | head -n 1; }
# (Debian and Ubuntu: a link among the alternatives, which their start-up image goes by)
boot_debian_way() { boot_has update-alternatives && [ -e "$BOOT_ETC/alternatives/default.plymouth" ]; }
boot_theme_set() {   # NAME
    if boot_debian_way; then
        if [ "$1" = monolith ]; then boot_root update-alternatives --quiet --install "$BOOT_THEMES/default.plymouth" default.plymouth "$BOOT_THEME/monolith.plymouth" 10 || return 1; fi
        boot_root update-alternatives --quiet --set default.plymouth "$BOOT_THEMES/$1/$1.plymouth" 2>/dev/null
    fi
    boot_has plymouth-set-default-theme && boot_root plymouth-set-default-theme "$1"
}

# ── mkinitcpio: Plymouth is in the image only with its hook, before the disk's password is asked ──
boot_hook_text() {   # [out]: mkinitcpio.conf with the hook in it, or without (on stdin). HOOKS may go over several lines
    awk -v out="${1:-}" -v sq="'" '
        function bare(t) { sub(/(^|[ \t])#.*/, "", t); return t }
        function at(t, w) { return match(bare(t), "(^|[(=\"" sq " \t])" w "([)\"" sq " \t]|$)") ? RSTART - 1 + index(substr(t, RSTART), w) : 0 }
        { l[NR] = $0 }
        END { for (i = 1; i <= NR; i++) { if (l[i] !~ /^[ \t]*HOOKS=/) continue
                e = i; if (bare(l[i]) ~ /\(/) while (e < NR && bare(l[e]) !~ /\)/) e++
                w = ""; n = split(out ? "plymouth" : "plymouth systemd udev base", o, " ")
                for (k = 1; k <= n && w == ""; k++) for (j = i; j <= e; j++) if (at(l[j], o[k])) { w = o[k]; break }
                if (out && w != "") for (j = i; j <= e; j++) while ((p = at(l[j], w))) {
                    a = substr(l[j], 1, p - 1); b = substr(l[j], p + length(w))
                    if (a ~ /[ \t]$/ && a !~ /^[ \t]*$/) sub(/[ \t]+$/, "", a); else sub(/^[ \t]+/, "", b)
                    l[j] = a b }
                else if (!out && w != "" && w != "plymouth") for (j = i; j <= e; j++) if ((p = at(l[j], w))) { p += length(w) - 1; l[j] = substr(l[j], 1, p) " plymouth" substr(l[j], p + 1); break }
                i = e }
            for (i = 1; i <= NR; i++) print l[i] }'
}
# the settings each image is made from: the usual ones, or a file the preset names
boot_hook_sets() {   # one a line: its files, with a tab between
    local p; {
        for p in "$BOOT_ETC"/mkinitcpio.d/*.preset; do [ -f "$p" ] && env -i PATH="$BOOT_PATH" bash -c '. "$1" >/dev/null 2>&1; for p in "${PRESETS[@]}"; do v="${p}_config"; echo "${!v:-$ALL_config}"; done' _ "$p"; done
    } 2>/dev/null | sort -u | while IFS= read -r p; do
        case "$p" in
            # (none named: the usual file with its additions. A file named, even that one: only it)
            "") printf '%s' "$BOOT_ETC/mkinitcpio.conf"; for p in "$BOOT_ETC"/mkinitcpio.conf.d/*.conf; do [ -f "$p" ] && printf '\t%s' "$p"; done; echo ;;
            *) printf '%s\n' "$p" ;;
        esac
    done
}
boot_hook_configs() { boot_hook_sets | tr '\t' '\n' | while IFS= read -r f; do [ -f "$f" ] && readlink -f "$f"; done; }
boot_hooks_in() { env -i PATH="$BOOT_PATH" bash -c 'for f; do . "$f"; done >/dev/null 2>&1; echo " ${HOOKS[*]} "' _ "$@" 2>/dev/null; }
boot_hook_files() { local f; boot_hook_configs | awk '!seen[$0]++' | while IFS= read -r f; do grep -qE '^[[:space:]]*HOOKS=' "$f" && case "$(boot_hooks_in "$f")" in *" plymouth "*) ;; *) echo "$f" ;; esac; done; }
boot_hook_add() {
    local f n; while IFS= read -r f <&3; do n="$(boot_hook_text < "$f")"; [ -n "$n" ] && [ "$n" != "$(cat "$f")" ] || continue
        boot_keep_copy "$f" && printf '%s\n' "$n" | boot_write "$f" && boot_added "hook $f" || return 1; done 3< <(boot_hook_files)
}
# the settings whose images still come without it (none: all good)
boot_hook_left() { local l; local -a f; boot_hook_sets | while IFS= read -r l; do IFS=$'\t' read -ra f <<< "$l"; case "$(boot_hooks_in "${f[@]}")" in *" plymouth "*) ;; *) echo "${f[0]}" ;; esac; done; }

# ── modules asked for by name (MODULES) that a newer kernel no longer has ──
# crc32c-intel most of all: Calamares (Manjaro's installer, and others') writes it there on an Intel
# computer with Btrfs, and newer kernels (6.18 in the report) no longer have it as a module. mkinitcpio makes the
# image all the same but ends with an error, so everything was put back (#140). A "?" behind the name is
# mkinitcpio's own word for "only where it's there": an older kernel keeps it. Only for these: any other
# one missing (a graphics driver that wasn't built, say) is for its owner to know of
BOOT_GONE="crc32c-intel crc32-pclmul crct10dif-pclmul"
boot_kernels() { local d; for d in "${BOOT_MODULES:-/usr/lib/modules}"/*/; do [ -d "$d/kernel" ] && basename "$d"; done; }
boot_modules_in() { env -i PATH="$BOOT_PATH" bash -c 'for f; do . "$f"; done >/dev/null 2>&1; printf "%s\n" ${MODULES[*]}' _ "$@" 2>/dev/null; }
# those asked for that a kernel here doesn't have: "KERNEL MODULE", one a line
boot_modules_missing() {
    local l k m; local -a f; boot_hook_sets | while IFS= read -r l; do IFS=$'\t' read -ra f <<< "$l"
        boot_modules_in "${f[@]}" | while IFS= read -r m; do case "$m" in "" | *\?) continue ;; esac
            for k in $(boot_kernels); do modinfo -k "$k" "$m" >/dev/null 2>&1 || echo "$k $m"; done; done; done | awk '!seen[$0]++'
}
boot_modules_text() {   # a config with "?" behind each of those (on stdin). MODULES may go over several lines
    awk -v gone="$BOOT_GONE" -v sq="'" '
        BEGIN { n = split(gone, g, " "); for (i = 1; i <= n; i++) gsub(/-/, "[-_]", g[i]) }
        function one(t,   c, i, p, a) { c = ""; if (match(t, /(^|[ \t])#/)) { c = substr(t, RSTART); t = substr(t, 1, RSTART - 1) }
            for (i = 1; i <= n; i++) { a = ""; while (match(t, "(^|[(=\"" sq " \t])" g[i] "([)\"" sq " \t]|$)")) {
                    p = RSTART + RLENGTH - 1; if (substr(t, p, 1) !~ /[)"'"'"' \t]/) p++
                    a = a substr(t, 1, p - 1) "?"; t = substr(t, p) }
                t = a t }
            return t c }
        /^[ \t]*MODULES\+?=/ { inside = 1; many = ($0 ~ /=[ \t]*\(/) }
        inside { b = $0; sub(/(^|[ \t])#.*/, "", b); print one($0); if (!many || b ~ /\)/) inside = 0; next }
        { print }'
}
boot_modules_files() {   # the settings that get it
    local f m; m="$(boot_modules_missing | tr _ - | awk -v g=" $BOOT_GONE " 'index(g, " " $2 " ")')"; [ -n "$m" ] || return 0
    boot_hook_configs | awk '!seen[$0]++' | while IFS= read -r f; do [ "$(boot_modules_text < "$f")" = "$(cat "$f")" ] || echo "$f"; done
}
boot_modules_ease() { local f n; while IFS= read -r f <&3; do n="$(boot_modules_text < "$f")"; [ -n "$n" ] || return 1
    boot_keep_copy "$f" && printf '%s\n' "$n" | boot_write "$f" || return 1; done 3< <(boot_modules_files); }

# the image made again. Its maker keeps the old one when it can't
boot_rebuild() {   # MAKER
    # (Limine's tool makes the image where Limine looks for it and writes its menu from the settings;
    # mkinitcpio alone would leave the menu as it was, and ask about it)
    if boot_limine_makes; then
        case "$1" in
            mkinitcpio) boot_has limine-mkinitcpio && { boot_root limine-mkinitcpio; return; } ;;
            dracut | dracut-rebuild) boot_has limine-dracut && { boot_root limine-dracut; return; } ;;
            limine) boot_root "$(boot_limine_again)"; return ;;
        esac
    fi
    case "$1" in
        gentoo) boot_root emerge --config "$(boot_gentoo_kernel)" ;;
        mkinitcpio) boot_root mkinitcpio -P ;;
        sdbootutil) boot_root sdbootutil mkinitrd ;;
        dracut-rebuild) boot_root dracut-rebuild ;;
        initramfs-tools) boot_root update-initramfs -u -k all ;;
        dracut) boot_root dracut --regenerate-all --force ;;
        *) return 1 ;;
    esac || return 1
    if boot_limine_makes && boot_has limine-update; then boot_root limine-update; fi
}

# Monolith's animation out again, the one before it back, and what was added for it taken out (between
# boot_begin and boot_end; boot_forget once all of it worked). Sets BOOT_WAS, and BOOT_TEXT when there
# was no animation before it
boot_undo() {
    [ -d "$BOOT_THEME" ] || return 0
    local was l k; was="$(sudo cat "$BOOT_KEEP/theme" 2>/dev/null)"; BOOT_TEXT=false; BOOT_STAYS=""
    [ -n "$was" ] && [ "$was" != monolith ] && [ -d "$BOOT_THEMES/$was" ] || for was in bgrt spinner text details; do [ -d "$BOOT_THEMES/$was" ] && break; done
    if [ "$(boot_theme_now)" = monolith ]; then boot_theme_set "$was" || return 1; fi
    boot_debian_way && boot_root update-alternatives --quiet --remove default.plymouth "$BOOT_THEME/monolith.plymouth" 2>/dev/null
    sudo rm -rf "$BOOT_THEME"
    while IFS= read -r l <&3; do k="${l#* }"
        case "$l" in
            "splash "*) if boot_switch "$k" out; then BOOT_TEXT=true
                else BOOT_STAYS="$BOOT_STAYS${BOOT_STAYS:+, }\"splash\" among the kernel's options"; fi ;;
            "hook "*) [ -f "$k" ] || continue
                boot_hook_text out < "$k" | boot_write "$k" || BOOT_STAYS="$BOOT_STAYS${BOOT_STAYS:+, }plymouth in HOOKS in $k" ;;
        esac
    done 3< <(sudo cat "$BOOT_KEEP/added" 2>/dev/null)
    BOOT_WAS="$was"
}
boot_forget() { sudo rm -rf "$BOOT_KEEP"; }
