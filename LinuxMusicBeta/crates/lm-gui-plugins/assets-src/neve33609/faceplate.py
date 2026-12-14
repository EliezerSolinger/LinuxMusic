#!/usr/bin/env python3
"""The Neve 33609/J's front panel, drawn in vector (ImageMagick's MVG), laid out from the manufacturer's own front
panel diagram, the "Recall Sheet" (page 24) of the AMS Neve "33609/J Technical Handbook" 527-149 issue 3 (2002),
barryrudolph.com/recall/manuals/neve33609.pdf: the two channels' rows (LIMIT 1/2: threshold dBu, recovery ms, limit
in, attack fast/slow; COMPRESS 1/2: threshold dBu, recovery ms, gain, ratio, compress in), the BY PASS/IN and
MONO/STEREO illuminated switches, the two staggered gain reduction meters (0 to 20 db) and the EXT/INT and POWER
switches, with the legends, the dial positions and the knobs' travels measured from that diagram (a 2U face at the
diagram's proportions). No photograph is used: the plate colour and finish are our choice (a dark grey plate with white
engraving; not checked against a photograph of the /J), and the maker's name is engraved wordmark text only, not its
logo. The movable parts (knobs, rocker switches, the lit switches, the meters' needles) are drawn live by the panel
(panels/neve33609.rs, analogwidgets.rs) over these.

The panel is a 2U rack unit (lm_gui_plugins::rack_size(2, Full)): 760 x 140 logical pixels.

Run from this folder: python3 faceplate.py (writes ../../assets/neve33609/front.svg).
"""

import base64
import math
import os
import subprocess
import tempfile

W, H, S = 760, 140, 2
SANS = "/System/Library/Fonts/Helvetica.ttc"
BOLD = "/System/Library/Fonts/Supplemental/Arial Bold.ttf"
INK = "#e9e9e4"
DIM = "#b3b3ad"
LINE = "#8d8f91"

# Where things are (logical pixels): shared with panels/neve33609.rs
ROWS = (42.0, 99.0)
TITLES = (64.0, 130.0)
LABELS = (15.5, 75.5)
LIMIT_THRESHOLD_X = 83.0
LIMIT_RECOVERY_X = 131.0
LIMIT_IN_X = 174.0
ATTACK_X = 198.0
THRESHOLD_X = 244.0
RECOVERY_X = 292.0
GAIN_X = 337.0
RATIO_X = 384.0
COMPRESS_IN_X = 423.0
# The lit switches: BY PASS/IN, MONO/STEREO, EXT/INT, POWER: (x0, y0, x1, y1)
SWITCHES = [(447.0, 23.0, 482.0, 57.0), (447.0, 79.0, 482.0, 117.0)]
SIDE = [(667.0, 23.0, 702.0, 57.0), (667.0, 79.0, 702.0, 117.0)]
# The meters: the frame and the face (x0, y0, x1, y1), and the needle's pivot
METERS = [
    ((497.0, 17.0, 572.0, 84.0), (502.0, 23.0, 567.0, 60.0), (534.5, 62.0)),
    ((577.0, 56.0, 652.0, 123.0), (582.0, 62.0, 647.0, 99.0), (614.5, 101.0)),
]
# The scale's tick angles (degrees from upright) for 0, 4, 8, 12, 16 and 20 dB, read off the diagram
GR_ANGLES = [-57.0, -28.0, 0.0, 20.0, 36.0, 49.0]
TICK_FROM, TICK_TO = 23.0, 30.0


def s(v):
    return v * S


def text(x, y, t, size, font=SANS, fill=INK, anchor="middle", kerning=0.0):
    t = t.replace("'", "\\'")
    return (
        f"push graphic-context\nfont '{font}'\nfont-size {s(size)}\nfill '{fill}'\nstroke none\n"
        f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n"
    )


def at(center, angle, r):
    a = math.radians(angle)
    return center[0] + r * math.sin(a), center[1] - r * math.cos(a)


