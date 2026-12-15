#!/usr/bin/env python3
"""The Neve 1073's and 1084's front panels (and a back for the program's choices), drawn in vector (ImageMagick's
MVG) from the manufacturer's own drawings: the recall sheets of the "1073 & 1084 User Manual", issue 5, AMS Neve
(archive.org, "neve_Neve_1073_1084_User_Manual_Issue5", pages 10 and 12, "1073 - Vertical Module" and
"1084 - Vertical Module"), and the 1073N manual, issue 1.4 (ams-neve.com, recall sheets of the vertical and the
horizontal module) for the module's size (45 x 222 mm) and for how the horizontal module is laid out. I MEASURED
those drawings: where each knob sits along the module, the dots of each ring (every 15 degrees, the labelled ones
every 30), the engraved legends and the symbols, the EQL / PHASE (and Hi-Q) push buttons, the filters' steps. No
photograph is used or traced and no logo artwork is drawn (the maker's name is engraved text only). The colours are
not in the drawings (they are line art): the black grey plate, the grey fluted EQ knobs, the blue high-pass wing and the
coloured rings are from the reviews' descriptions of the unit (the inner knobs grey, the high-pass blue); which ring is
red and which blue, and the red gain wing, are not confirmed by a free photograph (see docs/analogicos.md).

The rack unit is the HORIZONTAL module (the manuals' second recall sheet: the module laid on its side, its knobs
and legends upright): 222 x 45 mm as a Half-width 1U panel, 380 x 70 logical pixels. The knobs are drawn at 1.5 px/mm
(the panel's height), the distances along the module at 1.64 px/mm (the width left over), so the legends of
neighbouring rings do not touch. What moves (the gain knobs, the rings, the wings, the buttons) is drawn live by
panels/neve1073.rs; the places here are shared with it.

Run from this folder: python3 faceplate.py (writes ../../assets/neve1073/ and ../../assets/neve1084/).
"""

import base64
import math
import os
import random
import subprocess
import tempfile

W, H, S = 380, 70, 4
SANS = "/System/Library/Fonts/Helvetica.ttc"
INK = "#f4f2ec"
CY = 35.0
R = 20.0  # the dots' ring, 13.5 mm on the sheets


def s(v):
    return v * S


def text(x, y, t, size=3.4, fill=INK, anchor="middle", kerning=0.0, bold=True):
    t = t.replace("'", "\\'")
    size *= 1.1  # the legends are a tenth larger and bolder than the first drawing
    weight = f"stroke '{fill}'\nstroke-width {s(0.16)}" if bold else "stroke none"
    return (
        f"push graphic-context\nfont '{SANS}'\nfont-size {s(size)}\nfill '{fill}'\n{weight}\n"
        f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n"
    )


def at(c, angle, r):
    a = math.radians(angle)
    return c[0] + r * math.sin(a), c[1] - r * math.cos(a)


def dot(c, angle, r=R):
    x, y = at(c, angle, r)
    return f"fill '{INK}'\nstroke none\ncircle {s(x)},{s(y)} {s(x + 0.95)},{s(y)}\n"


def label(c, angle, t, r=R + 2.4, size=3.4, bold=False):
    """A legend beside the dot at `angle`: to its side, above or below as the sheets put it"""
    x, y = at(c, angle, r)
    sin, cos = math.sin(math.radians(angle)), math.cos(math.radians(angle))
    anchor = "start" if sin > 0.35 else "end" if sin < -0.35 else "middle"
    return text(x, y + size * (0.36 - 0.5 * cos), t, size, anchor=anchor)


def glyph(kind, x, y):
    ink = f"fill none\nstroke '{INK}'\nstroke-width {s(0.5)}\n"
    if kind == "hf":
        return ink + f"line {s(x - 4)},{s(y)} {s(x)},{s(y)}\nline {s(x)},{s(y)} {s(x + 4)},{s(y - 2.2)}\nline {s(x)},{s(y)} {s(x + 4)},{s(y + 2.2)}\n"
    if kind == "lf":
        return ink + f"line {s(x + 4)},{s(y)} {s(x)},{s(y)}\nline {s(x)},{s(y)} {s(x - 4)},{s(y - 2.2)}\nline {s(x)},{s(y)} {s(x - 4)},{s(y + 2.2)}\n"
    if kind == "mid":
        return ink + f"line {s(x - 4.5)},{s(y)} {s(x + 4.5)},{s(y)}\nellipse {s(x)},{s(y)} {s(2.3)},{s(1.5)} 0,360\n"
    if kind == "hpf":
        return ink + f"polyline {s(x - 4)},{s(y + 2)} {s(x - 1.5)},{s(y - 2)} {s(x + 4)},{s(y - 2)}\n"
    return ink + f"polyline {s(x - 4)},{s(y - 2)} {s(x + 1.5)},{s(y - 2)} {s(x + 4)},{s(y + 2)}\n"


