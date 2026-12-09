#!/usr/bin/env python3
"""The Fender Reverb's (the 6G15's) face, drawn in vector (ImageMagick's MVG) from a photograph of Dick Dale's unit
(Wikimedia Commons, CC BY 2.0: "Fender Stratocaster (Sparkle) & Fender Reverb, MIM PHX"): the blonde tolex, the
oxblood grille cloth with the maker's script in chrome; and its control plate, brown as the early 1960s' were, with
DWELL, MIXER and TONE (1 to 10), the jewel and the power switch. Rendered at twice its size and wrapped in SVG files
that GPUI draws at the screen's scale.

Drawn the size of a 3U rack panel (lm_gui_plugins::rack_size(3, Full)): 760 x 210 logical pixels. The knobs are drawn
live by the panel (panels/fender6g15.rs).

Run from this folder: python3 faceplate.py (writes ../../assets/fender6g15/).
"""

import base64
import math
import os
import random
import subprocess
import tempfile

W, H, S = 760, 210, 2
SANS = "/System/Library/Fonts/Helvetica.ttc"
SCRIPT = "/System/Library/Fonts/Supplemental/Brush Script.ttf"
CREAM = "#efe3c4"
KNOBS = [("DWELL", 330.0), ("MIXER", 430.0), ("TONE", 530.0)]
KNOB_Y = 50.0


def s(v):
    return v * S


def text(x, y, t, size, fill=CREAM, font=SANS, anchor="middle", kerning=0.0):
    t = t.replace("'", "\\'")
    return (f"push graphic-context\nfont '{font}'\nfont-size {s(size)}\nfill '{fill}'\nstroke none\n"
            f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n")


def at(center, angle, r):
    a = math.radians(angle)
    return center[0] + r * math.sin(a), center[1] - r * math.cos(a)


def tolex(x0, y0, x1, y1):
    rng = random.Random(1961)
    out = f"stroke none\nfill '#d8c79c'\nrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)}\n"
    for _ in range(int((x1 - x0) * (y1 - y0) / 6)):
        x, y = rng.uniform(x0, x1), rng.uniform(y0, y1)
        out += f"fill '{rng.choice(['#c9b78a40', '#e8dab440', '#b9a77a30'])}'\ncircle {s(x)},{s(y)} {s(x + rng.uniform(0.3, 1.0))},{s(y)}\n"
    return out


def front():
    out = tolex(0, 0, W, H)
    # The control plate
    out += f"fill '#3a2418'\nstroke '#1c110b'\nstroke-width {s(0.8)}\nroundrectangle {s(40)},{s(10)} {s(W - 40)},{s(90)} {s(3)},{s(3)}\n"
    out += text(110, 52, "Fender", 22.0, "#d9d2c0", font=SCRIPT)
    out += text(110, 66, "REVERB", 5.0, kerning=1.6)
    for name, x in KNOBS:
        for k in range(10):
            a = -135.0 + 270.0 * k / 9
            tx, ty = at((x, KNOB_Y), a, 24.0)
            out += text(tx, ty + 1.6, str(k + 1), 4.6)
        out += text(x, 84, name, 5.2, kerning=1.0)
    # The jewel and the switch
    out += f"fill '#b8952e'\nstroke '#4a3a12'\nstroke-width {s(0.6)}\ncircle {s(630)},{s(50)} {s(639)},{s(50)}\n"
    out += f"fill '#d2321e'\nstroke none\ncircle {s(630)},{s(50)} {s(636)},{s(50)}\n"
    out += f"fill '#ff9a80a0'\ncircle {s(628)},{s(48)} {s(630.5)},{s(48)}\n"
    out += text(680, 34, "ON", 4.4) + text(680, 74, "OFF", 4.4)
    out += f"fill '#c9cbcc'\nstroke '#55595b'\nstroke-width {s(0.6)}\ncircle {s(680)},{s(50)} {s(687)},{s(50)}\n"
    out += f"fill '#e9ebec'\nstroke none\nrectangle {s(678.5)},{s(38)} {s(681.5)},{s(50)}\n"
    # The grille: oxblood cloth, its weave
    out += f"fill '#4a1c18'\nstroke '#2a0e0b'\nstroke-width {s(1)}\nroundrectangle {s(40)},{s(100)} {s(W - 40)},{s(200)} {s(3)},{s(3)}\n"
    for k in range(0, int((W - 80) * S), 3):
        out += f"stroke '#6a2e2618'\nstroke-width 1\nline {s(40) + k},{s(100)} {s(40) + k},{s(200)}\n"
    for k in range(0, int(100 * S), 3):
        out += f"stroke '#2a0c0a20'\nstroke-width 1\nline {s(40)},{s(100) + k} {s(W - 40)},{s(100) + k}\n"
    # The script, chrome
    out += text(130, 178, "Fender", 34.0, "#9fa3a6", font=SCRIPT)
    out += text(129, 177, "Fender", 34.0, "#e4e7e9", font=SCRIPT)
    return out


def back():
    out = f"stroke none\nfill '#4a4c4f'\nrectangle 0,0 {s(W)},{s(1)}\n"
    out += text(W / 2, 26, "6G15  REAR", 7.0, "#c8ccce", kerning=1.0)
    return out


def render(name, mvg, top, bottom):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "fender6g15")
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


def png(name, size, mvg):
    here = os.path.dirname(os.path.abspath(__file__))
    out = os.path.join(here, "..", "..", "assets", "fender6g15", name)
    with tempfile.TemporaryDirectory() as tmp:
        draw = os.path.join(tmp, "b.mvg")
        with open(draw, "w") as f:
            f.write(mvg)
        subprocess.run(["magick", "-size", size, "xc:none", "-draw", f"@{draw}", "-strip", out], check=True)


render("front.svg", front(), "#d8c79c", "#cdbb8e")
render("back.svg", back(), "#2e3033", "#232527")
for name, lit in (("flip.png", False), ("flip_lit.png", True)):
    plate_c, ink = ("#e7c46a", "#2a2418") if lit else ("#2b2d30", "#c9cdcf")
    png(name, "22x14", f"fill '{plate_c}'\nstroke '#000000'\nstroke-width 1\nroundrectangle 0.5,0.5 21.5,13.5 3,3\n"
        f"fill none\nstroke '{ink}'\nstroke-width 1.4\npath 'M 6,9.5 A 5,4 0 1,1 15,9.5'\n"
        f"fill '{ink}'\nstroke none\npolygon 13,7.5 17.5,9 14.5,12.2\n")
