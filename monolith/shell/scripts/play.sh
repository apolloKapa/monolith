#!/bin/sh
# Plays a sound when Qt's own audio (core/Sounds.qml) can't: the first player this system has.
#   play.sh VOLUME FILE [FALLBACK]   VOLUME 0..1; FALLBACK is played when FILE isn't there
#                                    (the freedesktop sound theme isn't installed everywhere)
#   play.sh which                    prints the player it would use, or nothing
v="$1"; f="$2"
# (a sound server's player only while that server runs: PipeWire's and PulseAudio's come along as
# dependencies where neither runs, OpenBSD's sndio, and played nothing there; paplay even started
# PulseAudio by itself. sndio's own is aucat, in OpenBSD's base system)
up() { pgrep -x -u "$(id -u)" "$1" >/dev/null 2>&1; }
pick() {
    if command -v pw-play >/dev/null 2>&1 && up pipewire; then echo pw-play; return; fi
    if command -v paplay >/dev/null 2>&1 && { up pulseaudio || up pipewire-pulse || up pipewire; }; then echo paplay; return; fi
    for p in aucat ffplay aplay; do command -v "$p" >/dev/null 2>&1 && { echo "$p"; return; }; done
}
[ "$1" = which ] && { pick; exit 0; }
[ -f "$f" ] || f="$3"
[ -n "$f" ] && [ -f "$f" ] || exit 1
case "$(pick)" in
    pw-play) exec pw-play --media-role Notification --volume "$v" -P '{ "application.name": "Monolith sounds", "media.role": "event" }' "$f" ;;
    paplay)  exec paplay --volume="$(awk -v v="$v" 'BEGIN{printf "%d", v * 65536}')" --property=media.role=event --client-name="Monolith sounds" "$f" ;;
    ffplay)  exec ffplay -nodisp -autoexit -loglevel quiet -volume "$(awk -v v="$v" 'BEGIN{printf "%d", v * 100}')" "$f" ;;
    aplay)   exec aplay -q "$f" ;;
    # (aucat's -v is an attenuation in thirds of a dB: 127 none, 1 is -42 dB)
    aucat)   exec aucat -v "$(awk -v v="$v" 'BEGIN{ a = (v > 0) ? 127 + 60 * log(v) / log(10) : 1; if (a < 1) a = 1; if (a > 127) a = 127; printf "%d", a }')" -i "$f" ;;
esac
exit 1
