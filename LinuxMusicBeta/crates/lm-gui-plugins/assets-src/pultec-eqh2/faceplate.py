#!/usr/bin/env python3
"""The Pultec EQH-2's front panel (and a back for the program's choices), drawn in vector (ImageMagick's MVG) from a
photograph of its big brother the EQP-1 (Wikimedia Commons, CC0: "Pultec EQP1, UAD 6176, Crane Song compressor, dbx
160x": the blue grey hammertone, the black bakelite knobs and bars, the engraved legends, the red jewel, the IN
toggle) with the EQH-2's controls in one row, 2U (its maker's specifications: LOW FREQUENCY CPS, BOOST, ATTEN; HIGH
FREQUENCY KCS, BOOST, ATTEN at 10 KCS). Rendered at twice its size and wrapped
in SVG files that GPUI draws at the screen's scale.

The panel is a 2U rack unit (lm_gui_plugins::rack_size(2, Full)): 760 x 140 logical pixels. What moves (the knobs,
the IN toggle) is drawn live by the panel (panels/pultec_eqh2.rs, analogwidgets.rs); the places here are shared with
it.

Run from this folder: python3 faceplate.py (writes ../../assets/pultec-eqh2/).
"""

import base64
import math
import os
import random
import subprocess
import tempfile

W, H, S = 760, 140, 2
SANS = "/System/Library/Fonts/Helvetica.ttc"
INK = "#eef0ea"

ROW_Y = 70.0
LOW_FREQ, LOW_BOOST, LOW_ATTEN = 176.0, 264.0, 354.0
HIGH_FREQ, HIGH_BOOST, HIGH_ATTEN = 448.0, 536.0, 626.0
IN = (126.0, 96.0)
LAMP = (684.0, 50.0)
FUSE = (684.0, 100.0)
POWER = (718.0, 78.0)


def s(v):
    return v * S


def text(x, y, t, size, fill=INK, anchor="middle", kerning=0.0):
    t = t.replace("'", "\\'")
    return (
        f"push graphic-context\nfont '{SANS}'\nfont-size {s(size)}\nfill '{fill}'\nstroke none\n"
        f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n"
    )


def at(center, angle, r):
    a = math.radians(angle)
    return center[0] + r * math.sin(a), center[1] - r * math.cos(a)


def dial(center, labels, radius, size):
    n = len(labels) - 1
    out = ""
    for k, label in enumerate(labels):
        x, y = at(center, -135.0 + 270.0 * k / n, radius)
        out += text(x, y + size * 0.36, label, size)
    return out


def screw(x, y, r=4.2):
    out = f"fill '#9ea3a6'\nstroke '#2e3133'\nstroke-width {s(0.5)}\ncircle {s(x)},{s(y)} {s(x + r)},{s(y)}\n"
    out += f"fill '#d5d8d9'\nstroke none\ncircle {s(x - 1)},{s(y - 1)} {s(x - 1 + r * 0.45)},{s(y - 1)}\n"
    out += f"stroke '#3a3d3f'\nstroke-width {s(0.9)}\nline {s(x - r * 0.7)},{s(y + 0.4)} {s(x + r * 0.7)},{s(y - 0.4)}\n"
    return out


def hammertone():
    """The blue grey hammered finish: soft lighter and darker dimples"""
    rng = random.Random(1951)
    out = "stroke none\n"
    for _ in range(1400):
        x, y = rng.uniform(0, W), rng.uniform(0, H)
        r = rng.uniform(2.0, 6.0)
        tone = rng.choice(["#ffffff0a", "#0000000c", "#ffffff06", "#00000008"])
        out += f"fill '{tone}'\ncircle {s(x)},{s(y)} {s(x + r)},{s(y)}\n"
    return out


