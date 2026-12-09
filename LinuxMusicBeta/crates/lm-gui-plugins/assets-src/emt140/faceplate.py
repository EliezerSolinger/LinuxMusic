#!/usr/bin/env python3
"""The EMT 140's controls, drawn in vector (ImageMagick's MVG) from a photograph of the plate (Wikimedia Commons, CC
BY-SA 4.0: "EMT 140.jpg"): the speckled chipboard of the case's end and its two aluminium module plates (the driver
amplifier's, the pickups' preamplifier's, each with its level knob), laid in a row; beside them the remote control's
reverberation-time meter (NACHHALLZEIT, 1 to 5 s) and the damper's knob. Rendered at twice its size and wrapped in
SVG files that GPUI draws at the screen's scale.

Drawn the size of a 2U rack panel (lm_gui_plugins::rack_size(2, Full)): 760 x 140 logical pixels. What moves (the
knobs, the meter's needle) is drawn live by the panel (panels/emt140.rs).

Run from this folder: python3 faceplate.py (writes ../../assets/emt140/).
"""

import base64
import math
import os
import random
import subprocess
import tempfile

W, H, S = 760, 140, 2
SANS = "/System/Library/Fonts/Helvetica.ttc"
BOLD = "/System/Library/Fonts/Supplemental/Arial Black.ttf"
INK = "#1d1f20"

DRIVE = (150.0, 78.0)
LEVEL = (610.0, 78.0)
METER = (300.0, 30.0, 460.0, 120.0)
DAMPER = (520.0, 78.0)


def s(v):
    return v * S


