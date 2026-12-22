#!/usr/bin/env bash
# HDMI scaling (Settings → Displays → HDMI scaling): the GPU's underscan, so a TV that cuts the
# edges off can be given a border, as Windows' HDMI scaling does. Neither compositor sets it, so
# the one in use is rebuilt with Monolith's patch (monolith/patches):
#   Hyprland: its display library, aquamarine (aquamarine-underscan.patch)
#   niri:     niri itself (niri-underscan.patch)
# Both read the borders from ~/.config/aquamarine/underscan, which Settings writes.
#   Gentoo: the patch goes in Portage's user patches for the installed version, and the package
#           is emerged again (it stays patched across rebuilds of that version). A patch of the same
#           name that was there comes back when the build fails, and is kept beside when it works
#   Arch:   Arch's own PKGBUILD for the installed version, with the patch added, built with makepkg
#           (it keeps the installed version exactly and is installed over it, so the repo's same
#           version doesn't replace it; a newer one does, and the next Monolith update builds
#           that one patched again). When that version's sources can't be had, it's left alone
#   Fedora: Fedora's own source package for the installed version, with the patch added, built
#           with rpmbuild (its release gets ".monolith", then ".monolith2" when it's patched again,
#           so the repo's same version doesn't replace it; a newer one does, and the next Monolith
#           update builds that one patched again)
# Asked for once in the installer's menu; remembered ($HDMI_STATE_FILE), and an update patches it
# again when an upgrade replaced it. A patch that doesn't fit a new version is left out (the
# package stays as it is) and Settings says HDMI scaling needs it. Turned off, it isn't built again:
# a patched one stays until its package is next updated.

HDMI_STATE_FILE="${XDG_STATE_HOME:-$HOME/.local/state}/monolith/hdmi-scaling"
# what was chosen last time (on or off), of hdmi-scaling or niri-extras. It was kept in ~/.local/state
# whatever XDG_STATE_HOME said: read there when there's nothing in the right place
patched_saved() { cat "$1" 2>/dev/null || cat "$HOME/.local/state/monolith/${1##*/}" 2>/dev/null; }

# what gets the patch on this desktop
hdmi_target() { case "${DESKTOP:-niri}" in hyprland) echo aquamarine ;; mango | driftwm | sway | umbriel | bedrock) echo none ;; *) echo niri ;; esac; }

# the installed one is patched (it names the file it reads)
hdmi_patched() {
    local f
    if [ "$(hdmi_target)" = aquamarine ]; then
        for f in /usr/lib*/libaquamarine.so.* /usr/local/lib*/libaquamarine.so.*; do
            [ -f "$f" ] && [ ! -L "$f" ] && grep -q "aquamarine/underscan" "$f" 2>/dev/null && return 0
        done
        return 1
    fi
    f="$(command -v niri 2>/dev/null)"
    [ -n "$f" ] && grep -q "aquamarine/underscan" "$f" 2>/dev/null
}
hdmi_wanted() { [ "$(patched_saved "$HDMI_STATE_FILE")" = on ]; }

# the distros where a compositor can be built again with Monolith's patches (nothing below does it on
# the others): the menus offer HDMI scaling and niri's extras only there
patched_rebuild_possible() { case "${PM_NAME:-}" in pacman | portage | dnf) return 0 ;; *) return 1 ;; esac; }

# whether a rebuild is on (true or false) as the installer starts: what was chosen last time, on or
# off; with nothing chosen yet, whether the installed one is patched
#   patched_choice <state file> <command that says it's patched>
patched_choice() {
    patched_rebuild_possible || { echo false; return; }
    case "$(patched_saved "$1")" in
        on) echo true ;;
        off) echo false ;;
        *) if "$2"; then echo true; else echo false; fi ;;
    esac
}
# it's off: remembered, and said (as it's turned off) that a patched one stays for now
#   patched_choice_off <state file> <command that says it's patched> <its name> <the package>
patched_choice_off() {
    local was
    was="$(patched_saved "$1")"
    if patched_rebuild_possible && [ "$was" != off ] && "$2"; then
        install_warn "$(T "{} is off now: the {} you have keeps Monolith's patch until its next update, and isn't patched again after that." "$3" "$4")"
    elif [ -z "$was" ]; then
        return 0
    fi
    mkdir -p "$(dirname "$1")" && echo off > "$1"
    return 0
}

