#!/usr/bin/env python3
"""The Neve 33609/J's front panel, drawn in vector (ImageMagick's MVG), laid out from the manufacturer's own front
panel diagram, the "Recall Sheet" (page 24) of the AMS Neve "33609/J Technical Handbook" 527-149 issue 3 (2002),
barryrudolph.com/recall/manuals/neve33609.pdf: the two channels' rows (LIMIT 1/2: threshold dBu, recovery ms, limit
in, attack fast/slow; COMPRESS 1/2: threshold dBu, recovery ms, gain, ratio, compress in), the BY PASS/IN and
MONO/STEREO illuminated switches, the two staggered gain reduction meters (0 to 20 db) and the EXT/INT and POWER
switches, with the legends, the dial positions and the knobs' travels measured from that diagram (a 2U face at the
diagram's proportions). No photograph is used: the plate colour and finish are our choice (a mid blue-grey satin plate with
white engraving, each section a thin white-line box on a slightly darker fill, as the maker's /J unit looks in photographs), and the maker's name is engraved wordmark text only, not its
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
SANS = "/System/Library/Fonts/Supplemental/Arial Bold.ttf"
LIGHT = "/System/Library/Fonts/Helvetica.ttc"
BOLD = "/System/Library/Fonts/Supplemental/Arial Bold.ttf"
INK = "#ffffff"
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
    ((494.0, 15.0, 571.0, 85.0), (499.0, 20.0, 566.0, 68.0), (532.5, 70.0)),
    ((576.0, 55.0, 653.0, 125.0), (581.0, 60.0, 648.0, 108.0), (614.5, 110.0)),
]
# The scale's tick angles (degrees from upright) for 0, 4, 8, 12, 16 and 20 dB, read off the diagram
GR_ANGLES = [-57.0, -28.0, 0.0, 20.0, 36.0, 49.0]
TICK_FROM, TICK_TO = 26.0, 34.0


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


def screw(x, y, r=3.0):
    out = f"fill '#17181a'\nstroke '#050506'\nstroke-width {s(0.4)}\ncircle {s(x)},{s(y)} {s(x + r)},{s(y)}\n"
    out += f"fill '#3a3d41'\nstroke none\ncircle {s(x - 0.6)},{s(y - 0.6)} {s(x - 0.6 + r * 0.5)},{s(y - 0.6)}\n"
    out += f"stroke '#08080a'\nstroke-width {s(0.6)}\nline {s(x - r * 0.6)},{s(y)} {s(x + r * 0.6)},{s(y)}\n"
    out += f"line {s(x)},{s(y - r * 0.6)} {s(x)},{s(y + r * 0.6)}\n"
    return out


def ear(x, y):
    """A rack ear's oval slot, white-rimmed, in the plate's own blue-grey"""
    return (
        f"fill '#3f464f'\nstroke '#f2f4f5'\nstroke-width {s(0.9)}\n"
        f"roundrectangle {s(x - 8)},{s(y - 4.5)} {s(x + 8)},{s(y + 4.5)} {s(4.5)},{s(4.5)}\n"
    )


def dial(center, half, steps, marks, radius, size, ticks=True, arc=False):
    """A selector's dial: a tick at each of its positions (steps of them over -half to +half degrees) and its
    legends at the positions given ((label, position))"""
    out = f"stroke '{INK}'\nstroke-width {s(0.6)}\n"
    if arc:
        pts = [at(center, -half + 2.0 * half * k / 60.0, radius - 0.4) for k in range(61)]
        out += "fill none\npolyline " + " ".join(f"{s(x)},{s(y)}" for x, y in pts) + "\n"
    if ticks:
        for k in range(steps):
            a = -half + 2.0 * half * k / (steps - 1)
            (xa, ya), (xb, yb) = at(center, a, radius - 4.2), at(center, a, radius - 0.4)
            out += f"line {s(xa)},{s(ya)} {s(xb)},{s(yb)}\n"
    for label, k in marks:
        a = -half + 2.0 * half * k / (steps - 1)
        x, y = at(center, a, radius + 4.2)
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
    out += dial((LIMIT_THRESHOLD_X, y), 165.0, 12, [(("+4" if k == 0 else "+15" if k == 11 else str(4 + k)), k) for k in range(12)], 14.5, 4.9, arc=True)
    out += knob_label(LIMIT_RECOVERY_X, ly, "recovery ms")
    out += dial((LIMIT_RECOVERY_X, y), 72.5, 6, [("50", 0), ("100", 1), ("200", 2), ("800", 3), ("α1", 4), ("α2", 5)], 14.5, 4.3)
    out += text(LIMIT_IN_X, y + 15, "limit", 4.4) + text(LIMIT_IN_X, y + 20, "in", 4.4)
    out += text(ATTACK_X, y - 22.5, "attack", 4.4) + text(ATTACK_X, y - 17.5, "fast", 4.4)
    out += text(ATTACK_X, y + 17, "slow", 4.4)
    # COMPRESS: threshold (16 positions, -20 to +10), recovery (6), gain, ratio (5), the in switch
    out += knob_label(THRESHOLD_X, ly, "threshold dBu")
    names = {0: "-20", 2: "16", 4: "12", 6: "8", 8: "4", 10: "0", 12: "4", 14: "8", 15: "+10"}
    out += dial((THRESHOLD_X, y), 120.0, 16, [(v, k) for k, v in names.items()], 14.5, 4.9)
    out += knob_label(RECOVERY_X, ly, "recovery ms")
    out += dial((RECOVERY_X, y), 72.5, 6, [("100", 0), ("400", 1), ("800", 2), ("1500", 3), ("α1", 4), ("α2", 5)], 14.5, 4.3)
    out += knob_label(GAIN_X, ly, "gain")
    out += dial((GAIN_X, y), 75.0, 6, [(str(4 * k), k) for k in range(6)], 14.5, 4.6, ticks=False)
    out += knob_label(RATIO_X, ly, "ratio")
    out += dial((RATIO_X, y), 63.0, 5, [("1.5:1", 0), ("2:1", 1), ("3:1", 2), ("4:1", 3), ("6:1", 4)], 14.5, 4.4)
    out += text(COMPRESS_IN_X, y + 15, "compress", 4.4) + text(COMPRESS_IN_X, y + 20, "in", 4.4)
    out += text(136, TITLES[i], f"LIMIT {n}", 7.0, kerning=0.2)
    out += text(326, TITLES[i], f"COMPRESS {n}", 7.0, kerning=0.2)
    return out


def box(x0, y0, x1, y1, width=1.0, color="#ffffff"):
    """A section: a darker fill and a thin white line (85 % opacity)"""
    return (
        f"fill '#4a525c'\nstroke none\nrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)}\n"
        f"fill none\nstroke '{color}'\nstroke-opacity 0.85\nstroke-width {s(width)}\nrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)}\n"
        f"stroke-opacity 1\n"
    )


def bezel(x0, y0, x1, y1):
    """A pushbutton's frame: a grey bezel round its windows (drawn live inside)"""
    out = f"fill '#8b9198'\nstroke '#c3c8cd'\nstroke-width {s(0.6)}\nrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)}\n"
    out += f"fill '#a3a9b0'\nstroke none\npolygon {s(x0 + 0.6)},{s(y0 + 0.6)} {s(x1 - 0.6)},{s(y0 + 0.6)} {s(x1 - 3)},{s(y0 + 3)} {s(x0 + 3)},{s(y0 + 3)}\n"
    out += f"fill '#5f656c'\npolygon {s(x0 + 0.6)},{s(y1 - 0.6)} {s(x1 - 0.6)},{s(y1 - 0.6)} {s(x1 - 3)},{s(y1 - 3)} {s(x0 + 3)},{s(y1 - 3)}\n"
    return out


