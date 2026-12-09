#!/usr/bin/env python3
"""The dbx 160X's front panel (and a back for the program's choices), drawn in vector (ImageMagick's MVG) from a
photograph of two in a rack (Wikimedia Commons, CC0: "Pultec EQP1, UAD 6176, Crane Song compressor, dbx 160x"): the
black brushed 1U panel, the dbx logo, BYPASS and SLAVE, THRESHOLD with its LEDs, OVER EASY, COMPRESSION RATIO, OUTPUT
GAIN, DISPLAY with its INPUT and OUTPUT LEDs, and the two LED rows (LEVEL, GAIN REDUCTION: the schematic's D302-D332).
Rendered at twice its size and wrapped in SVG files that GPUI draws at the screen's scale.

The panel is a 1U rack unit (lm_gui_plugins::rack_size(1, Full)): 760 x 70 logical pixels. What moves (the knobs, the
buttons, the LEDs) is drawn live by the panel (panels/dbx160x.rs, analogwidgets.rs).

Run from this folder: python3 faceplate.py (writes ../../assets/dbx160x/front.svg, back.svg and the flip buttons).
"""

import base64
import math
import os
import subprocess
import tempfile

W, H, S = 760, 70, 2
SANS = "/System/Library/Fonts/Helvetica.ttc"
BOLD = "/System/Library/Fonts/Supplemental/Arial Black.ttf"
INK = "#e8e6e0"

# Where things are (logical pixels): shared with panels/dbx160x.rs
THRESHOLD = (282.0, 29.0)
RATIO = (392.0, 29.0)
OUTPUT = (462.0, 29.0)
BUTTONS = {"bypass": (176.0, 38.0), "slave": (214.0, 38.0), "overEasy": (334.0, 40.0), "display": (510.0, 40.0)}
LEVEL_LABELS = ["-40", "30", "20", "15", "10", "8", "6", "5", "4", "3", "2", "1", "0", "1", "2", "4", "6", "10", "20"]
GR_LABELS = ["1", "2", "3", "4", "5", "6", "8", "10", "15", "20", "30", "40"]
LEDS_X0, LEDS_DX = 540.0, 8.2
LEVEL_Y, GR_Y = 24.0, 44.0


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


def dial(center, labels, radius, size):
    out = f"fill '{INK}'\nstroke none\n"
    n = len(labels) - 1
    for k, label in enumerate(labels):
        x, y = at(center, -135.0 + 270.0 * k / n, radius)
        out += text(x, y + size * 0.36, label, size)
    return out


def screw(x, y, r=4.0):
    out = f"fill '#2a2b2d'\nstroke '#0b0b0c'\nstroke-width {s(0.4)}\ncircle {s(x)},{s(y)} {s(x + r)},{s(y)}\n"
    out += f"fill '#5a5d60'\nstroke none\ncircle {s(x - 0.8)},{s(y - 0.8)} {s(x - 0.8 + r * 0.55)},{s(y - 0.8)}\n"
    out += f"stroke '#0d0d0e'\nstroke-width {s(0.7)}\nline {s(x - r * 0.6)},{s(y)} {s(x + r * 0.6)},{s(y)}\n"
    return out


