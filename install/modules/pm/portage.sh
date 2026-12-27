#!/usr/bin/env bash
# Portage backend (Gentoo and Gentoo-based systems). The rest of the installer speaks Arch
# package names; portage-map.txt turns them into Gentoo atoms. Everything is built from source:
# no -bin packages, and the two tools Gentoo doesn't package (wooz, wl-gammarelay-rs) are
# compiled into ~/.local.
#
# Overlays: ::guru (niri, matugen, ...), ::librewolf (the browser bind), ::hyproverlay (Hyprland, when picked).
# Portage config Monolith writes lives in files named "monolith" / "zz-monolith-autounmask"
# under /etc/portage/package.*, so it's easy to see and to remove.

PORTAGE_MAP_FILE="$PM_MODULES_DIR/portage-map.txt"
PORTAGE_VDB="${PORTAGE_VDB:-/var/db/pkg}"

PM_BOOTSTRAP_TOOLS=(fzf jq curl git pciutils unzip fontconfig)
PM_EXTRA_PKGS=(gentoolkit)                 # eclean-dist, for Settings -> Software -> Portage
PM_SDDM_EXTRA_PKGS=(xorg-server)           # Gentoo's sddm doesn't pull in an X server for its greeter
# (so the login screen is on X11 unless Wayland is picked. On Wayland, Gentoo's SDDM leaves it running
# five seconds beside the desktop it started, both of them at the screen)
PM_SDDM_WAYLAND_DEFAULT=false

declare -gA PORTAGE_MAP=()
while read -r _name _rest; do
    [ -n "$_name" ] && PORTAGE_MAP["$_name"]="$_rest"
done < <(sed -e 's/#.*//' "$PORTAGE_MAP_FILE" | awk 'NF>1{n=$1; $1=""; sub(/^ /,""); print n, $0}')
unset _name _rest

# Arch name -> atoms ("" when there's nothing to install, "src:x" for a source build)
portage_atoms() {
    local name="$1"
    # LibreWolf picked as Binary (Packages overview): the overlay's prebuilt librewolf-bin; Gentoo
    # has no binary of it, and building it is a whole Firefox (hours)
    case "$name" in librewolf|librewolf-bin)
        if declare -f pick_of >/dev/null && [ "$(pick_of librewolf)" = b ]; then printf 'www-client/librewolf-bin'; return; fi ;;
    esac
    if [[ -v PORTAGE_MAP["$name"] ]]; then
        local v="${PORTAGE_MAP[$name]}"
        [ "$v" = "-" ] && v=""
        printf '%s' "$v"
    elif [[ "$name" == */* ]]; then
        printf '%s' "$name"            # already an atom
    else
        printf 'unknown:%s' "$name"
    fi
}

portage_atom_installed() {
    local atom="${1%%:*}" cat pn
    cat="${atom%%/*}"; pn="${atom#*/}"
    compgen -G "$PORTAGE_VDB/$cat/$pn-[0-9]*" >/dev/null
}

portage_src_installed() {
    case "$1" in
        wooz) command -v wooz &>/dev/null || [ -x "$HOME/.local/bin/wooz" ] ;;
        wl-gammarelay-rs) command -v wl-gammarelay-rs &>/dev/null || [ -x "$HOME/.local/bin/wl-gammarelay-rs" ] ;;
        driftwm) command -v driftwm &>/dev/null || [ -x /usr/local/bin/driftwm ] ;;
        *) return 1 ;;
    esac
}

pm_has_pkg() {
    local a
    a="$(portage_atoms "$1")"
    [[ "$a" != unknown:* ]]
}

pm_is_installed() {
    local atoms a
    atoms="$(portage_atoms "$1")"
    case "$atoms" in
        unknown:*) return 1 ;;
        "") return 0 ;;                                   # nothing to install
        src:*) portage_src_installed "${atoms#src:}"; return ;;
    esac
    for a in $atoms; do portage_atom_installed "$a" || return 1; done
    return 0
}

