#!/usr/bin/env bash

# (ui.sh's and wizard.sh's, which come after this in the installer and take these two's place: for
# what uses this file without them)
declare -f T >/dev/null || T() { local out="$1"; shift; while [ $# -gt 0 ]; do out="${out/\{\}/"$1"}"; shift; done; printf '%s' "$out"; }
declare -f install_warn >/dev/null || install_warn() { printf '  [ WARN ] %s\n' "$1"; }

detect_init_system() {
    # (OpenBSD: rc.d, run with rcctl)
    [ "$(uname -s)" = OpenBSD ] && { echo rcctl; return; }
    # (FreeBSD: rc.d, switched on in rc.conf with sysrc, run with service)
    [ "$(uname -s)" = FreeBSD ] && { echo fbsdrc; return; }
    # what runs as PID 1 says it for sure (Artix: whichever of OpenRC, runit, dinit or s6 it was
    # installed with, the others' folders possibly there too); the folders and commands otherwise
    case "$(cat /proc/1/comm 2>/dev/null)" in
        systemd) echo systemd; return ;;
        openrc-init) echo openrc; return ;;
        runit) echo runit; return ;;
        dinit) echo dinit; return ;;
        s6-svscan) echo s6; return ;;
    esac
    if [[ -d /run/systemd/system ]] || command -v systemctl &>/dev/null; then
        echo "systemd"
    elif command -v openrc-init &>/dev/null || [[ -d /run/openrc ]] || { [ -f /etc/alpine-release ] && command -v rc-update &>/dev/null; }; then
        echo "openrc"
    elif command -v dinit &>/dev/null || [[ -d /etc/dinit.d ]]; then
        echo "dinit"
    elif command -v runit &>/dev/null || [[ -d /run/runit ]]; then
        echo "runit"
    elif command -v s6-svscan &>/dev/null; then
        echo "s6"
    else
        echo "generic"
    fi
}

# (a third argument "later": set to start at boot, not started now. The login screen is: started
# in the middle of the install it took the screen from the installer, which went on unseen)
# runit's folders: Artix's (/etc/runit/sv, switched on in /etc/runit/runsvdir/default, which is
# what runs) or Void's (/etc/sv, into /var/service; a Void that hasn't booted yet, set up from a
# chroot, has no /var/service: its default runlevel's folder then, as Void's handbook says)
runit_dirs() {
    if [ -d /etc/runit/sv ]; then echo "/etc/runit/sv /etc/runit/runsvdir/default"
    elif [ -d /var/service ]; then echo "/etc/sv /var/service"
    else echo "/etc/sv /etc/runit/runsvdir/default"; fi
}

# the first of these service names this system has (Gentoo's Bluetooth is "bluetooth", Artix's
# "bluetoothd"); the first when none is found
service_pick() {
    local init_sys="$1" n sv on; shift
    read -r sv on <<< "$(runit_dirs)"
    for n in "$@"; do
        case "$init_sys" in
            openrc) [ -e "/etc/init.d/$n" ] && { echo "$n"; return; } ;;
            runit) [ -d "$sv/$n" ] && { echo "$n"; return; } ;;
            # (Chimera keeps the system's services in /usr/lib/dinit.d)
            dinit) { [ -e "/etc/dinit.d/$n" ] || [ -e "/usr/lib/dinit.d/$n" ]; } && { echo "$n"; return; } ;;
            s6) { [ -d "/etc/s6/sv/$n" ] || [ -d "/etc/s6/sv/$n-srv" ]; } && { echo "$n"; return; } ;;
            *) echo "$1"; return ;;
        esac
    done
    echo "$1"
}

