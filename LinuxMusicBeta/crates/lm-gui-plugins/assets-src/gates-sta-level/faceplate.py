#!/usr/bin/env python3
"""The Gates Radio Co. M5167 Sta-Level's front and inside (hinged panel down) views, drawn in vector (ImageMagick's
MVG) from measurements of photographs of the unit, rendered at twice their size and wrapped in SVG files that GPUI
draws at the screen's scale.

Sources (looked at and measured, nothing traced or embedded):
- the Gates Radio Company instruction book IB-727, "M5167 Sta-Level Amplifier" (30 April 1956, worldradiohistory.com):
  5 1/4 in high, 19 in wide (a 3U rack unit), finish "medium gloss gray with white lettering", the front panel that drops
  down for the components and the meter's zero set, the front panel's RECOVERY TIME switch ("Double" and "Single"), the
  compression meter reading 0 to 40 dB with its heavy double-weight line at 15 dB;
- two photographs of a unit of the Harris-Intertype period (the Telos Alliance blog "The Sta-Level turns 60", and
  historyofrecording.com, "Gates Sta-Level"): the INPUT and OUTPUT knobs (black skirt, aluminium cap, a white line on
  the skirt, each over a 0 to 20 dial of numbers every 4 and dots between), RECOVERY TIME (SINGLE above, DOUBLE below)
  and its toggle, the DB COMPRESSION meter (white face, 0 at the right, 40 at the left, a black lower bezel under a
  clear case), the red POWER pilot and its ON/OFF toggle, STA-LEVEL under the switch, the nameplate under the meter.
  The photographs' licences are not free (blog and collector's page): they were used only to measure positions, sizes
  and the legends, and no part of them is in the artwork. The maker's name is engraved text, not the logo artwork.

The panel is a 3U rack unit (lm_gui_plugins::rack_size(3, Full)): 760 x 210 logical pixels. What moves (the knobs,
the meter's needle, the RECOVERY TIME lever, the trimmers) is drawn live by the panel (panels/gates_sta_level.rs,
analogwidgets.rs) over these: the dials here follow the knobs' travel, 270 degrees.

Run from this folder: python3 faceplate.py (writes ../../assets/gates-sta-level/front.svg, back.svg and the flip buttons).
"""

import base64
import math
import os
import subprocess
import tempfile

W, H, S = 760, 210, 2
FONTS = "/System/Library/Fonts/Supplemental/"
LETTERS = FONTS + "Futura.ttc"
BOLD = FONTS + "Arial Narrow Bold.ttf"
WHITE = "#efede3"
INK = "#1d1d1f"

# Where things are (logical pixels): shared with panels/gates_sta_level.rs
INPUT = (174.0, 109.0)
OUTPUT = (650.0, 96.0)
INPUT_SKIRT = 44.0
OUTPUT_SKIRT = 40.0
RECOVERY_SWITCH = (288.0, 107.0)
POWER_SWITCH = (549.0, 124.0)
PILOT = (549.0, 72.0)
CASE = (338.0, 28.0, 506.0, 156.0)
FACE = (345.0, 35.0, 499.0, 124.0)
PIVOT = (422.0, 119.0)
RADIUS = 72.0
# The meter's scale: 0 dB at +41 degrees, 40 dB at -42 degrees, the arc going 14 degrees past each end
A0, A40 = 41.0, -42.0
# the inside view
R29 = (190.0, 112.0)
R24 = (370.0, 112.0)
SOCKET = (560.0, 100.0)
LEVELING = (560.0, 150.0)


def s(v):
    return v * S


def text(x, y, t, size, font=LETTERS, fill=WHITE, anchor="middle", kerning=0.0):
    return (
        f"push graphic-context\nfont '{font}'\nfont-size {s(size)}\nfill '{fill}'\nstroke none\n"
        f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n"
    )