def screw(x, y, r=3.6):
    out = f"fill '#1c1d1f'\nstroke '#08080a'\nstroke-width {s(0.4)}\ncircle {s(x)},{s(y)} {s(x + r)},{s(y)}\n"
    out += f"fill '#4b4e52'\nstroke none\ncircle {s(x - 0.7)},{s(y - 0.7)} {s(x - 0.7 + r * 0.55)},{s(y - 0.7)}\n"
    out += f"stroke '#0d0d0e'\nstroke-width {s(0.6)}\nline {s(x - r * 0.6)},{s(y)} {s(x + r * 0.6)},{s(y)}\n"
    out += f"line {s(x)},{s(y - r * 0.6)} {s(x)},{s(y + r * 0.6)}\n"
    return out


def ear(x, y):
    """A rack ear's slot, as on the diagram"""
    return (
        f"fill '#0a0a0b'\nstroke '#5a5d60'\nstroke-width {s(0.6)}\n"
        f"roundrectangle {s(x - 8)},{s(y - 4.5)} {s(x + 8)},{s(y + 4.5)} {s(4.5)},{s(4.5)}\n"
    )


def dial(center, half, steps, marks, radius, size, ticks=True):
    """A selector's dial: a tick at each of its positions (steps of them over -half to +half degrees) and its
    legends at the positions given ((label, position))"""
    out = f"stroke '{INK}'\nstroke-width {s(0.45)}\n"
    if ticks:
        for k in range(steps):
            a = -half + 2.0 * half * k / (steps - 1)
            (xa, ya), (xb, yb) = at(center, a, radius - 3.4), at(center, a, radius - 0.4)
            out += f"line {s(xa)},{s(ya)} {s(xb)},{s(yb)}\n"
    for label, k in marks:
        a = -half + 2.0 * half * k / (steps - 1)
        x, y = at(center, a, radius + 3.4)
        out += text(x, y + size * 0.36, label, size)
    return out


def knob_label(x, y, label):
    return text(x, y, label, 4.4, kerning=0.2)


def row(i):
    y = ROWS[i]
    ly = LABELS[i]
    n = i + 1
    out = ""
    # LIMIT: threshold (12 positions, +4 to +15), recovery (6), the in and attack switches
    out += knob_label(LIMIT_THRESHOLD_X, ly, "threshold dBu")
    out += dial((LIMIT_THRESHOLD_X, y), 165.0, 12, [(("+4" if k == 0 else "+15" if k == 11 else str(4 + k)), k) for k in range(12)], 14.5, 4.0)
    out += knob_label(LIMIT_RECOVERY_X, ly, "recovery ms")
    out += dial((LIMIT_RECOVERY_X, y), 72.5, 6, [("50", 0), ("100", 1), ("200", 2), ("800", 3), ("α1", 4), ("α2", 5)], 14.5, 4.0)
    out += text(LIMIT_IN_X, y + 15, "Limit", 4.4) + text(LIMIT_IN_X, y + 20, "In", 4.4)
    out += text(ATTACK_X, y - 22.5, "attack", 4.4) + text(ATTACK_X, y - 17.5, "fast", 4.4)
    out += text(ATTACK_X, y + 17, "slow", 4.4)
    # COMPRESS: threshold (16 positions, -20 to +10), recovery (6), gain, ratio (5), the in switch
    out += knob_label(THRESHOLD_X, ly, "threshold dBu")
    names = {0: "-20", 2: "16", 4: "12", 6: "8", 8: "4", 10: "0", 12: "4", 14: "8", 15: "+10"}
    out += dial((THRESHOLD_X, y), 120.0, 16, [(v, k) for k, v in names.items()], 14.5, 4.0)
    out += knob_label(RECOVERY_X, ly, "recovery ms")
    out += dial((RECOVERY_X, y), 72.5, 6, [("100", 0), ("400", 1), ("800", 2), ("1500", 3), ("α1", 4), ("α2", 5)], 14.5, 4.0)
    out += knob_label(GAIN_X, ly, "gain")
    out += dial((GAIN_X, y), 75.0, 6, [(str(4 * k), k) for k in range(6)], 14.5, 4.0, ticks=False)
    out += knob_label(RATIO_X, ly, "ratio")
    out += dial((RATIO_X, y), 63.0, 5, [("1.5:1", 0), ("2:1", 1), ("3:1", 2), ("4:1", 3), ("6:1", 4)], 14.5, 4.0)
    out += text(COMPRESS_IN_X, y + 15, "compress", 4.4) + text(COMPRESS_IN_X, y + 20, "in", 4.4)
    out += text(135, TITLES[i], f"LIMIT {n}", 5.6, kerning=0.2)
    out += text(320, TITLES[i], f"COMPRESS {n}", 5.6, kerning=0.2)
    return out


