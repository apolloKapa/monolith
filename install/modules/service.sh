#!/usr/bin/env bash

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
enable_later_services() {
    [ ${#SVC_LATER[@]} -gt 0 ] || return 0
    local s sv on
    read -r sv on <<< "$(runit_dirs)"
    for s in "${SVC_LATER[@]}"; do
        [ -e "$on/$s" ] && continue
        sudo -n ln -s "$sv/$s" "$on/$s" 2>/dev/null || sudo ln -s "$sv/$s" "$on/$s" 2>/dev/null \
            || echo "  To start $s at boot: sudo ln -s $sv/$s $on/"
    done
    SVC_LATER=()
}

enable_system_service() {
    local svc="$1"
    local init_sys="$2"
    local now=true
    [ "$3" = later ] && now=false

    case "$init_sys" in
        systemd)
            if [ "$now" = true ]; then
                sudo systemctl enable --now "$svc.service" 2>/dev/null || sudo systemctl enable -f "$svc.service" 2>/dev/null || sudo systemctl enable "$svc.service" 2>/dev/null || true
            else
                sudo systemctl enable "$svc.service" 2>/dev/null || sudo systemctl enable -f "$svc.service" 2>/dev/null || true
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
            if [ "$now" = true ]; then
                sudo dinitctl enable "$svc" 2>/dev/null || sudo dinitctl start "$svc" 2>/dev/null || true
            elif [ -d /etc/dinit.d/boot.d ]; then
                # (at boot only: what `dinitctl enable` does, without the starting; the service
                # file is in /etc/dinit.d, or in /usr/lib/dinit.d on Chimera)
                local f="../$svc"
                [ ! -e "/etc/dinit.d/$svc" ] && [ -e "/usr/lib/dinit.d/$svc" ] && f="/usr/lib/dinit.d/$svc"
                [ -e "/etc/dinit.d/boot.d/$svc" ] || sudo ln -s "$f" "/etc/dinit.d/boot.d/$svc" 2>/dev/null || true
            else
                sudo dinitctl enable "$svc" 2>/dev/null || true
            fi
            ;;
        runit)
            local sv on
            read -r sv on <<< "$(runit_dirs)"
            if [ -d "$sv/$svc" ]; then
                if [ "$now" = true ]; then
                    [ -e "$on/$svc" ] || sudo ln -s "$sv/$svc" "$on/$svc" 2>/dev/null || true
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

disable_system_service() {
    local svc="$1"
    local init_sys="$2"

    case "$init_sys" in
        systemd)
            sudo systemctl disable --now "$svc.service" 2>/dev/null || sudo systemctl disable "$svc.service" 2>/dev/null || sudo systemctl disable "$svc" 2>/dev/null || true
            ;;
        openrc)
            sudo rc-service "$svc" stop 2>/dev/null || true
            sudo rc-update del "$svc" default 2>/dev/null || true
            ;;
        dinit)
            sudo dinitctl stop "$svc" 2>/dev/null || true
            sudo dinitctl disable "$svc" 2>/dev/null || true
            ;;
        runit)
            local sv on
            read -r sv on <<< "$(runit_dirs)"
            if [ -L "$on/$svc" ] || [ -d "$on/$svc" ]; then
                sudo sv down "$svc" >/dev/null 2>&1 || true
                sudo rm -f "$on/$svc" 2>/dev/null || true
            fi
            ;;
        fbsdrc)
            { [ -e "/etc/rc.d/$svc" ] || [ -e "/usr/local/etc/rc.d/$svc" ]; } || return 0
            sudo service "$svc" stop >/dev/null 2>&1 || true
            sudo sysrc "${svc}_enable=NO" >/dev/null 2>&1 || true
            ;;
        rcctl)
            [ -e "/etc/rc.d/$svc" ] || return 0
            sudo rcctl stop "$svc" >/dev/null 2>&1 || true
            sudo rcctl disable "$svc" 2>/dev/null || true
            ;;
        s6)
            if command -v s6 >/dev/null 2>&1; then
                [ -d "/etc/s6/sv/$svc" ] || [ -d "/etc/s6/sv/$svc-srv" ] || return 0
                sudo s6-rc -d change "$svc" >/dev/null 2>&1 || true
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
        # (the keyboard and mouse as evdev devices only, as the Handbook has it for libinput: X's
        # login screen and the desktops read them there; set now and at every boot)
        if [ "$(sysctl -n kern.evdev.rcpt_mask 2>/dev/null)" != 12 ]; then
            sudo sysctl kern.evdev.rcpt_mask=12 >/dev/null 2>&1 || true
        fi
        if ! grep -qs '^kern.evdev.rcpt_mask=' /etc/sysctl.conf; then
            echo 'kern.evdev.rcpt_mask=12' | sudo tee -a /etc/sysctl.conf >/dev/null || true
        fi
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
    # NetworkManager next to another network service (OpenRC: dhcpcd, or netifrc's net.eth0 and
    # the like) and the two fight over the connection. Not started now then: it takes over at the
    # next boot, once you've taken the other one out (said how)
    local others="" nm
    # (its name: NetworkManager, or networkmanager on Alpine)
    nm="$(service_pick "$init_sys" NetworkManager networkmanager)"
    # (iwd isn't one: NetworkManager can use it for Wi-Fi. NetworkManager already set to start:
    # sorted out before. Every runlevel looked at: Alpine's own, networking, is in boot)
    if [ "$init_sys" = openrc ] && ! rc-update show 2>/dev/null | grep -qiE '^[[:space:]]*networkmanager[[:space:]]'; then
        others=$(rc-update show 2>/dev/null | awk '$3 != "" {print $1 "@" $3}' | grep -E '^(dhcpcd|net\.[^l][^@]*|net\.l[^o][^@]*|connman|wpa_supplicant|networking)@' | tr '\n' ' ')
    fi
    # (Void: dhcpcd and wpa_supplicant are what a fresh install is online with)
    local rsv ron
    read -r rsv ron <<< "$(runit_dirs)"
    if [ "$init_sys" = runit ] && [ ! -e "$ron/NetworkManager" ]; then
        local o
        for o in dhcpcd wpa_supplicant connmand; do [ -e "$ron/$o" ] && others+="$o "; done
    fi
    if [ -n "$others" ]; then
        enable_system_service "$nm" "$init_sys" later
        echo -e "  \e[33m[ WARN ]\e[0m NetworkManager (the network menu's) is set to start at boot, alongside $(echo "${others% }" | sed 's/@[^ ]*//g')."
        echo -e "         Two network services fight over the connection: take the other one out with"
        local o
        if [ "$init_sys" = runit ]; then
            for o in $others; do echo -e "         \e[1msudo rm $ron/$o\e[0m"; done
        else
            for o in $others; do echo -e "         \e[1msudo rc-update del ${o%@*} ${o#*@}\e[0m"; done
        fi
        echo -e "         (NetworkManager then keeps you online)"
    else
        enable_system_service "$nm" "$init_sys"
    fi
    # (Fedora 41 and later: tuned-ppd stands in for power-profiles-daemon, same D-Bus interface)
    if [ -e /usr/lib/systemd/system/tuned-ppd.service ] && [ ! -e /usr/lib/systemd/system/power-profiles-daemon.service ]; then
        enable_system_service "tuned-ppd" "$init_sys"
    else
        enable_system_service "power-profiles-daemon" "$init_sys"
    fi
    # Bluetooth (the Bluetooth menu): bluez is installed, but its service is off by default on most
    # systems. Only on a PC with a Bluetooth adapter
    if compgen -G "/sys/class/bluetooth/*" >/dev/null; then
        enable_system_service "$(service_pick "$init_sys" bluetooth bluetoothd)" "$init_sys"
    fi
}