# runit can't switch a service on without starting it: the ones for later (the login screen) are
# switched on at the very end, after the finish screen, or just before a restart
SVC_LATER=()
# (and the login managers SDDM takes over from, disable_system_service: off only once SDDM is there)
SVC_LATER_OFF=()
enable_later_services() {
    [ ${#SVC_LATER[@]} -gt 0 ] || return 0
    local s sv on left=()
    read -r sv on <<< "$(runit_dirs)"
    for s in "${SVC_LATER[@]}"; do
        runit_on "$s" || left+=("$s")
    done
    for s in "${SVC_LATER_OFF[@]}"; do
        [ -e "$on/sddm" ] && [ -L "$on/$s" ] || continue
        sudo -n rm -f "$on/$s" 2>/dev/null || sudo rm -f "$on/$s"
    done
    # (one that couldn't be stays in the list)
    SVC_LATER=("${left[@]}")
    [ ${#left[@]} -gt 0 ] || SVC_LATER_OFF=()
}

# a runit service switched on (its link; that starts it too). A link of that name pointing nowhere is
# said and left: a new one can't go over it, and it may be yours. 1: it isn't on
runit_on() {
    local s="$1" sv on
    read -r sv on <<< "$(runit_dirs)"
    [ -e "$on/$s" ] && return 0
    if [ -L "$on/$s" ]; then
        install_warn "$(T "The service {} isn't switched on: {} points to {}, which isn't there. If that link isn't one you need, run: {}" \
            "$s" "$on/$s" "$(readlink "$on/$s")" "sudo ln -sfn $sv/$s $on/$s")"
        return 1
    fi
    sudo -n ln -s "$sv/$s" "$on/$s" 2>/dev/null || sudo ln -s "$sv/$s" "$on/$s" 2>/dev/null && return 0
    install_warn "$(T "The service {} couldn't be switched on. To do it yourself: {}" "$s" "sudo ln -s $sv/$s $on/")"
    return 1
}

# is there a service of this name to switch on? (one that isn't installed is nothing to report)
unit_here() {
    systemctl cat "$1.service" >/dev/null 2>&1 || [ -e "/usr/lib/systemd/system/$1.service" ] || [ -e "/etc/systemd/system/$1.service" ]
}
dinit_here() { [ -e "/etc/dinit.d/$1" ] || [ -e "/usr/lib/dinit.d/$1" ]; }

# a dinit service set to start at boot, without starting it now: what `dinitctl enable` does, by hand.
# The service file is in /etc/dinit.d, or in /usr/lib/dinit.d on Chimera. 1: it isn't set to
dinit_boot_link() {
    local s="$1" f="../$1"
    [ -d /etc/dinit.d/boot.d ] && dinit_here "$s" || return 1
    [ -e "/etc/dinit.d/$s" ] || f="/usr/lib/dinit.d/$s"
    [ -e "/etc/dinit.d/boot.d/$s" ] || sudo ln -s "$f" "/etc/dinit.d/boot.d/$s" 2>/dev/null
}

# (what a service's command said, for the warnings: SVC, WHAT IT SAID)
svc_warn_boot() { install_warn "$(T "The service {} couldn't be set to start at boot: {}" "$1" "$(head -n 1 <<< "${2:-?}")")"; }
svc_warn_now() { install_warn "$(T "The service {} couldn't be started: {}" "$1" "$(head -n 1 <<< "${2:-?}")")"; }

enable_system_service() {
    local svc="$1"
    local init_sys="$2"
    local now=true err
    [ "$3" = later ] && now=false

    case "$init_sys" in
        systemd)
            # (masked: you, or another program (TLP masks power-profiles-daemon), don't want it)
            case "$(systemctl is-enabled "$svc.service" 2>/dev/null)" in masked*) return 0 ;; esac
            if ! sudo systemctl enable "$svc.service" 2>/dev/null && ! err="$(sudo systemctl enable -f "$svc.service" 2>&1)"; then
                unit_here "$svc" || return 0
                svc_warn_boot "$svc" "$err"
            fi
            # (started on its own: a failed start was hidden behind the boot setting that worked. Not where
            # systemd isn't running, a system being set up from a chroot)
            if [ "$now" = true ] && [ -d /run/systemd/system ]; then
                err="$(sudo systemctl start "$svc.service" 2>&1)" || svc_warn_now "$svc" "$err"
            fi
            ;;
        openrc)
            if [ ! -e "/etc/init.d/$svc" ] && [ -e /etc/init.d/display-manager ] && [ -f "/usr/bin/$svc" ]; then
                # Gentoo has no per-display-manager service: it's "display-manager", told which one
                # to run in /etc/conf.d/display-manager
                if grep -q '^DISPLAYMANAGER=' /etc/conf.d/display-manager 2>/dev/null; then
                    sudo sed -i "s/^DISPLAYMANAGER=.*/DISPLAYMANAGER=\"$svc\"/" /etc/conf.d/display-manager
                else
                    echo "DISPLAYMANAGER=\"$svc\"" | sudo tee -a /etc/conf.d/display-manager >/dev/null
                fi
                svc=display-manager
            fi
            sudo rc-update add "$svc" default 2>/dev/null || true
            [ "$now" = true ] && { sudo rc-service "$svc" start 2>/dev/null || true; }
            ;;
        dinit)
            if [ "$now" = false ] && dinit_boot_link "$svc"; then return 0; fi
            # (enable: at boot, and started now)
            err="$(sudo dinitctl enable "$svc" 2>&1)" && return 0
            dinit_here "$svc" || return 0
            # (a start that works says nothing about the next boot: that's looked at on its own)
            dinit_boot_link "$svc" || svc_warn_boot "$svc" "$err"
            if [ "$now" = true ]; then
                err="$(sudo dinitctl start "$svc" 2>&1)" || svc_warn_now "$svc" "$err"
            fi
            ;;
        runit)
            local sv on
            read -r sv on <<< "$(runit_dirs)"
            if [ -d "$sv/$svc" ]; then
                if [ "$now" = true ]; then
                    runit_on "$svc" || true
                else
                    SVC_LATER+=("$svc")
                fi
            fi
            ;;
        fbsdrc)
            [ -e "/etc/rc.d/$svc" ] || [ -e "/usr/local/etc/rc.d/$svc" ] || return 0
            sudo sysrc "${svc}_enable=YES" >/dev/null 2>&1 || true
            [ "$now" = true ] && { sudo service "$svc" start >/dev/null 2>&1 || true; }
            ;;
        rcctl)
            [ -e "/etc/rc.d/$svc" ] || return 0
            sudo rcctl enable "$svc" 2>/dev/null || true
            [ "$now" = true ] && { sudo rcctl start "$svc" >/dev/null 2>&1 || true; }
            ;;
        s6)
            if command -v s6 >/dev/null 2>&1; then
                # Artix's s6 (s6-frontend), as its package hook does it: by the service's name,
                # which is its pipeline's (sddm: sddm-srv and its sddm-log), with what it needs
                # (elogind, dbus): without them the set doesn't commit
                sudo s6 set enable --pull-dependencies "$svc" >/dev/null 2>&1 || true
                { sudo s6 set commit && sudo s6 live install; } >/dev/null 2>&1 || true
                [ "$now" = true ] && { sudo s6-rc -u change "$svc" >/dev/null 2>&1 || true; }
            else
                sudo s6-rc-bundle-update -b add default "$svc" 2>/dev/null || true
            fi
            ;;
        *)
            true
            ;;
    esac
}

