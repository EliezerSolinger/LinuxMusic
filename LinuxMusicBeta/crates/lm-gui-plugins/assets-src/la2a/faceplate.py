#!/usr/bin/env python3
"""The LA-2A's front and back panels, drawn in vector (ImageMagick's MVG) from the measurements of a photograph of
two units (Wikimedia Commons, PatchWerk Recording Studios, 2007: the Teletronix face, without the reissue's logo),
rendered at twice their size and wrapped in SVG files that GPUI draws at the screen's scale.

The panel is a 3U rack unit (lm_gui_plugins::rack_size(3, Full)): 760 x 210 logical pixels, the photograph's
19 inches. What moves (the knobs, the meter's needle, the switches' levers) is drawn live by the panel
(panels/la2a.rs, analogwidgets.rs) over these: the knob scales here follow the knobs' travel, 270 degrees.

Run from this folder: python3 faceplate.py (writes ../../assets/la2a/front.svg and back.svg).
"""

import base64
import math
import os
import subprocess
import tempfile

W, H, S = 760, 210, 2
FONTS = "/System/Library/Fonts/Supplemental/"
LOGO = FONTS + "Arial Narrow Bold Italic.ttf"
LETTERS = FONTS + "Futura.ttc"
RED = "#b1262c"
INK = "#1d1d1f"

# Where things are (logical pixels): shared with panels/la2a.rs
GAIN = (220.0, 127.0)
PEAK = (542.0, 125.0)
SELECTOR = (642.0, 73.0)
LIMIT_SWITCH = (79.0, 145.0)
POWER_SWITCH = (643.0, 145.0)
METER = (304.0, 44.0, 459.0, 135.0)
FACE = (319.0, 58.0, 444.0, 121.0)
PIVOT = (381.5, 145.0)
RADIUS = 71.0


def s(v):
    return v * S


def text(x, y, t, size, font=LETTERS, fill=INK, anchor="middle", kerning=0.0):
    return (
        f"push graphic-context\nfont '{font}'\nfont-size {s(size)}\nfill '{fill}'\nstroke none\n"
        f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n"
    )


def screw(x, y, r=4.2):
    """A slotted (Phillips) screw head: a domed chrome disc and its cross"""
    out = f"fill '#8d9294'\nstroke '#5b5f61'\nstroke-width {s(0.4)}\ncircle {s(x)},{s(y)} {s(x + r)},{s(y)}\n"
    out += f"fill '#c9cdce'\nstroke none\ncircle {s(x - 0.8)},{s(y - 0.8)} {s(x - 0.8 + r * 0.62)},{s(y - 0.8)}\n"
    out += f"stroke '#4b4f51'\nstroke-width {s(0.7)}\n"
    d = r * 0.62
    out += f"line {s(x - d)},{s(y)} {s(x + d)},{s(y)}\nline {s(x)},{s(y - d)} {s(x)},{s(y + d)}\n"
    return out


def scale(center, radius, size):
    """A knob's dial: 0 to 100 every 10 over the knob's 270 degrees"""
    out = ""
    for i in range(11):
        a = math.radians(-135.0 + 27.0 * i)
        x = center[0] + radius * math.sin(a)
        y = center[1] - radius * math.cos(a) + size * 0.36
        out += text(x, y, str(i * 10), size)
    return out


def toggle_bezel(x, y):
    """A toggle switch's mounting: its knurled nut and the bushing the lever comes out of"""
    out = f"fill '#9ea3a5'\nstroke '#55595b'\nstroke-width {s(0.5)}\n"
    pts = " ".join(
        f"{s(x + 7.5 * math.cos(math.radians(30 + 60 * k)))},{s(y + 7.5 * math.sin(math.radians(30 + 60 * k)))}"
        for k in range(6)
    )
    out += f"polygon {pts}\n"
    out += f"fill '#d6dadb'\nstroke none\ncircle {s(x)},{s(y)} {s(x + 5.2)},{s(y)}\n"
    out += f"fill '#707577'\ncircle {s(x)},{s(y)} {s(x + 3.0)},{s(y)}\n"
    return out


