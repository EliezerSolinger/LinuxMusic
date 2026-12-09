#!/usr/bin/env python3
"""The dbx 166XL's and 266XL's front panels (and a back for the program's choices), drawn in vector (ImageMagick's
MVG) from the front-panel drawings in their owner's manuals: 1U, the two channels side by side (channel one's with the
logo and STEREO COUPLE, channel two's after it). The 166XL's navy face with its cyan scales and section bands; the
266XL's grey one with its ribbed end. Rendered at twice their size and wrapped in SVG files that GPUI draws at the
screen's scale.

The panels are 1U rack units (lm_gui_plugins::rack_size(1, Full)): 760 x 70 logical pixels. What moves (the knobs, the
buttons, the LEDs) is drawn live by the panel (panels/dbx_xl.rs, analogwidgets.rs). The places here are shared with it.

Run from this folder: python3 faceplate.py (writes ../../assets/dbx166xl/ and ../../assets/dbx266xl/).
"""

import base64
import math
import os
import subprocess
import tempfile

W, H, S = 760, 70, 2
SANS = "/System/Library/Fonts/Helvetica.ttc"
OBLIQUE = "/System/Library/Fonts/Supplemental/Arial Italic.ttf"
BOLD = "/System/Library/Fonts/Supplemental/Arial Black.ttf"

# Channel one's places (logical pixels); channel two's are these moved right by SHIFT (without STEREO COUPLE)
XL166 = {
    "shift": 340.0,
    "knob_y": 39.0,
    "button_y": 55.0,
    "led_y": 14.0,
    "knobs": {
        "gateThreshold": 81.0, "gateRelease": 125.0, "threshold": 168.0, "ratio": 209.0, "attack": 247.0,
        "release": 289.0, "output": 329.0, "peakstop": 370.0,
    },
    "buttons": {"scEnable": 103.0, "contour": 146.0, "overEasy": 188.0, "auto": 268.0, "bypass": 349.0, "couple": 395.0},
    "gate_leds": [76.0, 86.0],
    "comp_leds": [156.0, 165.0, 174.0],
    "gr_leds": (206.0, 7.9, ["30", "25", "20", "15", "12", "10", "8", "6", "4", "2"]),
    "peakstop_led": 370.0,
}
XL266 = {
    "shift": 345.0,
    "knob_y": 36.0,
    "button_y": 54.0,
    "led_y": 13.0,
    "knobs": {
        "gateThreshold": 69.0, "gateRatio": 113.0, "threshold": 155.0, "ratio": 200.0, "attack": 241.0,
        "release": 287.0, "output": 329.0,
    },
    "buttons": {"overEasy": 177.0, "auto": 265.0, "bypass": 352.0, "couple": 377.0},
    "gate_leds": [65.0, 73.0],
    "comp_leds": [146.0, 154.0, 162.0],
    "gr_leds": (238.0, 7.9, ["30", "25", "20", "15", "10", "6", "3", "1"]),
    "peakstop_led": None,
}


def s(v):
    return v * S


def text(x, y, t, size, fill, font=SANS, anchor="middle", kerning=0.0):
    t = t.replace("'", "\\'")
    return (
        f"push graphic-context\nfont '{font}'\nfont-size {s(size)}\nfill '{fill}'\nstroke none\n"
        f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n"
    )


def at(center, angle, r):
    a = math.radians(angle)
    return center[0] + r * math.sin(a), center[1] - r * math.cos(a)


def dial(center, labels, ink, radius=13.4, size=3.0):
    """Labels round a knob: a list of (fraction of the travel, text)"""
    out = ""
    for f, label in labels:
        x, y = at(center, -135.0 + 270.0 * f, radius)
        out += text(x, y + size * 0.36, label, size, ink)
    return out


def arc(center, r, color, width):
    """A printed scale arc round a knob (the 166XL's cyan)"""
    x, y = center
    return (
        f"push graphic-context\nfill none\nstroke '{color}'\nstroke-width {s(width)}\n"
        f"ellipse {s(x)},{s(y)} {s(r)},{s(r)} 135,45\npop graphic-context\n"
    )


def button_well(x, y, ink):
    return f"fill '#00000080'\nstroke '{ink}'\nstroke-width {s(0.3)}\nrectangle {s(x - 5.5)},{s(y - 4.5)} {s(x + 5.5)},{s(y + 4.5)}\n"


def led_well(x, y):
    return f"fill '#000000a0'\nstroke none\ncircle {s(x)},{s(y)} {s(x + 2.6)},{s(y)}\n"


