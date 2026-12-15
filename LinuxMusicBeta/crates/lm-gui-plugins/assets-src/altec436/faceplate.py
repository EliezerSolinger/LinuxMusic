#!/usr/bin/env python3
"""The Altec Lansing 436C Compressor Amplifier's front, drawn in vector (ImageMagick's MVG) from measurements of the
maker's own pictures, rendered at twice their size and wrapped in an SVG file that GPUI draws at the screen's scale.

Sources (looked at and measured, nothing traced or embedded):
- the Altec Lansing 436C product sheet and operating instructions (cat. no. AL-1401-4, LITHO IN U.S.A. CP 1/66, the copy
  at barryrudolph.com/recall/manuals/altec_436c.pdf): "19 in long, 3 1/2 in high, 6 in deep" (a 2U rack unit), "Color:
  dark green", the front panel "contains all controls, fuse, and a meter which indicates db of compression", the
  controls (gain, threshold, release time, power switch), the shaft locks of the threshold and release time controls, the
  Altec 6049 meter, the schematic (P1A/B, the dual 50 k input gain control; the pilot lamp PL; the 1/2 A fuse F1);
- the two halftone photographs of the unit in that sheet (the layout along the panel: the VOLUME knob inside its ring of
  dots at about a quarter of the length, the ALTEC nameplate, the large "dB COMPRESSION" meter with its dark housing in
  the middle, RELEASE TIME and THRESHOLD screwdriver controls under it flanking "SHAFT LOCKS INSIDE", the 436C
  COMPRESSOR AMPLIFIER nameplate, the fuse holder and the pilot jewel along the top, POWER with its switch, the slotted
  screws). The photographs are of poor quality and the sheet is the maker's: they were used only to measure positions,
  sizes and legends. No Commons photograph of the 436C was found with a free licence. The maker's name is engraved text
  in a matching typeface, not the logo artwork.

The panel is a 2U rack unit (lm_gui_plugins::rack_size(2, Full)): 760 x 140 logical pixels. What moves (the VOLUME knob,
the screwdriver pots, the meter's needle) is drawn live by the panel (panels/altec436.rs, analogwidgets.rs) over these.

Run from this folder: python3 faceplate.py (writes ../../assets/altec436/front.svg).
"""

import base64
import math
import os
import subprocess
import tempfile

W, H, S = 760, 140, 2
FONTS = "/System/Library/Fonts/Supplemental/"
LETTERS = FONTS + "Futura.ttc"
BOLD = FONTS + "Arial Narrow Bold.ttf"
WHITE = "#e6e8dc"
INK = "#1d1d1f"

# Where things are (logical pixels): shared with panels/altec436.rs
VOLUME = (198.0, 76.0)
RELEASE = (334.0, 106.0)
THRESHOLD = (481.0, 106.0)
POWER_SWITCH = (618.0, 76.0)
FUSE = (575.0, 28.0)
PILOT = (668.0, 28.0)
# The meter: the face (left, top, right, bottom), the needle's pivot, the scale's radius
FACE = (343.0, 20.0, 463.0, 86.0)
PIVOT = (403.0, 84.0)
RADIUS = 50.0
# 0 dB at the right, 30 dB at the left: 0 at +46 degrees from upright, 30 at -50
A0, A30 = 46.0, -50.0


def s(v):
    return v * S


def text(x, y, t, size, font=LETTERS, fill=WHITE, anchor="middle", kerning=0.0):
    return (
        f"push graphic-context\nfont '{font}'\nfont-size {s(size)}\nfill '{fill}'\nstroke none\n"
        f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n"
    )


def screw(x, y, r=3.4, turn=0.4):
    out = f"fill '#8d908a'\nstroke '#2f322e'\nstroke-width {s(0.4)}\ncircle {s(x)},{s(y)} {s(x + r)},{s(y)}\n"
    out += f"fill '#c3c6bf'\nstroke none\ncircle {s(x - 0.6)},{s(y - 0.6)} {s(x - 0.6 + r * 0.62)},{s(y - 0.6)}\n"
    out += f"stroke '#3a3d38'\nstroke-width {s(0.8)}\n"
    d = r * 0.7
    a = turn
    out += f"line {s(x - d * math.cos(a))},{s(y - d * math.sin(a))} {s(x + d * math.cos(a))},{s(y + d * math.sin(a))}\n"
    return out