def vu_value_angle(vu):
    """The needle's angle (degrees from upright) at a VU reading: the scale is linear in voltage, +3 at full"""
    f = 10 ** (vu / 20.0) / 10 ** (3 / 20.0)
    return -45.0 + 90.0 * f


def meter():
    x0, y0, x1, y1 = METER
    fx0, fy0, fx1, fy1 = FACE
    out = ""
    # The bezel: a dark frame whose inner edges slope down to the glass, lit from the upper left
    out += f"fill '#3b3e40'\nstroke '#2a2c2e'\nstroke-width {s(0.6)}\nrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)}\n"
    out += "stroke none\n"
    out += f"fill '#55595c'\npolygon {s(x0 + 4)},{s(y0 + 4)} {s(x1 - 4)},{s(y0 + 4)} {s(fx1)},{s(fy0)} {s(fx0)},{s(fy0)}\n"
    out += f"fill '#4a4e50'\npolygon {s(x0 + 4)},{s(y0 + 4)} {s(fx0)},{s(fy0)} {s(fx0)},{s(fy1)} {s(x0 + 4)},{s(y1 - 4)}\n"
    out += f"fill '#8f9496'\npolygon {s(x1 - 4)},{s(y0 + 4)} {s(x1 - 4)},{s(y1 - 4)} {s(fx1)},{s(fy1)} {s(fx1)},{s(fy0)}\n"
    out += f"fill '#2e3133'\npolygon {s(x0 + 4)},{s(y1 - 4)} {s(fx0)},{s(fy1)} {s(fx1)},{s(fy1)} {s(x1 - 4)},{s(y1 - 4)}\n"
    # The face
    out += f"fill '#efe5c0'\nrectangle {s(fx0)},{s(fy0)} {s(fx1)},{s(fy1)}\n"
    out += text((fx0 + fx1) / 2, fy0 + 6.5, "VU LEVEL INDICATOR", 3.6, kerning=0.25)
    px, py = PIVOT

    def at(angle, r):
        a = math.radians(angle)
        return px + r * math.sin(a), py - r * math.cos(a)

    def arc(a0, a1, r, color, width):
        (xa, ya), (xb, yb) = at(a0, r), at(a1, r)
        return (
            f"fill none\nstroke '{color}'\nstroke-width {s(width)}\n"
            f"path 'M {s(xa)},{s(ya)} A {s(r)},{s(r)} 0 0,1 {s(xb)},{s(yb)}'\n"
        )

    zero = vu_value_angle(0)
    out += arc(vu_value_angle(-20), zero, RADIUS, INK, 0.7)
    out += arc(zero, vu_value_angle(3), RADIUS + 1.1, RED, 2.4)
    for vu in [-20, -10, -7, -5, -3, -2, -1, 0, 1, 2, 3]:
        a = vu_value_angle(vu)
        color = RED if vu > 0 else INK
        (xa, ya), (xb, yb) = at(a, RADIUS), at(a, RADIUS + 4.2)
        out += f"stroke '{color}'\nstroke-width {s(0.6)}\nline {s(xa)},{s(ya)} {s(xb)},{s(yb)}\n"
        lx, ly = at(a, RADIUS + 8.2)
        label = ("+" if vu > 0 else "") + str(vu)
        out += text(lx, ly + 1.4, label, 4.0, fill=color)
    # The percentage scale under the arc
    for p in [20, 40, 60, 80, 100]:
        a = -45.0 + 90.0 * (p / 100.0) / 10 ** (3 / 20.0)
        (xa, ya), (xb, yb) = at(a, RADIUS - 0.5), at(a, RADIUS - 2.8)
        out += f"stroke '{INK}'\nstroke-width {s(0.5)}\nline {s(xa)},{s(ya)} {s(xb)},{s(yb)}\n"
        lx, ly = at(a, RADIUS - 6.5)
        out += text(lx, ly + 1.0, str(p), 3.0)
    for k in range(1, 20):
        a = -45.0 + 90.0 * (k / 20.0) / 10 ** (3 / 20.0)
        if k % 4 == 0:
            continue
        cx, cy = at(a, RADIUS - 1.6)
        out += f"fill '{INK}'\nstroke none\ncircle {s(cx)},{s(cy)} {s(cx + 0.35)},{s(cy)}\n"
    lx, ly = at(-49.5, RADIUS + 2.5)
    out += text(lx, ly, "VU", 5.0)
    rx, ry = at(49.5, RADIUS + 2.5)
    out += text(rx, ry, "VU", 5.0, fill=RED)
    out += text((fx0 + fx1) / 2, fy1 - 8.5, "TELETRONIX", 9.5, font=LOGO)
    return out


