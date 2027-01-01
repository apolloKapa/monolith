#!/bin/sh
# Makes the shaders of the login screen's Dunes design out of these sources, into the theme (they're kept
# in the repo made: nobody needs Qt's shader compiler to install Monolith). Needs qsb (Qt Shader Tools).
# 64: read by Qt 6.4 and everything after it.
cd "$(dirname "$0")" || exit 1
qsb=$(command -v qsb || command -v qsb6 || ls /usr/lib64/qt6/bin/qsb /usr/lib/qt6/bin/qsb 2>/dev/null | head -1)
[ -n "$qsb" ] || { echo "qsb (Qt Shader Tools) isn't here" >&2; exit 1; }
for f in dunes-*.frag dunes-*.vert; do
    "$qsb" --qsbversion 64 --glsl "300 es,330" -o "../themes/monolith/designs/$f.qsb" "$f" || exit 1
done
