#!/usr/bin/env python3
"""The Behringer AUTOCOM PRO MDX1400's front panel, drawn in vector (ImageMagick's MVG) from its maker's front view
(behringer.com, the MDX1400's page): the brushed aluminium, the two channels' black fields (EXPANDER / GATE,
COMPRESSOR / LIMITER, ENHANCER) with COUPLE between them, the meters' windows with their scales, the power switch and
the maker's mark. Rendered at twice its size and wrapped in SVG files that GPUI draws at the screen's scale.

1U (lm_gui_plugins::rack_size(1, Full)): 760 x 70 logical pixels; the places in places.py (shared with
panels/mdx1400.rs). What moves (the knobs, the lit switches, the LEDs) is drawn live by the panel.

Run from this folder: python3 faceplate.py (writes ../../assets/mdx1400/).
"""

import base64
import math
import os
import subprocess
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import places as p  # noqa: E402

W, H, S = 760, 70, 2
SANS = "/System/Library/Fonts/Helvetica.ttc"
BOLD = "/System/Library/Fonts/Supplemental/Arial Bold.ttf"
WHITE = "#efefef"


def s(v):
    return v * S


def text(x, y, t, size, fill=WHITE, font=SANS, anchor="middle", kerning=0.0):
    t = t.replace("'", "\\'")
    return (f"push graphic-context\nfont '{font}'\nfont-size {s(size)}\nfill '{fill}'\nstroke none\n"
            f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n")


def at(center, angle, r):
    a = math.radians(angle)
    return center[0] + r * math.sin(a), center[1] - r * math.cos(a)


def front():
    out = "stroke none\n"
    for k in range(0, H * S, 4):
        out += f"stroke '#ffffff06'\nstroke-width 1\nline 0,{k} {s(W)},{k}\n"
    for y in (14.5, 56.5):
        for x in (12.0, 748.0):
            out += f"fill '#f4f4f4'\nstroke '#8a8c8e'\nstroke-width {s(0.4)}\nroundrectangle {s(x - 7)},{s(y - 4.5)} {s(x + 7)},{s(y + 4.5)} {s(4)},{s(4)}\n"
    out += text(4, 28, "AUTOCOM", 4.6, "#222222", font=BOLD, anchor="start")
    out += text(4, 33.5, "PRO", 4.6, "#222222", font=BOLD, anchor="start")
    for k, line in enumerate(["AUDIO INTERACTIVE", "DYNAMICS PROCESSOR", "MODEL MDX 1400"]):
        out += text(4, 39 + 4 * k, line, 2.4, "#222222", anchor="start")
    for x0, x1 in p.WINDOWS:
        out += f"fill '#141414'\nstroke '#000000'\nstroke-width {s(0.4)}\nroundrectangle {s(x0)},{s(p.LED_Y - 4)} {s(x1)},{s(p.LED_Y + 4)} {s(1)},{s(1)}\n"
    for n in (1, 2):
        leds = p.LEDS[n]
        out += text(leds["thr"][0] - 2, p.LED_Y - 5.5, "THRESHOLD", 2.2, "#333333", anchor="start")
        out += text(leds["thr"][0], p.LED_Y - 2.8, "−", 2.4) + text(leds["thr"][1], p.LED_Y - 2.8, "+", 2.4)
        for x, label in zip(leds["gr"], p.GR):
            out += text(x, p.LED_Y - 2.8, label, 2.0)
        for x, label in zip(leds["level"], p.LEVEL):
            out += text(x, p.LED_Y - 2.8, label, 2.0)
        out += text((leds["gr"][0] + leds["gr"][-1]) / 2, p.LED_Y - 5.5, "GAIN REDUCTION [dB]", 2.2, "#333333")
        out += text((leds["level"][0] + leds["level"][-1]) / 2, p.LED_Y - 5.5, "INPUT / OUTPUT LEVEL [dB]", 2.2, "#333333")
    for name, x0, x1 in p.SECTIONS:
        out += f"fill '#141414'\nstroke '#000000'\nstroke-width {s(0.4)}\nroundrectangle {s(x0)},{s(p.Y(120))} {s(x1)},{s(p.Y(318))} {s(1.5)},{s(1.5)}\n"
        if name:
            out += text((x0 + x1) / 2, p.Y(148), name, 2.8, font=BOLD)
    for key, x, marks, name in p.KNOBS:
        c = (x, p.KNOB_Y)
        out += f"fill none\nstroke '{WHITE}'\nstroke-width {s(0.3)}\nellipse {s(x)},{s(c[1])} {s(10)},{s(10)} 135,405\n"
        m = len(marks) - 1
        for k, mark in enumerate(marks):
            a = -135 + 270 * k / m
            (q, r), (u, v) = at(c, a, 10), at(c, a, 11.3)
            out += f"stroke '{WHITE}'\nstroke-width {s(0.3)}\nline {s(q)},{s(r)} {s(u)},{s(v)}\n"
            tx, ty = at(c, a, 13.6)
            out += text(tx, ty + 0.8, mark, 2.0)
        out += text(x, p.Y(300), name, 2.4, font=BOLD)
    for key, x, y, light, name in p.BUTTONS:
        out += text(x, y + 6.4 if y > p.KNOB_Y else y + 5.6, name, 2.1, font=BOLD)
    for n, key in ((1, "ioMeter1"), (2, "ioMeter2")):
        x = next(b[1] for b in p.BUTTONS if b[0] == key)
        out += f"fill none\nstroke '{WHITE}'\nstroke-width {s(0.4)}\nrectangle {s(x - 2.2)},{s(p.KNOB_Y - 2.2)} {s(x + 2.2)},{s(p.KNOB_Y + 2.2)}\n"
        out += text(x, p.KNOB_Y + 1.3, str(n), 3.2, font=BOLD)
    couple = next(b[1] for b in p.BUTTONS if b[0] == "couple")
    out += text(couple, p.KNOB_Y - 6, "DUAL MONO", 2.0) + text(couple, p.KNOB_Y - 1, "CH 1 MASTER", 2.0)
    x, y = p.POWER
    out += f"fill '#1a1a1a'\nstroke '#000000'\nstroke-width {s(0.5)}\nrectangle {s(x - 12)},{s(y - 14)} {s(x + 12)},{s(y + 14)}\n"
    out += f"fill '#2c2c2c'\nrectangle {s(x - 8)},{s(y - 10)} {s(x + 8)},{s(y + 10)}\n"
    out += text(x, 67, "POWER", 2.4, "#333333")
    out += f"fill none\nstroke '#2a2a2a'\nstroke-width {s(0.5)}\npolygon {s(718)},{s(52)} {s(730)},{s(30)} {s(742)},{s(52)}\n"
    out += text(730, 50, "BEHRINGER", 2.2, "#2a2a2a", font=BOLD)
    return out


def back():
    out = f"stroke none\nfill '#4a4c4f'\nrectangle 0,0 {s(W)},{s(1)}\n"
    out += text(W / 2, 16, "MDX1400  REAR", 6.0, "#c8ccce", kerning=1.0)
    return out


def render(name, mvg, top, bottom):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "mdx1400")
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
    out = os.path.join(here, "..", "..", "assets", "mdx1400", name)
    with tempfile.TemporaryDirectory() as tmp:
        draw = os.path.join(tmp, "b.mvg")
        with open(draw, "w") as f:
            f.write(mvg)
        subprocess.run(["magick", "-size", size, "xc:none", "-draw", f"@{draw}", "-strip", out], check=True)


render("front.svg", front(), "#d4d6d8", "#babcbe")
render("back.svg", back(), "#2e3033", "#232527")
for name, lit in (("flip.png", False), ("flip_lit.png", True)):
    plate_c, ink = ("#e7c46a", "#2a2418") if lit else ("#2b2d30", "#c9cdcf")
    png(name, "22x14", f"fill '{plate_c}'\nstroke '#000000'\nstroke-width 1\nroundrectangle 0.5,0.5 21.5,13.5 3,3\n"
        f"fill none\nstroke '{ink}'\nstroke-width 1.4\npath 'M 6,9.5 A 5,4 0 1,1 15,9.5'\n"
        f"fill '{ink}'\nstroke none\npolygon 13,7.5 17.5,9 14.5,12.2\n")