def front():
    out = ""
    # The panel's edges: a lighter top edge and a shadowed bottom one
    out += f"stroke none\nfill '#dfe2e2'\nrectangle 0,0 {s(W)},{s(1)}\n"
    out += f"fill '#9fa3a4'\nrectangle 0,{s(H - 1.2)} {s(W)},{s(H)}\n"
    # The logo, its double line rising to the model's name
    out += text(80, 56, "TELETRONIX", 22.0, font=LOGO, fill=RED, anchor="start")
    out += text(84, 65.5, "ENGINEERING CO", 4.2, fill=RED, anchor="start", kerning=2.2)
    for d in (0.0, 3.2):
        out += (
            f"fill none\nstroke '{RED}'\nstroke-width {s(0.9)}\n"
            f"polyline {s(78)},{s(71 + d)} {s(175 + d * 0.5)},{s(71 + d)} {s(191 + d * 0.5)},{s(37 + d)} {s(264)},{s(37 + d)}\n"
        )
    out += text(228, 50, "LEVELING AMPLIFIER", 5.0, kerning=0.4)
    out += text(228, 63, "MODEL LA-2A", 5.0, kerning=0.4)
    out += meter()
    # The knobs' dials and names
    out += scale(GAIN, 35.5, 7.0) + text(GAIN[0], 186, "GAIN", 5.4, kerning=0.4)
    out += scale(PEAK, 35.5, 7.0) + text(PEAK[0], 185, "PEAK REDUCTION", 5.4, kerning=0.4)
    # The meter selector
    out += text(SELECTOR[0], 29, "GAIN REDUCTION", 4.6, kerning=0.3)
    out += text(SELECTOR[0] - 40, 40, "OUTPUT +10", 4.6, kerning=0.3)
    out += text(SELECTOR[0] + 43, 40, "OUTPUT +4", 4.6, kerning=0.3)
    # The switches
    out += text(LIMIT_SWITCH[0] + 2, 123, "LIMIT", 4.6, kerning=0.3) + text(LIMIT_SWITCH[0] + 2, 170, "COMPRESS", 4.6, kerning=0.3)
    out += toggle_bezel(*LIMIT_SWITCH)
    out += text(POWER_SWITCH[0] + 1, 120, "ON", 4.6, kerning=0.3) + text(POWER_SWITCH[0], 167, "POWER", 4.6, kerning=0.3)
    out += toggle_bezel(*POWER_SWITCH)
    # The power switch's lever, up (on): the insert's bypass is the host's
    x, y = POWER_SWITCH
    out += f"stroke '#00000040'\nstroke-width {s(3.6)}\nstroke-linecap round\nline {s(x + 1.4)},{s(y + 1.8)} {s(x + 1.6)},{s(y - 10.3)}\n"
    out += f"stroke '#b9bdbf'\nstroke-width {s(3.0)}\nline {s(x)},{s(y)} {s(x)},{s(y - 12.5)}\n"
    out += f"stroke '#e9ebec'\nstroke-width {s(1.0)}\nline {s(x - 0.6)},{s(y - 1)} {s(x - 0.6)},{s(y - 12)}\n"
    out += f"stroke none\nfill '#c4c8ca'\ncircle {s(x)},{s(y - 12.5)} {s(x + 2.6)},{s(y - 12.5)}\n"
    out += f"fill '#ffffffc8'\ncircle {s(x - 0.8)},{s(y - 13.3)} {s(x + 0.1)},{s(y - 13.3)}\n"
    # The meter's zero adjustment, a screwdriver slot in a hex bushing
    out += toggle_bezel(118, 145) + f"stroke '#2b2d2f'\nstroke-width {s(0.8)}\nline {s(115.5)},{s(147.5)} {s(120.5)},{s(142.5)}\n"
    for x, y in [(73, 17), (686, 15), (62, 198), (276, 197), (488, 197), (701, 195), (455, 37)]:
        out += screw(x, y)
    out += screw(381, 162, 1.6)
    return out


