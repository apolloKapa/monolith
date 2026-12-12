#!/usr/bin/env python3
# (usage: python3 welcome_synth.py OUTDIR, then ffmpeg volume + alimiter: intro +1.4 dB, step -7.7 dB, done +3.0 dB)
"""Monolith's welcome sounds, synthesised (no samples): intro (4.8 s: the logo lands at 1.25 s,
its shine 1.45-2.75 s, the intro ends at 3.3 s and the sound rings on under the first page),
step (0.7 s, a page turned), done (3.0 s, the end of the tour).
Warm electric-piano tines, a soft low thump, a glassy pad and high sparkles, in D major."""
import math, random, struct, sys, os
SR = 48000
TAU = 2 * math.pi
def hz(n): return 440.0 * 2 ** ((n - 69) / 12)          # midi note -> Hz
class Buf:
    def __init__(s, sec): s.n = int(sec * SR); s.l = [0.0] * s.n; s.r = [0.0] * s.n
    def add(s, i, v, pan=0.0):
        if 0 <= i < s.n:
            s.l[i] += v * math.cos((pan + 1) * math.pi / 4) * 1.414; s.r[i] += v * math.sin((pan + 1) * math.pi / 4) * 1.414
def tine(b, t0, note, amp, dur=1.6, pan=0.0, bright=1.0):
    """an electric-piano tine: FM 1:1 with a quickly falling index, a little bell partial on top"""
    f = hz(note); i0 = int(t0 * SR); n = int(dur * SR)
    for k in range(n):
        t = k / SR
        env = (1 - math.exp(-t / 0.003)) * math.exp(-t / (0.55 * dur)) * min(1.0, (n - k) / (0.35 * n))  # (faded to nothing: no click at its end)
        idx = bright * (0.9 * math.exp(-t / 0.15) + 0.12)
        v = math.sin(TAU * f * t + idx * math.sin(TAU * f * t))
        b.add(i0 + k, amp * env * v, pan)
def thump(b, t0, amp):
    """a soft low landing: a sine falling 92 -> 46 Hz"""
    i0 = int(t0 * SR); ph = 0.0
    for k in range(int(1.1 * SR)):
        t = k / SR; f = 46 + 46 * math.exp(-t / 0.07); ph += TAU * f / SR
        env = (1 - math.exp(-t / 0.004)) * math.exp(-t / 0.32) * min(1.0, (int(1.1 * SR) - k) / (0.2 * SR))
        b.add(i0 + k, amp * env * math.sin(ph))
def pad(b, t0, t1, notes, amp, att=0.15, rel=0.9):
    """a glassy pad: soft harmonics, each note detuned a little left and right"""
    i0 = int(t0 * SR); n = int((t1 - t0 + rel) * SR); d = t1 - t0
    for note in notes:
        f = hz(note)
        for det, pan in ((-0.0025, -0.6), (0.0025, 0.6)):
            ff = f * (1 + det)
            for k in range(n):
                t = k / SR
                env = min(1.0, t / att) * (1.0 if t < d else math.exp(-(t - d) / (rel / 3))) * min(1.0, (n - k) / (0.2 * SR))
                v = math.sin(TAU * ff * t) + 0.3 * math.sin(TAU * 2 * ff * t) + 0.08 * math.sin(TAU * 3 * ff * t)
                b.add(i0 + k, amp * env * v / len(notes), pan)
def swell(b, t0, t1, amp, seed=3):
    """air rising to a moment: noise through a low-pass opening up, cut at the end"""
    rnd = random.Random(seed); i0 = int(t0 * SR); n = int((t1 - t0) * SR); yl = yr = 0.0
    for k in range(n):
        p = k / n; c = 0.01 + 0.25 * p ** 2.2
        yl += c * (rnd.uniform(-1, 1) - yl); yr += c * (rnd.uniform(-1, 1) - yr)
        env = p ** 2.4 * (1 - math.exp(-(n - k) / (0.012 * SR)))
        b.l[i0 + k] += amp * env * yl * 2.2; b.r[i0 + k] += amp * env * yr * 2.2
def reverb(b, wet=0.28, size=1.0):
    """a small hall (Schroeder: four combs, two all-passes per side)"""
    def side(x, dl):
        out = [0.0] * len(x)
        for d, g in dl[:4]:
            d = int(d * size); buf = [0.0] * d; j = 0; lp = 0.0
            for i, v in enumerate(x):
                y = buf[j]; lp = 0.7 * y + 0.3 * lp; buf[j] = v + g * lp; j = (j + 1) % d; out[i] += y * 0.25
        for d, g in dl[4:]:
            buf = [0.0] * d; j = 0
            for i, v in enumerate(out):
                y = buf[j]; z = -g * v + y; buf[j] = v + g * z; j = (j + 1) % d; out[i] = z
        return out
    L = side(b.l, [(1557, 0.84), (1617, 0.83), (1491, 0.84), (1422, 0.83), (556, 0.5), (441, 0.5)])
    R = side(b.r, [(1580, 0.84), (1640, 0.83), (1514, 0.84), (1445, 0.83), (579, 0.5), (464, 0.5)])
    b.l = [a + wet * c for a, c in zip(b.l, L)]; b.r = [a + wet * c for a, c in zip(b.r, R)]
