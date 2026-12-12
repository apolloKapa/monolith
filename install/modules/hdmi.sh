#!/usr/bin/env bash
# HDMI scaling (Settings → Displays → HDMI scaling): the GPU's underscan, so a TV that cuts the
# edges off can be given a border, as Windows' HDMI scaling does. Neither compositor sets it, so
# the one in use is rebuilt with Monolith's patch (monolith/patches):
#   Hyprland: its display library, aquamarine (aquamarine-underscan.patch)
#   niri:     niri itself (niri-underscan.patch)
# Both read the borders from ~/.config/aquamarine/underscan, which Settings writes.
#   Gentoo: the patch goes in Portage's user patches for the installed version, and the package
#           is emerged again (it stays patched across rebuilds of that version)
#   Arch:   Arch's own PKGBUILD for the installed version, with the patch added, built with makepkg
#           (it keeps the installed version exactly and is installed over it, so the repo's same
#           version doesn't replace it; a newer one does, and the next Monolith update builds
#           that one patched again)
#   Fedora: Fedora's own source package for the installed version, with the patch added, built
#           with rpmbuild (its release gets ".monolith", so the repo's same version doesn't replace
#           it; a newer one does, and the next Monolith update builds that one patched again)
# Asked for once in the installer's menu; remembered ($HDMI_STATE_FILE), and an update patches it
# again when an upgrade replaced it. A patch that doesn't fit a new version is left out (the
# package stays as it is) and Settings says HDMI scaling needs it.

HDMI_STATE_FILE="$HOME/.local/state/monolith/hdmi-scaling"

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
hdmi_wanted() { [ "$(cat "$HDMI_STATE_FILE" 2>/dev/null)" = on ]; }

install_hdmi_scaling() {
    local root="$1" target
    target="$(hdmi_target)"
    local patch="$root/monolith/patches/$target-underscan.patch"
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
        echo -e "  ${C_YELLOW}HDMI scaling:${RESET} $target still isn't the patched one. See what's missing with: python3 ~/.local/share/monolith/shell/scripts/underscan.py status"
    fi
    return 0
}

_hdmi_gentoo() {
    local cat="$1" pn="$2" patch="$3" pkg ver dir
    pkg=$(ls -d /var/db/pkg/"$cat"/"$pn"-[0-9]* 2>/dev/null | tail -1)
    [ -n "$pkg" ] || { echo -e "  ${C_YELLOW}HDMI scaling:${RESET} $pn isn't installed"; return 0; }
    ver="${pkg##*/$pn-}"
    dir="/etc/portage/patches/$cat/$pn-$ver"
    echo -e "\n\e[36m[ INFO ]\e[0m Building $pn $ver with HDMI scaling"
    sudo mkdir -p "$dir" && sudo cp "$patch" "$dir/${patch##*/}" || return 0
    if ! sudo emerge --oneshot --ask=n "=$cat/$pn-$ver"; then
        # (a patch that doesn't fit this version: taken out again, nothing else changed)
        sudo rm -f "$dir/${patch##*/}"
        sudo rmdir "$dir" 2>/dev/null || true
        echo -e "  ${C_YELLOW}HDMI scaling:${RESET} the patch doesn't fit $pn $ver; left as it was"
    fi
}

# Arch's own package for the installed version, rebuilt with Monolith's patches (all of them in one
# build: a rebuild with only some lost the others) and installed over it.
#   _arch_patched_build <package> <what, for the messages> <patch>...
_arch_patched_build() {
    local pn="$1" what="$2"; shift 2
    local full rel pkgver_inst tag build log i
    full=$(pacman -Q "$pn" 2>/dev/null | awk '{print $2}')
    [ -n "$full" ] || { echo -e "  ${C_YELLOW}$what:${RESET} $pn isn't installed (a -git package isn't supported yet)"; return 0; }
    # installed: [epoch:]version-release. Arch's own PKGBUILD has a tag per version-release; a
    # rebuild of it (CachyOS: 26.04-1.1 for Arch's 26.04-1) is built from the same one
    rel="${full##*-}"
    pkgver_inst="${full%-*}"; pkgver_inst="${pkgver_inst#*:}"
    tag="$pkgver_inst-${rel%%.*}"
    build="${XDG_CACHE_HOME:-"$HOME/.cache"}/monolith-$pn"
    local cargo_cache="${XDG_CACHE_HOME:-"$HOME/.cache"}/monolith-build/$pn-target"
    log="$HOME/.local/state/monolith/$pn-patched-build.log"
    rm -rf "$build"
    echo -e "\n\e[36m[ INFO ]\e[0m Building $pn $full with $what (the log: $log)"
    gitx clone -q --depth 1 --branch "$tag" "https://gitlab.archlinux.org/archlinux/packaging/packages/$pn.git" "$build" 2>/dev/null \
        || gitx clone -q --depth 1 "https://gitlab.archlinux.org/archlinux/packaging/packages/$pn.git" "$build" 2>/dev/null \
        || { echo -e "  ${C_YELLOW}$what:${RESET} couldn't download Arch's $pn package"; return 0; }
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
	cd "\$srcdir/\${_archive:-\$pkgname-\$pkgver}"$applies || return 1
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
    local need=() f pkgs=()
    mapfile -t need < <(cd "$build" && makepkg --printsrcinfo 2>/dev/null | awk -F' = ' '/^\t(make|check)?depends = /{print $2}' | sed 's/[<>=].*//' | sort -u)
    [ ${#need[@]} -gt 0 ] && { pm_pacman_install "${need[@]}" || true; }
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
    if (set -o pipefail; cd "$build" && CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_DEBUG=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 \
            makepkg --config "$build/monolith-makepkg.conf" --noconfirm --nocheck -f 2>&1 | tee "$log"); then
        for f in "$build"/*.pkg.tar.*; do
            case "$f" in *-debug-*|*.sig) ;; *) [ -f "$f" ] && pkgs+=("$f") ;; esac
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
_fedora_patched_build() {
    local pn="$1" what="$2"; shift 2
    local evr build log spec i dist plugins
    evr=$(rpm -q --qf '%{VERSION}-%{RELEASE}' "$pn" 2>/dev/null) || { echo -e "  ${C_YELLOW}$what:${RESET} $pn isn't installed"; return 0; }
    build="${XDG_CACHE_HOME:-"$HOME/.cache"}/monolith-$pn-rpm"
    log="$HOME/.local/state/monolith/$pn-patched-build.log"
    mkdir -p "$(dirname "$log")"
    rm -rf "$build" && mkdir -p "$build/SRPMS" || return 0
    echo -e "\n\e[36m[ INFO ]\e[0m Building $pn $evr with $what (the log: $log)"
    # (dnf download / builddep: dnf5's plugins, or the older dnf's)
    plugins=dnf-plugins-core
    dnf --version 2>/dev/null | head -n 1 | grep -q dnf5 && plugins=dnf5-plugins
    dnf_install rpm-build "$plugins" >/dev/null 2>&1 || true
    # the installed version's source package, else the newest Fedora has (a newer one then goes in)
    (cd "$build/SRPMS" && { dnf download -q --source "$pn-$evr" || dnf download -q --source "$pn"; }) >>"$log" 2>&1
    local srpm
    srpm=$(ls "$build"/SRPMS/"$pn"-*.src.rpm 2>/dev/null | head -n 1)
    [ -n "$srpm" ] || { echo -e "  ${C_YELLOW}$what:${RESET} couldn't download Fedora's $pn source package"; rm -rf "$build"; return 0; }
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
    dist="$(rpm -E '%{?dist}').monolith"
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