def windows(rect, legends, colors=None):
    """A pushbutton's windows inside its frame: milky white caps with black text (the live panel lights BY PASS/IN and
    MONO/STEREO); colors gives (fill, text) per window for EXT/INT (green over dark red)"""
    x0, y0, x1, y1 = rect
    out = ""
    n = len(legends)
    top, bottom = y0 + 3.0, y1 - 3.0
    h = (bottom - top) / n
    for k, legend in enumerate(legends):
        a, b = top + k * h + (0.5 if k else 0.0), top + (k + 1) * h - (0.5 if k < n - 1 else 0.0)
        fill, ink = colors[k] if colors else ("#d2d4d0", "#111111")
        out += f"fill '{fill}'\nstroke '#6b7077'\nstroke-width {s(0.4)}\n"
        out += f"rectangle {s(x0 + 3.0)},{s(a)} {s(x1 - 3.0)},{s(b)}\n"
        out += text((x0 + x1) / 2, (a + b) / 2 + 1.7, legend, 4.8, fill=ink)
    return out


def meter(index):
    (x0, y0, x1, y1), (fx0, fy0, fx1, fy1), pivot = METERS[index]
    out = f"fill '#0b0b0c'\nstroke '#2c2d2f'\nstroke-width {s(0.6)}\nrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)}\n"
    out += f"stroke none\nfill '#1f2022'\npolygon {s(x0 + 0.6)},{s(y0 + 0.6)} {s(x1 - 0.6)},{s(y0 + 0.6)} {s(fx1)},{s(fy0)} {s(fx0)},{s(fy0)}\n"
    out += f"fill '#151618'\npolygon {s(x0 + 0.6)},{s(y0 + 0.6)} {s(fx0)},{s(fy0)} {s(fx0)},{s(fy1)} {s(x0 + 0.6)},{s(y1 - 0.6)}\n"
    out += f"fill '#222325'\npolygon {s(x1 - 0.6)},{s(y0 + 0.6)} {s(x1 - 0.6)},{s(y1 - 0.6)} {s(fx1)},{s(fy1)} {s(fx1)},{s(fy0)}\n"
    # The face: black, white scale
    out += f"fill '#060607'\nrectangle {s(fx0)},{s(fy0)} {s(fx1)},{s(fy1)}\n"
    for k, a in enumerate(GR_ANGLES):
        (xa, ya), (xb, yb) = at(pivot, a, TICK_FROM), at(pivot, a, TICK_TO)
        out += f"stroke '#ffffff'\nstroke-width {s(0.6)}\nline {s(xa)},{s(ya)} {s(xb)},{s(yb)}\n"
        lx, ly = at(pivot, a, TICK_TO + 3.4)
        out += text(lx, ly + 1.3, str(4 * k), 4.2, fill="#ffffff")
    out += text((fx0 + fx1) / 2 + 6, fy1 - 9.0, "dB", 3.8, fill="#ffffff")
    # The zero adjustment: a slot-head screw below the face at bottom centre
    zx, zy = (fx0 + fx1) / 2, fy1 + (y1 - fy1) / 2 + 0.4
    out += f"fill '#2e3033'\nstroke '#6a6d70'\nstroke-width {s(0.4)}\ncircle {s(zx)},{s(zy)} {s(zx + 2.8)},{s(zy)}\n"
    out += f"stroke '#0a0a0b'\nstroke-width {s(0.8)}\nline {s(zx - 1.9)},{s(zy)} {s(zx + 1.9)},{s(zy)}\n"
    out += text((x0 + x1) / 2, y0 - 3.0, f"gain reduction {index + 1}", 4.4)
    return out


