#!/bin/sh
# A small program Monolith can use, installed with this system's own package manager, in a terminal
# that asks for the password: get-tool.sh dnsmasq|openrgb
# (its name differs on some; NixOS has its packages in its own configuration: said, not done)
set -u
tool="${1:-}"
case "$tool" in dnsmasq|openrgb) ;; *) echo "get-tool: dnsmasq or openrgb" >&2; exit 2 ;; esac
have() { command -v "$1" >/dev/null 2>&1; }
root() { if [ "$(id -u)" = 0 ]; then "$@"; elif have sudo; then echo "> sudo $*"; sudo "$@"; elif have doas; then echo "> doas $*"; doas "$@"; else echo "> su -c \"$*\""; su -c "$*"; fi; }
name="$tool"
if [ -e /etc/NIXOS ]; then
    echo "NixOS: add pkgs.$tool to environment.systemPackages in your configuration, then rebuild."
    [ "$tool" = openrgb ] && echo "(services.hardware.openrgb.enable = true; sets up its permissions too)"
    exit 0
elif have emerge; then [ "$tool" = dnsmasq ] && name=net-dns/dnsmasq || name=app-misc/openrgb; root emerge --ask --noreplace "$name"
elif have pacman; then root pacman -S --needed "$name"
elif have dnf; then root dnf install "$name"
elif have apt-get; then [ "$tool" = dnsmasq ] && name=dnsmasq-base; root apt-get install "$name"
elif have zypper; then [ "$tool" = openrgb ] && name=OpenRGB; root zypper install "$name"
elif have xbps-install; then root xbps-install -S "$name"
elif have apk; then root apk add "$name"
elif have pkg; then root pkg install "$name"
else echo "Install $tool with your package manager, then try again."; exit 1
fi
