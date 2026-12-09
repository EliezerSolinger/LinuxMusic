#!/usr/bin/env python3
"""The Behringer ULTRAVOICE VX2000's front panel, drawn in vector (ImageMagick's MVG) from its maker's front view
(behringer.com, the VX2000's page): the brushed aluminium, the black section fields with their white legends and
scales, the meters' windows, the power switch, the maker's mark. Rendered at twice its size and wrapped in SVG files
that GPUI draws at the screen's scale.

1U (lm_gui_plugins::rack_size(1, Full)): 760 x 70 logical pixels. The places are the photograph's (1918 pixels wide:
times 0.3963 across, 0.3804 down) and are shared with panels/vx2000.rs. What moves (the knobs, the lit switches, the
LEDs) is drawn live by the panel.

Run from this folder: python3 faceplate.py (writes ../../assets/vx2000/).
"""

import base64
import math
import os
import subprocess
import tempfile

W, H, S = 760, 70, 2
SANS = "/System/Library/Fonts/Helvetica.ttc"
BOLD = "/System/Library/Fonts/Supplemental/Arial Bold.ttf"
WHITE = "#f2f2f2"
KX, KY = 0.3963, 0.3804


def px(x):
    return x * KX


def py(y):
    return y * KY


def s(v):
    return v * S


