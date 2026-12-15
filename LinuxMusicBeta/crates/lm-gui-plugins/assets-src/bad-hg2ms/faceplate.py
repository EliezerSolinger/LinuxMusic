#!/usr/bin/env python3
"""The Black Box Analog Design HG-2 MS's front panel (plugin `bad-hg2ms`), drawn in vector (ImageMagick's MVG) as a 6U
panel, full width (760 x 420 logical pixels: RACK_W x 6 * RACK_U).

The HG-2 MS is a PLUGIN: it has no hardware, so there is no photograph of a unit. Read (by looking at the plugin's own
GUI picture given to us for local comparison, Plugin Alliance's product image; nothing traced, copied or embedded, only
proportions and colours looked at) and at the manual's diagrams' legends (HG-2 MS Plugin Manual): two HG-2 strips, Mid on
top and Side below, each with SATURATION (dotted ring), IN/OUT and SOLO, the SAT. FREQ and Q knobs (OFF, 20 .. 20k,
0.1 .. 1.0), the five-position filter-shape selector with its icons (flat, band-pass, band-stop, high-pass, low-pass),
ALT TUBE, PENTODE, TRIODE (dotted rings), AIR AMOUNT with its AIR lamp, OUTPUT and BYPASS, a tube window between the
dials; between the strips the meter band (INPUT and OUTPUT segment bars, the VU/PPM button, the maker's wordmark in
engraved text); at the bottom the global section: STEREO MODE, the TMT channel numbers with their arrows, RANDOM
CHANNEL, PARAMETER LINK, M/S, DENSITY, CALIBRATION (DARK, NORMAL, BRIGHT), MONO MAKER, STEREO WIDTH, PARALLEL MIX,
OUTPUT. The layout is the picture's (1500 x 872) scaled to the 6U panel (x * 760/1500, y * 420/872): the nearest rack
size of the program's grid (the plugin's window is 1.72 : 1; 6U full is 1.81 : 1).

NOT reproduced: the Brainworx and the Black Box logo artwork (the names are plain engraved text), the tube's photograph.
Not read: the exact typeface, the brushing's grain. The legends are in a plain light sans.

Drawn static here: the plate, the screws and slots, the tube windows' glow, the dotted rings, the legends, the wells.
Live parts are drawn by the panel code (panels/bad_hg2ms.rs): the knobs, the lamps and buttons, the TMT numbers, the
CALIBRATION selector and the four meters.

Run with `python3 faceplate.py`.
"""

import base64
import math
import os
import subprocess
import tempfile

W, H, S = 760, 420, 2
SX, SY = 760.0 / 1500.0, 420.0 / 872.0
SANS = "/System/Library/Fonts/Supplemental/Arial.ttf"
BOLD = "/System/Library/Fonts/Supplemental/Arial Bold.ttf"
SLANT = "/System/Library/Fonts/Supplemental/Arial Bold Italic.ttf"
INK = "#d9dade"
BLUE = "#3a5df0"
PLATE = "#1a1a1c"
DY = 416.0  # the Side strip's offset in the picture's pixels


def s(v):
    return v * S


def X(v):
    return v * SX


def Y(v):
    return v * SY


def text(x, y, t, size, fill=INK, font=SANS, anchor="middle", kerning=0.0):
    t = t.replace("'", "\\'")
    return (
        f"push graphic-context\nfont '{font}'\nfont-size {s(size * 0.495)}\nfill '{fill}'\nstroke none\n"
        f"text-anchor {anchor}\nkerning {s(kerning * 0.5)}\ntext {s(X(x))},{s(Y(y))} '{t}'\npop graphic-context\n"
    )


def rrect(x0, y0, x1, y1, r, fill, stroke="none", w=0.0):
    return f"fill '{fill}'\nstroke '{stroke}'\nstroke-width {s(w)}\nroundrectangle {s(X(x0))},{s(Y(y0))} {s(X(x1))},{s(Y(y1))} {s(r)},{s(r)}\n"


def ellipse(c, r, fill, stroke="none", w=0.0):
    return f"fill '{fill}'\nstroke '{stroke}'\nstroke-width {s(w)}\nellipse {s(X(c[0]))},{s(Y(c[1]))} {s(r)},{s(r)} 0,360\n"


