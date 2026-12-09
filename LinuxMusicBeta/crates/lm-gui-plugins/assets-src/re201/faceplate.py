#!/usr/bin/env python3
"""The Roland RE-201 Space Echo's face (and a back for the way back), drawn in vector (ImageMagick's MVG) from a
photograph (Wikimedia Commons, public domain: "RE201 Face.JPG"): the brushed aluminium name band with SPACE ECHO
RE-201 and the Roland mark, the black face with its green fields, the VU, PEAK LEVEL, the three volume knobs, the
MODE SELECTOR's ring of positions (REPEAT 1-4, REVERB ECHO 5-11, REVERB ONLY), BASS, TREBLE, REVERB VOLUME, REPEAT
RATE, INTENSITY, ECHO VOLUME, the lamp and POWER, and the strip of jacks. Rendered at twice its size and wrapped in
SVG files that GPUI draws at the screen's scale.

The unit sits on a table; its face is drawn the size of a 4U rack panel (lm_gui_plugins::rack_size(4, Full)): 760 x
280 logical pixels. What moves (the knobs, the VU's needle, PEAK LEVEL) is drawn live by the panel (panels/re201.rs).

Run from this folder: python3 faceplate.py (writes ../../assets/re201/).
"""

import base64
import math
import os
import subprocess
import tempfile

W, H, S = 760, 280, 2
SANS = "/System/Library/Fonts/Helvetica.ttc"
BOLD = "/System/Library/Fonts/Supplemental/Arial Black.ttf"
INK = "#e9ece6"
GREEN = "#2f4a35"

KNOBS = {"bass": (436, 110), "treble": (508, 110), "reverb": (590, 110),
         "repeatRate": (436, 188), "intensity": (508, 188), "echo": (590, 188),
         "mic1": (50, 188), "mic2": (135, 188), "volume": (219, 188)}
MODE = (321, 142)
VU = (81, 59, 186, 117)
NAMES = {"bass": "BASS", "treble": "TREBLE", "reverb": "REVERB VOLUME", "repeatRate": "REPEAT RATE",
         "intensity": "INTENSITY", "echo": "ECHO VOLUME", "mic1": "MIC\\nVOLUME", "mic2": "MIC\\nVOLUME",
         "volume": "INSTRUMENT\\nVOLUME"}


def s(v):
    return v * S


def text(x, y, t, size, fill=INK, font=SANS, anchor="middle", kerning=0.0):
    out = ""
    for k, line in enumerate(t.split("\\n")):
        line = line.replace("'", "\\'")
        out += (f"push graphic-context\nfont '{font}'\nfont-size {s(size)}\nfill '{fill}'\nstroke none\n"
                f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y + k * size * 1.15)} '{line}'\npop graphic-context\n")
    return out


def at(center, angle, r):
    a = math.radians(angle)
    return center[0] + r * math.sin(a), center[1] - r * math.cos(a)


def ticks(center, r, n=11):
    out = f"stroke '{INK}'\nstroke-width {s(0.8)}\n"
    for k in range(n):
        a = -135.0 + 270.0 * k / (n - 1)
        (x0, y0), (x1, y1) = at(center, a, r), at(center, a, r + 4.0)
        out += f"line {s(x0)},{s(y0)} {s(x1)},{s(y1)}\n"
    return out


def jack(x, y, ring):
    out = f"fill '#c9ccce'\nstroke '#6c7072'\nstroke-width {s(0.5)}\ncircle {s(x)},{s(y)} {s(x + 10)},{s(y)}\n"
    out += f"fill none\nstroke '{ring}'\nstroke-width {s(1.6)}\ncircle {s(x)},{s(y)} {s(x + 8)},{s(y)}\n"
    out += f"fill '#111111'\nstroke none\ncircle {s(x)},{s(y)} {s(x + 4)},{s(y)}\n"
    return out