def ring_dots(c, radius, steps=11, numerals=True):
    """The dial round the VOLUME knob: a dot at each of 11 positions over the knob's 270 degrees, numerals at 0, 2.. 10"""
    out = ""
    for k in range(steps):
        a = math.radians(-135.0 + 270.0 * k / (steps - 1))
        x, y = c[0] + radius * math.sin(a), c[1] - radius * math.cos(a)
        big = k % 5 == 0
        out += f"fill '{WHITE}'\nstroke none\ncircle {s(x)},{s(y)} {s(x + (1.5 if big else 1.0))},{s(y)}\n"
        if numerals and k % 2 == 0:
            x2, y2 = c[0] + (radius + 6.0) * math.sin(a), c[1] - (radius + 6.0) * math.cos(a)
            out += text(x2, y2 + 1.6, str(k), 4.6)
    return out


def pot_scale(c, left, right, font_size=4.4):
    """A screwdriver control's range, its two ends marked above it"""
    out = text(c[0] - 12.0, c[1] - 12.5, left, font_size) + text(c[0] + 12.0, c[1] - 12.5, right, font_size)
    for a in (-135.0, 135.0):
        r = math.radians(a)
        out += f"stroke '{WHITE}'\nstroke-width {s(0.6)}\nline {s(c[0] + 10 * math.sin(r))},{s(c[1] - 10 * math.cos(r))} "
        out += f"{s(c[0] + 14 * math.sin(r))},{s(c[1] - 14 * math.cos(r))}\n"
    return out


def shaft_lock(x, y):
    """The slotted set screw of a control's shaft lock"""
    out = f"fill '#6d7069'\nstroke '#1b1d1a'\nstroke-width {s(0.4)}\ncircle {s(x)},{s(y)} {s(x + 3.0)},{s(y)}\n"
    out += f"fill '#a8aba4'\nstroke none\ncircle {s(x - 0.5)},{s(y - 0.5)} {s(x + 1.5)},{s(y - 0.5)}\n"
    out += f"stroke '#262824'\nstroke-width {s(0.7)}\nline {s(x - 2.0)},{s(y + 0.4)} {s(x + 2.0)},{s(y - 0.4)}\n"
    return out


def toggle_bezel(x, y):
    out = f"fill '#8f948f'\nstroke '#434743'\nstroke-width {s(0.5)}\ncircle {s(x)},{s(y)} {s(x + 8.0)},{s(y)}\n"
    out += f"fill '#c9cdc8'\nstroke none\ncircle {s(x - 0.4)},{s(y - 0.4)} {s(x + 5.4)},{s(y - 0.4)}\n"
    out += f"fill '#656a66'\ncircle {s(x)},{s(y)} {s(x + 3.0)},{s(y)}\n"
    return out


def toggle_lever_up(x, y):
    out = f"stroke '#00000040'\nstroke-width {s(3.4)}\nstroke-linecap round\nline {s(x + 1.2)},{s(y + 1.6)} {s(x + 1.4)},{s(y - 9.3)}\n"
    out += f"stroke '#b9bdbf'\nstroke-width {s(2.8)}\nline {s(x)},{s(y)} {s(x)},{s(y - 11.0)}\n"
    out += f"stroke '#e9ebec'\nstroke-width {s(0.9)}\nline {s(x - 0.6)},{s(y - 1)} {s(x - 0.6)},{s(y - 10.5)}\n"
    out += f"stroke none\nfill '#c4c8ca'\ncircle {s(x)},{s(y - 11.0)} {s(x + 2.4)},{s(y - 11.0)}\n"
    out += f"fill '#ffffffc8'\ncircle {s(x - 0.7)},{s(y - 11.8)} {s(x + 0.1)},{s(y - 11.8)}\n"
    return out


def fuse_holder(x, y):
    """The panel fuse holder: a nickel bushing and its knurled cap (the 1/2 A fuse F1 of the schematic)"""
    out = f"stroke '#3b3e3a'\nstroke-width {s(0.5)}\nfill '#8b8f8a'\ncircle {s(x)},{s(y)} {s(x + 15.5)},{s(y)}\n"
    out += f"fill '#b9bdb7'\ncircle {s(x - 0.5)},{s(y - 0.5)} {s(x + 13.0)},{s(y - 0.5)}\nstroke none\n"
    out += f"fill '#d9dcd6'\ncircle {s(x - 1.0)},{s(y - 1.5)} {s(x + 9.8)},{s(y - 1.5)}\n"
    for k in range(18):
        a = math.radians(20 * k)
        out += f"stroke '#9a9e98'\nstroke-width {s(0.5)}\nline {s(x + 9.8 * math.cos(a))},{s(y + 9.8 * math.sin(a))} "
        out += f"{s(x + 13.0 * math.cos(a))},{s(y + 13.0 * math.sin(a))}\n"
    out += f"stroke '#6e726d'\nstroke-width {s(0.6)}\nfill none\ncircle {s(x - 0.5)},{s(y - 0.5)} {s(x + 7.5)},{s(y - 0.5)}\n"
    out += f"stroke '#4a4d49'\nstroke-width {s(1.4)}\nline {s(x - 5.0)},{s(y + 0.5)} {s(x + 5.0)},{s(y - 0.5)}\n"
    return out