pm_missing_pkgs() {
    local p
    for p in "$@"; do
        pm_is_installed "$p" || echo "$p"
    done
}

# a file we own in /etc/portage/<dir>/; refuses (returns 1) when <dir> is a plain file, which
# we leave alone rather than rewrite someone's config layout
portage_conf_file() {
    local dir="/etc/portage/$1"
    [ -e "$dir" ] && [ ! -d "$dir" ] && return 1
    sudo mkdir -p "$dir"
    echo "$dir/$2"
}

# The LLVM slot the newest installed dev-lang/rust was built against ("" if unknown).
portage_rust_llvm_slot() {
    local d
    d="$(compgen -G "$PORTAGE_VDB/dev-lang/rust-[0-9]*" | sort -V | tail -n 1)"
    [ -n "$d" ] && [ -f "$d/USE" ] || return 0
    tr ' ' '\n' < "$d/USE" | sed -n 's/^llvm_slot_\([0-9]\+\)$/\1/p' | sort -n | tail -n 1
}

# LibreWolf has to use the same LLVM as Rust. Its ebuild defaults to the oldest LLVM it supports,
# and when the installed Rust uses a newer one Portage tries to build every older Rust slot back
# to one it can bootstrap. With rust-bin masked that ends in a circular dependency
# (rust-1.90 needs itself). Pin LibreWolf to Rust's LLVM when its ebuild supports it.
portage_librewolf_llvm_line() {
    local slot cpv
    slot="$(portage_rust_llvm_slot)"
    [ -n "$slot" ] || return 0
    cpv="$(portageq best_visible / ebuild www-client/librewolf 2>/dev/null)"
    [ -n "$cpv" ] || return 0
    portageq metadata / ebuild "$cpv" IUSE 2>/dev/null | tr ' ' '\n' | sed 's/^[+-]//' \
        | grep -qx "llvm_slot_$slot" || return 0
    echo "www-client/librewolf LLVM_SLOT: -* $slot"
}

portage_write_conf() {
    local f
    if f="$(portage_conf_file package.use monolith)"; then
        local pipewire_server="media-video/pipewire sound-server pipewire-alsa"
        # someone running PulseAudio's own daemon keeps it: pipewire's sound server would block it
        portage_atom_installed media-sound/pulseaudio-daemon && pipewire_server="#$pipewire_server (pulseaudio-daemon installed)"
        local librewolf_llvm
        librewolf_llvm="$(portage_librewolf_llvm_line)"
        printf '%s\n' \
            "# Written by the Monolith installer. What Monolith's features need from these packages." \
            "# Rewritten on every install and update: put your own lines in another file in this folder." \
            "$pipewire_server" \
            "# setpriv, which Monolith starts its idle/lock, clipboard and file watchers with" \
            "sys-apps/util-linux caps" \
            "gui-wm/niri screencast dbus" \
            "# the login screen on Wayland: weston showing one window, not a desktop" \
            "dev-libs/weston kiosk" \
            "# mango: X11 apps (Steam, games) in it" \
            "gui-wm/mangowm X" \
            "media-gfx/imagemagick jpeg png webp svg xml" \
            "# pavucontrol, on a profile without X: gtk asks cairo for X, and cairomm refuses that cairo" \
            "dev-cpp/cairomm X" \
            "app-text/tessdata_fast l10n_en" \
            "media-sound/cava pipewire" \
            "# pictures as fastfetch's logo (Settings → Terminal greeting)" \
            "app-misc/fastfetch imagemagick" \
            "# Thunar's panel bits, LibreWolf's system libvpx" \
            "dev-libs/libdbusmenu gtk3" \
            "media-libs/libvpx postproc" \
            "# no manual: its doc flag pulls in GNOME's help viewer and with it webkit-gtk, a browser" \
            "# engine that takes hours to build" \
            "media-sound/easyeffects -doc" \
            "# the equalizer (Media → Equalizer) is EasyEffects running LSP's: it loads them as LV2," \
            "# and Gentoo builds them as VST3 only, so the equalizer did nothing" \
            "media-libs/lsp-plugins lv2" \
            ${librewolf_llvm:+"# LibreWolf on the same LLVM as the installed Rust (no old Rust bootstrap chain)"} \
            ${librewolf_llvm:+"$librewolf_llvm"} \
            | sudo tee "$f" >/dev/null
    fi
    # GURU and LibreWolf ebuilds are testing-only (~arch), and a few of Gentoo's
    if f="$(portage_conf_file package.accept_keywords monolith)"; then
        local arch; arch="$(portageq envvar ARCH 2>/dev/null || echo amd64)"
        {
            echo "# Written by the Monolith installer: overlay packages Monolith uses (testing keyword only)."
            # map lines only: a comment that mentions "(guru)" isn't a package
            grep -E '^[^#[:space:]]+[[:space:]]+[a-z0-9-]+/[^[:space:]]+.*\((guru|librewolf|hyproverlay|testing)\)' "$PORTAGE_MAP_FILE" \
                | awk -v k="~$arch" '{print $2, k}' | sort -u
            # (LibreWolf picked as Binary comes as the overlay's librewolf-bin)
            echo "www-client/librewolf-bin ~$arch"
        } | sudo tee "$f" >/dev/null
    fi
    # autounmask writes into the last file of each folder: give it ours
    local d
    for d in package.use package.accept_keywords package.license; do
        f="$(portage_conf_file "$d" zz-monolith-autounmask)" && sudo touch "$f"
    done
}