# The dials' printed numbers (fraction of the travel, text)
DIALS_166 = {
    "gateThreshold": [(0.0, "OFF"), (0.07, "-45"), (0.35, "-25"), (0.6, "-10"), (1.0, "+15")],
    "gateRelease": [(0.0, "Fast"), (1.0, "Slow")],
    "threshold": [(0.0, "-40"), (0.17, "-30"), (0.33, "-20"), (0.5, "-10"), (0.67, "0"), (0.83, "+10"), (1.0, "+20")],
    "ratio": [(0.0, "1:1"), (0.25, "1.3:1"), (0.5, "2:1"), (0.75, "4:1"), (1.0, "∞:1")],
    "attack": [(0.0, "Fast"), (1.0, "Slow")],
    "release": [(0.0, "Fast"), (1.0, "Slow")],
    "output": [(0.0, "-20"), (0.25, "-10"), (0.5, "0"), (0.75, "+10"), (1.0, "+20")],
    "peakstop": [(0.0, "0"), (0.25, "+5"), (0.5, "+10"), (0.75, "+15"), (1.0, "+20")],
}
DIALS_266 = {
    "gateThreshold": [(0.0, "OFF"), (0.03, "-60"), (0.29, "-40"), (0.55, "-20"), (0.81, "0"), (1.0, "+15")],
    "gateRatio": [(0.0, "1:1"), (0.1, "1.3:1"), (0.33, "2:1"), (0.67, "3:1"), (1.0, "4:1")],
    "threshold": DIALS_166["threshold"],
    "ratio": DIALS_166["ratio"],
    "attack": [(0.0, "FAST"), (1.0, "SLOW")],
    "release": [(0.0, "FAST"), (1.0, "SLOW")],
    "output": DIALS_166["output"],
}
NAMES = {
    "gateThreshold": "THRESHOLD", "gateRelease": "RELEASE", "gateRatio": "RATIO", "threshold": "THRESHOLD",
    "ratio": "RATIO", "attack": "ATTACK", "release": "RELEASE", "output": "OUTPUT GAIN", "peakstop": "PEAKSTOP",
}
BUTTON_NAMES = {
    "scEnable": "SC Enable", "contour": "Contour", "overEasy": "OverEasy", "auto": "Auto", "bypass": "Bypass",
    "couple": "Stereo Couple",
}


def channel(p, dials, offset, ink, accent, first, scale_arcs):
    out = ""
    ky, by, ly = p["knob_y"], p["button_y"], p["led_y"]
    for key, x in p["knobs"].items():
        x += offset
        if scale_arcs:
            out += arc((x, ky), 10.6, accent, 1.6)
        out += dial((x, ky), dials[key], ink)
        out += text(x, 58.5, NAMES[key], 3.0, ink)
    for key, x in p["buttons"].items():
        if key == "couple" and not first:
            continue
        x += offset
        out += button_well(x, by, ink)
        name = BUTTON_NAMES[key]
        if key == "couple":
            out += text(x, by - 9.0, "Stereo", 2.8, ink, font=OBLIQUE) + text(x, by - 5.8, "Couple", 2.8, ink, font=OBLIQUE)
            out += text(x, by + 8.6, "MASTER", 2.4, ink, font=OBLIQUE)
        else:
            out += text(x, by - 6.0, name, 2.8, ink, font=OBLIQUE)
    for x in p["gate_leds"]:
        out += led_well(x + offset, ly)
    out += text(p["gate_leds"][0] + offset, ly - 4.0, "BELOW", 2.6, ink) + text(p["gate_leds"][1] + offset + 3, ly - 4.0, "ABOVE", 2.6, ink)
    for x in p["comp_leds"]:
        out += led_well(x + offset, ly)
    out += text(p["comp_leds"][0] + offset, ly - 4.0, "BELOW", 2.6, ink) + text(p["comp_leds"][-1] + offset + 3, ly - 4.0, "ABOVE", 2.6, ink)
    x0, dx, labels = p["gr_leds"]
    for k, label in enumerate(labels):
        x = x0 + k * dx + offset
        out += led_well(x, ly)
        out += text(x, ly - 4.0, label, 2.7, ink)
    out += text(x0 + offset + dx * (len(labels) - 1) / 2, ly - 8.2, "GAIN REDUCTION (dB)", 2.8, ink)
    if p["peakstop_led"] is not None:
        out += led_well(p["peakstop_led"] + offset, ly) + text(p["peakstop_led"] + offset, ly - 4.0, "ABOVE", 2.6, ink)
    label = "CHANNEL ONE" if first else "CHANNEL TWO"
    out += text(p["comp_leds"][0] + offset - 34, ly + 7.0, label, 4.4, ink, font=OBLIQUE, kerning=-0.1)
    return out