# (a third argument "later": from the next boot on, the running one left alone. The login manager
# that SDDM takes over from is: stopped now, the session the installer runs in would end with it)
disable_system_service() {
    local svc="$1"
    local init_sys="$2"
    local now=true
    [ "$3" = later ] && now=false

    case "$init_sys" in
        systemd)
            { [ "$now" = true ] && sudo systemctl disable --now "$svc.service" 2>/dev/null; } || sudo systemctl disable "$svc.service" 2>/dev/null || sudo systemctl disable "$svc" 2>/dev/null || true
            ;;
        openrc)
            [ "$now" = true ] && { sudo rc-service "$svc" stop 2>/dev/null || true; }
            sudo rc-update del "$svc" default 2>/dev/null || true
            ;;
        dinit)
            if [ "$now" = true ]; then
                sudo dinitctl stop "$svc" 2>/dev/null || true
                sudo dinitctl disable "$svc" 2>/dev/null || true
            else
                # (its boot link only: `dinitctl disable` stops what nothing else asks for)
                sudo rm -f "/etc/dinit.d/boot.d/$svc" 2>/dev/null || true
            fi
            ;;
        runit)
            local sv on
            read -r sv on <<< "$(runit_dirs)"
            if [ "$now" != true ]; then
                SVC_LATER_OFF+=("$svc")
            elif [ -L "$on/$svc" ] || [ -d "$on/$svc" ]; then
                sudo sv down "$svc" >/dev/null 2>&1 || true
                sudo rm -f "$on/$svc" 2>/dev/null || true
            fi
            ;;
        fbsdrc)
            { [ -e "/etc/rc.d/$svc" ] || [ -e "/usr/local/etc/rc.d/$svc" ]; } || return 0
            [ "$now" = true ] && { sudo service "$svc" stop >/dev/null 2>&1 || true; }
            sudo sysrc "${svc}_enable=NO" >/dev/null 2>&1 || true
            ;;
        rcctl)
            [ -e "/etc/rc.d/$svc" ] || return 0
            [ "$now" = true ] && { sudo rcctl stop "$svc" >/dev/null 2>&1 || true; }
            sudo rcctl disable "$svc" 2>/dev/null || true
            ;;
        s6)
            if command -v s6 >/dev/null 2>&1; then
                [ -d "/etc/s6/sv/$svc" ] || [ -d "/etc/s6/sv/$svc-srv" ] || return 0
                [ "$now" = true ] && { sudo s6-rc -d change "$svc" >/dev/null 2>&1 || true; }
                sudo s6 set disable "$svc" >/dev/null 2>&1 || true
                { sudo s6 set commit && sudo s6 live install; } >/dev/null 2>&1 || true
            else
                sudo s6-rc-bundle-update -b del default "$svc" 2>/dev/null || true
            fi
            ;;
        *)
            true
            ;;
    esac
}