def text(x, y, t, size, fill=INK, font=SANS, anchor="middle", kerning=0.0):
    t = t.replace("'", "\\'")
    return (f"push graphic-context\nfont '{font}'\nfont-size {s(size)}\nfill '{fill}'\nstroke none\n"
            f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n")


def at(center, angle, r):
    a = math.radians(angle)
    return center[0] + r * math.sin(a), center[1] - r * math.cos(a)


def chipboard():
    rng = random.Random(140)
    out = "stroke none\n"
    for _ in range(9000):
        x, y = rng.uniform(0, W), rng.uniform(0, H)
        r = rng.uniform(0.3, 1.4)
        tone = rng.choice(["#6d6a64", "#8b877e", "#a9a59b", "#5a5751", "#c2bdb1"])
        out += f"fill '{tone}'\ncircle {s(x)},{s(y)} {s(x + r)},{s(y)}\n"
    return out


def plate(x0, x1, title, knob, name):
    out = f"fill '#c9cccd'\nstroke '#7a7e80'\nstroke-width {s(0.6)}\nrectangle {s(x0)},{s(14)} {s(x1)},{s(126)}\n"
    for k in range(0, 112 * S, 2):
        out += f"stroke '#ffffff18'\nstroke-width 1\nline {s(x0) + 1},{s(14) + k} {s(x1) - 1},{s(14) + k}\n"
    for y in (20.0, 120.0):
        out += f"fill '#9fa3a5'\nstroke '#55595b'\nstroke-width {s(0.4)}\ncircle {s((x0 + x1) / 2)},{s(y)} {s((x0 + x1) / 2 + 2.6)},{s(y)}\n"
    out += text((x0 + x1) / 2, 34, "EMT", 7.0, font=BOLD, kerning=0.6) + text((x0 + x1) / 2, 42, title, 3.8, kerning=0.3)
    for k in range(11):
        (a, b), (c, d) = at(knob, -135 + 27 * k, 17), at(knob, -135 + 27 * k, 20)
        out += f"stroke '{INK}'\nstroke-width {s(0.6)}\nline {s(a)},{s(b)} {s(c)},{s(d)}\n"
    out += text(knob[0] - 17, knob[1] + 24, "-12", 3.2) + text(knob[0] + 17, knob[1] + 24, "+12", 3.2)
    out += text(knob[0], 116, name, 3.8, kerning=0.3)
    return out


def front():
    out = chipboard()
    for xy in [(14, 14), (14, 126), (W - 14, 14), (W - 14, 126)]:
        out += f"fill '#9fa3a5'\nstroke '#4b4f51'\nstroke-width {s(0.5)}\ncircle {s(xy[0])},{s(xy[1])} {s(xy[0] + 4)},{s(xy[1])}\n"
    out += plate(110, 190, "ANTRIEB", DRIVE, "PEGEL")
    out += plate(570, 650, "VORVERSTÄRKER", LEVEL, "PEGEL")
    # The remote: its meter and the damper's knob, on a dark plate
    out += f"fill '#2a2c2e'\nstroke '#121314'\nstroke-width {s(0.8)}\nroundrectangle {s(276)},{s(14)} {s(556)},{s(126)} {s(4)},{s(4)}\n"
    x0, y0, x1, y1 = METER
    out += f"fill '#ece6d2'\nstroke '#0d0d0d'\nstroke-width {s(1)}\nrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)}\n"
    pivot = ((x0 + x1) / 2, y1 + 22)
    for k in range(5):
        a = -40 + 80 * k / 4
        (p, q), (u, v) = at(pivot, a, 70), at(pivot, a, 78)
        out += f"stroke '#111111'\nstroke-width {s(1)}\nline {s(p)},{s(q)} {s(u)},{s(v)}\n"
        tx, ty = at(pivot, a, 86)
        out += text(tx, ty + 2, str(k + 1), 6.0, "#111111")
    for k in range(41):
        a = -40 + 2 * k
        (p, q), (u, v) = at(pivot, a, 72), at(pivot, a, 75)
        out += f"stroke '#111111'\nstroke-width {s(0.4)}\nline {s(p)},{s(q)} {s(u)},{s(v)}\n"
    out += text((x0 + x1) / 2, y1 - 8, "NACHHALLZEIT  s", 4.4, "#111111", kerning=0.4)
    out += text(DAMPER[0], 34, "DÄMPFUNG", 4.0, "#e8eaec", kerning=0.3)
    out += text(DAMPER[0] - 18, 112, "KÜRZER", 3.0, "#e8eaec") + text(DAMPER[0] + 18, 112, "LÄNGER", 3.0, "#e8eaec")
    out += text(W / 2, 9, "EMT 140 ST  —  HALLPLATTE", 4.8, "#1a1a1a", font=BOLD, kerning=0.6)
    return out


def back():
    out = f"stroke none\nfill '#4a4c4f'\nrectangle 0,0 {s(W)},{s(1)}\n"
    out += text(W / 2, 20, "EMT 140  REAR", 6.0, "#c8ccce", kerning=1.0)
    return out


def render(name, mvg, top, bottom):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "emt140")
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
    out = os.path.join(here, "..", "..", "assets", "emt140", name)
    with tempfile.TemporaryDirectory() as tmp:
        draw = os.path.join(tmp, "b.mvg")
        with open(draw, "w") as f:
            f.write(mvg)
        subprocess.run(["magick", "-size", size, "xc:none", "-draw", f"@{draw}", "-strip", out], check=True)


render("front.svg", front(), "#9a968d", "#8a867d")
render("back.svg", back(), "#2e3033", "#232527")
for name, lit in (("flip.png", False), ("flip_lit.png", True)):
    plate_c, ink = ("#e7c46a", "#2a2418") if lit else ("#2b2d30", "#c9cdcf")
    png(name, "22x14", f"fill '{plate_c}'\nstroke '#000000'\nstroke-width 1\nroundrectangle 0.5,0.5 21.5,13.5 3,3\n"
        f"fill none\nstroke '{ink}'\nstroke-width 1.4\npath 'M 6,9.5 A 5,4 0 1,1 15,9.5'\n"
        f"fill '{ink}'\nstroke none\npolygon 13,7.5 17.5,9 14.5,12.2\n")
