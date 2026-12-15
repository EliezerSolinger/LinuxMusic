#!/usr/bin/env python3
"""The Manley SLAM! (Stereo Limiter And Micpre) front, drawn in vector (ImageMagick's MVG) from the front-panel figure of
the unit's own owner's manual (rev. 4/21/11, "THE FRONT PANEL", page 8: a line drawing, numbered 1 to 15), measured and
redrawn, rendered at twice the size and wrapped in an SVG file that GPUI draws at the screen's scale.

Sources (looked at and measured; nothing traced or embedded):
- the manufacturer's front-panel figure (the manual's own drawing: the layout of both control sections, the VU meters,
  the LED bars, the plate, the switches and buttons, and the scale legends: ELOP and FET 6, 12, 20, 26; RELEASE mS 10, 25,
  50, 75, .1, .2, .5, 1, 1.5, 2 Sec and DIST; ATTACK VF, F, M; SC HZ FLAT, 100, 200; STEREO LINK, DUAL MONO, BOTH & EXT;
  G R, LED, PEAK, MODE & RESET; LIMIT LEFT and RIGHT; POWER; VU, O/P, I/P, G R, VU 0 dB, -3 dB, VU -6 dB);
- the manual's text (the controls' names; the CLIP position's "DIST" legend).
The FINISH is not in the figure (a line drawing): the plate's colour is the one given by a used-market listing's title
("purple", Reverb, 2010s units), NOT verified against a photograph: the plum plate below is a placeholder to correct when a
licensed photograph is found. Knob caps, the needles and the LED segments are drawn live by the panel
(panels/manley_slam.rs, analogwidgets.rs) over these. The unit's fixed controls (SOURCE at LINE, VU select at O/P,
VU attenuator at 0 dB, the POWER lamp lit) are drawn here as they stand on the figure and are not plugin parameters.

The panel is a 2U rack unit (lm_gui_plugins::rack_size(2, Full)): 760 x 140 logical pixels; the figure's 19 inch panel
is 2138 px wide, scaled by 760/2138.

Run from this folder: python3 faceplate.py (writes ../../assets/manley-slam/front.svg).
"""

import base64
import math
import os
import subprocess
import tempfile

W, H, S = 760, 140, 2
FONTS = "/System/Library/Fonts/Supplemental/"
LETTERS = FONTS + "Copperplate.ttc"
MONO = FONTS + "Courier New Bold.ttf"
BOLD = FONTS + "Arial Narrow Bold.ttf"
INK = "#15101b"
LEGEND = "#ece6d6"
PLATE = "#2c2233"
PLATE_DARK = "#1d1524"
CUT = "#3a2d43"

# Where things are (logical pixels), measured from the figure: shared with panels/manley_slam.rs
LEFT = {
    "source": (91.0, 40.0), "input": (151.0, 35.0), "output": (151.0, 99.0), "elop": (91.0, 95.0),
    "sc": (121.0, 69.0), "attack": (184.0, 69.0), "release": (210.0, 40.0), "fet": (210.0, 95.0),
}
RIGHT = {
    "source": (553.0, 40.0), "input": (610.0, 35.0), "output": (610.0, 99.0), "elop": (549.0, 95.0),
    "sc": (581.0, 69.0), "attack": (640.0, 69.0), "release": (667.0, 40.0), "fet": (655.0, 95.0),
}
LINK = (268.0, 118.0)
METER = (306.0, 118.0)
LIMIT_L = (349.0, 118.0)
LIMIT_R = (408.0, 118.0)
VU_SELECT = (450.0, 118.0)
VU_ATTEN = (485.0, 118.0)
POWER = (379.0, 92.0)
VU_L = (242.0, 10.0, 358.0, 60.0)
VU_R = (402.0, 10.0, 518.0, 60.0)
VU_PIVOT_L = (300.0, 76.0)
VU_PIVOT_R = (460.0, 76.0)
VU_RADIUS = 58.0
LED_L = (367.0, 12.0, 374.0, 56.0)
LED_R = (380.0, 12.0, 387.0, 56.0)
PLATE_BOX = (243.0, 70.0, 513.0, 101.0)
SECTION_L = (69.0, 12.0, 234.0, 118.0)
SECTION_R = (524.0, 12.0, 690.0, 118.0)


