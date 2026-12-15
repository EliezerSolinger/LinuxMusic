#!/usr/bin/env python3
"""The SSL 4000 G series stereo bus compressor's front panel (plugin `ssl-bus-comp`), drawn in vector (ImageMagick's
MVG) as the maker's G series rack compressor looks: a light silver plate (measured about rgb 190,191,195 on the
maker's product photograph, brushed), the maker's name engraved on the left ear in a serif ("Solid State Logic", text only,
no logo artwork), a black meter housing with the COMPRESSION meter (a black face, white scale 0 to 20 dB), the
knobs THRESHOLD, ATTACK, RATIO, RELEASE and MAKE-UP in white-silver skirts with blue caps and a white pointer line,
their legends in dark grey caps above and their scales as little dots with numbers round them, and the square
amber-lit key button (COMPRESSOR). The layout was measured from the maker's product photograph of the XLogic G Series
compressor (looked at, never copied or traced; retailer/press images, kept outside the repository) and from the
G-COMP 500-series module's front for the scales' legends (the ATTACK .1 .3 1 3 10 30, RELEASE .1 .3 .6 1.2 AUTO...).
This is a 2U panel (760 x 140 logical pixels), the photograph's proportions stretched to fill the 2U height.
What the real unit does not have: the plugin adds a STEREO LINK key and the Bus+'s SIDE-CHAIN high-pass knob in the
place of the real unit's EXTERNAL SIDE-CHAIN key and AUTO FADE section (the real unit's own are not in this plugin).
The stepped knobs sit at evenly spaced stops over -135..+135 degrees (RATIO's three at -50, 0, +50, as the photograph's
RATIO has them close together). Run with `python3 faceplate.py`; it prints the places the panel's constants repeat.
"""

import base64
import math
import os
import subprocess
import tempfile

W, H, S = 760, 140, 2
SANS = "/System/Library/Fonts/Helvetica.ttc"
BOLD = "/System/Library/Fonts/Supplemental/Arial Bold.ttf"
SERIF = "/System/Library/Fonts/Supplemental/Times New Roman Bold.ttf"
INK = "#2a2b2e"
PLATE_TOP = "#c9cacd"
PLATE_BOT = "#b4b5ba"


def s(v):
    return v * S


def text(x, y, t, size, fill=INK, font=BOLD, anchor="middle", kerning=0.0):
    t = t.replace("'", "\\'")
    return (
        f"push graphic-context\nfont '{font}'\nfont-size {s(size)}\nfill '{fill}'\nstroke none\n"
        f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n"
    )


def polar(c, a, r):
    t = math.radians(a)
    return (c[0] + r * math.sin(t), c[1] - r * math.cos(t))


def dot(p, r, fill):
    return f"fill '{fill}'\nstroke none\ncircle {s(p[0])},{s(p[1])} {s(p[0] + r)},{s(p[1])}\n"


def line(p, q, w, color):
    return f"stroke '{color}'\nstroke-width {s(w)}\nfill none\nline {s(p[0])},{s(p[1])} {s(q[0])},{s(q[1])}\n"


def rect(x0, y0, x1, y1, fill, stroke="none", w=0.0):
    return f"fill '{fill}'\nstroke '{stroke}'\nstroke-width {s(w)}\nrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)}\n"


def rrect(x0, y0, x1, y1, r, fill, stroke="none", w=0.0):
    return f"fill '{fill}'\nstroke '{stroke}'\nstroke-width {s(w)}\nroundrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)} {s(r)},{s(r)}\n"


def ellipse(c, rx, ry, fill, stroke="none", w=0.0):
    return f"fill '{fill}'\nstroke '{stroke}'\nstroke-width {s(w)}\nellipse {s(c[0])},{s(c[1])} {s(rx)},{s(ry)} 0,360\n"


# The photograph (900 wide, plate 12..125 high) to the panel: x by 760/900, y stretched over the 2U
KX = W / 900.0
KNOB_Y = 91.0
LEGEND_Y = 56.0
KNOBS = {
    "threshold": (232 * KX, KNOB_Y),
    "attack": (302 * KX, KNOB_Y),
    "ratio": (366 * KX, KNOB_Y),
    "release": (446 * KX, KNOB_Y),
    "makeup": (517 * KX, KNOB_Y),
    "sidechainHp": (640.0, KNOB_Y),
}
KEYS = {"in": (592 * KX, 90.0), "link": (656 * KX, 90.0)}
KEY = 20.0
# the meter: the housing, its window, the needle's pivot
HOUSING = (90 * KX, 22.0, 190 * KX, 120.0)
WINDOW = (HOUSING[0] + 5.0, HOUSING[1] + 6.0, HOUSING[2] - 5.0, HOUSING[1] + 58.0)
PIVOT = ((WINDOW[0] + WINDOW[2]) / 2, WINDOW[3] + 12.0)
RADIUS = 36.0
SWEEP = 42.0

