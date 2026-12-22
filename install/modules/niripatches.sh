#!/usr/bin/env bash
# niri, rebuilt with Monolith's patches (monolith/patches), every one wanted in one build (a
# rebuild with only some lost the others):
#   niri extras (asked for in the menu):
#     niri-minimize.patch              minimise buttons: niri says it can minimise and passes a
#                                      window's request to the shell (Desktop mode minimises it)
#     niri-move-across-monitors.patch  a window being dragged is drawn on every screen it reaches
#     niri-drag-edges.patch            a floating window dragged to a screen's edge or corner: niri
#                                      says which (WindowDragEdge), Desktop mode tiles it there
#     niri-move-shrink.patch           a floating window shrinks a little while dragged and grows
#                                      back as it's let go (KDE's feel; after move-across-monitors)
#   HDMI scaling (modules/hdmi.sh), on niri:
#     niri-underscan.patch
#   Gentoo: the patches go in Portage's user patches for the installed version and niri is emerged
#           again (it stays patched across rebuilds of that version)
#   Arch:   Arch's own PKGBUILD for the installed version with the patches added, built with
#           makepkg and installed over it (hdmi.sh: _arch_patched_build)
# Remembered ($NIRI_EXTRAS_STATE_FILE), and an update patches niri again when an upgrade replaced
# it. Patches that don't fit a new version are left out (niri stays as it is).

NIRI_EXTRAS_STATE_FILE="${XDG_STATE_HOME:-$HOME/.local/state}/monolith/niri-extras"
NIRI_EXTRA_PATCHES=(niri-minimize.patch niri-move-across-monitors.patch niri-drag-edges.patch niri-move-shrink.patch)
# and xwayland-satellite (X11 apps on niri), with the extras: an X11 app's own maximise and minimise
# buttons (Steam's) did nothing, satellite passing on only fullscreen
SATELLITE_PATCHES=(xwayland-satellite-wm-buttons.patch)
satellite_here() { command -v xwayland-satellite >/dev/null 2>&1; }
satellite_patched() { satellite_here && grep -aq "WM_CHANGE_STATE" "$(command -v xwayland-satellite)" 2>/dev/null; }
# (one that isn't there has nothing to build, but isn't patched either: X11 apps don't open without it)
satellite_missing_say() {
    [ "${OPT_NIRI_EXTRAS:-false}" = true ] && ! satellite_here || return 0
    install_warn "xwayland-satellite isn't installed: X11 apps (Steam, Discord) don't open on niri without it, and their minimise buttons need it. Install it, then run the installer again."
}

niri_extras_wanted() { [ "$(patched_saved "$NIRI_EXTRAS_STATE_FILE")" = on ]; }
# the installed niri has them all (their events' names are in it: one built with only the older
# extras is patched again)
niri_extras_patched() {
    local f
    f="$(command -v niri 2>/dev/null)"
    [ -n "$f" ] && grep -q "WindowMinimizeRequested" "$f" 2>/dev/null && grep -q "WindowDragEdge" "$f" 2>/dev/null \
        && grep -q "monolith drag shrink v2" "$f" 2>/dev/null
}
# HDMI scaling is one of niri's patches here (on Hyprland it's aquamarine's: hdmi.sh)
niri_hdmi_wanted() { [ "${OPT_HDMI:-false}" = true ] && [ "$(hdmi_target)" = niri ]; }
niri_patches_wanted() { [ "${OPT_NIRI_EXTRAS:-false}" = true ] || niri_hdmi_wanted; }
# (everything wanted that's installed: a missing satellite is said on its own)
niri_all_patched() {
    { [ "${OPT_NIRI_EXTRAS:-false}" != true ] || { niri_extras_patched && { satellite_patched || ! satellite_here; }; }; } && { ! niri_hdmi_wanted || hdmi_patched; }
}