def screw(x, y, r=2.6):
    """A black recessed cross-head screw"""
    out = f"fill '#0b0b0c'\nstroke none\ncircle {s(x)},{s(y)} {s(x + r + 0.5)},{s(y)}\n"
    out += f"fill '#151515'\nstroke '#2c2d2f'\nstroke-width {s(0.25)}\ncircle {s(x)},{s(y)} {s(x + r)},{s(y)}\n"
    out += f"fill none\nstroke '#050505'\nstroke-width {s(0.55)}\nline {s(x - 1.3)},{s(y)} {s(x + 1.3)},{s(y)}\nline {s(x)},{s(y - 1.3)} {s(x)},{s(y + 1.3)}\n"
    return out


def thumbscrew(x, y):
    """The 1084's silver knurled module lock"""
    out = f"fill '#050505'\nstroke none\ncircle {s(x + 0.3)},{s(y + 0.6)} {s(x + 0.3 + 3.9)},{s(y + 0.6)}\n"
    out += f"fill '#8d9092'\nstroke none\ncircle {s(x)},{s(y)} {s(x + 3.6)},{s(y)}\n"
    out += f"fill '#c9cbcc'\ncircle {s(x - 0.5)},{s(y - 0.6)} {s(x - 0.5 + 2.9)},{s(y - 0.6)}\n"
    out += f"fill none\nstroke '#6e7173'\nstroke-width {s(0.25)}\n"
    for k in range(-2, 3):
        out += f"line {s(x - 2.6)},{s(y + k * 1.1)} {s(x + 2.6)},{s(y + k * 1.1)}\n"
    return out


def gain_ring(cx):
    c = (cx, CY)
    out = ""
    # the mic stops (5 dB: +20 at 165 degrees clockwise to +80 at the top, with OFF at 270) and the line stops
    for a in [165, 180, 195, 210, 225, 240, 255, 270, 285, 300, 315, 330, 345, 0, 45, 60, 75, 90, 105, 120, 135, 150]:
        out += dot(c, a)
    for a, t in [(0, "-80"), (330, "-70"), (300, "-60"), (255, "-50"), (225, "-40"), (195, "-30"), (165, "-20")]:
        out += label(c, a, t)
    out += label(c, 270, "OFF")
    for a, t in [(45, "-20"), (75, "-10"), (105, "0"), (135, "+10"), (150, "OFF")]:
        out += label(c, a, t)
    out += text(cx, CY - R - 9.0, "dB") + text(cx - 21.5, CY + 21.5, "MIC", anchor="end") + text(cx + 14.0, CY - 21.0, "LINE", anchor="start")
    return out


def eq_ring(cx, kind):
    c = (cx, CY)
    out = ""
    for k in range(17):
        out += dot(c, 60 + 15 * k)
    out += text(*at(c, 304, R + 4.0), "+", 4.6) + text(*at(c, 56, R + 4.0), "-", 4.6)
    steps = {
        "low": [(120, "35"), (150, "60"), (210, "220")],
        "mid": [(120, "0.36"), (150, "0.7"), (210, "3.2"), (240, "4.8"), (270, "7.2")],
        "hf84": [(120, "16"), (150, "12")],
        "hf73": [],
    }[kind]
    for a, t in steps:
        out += label(c, a, t)
    if kind in ("low", "mid", "hf84"):
        out += label(c, 90, "OFF", size=3.0)
    # the zero at the bottom, and the bottom frequency under it
    out += text(cx, CY + R + 5.4, "0", 3.0)
    if kind != "hf73":
        bottom = {"low": "110", "mid": "1.6", "hf84": "10"}[kind]
        out += text(cx, CY + R + 9.0, bottom, 3.4)
    unit = {"low": "Hz", "mid": "KHz", "hf84": "KHz", "hf73": ""}[kind]
    if unit:
        out += text(cx - 28.0, CY + 27.5, unit, 4.2, anchor="middle")
    sym = {"low": "lf", "mid": "mid", "hf84": "hf", "hf73": "hf"}[kind]
    out += glyph(sym, cx + 28.0, CY + 20.0)
    return out


def hpf1073(cx):
    c = (cx, CY)
    out = ""
    for a, t in [(90, "OFF"), (120, "50"), (150, "80"), (180, "160"), (210, "300")]:
        out += dot(c, a) + label(c, a, t, r=R + 2.4 + (2.4 if a == 180 else 0), size=3.0 if t == "OFF" else 3.4)
    out += text(cx - 28.0, CY + 27.5, "Hz", 4.2) + glyph("hpf", cx + 28.0, CY + 20.0)
    return out


