#!/usr/bin/env python3
"""The Fairchild 670's front and back panels, drawn in vector (ImageMagick's MVG) from the measurements of two
photographs (Wikimedia Commons, CC BY 2.0: "Fairchild Model 670 Compressor" and "Fairchild 670 Compressor at Audio Mix
House", 2014): a grey 14 inch panel, its black etched plate with the two meters, the METERING switches with the ZERO
and BAL screwdriver adjustments, INPUT GAIN, THRESHOLD and TIME CONSTANT for each channel, the AGC mode switch, the ON
switch and the fuse. Rendered at twice their size and wrapped in SVG files that GPUI draws at the screen's scale.

The panel is an 8U rack unit (lm_gui_plugins::rack_size(8, Full)): 760 x 560 logical pixels, the photographs' 19
inches. What moves (the knobs, the needles) is drawn live by the panel (panels/fairchild670.rs, analogwidgets.rs) over
these: the dials here follow the knobs' travel, 270 degrees.

Run from this folder: python3 faceplate.py (writes ../../assets/fairchild670/front.svg, back.svg and the flip buttons).
"""

import base64
import math
import os
import subprocess
import tempfile

W, H, S = 760, 560, 2
FONTS = "/System/Library/Fonts/"
SANS = FONTS + "Helvetica.ttc"
LOGO = "/System/Library/Fonts/Supplemental/Arial Bold Italic.ttf"
INK = "#e9e6dc"
FACE_INK = "#1d1d1f"
RED = "#b1262c"

# Where things are (logical pixels): shared with panels/fairchild670.rs
PLATE = (90.0, 30.0, 670.0, 354.0)
METERS = ((185.0, 106.0), (185.0, 252.0))
METERING = ((280.0, 114.0), (280.0, 262.0))
TRIMS = (((262.0, 168.0), (318.0, 168.0)), ((262.0, 308.0), (318.0, 308.0)))
INPUT = ((378.0, 114.0), (378.0, 264.0))
THRESHOLD = ((482.0, 116.0), (482.0, 266.0))
TIME = ((597.0, 104.0), (597.0, 300.0))
AGC = (597.0, 205.0)
ON = (112.0, 104.0)
FUSE = (112.0, 252.0)
METER_W, METER_H = 104.0, 106.0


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


def screw(x, y, r=5.0, fill="#9aa0a3"):
    out = f"fill '{fill}'\nstroke '#4b4f51'\nstroke-width {s(0.4)}\ncircle {s(x)},{s(y)} {s(x + r)},{s(y)}\n"
    out += f"fill '#d0d4d6'\nstroke none\ncircle {s(x - 0.8)},{s(y - 0.8)} {s(x - 0.8 + r * 0.55)},{s(y - 0.8)}\n"
    out += f"stroke '#3a3d3f'\nstroke-width {s(0.9)}\nline {s(x - r * 0.6)},{s(y)} {s(x + r * 0.6)},{s(y)}\n"
    return out


def trim(x, y):
    """A screwdriver adjustment through the plate: a bushing and its slot"""
    out = f"fill '#8d9294'\nstroke '#2a2c2e'\nstroke-width {s(0.4)}\ncircle {s(x)},{s(y)} {s(x + 4.2)},{s(y)}\n"
    out += f"fill '#c5c9cb'\nstroke none\ncircle {s(x - 0.5)},{s(y - 0.5)} {s(x + 2.4)},{s(y - 0.5)}\n"
    out += f"stroke '#2b2d2f'\nstroke-width {s(0.8)}\nline {s(x - 2.6)},{s(y + 1.6)} {s(x + 2.6)},{s(y - 1.6)}\n"
    return out


