#!/usr/bin/env python3
"""The 1176LN's front and back panels, drawn in vector (ImageMagick's MVG) from the measurements of a photograph of
one in a rack (Wikimedia Commons, The Midnite Wolf, 2024, CC0: a black face reissue, laid out as the black face
originals), with the original's names: the black anodized face of the Rev C to G units, "1176LN PEAK LIMITER" and
the UREI logo (the UREI manual's Figure 1-1). Rendered at twice their size and wrapped in SVG files that GPUI draws
at the screen's scale.

The panel is a 2U rack unit (lm_gui_plugins::rack_size(2, Full)): 760 x 140 logical pixels, the photograph's 19
inches. What moves (the knobs, the buttons, the meter's needle) is drawn live by the panel (panels/urei1176.rs,
analogwidgets.rs) over these: the knob dials here follow the knobs' travel, 270 degrees.

Run from this folder: python3 faceplate.py (writes ../../assets/urei1176/front.svg, back.svg and the flip buttons).
"""

import base64
import math
import os
import subprocess
import tempfile

W, H, S = 760, 140, 2
FONTS = "/System/Library/Fonts/"
SANS = FONTS + "Helvetica.ttc"
BOLD = "/System/Library/Fonts/Supplemental/Arial Bold.ttf"
INK = "#e6e4dc"
DIM = "#a9a7a0"
RED = "#b1262c"
FACE_INK = "#1d1d1f"

# Where things are (logical pixels): shared with panels/urei1176.rs
INPUT = (118.0, 70.0)
OUTPUT = (294.0, 70.0)
ATTACK = (421.0, 41.0)
RELEASE = (421.0, 99.0)
RATIO_X = 510.0
METER_X = 683.0
BUTTON_YS = (35.0, 57.0, 79.0, 101.0)
METER = (540.0, 30.0, 652.0, 97.0)
FACE = (546.0, 36.0, 646.0, 84.0)
PIVOT = (596.0, 108.0)
RADIUS = 56.0
ZERO = (212.0, 104.0)


def s(v):
    return v * S


def text(x, y, t, size, font=SANS, fill=INK, anchor="middle", kerning=0.0):
    t = t.replace("'", "\\'")
    return (
        f"push graphic-context\nfont '{font}'\nfont-size {s(size)}\nfill '{fill}'\nstroke none\n"
        f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n"
    )


def screw(x, y, r=4.0):
    """A rack screw: a domed black oxide head and its cross"""
    out = f"fill '#2a2b2d'\nstroke '#0b0b0c'\nstroke-width {s(0.4)}\ncircle {s(x)},{s(y)} {s(x + r)},{s(y)}\n"
    out += f"fill '#55585b'\nstroke none\ncircle {s(x - 0.8)},{s(y - 0.8)} {s(x - 0.8 + r * 0.55)},{s(y - 0.8)}\n"
    out += f"stroke '#0d0d0e'\nstroke-width {s(0.7)}\n"
    d = r * 0.62
    out += f"line {s(x - d)},{s(y)} {s(x + d)},{s(y)}\nline {s(x)},{s(y - d)} {s(x)},{s(y + d)}\n"
    return out


def at(center, angle, r):
    a = math.radians(angle)
    return center[0] + r * math.sin(a), center[1] - r * math.cos(a)


def dial(center, radius, marks, dots, size):
    """A knob's dial: white dots around its travel, and its numbers at the positions given (0 to 1 of the travel)"""
    out = f"fill '{INK}'\nstroke none\n"
    for k in range(dots + 1):
        x, y = at(center, -135.0 + 270.0 * k / dots, radius)
        out += f"circle {s(x)},{s(y)} {s(x + 0.75)},{s(y)}\n"
    for label, f in marks:
        x, y = at(center, -135.0 + 270.0 * f, radius + 9.0)
        out += text(x, y + size * 0.36, label, size)
    return out