def box(x0, y0, x1, y1, width=0.5, color=LINE):
    return f"fill none\nstroke '{color}'\nstroke-width {s(width)}\nrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)}\n"


def bezel(x0, y0, x1, y1):
    """A lit switch's frame: a raised bevel round its two windows (drawn live inside)"""
    out = f"fill '#101112'\nstroke '#6d7073'\nstroke-width {s(0.6)}\nrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)}\n"
    out += f"fill '#232527'\nstroke none\npolygon {s(x0 + 0.6)},{s(y0 + 0.6)} {s(x1 - 0.6)},{s(y0 + 0.6)} {s(x1 - 3)},{s(y0 + 3)} {s(x0 + 3)},{s(y0 + 3)}\n"
    out += f"fill '#08090a'\npolygon {s(x0 + 0.6)},{s(y1 - 0.6)} {s(x1 - 0.6)},{s(y1 - 0.6)} {s(x1 - 3)},{s(y1 - 3)} {s(x0 + 3)},{s(y1 - 3)}\n"
    return out


def windows(rect, legends, lit=()):
    """A lit switch's windows inside its frame: dark, with the legend engraved on each (the lit ones, baked here, are
    those of switches with no parameter: INT and POWER; the others are lit live by the panel)"""
    x0, y0, x1, y1 = rect
    out = ""
    n = len(legends)
    top, bottom = y0 + 3.0, y1 - 3.0
    h = (bottom - top) / n
    for k, legend in enumerate(legends):
        a, b = top + k * h + (0.5 if k else 0.0), top + (k + 1) * h - (0.5 if k < n - 1 else 0.0)
        out += f"fill '{'#d9b358' if k in lit else '#17181a'}'\nstroke '#050506'\nstroke-width {s(0.4)}\n"
        out += f"rectangle {s(x0 + 3.0)},{s(a)} {s(x1 - 3.0)},{s(b)}\n"
        out += text((x0 + x1) / 2, (a + b) / 2 + 1.5, legend, 4.4, fill="#2a2010" if k in lit else INK)
    return out


def meter(index):
    (x0, y0, x1, y1), (fx0, fy0, fx1, fy1), pivot = METERS[index]
    out = f"fill '#0e0f10'\nstroke '#74777a'\nstroke-width {s(0.6)}\nrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)}\n"
    out += f"stroke none\nfill '#2b2d2f'\npolygon {s(x0 + 0.6)},{s(y0 + 0.6)} {s(x1 - 0.6)},{s(y0 + 0.6)} {s(fx1)},{s(fy0)} {s(fx0)},{s(fy0)}\n"
    out += f"fill '#1d1e20'\npolygon {s(x0 + 0.6)},{s(y0 + 0.6)} {s(fx0)},{s(fy0)} {s(fx0)},{s(fy1)} {s(x0 + 0.6)},{s(y1 - 0.6)}\n"
    out += f"fill '#2e3032'\npolygon {s(x1 - 0.6)},{s(y0 + 0.6)} {s(x1 - 0.6)},{s(y1 - 0.6)} {s(fx1)},{s(fy1)} {s(fx1)},{s(fy0)}\n"
    out += f"fill '#08090a'\npolygon {s(x0 + 0.6)},{s(y1 - 0.6)} {s(fx0)},{s(fy1)} {s(fx1)},{s(fy1)} {s(x1 - 0.6)},{s(y1 - 0.6)}\n"
    # The face: a white card, black scale
    out += f"fill '#ecebe4'\nrectangle {s(fx0)},{s(fy0)} {s(fx1)},{s(fy1)}\n"
    for k, a in enumerate(GR_ANGLES):
        (xa, ya), (xb, yb) = at(pivot, a, TICK_FROM), at(pivot, a, TICK_TO)
        out += f"stroke '#1d1d1f'\nstroke-width {s(0.5)}\nline {s(xa)},{s(ya)} {s(xb)},{s(yb)}\n"
        lx, ly = at(pivot, a, TICK_TO + 3.0)
        out += text(lx, ly + 1.0, str(4 * k), 3.4, fill="#1d1d1f")
    out += text((fx0 + fx1) / 2, fy1 - 6.5, "db", 3.4, fill="#1d1d1f")
    # The zero adjustment's screw below the face
    zx, zy = (fx0 + fx1) / 2, fy1 + (y1 - fy1) / 2 + 0.6
    out += f"fill '#8d9093'\nstroke '#2a2b2d'\nstroke-width {s(0.4)}\ncircle {s(zx)},{s(zy)} {s(zx + 2.0)},{s(zy)}\n"
    out += f"stroke '#2a2b2d'\nstroke-width {s(0.6)}\nline {s(zx - 1.3)},{s(zy + 1.3)} {s(zx + 1.3)},{s(zy - 1.3)}\n"
    out += text((x0 + x1) / 2, y0 - 3.0, f"gain reduction {index + 1}", 4.0)
    return out