portage_enable_repo() {
    local repo="$1" url="$2"
    [ -d "/var/db/repos/$repo" ] && return 0
    echo -e "\n\e[36m[ INFO ]\e[0m Adding the ::$repo overlay"
    sudo eselect repository enable "$repo" 2>/dev/null \
        || sudo eselect repository add "$repo" git "$url"
    sudo emaint sync -r "$repo" && return 0
    install_warn "$(T "Gentoo's ::{} overlay couldn't be added or downloaded: the packages that are only in it can't be installed. The installer tries again next time." "$repo")"
    return 1
}

pm_prepare_repos() {
    portage_atom_installed app-eselect/eselect-repository \
        || sudo emerge --ask=n --noreplace app-eselect/eselect-repository dev-vcs/git
    portage_enable_repo guru https://github.com/gentoo-mirror/guru.git
    portage_enable_repo librewolf https://codeberg.org/librewolf/gentoo.git
    portage_write_conf
}

# The overlay of the desktop picked, called once it is (deps.sh; pm_prepare_repos runs before the
# menu). Hyprland: Gentoo's own tree has none, ::hyproverlay has it and its portal
pm_prepare_desktop() {
    [ "${DESKTOP:-}" = hyprland ] || return 0
    pm_is_installed hyprland && pm_is_installed xdg-desktop-portal-hyprland && return 0
    portage_atom_installed app-eselect/eselect-repository \
        || sudo emerge --ask=n --noreplace app-eselect/eselect-repository dev-vcs/git
    portage_enable_repo hyproverlay https://codeberg.org/hyproverlay/hyproverlay.git || return 1
    portage_write_conf
    # (each of the two there to be had, before anything is built)
    local p a
    for p in hyprland xdg-desktop-portal-hyprland; do
        a="$(portage_atoms "$p")"
        pm_is_installed "$p" || [ -n "$(portageq best_visible / ebuild "$a" 2>/dev/null)" ] \
            || install_warn "$(T "Portage finds no {} it can install (from the ::hyproverlay overlay). What it says: emerge -pv {}" "$a" "$a")"
    done
}