def front():
    out = hammertone()
    out += f"fill '#00000030'\nrectangle 0,{s(H - 2)} {s(W)},{s(H)}\nfill '#ffffff20'\nrectangle 0,0 {s(W)},{s(1.2)}\n"
    for y in (22.0, 118.0):
        for x in (14.0, W - 14.0):
            out += f"fill '#1b1d1f'\nstroke none\nroundrectangle {s(x - 8)},{s(y - 3.5)} {s(x + 8)},{s(y + 3.5)} {s(3.5)},{s(3.5)}\n"
    for xy in [(92, 16), (92, 124), (W - 92, 16), (W - 92, 124)]:
        out += screw(*xy)
    out += text(78, 50, "PULTEC", 6.2, kerning=0.6)
    out += text(78, 60, "PROGRAM EQUALIZER", 4.0, kerning=0.3) + text(78, 67, "EQH-2", 4.6, kerning=0.4)
    out += text(78, 75, "PULSE TECHNIQUES, INC.", 3.4, kerning=0.2)
    numbers = [str(k) for k in range(11)]
    for x in (LOW_BOOST, LOW_ATTEN, HIGH_BOOST, HIGH_ATTEN):
        out += dial((x, ROW_Y), numbers, 35.0, 5.2)
    for x, name in ((LOW_BOOST, "BOOST"), (LOW_ATTEN, "ATTEN"), (HIGH_BOOST, "BOOST"), (HIGH_ATTEN, "ATTEN")):
        out += text(x, 133.0, name, 4.6, kerning=0.6)
    out += dial((LOW_FREQ, ROW_Y), ["20", "30", "60", "100"], 33.0, 5.6) + text(LOW_FREQ, 133.0, "CPS", 4.6)
    out += dial((HIGH_FREQ, ROW_Y), ["3", "5", "8", "10", "12"], 33.0, 5.6) + text(HIGH_FREQ, 133.0, "KCS", 4.6)
    out += text((LOW_FREQ + LOW_ATTEN) / 2, 14.0, "LOW FREQUENCY", 4.6, kerning=0.6)
    out += text((HIGH_FREQ + HIGH_ATTEN) / 2, 14.0, "HIGH FREQUENCY", 4.6, kerning=0.6)
    out += text(HIGH_ATTEN, 119.0, "10 KCS", 3.6)
    x, y = IN
    out += text(x, y - 16.0, "IN", 4.6)
    out += f"fill '#b8a56a'\nstroke '#5a4e2c'\nstroke-width {s(0.6)}\ncircle {s(x)},{s(y)} {s(x + 9)},{s(y)}\n"
    out += f"fill '#8a7a48'\nstroke none\ncircle {s(x)},{s(y)} {s(x + 5.5)},{s(y)}\n"
    x, y = LAMP
    out += f"fill '#b9a76e'\nstroke '#4a4128'\nstroke-width {s(0.6)}\ncircle {s(x)},{s(y)} {s(x + 10)},{s(y)}\n"
    out += f"fill '#c8203a'\nstroke none\ncircle {s(x)},{s(y)} {s(x + 7)},{s(y)}\n"
    out += f"fill '#ff8a9a90'\ncircle {s(x - 2)},{s(y - 2.5)} {s(x + 1)},{s(y - 2.5)}\n"
    x, y = FUSE
    out += f"fill '#141414'\nstroke '#000000'\nstroke-width {s(0.5)}\ncircle {s(x)},{s(y)} {s(x + 8)},{s(y)}\n"
    out += f"fill '#3a2a1c'\nstroke none\ncircle {s(x)},{s(y)} {s(x + 5.5)},{s(y)}\n" + text(x, y + 1.3, "FUSE", 2.8, fill="#d9c9a0")
    x, y = POWER
    out += text(x - 9, y - 16.0, "OFF", 4.2) + text(x + 11, y - 12.0, "ON", 4.2)
    out += f"fill '#0d0d0d'\nstroke '#000000'\nstroke-width {s(0.5)}\ncircle {s(x)},{s(y)} {s(x + 9)},{s(y)}\n"
    return out


def back():
    out = f"stroke none\nfill '#4a4c4f'\nrectangle 0,0 {s(W)},{s(1)}\nfill '#1b1c1e'\nrectangle 0,{s(H - 1)} {s(W)},{s(H)}\n"
    out += text(W / 2, 20, "EQH-2  REAR", 7.0, "#c8ccce", kerning=1.0)
    for xy in [(92, 16), (92, 124), (W - 92, 16), (W - 92, 124)]:
        out += screw(*xy)
    return out


def render(name, mvg, top, bottom):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "pultec-eqh2")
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
    out = os.path.join(here, "..", "..", "assets", "pultec-eqh2", name)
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


render("front.svg", front(), "#5f7a95", "#4c6680")
render("back.svg", back(), "#2e3033", "#232527")
flip_button("flip.png", False)
flip_button("flip_lit.png", True)