install_niri_patches() {
    local root="$1" patches=() p missing=0
    if ! patched_rebuild_possible && ! niri_all_patched; then
        echo -e "  ${C_YELLOW}niri patches:${RESET} not available on this system yet"
        return 0
    fi
    mkdir -p "$(dirname "$NIRI_EXTRAS_STATE_FILE")"
    # (off is written by patched_choice_off, hdmi.sh)
    [ "${OPT_NIRI_EXTRAS:-false}" = true ] && echo on > "$NIRI_EXTRAS_STATE_FILE"
    if niri_hdmi_wanted; then echo on > "$HDMI_STATE_FILE"; fi
    if niri_all_patched; then
        echo "  niri: has Monolith's patches already"
        satellite_missing_say
        return 0
    fi
    if [ "${OPT_NIRI_EXTRAS:-false}" = true ]; then
        for p in "${NIRI_EXTRA_PATCHES[@]}"; do patches+=("$root/monolith/patches/$p"); done
    fi
    niri_hdmi_wanted && patches+=("$root/monolith/patches/niri-underscan.patch")
    for p in "${patches[@]}"; do
        [ -f "$p" ] || { echo -e "  ${C_YELLOW}niri patches:${RESET} ${p##*/} is missing from this copy of Monolith"; missing=1; }
    done
    [ "$missing" = 0 ] || return 0
    # what they're for, and that it takes a while (it's a build of niri from source)
    echo -e "\n  ${C_CYAN:-}Monolith's niri patches${RESET:-} add what niri doesn't do by itself:"
    for p in "${patches[@]}"; do
        case "${p##*/}" in
            niri-minimize.patch) echo "    • minimise buttons work (an app's own, and the taskbar's)$(satellite_here && echo ", X11 apps' too")" ;;
            niri-move-across-monitors.patch) echo "    • a window dragged from one screen to another shows on both on the way" ;;
            niri-drag-edges.patch) echo "    • a window dragged to a screen's edge or corner is tiled there (Desktop mode)" ;;
            niri-move-shrink.patch) echo "    • a window shrinks a little while it's dragged, and grows back as it's let go" ;;
            niri-underscan.patch) echo "    • HDMI scaling: the picture shrunk to fit a TV that cuts off its edges" ;;
        esac
    done
    echo -e "  ${C_YELLOW:-}niri is built from source with them: this can take a while (10 minutes or more"
    if [ "$PM_NAME" = pacman ]; then
        echo -e "  the first time, longer on a slower PC; later rebuilds reuse what's built and are quicker).${RESET:-}"
    else
        echo -e "  on a fast PC, longer on a slower one).${RESET:-}"
    fi
    # (niri only when it's missing some: the satellite can be the one left)
    if ! { { [ "${OPT_NIRI_EXTRAS:-false}" != true ] || niri_extras_patched; } && { ! niri_hdmi_wanted || hdmi_patched; }; }; then
        case "$PM_NAME" in
            portage) _niri_patches_gentoo "${patches[@]}" ;;
            pacman) _arch_patched_build niri "Monolith's niri patches" "${patches[@]}" ;;
            dnf) _fedora_patched_build niri "Monolith's niri patches" "${patches[@]}" ;;
            *) echo -e "  ${C_YELLOW}niri patches:${RESET} not available on this system yet"; return 0 ;;
        esac
    fi
    if [ "${OPT_NIRI_EXTRAS:-false}" = true ] && satellite_here && ! satellite_patched; then
        local sp=()
        for p in "${SATELLITE_PATCHES[@]}"; do [ -f "$root/monolith/patches/$p" ] && sp+=("$root/monolith/patches/$p"); done
        if [ ${#sp[@]} -gt 0 ]; then
            case "$PM_NAME" in
                portage) _gentoo_user_patch_build gui-apps/xwayland-satellite "xwayland-satellite patch" "${sp[@]}" ;;
                pacman) _arch_patched_build xwayland-satellite "Monolith's xwayland-satellite patch" "${sp[@]}" ;;
                dnf) _fedora_patched_build xwayland-satellite "Monolith's xwayland-satellite patch" "${sp[@]}" ;;
            esac
        fi
    fi
    if niri_all_patched; then
        echo "  niri: patched; ready after you log out and in again"
    elif [ "${OPT_NIRI_EXTRAS:-false}" = true ] && niri_extras_patched && { ! niri_hdmi_wanted || hdmi_patched; }; then
        echo -e "  ${C_YELLOW}niri patches:${RESET} niri is patched, but xwayland-satellite still isn't: X11 apps' own minimise and maximise buttons do nothing"
    else
        # (repeated on the last page: an update that put a plain niri in took HDMI scaling away unsaid)
        if niri_hdmi_wanted && ! hdmi_patched; then
            install_warn "$(T "niri couldn't be patched again, so HDMI scaling is off for now. What went wrong: {}" "${XDG_STATE_HOME:-$HOME/.local/state}/monolith/niri-patched-build.log")"
        else
            install_warn "$(T "niri couldn't be patched again: minimising and dragging windows across screens work as in plain niri for now. What went wrong: {}" "${XDG_STATE_HOME:-$HOME/.local/state}/monolith/niri-patched-build.log")"
        fi
    fi
    satellite_missing_say
    return 0
}

