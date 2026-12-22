#!/usr/bin/env bash
# A look at the installer's full-screen pages with made-up data. It installs nothing, changes
# nothing and asks nothing of the system: the password page takes the word "demo", the install is
# a few sleeps.
#
#   bash install/preview.sh            the whole wizard, as on a PC without Monolith
#   bash install/preview.sh current    as on a PC that has Monolith (Update / Change / Reinstall)
#   bash install/preview.sh gentoo     Gentoo's package page (Compile / Binary / Off)
#   bash install/preview.sh fail       the install stopping halfway
#   bash install/preview.sh unavailable  desktops this system can't have, shown as Unavailable
#   MONOLITH_NO_ANIM=1 …               without the animations; --lang CODE starts in a language
INSTALL_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(dirname "$INSTALL_DIR")"
export MONOLITH_TUI_DEMO=1
KIND=install
while [ $# -gt 0 ]; do
    case "$1" in --lang) INSTALL_LANG=$2; shift ;; *) KIND=$1 ;; esac
    shift
done

BOLD=$'\e[1m'; RESET=$'\e[0m'
tui_ok() { [ -t 0 ] && [ -t 1 ] && [ "${TERM:-dumb}" != dumb ]; }
source "$INSTALL_DIR/modules/wizard.sh"
# (the apps to pick: their names and texts; nothing in it runs anything. Offered as on Arch)
BIN_DIR=/nonexistent
source "$INSTALL_DIR/modules/files.sh"
source "$INSTALL_DIR/modules/vessel.sh"; VESSEL_BIN=/nonexistent/vessel
source "$INSTALL_DIR/modules/deps.sh"
source "$INSTALL_DIR/modules/sddm.sh"
APP_PICKS_FILE=/nonexistent/app-picks
source "$INSTALL_DIR/modules/apps.sh"
app_installed() { case "$2" in kitty | firefox | thunar) return 0 ;; esac; return 1; }
trap 'wizard_stop' EXIT
trap 'wizard_stop; exit 130' INT TERM

# --- made-up data ----------------------------------------------------------------------------
TARGET_VERSION="$(cat "$PROJECT_ROOT/monolith/version.txt" 2>/dev/null || echo 0.0.0)"; TARGET_COMMIT=preview
OLD_VERSION=""; INSTALL_STATE=new
[ "$KIND" = current ] && { INSTALL_STATE=current; OLD_VERSION="7.4.0"; }
USER_NAME=you; OS_NAME="Example Linux"; CPU_INFO="Example CPU 8-Core"; GPU_INFO="Example Graphics"
PM_NAME=pacman; [ "$KIND" = gentoo ] && PM_NAME=portage
pm_has_pkg() { return 0; }; APP_AVAIL=(); apps_load
DESKTOP=bedrock; HYPR_KEYS=mine; DRIFT_KEYS=monolith; UMB_KEYS=monolith; SWAY_KEYS=monolith; NIRI_MODE=replace; WALLPAPERS=random
OPT_SDDM=true; REPLACE_DM=""; SDDM_LOOK=wallpaper; SDDM_ANIM=true; SDDM_WAYLAND=true
OPT_HDMI=false; OPT_NIRI_EXTRAS=false; OPT_VESSEL=false; IS_REINSTALL=false; UPDATE_ONLY=false; MONOLITH_STARTED=false
OTHER_SHELLS_FOUND="Waybar"; OTHER_SHELLS_ELSEWHERE=""; OPT_REPLACE_SHELLS=true
FAILED_PKGS=()
CURRENT_DM=gdm; OTHER_DMS=gdm; EARLY_DONE=()
current_login_manager() { :; }
other_shells_refresh() { case $DESKTOP in niri) OTHER_SHELLS_FOUND="Waybar" ;; *) OTHER_SHELLS_FOUND="" ;; esac; OPT_REPLACE_SHELLS=$([ -n "$OTHER_SHELLS_FOUND" ] && echo true || echo false); }
update_plan() { IS_REINSTALL=false; if [ "$1" = on ]; then NIRI_MODE=keep OPT_SDDM=false WALLPAPERS=none OPT_REPLACE_SHELLS=false; else NIRI_MODE=replace OPT_SDDM=true WALLPAPERS=random; other_shells_refresh; fi; }
other_shells_toggle() { OPT_REPLACE_SHELLS=$([ "$OPT_REPLACE_SHELLS" = true ] && echo false || echo true); }
compositor_present() { [ "${DESKTOP:-niri}" = niri ]; }
# (Bedrock: not installed yet, offered first, Linux)
bedrock_present() { return 1; }
bedrock_installable() { return 0; }
bedrock_packages() { echo "seatd libinput libdisplay-info mesa pixman libxkbcommon libdrm wayland xorg-xwayland xdg-desktop-portal-wlr "; }
compositor_name() { case "${DESKTOP:-niri}" in bedrock) echo Bedrock ;; hyprland) echo Hyprland ;; mango) echo mango ;; driftwm) echo DriftWM ;; umbriel) echo Umbriel ;; sway) echo sway ;; *) echo niri ;; esac; }
compositor_packages() { case "${DESKTOP:-niri}" in bedrock) bedrock_packages ;; hyprland) echo "hyprland xdg-desktop-portal-hyprland " ;; mango) echo "mangowm xdg-desktop-portal-wlr " ;; umbriel) echo "umbriel xdg-desktop-portal-wlr " ;; driftwm) echo "driftwm xwayland-satellite xdg-desktop-portal-wlr " ;; sway) echo "swayfx xdg-desktop-portal-wlr " ;; *) echo "niri xwayland-satellite " ;; esac; }
# (DriftWM and Umbriel: from the AUR on Arch, built from their source on the other Linux systems)
umb_installable() { return 0; }
drift_installable() { return 0; }
desktop_built() { return 1; }
# (`preview.sh unavailable`: as on a system without Hyprland or Umbriel (Chimera, say): shown as
# Unavailable, not picked)
if [ "$KIND" = unavailable ]; then
    desktop_missing() { [ "$1" = hyprland ]; }
    umb_installable() { return 1; }
    KIND=install