# Binary picks (Packages overview): with any package set to Binary, everything comes from Gentoo's
# binhost where it has a package matching the version and USE (--getbinpkg), the dependencies
# too: they're most of what gets installed (about 280 for Monolith's 90), and limiting binaries
# to the picks themselves (--usepkg-include, until 2.9.54) compiled all of them. The packages
# picked as Compile stay compiled (--usepkg-exclude, PORTAGE_SRC_ATOMS); what Gentoo doesn't
# prebuild (37 of Monolith's 92) or prebuilds at an older version is compiled anyway
PORTAGE_BIN_ATOMS=()
PORTAGE_SRC_ATOMS=()
portage_emerge() {
    local masks=() d bin=()
    for d in package.use package.accept_keywords package.license; do
        masks+=("/etc/portage/$d/zz-monolith-autounmask")
    done
    if [ ${#PORTAGE_BIN_ATOMS[@]} -gt 0 ]; then
        bin=(--getbinpkg=y)
        [ ${#PORTAGE_SRC_ATOMS[@]} -gt 0 ] && bin+=("--usepkg-exclude=${PORTAGE_SRC_ATOMS[*]}")
    fi
    sudo env CONFIG_PROTECT_MASK="${masks[*]}" \
        emerge --ask=n --noreplace --keep-going --with-bdeps=y \
        --autounmask=y --autounmask-continue=y --autounmask-use=y --autounmask-license=y \
        --autounmask-keep-masks=y "${bin[@]}" "$@"
}

# the Binary and the Compile picks among these package names, as atoms (PORTAGE_BIN_ATOMS,
# PORTAGE_SRC_ATOMS)
portage_bin_for() {
    PORTAGE_BIN_ATOMS=(); PORTAGE_SRC_ATOMS=()
    declare -f pick_of >/dev/null || return 0
    local p a m
    for p in "$@"; do
        a="$(portage_atoms "$p")"
        case "$a" in "" | src:* | unknown:*) continue ;; esac
        m="$(pick_of "$p")"
        [ "$m" = b ] && PORTAGE_BIN_ATOMS+=($a)
        [ "$m" = c ] && PORTAGE_SRC_ATOMS+=($a)
    done
}

# Gentoo's binhost index (its Packages file): the one Portage keeps, else a copy downloaded into
# ~/.cache/monolith (refreshed daily), for the overview to tell which packages it prebuilds
portage_binhost_index() {
    local f
    for f in /var/cache/binhost/*/Packages; do [ -s "$f" ] && { echo "$f"; return 0; }; done
    local cache="${XDG_CACHE_HOME:-$HOME/.cache}/monolith/binhost-Packages" uri
    if [ -s "$cache" ] && [ -n "$(find "$cache" -mmin -1440 2>/dev/null)" ]; then echo "$cache"; return 0; fi
    uri=$(sed -n 's/^[[:space:]]*sync-uri[[:space:]]*=[[:space:]]*//p' /etc/portage/binrepos.conf /etc/portage/binrepos.conf/* 2>/dev/null | head -1)
    [ -n "$uri" ] || return 1
    mkdir -p "$(dirname "$cache")"
    curl -fsL --max-time 60 -o "$cache.part" "${uri%/}/Packages" && mv "$cache.part" "$cache" && { echo "$cache"; return 0; }
    rm -f "$cache.part"
    [ -s "$cache" ] && echo "$cache"
}

# the package names (of these) Gentoo prebuilds, one a line (any version); nothing when the index
# can't be had (then nothing is marked)
pm_binary_pkgs() {
    local idx p a have
    idx=$(portage_binhost_index) || return 0
    have=$(sed -n 's/^CPV: //p' "$idx" | sed 's/-[0-9][^ ]*$//' | sort -u)
    for p in "$@"; do
        a="$(portage_atoms "$p")"
        case "$a" in "" | src:* | unknown:*) continue ;; esac
        a=${a%% *}
        grep -qxF "$a" <<< "$have" && echo "$p"
    done
}

pm_bootstrap_install() {
    local atoms=() p a
    for p in "$@"; do
        a="$(portage_atoms "$p")"
        [[ -z "$a" || "$a" == src:* || "$a" == unknown:* ]] && continue
        atoms+=($a)
    done
    [ ${#atoms[@]} -gt 0 ] && sudo emerge --ask=n --noreplace "${atoms[@]}"
}

# no AUR helper on Gentoo
pm_bootstrap_helper() { return 0; }

# Packages that are already installed don't pick up the USE flags Monolith sets until they're
# rebuilt (util-linux's setpriv, for one, is part of every Gentoo system). Rebuild the installed
# ones whose flags changed; --newuse leaves the rest alone. 1 when that failed: pm_check_use, after
# the packages, says which are still without
pm_apply_use() {
    local f=/etc/portage/package.use/monolith atoms=() a
    [ -f "$f" ] || return 0
    while read -r a _; do
        portage_atom_installed "$a" && atoms+=("$a")
    done < <(sed -e 's/#.*//' "$f" | awk 'NF>1')
    [ ${#atoms[@]} -gt 0 ] || return 0
    echo -e "\e[36m[ INFO ]\e[0m Rebuilding packages whose USE flags Monolith changed (if any)"
    portage_emerge --oneshot --update --newuse "${atoms[@]}" && return 0
    echo -e "\e[33m[ WARN ]\e[0m the rebuild failed"
    return 1
}

# the USE flags asked for in package.use/monolith that an installed package was built without, a
# line per package: "atom flag flag". Flags its ebuild hasn't got don't count, nor do the ones
# asked to be off (they only keep a build small)
portage_use_lacking() {
    local f=/etc/portage/package.use/monolith a flags fl d use iuse lack
    [ -f "$f" ] || return 0
    while read -r a flags; do
        while IFS= read -r d; do
            [ -f "$d/USE" ] && [ -f "$d/IUSE" ] || continue
            use=" $(tr '\n' ' ' < "$d/USE") "; iuse=" $(tr '\n' ' ' < "$d/IUSE" | sed 's/\(^\| \)[+-]/\1/g') "
            lack=""
            for fl in $flags; do
                case "$fl" in *:) break ;; -*) continue ;; esac
                [[ "$iuse" == *" $fl "* && "$use" != *" $fl "* ]] && lack+=" $fl"
            done
            [ -n "$lack" ] && echo "$a$lack"
        done < <(compgen -G "$PORTAGE_VDB/$a-[0-9]*")
    done < <(sed -e 's/#.*//' "$f" | awk 'NF>1')
}
# (what of Monolith doesn't work without them)
portage_use_for() {
    case "$1" in
        media-libs/lsp-plugins) echo "the equalizer" ;;
        media-video/pipewire) echo "sound" ;;
        sys-apps/util-linux) echo "the idle, lock and clipboard watchers" ;;
        gui-wm/niri) echo "screen sharing on niri" ;;
        dev-libs/weston) echo "the login screen without weston's desktop around it" ;;
        gui-wm/mangowm) echo "X11 apps on mango" ;;
        media-sound/cava) echo "the music visualizer" ;;
        app-text/tessdata_fast) echo "text from the screen" ;;
        media-gfx/imagemagick | app-misc/fastfetch) echo "some pictures" ;;
        *) echo "what uses it" ;;
    esac
}
pm_check_use() {
    local a flags rc=0
    while read -r a flags; do
        rc=1
        install_warn "$(T "{} is installed without {} (USE flags), so this doesn't work yet: {}. Rebuild it with: sudo emerge --oneshot --newuse {}" "$a" "$flags" "$(portage_use_for "$a")" "$a")"
    done < <(portage_use_lacking)
    return $rc
}