def line(p, q, w, color):
    return f"stroke '{color}'\nstroke-width {s(w)}\nfill none\nline {s(X(p[0]))},{s(Y(p[1]))} {s(X(q[0]))},{s(Y(q[1]))}\n"


def poly(pts, w, color):
    return f"stroke '{color}'\nstroke-width {s(w)}\nfill none\npolyline " + " ".join(f"{s(X(x))},{s(Y(y))}" for x, y in pts) + "\n"


# The places in the picture's pixels (the panel reads them too: panels/bad_hg2ms.rs): the Mid strip; the Side's are +DY
STRIP = {
    "sat_freq": (350, 75), "qs": (448, 72), "saturation": (230, 155), "in": (150, 250), "solo": (308, 250),
    "type": (402, 225), "alt": (494, 250), "pentode": (583, 150), "triode": (920, 152), "air_amount": (1092, 150),
    "air": (1092, 250), "output": (1266, 150), "bypass": (1353, 250),
}
TUBE = (750, 165)
RING = {"saturation": 56, "pentode": 75, "triode": 75, "output": 75}
GLOBAL = {
    "analog": (120, 805), "prev": (178, 805), "next": (384, 805), "digits": (282, 805), "random": (444, 805),
    "link": (526, 805), "ms": (584, 805), "density": (860, 810), "calibration": (950, 810), "mono": (1073, 810),
    "width": (1175, 810), "mix": (1275, 810), "out": (1370, 810),
}
METERS_IN = (248, 482)
METERS_OUT = (1012, 1246)
METER_Y = (345, 375)
METER_H = 16
METER_BUTTON = (520, 365)


def dots(c, radius, n=11, first=-135.0, last=135.0, size=1.4):
    out = ""
    for i in range(n):
        a = math.radians(first + (last - first) * i / (n - 1))
        out += ellipse((c[0] + radius * math.sin(a), c[1] - radius * math.cos(a)), size, "#d6d7dc")
    return out


def arc_dots(c, radius, n=9, first=-135.0, last=135.0, size=1.0):
    return dots(c, radius, n, first, last, size)


def bezel(c, r=15):
    return ellipse(c, r * 0.5 * (SX + SY) + 1.2, "#0a0a0b", "#2c2c30", 0.6)


def square_well(c, w, h):
    return rrect(c[0] - w / 2, c[1] - h / 2, c[0] + w / 2, c[1] + h / 2, 2.5, "#0a0a0b", "#2e2e32", 0.6)


def tube_window(cx, cy):
    out = ""
    hw, hh = 60.0, 115.0
    out += rrect(cx - hw - 5, cy - hh - 5, cx + hw + 5, cy + hh + 5, 28, "#09090a", "#34343a", 0.8)
    out += rrect(cx - hw, cy - hh, cx + hw, cy + hh, 28, "#05071c")
    for k in range(9):
        f = k / 8.0
        out += f"fill 'rgba(40,90,255,{0.10 + 0.07 * f})'\nstroke none\nellipse {s(X(cx))},{s(Y(cy + 40))} {s(X(58 - 36 * f))},{s(Y(90 - 54 * f))} 0,360\n"
    out += rrect(cx - 22, cy + 5, cx + 22, cy + 95, 9, "rgba(120,170,255,0.55)")
    out += rrect(cx - 14, cy + 25, cx + 14, cy + 82, 5, "rgba(220,235,255,0.55)")
    out += rrect(cx - 6, cy - 30, cx + 6, cy + 12, 2, "rgba(90,140,255,0.5)")

    def inside(x, y):
        dx, dy = abs(x - cx), abs(y - cy)
        if dx > hw or dy > hh:
            return False
        if dy <= hh - hw:
            return True
        return dx * dx + (dy - (hh - hw)) ** 2 <= hw * hw

    step = 26.0
    for i in range(-8, 9):
        for sign in (1, -1):
            x0 = cx + i * step
            pts = [(x0 - sign * 140 + sign * 280 * k / 280.0, cy - 140 + 280 * k / 280.0) for k in range(281)]
            run = []
            for p in pts + [None]:
                if p is not None and inside(*p):
                    run.append(p)
                else:
                    if len(run) > 1:
                        out += line(run[0], run[-1], 0.8, "rgba(6,8,30,0.95)")
                    run = []
    out += rrect(cx - hw, cy - hh, cx + hw, cy + hh, 28, "none", "#000000", 1.4)
    return out