fi
portage_atoms() { :; }
swayfx_offered() { case "$PM_NAME" in pacman | portage | xbps) return 0 ;; *) return 1 ;; esac; }
hdmi_target() { case "${DESKTOP:-niri}" in hyprland) echo aquamarine ;; mango | bedrock) echo none ;; *) echo niri ;; esac; }
patched_rebuild_possible() { return 0; }; wm_src_partial() { return 1; }
hypr_present() { return 1; }; hypr_switched() { return 1; }; gpu_node_here() { return 0; }; vm_here() { return 1; }
PKGS=(niri xwayland-satellite qt6-wayland python matugen jq git wl-clipboard pipewire wireplumber grim procps-ng
      slurp cliphist brightnessctl playerctl ffmpeg mpv imagemagick networkmanager bluez upower power-profiles-daemon
      fontconfig noto-fonts noto-fonts-cjk noto-fonts-emoji kitty librewolf 7zip poppler udisks2 mission-center sddm qt6-svg
      qt6-multimedia xdg-desktop-portal-gtk wf-recorder cava ddcutil libnotify polkit unzip curl)
declare -A PKG_PICK=()
all_target_packages() { printf '%s\n' $(compositor_packages) "${PKGS[@]:2}"; }
pm_missing_pkgs() { local p i=0; for p in "$@"; do i=$(( i + 1 )); (( i % 3 == 0 )) && echo "$p"; done; sleep 0.6; }
pm_binary_pkgs() { local p i=0; for p in "$@"; do i=$(( i + 1 )); (( i % 4 )) && echo "$p"; done; sleep 0.6; }
pick_of_r() { REPLY=${PKG_PICK[$1]:-c}; }
pkg_needed() { [[ " qt6-wayland python matugen jq git wl-clipboard pipewire wireplumber grim procps-ng $(compositor_packages)" == *" $1 "* ]]; }
picks_save() { :; }
# (the real one asks sudo whether a password is needed: here the page is always shown)
wiz_password() {
    ui_send auth "Your password" "Monolith needs it once, to install its packages and set up the login screen. It goes to sudo and nowhere else. (Preview: type demo.)" || return 1
    case "$UI_PICK" in ok) return 0 ;; quit) return 3 ;; *) return 2 ;; esac
}

if ! wizard_start; then echo "The full-screen display can't start here (python3 and a real terminal are needed)."; exit 1; fi
wizard_run || { wizard_stop; echo "The display stopped."; cat "${WIZ_DIR:-/dev/null}/err" 2>/dev/null; exit 1; }

# --- a made-up install ------------------------------------------------------------------------
LOG=$(mktemp); trap 'wizard_stop; rm -f "$LOG"' EXIT
STEP_PLAN=("Packages")
[ "$OPT_REPLACE_SHELLS" = true ] && STEP_PLAN+=("Other shells")
STEP_PLAN+=("Monolith shell" "Apps" "$(compositor_name)")
[ "$OPT_SDDM" = true ] && STEP_PLAN+=("Login screen")
[ "$WALLPAPERS" != none ] && STEP_PLAN+=("Wallpapers")
STEP_PLAN+=("Settings" "Services")
ui_send progress "$(T "Installing Monolith {}" "$TARGET_VERSION")" "$LOG" "" "$(IFS=$'\x1d'; printf '%s' "${STEP_PLAN[*]}")" || exit 1
n=0
for s in "${STEP_PLAN[@]}"; do
    ui_send step "$s" || exit 1
    printf '\n==> %s\n' "$s" >> "$LOG"
    for i in 1 2 3 4 5 6 7 8; do
        n=$(( n + 1 ))
        case $s in
            Packages) printf '(%d/8) installing %s\n' "$i" "${PKGS[$(( n % ${#PKGS[@]} ))]}" >> "$LOG" ;;
            "Monolith shell") printf 'copying shell files … %d%%\n' $(( i * 12 )) >> "$LOG" ;;
            Wallpapers) printf 'wallpaper %d of 8 downloaded\n' "$i" >> "$LOG" ;;
            *) printf '%s: part %d done\n' "$s" "$i" >> "$LOG" ;;
        esac
        sleep "${PREVIEW_PACE:-0.18}"
        if [ "$KIND" = fail ] && [ "$s" = "Monolith shell" ] && [ "$i" = 5 ]; then
            echo "error: the download stopped (made up)" >> "$LOG"
            wizard_failed "Its new shell could not be downloaded or built. The shell you have stays as it was." \
                "$(T "What went wrong is in {}" "$LOG")" "Try again later with: monolith install --update"
            wizard_stop
            echo "Preview over (the failed install). Nothing was installed or changed."
            exit 0
        fi
    done
done
wizard_done
wizard_stop
echo "Preview over (picked: ${DONE_PICK:-nothing}). Nothing was installed or changed."