def front():
    out = f"stroke none\nfill '#3a3b3d'\nrectangle 0,0 {s(W)},{s(1)}\nfill '#050506'\nrectangle 0,{s(H - 1)} {s(W)},{s(H)}\n"
    # The brushed grain: fine horizontal lines
    out += "stroke '#ffffff08'\nstroke-width 1\n"
    for k in range(0, H * S, 3):
        out += f"line 0,{k} {W * S},{k}\n"
    out += text(108, 34, "dbx", 22.0, font=BOLD, kerning=-0.6)
    out += text(108, 48, "160X", 10.0, font=BOLD, kerning=0.4)
    for key, label in (("bypass", "BYPASS"), ("slave", "SLAVE")):
        x, y = BUTTONS[key]
        out += f"fill '#000000'\nstroke '#2d2e30'\nstroke-width {s(0.5)}\nroundrectangle {s(x - 13)},{s(y - 7)} {s(x + 13)},{s(y + 7)} {s(1)},{s(1)}\n"
        out += text(x, y + 16, label, 4.4, kerning=0.4)
    out += dial(THRESHOLD, ["-40", "-30", "-20", "-10", "0", "+10", "+20"], 19.0, 4.2)
    out += text(THRESHOLD[0], 65, "THRESHOLD", 4.4, kerning=0.4)
    out += text(THRESHOLD[0] + 22, 52, "dBm", 3.4)
    # The threshold LEDs and OVER EASY
    out += text(338, 7, "THRESHOLD", 4.0, kerning=0.4)
    out += text(326, 21, "BELOW", 3.6) + text(350, 21, "ABOVE", 3.6)
    x, y = BUTTONS["overEasy"]
    out += f"fill '#000000'\nstroke '#2d2e30'\nstroke-width {s(0.5)}\nroundrectangle {s(x - 13)},{s(y - 6)} {s(x + 13)},{s(y + 6)} {s(1)},{s(1)}\n"
    out += text(x, y + 16, "OVER EASY", 4.4, kerning=0.4)
    out += dial(RATIO, ["1:1", "1.5", "2:1", "3:1", "4:1", "6:1", "10:1", "∞:1", "-1:1"], 20.0, 3.7)
    out += text(RATIO[0], 58, "COMPRESSION", 4.2, kerning=0.4) + text(RATIO[0], 65, "RATIO", 4.2, kerning=0.4)
    out += dial(OUTPUT, ["-20", "-10", "0", "+10", "+20"], 19.0, 4.0)
    out += text(OUTPUT[0], 59, "OUTPUT", 4.2, kerning=0.4) + text(OUTPUT[0], 65, "GAIN", 4.2, kerning=0.4)
    x, y = BUTTONS["display"]
    out += f"fill '#000000'\nstroke '#2d2e30'\nstroke-width {s(0.5)}\nroundrectangle {s(x - 12)},{s(y - 6)} {s(x + 12)},{s(y + 6)} {s(1)},{s(1)}\n"
    out += text(x, y + 16, "DISPLAY", 4.4, kerning=0.4)
    out += text(x - 5, 13.3, "INPUT", 3.6, anchor="start") + text(x - 5, 23.3, "OUTPUT", 3.6, anchor="start")
    # The LED rows: their windows and scales
    for row, labels, y, name in ((0, LEVEL_LABELS, LEVEL_Y, "LEVEL"), (1, GR_LABELS, GR_Y, "GAIN REDUCTION")):
        n = len(labels)
        x0 = LEDS_X0 + (len(LEVEL_LABELS) - n) * LEDS_DX
        out += f"fill '#000000'\nstroke '#202123'\nstroke-width {s(0.4)}\nroundrectangle {s(x0 - 5)},{s(y - 4)} {s(x0 + (n - 1) * LEDS_DX + 5)},{s(y + 4)} {s(1)},{s(1)}\n"
        for k, label in enumerate(labels):
            out += text(x0 + k * LEDS_DX, y - 6.5 if row == 0 else y + 10.5, label, 3.4)
        out += text(LEDS_X0 + (len(LEVEL_LABELS) - 1) * LEDS_DX + 9, y + 1.5, name, 3.8, anchor="start", kerning=0.3)
    out += text(650, 65, "COMPRESSOR / LIMITER", 5.0, font=BOLD, kerning=0.6)
    for xy in [(12, 35), (748, 35)]:
        out += screw(*xy)
    return out


def back():
    out = f"stroke none\nfill '#4a4c4f'\nrectangle 0,0 {s(W)},{s(1)}\nfill '#1b1c1e'\nrectangle 0,{s(H - 1)} {s(W)},{s(H)}\n"
    out += text(W / 2, 16, "160X  REAR", 6.0, fill="#c8ccce", kerning=1.0)
    for xy in [(12, 35), (748, 35)]:
        out += screw(*xy)
    return out


def render(name, mvg, top, bottom):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "dbx160x")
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
    out = os.path.join(here, "..", "..", "assets", "dbx160x", name)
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


render("front.svg", front(), "#1b1c1e", "#111213")
render("back.svg", back(), "#2e3033", "#232527")
flip_button("flip.png", False)
flip_button("flip_lit.png", True)