pm_full_upgrade() {
    echo -e "\n\e[36m[ INFO ]\e[0m $(t "installer.deps.syncing" "cmd=emaint sync")"
    sudo emaint sync -a || sudo emerge --sync
    # A full @world update can take hours on Gentoo, so it isn't done here: run
    # `sudo emerge -avuDN @world` yourself when you like. Monolith's packages pull in whatever
    # newer dependencies they need.
}

# everything in one emerge: Portage resolves the whole set together, and building in one go is
# much faster than ~90 separate emerges. PM_BATCH_LEFT is what's still missing afterwards.
PM_BATCH_LEFT=()
pm_install_batch() {
    local atoms=() srcs=() p a
    for p in "$@"; do
        a="$(portage_atoms "$p")"
        case "$a" in
            "" | unknown:*) ;;
            src:*) srcs+=("${a#src:}") ;;
            *) atoms+=($a) ;;
        esac
    done
    if [ ${#atoms[@]} -gt 0 ]; then
        portage_bin_for "$@"
        if [ ${#PORTAGE_BIN_ATOMS[@]} -gt 0 ]; then
            echo -e "\e[36m[ INFO ]\e[0m Installing ${#atoms[@]} packages with Portage: Gentoo's binaries wherever it has them (their dependencies too), ${#PORTAGE_SRC_ATOMS[@]} picked to compile, the rest built from source. This can take a while.\n"
        else
            echo -e "\e[36m[ INFO ]\e[0m Building ${#atoms[@]} packages from source with Portage. This can take a while.\n"
        fi
        portage_emerge "${atoms[@]}" || true
        PORTAGE_BIN_ATOMS=()
    fi
    for p in "${srcs[@]}"; do portage_build_src "$p" || true; done
    mapfile -t PM_BATCH_LEFT < <(pm_missing_pkgs "$@")
}

pm_install_pkg() {
    local a
    a="$(portage_atoms "$1")"
    case "$a" in
        "") return 0 ;;
        unknown:*) echo "No Gentoo package known for $1"; return 1 ;;
        src:*) portage_build_src "${a#src:}" ;;
        *) portage_bin_for "$1"; portage_emerge $a; local r=$?; PORTAGE_BIN_ATOMS=(); return $r ;;
    esac
}

