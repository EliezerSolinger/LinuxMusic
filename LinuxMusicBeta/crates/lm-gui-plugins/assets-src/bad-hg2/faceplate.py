#!/usr/bin/env python3
"""The Black Box Analog Design HG-2's front panel (plugin `bad-hg2`), drawn in vector (ImageMagick's MVG) as a 3U
panel, full width (760 x 210 logical pixels: RACK_W x 3 * RACK_U; the real unit is 3U, 19 inch).

Read (by looking at the maker's own product photograph, blackboxanalog.com/hg-2, front view; nothing traced or embedded,
only proportions and colours looked at): a near-black brushed plate with four dark screws and four oblong rack slots in
its ears; at the left the POWER toggle (SB / ON / OFF), the SAT. FREQ pointer knob (LOW, FLAT, HIGH), the big PENTODE
knob inside its ring of dots, the SATURATION pointer knob with its dots, and the IN/OUT and ALT TUBE blue lamps; in the
middle the two tube windows (blue-lit, a diamond mesh over the tubes) with the two vertical blue segment meters between
them and the meter's round button under; the wordmark in blue; at the right HG-2, TRIODE and OUTPUT with their dots, the
TRIM knob with its L and R marks, the AIR and BYPASS lamps. The legends are in a plain light sans, as on the unit.
The wordmark is the maker's name as engraved text (no logo artwork). Not read: the exact typeface, the brushing's grain.

Drawn static here: POWER (the plugin is always on), BYPASS (the host's bypass), the tubes' glow. Live parts are drawn by
the panel code (panels/bad_hg2.rs): the knobs, the three lamps, the twin segment meters and the meter's button.

Run with `python3 faceplate.py`; it prints the places the panel's constants repeat.
"""

import base64
import os
import subprocess
import tempfile

W, H, S = 760, 210, 2
SANS = "/System/Library/Fonts/Supplemental/Arial.ttf"
BOLD = "/System/Library/Fonts/Supplemental/Arial Bold.ttf"
SLANT = "/System/Library/Fonts/Supplemental/Arial Bold Italic.ttf"
INK = "#d9dade"
BLUE = "#3a5df0"
PLATE = "#1a1a1c"


def s(v):
    return v * S


def text(x, y, t, size, fill=INK, font=SANS, anchor="middle", kerning=0.0):
    t = t.replace("'", "\\'")
    return (
        f"push graphic-context\nfont '{font}'\nfont-size {s(size)}\nfill '{fill}'\nstroke none\n"
        f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n"
    )


def rrect(x0, y0, x1, y1, r, fill, stroke="none", w=0.0):
    return f"fill '{fill}'\nstroke '{stroke}'\nstroke-width {s(w)}\nroundrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)} {s(r)},{s(r)}\n"


def ellipse(c, rx, ry, fill, stroke="none", w=0.0):
    return f"fill '{fill}'\nstroke '{stroke}'\nstroke-width {s(w)}\nellipse {s(c[0])},{s(c[1])} {s(rx)},{s(ry)} 0,360\n"


def line(p, q, w, color):
    return f"stroke '{color}'\nstroke-width {s(w)}\nfill none\nline {s(p[0])},{s(p[1])} {s(q[0])},{s(q[1])}\n"


import math

# The places (the panel reads them: panels/bad_hg2.rs); positions measured from the photograph's proportions
KNOBS = {
    "sat_freq": (136.0, 68.0),
    "pentode": (208.0, 104.0),
    "saturation": (136.0, 152.0),
    "triode": (552.0, 102.0),
    "output": (671.0, 102.0),
    "trim": (610.0, 160.0),
}
DOT_RADIUS = {"pentode": 31.0, "saturation": 25.0, "triode": 31.0, "output": 31.0}
KEYS = {
    "sat_on": (86.0, 175.0),
    "alt": (190.0, 175.0),
    "air": (552.0, 175.0),
}
BYPASS = (667.0, 175.0)
KEY = 20.0
METER = (366.0, 32.0, 26.0, 122.0)  # x, y, w, h: two bars
METER_BUTTON = (380.0, 166.0)
SEGMENTS = 40
TUBES = ((307.0, 95.0), (453.0, 95.0))