def screw(x, y, r=3.8):
    out = f"fill '#6d716e'\nstroke '#3d403e'\nstroke-width {s(0.4)}\ncircle {s(x)},{s(y)} {s(x + r)},{s(y)}\n"
    out += f"fill '#b9bdba'\nstroke none\ncircle {s(x - 0.7)},{s(y - 0.7)} {s(x - 0.7 + r * 0.62)},{s(y - 0.7)}\n"
    out += f"stroke '#3a3d3b'\nstroke-width {s(0.7)}\n"
    d = r * 0.6
    out += f"line {s(x - d)},{s(y)} {s(x + d)},{s(y)}\nline {s(x)},{s(y - d)} {s(x)},{s(y + d)}\n"
    return out


def dial(center, radius):
    """A knob's dial: numbers 0 to 20 every 4, dots every 4 between (the photographs' INPUT and OUTPUT)"""
    out = ""
    for k in range(6):
        a = math.radians(-135.0 + 54.0 * k)
        x, y = center[0] + radius * math.sin(a), center[1] - radius * math.cos(a)
        out += text(x, y + 2.3, str(4 * k), 6.4)
    for k in range(5):
        a = math.radians(-135.0 + 27.0 + 54.0 * k)
        x, y = center[0] + (radius - 1.0) * math.sin(a), center[1] - (radius - 1.0) * math.cos(a)
        out += f"fill '{WHITE}'\nstroke none\ncircle {s(x)},{s(y)} {s(x + 0.9)},{s(y)}\n"
    return out


def toggle_bezel(x, y):
    out = f"fill '#9ea3a5'\nstroke '#55595b'\nstroke-width {s(0.5)}\n"
    pts = " ".join(
        f"{s(x + 7.0 * math.cos(math.radians(30 + 60 * k)))},{s(y + 7.0 * math.sin(math.radians(30 + 60 * k)))}"
        for k in range(6)
    )
    out += f"polygon {pts}\n"
    out += f"fill '#d6dadb'\nstroke none\ncircle {s(x)},{s(y)} {s(x + 4.8)},{s(y)}\n"
    out += f"fill '#707577'\ncircle {s(x)},{s(y)} {s(x + 2.8)},{s(y)}\n"
    return out


def meter_angle(db):
    return A0 + (A40 - A0) * db / 40.0