def level_dial(center):
    """INPUT's and OUTPUT's dial: the INPUT's attenuation (dB) where the knob puts it (4 to 50 of its 0 to 50: 48 to
    0), and its stop (off)"""
    marks = [(str(d), (50.0 - 46.0 * d / 48.0) / 50.0) for d in (48, 36, 30, 24, 18, 12, 6, 0)]
    out = dial(center, 34.0, marks, 25, 6.4)
    x, y = at(center, -150.0, 34.0)
    out += text(x + 1.0, y + 6.0, "∞", 8.0)
    return out


def time_dial(center, off):
    """ATTACK's and RELEASE's dial: 1 to 7 (ATTACK: 0 is its OFF detent)"""
    lo = 0.0 if off else 1.0
    marks = [(str(n), (n - lo) / (7.0 - lo)) for n in (1, 3, 5, 7)]
    out = dial(center, 17.0, marks, 12, 5.0)
    if off:
        x, y = at(center, -135.0, 17.0)
        out += text(x - 2.0, y + 9.0, "OFF", 4.4)
    return out


def button_strip(x, labels):
    """A column of four square pushbuttons in their recessed strip (the buttons are drawn live), and their numbers"""
    out = f"fill '#0b0b0c'\nstroke '#2d2e30'\nstroke-width {s(0.5)}\n"
    out += f"roundrectangle {s(x - 8)},{s(BUTTON_YS[0] - 10)} {s(x + 8)},{s(BUTTON_YS[-1] + 10)} {s(1.5)},{s(1.5)}\n"
    for y, label in zip(BUTTON_YS, labels):
        if x < 600:
            out += text(x - 16, y + 2.2, label, 5.6, anchor="end")
        else:
            out += text(x + 16, y + 2.2, label, 5.6, anchor="start")
    return out


def vu_angle(vu):
    """The needle's angle (degrees from upright) at a VU reading: the scale is linear in voltage, +3 at full"""
    f = 10 ** (vu / 20.0) / 10 ** (3 / 20.0)
    return -42.0 + 84.0 * f


def meter():
    x0, y0, x1, y1 = METER
    fx0, fy0, fx1, fy1 = FACE
    out = ""
    # The bezel: a black frame, its inner edges sloping down to the glass, lit from the upper left
    out += f"fill '#121314'\nstroke '#3a3b3d'\nstroke-width {s(0.6)}\nrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)}\n"
    out += "stroke none\n"
    out += f"fill '#2c2d2f'\npolygon {s(x0 + 3)},{s(y0 + 3)} {s(x1 - 3)},{s(y0 + 3)} {s(fx1)},{s(fy0)} {s(fx0)},{s(fy0)}\n"
    out += f"fill '#242527'\npolygon {s(x0 + 3)},{s(y0 + 3)} {s(fx0)},{s(fy0)} {s(fx0)},{s(fy1)} {s(x0 + 3)},{s(y1 - 3)}\n"
    out += f"fill '#3c3d40'\npolygon {s(x1 - 3)},{s(y0 + 3)} {s(x1 - 3)},{s(y1 - 3)} {s(fx1)},{s(fy1)} {s(fx1)},{s(fy0)}\n"
    out += f"fill '#0f1011'\npolygon {s(x0 + 3)},{s(y1 - 3)} {s(fx0)},{s(fy1)} {s(fx1)},{s(fy1)} {s(x1 - 3)},{s(y1 - 3)}\n"
    # The face: the meter's lamp behind its yellowed card
    out += f"fill '#e8d79c'\nrectangle {s(fx0)},{s(fy0)} {s(fx1)},{s(fy1)}\n"

    def arc(a0, a1, r, color, width):
        (xa, ya), (xb, yb) = at(PIVOT, a0, r), at(PIVOT, a1, r)
        return (
            f"fill none\nstroke '{color}'\nstroke-width {s(width)}\n"
            f"path 'M {s(xa)},{s(ya)} A {s(r)},{s(r)} 0 0,1 {s(xb)},{s(yb)}'\n"
        )

    zero = vu_angle(0)
    out += arc(vu_angle(-20), zero, RADIUS, FACE_INK, 0.6)
    out += arc(zero, vu_angle(3), RADIUS + 0.9, RED, 2.0)
    for vu in [-20, -10, -7, -5, -3, -2, -1, 0, 1, 2, 3]:
        a = vu_angle(vu)
        color = RED if vu > 0 else FACE_INK
        (xa, ya), (xb, yb) = at(PIVOT, a, RADIUS), at(PIVOT, a, RADIUS + 3.4)
        out += f"stroke '{color}'\nstroke-width {s(0.5)}\nline {s(xa)},{s(ya)} {s(xb)},{s(yb)}\n"
        lx, ly = at(PIVOT, a, RADIUS + 6.8)
        out += text(lx, ly + 1.2, ("+" if vu > 0 else "") + str(vu), 3.5, fill=color)
    # The gain reduction's scale under the arc (dB, from the right: the needle falls as the gain comes down)
    for p in [20, 40, 60, 80, 100]:
        a = -42.0 + 84.0 * (p / 100.0) / 10 ** (3 / 20.0)
        (xa, ya), (xb, yb) = at(PIVOT, a, RADIUS - 0.4), at(PIVOT, a, RADIUS - 2.4)
        out += f"stroke '{FACE_INK}'\nstroke-width {s(0.45)}\nline {s(xa)},{s(ya)} {s(xb)},{s(yb)}\n"
        lx, ly = at(PIVOT, a, RADIUS - 5.6)
        out += text(lx, ly + 0.9, str(p), 3.0, fill=FACE_INK)
    out += text((fx0 + fx1) / 2, fy1 - 8.0, "UREI", 6.0, font=BOLD, fill=FACE_INK, kerning=0.6)
    lx, ly = at(PIVOT, -46.0, RADIUS + 1.0)
    out += text(lx, ly, "VU", 4.2, fill=FACE_INK)
    return out