enable_user_service() {
    local svc="$1"
    local init_sys="$2"

    case "$init_sys" in
        systemd)
            systemctl --user daemon-reload 2>/dev/null || true
            systemctl --user enable --now "$svc.service" 2>/dev/null || systemctl --user enable "$svc.service" 2>/dev/null || true
            ;;
        dinit)
            dinitctl --user enable "$svc" 2>/dev/null || dinitctl --user start "$svc" 2>/dev/null || true
            ;;
        *)
            true
            ;;
    esac
}

setup_services() {
    local init_sys
    init_sys=$(detect_init_system)

    if [[ "$init_sys" == "systemd" ]]; then
        systemctl --user enable pipewire.socket pipewire-pulse.socket wireplumber.service 2>/dev/null || true
        systemctl --user start pipewire.socket pipewire-pulse.socket wireplumber.service 2>/dev/null || true
    fi

    # OpenRC (Gentoo): elogind (the seat niri and the login screen run on, and who may suspend
    # or shut down) and D-Bus aren't in any runlevel on a fresh install; Gentoo's guides say to add
    # them. Only when they're installed (someone on seatd has no elogind)
    if [ "$init_sys" = openrc ]; then
        if [ -e /etc/init.d/elogind ] && ! rc-update show 2>/dev/null | grep -qE '^[[:space:]]*elogind[[:space:]]'; then
            sudo rc-update add elogind boot 2>/dev/null || true
        fi
        if [ -e /etc/init.d/dbus ] && ! rc-update show 2>/dev/null | grep -qE '^[[:space:]]*dbus[[:space:]]'; then
            sudo rc-update add dbus default 2>/dev/null || true
            sudo rc-service dbus start 2>/dev/null || true
        fi
    fi

    # runit (Void): D-Bus and elogind (the seat niri and the login screen run on, and who may
    # suspend or shut down) aren't switched on by a base install; Void's handbook says to
    if [ "$init_sys" = runit ]; then
        local s
        for s in dbus elogind; do enable_system_service "$(service_pick "$init_sys" "$s")" "$init_sys"; done
    fi

    # OpenBSD: D-Bus (messagebus), the power daemon (apmd: battery, sleep, the CPU's speed) and the
    # seat niri and mango run on (seatd). Its network is its own (hostname.if): nothing else here
    if [ "$init_sys" = rcctl ]; then
        local s
        for s in messagebus apmd seatd; do enable_system_service "$s" rcctl; done
        # (apmd: the CPU's speed set by the load, as power-profiles-daemon's "balanced")
        [ -n "$(rcctl get apmd flags 2>/dev/null)" ] || sudo rcctl set apmd flags -A >/dev/null 2>&1 || true
        # (seatd: the seat's users are the _seatd group's; you join it, taking effect at your next login)
        # (shutting down and restarting from Monolith's menus: shutdown(8) is root's and the
        # _shutdown group's, and that group allows nothing else; you join it too)
        local g
        for g in _seatd _shutdown; do
            if grep -q "^$g:" /etc/group 2>/dev/null && ! id -Gn | tr ' ' '\n' | grep -qx "$g"; then
                sudo usermod -G "$g" "$(id -un)" 2>/dev/null || true
            fi
        done
        openbsd_autostart
        return 0
    fi

    # FreeBSD: D-Bus, the seat the desktops run on (seatd), the CPU's speed set by the load (powerd),
    # and the graphics driver for the card (drm-kmod's: amdgpu, i915kms), loaded at every boot.
    # Its network is its own (rc.conf): nothing else here
    if [ "$init_sys" = fbsdrc ]; then
        local s
        for s in dbus seatd powerd; do enable_system_service "$s" fbsdrc; done
        fbsd_gpu_driver
        fbsd_evdev_mask
        # (video: the graphics card and the backlight; operator: shutting down and restarting from
        # Monolith's menus, shutdown(8) being root's and operator's. From your next login)
        local g
        for g in video operator; do
            if grep -q "^$g:" /etc/group 2>/dev/null && ! id -Gn | tr ' ' '\n' | grep -qx "$g"; then
                sudo pw groupmod "$g" -m "$(id -un)" 2>/dev/null || true
            fi
        done
        return 0
    fi

    enable_user_service "easyeffects" "$init_sys"
    # (switched off on the Packages page: one that's here already is left as it is, started or not.
    # The same for power profiles and Bluetooth below)
    svc_off() { declare -f pick_of >/dev/null && [ "$(pick_of "$1")" = x ]; }
    if svc_off networkmanager; then
        echo "  NetworkManager is switched off on the Packages page: its service is left as it is"
    else
        setup_network_service "$init_sys"
    fi
    # (Fedora 41 and later: tuned-ppd stands in for power-profiles-daemon, same D-Bus interface)
    if svc_off power-profiles-daemon; then :
    elif [ -e /usr/lib/systemd/system/tuned-ppd.service ] && [ ! -e /usr/lib/systemd/system/power-profiles-daemon.service ]; then
        enable_system_service "tuned-ppd" "$init_sys"
    else
        enable_system_service "power-profiles-daemon" "$init_sys"
    fi
    # Bluetooth (the Bluetooth menu): bluez is installed, but its service is off by default on most
    # systems. Only on a PC with a Bluetooth adapter
    if compgen -G "/sys/class/bluetooth/*" >/dev/null && ! svc_off bluez; then
        enable_system_service "$(service_pick "$init_sys" bluetooth bluetoothd)" "$init_sys"
    fi
}