def meter():
    x0, y0, x1, y1 = CASE
    fx0, fy0, fx1, fy1 = FACE
    px, py = PIVOT
    out = "stroke none\n"
    # The black lower bezel and the plate with the zero adjustment's cover screw
    out += f"fill '#161718'\nroundrectangle {s(x0)},{s(fy1 - 2)} {s(x1)},{s(y1)} {s(2)},{s(2)}\n"
    out += f"fill '#232527'\nstroke '#0b0b0c'\nstroke-width {s(0.5)}\nroundrectangle {s(px - 24)},{s(fy1 + 2)} {s(px + 24)},{s(y1 - 3)} {s(2)},{s(2)}\n"
    out += "stroke none\n" + screw(px, (fy1 + y1) / 2 - 0.5, 3.0)
    # The face, white, the movement's dark housing rising at the bottom
    out += f"fill '#f1f1ec'\nrectangle {s(fx0)},{s(fy0)} {s(fx1)},{s(fy1)}\n"
    out += f"fill '#2b2c2d'\nellipse {s(px)},{s(fy1)} {s(26)},{s(11)} 180,360\n"
    out += f"fill '#3f4143'\nellipse {s(px)},{s(fy1 - 1)} {s(21)},{s(7)} 180,360\n"
    out += f"fill '#5a3a22'\nrectangle {s(px - 5)},{s(fy1 - 6)} {s(px + 5)},{s(fy1 - 3)}\n"
    # The clear case: a lighter rim and its lit corner
    out += f"fill none\nstroke '#cdd1d0'\nstroke-width {s(2.2)}\nroundrectangle {s(x0 + 1)},{s(y0 + 1)} {s(x1 - 1)},{s(y1 - 1)} {s(4)},{s(4)}\n"
    out += f"stroke '#ffffff90'\nstroke-width {s(0.8)}\nline {s(x0 + 4)},{s(y0 + 3)} {s(x1 - 6)},{s(y0 + 3)}\n"

    def at(angle, r):
        a = math.radians(angle)
        return px + r * math.sin(a), py - r * math.cos(a)

    def arc(a0, a1, r, color, width):
        (xa, ya), (xb, yb) = at(a0, r), at(a1, r)
        return (
            f"fill none\nstroke '{color}'\nstroke-width {s(width)}\n"
            f"path 'M {s(xa)},{s(ya)} A {s(r)},{s(r)} 0 0,1 {s(xb)},{s(yb)}'\n"
        )

    lo, hi = A40 - 13.0, A0 + 14.0
    out += arc(lo, hi, RADIUS, INK, 0.7)
    for a in (lo, hi):
        (xa, ya), (xb, yb) = at(a, RADIUS - 3.5), at(a, RADIUS + 3.5)
        out += f"stroke '{INK}'\nstroke-width {s(0.7)}\nline {s(xa)},{s(ya)} {s(xb)},{s(yb)}\n"
    for db in range(0, 45, 5):
        a = meter_angle(db)
        heavy = db == 15
        (xa, ya), (xb, yb) = at(a, RADIUS - 3.5), at(a, RADIUS + 3.5)
        out += f"stroke '{INK}'\nstroke-width {s(1.7 if heavy else 0.8)}\nline {s(xa)},{s(ya)} {s(xb)},{s(yb)}\n"
    for db in range(0, 50, 10):
        lx, ly = at(meter_angle(db), RADIUS - 9.5)
        out += text(lx, ly + 2.0, str(db), 5.8, fill=INK)
    out += text(px, 71.0, "STA-LEVEL", 6.2, fill=INK, kerning=0.5)
    out += text(px, 80.0, "DB COMPRESSION", 5.6, fill=INK, kerning=0.3)
    out += text(fx1 - 3, fy1 - 2.5, "GATES RADIO CO.", 2.7, fill=INK, anchor="end")
    # The face's screws that hold the movement
    for x in (px - 36, px + 36):
        out += f"fill '#7b7e7c'\nstroke none\ncircle {s(x)},{s(fy1 - 4)} {s(x + 1.6)},{s(fy1 - 4)}\n"
    return out


def toggle_lever_up(x, y):
    out = f"stroke '#00000040'\nstroke-width {s(3.6)}\nstroke-linecap round\nline {s(x + 1.4)},{s(y + 1.8)} {s(x + 1.6)},{s(y - 10.3)}\n"
    out += f"stroke '#b9bdbf'\nstroke-width {s(3.0)}\nline {s(x)},{s(y)} {s(x)},{s(y - 12.5)}\n"
    out += f"stroke '#e9ebec'\nstroke-width {s(1.0)}\nline {s(x - 0.6)},{s(y - 1)} {s(x - 0.6)},{s(y - 12)}\n"
    out += f"stroke none\nfill '#c4c8ca'\ncircle {s(x)},{s(y - 12.5)} {s(x + 2.6)},{s(y - 12.5)}\n"
    out += f"fill '#ffffffc8'\ncircle {s(x - 0.8)},{s(y - 13.3)} {s(x + 0.1)},{s(y - 13.3)}\n"
    return out