def fade_end(b, sec):
    m = int(sec * SR)
    for k in range(m):
        g = (1 - k / m) ** 2; b.l[b.n - m + k] *= g; b.r[b.n - m + k] *= g
def soften(b, hz=2500.0):
    """two one-pole low-passes: the top end rolled off, so nothing is shrill"""
    a = 1 - math.exp(-TAU * hz / SR)
    for ch in (b.l, b.r):
        y1 = y2 = 0.0
        for i, v in enumerate(ch):
            y1 += a * (v - y1); y2 += a * (y1 - y2); ch[i] = y2
def write(b, path):
    soften(b)
    peak = max(max(abs(v) for v in b.l), max(abs(v) for v in b.r)) or 1
    g = 0.89 / peak
    with open(path, 'wb') as f:
        data = b''.join(struct.pack('<hh', int(l * g * 32767), int(r * g * 32767)) for l, r in zip(b.l, b.r))
        f.write(b'RIFF' + struct.pack('<I', 36 + len(data)) + b'WAVEfmt ' + struct.pack('<IHHIIHH', 16, 1, 2, SR, SR * 4, 4, 16) + b'data' + struct.pack('<I', len(data)) + data)

D = 62  # D4
def intro():
    b = Buf(4.8)
    swell(b, 0.12, 1.25, 0.32)
    for i, (t, n) in enumerate([(0.10, D + 9), (0.34, D + 14), (0.58, D + 16), (0.82, D + 21)]):   # a few far-off notes as the line draws
        tine(b, t, n, 0.06 + 0.02 * i, dur=1.0, pan=(-0.5, 0.4, -0.3, 0.5)[i], bright=0.5)
    thump(b, 1.25, 0.9)
    for n, a, p in ((D - 12, 0.32, 0), (D - 5, 0.22, -0.3), (D + 4, 0.2, 0.3), (D + 9, 0.16, -0.2), (D + 14, 0.14, 0.25)):
        tine(b, 1.25, n, a, dur=2.8, pan=p)
    pad(b, 1.27, 3.1, [D - 12, D - 5, D + 4, D + 9, D + 14], 0.22, att=0.25, rel=1.6)
    for i, n in enumerate([D + 16, D + 19, D + 21, D + 24, D + 26, D + 28]):          # the shine: soft high notes
        tine(b, 1.45 + i * 0.2, n, 0.045, dur=0.9, pan=(-0.7, 0.7, -0.4, 0.4, -0.6, 0.6)[i], bright=0.7)
    reverb(b, 0.34); fade_end(b, 0.8); return b
def step():
    b = Buf(0.7)
    tine(b, 0.0, D + 7, 0.5, dur=0.8, pan=-0.15, bright=0.7)
    tine(b, 0.065, D + 14, 0.42, dur=0.8, pan=0.15, bright=0.8)
    reverb(b, 0.22, 0.8); fade_end(b, 0.15); return b
def done():
    b = Buf(3.0)
    for i, n in enumerate([D - 12, D - 8, D - 5, D, D + 4, D + 7, D + 12]):               # up the chord
        tine(b, i * 0.07, n, 0.22 + 0.02 * i, dur=1.4, pan=-0.6 + 0.2 * i)
    swell(b, 0.0, 0.52, 0.2, seed=9)
    thump(b, 0.52, 0.85)
    for n, a, p in ((D - 12, 0.32, 0), (D - 5, 0.24, -0.3), (D + 4, 0.22, 0.3), (D + 9, 0.18, -0.2), (D + 16, 0.12, 0.25)):
        tine(b, 0.52, n, a, dur=2.3, pan=p)
    pad(b, 0.54, 1.9, [D - 12, D - 5, D + 4, D + 9, D + 16], 0.24, att=0.3, rel=1.0)
    for i, n in enumerate([D + 16, D + 19, D + 21, D + 24, D + 21, D + 26, D + 28, D + 31]):
        tine(b, 0.7 + i * 0.16, n, 0.04, dur=1.0, pan=(-0.7, 0.7) [i % 2] * (1 - i / 12), bright=0.7)
    reverb(b, 0.36, 1.1); fade_end(b, 0.45); return b
out = sys.argv[1]
for name, fn in (("intro", intro), ("step", step), ("done", done)):
    write(fn(), os.path.join(out, name + ".raw.wav")); print(name, "ok")
