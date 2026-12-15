#!/usr/bin/env python3
"""The RCA BA-6A limiting amplifier's front, drawn in vector (ImageMagick's MVG) from measurements of pictures of the
unit, rendered at twice their size and wrapped in an SVG file that GPUI draws at the screen's scale.

Sources (looked at and measured, nothing traced or embedded):
- the photograph of two BA-6A units stacked in a rack on historyofrecording.com/RCA_BA-6A_Limiting_Amplifier.html
  (credited there to Larry DeVivo; no free licence is stated, so it was used only to measure): the front is TWO panel
  steps, an upper panel in olive grey with the meter in a rounded window at the middle and two red jewel pilot lamps at
  the top corners, and the lower hinged panel with FOUR black bakelite knobs, each on a cream skirt ring, two on each
  side of the middle; ears with their screws; the proportions (the 19 inch panel about 2.1 times wider than high:
  5U of rack space, 8 3/4 inch);
- a retailer's photograph of a unit with its panel removed (vintageking.com, item M3406; measure only): the legends of the
  lower panel, left to right INPUT, METER, BAL LIMIT, OUTPUT (the meter selector's legends round it, the BAL LIMIT
  switch's OFF, SINGLE, DUAL), and the meter face: "DB GAIN REDUCTION", a scale 20, 15, 10 ... 6, 4, 2, 0 that is
  crowded at the left and wider at the right, the needle at rest at the left, a red CHECK band at the top and the
  HEATER mark at the right end;
- the schematic, Fig. 1 of the RCA article (INPUT ATTEN, OUTPUT ATTENUATOR, BALANCE-LIMIT SW with OFF, SINGLE, DUAL,
  BALANCE).
No Commons photograph was found (the search returned none) and the RCA brochure would not download. The legends of
the meter selector are too small in the pictures to be read: GR, V1, V2, BAL, FIL are the program's, in the order of the
plugin's `meter` parameter (a guess for the unit's own). The OFF of the real switch is not a position of the plugin
and is not drawn; the plugin's three are BAL(ANCE), SINGLE, DUAL. The dial skirts carry a 0 to 10 scale (the unit's own
attenuator scales are not legible). RCA is engraved text, never the logo; the lamps are plain red jewels.

The panel is a 5U rack unit (lm_gui_plugins::rack_size(5, Full)): 760 x 350 logical pixels. What moves (the four knobs,
the meter's needle) is drawn live by the panel (panels/rca_ba6a.rs, analogwidgets.rs) over these.

Run from this folder: python3 faceplate.py (writes ../../assets/rca-ba6a/front.svg).
"""

import base64
import math
import os
import subprocess
import tempfile

W, H, S = 760, 350, 2
FONTS = "/System/Library/Fonts/Supplemental/"
LETTERS = FONTS + "Futura.ttc"
BOLD = FONTS + "Arial Narrow Bold.ttf"
INK = "#1d1d1b"
WHITE = "#e8e6d6"
CREAM = "#d9d5bf"

# Where things are (logical pixels): shared with panels/rca_ba6a.rs
SEAM = 175.0
KNOB_Y = 268.0
INPUT = (150.0, KNOB_Y)
METER = (266.0, KNOB_Y)
LIMIT = (494.0, KNOB_Y)
OUTPUT = (610.0, KNOB_Y)
SKIRT = 46.0
BIAS = (380.0, 322.0)
# The meter: the window's face (left, top, right, bottom), the needle's pivot, the scale's radius
FACE = (307.0, 50.0, 453.0, 134.0)
PIVOT = (380.0, 142.0)
RADIUS = 72.0
# The scale: its ends at this angle (degrees from upright) on each side, the needle's rest beyond the 20
SPAN = 56.0
# (dB, fraction along the scale from the left end), measured from the photograph: crowded at the left
MARKS = [(0, 1.0), (2, 0.92), (4, 0.75), (6, 0.59), (8, 0.47), (10, 0.34), (15, 0.16), (20, 0.08)]
CHECK = (0.40, 0.60)
HEATER = 0.80


def s(v):
    return v * S


def text(x, y, t, size, font=LETTERS, fill=WHITE, anchor="middle", kerning=0.0):
    return (
        f"push graphic-context\nfont '{font}'\nfont-size {s(size)}\nfill '{fill}'\nstroke none\n"
        f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n"
    )


def screw(x, y, r=4.0, turn=0.4):
    out = f"fill '#6d6c5e'\nstroke '#26261f'\nstroke-width {s(0.4)}\ncircle {s(x)},{s(y)} {s(x + r)},{s(y)}\n"
    out += f"fill '#a9a893'\nstroke none\ncircle {s(x - 0.6)},{s(y - 0.6)} {s(x - 0.6 + r * 0.62)},{s(y - 0.6)}\n"
    out += f"stroke '#33332b'\nstroke-width {s(0.9)}\n"
    d = r * 0.7
    out += f"line {s(x - d * math.cos(turn))},{s(y - d * math.sin(turn))} {s(x + d * math.cos(turn))},{s(y + d * math.sin(turn))}\n"
    return out