def bands(p, offset, sections, fill, ink):
    """The section names under the knobs, on bands (the 166XL) or between rules (the 266XL)"""
    out = ""
    for (a, b, name) in sections:
        a += offset
        b += offset
        if fill:
            out += f"fill '{fill}'\nstroke none\nrectangle {s(a)},{s(61.5)} {s(b)},{s(65.5)}\n"
            out += text((a + b) / 2, 64.7, name, 3.0, ink)
        else:
            out += f"stroke '{ink}'\nstroke-width {s(0.3)}\nline {s(a)},{s(63)} {s(b)},{s(63)}\n"
            out += f"fill '#4f5154'\nstroke none\nrectangle {s((a + b) / 2 - 17)},{s(61.4)} {s((a + b) / 2 + 17)},{s(64.6)}\n"
            out += text((a + b) / 2, 64.1, name, 3.0, ink)
    return out


def front_166():
    p, ink = XL166, "#e9eef2"
    out = "stroke none\nfill '#ffffff10'\nrectangle 0,0 %d,%d\n" % (s(W), s(1))
    # The rack holes and the logo
    for y in (14, 56):
        out += f"fill '#f4f6f8'\nstroke none\nroundrectangle {s(6)},{s(y - 5)} {s(22)},{s(y + 5)} {s(4)},{s(4)}\n"
    out += text(44, 41, "dbx", 15.0, "#d8262a", font=BOLD, kerning=-0.4)
    out += text(44, 48, "PROFESSIONAL PRODUCTS", 2.4, ink, font=OBLIQUE)
    for k, offset in enumerate((0.0, p["shift"])):
        out += channel(p, DIALS_166, offset, ink, "#1d9fc4", k == 0, True)
        out += bands(p, offset, [(66, 138, "EXPANDER/GATE"), (156, 342, "COMPRESSOR"), (360, 382, "LIMITER")], "#1d9fc4", ink)
    out += text(44, 55, "166XL", 4.0, ink, font=BOLD)
    return out


def front_266():
    p, ink = XL266, "#f2f2f2"
    out = ""
    # The ribbed end and the logo
    for k in range(0, 14):
        y = 3 + k * 4.6
        out += f"fill '#5e6062'\nstroke none\nrectangle {s(4)},{s(y)} {s(46)},{s(y + 2.6)}\n"
    for y in (12, 58):
        out += f"fill '#f4f6f8'\nstroke none\nroundrectangle {s(8)},{s(y - 4.5)} {s(24)},{s(y + 4.5)} {s(4)},{s(4)}\n"
    out += text(32, 42, "dbx", 13.0, "#d8262a", font=BOLD, kerning=-0.4)
    out += text(32, 48, "PROFESSIONAL PRODUCTS", 2.2, ink, font=OBLIQUE)
    for k, offset in enumerate((0.0, p["shift"])):
        out += channel(p, DIALS_266, offset, ink, None, k == 0, False)
        out += bands(p, offset, [(55, 127, "EXPANDER/GATE"), (142, 300, "COMPRESSOR")], None, ink)
    out += text(32, 55, "266XL", 4.0, ink, font=BOLD)
    return out


def back(name):
    out = f"stroke none\nfill '#4a4c4f'\nrectangle 0,0 {s(W)},{s(1)}\nfill '#1b1c1e'\nrectangle 0,{s(H - 1)} {s(W)},{s(H)}\n"
    out += text(W / 2, 16, f"{name}  REAR", 6.0, "#c8ccce", kerning=1.0)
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
    plate, ink = ("#e7c46a", "#2a2418") if lit else ("#2b2d30", "#c9cdcf")
    mvg = (
        f"fill '{plate}'\nstroke '#000000'\nstroke-width 1\nroundrectangle 0.5,0.5 21.5,13.5 3,3\n"
        f"fill none\nstroke '{ink}'\nstroke-width 1.4\npath 'M 6,9.5 A 5,4 0 1,1 15,9.5'\n"
        f"fill '{ink}'\nstroke none\npolygon 13,7.5 17.5,9 14.5,12.2\n"
    )
    with tempfile.TemporaryDirectory() as tmp:
        draw = os.path.join(tmp, "b.mvg")
        with open(draw, "w") as f:
            f.write(mvg)
        subprocess.run(["magick", "-size", "22x14", "xc:none", "-draw", f"@{draw}", "-strip", out], check=True)


render("dbx166xl", "front.svg", front_166(), "#22345a", "#17243f")
render("dbx166xl", "back.svg", back("166XL"), "#2e3033", "#232527")
render("dbx266xl", "front.svg", front_266(), "#5a5c5f", "#45474a")
render("dbx266xl", "back.svg", back("266XL"), "#2e3033", "#232527")
for folder in ("dbx166xl", "dbx266xl"):
    flip_button(folder, "flip.png", False)
    flip_button(folder, "flip_lit.png", True)