def dial(center, radius, labels, dots, size):
    """Numbers (and dots between) round a knob over its 270 degrees: `labels` evenly from left to right"""
    out = f"fill '{INK}'\nstroke none\n"
    n = len(labels) - 1
    for k, label in enumerate(labels):
        x, y = at(center, -135.0 + 270.0 * k / n, radius)
        if label:
            out += text(x, y + size * 0.36, label, size)
    for k in range(dots + 1):
        if dots and k % (dots // n if n else 1) != 0:
            x, y = at(center, -135.0 + 270.0 * k / dots, radius)
            out += f"circle {s(x)},{s(y)} {s(x + 0.9)},{s(y)}\n"
    return out


def vu_angle(vu):
    f = 10 ** (vu / 20.0) / 10 ** (3 / 20.0)
    return -42.0 + 84.0 * f


def meter(cx, cy):
    """A Fairchild-faced VU meter in its black bakelite case, the zero screw below its window"""
    x0, y0, x1, y1 = cx - METER_W / 2, cy - METER_H / 2, cx + METER_W / 2, cy + METER_H / 2
    out = f"fill '#0c0c0d'\nstroke '#2c2d2f'\nstroke-width {s(0.6)}\nroundrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)} {s(6)},{s(6)}\n"
    fx0, fy0, fx1, fy1 = x0 + 7, y0 + 7, x1 - 7, y0 + 66
    out += f"fill '#ede3c4'\nstroke '#000000'\nstroke-width {s(0.6)}\nroundrectangle {s(fx0)},{s(fy0)} {s(fx1)},{s(fy1)} {s(3)},{s(3)}\n"
    pivot = ((fx0 + fx1) / 2, fy1 + 24)
    radius = 58.0

    def arc(a0, a1, r, color, width):
        (xa, ya), (xb, yb) = at(pivot, a0, r), at(pivot, a1, r)
        return f"fill none\nstroke '{color}'\nstroke-width {s(width)}\npath 'M {s(xa)},{s(ya)} A {s(r)},{s(r)} 0 0,1 {s(xb)},{s(yb)}'\n"

    zero = vu_angle(0)
    out += arc(vu_angle(-20), zero, radius, FACE_INK, 0.6) + arc(zero, vu_angle(3), radius + 0.8, RED, 1.8)
    for vu in [-20, -10, -7, -5, -3, -2, -1, 0, 1, 2, 3]:
        a = vu_angle(vu)
        color = RED if vu > 0 else FACE_INK
        (xa, ya), (xb, yb) = at(pivot, a, radius), at(pivot, a, radius + 3.2)
        out += f"stroke '{color}'\nstroke-width {s(0.5)}\nline {s(xa)},{s(ya)} {s(xb)},{s(yb)}\n"
        lx, ly = at(pivot, a, radius + 6.6)
        out += text(lx, ly + 1.2, ("+" if vu > 0 else "") + str(vu), 3.4, fill=color)
    for p in [20, 40, 60, 80, 100]:
        a = -42.0 + 84.0 * (p / 100.0) / 10 ** (3 / 20.0)
        lx, ly = at(pivot, a, radius - 5.4)
        out += text(lx, ly + 0.9, str(p), 2.9, fill=FACE_INK)
    lx, ly = at(pivot, -47.0, radius + 1.0)
    out += text(lx, ly, "VU", 4.0, fill=FACE_INK)
    out += text((fx0 + fx1) / 2, fy1 - 12, "FAIRCHILD", 4.6, fill=FACE_INK, kerning=1.0)
    # The case's lower part, its zero screw
    out += f"fill '#1a1a1c'\nstroke none\nrectangle {s(cx - 9)},{s(fy1 + 4)} {s(cx + 9)},{s(y1 - 5)}\n"
    out += screw(cx, y1 - 13, 3.4, fill="#6b6f72")
    return out


def front():
    out = ""
    # The grey panel's edges
    out += f"stroke none\nfill '#d7dcde'\nrectangle 0,0 {s(W)},{s(1.2)}\nfill '#7f8689'\nrectangle 0,{s(H - 1.4)} {s(W)},{s(H)}\n"
    # The black plate, its edge catching the light
    x0, y0, x1, y1 = PLATE
    out += f"fill '#121213'\nstroke '#2f3133'\nstroke-width {s(0.8)}\nroundrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)} {s(4)},{s(4)}\n"
    out += f"stroke '#3b3d40'\nstroke-width {s(0.6)}\nline {s(x0 + 4)},{s(y0 + 1)} {s(x1 - 4)},{s(y0 + 1)}\n"
    for i, side in enumerate(("LEFT", "RIGHT")):
        lat = "LAT" if i == 0 else "VERT"
        out += meter(*METERS[i])
        mx, my = METERING[i]
        out += text(mx, my - 52, f"{side}-{lat}", 5.2, kerning=0.4) + text(mx, my - 45, "METERING", 5.2, kerning=0.4)
        for label, angle in (("BAL", -50.0), ("ZERO", 0.0), ("BAL", 50.0)):
            x, y = at((mx, my), angle, 30.0)
            out += text(x, y + 2.0, label, 5.0, kerning=0.3)
        (zx, zy), (bx, by) = TRIMS[i]
        out += trim(zx, zy) + text(zx, zy - 8, "ZERO", 4.6) + trim(bx, by) + text(bx, by - 8, "BAL", 4.6)
        ix, iy = INPUT[i]
        out += text(ix, iy - 58, f"{side} CHANNEL", 5.2, kerning=0.4) + text(ix, iy - 51, "INPUT GAIN", 5.2, kerning=0.4)
        labels = [str(20 - 2 * k) for k in range(11)]
        out += dial((ix, iy), 44.0, labels, 20, 5.0)
        tx, ty = THRESHOLD[i]
        out += text(tx, ty - 60, f"{side}-{lat}", 5.2, kerning=0.4) + text(tx, ty - 53, "THRESHOLD", 5.2, kerning=0.4)
        out += dial((tx, ty), 44.0, [str(k) for k in range(11)], 0, 5.4)
        cx, cy = TIME[i]
        out += text(cx, cy - 38, f"{side}-{lat}", 4.8, kerning=0.4) + text(cx, cy - 31, "TIME CONSTANT", 4.8, kerning=0.4)
        out += dial((cx, cy), 26.0, [str(k) for k in range(1, 7)], 0, 5.0)
    ax, ay = AGC
    out += text(ax, ay - 34, "AGC", 5.0, kerning=0.4)
    out += text(ax - 30, ay - 18, "LEFT", 4.6, anchor="middle") + text(ax - 30, ay - 12, "RIGHT", 4.6, anchor="middle")
    out += text(ax + 30, ay - 18, "LAT", 4.6, anchor="middle") + text(ax + 30, ay - 12, "VERT", 4.6, anchor="middle")
    # ON, its toggle switch (the lever up), and the fuse holder
    x, y = ON
    out += text(x, y - 18, "ON", 5.0)
    out += f"fill '#9ea3a5'\nstroke '#55595b'\nstroke-width {s(0.5)}\ncircle {s(x)},{s(y)} {s(x + 7.5)},{s(y)}\n"
    out += f"fill '#d6dadb'\nstroke none\ncircle {s(x)},{s(y)} {s(x + 5)},{s(y)}\n"
    out += f"stroke '#00000040'\nstroke-width {s(3.6)}\nstroke-linecap round\nline {s(x + 1.4)},{s(y + 1.8)} {s(x + 1.6)},{s(y - 10.3)}\n"
    out += f"stroke '#b9bdbf'\nstroke-width {s(3.0)}\nline {s(x)},{s(y)} {s(x)},{s(y - 12.5)}\n"
    out += f"stroke none\nfill '#c4c8ca'\ncircle {s(x)},{s(y - 12.5)} {s(x + 2.6)},{s(y - 12.5)}\n"
    x, y = FUSE
    out += f"fill '#0b0b0c'\nstroke '#3a3c3e'\nstroke-width {s(0.6)}\ncircle {s(x)},{s(y)} {s(x + 10)},{s(y)}\n"
    out += text(x, y + 2, "FUSE", 4.2) + text(x, y + 20, "5A", 5.0)
    # The maker's name, etched
    out += text(470, 336, "FAIRCHILD", 15.0, font=LOGO, anchor="end")
    out += text(474, 328, "RECORDING EQPT. CORP.", 3.6, anchor="start") + text(474, 334, "LONG ISLAND CITY, N.Y.", 3.6, anchor="start")
    out += text(560, 334, "MODEL 670", 6.0, anchor="start", kerning=0.4)
    # The plate's and the panel's screws
    for xy in [(98, 38), (662, 38), (98, 346), (662, 346)]:
        out += screw(*xy, r=3.2, fill="#6b6f72")
    for xy in [(30, 40), (730, 40), (30, 280), (730, 280), (30, 520), (730, 520)]:
        out += screw(*xy)
    return out


def back():
    out = f"stroke none\nfill '#5c6062'\nrectangle 0,0 {s(W)},{s(1)}\nfill '#25272a'\nrectangle 0,{s(H - 1.2)} {s(W)},{s(H)}\n"
    out += text(W / 2, 36, "MODEL 670  INSIDE THE CHASSIS", 7.0, fill="#c8ccce", kerning=1.0)
    out += text(190, 130, "DC THRESHOLD", 6.0, fill="#d9dcdd", kerning=0.6)
    out += text(190, 140, "(SCREWDRIVER ADJUSTMENTS)", 4.4, fill="#a9adaf", kerning=0.4)
    for i, (label, y) in enumerate((("LEFT-LAT", 190.0), ("RIGHT-VERT", 260.0))):
        out += text(120, y + 3, label, 5.0, fill="#c8ccce", anchor="start")
    for xy in [(30, 40), (730, 40), (30, 520), (730, 520)]:
        out += screw(*xy)
    return out


def render(name, mvg, top, bottom):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "fairchild670")
    os.makedirs(out_dir, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        draw = os.path.join(tmp, "panel.mvg")
        png = os.path.join(tmp, "panel.png")
        with open(draw, "w") as f:
            f.write(mvg)
        subprocess.run(
            ["magick", "-size", f"{W * S}x{H * S}", f"gradient:{top}-{bottom}", "-draw", f"@{draw}",
             "-strip", "-define", "png:compression-level=9", png],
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
    here = os.path.dirname(os.path.abspath(__file__))
    out = os.path.join(here, "..", "..", "assets", "fairchild670", name)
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


render("front.svg", front(), "#b4bcc0", "#a3abaf")
render("back.svg", back(), "#3d4043", "#2b2d30")
flip_button("flip.png", False)
flip_button("flip_lit.png", True)