def lamp(x, y):
    """A red jewel pilot lamp in its bezel (plain: the RCA logo of the real jewel is not drawn)"""
    out = f"stroke '#262620'\nstroke-width {s(0.5)}\nfill '#8e8d7b'\ncircle {s(x)},{s(y)} {s(x + 11.0)},{s(y)}\n"
    out += f"fill '#4a4a3e'\ncircle {s(x)},{s(y)} {s(x + 9.0)},{s(y)}\nstroke none\n"
    out += f"fill '#6e100d'\ncircle {s(x)},{s(y)} {s(x + 8.0)},{s(y)}\n"
    out += f"fill '#b3241a'\ncircle {s(x - 0.8)},{s(y - 0.8)} {s(x + 5.6)},{s(y - 0.8)}\n"
    out += f"fill '#e8664f'\ncircle {s(x - 1.8)},{s(y - 2.0)} {s(x + 0.6)},{s(y - 2.0)}\n"
    out += f"fill '#ffd6cc'\ncircle {s(x - 2.6)},{s(y - 3.0)} {s(x - 1.6)},{s(y - 3.0)}\n"
    return out


def skirt(c, steps, legends, kind):
    """A cream skirt ring under a knob, with ticks over the knob's travel and `legends` (angle, text) round it"""
    x, y = c
    out = f"stroke '#2c2b22'\nstroke-width {s(0.6)}\nfill '#00000030'\ncircle {s(x + 1.5)},{s(y + 2.0)} {s(x + 1.5 + SKIRT + 1)},{s(y + 2.0)}\n"
    out += f"fill '#bdb9a2'\ncircle {s(x)},{s(y)} {s(x + SKIRT)},{s(y)}\n"
    out += f"fill '{CREAM}'\nstroke none\ncircle {s(x)},{s(y)} {s(x + SKIRT - 1.8)},{s(y)}\n"
    out += f"fill 'none'\nstroke '#f1eedc'\nstroke-width {s(0.7)}\ncircle {s(x - 0.5)},{s(y - 0.5)} {s(x + SKIRT - 3.0)},{s(y - 0.5)}\n"
    for a in steps:
        r = math.radians(a)
        major = True
        out += f"stroke '{INK}'\nstroke-width {s(0.8)}\nline {s(x + 30 * math.sin(r))},{s(y - 30 * math.cos(r))} "
        out += f"{s(x + 34.5 * math.sin(r))},{s(y - 34.5 * math.cos(r))}\n"
    for a, t in legends:
        r = math.radians(a)
        out += text(x + 39.5 * math.sin(r), y - 39.5 * math.cos(r) + 2.0, t, kind, font=BOLD, fill=INK)
    return out


def dial(c, name):
    x, y = c
    # 11 ticks over the 270 degrees, numerals at 0, 5, 10 (the clockwise end is less loss)
    angles = [-135.0 + 27.0 * k for k in range(11)]
    legends = [(angles[k], str(k)) for k in (0, 2, 4, 6, 8, 10)]
    return skirt(c, angles, legends, 5.6) + text(x, y + SKIRT + 11.0, name, 7.0, font=BOLD, kerning=0.8)


def selector(c, name, positions, size):
    x, y = c
    return skirt(c, [a for a, _ in positions], positions, size) + text(x, y + SKIRT + 11.0, name, 7.0, font=BOLD, kerning=0.8)


def at(angle, r):
    a = math.radians(angle)
    return PIVOT[0] + r * math.sin(a), PIVOT[1] - r * math.cos(a)


def scale_angle(f):
    """Fraction along the scale (0 at the left) as an angle from upright"""
    return -SPAN + 2.0 * SPAN * f