def icon(kind, c):
    """The filter-shape icons around the selector (in picture pixels, 30 wide)"""
    x, y = c
    col = INK
    if kind == "flat":
        return line((x - 15, y), (x + 15, y), 1.0, col)
    if kind == "bp":
        return poly([(x - 18, y + 5), (x - 8, y + 5), (x - 4, y - 4), (x + 4, y - 4), (x + 8, y + 5), (x + 18, y + 5)], 1.0, col)
    if kind == "bs":
        return poly([(x - 18, y - 5), (x - 8, y - 5), (x - 4, y + 4), (x + 4, y + 4), (x + 8, y - 5), (x + 18, y - 5)], 1.0, col)
    if kind == "hp":
        return poly([(x - 16, y + 7), (x - 4, y + 7), (x + 4, y - 6), (x + 16, y - 6)], 1.0, col)
    return poly([(x - 16, y - 6), (x - 4, y - 6), (x + 4, y + 7), (x + 16, y + 7)], 1.0, col)


def strip(dy, letter):
    out = ""
    p = {k: (v[0], v[1] + dy) for k, v in STRIP.items()}
    # SAT. FREQ and Q: small knobs with their scale marks
    for key, lab, lo, hi in (("sat_freq", "SAT.\nFREQ.", "20", "20k"), ("qs", "Q", "0.1", "1.0")):
        c = p[key]
        out += arc_dots(c, 38, 9, -135, 135, 1.0)
        out += text(c[0], c[1] - 52, "OFF", 12, INK)
        out += text(c[0] - 28, c[1] + 40, lo, 11, INK)
        out += text(c[0] + 28, c[1] + 40, hi, 11, INK)
        if key == "sat_freq":
            out += text(c[0], c[1] + 49, "SAT.", 12, INK)
            out += text(c[0], c[1] + 61, "FREQ.", 12, INK)
        else:
            out += text(c[0], c[1] + 52, "Q", 12, INK)
    # the shape selector and its icons
    c = p["type"]
    for kind, (ox, oy) in (("flat", (-2, -63)), ("bp", (-42, -42)), ("bs", (38, -42)), ("hp", (-58, -6)), ("lp", (56, -6))):
        out += icon(kind, (c[0] + ox, c[1] + oy))
    # the dotted rings and the names
    for name, label, dyl in (("saturation", "SATURATION", 66), ("pentode", "PENTODE", 93), ("triode", "TRIODE", 93), ("output", "OUTPUT", 93)):
        out += dots(p[name], RING[name])
        out += text(p[name][0], p[name][1] + dyl, label, 19, INK, SANS, "middle", 0.6)
    # AIR AMOUNT: a small knob, an arc of dots
    c = p["air_amount"]
    out += f"stroke '#d6d7dc'\nstroke-width {s(1.0)}\nfill none\narc {s(X(c[0] - 44))},{s(Y(c[1] - 44))} {s(X(c[0] + 44))},{s(Y(c[1] + 44))} 135,405\n"
    out += text(c[0], c[1] + 58, "AIR AMOUNT", 12, INK)
    # lamps and buttons: bezels and legends
    for name, label in (("in", "IN/OUT"), ("solo", "SOLO"), ("alt", "ALT TUBE"), ("air", "AIR"), ("bypass", "BYPASS")):
        c = p[name]
        out += bezel(c)
        out += text(c[0], c[1] + 36 if name in ("in", "air") else c[1] + 36, label, 14, INK)
    # the tube window and the channel letter
    out += tube_window(TUBE[0], TUBE[1] + dy)
    out += text(1391, 175 + dy, letter, 42, BLUE, BOLD)
    return out