def front():
    out = ""
    out += f"stroke none\nfill '#4a4c4f'\nrectangle 0,0 {s(W)},{s(1)}\nfill '#050506'\nrectangle 0,{s(H - 1.2)} {s(W)},{s(H)}\n"
    # The sections' outlines, as the diagram draws them
    for (x0, y0, x1, y1) in [(55.5, 5, 212, 69), (55.5, 71, 212, 135), (214, 5, 434, 69), (214, 71, 434, 135),
                              (437, 5, 490, 135), (492, 5, 655, 135), (660, 5, 706, 135)]:
        out += box(x0, y0, x1, y1)
    out += row(0) + row(1)
    # The lit switches' frames
    for rect in SWITCHES + SIDE:
        out += bezel(*rect)
    # Their windows with the legends; the live panel lights BY PASS/IN and MONO/STEREO (panels/neve33609.rs)
    out += windows(SWITCHES[0], ["BY PASS", "IN"]) + windows(SWITCHES[1], ["MONO", "STEREO"])
    out += windows(SIDE[0], ["EXT", "INT"], lit=(1,)) + windows(SIDE[1], ["POWER"], lit=(0,))
    out += meter(0) + meter(1)
    out += text(497, 112, "33609/J", 5.4, anchor="start")
    out += text(497, 118.5, "PRECISION STEREO", 5.4, anchor="start")
    out += text(497, 125, "LIMITER/COMPRESSOR", 5.4, anchor="start")
    out += text(612, 17, "Neve", 15.0, font=SANS, fill=INK, anchor="start", kerning=0.2)
    out += ear(13, 11) + ear(13, 129) + ear(747, 11) + ear(747, 129)
    for x, y in [(42, 38), (42, 102), (717, 38), (717, 102)]:
        out += screw(x, y)
    return out


def render(name, mvg, top, bottom):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "neve33609")
    os.makedirs(out_dir, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        draw = os.path.join(tmp, "panel.mvg")
        png = os.path.join(tmp, "panel.png")
        with open(draw, "w") as f:
            f.write(mvg)
        subprocess.run(
            [
                "magick", "-size", f"{W * S}x{H * S}", f"gradient:{top}-{bottom}",
                "-draw", f"@{draw}",
                "-strip", "-define", "png:compression-level=9", png,
            ],
            check=True,
        )
        data = base64.b64encode(open(png, "rb").read()).decode()
    svg = (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}">'
        f'<image width="{W}" height="{H}" href="data:image/png;base64,{data}"/></svg>\n'
    )
    with open(os.path.join(out_dir, name), "w") as f:
        f.write(svg)


render("front.svg", front(), "#34363a", "#2a2c2f")
