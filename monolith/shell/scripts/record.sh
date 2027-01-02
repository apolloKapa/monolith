#!/bin/sh
# A screen recording (the capture menu's Video), with sound:
#   record.sh FILE GEOMETRY SOUND MIC [NO_SOUND WHY NO_MIC]
# SOUND, MIC: 1 or 0, what the PC plays and the microphone. wf-recorder takes one of them: both are
# put together in an output of our own for as long as it runs. The texts are what's said when there
# should be sound and can't be: then it's recorded without. INT or TERM ends it, its file whole.
f=$1 g=$2 sound=$3 mic=$4 no_sound=${5:-} why=${6:-} no_mic=${7:-}
mixed=monolith_recording
mkdir -p "$(dirname "$f")" || exit 1

w="" stop=""
trap 'stop=1; [ -n "$w" ] && kill -INT "$w" 2>/dev/null' INT TERM HUP

say() { [ -n "$1" ] && notify-send -a Monolith "$1" "$2" >/dev/null 2>&1; }
# (ours, and what one that was killed left)
tidy() {
    pactl list short modules 2>/dev/null | grep "$mixed" | cut -f1 | while read -r m; do pactl unload-module "$m" 2>/dev/null; done
}
add() { pactl load-module "$@" >/dev/null 2>&1; }
# the PC's sound and the microphone in one
mix() {
    out=$(pactl get-default-sink 2>/dev/null) in=$(pactl get-default-source 2>/dev/null)
    # (no microphone: the default one is then the output's own sound)
    case "$in" in "" | *.monitor | @*) return 1 ;; esac
    [ -n "$out" ] || return 1
    tidy
    # (by their names: a loopback takes @DEFAULT_MONITOR@ for the microphone)
    add module-null-sink sink_name=$mixed sink_properties=device.description=Recording &&
        add module-loopback "source=$out.monitor" sink=$mixed latency_msec=30 &&
        add module-loopback "source=$in" sink=$mixed latency_msec=30 && return 0
    tidy; return 1
}
# wf-recorder, waited on till it's really done (a signal ends the wait too)
run() {
    wf-recorder "$@" & w=$!
    [ -n "$stop" ] && kill -INT $w
    while :; do wait $w; rc=$?; kill -0 $w 2>/dev/null || break; done
    w=""
}

from=""
case "$sound$mic" in
    10) from=@DEFAULT_MONITOR@ ;;
    01) from=@DEFAULT_SOURCE@ ;;
    11) if mix; then from=$mixed.monitor; else
            from=@DEFAULT_MONITOR@
            # (no sound server at all: said below)
            { ! command -v pactl || pactl info; } >/dev/null 2>&1 && say "$no_mic" ""
        fi ;;
esac
if [ -n "$from" ]; then
    help=$(wf-recorder --help 2>&1)
    case "$help" in *--audio-backend*) pulse=--audio-backend=pulse ;; *) pulse="" ;; esac
    t=$(date +%s)
    run -g "$g" -f "$f" $pulse "--audio=$from"
    [ "$from" = $mixed.monitor ] && tidy
    # (no sound to be had (no sound server, one without it built in): recorded all the same)
    if [ $rc -ne 0 ] && [ -z "$stop" ] && [ $(($(date +%s) - t)) -lt 3 ]; then
        say "$no_sound" "$why"
        run -g "$g" -f "$f"
    fi
else
    run -g "$g" -f "$f"
fi
exit $rc