_niri_patches_gentoo() { _gentoo_user_patch_build gui-wm/niri "niri patches" "$@"; }

# Portage's user patches for the installed version of a package, and it emerged again (they stay
# for rebuilds of that version); ones that don't fit are taken out again, and what was there comes back
# (hdmi.sh: _gentoo_patches_in). 1: it couldn't be done
_gentoo_user_patch_build() {
    local atom="$1" what="$2"; shift 2
    local cat="${atom%/*}" pn="${atom#*/}" pkg ver dir
    pkg=$(ls -d /var/db/pkg/$cat/$pn-[0-9]* 2>/dev/null | tail -1)
    [ -n "$pkg" ] || { echo -e "  ${C_YELLOW}$what:${RESET} $pn isn't installed"; return 0; }
    ver="${pkg##*/$pn-}"; ver="${ver%-r[0-9]*}"
    dir="/etc/portage/patches/$cat/$pn-$ver"
    echo -e "\n\e[36m[ INFO ]\e[0m Building $pn $ver with Monolith's patches"
    if ! _gentoo_patches_in "$dir" "$@"; then
        echo -e "  ${C_YELLOW}$what:${RESET} the patches couldn't be put in $dir; nothing changed"
        return 1
    fi
    # (faster than its own release profile: no link-time optimisation or debug info; the build is
    # for this PC. Portage's per-package environment, so only these packages get it)
    local envf pkgenv
    if envf="$(portage_conf_file env monolith-fast-rust.conf)" && pkgenv="$(portage_conf_file package.env monolith)"; then
        printf '%s\n' "# Written by the Monolith installer: its patched Rust packages built faster (no LTO or debug info)." \
            'CARGO_PROFILE_RELEASE_LTO="false"' 'CARGO_PROFILE_RELEASE_DEBUG="false"' 'CARGO_PROFILE_RELEASE_CODEGEN_UNITS="16"' | sudo tee "$envf" >/dev/null
        sudo touch "$pkgenv"
        sudo grep -qx "$cat/$pn monolith-fast-rust.conf" "$pkgenv" 2>/dev/null || echo "$cat/$pn monolith-fast-rust.conf" | sudo tee -a "$pkgenv" >/dev/null
    fi
    # (~: that version at any revision, the installed one being -r1 say)
    if ! sudo emerge --oneshot --ask=n "~$cat/$pn-$ver"; then
        # (patches that don't fit this version, say: the ones put there now taken out again)
        _gentoo_patches_undo
        echo -e "  ${C_YELLOW}$what:${RESET} building $pn $ver with the patches failed (Portage says why above; they may not fit this version); left as it was"
        return 1
    fi
    _gentoo_patches_keep
}