def s(v):
    return v * S


def text(x, y, t, size, font=LETTERS, fill=LEGEND, anchor="middle", kerning=0.0):
    return (
        f"push graphic-context\nfont '{font}'\nfont-size {s(size)}\nfill '{fill}'\nstroke none\n"
        f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n"
    )


def polar(c, angle, r):
    a = math.radians(angle)
    return c[0] + r * math.sin(a), c[1] - r * math.cos(a)


def screw(x, y, r=3.0, turn=0.4):
    out = f"fill '#6d6c64'\nstroke '#121015'\nstroke-width {s(0.4)}\ncircle {s(x)},{s(y)} {s(x + r)},{s(y)}\n"
    out += f"fill '#b5b3a6'\nstroke none\ncircle {s(x - 0.5)},{s(y - 0.5)} {s(x - 0.5 + r * 0.6)},{s(y - 0.5)}\n"
    out += f"stroke '#2a2730'\nstroke-width {s(0.8)}\n"
    d = r * 0.7
    out += f"line {s(x - d * math.cos(turn))},{s(y - d * math.sin(turn))} {s(x + d * math.cos(turn))},{s(y + d * math.sin(turn))}\n"
    return out


def tick(c, angle, r0, r1, width=0.7, fill=LEGEND):
    p0, p1 = polar(c, angle, r0), polar(c, angle, r1)
    return f"stroke '{fill}'\nstroke-width {s(width)}\nline {s(p0[0])},{s(p0[1])} {s(p1[0])},{s(p1[1])}\n"


def ring(c, r, a0, a1, width=0.8, fill=LEGEND):
    """An arc of radius r from angle a0 to a1 (degrees from upright, clockwise)"""
    pts = []
    n = 40
    for i in range(n + 1):
        a = a0 + (a1 - a0) * i / n
        pts.append(polar(c, a, r))
    out = f"fill 'none'\nstroke '{fill}'\nstroke-width {s(width)}\npolyline "
    out += " ".join(f"{s(x)},{s(y)}" for x, y in pts) + "\n"
    return out


def dial_art(c, label=None, legends=(), stops=None, radius=21.0):
    """The scale round a knob: the ticks over its travel and the legends (angle, text)"""
    out = ""
    if stops is None:
        stops = [-135.0 + 270.0 * k / 10.0 for k in range(11)]
    for a in stops:
        out += tick(c, a, radius, radius + 2.6)
    for a, t, size in legends:
        x, y = polar(c, a, radius + 8.0)
        out += text(x, y + 1.6, t, size, font=BOLD, fill=LEGEND)
    return out


def knob_well(c, r=18.0):
    """The black knob's shadow on the plate (the knob itself is drawn live)"""
    x, y = c
    return f"fill '#0c0a0f80'\nstroke none\ncircle {s(x + 0.8)},{s(y + 1.4)} {s(x + 0.8 + r)},{s(y + 1.4)}\n"


def small_knob(c, angle, r=6.0):
    """A fixed black knob on the figure (the controls with no parameter: drawn at their marks)"""
    x, y = c
    out = f"fill '#0d0b10'\nstroke '#4a4650'\nstroke-width {s(0.4)}\ncircle {s(x)},{s(y)} {s(x + r)},{s(y)}\n"
    p0, p1 = (x, y), polar(c, angle, r - 1.2)
    out += f"stroke '#f0ead8'\nstroke-width {s(0.9)}\nline {s(p0[0])},{s(p0[1])} {s(p1[0])},{s(p1[1])}\n"
    return out