def front():
    out = ""
    # The panel's edges: a lighter top edge and a shadowed bottom one
    out += f"stroke none\nfill '#3b3c3e'\nrectangle 0,0 {s(W)},{s(1)}\n"
    out += f"fill '#050506'\nrectangle 0,{s(H - 1.2)} {s(W)},{s(H)}\n"
    # The knobs' dials and names
    out += level_dial(INPUT) + text(INPUT[0] + 8, 131, "INPUT", 5.6, kerning=0.5)
    out += level_dial(OUTPUT) + text(OUTPUT[0], 131, "OUTPUT", 5.6, kerning=0.5)
    out += time_dial(ATTACK, True) + text(ATTACK[0] - 4, 13, "ATTACK", 5.0, kerning=0.4)
    out += time_dial(RELEASE, False) + text(RELEASE[0], 131, "RELEASE", 5.0, kerning=0.4)
    # The meter's zero adjustment: a screwdriver hole between the knobs
    out += f"fill '#000000'\nstroke '#2f3032'\nstroke-width {s(0.5)}\ncircle {s(ZERO[0])},{s(ZERO[1])} {s(ZERO[0] + 2.2)},{s(ZERO[1])}\n"
    # The buttons
    out += text(RATIO_X, 18, "RATIO", 5.0, kerning=0.4) + button_strip(RATIO_X, ["20", "12", "8", "4"])
    out += text(METER_X, 18, "METER", 5.0, kerning=0.4) + button_strip(METER_X, ["GR", "+8", "+4", "OFF"])
    out += meter()
    # The names under the meter
    out += text(596, 110, "1176LN  PEAK  LIMITER", 5.2, kerning=0.8)
    out += f"fill none\nstroke '{INK}'\nstroke-width {s(0.6)}\nroundrectangle {s(575)},{s(115)} {s(617)},{s(129)} {s(2)},{s(2)}\n"
    out += text(596, 126.5, "UREI", 10.0, font=BOLD, kerning=1.2)
    out += text(26, 131, "MODEL 1176LN", 3.8, fill=DIM, anchor="start", kerning=0.4)
    for x, y in [(12, 16), (12, 124), (748, 16), (748, 124)]:
        out += screw(x, y)
    return out