def text(x, y, t, size, fill=WHITE, font=SANS, anchor="middle", kerning=0.0):
    t = t.replace("'", "\\'")
    return (f"push graphic-context\nfont '{font}'\nfont-size {s(size)}\nfill '{fill}'\nstroke none\n"
            f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n")


def at(center, angle, r):
    a = math.radians(angle)
    return center[0] + r * math.sin(a), center[1] - r * math.cos(a)


KNOBS = [
    ("GAIN", 196, ["10", "18", "23", "28", "32", "40", "60"]),
    ("FREQUENCY", 272, ["15", "20", "65", "120", "270", "380"]),
    ("THRESHOLD", 387, ["-40", "30", "-20", "-10", "0", "+5", "+10"]),
    ("DEPTH", 462, ["0", "", "MED", "", "MAX"]),
    ("DRIVE", 583, ["COLD", "", "WARM", "", "HOT"]),
    ("TUNING", 653, ["800", "1k", "1k5", "2k2", "6k1", "8k2"]),
    ("THRESHOLD", 777, ["-25", "20", "-15", "-5", "0", "+5", "+10"]),
    ("RELEASE", 874, ["FAST", "", "MED", "", "SLOW"]),
    ("OUTPUT", 947, ["0", "+3", "+6", "+10", "+13", "+16", "+20"]),
    ("ENHANCER", 1018, ["NORM", "", "MED", "", "BRIGHT"]),
    ("TUNING", 1137, ["130", "220", "330", "460", "600", "720"]),
    ("WARMTH", 1212, ["-12", "-6", "-3", "0", "+2", "+5", "+8"]),
    ("PRESENCE", 1280, ["-12", "-6", "-3", "0", "+2", "+5", "+8"]),
    ("BREATH", 1350, ["-8", "-4", "-2", "0", "+2", "+4", "+8"]),
    ("THRESHOLD", 1475, ["-20", "15", "-12", "-10", "-5", "0", "5"]),
    ("CUT FREQ", 1542, ["2k7", "3k1", "4k6", "6k2", "8k6", "10k", "12k"]),
    ("MASTER FADER", 1667, ["-∞", "-20", "-5", "0", "+3", "+6", "+10"]),
]
BUTTONS = [("+48V", 145, 90), ("LINE", 145, 156), ("Ø INV", 322, 88), ("LO CUT", 322, 155), ("GATE", 512, 88),
           ("IN / OUT", 512, 155), ("FULL BW", 708, 88), ("IN / OUT", 708, 155), ("FAST", 828, 88),
           ("HARD RATIO", 828, 155), ("IN / OUT", 1068, 155), ("ABSENCE", 1405, 88), ("IN / OUT", 1405, 155),
           ("IN / OUT", 1593, 155)]
SECTIONS = [("DISCRETE  VINTAGE  INPUT", 121, 346), ("EXPANDER", 352, 538), ("TUBE  EMULATION", 543, 733),
            ("OPTO  COMPRESSOR", 737, 1083), ("VOICE-OPTIMIZED  EQ", 1088, 1428), ("OPTO  DE-ESSER", 1433, 1620),
            ("", 1625, 1710)]
LED_LABELS = [("SIG", 188), ("CLIP", 216), ("-30", 409), ("-20", 428), ("-10", 446), ("-5", 464), ("SIG", 573),
              ("CLIP", 604), ("-24", 929), ("-18", 947), ("-12", 965), ("-9", 983), ("-6", 1002), ("-3", 1020),
              ("ACTIVE", 1474), ("-10", 1579), ("-5", 1597), ("0", 1614), ("+5", 1631), ("+10", 1649), ("+15", 1666)]


def front():
    out = "stroke none\n"
    for k in range(0, H * S, 4):
        out += f"stroke '#ffffff06'\nstroke-width 1\nline 0,{k} {s(W)},{k}\n"
    for y in (14.5, 56.5):
        for x in (px(48), px(1876)):
            out += f"fill '#f4f4f4'\nstroke '#8a8c8e'\nstroke-width {s(0.4)}\nroundrectangle {s(x - 8)},{s(y - 4.5)} {s(x + 8)},{s(y + 4.5)} {s(4)},{s(4)}\n"
    out += text(px(14), py(84), "ULTRAVOICE", 4.2, "#2a2a2a", font=BOLD, anchor="start")
    out += text(px(14), py(100), "HIGH-PERFORMANCE", 2.0, "#2a2a2a", anchor="start")
    out += text(px(14), py(108), "VOICE PROCESSOR", 2.0, "#2a2a2a", anchor="start")
    out += text(px(14), py(116), "MODEL VX2000", 2.0, "#2a2a2a", anchor="start")
    out += text(px(890), py(20), "GAIN REDUCTION (dB)", 2.6, "#3a3a3a") + text(px(1620), py(20), "OUTPUT LEVEL (dB)", 2.6, "#3a3a3a")
    out += text(px(410), py(20), "GAIN REDUCTION (dB)", 2.6, "#3a3a3a")
    for name, x0, x1 in SECTIONS:
        out += f"fill '#121212'\nstroke '#000000'\nstroke-width {s(0.4)}\nroundrectangle {s(px(x0))},{s(py(28))} {s(px(x1))},{s(py(56))} {s(1.5)},{s(1.5)}\n"
        out += f"fill '#121212'\nroundrectangle {s(px(x0))},{s(py(62))} {s(px(x1))},{s(py(178))} {s(1.5)},{s(1.5)}\n"
        if name:
            out += text(px((x0 + x1) / 2), py(76), name, 3.4, font=BOLD, kerning=0.2)
    for label, x in LED_LABELS:
        out += text(px(x), py(34), label, 2.2)
    for name, x, marks in KNOBS:
        c = (px(x), py(119))
        out += f"fill none\nstroke '{WHITE}'\nstroke-width {s(0.35)}\nellipse {s(c[0])},{s(c[1])} {s(11)},{s(11)} 135,405\n"
        n = len(marks) - 1
        for k, m in enumerate(marks):
            a = -135 + 270 * k / n
            (p, q), (u, v) = at(c, a, 11), at(c, a, 12.5)
            out += f"stroke '{WHITE}'\nstroke-width {s(0.35)}\nline {s(p)},{s(q)} {s(u)},{s(v)}\n"
            if m:
                tx, ty = at(c, a, 15.0)
                out += text(tx, ty + 0.9, m, 2.2)
        out += text(c[0], py(172), name, 2.6, font=BOLD)
    for name, x, y in BUTTONS:
        cx, cy = px(x), py(y)
        out += text(cx, cy + 6.6, name, 2.4, font=BOLD)
    # The power switch's surround and the maker's plate
    out += f"fill '#1a1a1a'\nstroke '#000000'\nstroke-width {s(0.5)}\nrectangle {s(px(1722))},{s(py(78))} {s(px(1790))},{s(py(150))}\n"
    out += f"fill '#2c2c2c'\nrectangle {s(px(1732))},{s(py(88))} {s(px(1780))},{s(py(140))}\n"
    out += text(px(1756), py(172), "POWER", 2.6, "#3a3a3a")
    out += f"fill none\nstroke '#2a2a2a'\nstroke-width {s(0.5)}\npolygon {s(px(1830))},{s(py(150))} {s(px(1870))},{s(py(80))} {s(px(1910))},{s(py(150))}\n"
    out += text(px(1870), py(145), "BEHRINGER", 2.6, "#2a2a2a", font=BOLD)
    return out


def back():
    out = f"stroke none\nfill '#4a4c4f'\nrectangle 0,0 {s(W)},{s(1)}\n"
    out += text(W / 2, 16, "VX2000  REAR", 6.0, "#c8ccce", kerning=1.0)
    return out


def render(name, mvg, top, bottom):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "vx2000")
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
    out = os.path.join(here, "..", "..", "assets", "vx2000", name)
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