def section(k, title_src, title_pos):
    """The legends and scales of one control section. k: its knob centres (LEFT or RIGHT)."""
    out = ""
    # SOURCE (fixed at LINE, as the figure draws it): its legends round it
    out += knob_well(k["source"], 9)
    out += small_knob(k["source"], -60.0, 8.0)
    for a, t in [(-90.0, "LINE"), (-20.0, "DI"), (10.0, "MIC"), (45.0, "MIC 180"), (75.0, "MIC 100Hz")]:
        x, y = polar(k["source"], a, 16.0)
        out += text(x, y + 1.2, t, 3.6, font=BOLD, anchor="start" if a > 0 else "end")
    out += text(k["source"][0], k["source"][1] + 17.5, "SOURCE", 4.2, font=BOLD, kerning=0.5)
    # INPUT and OUTPUT: ticks, no legends on the figure
    for key in ("input", "output"):
        out += knob_well(k[key], 19.0)
        out += dial_art(k[key], radius=21.0, stops=[-135.0 + 27.0 * i for i in range(11)])
    out += text(k["input"][0], k["input"][1] + 26.0, "INPUT", 4.6, font=BOLD, kerning=0.6)
    out += text(k["output"][0], k["output"][1] - 25.0, "OUTPUT", 4.6, font=BOLD, kerning=0.6)
    # The two threshold knobs: the printed legends (6, 12, 20, 26 at their angles on the figure)
    for key, label in (("elop", ("ELOP", "LIMITER")), ("fet", ("FET", "LIMITER"))):
        out += knob_well(k[key], 19.0)
        out += dial_art(
            k[key], radius=21.0, stops=[-135.0 + 27.0 * i for i in range(11)],
            legends=[(-135.0, "6", 4.2), (-90.0, "12", 4.2), (90.0, "20", 4.2), (135.0, "26", 4.2)],
        )
        out += text(k[key][0], k[key][1] + 27.5, label[0], 4.6, font=BOLD, kerning=0.5)
        out += text(k[key][0], k[key][1] + 32.5, label[1], 4.6, font=BOLD, kerning=0.5)
    # SC HZ: FLAT, 100 and 200 round the selector (the figure's places)
    out += knob_well(k["sc"], 9)
    for a, t in [(-120.0, "FLAT"), (0.0, "200"), (60.0, "100")]:
        x, y = polar(k["sc"], a, 14.0)
        out += text(x, y + 1.2, t, 3.4, font=BOLD)
    out += text(k["sc"][0] - 12.0, k["sc"][1] - 4.0, "SC", 3.8, font=BOLD)
    out += text(k["sc"][0] - 12.0, k["sc"][1] + 1.0, "HZ", 3.8, font=BOLD)
    # ATTACK: the letters of the figure, VF up, F right, M lower right
    out += knob_well(k["attack"], 9)
    for a, t in [(0.0, "VF"), (60.0, "F"), (120.0, "M")]:
        x, y = polar(k["attack"], a, 14.0)
        out += text(x, y + 1.2, t, 3.6, font=BOLD)
    out += text(k["attack"][0] - 16.0, k["attack"][1] + 1.0, "ATTACK", 3.4, font=BOLD, kerning=0.3)
    # RELEASE: ten times and DIST (CLIP) at the figure's angles, the travel from DIST at the lower left
    out += knob_well(k["release"], 19.0)
    marks = ["10", "25", "50", "75", ".1", ".2", ".5", "1", "1.5", "2"]
    out += dial_art(k["release"], radius=21.0, stops=[-135.0 + 27.0 * i for i in range(11)])
    for i, t in enumerate(marks):
        x, y = polar(k["release"], -108.0 + 27.0 * i, 29.0)
        out += text(x, y + 1.2, t, 3.6, font=BOLD)
    x, y = polar(k["release"], -135.0, 29.0)
    out += text(x - 1.0, y + 1.2, "DIST", 3.2, font=BOLD, anchor="end")
    out += text(k["release"][0], k["release"][1] + 27.0, "RELEASE", 4.4, font=BOLD, kerning=0.5)
    out += text(k["release"][0], k["release"][1] - 33.5, "mS", 3.6, font=BOLD)
    out += text(k["release"][0] + 10.5, k["release"][1] - 33.5, "Sec", 3.6, font=BOLD)
    return out