SCALES = {
    "threshold": (20.0, [(-15, "-15"), (-10, "-10"), (-5, "-5"), (0, "0"), (5, "+5"), (10, "+10")], -15.0, 10.0),
    "attack": (20.0, [(i, l) for i, l in enumerate((".1", ".3", "1", "3", "10", "30"))], 0.0, 5.0),
    "ratio": (20.0, [(0, "2"), (1, "4"), (2, "10")], 0.0, 2.0),
    "release": (20.0, [(i, l) for i, l in enumerate((".1", ".3", ".6", "1.2", "AUTO"))], 0.0, 4.0),
    "makeup": (20.0, [(-5, "-5"), (0, "0"), (5, "5"), (10, "10"), (15, "+15")], -5.0, 15.0),
    "sidechainHp": (20.0, [(0, "OFF"), (100, "100"), (200, "200"), (300, "300")], 0.0, 300.0),
}


def angle_of(name, v):
    r, marks, lo, hi = SCALES[name]
    if name == "ratio":
        return (v - 1) * 50.0
    return -135.0 + 270.0 * (v - lo) / (hi - lo)


def knob_scale(name):
    r, marks, lo, hi = SCALES[name]
    c = KNOBS[name]
    out = ""
    for v, label in marks:
        a = angle_of(name, v)
        out += dot(polar(c, a, r), 0.9, INK)
        p = polar(c, a, r + 4.4)
        out += text(p[0], p[1] + 1.1, label, 3.6 if len(label) < 4 else 3.0)
    if name in ("attack", "release", "threshold", "makeup"):
        # the dots between the marks where the numbers are fewer than the stops
        pass
    return out


def key_button(c, lit_label=None):
    """the square key: a dark frame, a cream cap with an amber lens (the lens is lit by the panel when on)"""
    x, y = c
    h = KEY / 2
    out = rrect(x - h - 1.4, y - h - 1.4, x + h + 1.4, y + h + 1.4, 2.2, "#262628")
    out += rrect(x - h, y - h, x + h, y + h, 1.6, "#d9d5cb", "#8a867c", 0.5)
    out += rrect(x - h + 2.2, y - h + 2.2, x + h - 2.2, y + h - 2.2, 1.0, "#cdc6b4", "#9a947f", 0.4)
    return out


def meter():
    x0, y0, x1, y1 = HOUSING
    out = rrect(x0, y0, x1, y1, 1.6, "#1b1c1f", "#0a0a0b", 0.6)
    out += rect(x0 + 1.0, y0 + 1.0, x1 - 1.0, y0 + 2.0, "rgba(255,255,255,0.05)")
    wx0, wy0, wx1, wy1 = WINDOW
    out += rrect(wx0 - 1.0, wy0 - 1.0, wx1 + 1.0, wy1 + 1.0, 1.0, "#3a3d44")
    out += rect(wx0, wy0, wx1, wy1, "#070a10")
    # the lit edge of the window's glass
    out += f"fill none\nstroke 'rgba(120,150,190,0.55)'\nstroke-width {s(0.6)}\nrectangle {s(wx0 + 0.4)},{s(wy0 + 0.4)} {s(wx1 - 0.4)},{s(wy1 - 0.4)}\n"
    # the scale: 0 to 20 dB, white, an arc and ticks with numbers
    def ang(db):
        return -SWEEP + 2 * SWEEP * db / 20.0

    prev = None
    for i in range(41):
        p = polar(PIVOT, ang(20 * i / 40), RADIUS)
        if prev is not None:
            out += line(prev, p, 0.45, "#e4e8ee")
        prev = p
    for db in range(0, 21, 4):
        a = ang(db)
        out += line(polar(PIVOT, a, RADIUS - 3.0), polar(PIVOT, a, RADIUS + 0.9), 0.6, "#eef1f5")
        p = polar(PIVOT, a, RADIUS + 5.0)
        out += text(p[0], p[1] + 1.2, str(db), 3.6, "#eef1f5")
    for db in range(0, 21, 2):
        if db % 4:
            a = ang(db)
            out += line(polar(PIVOT, a, RADIUS - 1.6), polar(PIVOT, a, RADIUS + 0.6), 0.35, "#cfd4db")
    out += text((wx0 + wx1) / 2, wy1 - 6.5, "dB", 3.2, "#eef1f5")
    out += text((wx0 + wx1) / 2, wy1 - 2.6, "COMPRESSION", 3.4, "#eef1f5")
    # the screw under the window
    c = ((x0 + x1) / 2, y1 - 17.0)
    out += ellipse(c, 3.0, 3.0, "#0e0e10", "#2c2d31", 0.5) + line((c[0] - 2.0, c[1] + 0.8), (c[0] + 2.0, c[1] - 0.8), 0.7, "#34353a")
    return out