def front():
    out = f"fill '{PLATE}'\nstroke none\nrectangle 0,0 {s(W)},{s(H)}\n"
    for x, y in ((84, 55), (1417, 55), (84, 272), (1417, 272), (84, 458), (1417, 458), (84, 678), (1417, 678)):
        out += ellipse((x, y), 2.6, "#0a0a0b", "#2a2a2e", 0.5)
    for x in (30, 1468):
        for y in (160, 572):
            out += rrect(x - 25, y - 11, x + 25, y + 11, 5.0, "#050506", "#26262a", 0.5)
    out += text(1090, 50, "HG-2MS", 40, INK, BOLD, "middle", 0.8)
    out += text(750, 36, "BRAINWORX", 18, INK, BOLD, "middle", 0.8)
    out += strip(0, "M")
    out += strip(DY, "S")
    # the meter band
    out += rrect(100, 320, 1400, 416, 22, "#0b0b0d", "#26262a", 0.6)
    out += text(192, 372, "INPUT", 22, INK, SANS, "middle", 0.8)
    out += text(1312, 372, "OUTPUT", 22, INK, SANS, "middle", 0.8)
    for x0, x1 in (METERS_IN, METERS_OUT):
        for y in METER_Y:
            out += rrect(x0 - 2, y - 2, x1 + 2, y + METER_H + 2, 1.5, "#050507", "#26262a", 0.4)
    out += bezel(METER_BUTTON, 14)
    out += text(573, 360, "VU", 12, INK)
    out += text(578, 382, "PPM", 12, INK)
    out += text(800, 372, "BLACK BOX", 36, BLUE, SLANT, "middle", 4.0)
    out += text(868, 392, "ANALOG DESIGN", 11, BLUE, SLANT, "middle", 3.0)
    # the global section
    out += f"stroke '#2a2a2e'\nstroke-width {s(0.6)}\nline 0,{s(Y(740))} {s(W)},{s(Y(740))}\n"
    out += line((100, 755), (462, 755), 0.5, INK)
    out += rrect(255, 745, 308, 778, 1.0, PLATE)
    out += text(281, 763, "TMT", 13, INK, BOLD)
    out += text(281, 775, "inside", 9, INK)
    out += rrect(207, 778, 357, 832, 13, "#050507", "#2e2e32", 0.8)
    for key, label in (("analog", "STEREO"), ("random", "RANDOM"), ("link", "PARAMETER")):
        c = GLOBAL[key]
        out += square_well(c, 40, 40)
        out += text(c[0], 845, label, 12, INK)
    out += text(120, 859, "MODE", 12, INK)
    out += text(444, 859, "CHANNEL", 12, INK)
    out += text(526, 859, "LINK", 12, INK)
    for key in ("prev", "next", "ms"):
        out += square_well(GLOBAL[key], 40, 40)
    out += text(586, 845, "M / S", 12, INK)
    out += text(252, 848, "MID", 12, INK)
    out += text(314, 848, "SIDE", 12, INK)
    out += text(700, 812, "BRAINWORX", 20, INK, BOLD, "middle", 0.8)
    for key, label, lo, hi, dx in (
        ("density", "DENSITY", "-100%", "+100%", 27), ("mono", "MONO MAKER", "20Hz", "2kHz", 28),
        ("width", "STEREO WIDTH", "0%", "400%", 28), ("mix", "PARALLEL MIX", "0%", "100%", 28), ("out", "OUTPUT", "-12dB", "+12dB", 28),
    ):
        c = GLOBAL[key]
        out += arc_dots(c, 36, 11, -135, 135, 1.0)
        out += text(c[0] + 2, 760, label, 12, INK)
        out += text(c[0] - dx, 852, lo, 11, INK)
        out += text(c[0] + dx, 852, hi, 11, INK)
    out += text(968, 760, "CALIBRATION", 12, INK)
    for i, label in enumerate(("DARK", "NORMAL", "BRIGHT")):
        out += text(972, 794 + 22 * i, label, 10, INK, SANS, "start")
    out += line((0, 1.2), (1500, 1.2), 1.0, "rgba(255,255,255,0.10)")
    return out


def render(name, mvg):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "bad-hg2ms")
    os.makedirs(out_dir, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        draw = os.path.join(tmp, "panel.mvg")
        png = os.path.join(tmp, "panel.png")
        with open(draw, "w") as f:
            f.write(mvg)
        subprocess.run(["magick", "-size", f"{W * S}x{H * S}", f"xc:{PLATE}", "-seed", "7", "-attenuate", "0.35",
                        "+noise", "Gaussian", "-motion-blur", "0x9+0", "-modulate", "100,0", "-draw", f"@{draw}",
                        "-strip", "-define", "png:compression-level=9", png], check=True)
        data = base64.b64encode(open(png, "rb").read()).decode()
    with open(os.path.join(out_dir, name), "w") as f:
        f.write(f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}">'
                f'<image width="{W}" height="{H}" href="data:image/png;base64,{data}"/></svg>\n')


render("front.svg", front())
print("written")
