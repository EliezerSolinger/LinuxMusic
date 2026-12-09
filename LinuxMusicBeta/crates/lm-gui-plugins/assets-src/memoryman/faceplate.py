#!/usr/bin/env python3
"""The Electro-Harmonix Deluxe Memory Man's face, drawn in vector (ImageMagick's MVG) from a photograph (Wikimedia
Commons, CC BY-SA 4.0: "Deluxe Memory Man.jpg"): the brushed aluminium, the black field under its diagonal, "Echo/
Chorus/Vibrato" along it in red, DELUXE in its red box, the MEMORY MAN lettering, the maker's name; the knobs' red
scales, Power and OverLoad, the labels of the jacks along the top. Rendered at twice its size and wrapped in SVG
files that GPUI draws at the screen's scale.

Drawn the size of a half-width 4U rack panel (lm_gui_plugins::rack_size(4, Half)): 380 x 280 logical pixels. The
knobs, the LEDs, the switch and the footswitch are drawn live by the panel (panels/memoryman.rs).

Run from this folder: python3 faceplate.py (writes ../../assets/memoryman/).
"""

import base64
import math
import os
import subprocess
import tempfile

W, H, S = 380, 280, 2
SANS = "/System/Library/Fonts/Helvetica.ttc"
BOLD = "/System/Library/Fonts/Supplemental/Arial Black.ttf"
ROUND = "/System/Library/Fonts/Supplemental/Futura.ttc"
SERIF = "/System/Library/Fonts/Supplemental/Times New Roman.ttf"
RED = "#c8301f"
INK = "#1b1b1b"
CREAM = "#e9e2cf"

KNOBS = {"level": (240, 66), "blend": (330, 64), "feedback": (327, 142), "delay": (327, 216), "depth": (236, 216)}
NAMES = {"level": "Level", "blend": "Blend", "feedback": "Feedback", "delay": "Delay", "depth": "Chorus-Vibrato"}


def s(v):
    return v * S


def text(x, y, t, size, fill=INK, font=SANS, anchor="middle", kerning=0.0, rotate=0.0):
    t = t.replace("'", "\\'")
    return (f"push graphic-context\ntranslate {s(x)},{s(y)}\nrotate {rotate}\nfont '{font}'\nfont-size {s(size)}\n"
            f"fill '{fill}'\nstroke none\ntext-anchor {anchor}\nkerning {s(kerning)}\ntext 0,0 '{t}'\npop graphic-context\n")


def at(center, angle, r):
    a = math.radians(angle)
    return center[0] + r * math.sin(a), center[1] - r * math.cos(a)


def scale(center, color):
    out = f"fill none\nstroke '{color}'\nstroke-width {s(0.8)}\nellipse {s(center[0])},{s(center[1])} {s(28)},{s(28)} 135,405\n"
    for k in range(11):
        (a, b), (c, d) = at(center, -135 + 27 * k, 28), at(center, -135 + 27 * k, 32)
        out += f"line {s(a)},{s(b)} {s(c)},{s(d)}\n"
    return out


def front():
    out = "stroke none\n"
    for k in range(0, H * S, 4):
        out += f"stroke '#ffffff05'\nstroke-width 1\nline 0,{k} {s(W)},{k}\n"
    # The black field under the diagonal
    out += f"stroke none\nfill '#121212'\npath 'M {s(14)},{s(28)} L {s(282)},{s(196)} L {s(282)},{s(266)} L {s(14)},{s(266)} Z'\n"
    out += text(146, 84, "Echo/Chorus/Vibrato", 11.0, RED, font=BOLD, kerning=0.2, rotate=32.0)
    out += f"fill '{CREAM}'\nrectangle {s(26)},{s(128)} {s(112)},{s(154)}\n"
    out += text(69, 150, "DELUXE", 21.0, RED, font=BOLD, kerning=-0.4)
    out += text(108, 196, "MEMORY", 32.0, CREAM, font=ROUND, kerning=0.6)
    out += text(132, 232, "MAN", 32.0, CREAM, font=ROUND, kerning=2.0)
    out += text(90, 258, "electro-harmonix", 13.0, CREAM, font=SERIF)
    out += text(140, 258, "MADE IN U.S.A.", 4.6, CREAM, font=BOLD, anchor="start")
    # The top: the jacks' and the switch's names
    for x, name in ((63, "Power"), (140, "Echo Out"), (200, "Direct Out"), (262, "Input"), (330, "Chorus-Vibrato")):
        out += text(x, 14, name, 6.0, INK, kerning=0.2)
    # The knobs' scales and names
    for key, c in KNOBS.items():
        out += scale(c, CREAM if key == "depth" else RED)
        out += text(c[0], c[1] + 38, NAMES[key], 7.0, CREAM if key == "depth" else RED)
    out += text(238, 132, "OverLoad", 6.6, RED)
    return out


def back():
    out = f"stroke none\nfill '#4a4c4f'\nrectangle 0,0 {s(W)},{s(1)}\n"
    out += text(W / 2, 26, "MEMORY MAN  BACK", 7.0, "#c8ccce", kerning=1.0)
    return out


def render(name, mvg, top, bottom):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "memoryman")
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
    out = os.path.join(here, "..", "..", "assets", "memoryman", name)
    with tempfile.TemporaryDirectory() as tmp:
        draw = os.path.join(tmp, "b.mvg")
        with open(draw, "w") as f:
            f.write(mvg)
        subprocess.run(["magick", "-size", size, "xc:none", "-draw", f"@{draw}", "-strip", out], check=True)


render("front.svg", front(), "#cfc8b4", "#bdb6a2")
render("back.svg", back(), "#2e3033", "#232527")
for name, lit in (("flip.png", False), ("flip_lit.png", True)):
    plate_c, ink = ("#e7c46a", "#2a2418") if lit else ("#2b2d30", "#c9cdcf")
    png(name, "22x14", f"fill '{plate_c}'\nstroke '#000000'\nstroke-width 1\nroundrectangle 0.5,0.5 21.5,13.5 3,3\n"
        f"fill none\nstroke '{ink}'\nstroke-width 1.4\npath 'M 6,9.5 A 5,4 0 1,1 15,9.5'\n"
        f"fill '{ink}'\nstroke none\npolygon 13,7.5 17.5,9 14.5,12.2\n")