def front():
    out = "stroke none\n"
    # The name band, brushed
    out += f"fill '#c7cacb'\nrectangle 0,0 {s(W)},{s(48)}\n"
    for k in range(0, 48 * S, 2):
        out += f"stroke '#ffffff14'\nstroke-width 1\nline 0,{k} {s(W)},{k}\n"
    out += f"stroke none\nfill '#202020'\nrectangle 0,{s(48)} {s(W)},{s(50)}\n"
    out += text(41, 34, "SPACE ECHO", 15.0, "#1a1a1a", font=BOLD, anchor="start", kerning=0.6)
    out += text(160, 34, "RE-201", 11.0, "#1a1a1a", font=BOLD, anchor="start", kerning=0.6)
    out += f"fill none\nstroke '#1a1a1a'\nstroke-width {s(1.2)}\nroundrectangle {s(686)},{s(12)} {s(706)},{s(26)} {s(3)},{s(3)}\n"
    out += text(696, 38, "Roland", 6.0, "#1a1a1a")
    # The green fields: the mode selector's and the effect's
    out += f"stroke none\nfill '{GREEN}'\nroundrectangle {s(259)},{s(58)} {s(384)},{s(220)} {s(3)},{s(3)}\n"
    out += f"fill '{GREEN}'\nroundrectangle {s(392)},{s(58)} {s(758)},{s(220)} {s(3)},{s(3)}\n"
    out += f"fill '#1a1c1b'\nroundrectangle {s(396)},{s(62)} {s(744)},{s(140)} {s(2)},{s(2)}\n"
    # The VU's window
    x0, y0, x1, y1 = VU
    out += f"fill '#0d0d0e'\nstroke '#3c3e40'\nstroke-width {s(0.8)}\nrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)}\n"
    out += text(50, 98, "PEAK\\nLEVEL", 4.2)
    # The knobs' ticks and names
    for key, c in KNOBS.items():
        out += ticks(c, 24.0)
        out += text(c[0], c[1] - (40.0 if "\\n" in NAMES[key] else 33.0), NAMES[key], 5.0)
    out += text(KNOBS["echo"][0] - 22, 222, "STRAIGHT", 3.4) + text(KNOBS["echo"][0] + 22, 222, "ECHO", 3.4)
    # The MODE SELECTOR's ring
    out += text(MODE[0], 74, "MODE  SELECTOR", 6.0, kerning=0.4)
    out += f"fill none\nstroke '{INK}'\nstroke-width {s(1.0)}\n"
    for k in range(12):
        a = -135.0 + 270.0 * k / 11
        x, y = at(MODE, a, 44.0)
        out += text(x, y + 2.5, "" if k == 11 else str(k + 1), 7.0)
    out += text(MODE[0], MODE[1] + 52, "REVERB\\nONLY", 5.0)
    x, y = at(MODE, -110.0, 56.0)
    out += text(x - 4, y + 10, "REPEAT", 4.2) + text(MODE[0] + 40, MODE[1] + 64, "REVERB ECHO", 4.2)
    # POWER, its lamp
    out += text(722, 160, "POWER", 5.0) + text(708, 176, "ON", 3.6) + text(708, 206, "OFF", 3.6)
    out += f"fill '#b8bcbe'\nstroke '#5b5f61'\nstroke-width {s(0.6)}\ncircle {s(722)},{s(191)} {s(729)},{s(191)}\n"
    out += f"fill '#e6e8e9'\nstroke none\nrectangle {s(720.5)},{s(178)} {s(723.5)},{s(191)}\n"
    out += f"fill '#c82018'\nstroke '#401010'\nstroke-width {s(0.6)}\ncircle {s(661)},{s(188)} {s(666)},{s(188)}\n"
    # The strip of jacks
    out += f"fill '#c3c6c7'\nstroke none\nrectangle 0,{s(226)} {s(W)},{s(H)}\n"
    for k in range(0, (H - 226) * S, 2):
        out += f"stroke '#ffffff12'\nstroke-width 1\nline 0,{s(226) + k} {s(W)},{s(226) + k}\n"
    for label, x, ring in (("MIC", 50, "#9aa0a2"), ("MIC", 134, "#9aa0a2"), ("INSTRUMENT", 218, "#9aa0a2"),
                           ("FROM P.A.", 383, "#2e8b57"), ("OUT PUT", 587, "#c8251c"), ("FOOT SW", 658, "#9aa0a2")):
        out += f"fill none\nstroke '#4a4d4f'\nstroke-width {s(0.6)}\nroundrectangle {s(x - 34)},{s(232)} {s(x + 34)},{s(276)} {s(2)},{s(2)}\n"
        out += text(x, 241, label, 4.4, "#202020") + jack(x, 258, ring)
    out += text(258, 270, "ECHO      NORMAL", 3.4, "#202020") + text(548, 247, "H   M   L", 4.0, "#202020")
    out += text(694, 260, "ECHO CANCEL", 3.6, "#202020", anchor="start")
    return out


def back():
    out = f"stroke none\nfill '#4a4c4f'\nrectangle 0,0 {s(W)},{s(1)}\n"
    out += text(W / 2, 30, "RE-201  REAR", 7.0, "#c8ccce", kerning=1.0)
    return out


def render(name, mvg, top, bottom):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "re201")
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
    out = os.path.join(here, "..", "..", "assets", "re201", name)
    with tempfile.TemporaryDirectory() as tmp:
        draw = os.path.join(tmp, "b.mvg")
        with open(draw, "w") as f:
            f.write(mvg)
        subprocess.run(["magick", "-size", size, "xc:none", "-draw", f"@{draw}", "-strip", out], check=True)


render("front.svg", front(), "#1d1f1e", "#151716")
render("back.svg", back(), "#2e3033", "#232527")
for name, lit in (("flip.png", False), ("flip_lit.png", True)):
    plate, ink = ("#e7c46a", "#2a2418") if lit else ("#2b2d30", "#c9cdcf")
    png(name, "22x14", f"fill '{plate}'\nstroke '#000000'\nstroke-width 1\nroundrectangle 0.5,0.5 21.5,13.5 3,3\n"
        f"fill none\nstroke '{ink}'\nstroke-width 1.4\npath 'M 6,9.5 A 5,4 0 1,1 15,9.5'\n"
        f"fill '{ink}'\nstroke none\npolygon 13,7.5 17.5,9 14.5,12.2\n")