def pilot(x, y):
    """The red jewel pilot in its nickel bezel, lit"""
    out = f"stroke '#4d514f'\nstroke-width {s(0.5)}\nfill '#b4b8b6'\ncircle {s(x)},{s(y)} {s(x + 12.5)},{s(y)}\n"
    out += f"fill '#686c6a'\ncircle {s(x)},{s(y)} {s(x + 10)},{s(y)}\nstroke none\n"
    out += f"fill '#8d1410'\ncircle {s(x)},{s(y)} {s(x + 8.6)},{s(y)}\n"
    for k in range(8):
        a = math.radians(22.5 + 45 * k)
        c = "#c8281f" if k % 2 == 0 else "#a51a14"
        out += f"fill '{c}'\npolygon {s(x)},{s(y)} {s(x + 8.6 * math.cos(a))},{s(y + 8.6 * math.sin(a))} {s(x + 8.6 * math.cos(a + math.pi / 4))},{s(y + 8.6 * math.sin(a + math.pi / 4))}\n"
    out += f"fill '#ff8a70'\ncircle {s(x)},{s(y)} {s(x + 2.4)},{s(y)}\n"
    out += f"fill '#ffd8cc'\ncircle {s(x - 3.2)},{s(y - 3.4)} {s(x - 2.2)},{s(y - 3.4)}\n"
    return out


def front():
    out = ""
    out += f"stroke none\nfill '#b3b7b0'\nrectangle 0,0 {s(W)},{s(1)}\n"
    out += f"fill '#5d615b'\nrectangle 0,{s(H - 1.2)} {s(W)},{s(H)}\n"
    # The hinge along the lower edge (the panel drops down on it): a strip with its knuckles
    out += f"fill '#74786f'\nrectangle 0,{s(H - 7)} {s(W)},{s(H - 1.2)}\nfill '#6a6e66'\n"
    for k in range(0, W, 24):
        out += f"stroke '#4f524c'\nstroke-width {s(0.5)}\nline {s(k)},{s(H - 7)} {s(k)},{s(H - 1.2)}\n"
    out += f"stroke '#9ea39a'\nstroke-width {s(0.5)}\nline 0,{s(H - 7)} {s(W)},{s(H - 7)}\n"
    out += "stroke none\n"
    # INPUT and OUTPUT
    out += dial(INPUT, INPUT_SKIRT + 12.5) + text(INPUT[0], 170, "INPUT", 7.2, font=BOLD, kerning=0.5)
    out += dial(OUTPUT, OUTPUT_SKIRT + 12.5) + text(OUTPUT[0], 152, "OUTPUT", 7.2, font=BOLD, kerning=0.5)
    # RECOVERY TIME
    rx, ry = RECOVERY_SWITCH
    out += text(rx, 56, "RECOVERY", 7.6, font=BOLD, kerning=0.4) + text(rx, 69, "TIME", 7.6, font=BOLD, kerning=0.4)
    out += text(rx, 83, "SINGLE", 5.2, kerning=0.2) + text(rx, 135, "DOUBLE", 5.2, kerning=0.2)
    out += toggle_bezel(rx, ry)
    out += text(rx + 14, 165, "STA-LEVEL", 11.0, font=BOLD, kerning=1.2)
    # POWER
    px, py = POWER_SWITCH
    out += text(px, 40, "POWER", 7.6, font=BOLD, kerning=0.5) + pilot(*PILOT)
    out += text(px + 1, py - 21, "ON", 4.8, kerning=0.2) + text(px + 1, py + 22, "OFF", 4.8, kerning=0.2)
    out += toggle_bezel(px, py) + toggle_lever_up(px, py)
    out += meter()
    # The nameplate: a brushed plate, the maker's name engraved
    out += f"fill '#c4c7c2'\nstroke '#3f423e'\nstroke-width {s(0.6)}\nrectangle {s(366)},{s(178)} {s(478)},{s(198)}\n"
    out += f"fill none\nstroke '#6e716c'\nstroke-width {s(0.4)}\nrectangle {s(368)},{s(180)} {s(476)},{s(196)}\n"
    out += text(422, 192.5, "GATES", 12.5, font=BOLD, fill="#17181a", kerning=1.4)
    # Hardware the photographs show: a pushbutton at the upper left, a nut at the upper right, screws
    out += f"fill '#8d918f'\nstroke '#4a4d4b'\nstroke-width {s(0.5)}\ncircle {s(52)},{s(71)} {s(52 + 7)},{s(71)}\n"
    out += f"fill '#c8cccb'\nstroke none\ncircle {s(51.3)},{s(70.3)} {s(51.3 + 4.3)},{s(70.3)}\n"
    out += f"fill '#8d918f'\nstroke '#4a4d4b'\nstroke-width {s(0.5)}\nrectangle {s(723)},{s(52)} {s(735)},{s(62)}\n"
    for x, y in [(55, 90), (60, 170), (729, 74), (729, 110), (14, 14), (746, 14)]:
        out += screw(x, y)
    return out