def dots(c, radius, n=11, first=-135.0, last=135.0, size=1.6):
    out = ""
    for i in range(n):
        a = math.radians(first + (last - first) * i / (n - 1))
        out += ellipse((c[0] + radius * math.sin(a), c[1] - radius * math.cos(a)), size, size, "#d6d7dc")
    return out


def lamp_bezel(c):
    out = ellipse(c, KEY / 2 + 2.0, KEY / 2 + 2.0, "#0a0a0b", "#2c2c30", 0.6)
    return out


def tube_window(cx, cy):
    out = ""
    hw, hh = 29.0, 61.0
    out += rrect(cx - hw - 3, cy - hh - 3, cx + hw + 3, cy + hh + 3, hw + 3, "#09090a", "#34343a", 0.8)
    out += rrect(cx - hw, cy - hh, cx + hw, cy + hh, hw, "#05071c")
    # the blue light: stacked soft ellipses from the bottom
    for k in range(9):
        f = k / 8.0
        out += ellipse((cx, cy + 24), 27 - 17 * f, 44 - 26 * f, f"rgba(40,90,255,{0.10 + 0.07 * f})")
    # the tube: a glass body with its bright plate
    out += rrect(cx - 11, cy + 2, cx + 11, cy + 46, 9.0, "rgba(120,170,255,0.55)")
    out += rrect(cx - 7, cy + 12, cx + 7, cy + 40, 5.0, "rgba(220,235,255,0.55)")
    out += rrect(cx - 3, cy - 14, cx + 3, cy + 6, 2.0, "rgba(90,140,255,0.5)")
    # the diamond mesh over it, cut to the window's stadium shape
    def inside(x, y):
        dx, dy = abs(x - cx), abs(y - cy)
        if dx > hw or dy > hh:
            return False
        if dy <= hh - hw:
            return True
        return dx * dx + (dy - (hh - hw)) ** 2 <= hw * hw

    step = 13.0
    for i in range(-12, 13):
        for sign in (1, -1):
            x0 = cx + i * step
            pts = [(x0 - sign * 70 + sign * 140 * k / 280.0, cy - 70 + 140 * k / 280.0) for k in range(281)]
            run = []
            for p in pts + [None]:
                if p is not None and inside(*p):
                    run.append(p)
                else:
                    if len(run) > 1:
                        out += line(run[0], run[-1], 0.9, "rgba(6,8,30,0.95)")
                    run = []
    out += rrect(cx - hw, cy - hh, cx + hw, cy + hh, hw, "none", "#000000", 1.4)
    return out


def toggle(c):
    x, y = c
    out = ellipse((x, y), 13, 13, "#0b0b0c", "#2b2b2f", 0.8)
    out += ellipse((x, y), 9.5, 9.5, "#222226", "#3a3a40", 0.6)
    out += line((x, y), (x + 1.5, y - 13), 7.5, "#0c0c0d")
    out += line((x, y), (x + 1.5, y - 13), 5.0, "#26262a")
    out += ellipse((x + 1.5, y - 13), 4.4, 3.6, "#2e2e33")
    return out