# FreeBSD: the kernel's graphics driver for the card here (drm-kmod), in rc.conf's kld_list, and
# loaded now. AMD: amdgpu; Intel: i915kms. A radeonkms already there (a card older than GCN, which
# amdgpu doesn't take) is kept. NVIDIA's is its own package (nvidia-drm-kmod): said, not done
fbsd_gpu_driver() {
    local pci drv=""
    pci=$(pciconf -lv 2>/dev/null | awk '/^vgapci/ {v=1; next} v && /vendor/ {print; v=0}')
    case "$pci" in
        *"Advanced Micro Devices"* | *AMD* | *ATI*) drv=amdgpu ;;
        *Intel*) drv=i915kms ;;
        *NVIDIA* | *nvidia*)
            echo -e "  \e[33m[ WARN ]\e[0m NVIDIA graphics: install nvidia-drm-kmod and add nvidia-drm to kld_list in /etc/rc.conf (see the FreeBSD Handbook)"
            return 0 ;;
        *) return 0 ;;
    esac
    case " $(sysrc -n kld_list 2>/dev/null) " in *" $drv "* | *" radeonkms "*) return 0 ;; esac
    sudo sysrc "kld_list+=$drv" >/dev/null 2>&1 || true
    sudo kldload "$drv" >/dev/null 2>&1 || true
}

# OpenBSD has no login screen of Monolith's: the desktop starts when you log in on the first
# console (ttyC0), from ~/.profile, as the README said to do by hand. The other consoles
# (Ctrl+Alt+F2 on) stay plain, a way in if the desktop won't start. Added once, between markers
# `monolith remove` takes out; the desktop is the one picked (niri or mango)
openbsd_autostart() {
    local prof="$HOME/.profile" wm=niri
    [ "${DESKTOP:-niri}" = mango ] && wm=mango
    if grep -q '^# >>> monolith autostart' "$prof" 2>/dev/null; then
        # (picked again: the desktop it starts follows)
        sed -i "s|monolith\" session [a-z]*\$|monolith\" session $wm|" "$prof"
        return 0
    fi
    [ -f "$prof" ] && cp -n "$prof" "$prof.before-monolith"
    cat >> "$prof" <<EOF

# >>> monolith autostart (Monolith on the first console; \`monolith remove\` takes it out) >>>
if [ "\$(tty)" = /dev/ttyC0 ] && [ -z "\$WAYLAND_DISPLAY" ] && [ -x "\$HOME/.local/bin/monolith" ]; then
    exec "\$HOME/.local/bin/monolith" session $wm
fi
# <<< monolith autostart <<<
EOF
    echo -e "  ${C_GREEN}autostart:${RESET} Monolith starts when you log in on the first console (in ~/.profile)"
}