def back():
    out = ""
    out += f"stroke none\nfill '#5c6062'\nrectangle 0,0 {s(W)},{s(1)}\nfill '#25272a'\nrectangle 0,{s(H - 1.2)} {s(W)},{s(H)}\n"
    out += text(W / 2, 22, "LA-2A  REAR", 6.0, fill="#c8ccce", kerning=1.0)

    def strip(x, label, numbers):
        o = text(x + 44, 62, label, 5.0, fill="#d9dcdd", kerning=0.6)
        o += f"fill '#1c1d1f'\nstroke '#77797b'\nstroke-width {s(0.5)}\nroundrectangle {s(x)},{s(70)} {s(x + 88)},{s(96)} {s(2)},{s(2)}\n"
        for k, n in enumerate(numbers):
            cx = x + 9 + k * 17.5
            o += screw(cx, 83, 4.0) + text(cx, 105, n, 4.2, fill="#c8ccce")
        return o

    out += strip(60, "TB1  INPUT", ["1", "2", "3", "4", "5"])
    out += strip(170, "TB2  OUTPUT", ["6", "7", "8", "9", "10"])
    out += text(258, 125, "6 STEREO PARALLEL   7 GROUND", 4.0, fill="#c8ccce")
    # The emphasis pot, its bushing; the fuse holder; the line cord's grommet
    out += text(400, 62, "LIM. RESP. ADJ.  R37", 5.0, fill="#d9dcdd", kerning=0.4)
    out += text(400, 112, "FLAT", 4.2, fill="#c8ccce", anchor="end") + text(432, 112, "HF", 4.2, fill="#c8ccce", anchor="start")
    out += f"fill '#111214'\nstroke '#808385'\nstroke-width {s(0.6)}\ncircle {s(600)},{s(84)} {s(611)},{s(84)}\n"
    out += text(600, 110, "FUSE 3/8 A SB", 4.2, fill="#c8ccce")
    out += f"fill '#0d0e10'\nstroke none\ncircle {s(690)},{s(84)} {s(698)},{s(84)}\n" + text(690, 110, "115 V 50-60 ~", 4.2, fill="#c8ccce")
    for x, y in [(30, 18), (730, 18), (30, 192), (730, 192)]:
        out += screw(x, y)
    return out


def render(name, mvg, top, bottom, noise):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "la2a")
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


render("front.svg", front(), "#d2d5d5", "#bcc0c1", 0.0)
render("back.svg", back(), "#3d4043", "#2b2d30", 0.0)


def flip_button(name, lit):
    """The small button that turns the unit around: a rounded plate with a turning arrow"""
    here = os.path.dirname(os.path.abspath(__file__))
    out = os.path.join(here, "..", "..", "assets", "la2a", name)
    plate, ink = ("#e7c46a", "#2a2418") if lit else ("#2b2d30", "#c9cdcf")
    mvg = (
        f"fill '{plate}'\nstroke '#111214'\nstroke-width 1\nroundrectangle 0.5,0.5 21.5,13.5 3,3\n"
        f"fill none\nstroke '{ink}'\nstroke-width 1.4\npath 'M 6,9.5 A 5,4 0 1,1 15,9.5'\n"
        f"fill '{ink}'\nstroke none\npolygon 13,7.5 17.5,9 14.5,12.2\n"
    )
    with tempfile.TemporaryDirectory() as tmp:
        draw = os.path.join(tmp, "b.mvg")
        with open(draw, "w") as f:
            f.write(mvg)
        subprocess.run(
            ["magick", "-size", "22x14", "xc:none", "-draw", f"@{draw}", "-strip", out], check=True
        )


flip_button("flip.png", False)
flip_button("flip_lit.png", True)
