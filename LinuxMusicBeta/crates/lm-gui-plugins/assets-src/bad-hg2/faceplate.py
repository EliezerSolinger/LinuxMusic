#!/usr/bin/env python3
"""The Black Box Analog Design HG-2's front panel (plugin `bad-hg2`), drawn in vector (ImageMagick's MVG) as a 3U
panel, full width (760 x 210 logical pixels: RACK_W x 3 * RACK_U).

What is read and what is not. The layout is the one the maker's manual (HG-2 manual rev 3.6, the controls' numbered
diagram and the bottom row of the rev's panel drawing) gives: POWER and SAT. FREQ at the left of the top row, the
PENTODE dial left of the METER window, the TRIODE and OUTPUT dials at the right; below, IN/OUT, SATURATION, ALT TUBE,
AIR, the L and R TRIM and BYPASS. The legends are the manual's words. Not read: the plate's colour and finish, the knob
shapes, the meter's look and the positions to the millimetre. No photograph was looked at for this drawing (the maker's
product page carries none that could be used here), so those are the program's choices, not measured; the faithful
check is still to be made against a photograph. The wordmark is the maker's name as engraved text (no logo artwork).

What the plugin does not have, so is not drawn as a control: POWER (the plugin is always on) and BYPASS (the host's
bypass), and the rear XLRs. The meter's MODE button cycles the meter's display (VU, VU/PEAK, CENTER); the meter is a
live bar of 30 segments with no scale, as the manual says the unit's meter has.

Run with `python3 faceplate.py`; it prints the places the panel's constants repeat.
"""

import base64
import os
import subprocess
import tempfile

W, H, S = 760, 210, 2
SANS = "/System/Library/Fonts/Helvetica.ttc"
BOLD = "/System/Library/Fonts/Supplemental/Arial Bold.ttf"
INK = "#e9e6de"
PLATE_TOP = "#2b2c2f"
PLATE_BOT = "#1d1e21"


def s(v):
    return v * S


def text(x, y, t, size, fill=INK, font=BOLD, anchor="middle", kerning=0.0):
    t = t.replace("'", "\\'")
    return (
        f"push graphic-context\nfont '{font}'\nfont-size {s(size)}\nfill '{fill}'\nstroke none\n"
        f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n"
    )


def rect(x0, y0, x1, y1, fill, stroke="none", w=0.0):
    return f"fill '{fill}'\nstroke '{stroke}'\nstroke-width {s(w)}\nrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)}\n"


def rrect(x0, y0, x1, y1, r, fill, stroke="none", w=0.0):
    return f"fill '{fill}'\nstroke '{stroke}'\nstroke-width {s(w)}\nroundrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)} {s(r)},{s(r)}\n"


def ellipse(c, rx, ry, fill, stroke="none", w=0.0):
    return f"fill '{fill}'\nstroke '{stroke}'\nstroke-width {s(w)}\nellipse {s(c[0])},{s(c[1])} {s(rx)},{s(ry)} 0,360\n"


def line(p, q, w, color):
    return f"stroke '{color}'\nstroke-width {s(w)}\nfill none\nline {s(p[0])},{s(p[1])} {s(q[0])},{s(q[1])}\n"


# The places (the plugin's panel reads them: panels/bad_hg2.rs)
ROW_TOP = 98.0
ROW_BOTTOM = 170.0
KNOBS = {
    "sat_freq": (112.0, ROW_TOP),
    "pentode": (236.0, ROW_TOP),
    "triode": (556.0, ROW_TOP),
    "output": (650.0, ROW_TOP),
    "saturation": (214.0, ROW_BOTTOM),
    "trim_l": (510.0, ROW_BOTTOM),
    "trim_r": (580.0, ROW_BOTTOM),
    "meter": (480.0, ROW_TOP),
}
KEYS = {
    "sat_on": (112.0, ROW_BOTTOM),
    "alt": (316.0, ROW_BOTTOM),
    "air": (410.0, ROW_BOTTOM),
}
KEY = 18.0
WINDOW = (300.0, 36.0, 452.0, 106.0)
SEGMENTS = 30


def knob_legend(name, label):
    c = KNOBS[name]
    return text(c[0], ROW_TOP - 32 if c[1] == ROW_TOP else ROW_BOTTOM - 30, label, 4.9, kerning=0.15)


