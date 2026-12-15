#!/usr/bin/env python3
"""The Black Box Analog Design HG-2's PLUGIN face (plugin `bad-hg2-plugin`, the Brainworx / Plugin Alliance version),
drawn in vector (ImageMagick's MVG) as a 3U panel, full width (760 x 210 logical pixels: RACK_W x 3 * RACK_U).

Read (by looking at a picture of the plugin's own window, given by the user, kept outside the repository: nothing
traced or embedded, only proportions and colours looked at; its aspect, 1500 x 410, is a 3U plate's): a near-black
brushed plate with four dark screws and four rack slots in its ears; at the left the ON/OFF toggle, the SAT. FREQ pointer
knob (LOW, FLAT, HIGH), the big PENTODE knob in its ring of dots, the SATURATION pointer knob with its dots, the IN/OUT
and ALT TUBE blue lamp buttons; in the middle the two blue-lit tube windows with a diamond mesh, the two vertical bar
meters between them with the VU / PPM toggle under; at the right HG-2, TRIODE and OUTPUT in their rings of dots, the
AIR lamp button, the AIR AMOUNT knob with its open arc, the grey BYPASS button. The legends are in a plain light sans, the
wordmark in blue italic. Not read: the exact typeface, the brushing's grain.

Not on the picture, ours: the plugin's toolbar controls (INPUT GAIN, DENSITY, MIX and the CAL selector) in a thin
strip above the tubes. The maker's and Brainworx's logos are NOT reproduced (the maker's name is engraved text as on
the sibling `bad-hg2` face; Brainworx's name is not on this face).

Drawn static here: the plate, the tubes' glow, the legends, the dots and arcs. Live parts are drawn by the panel code
(panels/bad_hg2_plugin.rs): the knobs, the lamps, the toggles, the stereo bar meters and the CAL selector.

Run with `python3 faceplate.py`; it prints the places the panel's constants repeat.
"""

import base64
import os
import subprocess
import tempfile
import math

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



# The places (the panel reads them: panels/bad_hg2_plugin.rs); the picture's pixels x 0.5067
KNOBS = {
    "sat_freq": (139.0, 58.0),
    "pentode": (210.0, 96.0),
    "saturation": (136.0, 146.0),
    "triode": (550.0, 96.0),
    "output": (669.0, 96.0),
    "air_amount": (613.0, 167.0),
    "input_gain": (258.0, 17.0),
    "density": (330.0, 17.0),
    "mix": (408.0, 17.0),
}
DOT_RADIUS = {"pentode": 40.0, "saturation": 29.0, "triode": 40.0, "output": 40.0}
KEYS = {
    "sat_on": (85.0, 172.0),
    "alt": (190.0, 172.0),
    "air": (552.0, 172.0),
    "bypass": (668.0, 172.0),
}
KEY = 20.0
POWER = (67.0, 98.0)
METER_TOGGLE = (380.0, 165.0)
CAL = (480.0, 17.0)
METER = (366.0, 30.0, 26.0, 122.0)  # x, y, w, h: two bars
SEGMENTS = 40
TUBES = ((308.0, 95.0), (456.0, 95.0))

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



def small_toggle(c):
    x, y = c
    out = ellipse((x, y), 7.0, 7.0, "#0b0b0c", "#2b2b2f", 0.6)
    out += ellipse((x, y), 4.6, 4.6, "#222226", "#3a3a40", 0.5)
    return out


def air_arc(c, r):
    out = ""
    for i in range(0, 271, 3):
        a = math.radians(-135 + i)
        out += ellipse((c[0] + r * math.sin(a), c[1] - r * math.cos(a)), 0.85, 0.85, "#e8e9ee")
    return out