# --- the two tools Gentoo has no ebuild for, built from their source into ~/.local ------------
portage_build_src() {
    local name="$1" build
    build="${XDG_CACHE_HOME:-$HOME/.cache}/monolith-src/$name"
    mkdir -p "$HOME/.local/bin"
    case "$name" in
        driftwm)
            # (a compositor, built in /usr/local with what it needs: wmsrc.sh)
            wm_build_src driftwm "${SAFE_JOBS:-2}"
            return
            ;;
        wooz)
            portage_atom_installed dev-build/meson || sudo emerge --ask=n --noreplace dev-build/meson
            sudo emerge --ask=n --noreplace dev-libs/wayland dev-libs/wayland-protocols >/dev/null || true
            rm -rf "$build"
            git clone --depth 1 https://github.com/negrel/wooz.git "$build" \
                && meson setup "$build/build" "$build" --prefix "$HOME/.local" --buildtype release \
                && ninja -C "$build/build" \
                && ninja -C "$build/build" install
            ;;
        wl-gammarelay-rs)
            command -v cargo &>/dev/null || sudo emerge --ask=n --noreplace virtual/rust
            cargo install --locked --root "$HOME/.local" wl-gammarelay-rs
            ;;
        *) return 1 ;;
    esac
    local rc=$?
    rm -rf "$build"
    return $rc
}


pm_remove_pkg() {
    local a
    a="$(portage_atoms "$1")"
    [[ -z "$a" || "$a" == src:* || "$a" == unknown:* ]] && return 0
    sudo emerge --ask=n --deselect $a >/dev/null 2>&1 || true
    sudo emerge --ask=n --depclean $a >/dev/null 2>&1 || true
}

# (a package another would conflict with: an AUR thing; nothing like it on Gentoo)
pm_remove_conflicting_pkg() { return 0; }