def back():
    out = ""
    out += f"stroke none\nfill '#4a4c4f'\nrectangle 0,0 {s(W)},{s(1)}\nfill '#1b1c1e'\nrectangle 0,{s(H - 1.2)} {s(W)},{s(H)}\n"
    out += text(W / 2, 18, "1176LN  REAR", 6.0, fill="#c8ccce", kerning=1.0)

    def strip(x, label, numbers):
        o = text(x + 44, 42, label, 5.0, fill="#d9dcdd", kerning=0.6)
        o += f"fill '#1c1d1f'\nstroke '#77797b'\nstroke-width {s(0.5)}\nroundrectangle {s(x)},{s(50)} {s(x + 88)},{s(74)} {s(2)},{s(2)}\n"
        for k, n in enumerate(numbers):
            cx = x + 9 + k * 17.5
            o += screw(cx, 62, 3.8) + text(cx, 83, n, 4.2, fill="#c8ccce")
        return o

    out += strip(40, "INPUT", ["+", "-", "G", "", ""])
    out += strip(150, "OUTPUT", ["+", "-", "G", "", ""])
    out += text(304, 42, "STEREO INTERCONNECT J1", 4.6, fill="#d9dcdd", kerning=0.4)
    out += f"fill '#0d0e10'\nstroke '#808385'\nstroke-width {s(0.6)}\ncircle {s(304)},{s(62)} {s(312)},{s(62)}\n"
    out += f"fill '#b9bdbf'\nstroke none\ncircle {s(304)},{s(62)} {s(306.5)},{s(62)}\n"
    out += f"fill '#111214'\nstroke '#808385'\nstroke-width {s(0.6)}\ncircle {s(640)},{s(62)} {s(649)},{s(62)}\n"
    out += text(640, 85, "FUSE 1/4 A", 4.2, fill="#c8ccce")
    out += f"fill '#0d0e10'\nstroke none\ncircle {s(706)},{s(62)} {s(713)},{s(62)}\n" + text(706, 85, "120 V 50-60 ~", 4.2, fill="#c8ccce")
    for x, y in [(12, 16), (12, 124), (748, 16), (748, 124)]:
        out += screw(x, y)
    return out


def render(name, mvg, top, bottom, noise):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "urei1176")
    os.makedirs(out_dir, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        draw = os.path.join(tmp, "panel.mvg")
        png = os.path.join(tmp, "panel.png")
        with open(draw, "w") as f:
            f.write(mvg)
        subprocess.run(
            [
                "magick", "-size", f"{W * S}x{H * S}", f"gradient:{top}-{bottom}",
                "-attenuate", str(noise), "+noise", "Gaussian",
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


def flip_button(name, lit):
    """The small button that turns the unit around: a rounded plate with a turning arrow"""
    here = os.path.dirname(os.path.abspath(__file__))
    out = os.path.join(here, "..", "..", "assets", "urei1176", name)
    plate, ink = ("#e7c46a", "#2a2418") if lit else ("#2b2d30", "#c9cdcf")
    mvg = (
        f"fill '{plate}'\nstroke '#000000'\nstroke-width 1\nroundrectangle 0.5,0.5 21.5,13.5 3,3\n"
        f"fill none\nstroke '{ink}'\nstroke-width 1.4\npath 'M 6,9.5 A 5,4 0 1,1 15,9.5'\n"
        f"fill '{ink}'\nstroke none\npolygon 13,7.5 17.5,9 14.5,12.2\n"
    )
    with tempfile.TemporaryDirectory() as tmp:
        draw = os.path.join(tmp, "b.mvg")
        with open(draw, "w") as f:
            f.write(mvg)
        subprocess.run(["magick", "-size", "22x14", "xc:none", "-draw", f"@{draw}", "-strip", out], check=True)


render("front.svg", front(), "#1d1e20", "#141516", 0.0)
render("back.svg", back(), "#2e3033", "#232527", 0.0)
flip_button("flip.png", False)
flip_button("flip_lit.png", True)