# Debian's own ways to be online, beside NetworkManager (its package starts by itself there):
# connections named in /etc/network/interfaces, which NetworkManager leaves alone (what Debian's
# installer writes when no desktop was picked), and systemd-networkd, which it would fight. Ubuntu's
# NetworkManager keeps off what networkd does by itself. Only said: the connection is yours
NET_IFACES="${MONOLITH_NET_IFACES:-/etc/network/interfaces}"
net_debian_note() {
    local names
    names="$(cat "$NET_IFACES" "$NET_IFACES".d/* 2>/dev/null | awk '$1 == "iface" && $2 != "lo" && !s[$2]++ { printf "%s%s", (n++ ? ", " : ""), $2 }')"
    if [ -n "$names" ]; then
        install_warn "$(T "{} sets up {}, so the network menu can't change that (you stay online). To hand it over: put a # before its lines there, restart the PC, then pick the network in the menu (a Wi-Fi's password is in those lines)." "$NET_IFACES" "$names")"
    elif systemctl is-enabled -q systemd-networkd.service 2>/dev/null && ! grep -qs '^ID=ubuntu' "$OS_RELEASE"; then
        install_warn "$(T "NetworkManager (the network menu's) starts at the next boot, alongside {}: two network services fight over the connection. Take the other one out before you restart: {}" "systemd-networkd" "sudo systemctl disable systemd-networkd")"
    fi
}

# systemd: what keeps this PC online while NetworkManager isn't running (systemd-networkd, iwd, dhcpcd,
# connman, netctl: how a hand-made Arch often is), a line each; nothing: it's offline, or nobody's
# known. NetworkManager was started beside them, and its wpa_supplicant took the Wi-Fi card from iwd:
# the connection dropped in the middle of an install, the Wi-Fi's settings as good as ever
NET_RUN="${MONOLITH_NET_RUN:-/run/systemd/netif/links}"
net_systemd_others() {
    local u dev ix
    dev="$( { ip route show default; ip -6 route show default; } 2>/dev/null | sed -n 's/.* dev \([^ ]*\).*/\1/p' | head -n 1)"
    [ -n "$dev" ] || return 0
    while read -r u _; do
        case "$u" in
            '') ;;
            systemd-networkd.service)
                # (it runs on many systems with nothing to look after: only when this connection is its)
                ix="$(cat "/sys/class/net/$dev/ifindex" 2>/dev/null)"
                grep -qs '^ADMIN_STATE=configur' "$NET_RUN/${ix:-none}" && printf '%s\n' systemd-networkd.socket "$u" ;;
            *) printf '%s\n' "$u" ;;
        esac
    done < <(systemctl list-units --plain --no-legend --state=active 'systemd-networkd.service' 'iwd.service' 'dhcpcd.service' 'dhcpcd@*.service' 'connman.service' 'netctl@*.service' 'netctl-auto@*.service' 'wpa_supplicant@*.service' 2>/dev/null)
}
# (NetworkManager told to use iwd for Wi-Fi: the two get on)
net_uses_iwd() { grep -rqsE '^[[:space:]]*wifi\.backend[[:space:]]*=[[:space:]]*iwd' /etc/NetworkManager /usr/lib/NetworkManager /run/NetworkManager; }