def stacked(x, y, t, size=3.0):
    """A value written one digit above the other (the 1084's two highest high-pass steps)"""
    pitch = size * 1.05
    out = ""
    for k, ch in enumerate(t):
        out += text(x, y + (k - (len(t) - 1) / 2.0) * pitch + size * 0.36, ch, size)
    return out


def filters1084(cx):
    c = (cx, CY)
    out = ""
    for a, t in [(210, "45"), (240, "70"), (150, "18"), (120, "14"), (90, "10"), (60, "8"), (30, "6")]:
        out += dot(c, a) + label(c, a, t)
    for a, t in [(270, "160"), (300, "360")]:
        out += dot(c, a)
        x, y = at(c, a, R + 2.4)
        out += stacked(x - 1.6, y, t)
    out += dot(c, 180) + label(c, 180, "OFF", r=R + 4.8)
    # the Hz legend and the high-pass symbol upper left, the low-pass symbol and KHz upper right, above the ring
    out += text(cx - 25.0, CY - 27.0, "Hz", 4.2, anchor="middle") + glyph("hpf", cx - 14.0, CY - 28.0)
    out += glyph("lpf", cx + 14.0, CY - 28.0) + text(cx + 25.0, CY - 27.0, "KHz", 4.2, anchor="middle")
    return out


def button_plate(x, y, w, h, t, size=3.2, rotate=False):
    """A cream push button with black legend; `rotate` turns the legend a quarter turn (as the 1084's are)"""
    out = f"fill '#2a2a28'\nstroke none\nroundrectangle {s(x - w / 2 - 0.3)},{s(y - h / 2 - 0.2)} {s(x + w / 2 + 0.5)},{s(y + h / 2 + 0.6)} {s(0.9)},{s(0.9)}\n"
    out += f"fill '#ece7d6'\nstroke '#b9b3a0'\nstroke-width {s(0.3)}\nroundrectangle {s(x - w / 2)},{s(y - h / 2)} {s(x + w / 2)},{s(y + h / 2)} {s(0.8)},{s(0.8)}\n"
    out += f"fill '#f6f2e4'\nstroke none\nrectangle {s(x - w / 2 + 0.9)},{s(y - h / 2 + 0.4)} {s(x + w / 2 - 0.9)},{s(y - h / 2 + 1.0)}\n"
    lines = t.split("\n")
    if rotate:
        out += f"push graphic-context\ntranslate {s(x)},{s(y)}\nrotate 90\n" + text(0, size * 0.36, t, size, fill="#111111", kerning=0.25) + "pop graphic-context\n"
    else:
        for k, line in enumerate(lines):
            dy = (k - (len(lines) - 1) / 2.0) * size * 1.15
            out += text(x, y + dy + size * 0.36, line, size, fill="#111111", kerning=0.1)
    return out


def phase_symbol(x, y, r=3.6):
    """The phase symbol (a circle with a diagonal bar, as engraved on the 1073N's button) drawn as vector"""
    d = r * 1.45 * 0.7071
    return (f"fill none\nstroke '#111111'\nstroke-width {s(0.75)}\ncircle {s(x)},{s(y)} {s(x + r)},{s(y)}\n"
            f"stroke-linecap round\nline {s(x - d)},{s(y + d)} {s(x + d)},{s(y - d)}\nstroke none\n")


def hammer():
    """The paint's faint grain (little: the panels are smooth)"""
    rng = random.Random(1073)
    out = "stroke none\n"
    for _ in range(260):
        x, y = rng.uniform(0, W), rng.uniform(0, H)
        r = rng.uniform(0.4, 1.2)
        tone = rng.choice(["#ffffff05", "#00000006", "#ffffff03"])
        out += f"fill '{tone}'\ncircle {s(x)},{s(y)} {s(x + r)},{s(y)}\n"
    return out


EAR = 8.0
X73 = dict(gain=59.5, hf=118.7, mid=175.3, low=232.7, hpf=290.7, strip=331.0, flip=361.0)
X84 = dict(gain=60.0, hf=120.0, hiq=151.5, mid=182.0, low=237.0, hpf=295.0, strip=334.0, flip=353.0)