def trimmer(c, label, lo, hi):
    x, y = c
    o = text(x, y - 40, label, 6.4, fill="#d9dcdd", kerning=0.5)
    o += text(x - 26, y + 30, lo, 4.6, fill="#c8ccce") + text(x + 26, y + 30, hi, 4.6, fill="#c8ccce")
    o += f"fill '#8a8e90'\nstroke '#4a4d4f'\nstroke-width {s(0.6)}\ncircle {s(x)},{s(y)} {s(x + 12)},{s(y)}\n"
    return o


def back():
    out = f"stroke none\nfill '#2a2c2e'\nrectangle 0,{s(H - 1.2)} {s(W)},{s(H)}\n"
    out += text(W / 2, 22, "STA-LEVEL  INSIDE  (HINGED PANEL DOWN)", 6.4, fill="#c8ccce", kerning=1.0)
    out += trimmer(R29, "R29  RATIO (DELAY)", "12 K  2:1", "47 K  7:1")
    out += trimmer(R24, "R24  RECOVERY", "1.1 M", "5.3 M")
    # The 6AL5's socket: a black octal-less seven pin base, its tube in or pulled
    x, y = SOCKET
    out += text(x, y - 40, "V4  6AL5  LEVELING", 6.4, fill="#d9dcdd", kerning=0.5)
    out += f"fill '#111214'\nstroke '#808385'\nstroke-width {s(0.6)}\ncircle {s(x)},{s(y)} {s(x + 22)},{s(y)}\n"
    for k in range(7):
        a = math.radians(-90 + 360.0 / 8 * (k if k < 4 else k + 1))
        out += f"fill '#c9cdce'\nstroke none\ncircle {s(x + 14 * math.cos(a))},{s(y + 14 * math.sin(a))} {s(x + 14 * math.cos(a) + 1.6)},{s(y + 14 * math.sin(a))}\n"
    for x, y in [(30, 18), (730, 18), (30, 192), (730, 192)]:
        out += screw(x, y)
    return out


def render(name, mvg, top, bottom, noise):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "gates-sta-level")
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


render("front.svg", front(), "#8f948b", "#80857d", 0.0)
render("back.svg", back(), "#3d4043", "#2b2d30", 0.0)


def flip_button(name, lit):
    here = os.path.dirname(os.path.abspath(__file__))
    out = os.path.join(here, "..", "..", "assets", "gates-sta-level", name)
    plate, ink = ("#e7c46a", "#2a2418") if lit else ("#5d615b", "#e6e4da")
    mvg = (
        f"fill '{plate}'\nstroke '#111214'\nstroke-width 1\nroundrectangle 0.5,0.5 21.5,13.5 3,3\n"
        f"fill none\nstroke '{ink}'\nstroke-width 1.4\npath 'M 6,9.5 A 5,4 0 1,1 15,9.5'\n"
        f"fill '{ink}'\nstroke none\npolygon 13,7.5 17.5,9 14.5,12.2\n"
    )
    with tempfile.TemporaryDirectory() as tmp:
        draw = os.path.join(tmp, "b.mvg")
        with open(draw, "w") as f:
            f.write(mvg)
        subprocess.run(["magick", "-size", "22x14", "xc:none", "-draw", f"@{draw}", "-strip", out], check=True)


flip_button("flip.png", False)
flip_button("flip_lit.png", True)