def vu(box, pivot, label_side):
    """A VU meter's window: the cream face, the two scales of the figure, the arc"""
    x0, y0, x1, y1 = box
    out = f"stroke '#1a1520'\nstroke-width {s(0.9)}\nfill '#e6dfcb'\n"
    out += f"rectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)}\n"
    out += f"fill 'none'\nstroke '#1a1520'\nstroke-width {s(0.6)}\nrectangle {s(x0 + 2.5)},{s(y0 + 2.5)} {s(x1 - 2.5)},{s(y1 - 2.5)}\n"
    out += ring(pivot, VU_RADIUS, -34.0, 34.0, 0.6, INK)
    marks = [("20", 0.02), ("10", 0.15), ("7", 0.27), ("5", 0.36), ("3", 0.45), ("2", 0.53), ("1", 0.60),
             ("0", 0.70), ("1", 0.78), ("2", 0.87), ("3", 0.97)]
    for t, f in marks:
        a = -34.0 + 68.0 * f
        p0, p1 = polar(pivot, a, VU_RADIUS), polar(pivot, a, VU_RADIUS - 4.0)
        out += f"stroke '{INK}'\nstroke-width {s(0.6)}\nline {s(p0[0])},{s(p0[1])} {s(p1[0])},{s(p1[1])}\n"
        q = polar(pivot, a, VU_RADIUS - 8.0)
        out += text(q[0], q[1] + 1.0, t, 3.3, font=BOLD, fill=INK)
    # the red band over the 0 VU
    out += ring(pivot, VU_RADIUS - 1.0, -34.0 + 68.0 * 0.70, 34.0, 1.2, "#a8281f")
    out += text((x0 + x1) / 2.0, y1 - 4.0, "VU", 4.0, font=BOLD, fill=INK)
    return out


def led_bar(box):
    x0, y0, x1, y1 = box
    out = f"stroke '#0f0c12'\nstroke-width {s(0.5)}\nfill '#1b161f'\nrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)}\n"
    return out


def switch_art():
    out = ""
    # STEREO LINK: STEREO LINK up, DUAL MONO left, BOTH & EXT down
    out += text(LINK[0] + 2.0, LINK[1] - 14.0, "STEREO LINK", 3.8, font=BOLD)
    out += text(LINK[0] - 19.0, LINK[1] + 1.0, "DUAL", 3.5, font=BOLD, anchor="end")
    out += text(LINK[0] - 19.0, LINK[1] + 5.0, "MONO", 3.5, font=BOLD, anchor="end")
    out += text(LINK[0], LINK[1] + 20.0, "BOTH & EXT", 3.8, font=BOLD)
    # G R / LED / PEAK
    out += text(METER[0], METER[1] - 12.0, "G R", 3.8, font=BOLD)
    out += text(METER[0] - 14.0, METER[1] + 1.0, "LED", 3.5, font=BOLD, anchor="end")
    out += text(METER[0] + 14.0, METER[1] + 1.0, "PEAK", 3.5, font=BOLD, anchor="start")
    out += text(METER[0], METER[1] + 20.0, "MODE & RESET", 3.5, font=BOLD)
    # LIMIT LEFT and RIGHT
    for c, side in ((LIMIT_L, "LEFT"), (LIMIT_R, "RIGHT")):
        out += text(c[0], c[1] - 13.0, "LIMIT", 3.8, font=BOLD)
        out += text(c[0], c[1] + 19.0, side, 3.8, font=BOLD)
    # POWER: the red pilot lamp of the figure, lit
    out += text(POWER[0], POWER[1] - 9.0, "POWER", 3.6, font=BOLD)
    # VU select (fixed at O/P) and VU attenuator (fixed at 0 dB)
    out += small_knob(VU_SELECT, 45.0, 6.5)
    out += text(VU_SELECT[0], VU_SELECT[1] - 11.0, "VU", 3.6, font=BOLD)
    out += text(VU_SELECT[0] - 10.0, VU_SELECT[1] + 1.5, "G R", 3.2, font=BOLD, anchor="end")
    out += text(VU_SELECT[0] + 10.0, VU_SELECT[1] + 1.5, "O/P", 3.2, font=BOLD, anchor="start")
    out += text(VU_SELECT[0], VU_SELECT[1] + 12.0, "I/P", 3.2, font=BOLD)
    out += small_knob(VU_ATTEN, 0.0, 6.5)
    out += text(VU_ATTEN[0], VU_ATTEN[1] - 11.0, "VU 0 dB", 3.4, font=BOLD)
    out += text(VU_ATTEN[0] + 10.0, VU_ATTEN[1] + 1.5, "-3 dB", 3.2, font=BOLD, anchor="start")
    out += text(VU_ATTEN[0], VU_ATTEN[1] + 12.0, "VU -6dB", 3.2, font=BOLD)
    return out