def plate(x0, x1, tray="#0d0f12"):
    out = hammer()
    # the rack's tray at both ends and the module's plate between (the horizontal module: 222 x 45 mm)
    out += f"fill '{tray}'\nstroke none\nrectangle 0,0 {s(x0)},{s(H)}\nrectangle {s(x1)},0 {s(W)},{s(H)}\n"
    out += f"fill '#ffffff22'\nrectangle {s(x0)},0 {s(x1)},{s(0.8)}\nfill '#00000040'\nrectangle {s(x0)},{s(H - 1.0)} {s(x1)},{s(H)}\n"
    out += f"fill '#ffffff18'\nrectangle {s(x0)},0 {s(x0 + 0.7)},{s(H)}\nrectangle {s(x1 - 0.7)},0 {s(x1)},{s(H)}\n"
    for x in (x0 + 7.0, x1 - 7.0):
        for y in (11.0, 59.0):
            out += screw(x, y)
    return out


def low_latency_legend(x):
    """The LOW LATENCY lever's engraved legend (the live lever is panels/neve1073.rs's: its centre x, top y 3)"""
    return text(x, 22.0, "LOW", 3.0, kerning=0.2) + text(x, 25.4, "LAT", 3.0, kerning=0.2)


def front73():
    X = X73
    out = plate(EAR, W - EAR)
    out += gain_ring(X["gain"]) + eq_ring(X["hf"], "hf73") + eq_ring(X["mid"], "mid") + eq_ring(X["low"], "low")
    out += hpf1073(X["hpf"])
    out += button_plate(X["strip"], CY + 10.5, 13.0, 21.0, "EQL") + button_plate(X["strip"], CY - 10.5, 13.0, 21.0, "") + phase_symbol(X["strip"], CY - 10.5)
    out += low_latency_legend(346.0)
    return out


def front84():
    X = X84
    out = plate(EAR, W - EAR, "#16293a")
    out += gain_ring(X["gain"]) + eq_ring(X["hf"], "hf84") + eq_ring(X["mid"], "mid") + eq_ring(X["low"], "low")
    out += filters1084(X["hpf"])
    out += button_plate(X["hiq"], 27.0, 6.0, 9.0, "Hi\nQ", 2.2)
    out += button_plate(X["strip"], CY + 10.5, 13.0, 21.0, "EQL", 3.4, rotate=True)
    out += button_plate(X["strip"], CY - 10.5, 13.0, 21.0, "PHASE", 3.0, rotate=True)
    out += thumbscrew(W - 10.0, CY)
    out += low_latency_legend(349.0)
    return out


def back():
    out = f"stroke none\nfill '#4a4c4f'\nrectangle 0,0 {s(W)},{s(1)}\nfill '#101112'\nrectangle 0,{s(H - 1)} {s(W)},{s(H)}\n"
    for xy in [(15, 11), (15, 59), (W - 15, 11), (W - 15, 59)]:
        out += screw(*xy)
    return out


def render(folder, name, mvg, top, bottom):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", folder)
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
        if os.environ.get("NEVE_PREVIEW"):
            subprocess.run(["cp", png, os.path.join(os.environ["NEVE_PREVIEW"], f"{folder}-{name}.png")], check=True)
        data = base64.b64encode(open(png, "rb").read()).decode()
    svg = (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}">'
        f'<image width="{W}" height="{H}" href="data:image/png;base64,{data}"/></svg>\n'
    )
    with open(os.path.join(out_dir, name), "w") as f:
        f.write(svg)


def flip_button(folder, name, lit):
    here = os.path.dirname(os.path.abspath(__file__))
    out = os.path.join(here, "..", "..", "assets", folder, name)
    plate_c, ink = ("#e7c46a", "#2a2418") if lit else ("#2b2d30", "#c9cdcf")
    mvg = (
        f"fill '{plate_c}'\nstroke '#000000'\nstroke-width 1\nroundrectangle 0.5,0.5 21.5,13.5 3,3\n"
        f"fill none\nstroke '{ink}'\nstroke-width 1.4\npath 'M 6,9.5 A 5,4 0 1,1 15,9.5'\n"
        f"fill '{ink}'\nstroke none\npolygon 13,7.5 17.5,9 14.5,12.2\n"
    )
    with tempfile.TemporaryDirectory() as tmp:
        draw = os.path.join(tmp, "b.mvg")
        with open(draw, "w") as f:
            f.write(mvg)
        subprocess.run(["magick", "-size", "22x14", "xc:none", "-draw", f"@{draw}", "-strip", out], check=True)


for folder, front, top, bottom in (
    ("neve1073", front73, "#1d2127", "#15191f"),
    ("neve1084", front84, "#284a60", "#1c3345"),
):
    render(folder, "front.svg", front(), top, bottom)
    render(folder, "back.svg", back(), "#2e3033", "#232527")
    if folder == "neve1073":
        # the 1084's panel turns with the same buttons (panels/neve1084.rs uses these)
        flip_button(folder, "flip.png", False)
        flip_button(folder, "flip_lit.png", True)