def front():
    out = rrect(0, 0, W, H, 3.0, PLATE)
    for x, y in ((54.0, 25.0), (706.0, 25.0), (54.0, 172.0), (706.0, 172.0)):
        out += ellipse((x, y), 4.6, 4.6, "#0a0a0b", "#2a2a2e", 0.6)
        out += ellipse((x, y), 1.8, 1.8, "#4a2a22")
    for x in (14.0, 746.0):
        for y in (58.0, 151.0):
            out += rrect(x - 10, y - 5.5, x + 10, y + 5.5, 5.5, "#f2f2f4")
    # the maker's name (engraved text, no logo), the model
    out += text(380, 188, "BLACK BOX", 19.0, BLUE, SLANT, "middle", 3.0)
    out += text(380, 200, "ANALOG DESIGN", 6.0, BLUE, SLANT, "middle", 2.2)
    out += text(643, 33, "HG-2", 13.0, INK, BOLD, "middle", 0.8)
    for cx, cy in TUBES:
        out += tube_window(cx, cy)
    mx, my, mw, mh = METER
    out += rrect(mx - 2, my - 2, mx + mw + 2, my + mh + 2, 1.5, "#0a0a0c", "#26262a", 0.5)
    # the power toggle (ON up, OFF down)
    out += toggle(POWER)
    out += text(POWER[0], 76, "ON", 6.4)
    out += text(POWER[0], 126, "OFF", 6.4)
    # SAT. FREQ
    c = KNOBS["sat_freq"]
    out += text(c[0] - 27, c[1] - 20, "LOW", 6.4)
    out += text(c[0] - 1, c[1] - 27, "FLAT", 6.4)
    out += text(c[0] + 28, c[1] - 20, "HIGH", 6.4)
    out += text(c[0], c[1] + 44, "SAT. FREQ.", 6.4)
    for name, label, dy in (("pentode", "PENTODE", 51), ("saturation", "SATURATION", 40), ("triode", "TRIODE", 51), ("output", "OUTPUT", 51)):
        c = KNOBS[name]
        out += dots(c, DOT_RADIUS[name])
        out += text(c[0], c[1] + dy, label, 8.8, INK, SANS, "middle", 0.6)
    # AIR AMOUNT: the open arc
    c = KNOBS["air_amount"]
    out += air_arc(c, 21.0)
    out += text(c[0], 190, "AIR AMOUNT", 6.4)
    # the lamps' bezels and legends; BYPASS is the grey button
    for name, label in (("sat_on", "IN/OUT"), ("alt", "ALT TUBE"), ("air", "AIR"), ("bypass", "BYPASS")):
        out += lamp_bezel(KEYS[name])
        out += text(KEYS[name][0], KEYS[name][1] + 18, label, 6.4)
    # VU / PPM
    out += small_toggle(METER_TOGGLE)
    out += text(METER_TOGGLE[0] - 15, METER_TOGGLE[1] + 2.2, "VU", 6.0, INK, SANS, "end")
    out += text(METER_TOGGLE[0] + 15, METER_TOGGLE[1] + 2.2, "PPM", 6.0, INK, SANS, "start")
    # the toolbar strip: legends at the right of the small knobs
    for name, label in (("input_gain", "INPUT"), ("density", "DENSITY"), ("mix", "MIX")):
        c = KNOBS[name]
        out += text(c[0] + 14, c[1] + 2.2, label, 5.6, INK, SANS, "start", 0.4)
    out += text(CAL[0] - 22, CAL[1] + 2.2, "CAL", 5.6, INK, SANS, "end", 0.4)
    for i, t in enumerate(("D", "N", "B")):
        out += text(CAL[0] + 2 + 8 * i, CAL[1] + 14, t, 4.6, INK, SANS, "middle")
    out += line((0, 0.6), (W, 0.6), 1.0, "rgba(255,255,255,0.10)")
    return out


def render(name, mvg):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "bad-hg2-plugin")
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
print("places for panels/bad_hg2_plugin.rs (x, y):")
for k, v in KNOBS.items():
    print(" ", k, v)
for k, v in KEYS.items():
    print(" lamp", k, v, "size", KEY)
print("  power", POWER, "meter toggle", METER_TOGGLE, "cal", CAL, "meter", METER, "segments", SEGMENTS)