def front():
    out = rrect(0, 0, W, H, 3.0, PLATE)
    # the screws and the rack slots
    for x, y in ((54.0, 28.0), (706.0, 28.0), (54.0, 172.0), (706.0, 172.0)):
        out += ellipse((x, y), 4.6, 4.6, "#0a0a0b", "#2a2a2e", 0.6)
        out += ellipse((x, y), 1.8, 1.8, "#4a2a22")
    for x in (14.0, 746.0):
        for y in (58.0, 151.0):
            out += rrect(x - 10, y - 5.5, x + 10, y + 5.5, 5.5, "#f2f2f4")
    # the maker's name (engraved text, no logo), the model
    out += text(380, 192, "BLACK BOX", 19.0, BLUE, SLANT, "middle", 3.0)
    out += text(380, 203, "ANALOG DESIGN", 6.0, BLUE, SLANT, "middle", 2.2)
    out += text(652, 36, "HG-2", 13.0, INK, BOLD, "middle", 0.8)
    # the tubes and the meters' wells
    for cx, cy in TUBES:
        out += tube_window(cx, cy)
    mx, my, mw, mh = METER
    out += rrect(mx - 2, my - 2, mx + mw + 2, my + mh + 2, 1.5, "#0a0a0c", "#26262a", 0.5)
    out += rrect(*METER_BUTTON_BOX, 3.0, "#0a0a0b", "#2e2e32", 0.6) if False else ""
    bx, by = METER_BUTTON
    out += ellipse((bx, by), 6.5, 6.5, "#08080a", "#2c2c30", 0.7)
    # the power toggle
    out += toggle((66.0, 98.0))
    out += text(75, 59, "ON", 6.4)
    out += text(48, 100, "SB", 6.4)
    out += text(75, 129, "OFF", 6.4)
    # SAT. FREQ
    c = KNOBS["sat_freq"]
    out += text(c[0] - 28, c[1] - 24, "LOW", 6.4)
    out += text(c[0], c[1] - 33, "FLAT", 6.4)
    out += text(c[0] + 28, c[1] - 25, "HIGH", 6.4)
    out += text(c[0], c[1] + 33, "SAT. FREQ.", 6.4)
    # dotted knobs and their names
    for name, label, dy in (("pentode", "PENTODE", 46), ("saturation", "SATURATION", 40), ("triode", "TRIODE", 44), ("output", "OUTPUT", 44)):
        c = KNOBS[name]
        out += dots(c, DOT_RADIUS[name])
        out += text(c[0], c[1] + dy, label, 8.8, INK, SANS, "middle", 0.6)
    # TRIM: its arc, the L and R marks
    c = KNOBS["trim"]
    out += text(c[0] - 14, c[1] + 28, "L", 8.0)
    out += text(c[0] + 14, c[1] + 28, "R", 8.0)
    out += text(c[0], c[1] - 20, "TRIM", 8.8, INK, SANS, "middle", 0.6)
    # the lamps' bezels and legends, BYPASS (static: the host's)
    for name, label in (("sat_on", "IN/OUT"), ("alt", "ALT TUBE"), ("air", "AIR")):
        out += lamp_bezel(KEYS[name])
        out += text(KEYS[name][0], KEYS[name][1] + 17, label, 6.4)
    out += lamp_bezel(BYPASS)
    out += ellipse(BYPASS, KEY / 2 - 1.5, KEY / 2 - 1.5, "#2f56ee")
    out += ellipse((BYPASS[0], BYPASS[1] - 1.5), 5.5, 4.2, "#9fc0ff")
    out += text(BYPASS[0], BYPASS[1] + 17, "BYPASS", 6.4)
    out += line((0, 0.6), (W, 0.6), 1.0, "rgba(255,255,255,0.10)")
    return out


def render(name, mvg):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "bad-hg2")
    os.makedirs(out_dir, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        draw = os.path.join(tmp, "panel.mvg")
        png = os.path.join(tmp, "panel.png")
        with open(draw, "w") as f:
            f.write(mvg)
        # a brushed near-black plate: horizontal grain, then the drawing
        subprocess.run(["magick", "-size", f"{W * S}x{H * S}", f"xc:{PLATE}", "-seed", "7", "-attenuate", "0.35",
                        "+noise", "Gaussian", "-motion-blur", "0x9+0", "-modulate", "100,0", "-draw", f"@{draw}",
                        "-strip", "-define", "png:compression-level=9", png], check=True)
        data = base64.b64encode(open(png, "rb").read()).decode()
    with open(os.path.join(out_dir, name), "w") as f:
        f.write(f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}">'
                f'<image width="{W}" height="{H}" href="data:image/png;base64,{data}"/></svg>\n')


render("front.svg", front())
print("places for panels/bad_hg2.rs (x, y):")
for k, v in KNOBS.items():
    print(" ", k, v)
for k, v in KEYS.items():
    print(" lamp", k, v, "size", KEY)
print("  meter", METER, "segments", SEGMENTS, "button", METER_BUTTON)