def meter():
    fx0, fy0, fx1, fy1 = FACE
    px, py = PIVOT
    cx = (fx0 + fx1) / 2.0
    out = "stroke none\n"
    # The window cut in the panel, its bevel
    out += f"fill '#1b1b16'\nstroke none\nroundrectangle {s(fx0 - 5)},{s(fy0 - 5)} {s(fx1 + 5)},{s(fy1 + 5)} {s(16)},{s(16)}\n"
    out += f"fill '#8c8b78'\nroundrectangle {s(fx0 - 3.2)},{s(fy0 - 3.2)} {s(fx1 + 3.2)},{s(fy1 + 3.2)} {s(14)},{s(14)}\n"
    # The face: a warm cream, aged
    out += f"fill '#d6cfae'\nstroke '#4b4a3e'\nstroke-width {s(0.6)}\nroundrectangle {s(fx0)},{s(fy0)} {s(fx1)},{s(fy1)} {s(12)},{s(12)}\n"
    out += "stroke none\n"
    # The CHECK band (red, at the top of the arc) and its label
    a0, a1 = scale_angle(CHECK[0]), scale_angle(CHECK[1])
    (xa, ya), (xb, yb) = at(a0, RADIUS - 2.0), at(a1, RADIUS - 2.0)
    out += f"fill none\nstroke '#c0412a'\nstroke-width {s(3.4)}\npath 'M {s(xa)},{s(ya)} A {s(RADIUS - 2.0)},{s(RADIUS - 2.0)} 0 0,1 {s(xb)},{s(yb)}'\n"
    out += "stroke none\n"
    xl, yl = at((a0 + a1) / 2.0, RADIUS - 10.0)
    out += text(xl, yl + 1.6, "CHECK", 4.4, font=BOLD, fill=INK, kerning=0.3)
    xh, yh = at(scale_angle(HEATER), RADIUS - 11.0)
    out += text(xh, yh + 1.6, "HEATER", 4.4, font=BOLD, fill=INK, kerning=0.3)
    # The arc, ticks (a finer one each dB) and the numbers
    (xa, ya), (xb, yb) = at(scale_angle(0.0) - 0.0, RADIUS), at(scale_angle(1.0), RADIUS)
    out += f"fill none\nstroke '{INK}'\nstroke-width {s(0.8)}\npath 'M {s(xa)},{s(ya)} A {s(RADIUS)},{s(RADIUS)} 0 0,1 {s(xb)},{s(yb)}'\n"
    pts = sorted([(f, db) for db, f in MARKS])
    # a tick for each dB between the marks, interpolated along the measured positions
    for db in range(0, 21):
        f = None
        marks = sorted(MARKS)
        for (d0, f0), (d1, f1) in zip(marks, marks[1:]):
            if d0 <= db <= d1:
                f = f0 + (f1 - f0) * (db - d0) / (d1 - d0)
        if f is None:
            continue
        named = db in dict(MARKS)
        (xa, ya), (xb, yb) = at(scale_angle(f), RADIUS - (5.0 if named else 2.6)), at(scale_angle(f), RADIUS)
        out += f"stroke '{INK}'\nstroke-width {s(0.9 if named else 0.4)}\nline {s(xa)},{s(ya)} {s(xb)},{s(yb)}\n"
    out += "stroke none\n"
    for db, f in MARKS:
        lx, ly = at(scale_angle(f), RADIUS + 6.0)
        out += text(lx, ly + 1.6, str(db), 5.2, font=BOLD, fill=INK)
    out += text(cx, fy0 + 11.0, "DB GAIN REDUCTION", 4.6, fill=INK, kerning=0.5)
    # The movement's cover is below the window: the window ends at the face's lower edge
    return out


def front():
    out = ""
    # The seam: the upper panel overlaps the lower, a lit edge and its shadow; the hinge lugs
    out += f"stroke none\nfill '#00000040'\nrectangle 0,{s(SEAM)} {s(W)},{s(SEAM + 3.0)}\n"
    out += f"fill '#8d8c78'\nrectangle 0,{s(SEAM - 1.0)} {s(W)},{s(SEAM)}\n"
    out += f"fill '#45453a'\nrectangle {s(190)},{s(SEAM + 3.0)} {s(360)},{s(SEAM + 5.0)}\nrectangle {s(430)},{s(SEAM + 4.0)} {s(570)},{s(SEAM + 6.0)}\n"
    # The ears: a darker strip each side with the mounting holes
    out += f"fill '#3f3f35'\nrectangle 0,0 {s(30)},{s(H)}\nrectangle {s(W - 30)},0 {s(W)},{s(H)}\n"
    out += f"fill '#8d8c78'\nrectangle {s(30)},0 {s(31)},{s(H)}\nrectangle {s(W - 31)},0 {s(W - 30)},{s(H)}\n"
    # The edges of the whole front
    out += f"fill '#9a998a'\nrectangle 0,0 {s(W)},{s(1)}\n"
    out += f"fill '#15150f'\nrectangle 0,{s(H - 1.2)} {s(W)},{s(H)}\n"
    # Upper panel: the meter and the two lamps
    out += meter()
    out += lamp(160.0, 48.0) + lamp(600.0, 48.0)
    # Lower panel: the four knobs on their skirt rings
    out += dial(INPUT, "INPUT")
    out += selector(METER, "METER", [(-120.0, "GR"), (-60.0, "V1"), (0.0, "V2"), (60.0, "BAL"), (120.0, "FIL")], 5.4)
    out += selector(LIMIT, "BAL LIMIT", [(-50.0, "BAL"), (0.0, "SINGLE"), (50.0, "DUAL")], 5.2)
    out += dial(OUTPUT, "OUTPUT")
    # The maker's name and the model, engraved between the two pairs
    out += text(380, 232, "RCA", 22.0, font=BOLD, kerning=2.0)
    out += text(380, 252, "BA-6A", 14.0, font=BOLD, kerning=1.0)
    out += text(380, 268, "LIMITING AMPLIFIER", 5.4, kerning=0.8)
    # The inside DIODE BIAS, a small trim (the real unit has it behind the panel)
    out += text(BIAS[0], BIAS[1] - 18.0, "DIODE BIAS (INSIDE)", 4.6, font=BOLD, kerning=0.4)
    # The hardware: the ears' screws
    for x, y in [(15, 22), (15, 105), (15, 195), (15, 285), (745, 22), (745, 105), (745, 195), (745, 285)]:
        out += screw(x, y, 4.2, 0.5)
    return out


def render(name, mvg, top, bottom, noise):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "rca-ba6a")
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


render("front.svg", front(), "#6f6e5a", "#5b5a49", 0.0)
