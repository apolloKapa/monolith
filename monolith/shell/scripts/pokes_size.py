#!/usr/bin/env python3
"""The Pokes preset's Pokémon, bigger or smaller (Settings → Terminal → Fastfetchlings): reads a picture
written in half blocks and colours and writes it again at another size.

    monolith pokes | pokes_size.py small|large|huge

Anything that isn't such a picture (the distro's logo, words) comes out as it went in. One that
would be too wide for the window beside the system info is made smaller till it fits."""

import base64
import os
import sys

SIZES = {"small": 0.65, "normal": 1.0, "large": 1.5, "huge": 2.0}
# what the system info beside it needs, in columns
WORDS = 46


def scaled(w, h, px, k):
    """the picture `k` times as big: each new pixel the average of what it covers, there when at
    least half of that is"""
    nw, nh = max(1, round(w * k)), max(1, round(h * k))
    rows = []
    for y in range(nh):
        y0, y1 = y * h / nh, (y + 1) * h / nh
        row = []
        for x in range(nw):
            x0, x1 = x * w / nw, (x + 1) * w / nw
            total = lit = 0.0
            col = [0.0, 0.0, 0.0]
            for sy in range(int(y0), min(h, int(y1 - 1e-9) + 1)):
                for sx in range(int(x0), min(w, int(x1 - 1e-9) + 1)):
                    part = (min(y1, sy + 1) - max(y0, sy)) * (min(x1, sx + 1) - max(x0, sx))
                    total += part
                    i = (sy * w + sx) * 4
                    if px[i + 3]:
                        lit += part
                        for c in range(3):
                            col[c] += px[i + c] * part
            row.append(tuple(round(c / lit) for c in col) if lit * 2 >= total and lit else None)
        rows.append(row)
    return rows


def blocks(rows):
    """as half blocks: two rows of pixels to a line"""
    if len(rows) % 2:
        rows = rows + [[None] * len(rows[0])]
    out = []
    for up, low in zip(rows[::2], rows[1::2]):
        line, was = "", None
        for a, b in zip(up, low):
            # (one colour for both: a full block, so no line shows between the two halves)
            now, ch = (None, " ") if not a and not b else \
                ("38;2;%d;%d;%d" % a, "█") if a == b else \
                ("38;2;%d;%d;%d;48;2;%d;%d;%d" % (a + b), "▀") if a and b else \
                ("38;2;%d;%d;%d" % (a or b), "▀" if a else "▄")
            if now != was:
                line += "\x1b[0m" + ("\x1b[%sm" % now if now else "")
                was = now
            line += ch
        out.append((line if was is None else line + "\x1b[0m").rstrip(" "))
    return "\n".join(out) + "\n"


def columns():
    """how wide the window is (fastfetch reads the picture through a pipe: the terminal itself asked)"""
    try:
        fd = os.open("/dev/tty", os.O_RDONLY | os.O_NOCTTY)
    except OSError:
        return 0
    try:
        return os.get_terminal_size(fd).columns
    except OSError:
        return 0
    finally:
        os.close(fd)


def sized(text, size, cols):
    """`text` at that size; itself when it isn't a picture"""
    k = SIZES.get(size, 1.0)
    from fastfetch import sprite
    pic = sprite(text) if k != 1.0 else None
    if not pic:
        return text
    if k > 1.0 and cols:
        k = max(1.0, min(k, (cols - WORDS) / pic["w"]))
    return text if k == 1.0 else blocks(scaled(pic["w"], pic["h"], base64.b64decode(pic["px"]), k))


if __name__ == "__main__":
    data = sys.stdin.buffer.read()
    try:
        out = sized(data.decode(), sys.argv[1] if len(sys.argv) > 1 else "", columns()).encode()
    except Exception:  # (whatever goes wrong: the Pokémon as it was, a new terminal is never without)
        out = data
    sys.stdout.buffer.write(out)