# one build of a package at a time: a second run of the installer deleted the first one's folder, and
# both wrote the same log. The second one waits
_patched_build_locked() {
    local pn="$1" fd=""; shift
    local dir="${XDG_CACHE_HOME:-"$HOME/.cache"}/monolith-build"
    if command -v flock >/dev/null 2>&1 && mkdir -p "$dir" && { exec {fd}>"$dir/$pn.lock"; } 2>/dev/null; then
        flock -n "$fd" || { echo "  $pn is being built by another run of the installer; waiting for it to finish"; flock "$fd"; }
    fi
    "$@"
    # (-u: let go of even if something the build started still has the file open)
    if [ -n "$fd" ]; then flock -u "$fd"; exec {fd}>&-; fi
    return 0
}

install_hdmi_scaling() {
    local root="$1" target
    target="$(hdmi_target)"
    local patch="$root/monolith/patches/$target-underscan.patch"
    if ! patched_rebuild_possible && ! hdmi_patched; then
        echo -e "  ${C_YELLOW}HDMI scaling:${RESET} not available on this system yet"
        return 0
    fi
    mkdir -p "$(dirname "$HDMI_STATE_FILE")"
    echo on > "$HDMI_STATE_FILE"
    if hdmi_patched; then
        echo "  HDMI scaling: $target is patched already"
        return 0
    fi
    [ -f "$patch" ] || { echo -e "  ${C_YELLOW}HDMI scaling:${RESET} the patch is missing from this copy of Monolith"; return 0; }
    case "$PM_NAME:$target" in
        portage:aquamarine) _hdmi_gentoo gui-libs aquamarine "$patch" ;;
        portage:niri) _hdmi_gentoo gui-wm niri "$patch" ;;
        pacman:*) _arch_patched_build "$target" "HDMI scaling" "$patch" ;;
        dnf:*) _fedora_patched_build "$target" "HDMI scaling" "$patch" ;;
        *) echo -e "  ${C_YELLOW}HDMI scaling:${RESET} not available on this system yet" ;;
    esac
    if hdmi_patched; then
        echo -e "  HDMI scaling: ready after you log out and in again (Settings → Displays → HDMI scaling, on an HDMI screen)"
    else
        install_warn "$(T "{} couldn't be patched, so HDMI scaling is off for now. See what's missing with: {}" "$target" "python3 ~/.local/share/monolith/shell/scripts/underscan.py status")"
    fi
    return 0
}

# Monolith's patches put in Portage's folder for a package, all of them or none. What's there under the
# same name with other contents (a patch of your own, an older one of Monolith's) is kept first, as
# *.before-monolith-<when>, which Portage doesn't read. 1: nothing changed
#   _gentoo_patches_in <folder> <patch>...; then _gentoo_patches_undo when the build fails, or
#   _gentoo_patches_keep when it works
_gentoo_patches_in() {
    local dir="$1" p n bad=false todo=(); shift
    GP_DIR="$dir" GP_NEW=() GP_OLD=() GP_KEPT="before-monolith-$(date +%Y%m%d%H%M%S)"
    sudo mkdir -p "$dir" || return 1
    # every one copied beside and checked before any is put in place
    for p in "$@"; do
        n="$dir/${p##*/}"
        # (the same one there already, from by hand or before: left as it is)
        sudo cmp -s "$p" "$n" 2>/dev/null && continue
        todo+=("$n")
        { sudo cp "$p" "$n.monolith-new" && sudo cmp -s "$p" "$n.monolith-new"; } || { bad=true; break; }
        if sudo test -e "$n"; then
            { sudo cp -p "$n" "$n.$GP_KEPT" && sudo cmp -s "$n" "$n.$GP_KEPT"; } || { bad=true; break; }
        fi
    done
    if [ "$bad" = true ]; then
        for n in "${todo[@]}"; do sudo rm -f "$n.monolith-new" "$n.$GP_KEPT"; done
        sudo rmdir "$dir" 2>/dev/null
        return 1
    fi
    for n in "${todo[@]}"; do
        # (noted before the change, so the undo knows of it either way)
        if sudo test -e "$n"; then GP_OLD+=("$n"); else GP_NEW+=("$n"); fi
        sudo mv -f "$n.monolith-new" "$n" || { bad=true; break; }
    done
    [ "$bad" = true ] || return 0
    _gentoo_patches_undo
    for n in "${todo[@]}"; do
        sudo rm -f "$n.monolith-new"
        # (a copy left of one that wasn't reached: only when that one is in its place)
        if sudo cmp -s "$n" "$n.$GP_KEPT" 2>/dev/null; then sudo rm -f "$n.$GP_KEPT"; fi
    done
    sudo rmdir "$dir" 2>/dev/null
    return 1
}
_gentoo_patches_undo() {
    local n
    for n in "${GP_NEW[@]}"; do sudo rm -f "$n"; done
    for n in "${GP_OLD[@]}"; do
        sudo mv -f "$n.$GP_KEPT" "$n" || echo -e "  ${C_YELLOW}patches:${RESET} $n couldn't be put back; it's kept as $n.$GP_KEPT"
    done
    GP_NEW=() GP_OLD=()
    sudo rmdir "$GP_DIR" 2>/dev/null || true
}
_gentoo_patches_keep() {
    local n
    for n in "${GP_OLD[@]}"; do echo "  (the $n that was there is kept as ${n##*/}.$GP_KEPT)"; done
}