def front():
    out = ""
    out += f"stroke none\nfill '#7b848e'\nrectangle 0,0 {s(W)},{s(1)}\nfill '#39404a'\nrectangle 0,{s(H - 1.2)} {s(W)},{s(H)}\n"
    # The sections' outlines, as the diagram draws them
    for (x0, y0, x1, y1) in [(55.5, 5, 216, 69), (55.5, 71, 216, 135), (218, 5, 434, 69), (218, 71, 434, 135),
                              (437, 5, 490, 135), (492, 5, 655, 135), (660, 5, 706, 135)]:
        out += box(x0, y0, x1, y1)
    out += row(0) + row(1)
    # The lit switches' frames
    for rect in SWITCHES + SIDE:
        out += bezel(*rect)
    # Their windows with the legends; the live panel lights BY PASS/IN and MONO/STEREO (panels/neve33609.rs)
    out += windows(SWITCHES[0], ["BY PASS", "IN"]) + windows(SWITCHES[1], ["MONO", "STEREO"])
    out += windows(SIDE[0], ["EXT", "INT"], colors=[("#46a463", "#0d2a15"), ("#6f1a20", "#c8686c")])
    out += windows(SIDE[1], ["POWER"], colors=[("#e6e7e3", "#111111")])
    out += meter(0) + meter(1)
    out += text(497, 108, "33609/J", 6.4, anchor="start")
    out += text(529, 108, "DISCRETE", 6.4, fill="#e0444a", anchor="start")
    out += text(497, 116.5, "PRECISION STEREO", 5.8, anchor="start")
    out += text(497, 124.5, "LIMITER/COMPRESSOR", 5.8, anchor="start")
    out += text(590, 30, "Neve", 18.0, font=LIGHT, fill=INK, anchor="start")
    # the LOW LATENCY lever's legend (the live lever, panels/neve33609.rs's LOW_LAT_AT, is above it)
    out += text(30, 76, "LOW LAT", 4.4, kerning=0.2)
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
                "-seed", "33609", "-attenuate", "0.12", "+noise", "Gaussian", "-colorspace", "sRGB",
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


render("front.svg", front(), "#626b75", "#585f69")