def pilot(x, y):
    """The pilot lamp's jewel (the schematic's PL, a 6.3 V lamp) in its nickel bezel, a lit red cut glass"""
    out = f"stroke '#3b3e3a'\nstroke-width {s(0.5)}\nfill '#a5a9a3'\ncircle {s(x)},{s(y)} {s(x + 14.0)},{s(y)}\n"
    out += f"fill '#5c605b'\ncircle {s(x)},{s(y)} {s(x + 11.0)},{s(y)}\nstroke none\n"
    out += f"fill '#7d1612'\ncircle {s(x)},{s(y)} {s(x + 9.6)},{s(y)}\n"
    for k in range(10):
        a = math.radians(18 + 36 * k)
        c = "#c4301f" if k % 2 == 0 else "#9c1d15"
        out += f"fill '{c}'\npolygon {s(x)},{s(y)} {s(x + 9.6 * math.cos(a))},{s(y + 9.6 * math.sin(a))} "
        out += f"{s(x + 9.6 * math.cos(a + math.pi / 5))},{s(y + 9.6 * math.sin(a + math.pi / 5))}\n"
    out += f"fill '#ff9078'\ncircle {s(x)},{s(y)} {s(x + 2.6)},{s(y)}\n"
    out += f"fill '#ffe0d6'\ncircle {s(x - 3.4)},{s(y - 3.6)} {s(x - 2.4)},{s(y - 3.6)}\n"
    return out


def at(angle, r):
    a = math.radians(angle)
    return PIVOT[0] + r * math.sin(a), PIVOT[1] - r * math.cos(a)


def scale_angle(db):
    return A0 + (A30 - A0) * db / 30.0


def meter():
    fx0, fy0, fx1, fy1 = FACE
    px, py = PIVOT
    out = "stroke none\n"
    # The housing: a dark shield bulging below the face, in its nickel rim
    out += f"fill '#9a9e98'\nstroke '#2f322e'\nstroke-width {s(0.6)}\nellipse {s(px)},{s(fy1 - 14)} {s(61)},{s(51)} 0,180\n"
    out += f"fill '#1a1c1b'\nstroke none\nellipse {s(px)},{s(fy1 - 14)} {s(58.5)},{s(48.5)} 0,180\n"
    out += f"fill '#272a28'\nellipse {s(px)},{s(fy1 - 16)} {s(50)},{s(38)} 0,180\n"
    # The face: white, a shield with its lower edge dipping to the movement
    x0, x1, y0 = fx0, fx1, fy0
    out += f"fill '#e9e8dd'\nstroke '#4b4d49'\nstroke-width {s(0.6)}\n"
    out += (
        f"path 'M {s(x0 + 12)},{s(y0)} L {s(x1 - 12)},{s(y0)} Q {s(x1)},{s(y0)} {s(x1)},{s(y0 + 12)} "
        f"L {s(x1)},{s(fy1 - 12)} Q {s(px + 30)},{s(fy1 - 6)} {s(px)},{s(fy1 + 3)} "
        f"Q {s(px - 30)},{s(fy1 - 6)} {s(x0)},{s(fy1 - 12)} L {s(x0)},{s(y0 + 12)} Q {s(x0)},{s(y0)} {s(x0 + 12)},{s(y0)} Z'\n"
    )
    out += "stroke none\n"
    # The scale: an arc with ticks every 1 dB, longer every 5, numbers 0 to 30 (0 at the right)
    lo, hi = A30 - 3.0, A0 + 3.0
    (xa, ya), (xb, yb) = at(lo, RADIUS), at(hi, RADIUS)
    out += f"fill none\nstroke '{INK}'\nstroke-width {s(0.7)}\npath 'M {s(xa)},{s(ya)} A {s(RADIUS)},{s(RADIUS)} 0 0,1 {s(xb)},{s(yb)}'\n"
    for db in range(0, 31):
        major = db % 5 == 0
        (xa, ya), (xb, yb) = at(scale_angle(db), RADIUS - (5.0 if major else 2.6)), at(scale_angle(db), RADIUS)
        out += f"stroke '{INK}'\nstroke-width {s(0.9 if major else 0.45)}\nline {s(xa)},{s(ya)} {s(xb)},{s(yb)}\n"
    out += "stroke none\n"
    for db in (0, 5, 10, 15, 20, 25, 30):
        lx, ly = at(scale_angle(db), RADIUS + 6.0)
        out += text(lx, ly + 1.8, str(db), 5.4, fill=INK)
    out += text(px, 54.0, "DB COMPRESSION", 4.6, fill=INK, kerning=0.4)
    out += text(px, 68.0, "ALTEC", 10.0, font=BOLD, fill=INK, kerning=0.6)
    out += f"stroke '{INK}'\nstroke-width {s(0.6)}\nline {s(px - 14)},{s(70.0)} {s(px + 14)},{s(70.0)}\n"
    # The movement's cover at the pivot
    out += f"fill '#1c1d1e'\nstroke none\nellipse {s(px)},{s(py + 2)} {s(8)},{s(7)} 180,360\n"
    out += f"fill '#5b5e5f'\nellipse {s(px)},{s(py + 1)} {s(5)},{s(3.5)} 180,360\n"
    return out