def plate():
    x0, y0, x1, y1 = PLATE_BOX
    out = f"stroke '#0b0910'\nstroke-width {s(0.8)}\nfill '#17111d'\nrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)}\n"
    out += f"fill 'none'\nstroke '#8f8a9a'\nstroke-width {s(0.4)}\nrectangle {s(x0 + 1.2)},{s(y0 + 1.2)} {s(x1 - 1.2)},{s(y1 - 1.2)}\n"
    out += text(311.0, 92.0, "MANLEY", 15.5, font=LETTERS, kerning=1.2)
    out += text(450.0, 93.0, "SLAM!", 19.0, font=MONO, kerning=0.6)
    out += screw(250.0, 85.5, 1.8, 0.2) + screw(506.0, 85.5, 1.8, 0.2)
    return out


def sections_art():
    out = ""
    for box in (SECTION_L, SECTION_R):
        x0, y0, x1, y1 = box
        out += f"stroke '#14101a'\nstroke-width {s(0.8)}\nfill '{CUT}'\n"
        out += f"roundrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)} {s(14)},{s(14)}\n"
    return out


def front():
    out = ""
    # The rack ears: a darker strip each side, the slots and the screws
    out += f"fill '#15121a'\nrectangle 0,0 {s(22)},{s(H)}\nrectangle {s(W - 22)},0 {s(W)},{s(H)}\n"
    out += f"fill '#2a2531'\nrectangle {s(22)},0 {s(23)},{s(H)}\nrectangle {s(W - 23)},0 {s(W - 22)},{s(H)}\n"
    for x, y in [(11, 14), (11, 126), (749, 14), (749, 126)]:
        out += screw(x, y, 3.6, 0.5)
    out += sections_art()
    out += section(LEFT, "L", None) + section(RIGHT, "R", None)
    out += vu(VU_L, VU_PIVOT_L, "L") + vu(VU_R, VU_PIVOT_R, "R")
    out += led_bar(LED_L) + led_bar(LED_R)
    out += text((LED_L[0] + LED_R[2]) / 2.0, 8.5, "PEAK", 2.8, font=BOLD)
    out += plate()
    out += switch_art()
    # The power lamp: a red pilot jewel in its bezel (plain, lit)
    px, py = POWER
    out += f"stroke '#0b0910'\nstroke-width {s(0.5)}\nfill '#2a2630'\ncircle {s(px)},{s(py)} {s(px + 6.5)},{s(py)}\n"
    out += f"stroke none\nfill '#8d1d16'\ncircle {s(px)},{s(py)} {s(px + 5.4)},{s(py)}\n"
    out += f"fill '#d4402f'\ncircle {s(px - 0.6)},{s(py - 0.6)} {s(px + 3.4)},{s(py - 0.6)}\n"
    out += f"fill '#f09a84'\ncircle {s(px - 1.2)},{s(py - 1.4)} {s(px - 0.2)},{s(py - 1.4)}\n"
    return out


def render(name, mvg, top, bottom, noise):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "manley-slam")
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


render("front.svg", front(), "#34283e", "#271e2f", 0.0)