# NetworkManager (the network menu's) next to another network service (OpenRC: dhcpcd, or netifrc's
# net.eth0 and the like; runit: dhcpcd and wpa_supplicant, what a fresh Void is online with) and the
# two fight over the connection. Looked at on every run, and never started while the other one is
# still set to: how to switch over is said
setup_network_service() {
    local init_sys="$1" others="" names nm sv on o cmd="" back=""
    # (its name: NetworkManager, or networkmanager on Alpine)
    nm="$(service_pick "$init_sys" NetworkManager networkmanager)"
    read -r sv on <<< "$(runit_dirs)"
    # (iwd isn't one: NetworkManager can use it for Wi-Fi. Every runlevel a service is in: Alpine's
    # own, networking, is in boot, and one can be in several)
    case "$init_sys" in
        # (openSUSE set up as a server: wicked)
        systemd) systemctl is-enabled -q wicked.service 2>/dev/null && ! systemctl is-enabled -q NetworkManager.service 2>/dev/null && others="wicked " ;;
        # (Chimera's own is dhcpcd)
        dinit) for o in dhcpcd connmand connman; do [ -e "${MONOLITH_DINIT_BOOT:-/etc/dinit.d/boot.d}/$o" ] && others+="$o "; done
            dinitctl is-started "$nm" >/dev/null 2>&1 && others="" ;;
        openrc) others=$(rc-update show 2>/dev/null | awk '{for (i = 3; i <= NF; i++) if ($i != "|") print $1 "@" $i}' | grep -E '^(dhcpcd|net\.[^l][^@]*|net\.l[^o][^@]*|connman|wpa_supplicant|networking)@' | tr '\n' ' ') ;;
        runit) for o in dhcpcd wpa_supplicant connmand; do [ -e "$on/$o" ] && others+="$o "; done ;;
    esac
    if [ "$init_sys" = systemd ] && [ -z "$others" ]; then
        names="$(net_systemd_others | tr '\n' ' ')"; names="${names% }"
        if ! systemctl is-active -q NetworkManager.service 2>/dev/null; then
            if [ -n "$names" ]; then
                o="${names//.service/}"; o="${o//systemd-networkd.socket /}"
                install_warn "$(T "NetworkManager (the network menu's) isn't switched on: {} keeps you online, and the two would fight over the connection. To switch over: {}. Offline after that? Back again with: {}" \
                    "${o// /, }" "sudo systemctl disable --now $names && sudo systemctl enable --now NetworkManager" "sudo systemctl disable --now NetworkManager && sudo systemctl enable --now $names")"
                return 0
            fi
        # (both at once, as an earlier install could leave them)
        elif [ -n "$names" ] && ! { [ "$names" = iwd.service ] && net_uses_iwd; } && [ "${PM_NAME:-}" != apt ]; then
            o="${names//.service/}"; o="${o//systemd-networkd.socket /}"
            install_warn "$(T "NetworkManager runs alongside {}: two network services fight over the connection, and it can drop. Take the other one out with: {}. A Wi-Fi set up there is picked again in the network menu." "${o// /, }" "sudo systemctl disable --now $names")"
        fi
    fi
    if [ "$init_sys" = dinit ] && [ -n "$others" ]; then
        names="${others% }"
        install_warn "$(T "NetworkManager (the network menu's) isn't switched on: {} keeps you online, and the two would fight over the connection. To switch over: {}. Offline after that? Back again with: {}" \
            "$names" "sudo dinitctl disable $names && sudo dinitctl enable $nm" "sudo dinitctl disable $nm && sudo dinitctl enable $names")"
        return 0
    fi
    if [ -z "$others" ]; then
        enable_system_service "$nm" "$init_sys"
        [ "${PM_NAME:-}" = apt ] && net_debian_note
        return 0
    fi
    # (one "network" service on openSUSE, theirs or NetworkManager's: switching over takes the
    # connection down, so it's yours to do)
    if [ "$init_sys" = systemd ]; then
        install_warn "$(T "NetworkManager (the network menu's) isn't switched on: {} keeps you online, and the two would fight over the connection. To switch over: {}. Offline after that? Back again with: {}" \
            "wicked" "sudo systemctl disable --now wicked && sudo systemctl enable --now NetworkManager" "sudo systemctl disable --now NetworkManager && sudo systemctl enable --now wicked")"
        return 0
    fi
    names="$(tr ' ' '\n' <<< "$others" | sed -e 's/@.*//' -e '/^$/d' | sort -u | tr '\n' ' ')"; names="${names% }"
    if [ "$init_sys" = runit ]; then
        for o in $others; do
            cmd+="sudo rm $on/$o && "
            back+=" && sudo ln -s $sv/$o $on/"
        done
        if [ -e "$on/$nm" ]; then
            echo -e "  \e[33m[ WARN ]\e[0m NetworkManager runs alongside $names. Two network services fight over the connection: take the other one out with"
            echo -e "         \e[1m${cmd% && }\e[0m"
            return 0
        fi
        [ -d "$sv/$nm" ] || return 0
        # (switching a service on starts it there: not even at the end, the choice is yours)
        install_warn "$(T "NetworkManager (the network menu's) isn't switched on: {} keeps you online, and the two would fight over the connection. To switch over: {}. Offline after that? Back again with: {}" \
            "$names" "${cmd}sudo ln -s $sv/$nm $on/" "sudo rm $on/$nm$back")"
        return 0
    fi
    for o in $others; do cmd+="sudo rc-update del ${o%@*} ${o#*@} && "; done
    enable_system_service "$nm" "$init_sys" later
    if rc-service "$nm" status >/dev/null 2>&1; then
        echo -e "  \e[33m[ WARN ]\e[0m NetworkManager runs alongside $names. Two network services fight over the connection: take the other one out with"
        echo -e "         \e[1m${cmd% && }\e[0m"
    else
        install_warn "$(T "NetworkManager (the network menu's) starts at the next boot, alongside {}: two network services fight over the connection. Take the other one out before you restart: {}" "$names" "${cmd% && }")"
    fi
}

# FreeBSD: the keyboard and mouse as evdev devices only, as the Handbook has it for libinput: X's
# login screen and the desktops read them there; set now and at every boot. One you set yourself stays
# (now too: it would be back at the next boot anyway), and what to change is said
fbsd_evdev_mask() {
    local conf=/etc/sysctl.conf kept
    kept="$(sed -n 's/^[[:space:]]*kern\.evdev\.rcpt_mask[[:space:]]*=[[:space:]]*\([^[:space:]#]*\).*/\1/p' "$conf" 2>/dev/null | tail -n 1)"
    case "$kept" in
        "" | 12 | 0xc | 0xC) ;;
        *)
            install_warn "$(T "{} sets kern.evdev.rcpt_mask to {}; the desktops read the keyboard and mouse best with 12. Yours is kept. If they don't respond there: {}" \
                "$conf" "$kept" "sudo sed -i .before-monolith 's/^[[:space:]]*kern\\.evdev\\.rcpt_mask.*/kern.evdev.rcpt_mask=12/' $conf")"
            return 0 ;;
    esac
    [ "$(sysctl -n kern.evdev.rcpt_mask 2>/dev/null)" = 12 ] || sudo sysctl kern.evdev.rcpt_mask=12 >/dev/null 2>&1 || true
    if [ -z "$kept" ]; then
        # (a last line without its end isn't written on to)
        { [ -s "$conf" ] && [ -n "$(tail -c 1 "$conf")" ] && echo; echo 'kern.evdev.rcpt_mask=12'; } | sudo tee -a "$conf" >/dev/null || true
    fi
    if [ "$(sysctl -n kern.evdev.rcpt_mask 2>/dev/null)" != 12 ] || ! grep -qs 'kern\.evdev\.rcpt_mask' "$conf"; then
        install_warn "$(T "kern.evdev.rcpt_mask couldn't be set to 12 (now, and in {}): the keyboard and mouse may not respond in the desktop." "$conf")"
    fi
}

# FreeBSD: the kernel's graphics drivers for the cards here (drm-kmod), each card looked at on its own
# (a laptop with two): in rc.conf's kld_list, and loaded now when it isn't yet. AMD: amdgpu; Intel:
# i915kms. A radeonkms already there (a card older than GCN, which amdgpu doesn't take) is kept.
# NVIDIA's is its own package (nvidia-drm-kmod): said, not done
fbsd_gpu_driver() {
    local line drvs="" d list nv=false err
    while IFS= read -r line; do
        case "$line" in
            *"Advanced Micro Devices"* | *AMD* | *ATI*) drvs+="amdgpu"$'\n' ;;
            *Intel*) drvs+="i915kms"$'\n' ;;
            *NVIDIA* | *nvidia*) nv=true ;;
        esac
    done < <(pciconf -lv 2>/dev/null | awk '/^[a-z]/ {v = /^vgapci/} v && /vendor/ {print}')
    list=" $(sysrc -n kld_list 2>/dev/null) "
    case "$list" in *" radeonkms "*) drvs="${drvs//amdgpu/radeonkms}" ;; esac
    if [ "$nv" = true ] && [[ "$list" != *nvidia* ]]; then
        install_warn "NVIDIA graphics: install nvidia-drm-kmod and add nvidia-drm to kld_list in /etc/rc.conf (see the FreeBSD Handbook)"
    fi
    for d in $(sort -u <<< "$drvs"); do
        case "$list" in
            *" $d "* | *"/$d.ko "*) ;;
            *) err="$(sudo sysrc "kld_list+=$d" 2>&1)" || svc_warn_boot "$d" "$err" ;;
        esac
        # (in the list isn't loaded: one that failed before is tried again)
        kldstat -q -n "$d" 2>/dev/null && continue
        err="$(sudo kldload "$d" 2>&1)" \
            || install_warn "$(T "The graphics driver {} couldn't be loaded, and the desktop needs it: {}. Install drm-kmod, then run the installer again." "$d" "$(head -n 1 <<< "$err")")"
    done
    return 0
}