def front():
    out = ""
    # The hinged panel's edges: a lit top edge, a shaded bottom one
    out += f"stroke none\nfill '#5e7a68'\nrectangle 0,0 {s(W)},{s(1)}\n"
    out += f"fill '#101a14'\nrectangle 0,{s(H - 1.2)} {s(W)},{s(H)}\n"
    out += f"fill '#1b2b21'\nrectangle 0,0 {s(1.2)},{s(H)}\nrectangle {s(W - 1.2)},0 {s(W)},{s(H)}\n"
    # VOLUME
    vx, vy = VOLUME
    out += ring_dots(VOLUME, 27.0) + text(vx, vy - 40.0, "VOLUME", 6.0, kerning=0.6)
    # The nameplate
    out += text(296, 63, "ALTEC", 17.0, font=BOLD, kerning=0.8) + text(296, 72, "MADE IN U.S.A.", 3.6, kerning=0.3)
    # The meter
    out += meter()
    # RELEASE TIME and THRESHOLD, the screwdriver controls with their shaft locks
    rx, ry = RELEASE
    out += pot_scale(RELEASE, ".3", "1.3") + text(rx, ry + 17.5, "RELEASE TIME", 4.6, font=BOLD, kerning=0.3)
    out += text(rx, ry + 23.0, "SECONDS", 3.4, kerning=0.2)
    out += shaft_lock(rx + 22.0, ry + 2.0)
    tx, ty = THRESHOLD
    out += pot_scale(THRESHOLD, "0", "+16") + text(tx, ty + 17.5, "THRESHOLD", 4.6, font=BOLD, kerning=0.3)
    out += text(tx, ty + 23.0, "DBM", 3.4, kerning=0.2)
    out += shaft_lock(tx - 22.0, ty + 2.0)
    out += text(PIVOT[0], 127.0, "SHAFT LOCKS INSIDE", 4.2, font=BOLD, kerning=0.3)
    # 436C COMPRESSOR AMPLIFIER
    out += text(500, 47, "436C", 12.0, font=BOLD, anchor="start", kerning=0.6)
    out += text(500, 56, "COMPRESSOR AMPLIFIER", 3.8, anchor="start", kerning=0.3)
    # The fuse holder and the pilot jewel
    out += fuse_holder(*FUSE) + pilot(*PILOT)
    # POWER
    px, py = POWER_SWITCH
    out += text(px, py - 22.0, "POWER", 6.0, kerning=0.6)
    out += toggle_bezel(px, py) + toggle_lever_up(px, py)
    # The hardware the photographs show: a pair of screws at the right, a pair at the lower left, the end screws
    for x, y in [(698, 78), (709, 78), (86, 124), (97, 124)]:
        out += screw(x, y, 3.0, 0.7)
    for x, y in [(12, 34), (748, 34)]:
        out += screw(x, y, 4.2, 0.5)
    return out


def render(name, mvg, top, bottom, noise):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "altec436")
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


render("front.svg", front(), "#314a3a", "#26392d", 0.0)