_hdmi_gentoo() {
    local cat="$1" pn="$2" patch="$3" pkg ver dir
    pkg=$(ls -d /var/db/pkg/"$cat"/"$pn"-[0-9]* 2>/dev/null | tail -1)
    [ -n "$pkg" ] || { echo -e "  ${C_YELLOW}HDMI scaling:${RESET} $pn isn't installed"; return 0; }
    ver="${pkg##*/$pn-}"
    dir="/etc/portage/patches/$cat/$pn-$ver"
    echo -e "\n\e[36m[ INFO ]\e[0m Building $pn $ver with HDMI scaling"
    if ! _gentoo_patches_in "$dir" "$patch"; then
        echo -e "  ${C_YELLOW}HDMI scaling:${RESET} the patch couldn't be put in $dir; nothing changed"
        return 1
    fi
    if ! sudo emerge --oneshot --ask=n "=$cat/$pn-$ver"; then
        # (a patch that doesn't fit this version, say: taken out again, nothing else changed)
        _gentoo_patches_undo
        echo -e "  ${C_YELLOW}HDMI scaling:${RESET} building $pn $ver with the patch failed (Portage says why above; it may not fit this version); left as it was"
        return 1
    fi
    _gentoo_patches_keep
}

# Arch's own package for the installed version, rebuilt with Monolith's patches (all of them in one
# build: a rebuild with only some lost the others) and installed over it.
#   _arch_patched_build <package> <what, for the messages> <patch>...
_arch_patched_build() { _patched_build_locked "$1" _arch_patched_build_now "$@"; }
_arch_patched_build_now() {
    local pn="$1" what="$2"; shift 2
    local full rel pkgver_inst tag build log i
    # (the system brought up to date first, when it wasn't yet this run: installing what the build
    # needs does that, and could put in a newer one while the old one was being patched)
    pm_sync || true
    full=$(pacman -Q "$pn" 2>/dev/null | awk '{print $2}')
    [ -n "$full" ] || { echo -e "  ${C_YELLOW}$what:${RESET} $pn isn't installed (a -git package isn't supported yet)"; return 0; }
    # installed: [epoch:]version-release. Arch's own PKGBUILD has a tag per version-release; a
    # rebuild of it (CachyOS: 26.04-1.1 for Arch's 26.04-1) is built from the same one
    rel="${full##*-}"
    pkgver_inst="${full%-*}"
    # (a tag can't have a ":", Arch writes "-" there)
    tag="${pkgver_inst//:/-}-${rel%%.*}"
    pkgver_inst="${pkgver_inst#*:}"
    build="${XDG_CACHE_HOME:-"$HOME/.cache"}/monolith-$pn"
    local cargo_cache="${XDG_CACHE_HOME:-"$HOME/.cache"}/monolith-build/$pn-target"
    log="${XDG_STATE_HOME:-$HOME/.local/state}/monolith/$pn-patched-build.log"
    rm -rf "$build"
    echo -e "\n\e[36m[ INFO ]\e[0m Building $pn $full with $what (the log: $log)"
    gitx clone -q --depth 1 --branch "$tag" "https://gitlab.archlinux.org/archlinux/packaging/packages/$pn.git" "$build" 2>/dev/null \
        || gitx clone -q --depth 1 "https://gitlab.archlinux.org/archlinux/packaging/packages/$pn.git" "$build" 2>/dev/null \
        || { echo -e "  ${C_YELLOW}$what:${RESET} couldn't download Arch's $pn package"; return 0; }
    # The installed version, or none: with its tag not found the newest was cloned, and a patch then
    # came with another version of the desktop
    local info theirs
    info=$(cd "$build" && makepkg --printsrcinfo 2>/dev/null)
    theirs=$(awk -F' = ' '$1 == "\tepoch" {e=$2 ":"} $1 == "\tpkgver" {v=$2} END {print e v}' <<< "$info")
    if [ "$theirs" != "${full%-*}" ]; then
        echo -e "  ${C_YELLOW}$what:${RESET} Arch's sources for the $pn you have (${full%-*}) weren't found, only ${theirs:-an unknown version}'s; left as it was. Update your system, then run the installer again"
        rm -rf "$build"
        return 0
    fi
    local names=() applies=""
    i=0
    for p in "$@"; do
        i=$((i + 1))
        cp "$p" "$build/monolith-$i.patch"
        names+=("\"monolith-$i.patch\"")
        applies+=" && patch -Np1 -i \"\$srcdir/monolith-$i.patch\""
    done
    # The patch added to its sources and put in before the build (after Arch's own prepare, if it
    # has one). The package keeps the version that's installed, exactly, and is installed over it:
    # the repo's same version doesn't replace it, a newer one does (and the next Monolith update
    # patches that). It used to get ".1" on its release, which is what CachyOS's own packages
    # have: the build had the installed one's version, pacman was told to skip what's up to date,
    # and nothing was installed, without a word.
    sed -i 's/^prepare()/_arch_prepare()/' "$build/PKGBUILD"
    cat >> "$build/PKGBUILD" <<PKGBUILD_END

# ── Monolith: $what ──
source+=(${names[*]})
for _m in ${names[*]}; do
	[ "\${#sha256sums[@]}" -gt 0 ] && sha256sums+=('SKIP')
	[ "\${#sha512sums[@]}" -gt 0 ] && sha512sums+=('SKIP')
	[ "\${#b2sums[@]}" -gt 0 ] && b2sums+=('SKIP')
done
[ "\$pkgver" = "$pkgver_inst" ] && pkgrel="$rel"
prepare() {
	if declare -f _arch_prepare >/dev/null; then (cd "\$srcdir" && _arch_prepare) || return 1; fi
	# (where its sources are: name-version for a release's archive, the name alone for a git
	# checkout. Arch's niri 26.04-2 went from one to the other, and patching it again failed)
	local _d _src=""
	for _d in "\${_archive:-}" "\$pkgname-\$pkgver" "\$pkgname"; do
		if [ -n "\$_d" ] && [ -d "\$srcdir/\$_d" ]; then _src="\$srcdir/\$_d"; break; fi
	done
	[ -n "\$_src" ] || { echo "Monolith: the sources of \$pkgname weren't found in \$srcdir"; return 1; }
	cd "\$_src"$applies || return 1
	# (a Rust package's build folder kept between builds: an update, or patching again, compiles
	# only what changed instead of every crate)
	if [ -f Cargo.toml ]; then mkdir -p "$cargo_cache" && rm -rf target && ln -s "$cargo_cache" target; fi
}
PKGBUILD_END
    # (--nocheck: niri's test suite takes long and isn't what changed; no --needed: it's the
    # installed version on purpose)
    # makepkg only builds: its -s and -i ran their own sudo, whose password prompt the installer's
    # panel drew over (the install looked stuck). What it needs to build comes the way every package
    # does, and the package goes in with the installer's own pacman
    mkdir -p "$(dirname "$log")"
    # (the ones for this processor only (depends_x86_64) too, and the versions asked for. Not what the
    # test suite needs: it isn't run)
    local need=() lacks=() f pkgs=()
    mapfile -t need < <(awk -F' = ' -v a="$(uname -m)" '{sub(/^\t+/, "", $1)} $1 == "depends" || $1 == "makedepends" || $1 == "depends_" a || $1 == "makedepends_" a {print $2}' <<< "$info" | sort -u)
    # (pacman -T: the ones that aren't met)
    [ ${#need[@]} -gt 0 ] && mapfile -t lacks < <(pacman -T "${need[@]}" 2>/dev/null)
    if [ ${#lacks[@]} -gt 0 ]; then
        pm_pacman_install "${lacks[@]}" || true
        mapfile -t lacks < <(pacman -T "${need[@]}" 2>/dev/null)
    fi
    if [ ${#lacks[@]} -gt 0 ]; then
        echo -e "  ${C_YELLOW}$what:${RESET} building $pn needs ${lacks[*]}, which couldn't be installed; left as it was"
        rm -rf "$build"
        return 0
    fi
    if [ "$(pacman -Q "$pn" 2>/dev/null | awk '{print $2}')" != "$full" ]; then
        echo -e "  ${C_YELLOW}$what:${RESET} $pn was updated in the meantime; run the installer again to patch the new one"
        rm -rf "$build"
        return 0
    fi
    # Faster than Arch's own settings (the build is for this PC, not a repo): no debug package or
    # debug info, every core, no link-time optimisation. Rust's release profile likewise (niri's own
    # has thin LTO and line tables: the final link was most of the wait)
    cat > "$build/monolith-makepkg.conf" <<'CONF_END'
source /etc/makepkg.conf
[ -f "$HOME/.makepkg.conf" ] && source "$HOME/.makepkg.conf"
_o=(); for _x in "${OPTIONS[@]}"; do case "$_x" in debug|!debug|lto|!lto) ;; *) _o+=("$_x") ;; esac; done
OPTIONS=("${_o[@]}" !debug !lto)
MAKEFLAGS="-j$(nproc)"
DEBUG_RUSTFLAGS=""
CONF_END
    # (PKGDEST: this build's packages in a folder of its own, wherever yours are sent; set in the
    # environment, which wins over makepkg.conf)
    mkdir -p "$build/monolith-out"
    if (set -o pipefail; cd "$build" && CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_DEBUG=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 \
            PKGDEST="$build/monolith-out" makepkg --config "$build/monolith-makepkg.conf" --noconfirm --nocheck -f 2>&1 | tee "$log"); then
        for f in "$build"/monolith-out/*.pkg.tar.*; do
            case "${f##*/}" in *-debug-*|*.sig) ;; *) [ -f "$f" ] && pkgs+=("$f") ;; esac
        done
        if [ ${#pkgs[@]} -eq 0 ] || ! (set -o pipefail; _pm_pacman -U --noconfirm "${pkgs[@]}" 2>&1 | tee -a "$log"); then
            echo -e "  ${C_YELLOW}$what:${RESET} installing the patched $pn failed; left as it was (the log: $log)"
        fi
    else
        echo -e "  ${C_YELLOW}$what:${RESET} building $pn with the patches failed; left as it was (the log: $log)"
    fi
    rm -rf "$build"
}

# Fedora's own package for the installed version, rebuilt with Monolith's patches (all of them in
# one build) and installed over it. Fedora's Rust packages (niri, xwayland-satellite) come with
# their crates vendored and apply every Patch: line in %autosetup, so the patches only need adding.
#   _fedora_patched_build <package> <what, for the messages> <patch>...
_fedora_patched_build() { _patched_build_locked "$1" _fedora_patched_build_now "$@"; }
_fedora_patched_build_now() {
    local pn="$1" what="$2"; shift 2
    local evr build log spec i dist plugins times=""
    evr=$(rpm -q --qf '%{VERSION}-%{RELEASE}\n' "$pn" 2>/dev/null) || { echo -e "  ${C_YELLOW}$what:${RESET} $pn isn't installed"; return 0; }
    evr="${evr%%$'\n'*}"
    # Patched by Monolith before: Fedora knows it without the ".monolith", so that's what is asked for
    # (it wasn't found, and the newest source was taken instead). The new build gets a number more, so
    # dnf puts it in over the last one
    if [[ "$evr" =~ \.monolith([0-9]*) ]]; then
        times=$(( ${BASH_REMATCH[1]:-1} + 1 ))
        evr="${evr/"${BASH_REMATCH[0]}"/}"
    fi
    build="${XDG_CACHE_HOME:-"$HOME/.cache"}/monolith-$pn-rpm"
    log="${XDG_STATE_HOME:-$HOME/.local/state}/monolith/$pn-patched-build.log"
    mkdir -p "$(dirname "$log")"
    rm -rf "$build" && mkdir -p "$build/SRPMS" || return 0
    echo -e "\n\e[36m[ INFO ]\e[0m Building $pn $evr with $what (the log: $log)"
    # (dnf download / builddep: dnf5's plugins, or the older dnf's)
    plugins=dnf-plugins-core
    dnf --version 2>/dev/null | head -n 1 | grep -q dnf5 && plugins=dnf5-plugins
    dnf_install rpm-build "$plugins" >/dev/null 2>&1 || true
    # the installed version's source package, else the newest Fedora has (a newer one then goes in)
    (cd "$build/SRPMS" && { dnf download -q --source "$pn-$evr" || dnf download -q --source "$pn"; }) >>"$log" 2>&1
    local srpm theirs
    srpm=$(ls "$build"/SRPMS/"$pn"-*.src.rpm 2>/dev/null | head -n 1)
    [ -n "$srpm" ] || { echo -e "  ${C_YELLOW}$what:${RESET} couldn't download Fedora's $pn source package"; rm -rf "$build"; return 0; }
    theirs="${srpm##*/$pn-}"; theirs="${theirs%.src.rpm}"
    [ "$theirs" = "$evr" ] || echo -e "  ${C_YELLOW}$what:${RESET} Fedora has no sources for $pn $evr any more: $pn goes from $evr to $theirs with this build"
    rpm -i --define "_topdir $build" "$srpm" >>"$log" 2>&1
    spec=$(ls "$build"/SPECS/*.spec 2>/dev/null | head -n 1)
    [ -n "$spec" ] || { echo -e "  ${C_YELLOW}$what:${RESET} Fedora's $pn source package has no spec"; rm -rf "$build"; return 0; }
    if ! grep -qE '^%autosetup.*-p1|^%autopatch' "$spec"; then
        echo -e "  ${C_YELLOW}$what:${RESET} Fedora's $pn package doesn't apply patches the usual way; left as it was"
        rm -rf "$build"; return 0
    fi
    # the patches, as Patch lines before the first %description (in the spec's preamble)
    local lines="" p
    i=0
    for p in "$@"; do
        i=$((i + 1))
        cp "$p" "$build/SOURCES/monolith-$i.patch"
        lines+="Patch$((9000 + i)):  monolith-$i.patch\n"
    done
    sed -i "0,/^%description/s//# Monolith: $what\n${lines}\n&/" "$spec"
    dist="$(rpm -E '%{?dist}').monolith$times"
    sudo dnf builddep -y "$spec" >>"$log" 2>&1 || true
    # (no debug packages, no test suite: what changed is the patch, and the build is for this PC)
    if (set -o pipefail; rpmbuild -bb --nocheck --define "_topdir $build" --define "dist $dist" \
            --define "debug_package %{nil}" --define "_smp_build_ncpus $(nproc)" "$spec" 2>&1 | tee -a "$log" | tail -n 3); then
        local rpms=() f
        for f in "$build"/RPMS/*/*.rpm; do
            case "${f##*/}" in *-debuginfo-* | *-debugsource-*) ;; *) [ -f "$f" ] && rpms+=("$f") ;; esac
        done
        if [ ${#rpms[@]} -eq 0 ] || ! (set -o pipefail; sudo dnf install -y "${rpms[@]}" 2>&1 | tee -a "$log" | tail -n 2); then
            echo -e "  ${C_YELLOW}$what:${RESET} installing the patched $pn failed; left as it was (the log: $log)"
        fi
    else
        echo -e "  ${C_YELLOW}$what:${RESET} building $pn with the patches failed; left as it was (the log: $log)"
    fi
    rm -rf "$build"
}