def front():
    out = ""
    # the ears: slightly darker, with the oval mounting holes and the maker's name
    out += rect(0, 0, 60, H, "rgba(70,72,78,0.10)")
    out += line((60, 0), (60, H), 0.5, "rgba(60,60,64,0.35)")
    for y in (13.0, H - 13.0):
        out += rrect(13, y - 5.5, 34, y + 5.5, 5.5, "#4a4b4f", "#7c7d82", 0.6)
        out += rrect(14.4, y - 4.6, 32.6, y + 3.6, 4.4, "#2a2b2e")
    for y in (36.0, H - 36.0):
        out += ellipse((48, y), 3.0, 3.0, "#3e3f43", "#8a8b90", 0.5) + ellipse((48, y), 1.6, 1.6, "#26272a")
    for i, word in enumerate(("Solid", "State", "Logic")):
        out += text(11, 57 + 12 * i, word, 10.5, "#1b1c1f", SERIF, "start")
    out += meter()
    legend = {
        "threshold": "THRESHOLD",
        "attack": "ATTACK - mS",
        "ratio": "RATIO",
        "release": "RELEASE - S",
        "makeup": "MAKE-UP",
        "sidechainHp": "SIDE-CHAIN HP - Hz",
    }
    for name, label in legend.items():
        c = KNOBS[name]
        out += text(c[0], LEGEND_Y, label, 4.9, kerning=0.15)
        out += knob_scale(name)
    # the key buttons and their legends, and the dividers between the sections
    for name, label in (("in", "COMPRESSOR"), ("link", "STEREO LINK")):
        c = KEYS[name]
        out += text(c[0], LEGEND_Y, label, 4.9, kerning=0.15)
        out += key_button(c)
    for x in ((592 + 656) / 2 * KX + 0.0, 735 * KX):
        pass
    out += line((527, 40), (527, 114), 0.5, "rgba(60,60,64,0.55)")
    out += line((582, 40), (582, 114), 0.5, "rgba(60,60,64,0.55)")
    # the right end: the series' name (engraved text) and the ear's screws
    out += text(W - 66, 17, "G SERIES", 8.5, "#16335e", BOLD, "end", 0.2)
    out += text(W - 66, 25, "STEREO BUS COMPRESSOR", 3.4, INK, BOLD, "end", 0.2)
    out += rect(W - 60, 0, W, H, "rgba(70,72,78,0.10)")
    out += line((W - 60, 0), (W - 60, H), 0.5, "rgba(60,60,64,0.35)")
    for y in (13.0, H - 13.0):
        out += rrect(W - 34, y - 5.5, W - 13, y + 5.5, 5.5, "#4a4b4f", "#7c7d82", 0.6)
        out += rrect(W - 32.6, y - 4.6, W - 14.4, y + 3.6, 4.4, "#2a2b2e")
    for y in (36.0, H - 36.0):
        out += ellipse((W - 48, y), 3.0, 3.0, "#3e3f43", "#8a8b90", 0.5) + ellipse((W - 48, y), 1.6, 1.6, "#26272a")
    # plate edges
    out += line((0, 0.6), (W, 0.6), 1.0, "rgba(255,255,255,0.55)")
    out += line((0, H - 0.6), (W, H - 0.6), 1.0, "rgba(40,40,44,0.45)")
    return out


def render(name, mvg, top, bottom):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "ssl-bus-comp")
    os.makedirs(out_dir, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        draw = os.path.join(tmp, "panel.mvg")
        png = os.path.join(tmp, "panel.png")
        with open(draw, "w") as f:
            f.write(mvg)
        subprocess.run(["magick", "-size", f"{W * S}x{H * S}", f"gradient:{top}-{bottom}", "-draw", f"@{draw}",
                        "-strip", "-define", "png:compression-level=9", png], check=True)
        data = base64.b64encode(open(png, "rb").read()).decode()
    with open(os.path.join(out_dir, name), "w") as f:
        f.write(f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}">'
                f'<image width="{W}" height="{H}" href="data:image/png;base64,{data}"/></svg>\n')


def png(name, size, mvg):  # (kept for a panel that adds small images)
    here = os.path.dirname(os.path.abspath(__file__))
    out = os.path.join(here, "..", "..", "assets", "ssl-bus-comp", name)
    with tempfile.TemporaryDirectory() as tmp:
        draw = os.path.join(tmp, "b.mvg")
        with open(draw, "w") as f:
            f.write(mvg)
        subprocess.run(["magick", "-size", size, "xc:none", "-draw", f"@{draw}", "-strip", out], check=True)


render("front.svg", front(), PLATE_TOP, PLATE_BOT)
def r1(p):
    return (round(p[0], 1), round(p[1], 1))


print("places for panels/ssl_bus_comp.rs (x, y):")
for k, v in KNOBS.items():
    print(" ", k, r1(v))
for k, v in KEYS.items():
    print(" key", k, r1(v), "size", KEY)
print("  meter window", WINDOW, "pivot", r1(PIVOT), "radius", RADIUS, "sweep", SWEEP)