# OpenBSD has no login screen of Monolith's: the desktop starts when you log in on the first
# console (ttyC0), from ~/.profile, as the README said to do by hand. The other consoles
# (Ctrl+Alt+F2 on) stay plain, a way in if the desktop won't start. Added once, between markers
# `monolith remove` takes out; the desktop is the one picked, and while it isn't installed the
# console stays a plain one (the login ended at once, back at "login:")
openbsd_autostart() {
    local prof="$HOME/.profile" wm=niri r=0
    case "${DESKTOP:-}" in mango | sway | driftwm | umbriel) wm=$DESKTOP ;; esac
    # (edit.sh: 0 a whole block, 1 none, 2 one with a marker missing)
    marked_block "$prof" '# >>> monolith autostart' '# <<< monolith autostart' || r=$?
    if [ "$r" = 0 ]; then
        # (picked again: the desktop it starts follows. Only Monolith's own line, between the markers)
        grep -q "monolith\" session $wm\$" "$prof" && grep -q "command -v $wm >/dev/null 2>&1 && exec" "$prof" && return 0
        WM="$wm" file_through "$prof" awk '
            BEGIN { wm = ENVIRON["WM"] }
            index($0, "# >>> monolith autostart") == 1 { inside = 1 }
            index($0, "# <<< monolith autostart") == 1 { inside = 0 }
            inside && /exec "\$HOME\/\.local\/bin\/monolith" session [a-z]+$/ {
                sub(/(command -v [a-z]+ >\/dev\/null 2>&1 && )?exec "\$HOME\/\.local\/bin\/monolith" session [a-z]+$/, "")
                print $0 "command -v " wm " >/dev/null 2>&1 && exec \"$HOME/.local/bin/monolith\" session " wm
                next
            }
            { print }' && return 0
    fi
    if [ "$r" != 1 ]; then
        install_warn "$(T "{} still starts the desktop picked before: Monolith's lines in it couldn't be changed. Look for \"monolith autostart\" there." "~/.profile")"
        return 0
    fi
    [ -f "$prof" ] && cp -n "$prof" "$prof.before-monolith"
    cat >> "$prof" <<EOF

# >>> monolith autostart (Monolith on the first console; \`monolith remove\` takes it out) >>>
if [ "\$(tty)" = /dev/ttyC0 ] && [ -z "\$WAYLAND_DISPLAY" ] && [ -x "\$HOME/.local/bin/monolith" ]; then
    command -v $wm >/dev/null 2>&1 && exec "\$HOME/.local/bin/monolith" session $wm
fi
# <<< monolith autostart <<<
EOF
    echo -e "  ${C_GREEN}autostart:${RESET} Monolith starts when you log in on the first console (in ~/.profile)"
}