def key_legend(name, label):
    c = KEYS[name]
    return text(c[0], ROW_BOTTOM - 30 if c[1] == ROW_BOTTOM else ROW_TOP - 32, label, 4.9, kerning=0.15)


def key_button(c):
    x, y = c
    h = KEY / 2
    out = rrect(x - h - 1.4, y - h - 1.4, x + h + 1.4, y + h + 1.4, 2.0, "#0b0b0c")
    out += rrect(x - h, y - h, x + h, y + h, 1.4, "#3a3b40", "#5d5e64", 0.5)
    return out


def meter_face():
    x0, y0, x1, y1 = WINDOW
    out = rrect(x0 - 3, y0 - 3, x1 + 3, y1 + 3, 2.0, "#0c0c0e", "#4a4b50", 0.6)
    out += rect(x0, y0, x1, y1, "#08090b")
    # the segments' legend under the window: the scale's ends, no numbers in the middle (the manual: no scale)
    out += text(x0 + 4, y1 + 7, "-", 4.2, "#9fa3ab")
    out += text(x1 - 4, y1 + 7, "+", 4.2, "#9fa3ab")
    out += text((x0 + x1) / 2, y1 + 7, "LEVEL", 3.6, "#9fa3ab")
    return out


def front():
    out = rect(0, 0, W, H, PLATE_BOT)
    out += rect(0, 0, W, H, "rgba(255,255,255,0.02)")
    # the rack ears, the mounting holes
    for x0, x1 in ((0, 26), (W - 26, W)):
        out += rect(x0, 0, x1, H, "rgba(0,0,0,0.25)")
        for y in (14.0, H - 14.0):
            out += ellipse(((x0 + x1) / 2, y), 3.2, 3.2, "#050506", "#6e6f74", 0.5)
    # the maker's name as engraved text (no logo), the model name
    out += text(54, 30, "BLACK BOX", 10.5, "#e9e6de", BOLD, "start", 0.8)
    out += text(54, 40, "ANALOG DESIGN", 4.6, "#b9b6ae", BOLD, "start", 0.5)
    out += text(W - 40, 40, "HG-2", 20.0, "#e9e6de", BOLD, "end", 0.5)
    out += text(W - 40, 52, "HARMONIC GENERATOR", 4.2, "#b9b6ae", BOLD, "end", 0.4)
    # the meter's window
    out += meter_face()
    # the knobs' legends and the keys' legends
    out += knob_legend("sat_freq", "SAT. FREQ")
    out += text(KNOBS["sat_freq"][0] - 22, ROW_TOP + 26, "LOW", 3.6, "#b9b6ae")
    out += text(KNOBS["sat_freq"][0], ROW_TOP + 30, "FLAT", 3.6, "#b9b6ae")
    out += text(KNOBS["sat_freq"][0] + 22, ROW_TOP + 26, "HIGH", 3.6, "#b9b6ae")
    out += knob_legend("pentode", "PENTODE")
    out += knob_legend("triode", "TRIODE")
    out += knob_legend("output", "OUTPUT")
    out += knob_legend("saturation", "SATURATION")
    out += knob_legend("trim_l", "L TRIM")
    out += knob_legend("trim_r", "R TRIM")
    out += key_legend("sat_on", "IN/OUT")
    out += key_legend("alt", "ALT TUBE")
    out += key_legend("air", "AIR")
    out += knob_legend("meter", "METER")
    for name in KEYS:
        out += key_button(KEYS[name])
    # the dividers between the sections
    out += line((WINDOW[0] - 92, 30), (WINDOW[0] - 92, 186), 0.5, "rgba(0,0,0,0.5)")
    out += line((WINDOW[2] + 12, 30), (WINDOW[2] + 12, 186), 0.5, "rgba(0,0,0,0.5)")
    out += line((0, 0.6), (W, 0.6), 1.0, "rgba(255,255,255,0.25)")
    return out


def render(name, mvg, top, bottom):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "bad-hg2")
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


render("front.svg", front(), PLATE_TOP, PLATE_BOT)
print("places for panels/bad_hg2.rs (x, y):")
for k, v in KNOBS.items():
    print(" ", k, (round(v[0], 1), round(v[1], 1)))
for k, v in KEYS.items():
    print(" key", k, (round(v[0], 1), round(v[1], 1)), "size", KEY)
print("  meter window", WINDOW, "segments", SEGMENTS)
