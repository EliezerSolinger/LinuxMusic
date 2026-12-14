#!/usr/bin/env python3
"""The API 560's front panel (the ten-band graphic equalizer in the 500 series format), drawn in vector (ImageMagick's
MVG): a dark plate, "560 GRAPHIC EQ" at the top, ten vertical sliders (31, 63, 125, 250, 500 Hz, 1, 2, 4, 8, 16 kHz) with
the +12 / +6 / 0 / -6 / -12 dB scale, their frequencies under them, and the IN switch with its light at the right.
Rendered at twice its size and wrapped in an SVG that GPUI draws at the screen's scale; the slider cap as its own PNG.

Sources: the layout follows the unit's published description (API, apiaudio.com, "560 Graphic EQ in detail": ten
octave bands, +-12 dB, IN/OUT switch; the 500 series module is 1.5 inch wide and 3U (5.25 inch) tall). No free-licence
photograph or manual drawing of the 560's face was found (Wikimedia Commons has none: searched "API 560", "API 500
series"), so the plate colour, the slider-cap style and the exact legend positions are NOT measured from the unit
(see docs/analogicos.md); nothing is traced from a photograph. "API" appears only as engraved wordmark text.

Rack size: the 500 series module is 1.5 x 5.25 inch (a slot, 3U tall); by the user's decision it is laid out
horizontally in a wide short panel, the bands running left to right, the legends upright: rack_size(2, Full), 760 x 140
logical pixels (the sliders stay vertical, as on the module). The places here are shared with panels/api560.rs.

Run from this folder: python3 faceplate.py (writes ../../assets/api560/).
"""

import base64
import os
import subprocess
import tempfile

W, H, S = 760, 140, 2
SANS = "/System/Library/Fonts/Helvetica.ttc"
BOLD = "/System/Library/Fonts/Supplemental/Arial Black.ttf"
INK = "#e4e6e8"

SLIDER_X0, SLIDER_DX = 150.0, 50.0
TRACK = (36.0, 114.0)  # top (+12) and bottom (-12) of a slider's travel
SLOT_W = 24.0
LABELS = ["31", "63", "125", "250", "500", "1K", "2K", "4K", "8K", "16K"]
IN = (60.0, 58.0)
BLUE = "#5fa0e0"
CAP_W, CAP_H = 18, 11


def s(v):
    return v * S


def text(x, y, t, size, fill="#ffffff", font=BOLD, anchor="middle", kerning=0.0):
    t = t.replace("'", "\\'")
    return (
        f"push graphic-context\nfont '{font}'\nfont-size {s(size)}\nfill '{fill}'\nstroke none\n"
        f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n"
    )


def screw(x, y):
    out = f"fill '#050506'\nstroke '#2a2b2d'\nstroke-width {s(0.4)}\ncircle {s(x)},{s(y)} {s(x + 5.2)},{s(y)}\n"
    out += f"stroke '#25262a'\nstroke-width {s(1.0)}\nline {s(x - 3)},{s(y)} {s(x + 3)},{s(y)}\nline {s(x)},{s(y - 3)} {s(x)},{s(y + 3)}\n"
    return out


def front():
    out = "stroke none\n"
    # Screws: two at each end inside the corners, a mounting hole at the left end, a round pad at the right end
    for x in (16.0, W - 16.0):
        for y in (14.0, H - 14.0):
            out += screw(x, y)
    out += f"fill '#2a2a28'\nstroke '#000000'\nstroke-width {s(0.6)}\ncircle {s(16)},{s(H / 2)} {s(16 + 5.5)},{s(H / 2)}\n"
    out += f"fill '#f4f4f4'\nstroke '#1a1a1a'\nstroke-width {s(0.6)}\ncircle {s(W - 16)},{s(H / 2)} {s(W - 16 + 5.5)},{s(H / 2)}\n"
    # The ten slots: black, fully rounded ends, a slight inner shadow
    top, bot = TRACK[0] - CAP_H / 2 - 4, TRACK[1] + CAP_H / 2 + 4
    for k in range(10):
        x = SLIDER_X0 + k * SLIDER_DX
        r = SLOT_W / 2
        out += f"fill '#000000'\nstroke '#1c1c1e'\nstroke-width {s(0.6)}\nroundrectangle {s(x - r)},{s(top)} {s(x + r)},{s(bot)} {s(r)},{s(r)}\n"
        out += f"fill none\nstroke '#00000099'\nstroke-width {s(1.2)}\nroundrectangle {s(x - r + 1)},{s(top + 1)} {s(x + r - 1)},{s(bot - 1)} {s(r - 1)},{s(r - 1)}\n"
    # Five blue scale lines across the slots
    x_a, x_b = SLIDER_X0 - SLOT_W / 2 - 6, SLIDER_X0 + 9 * SLIDER_DX + SLOT_W / 2 + 6
    for j in range(5):
        ty = TRACK[0] + j * (TRACK[1] - TRACK[0]) / 4
        col = "#7cb8f4" if j in (0, 2, 4) else "#5fa0e0"
        out += f"stroke '{col}'\nstroke-width {s(0.9 if j in (0, 2, 4) else 0.7)}\nline {s(x_a)},{s(ty)} {s(x_b)},{s(ty)}\n"
    for k, label in enumerate(LABELS):
        x = SLIDER_X0 + k * SLIDER_DX
        out += text(x, 17, label, 8.2)
    # dB axis (right of the last slot)
    ax = SLIDER_X0 + 9 * SLIDER_DX + SLOT_W / 2 + 18
    for lab, j in (("-12", 0), ("0", 2), ("+12", 4)):
        out += text(ax, TRACK[0] + j * (TRACK[1] - TRACK[0]) / 4 + 3.0, lab, 8.2)
    out += text(W - 38, 112, "560", 17.0, BLUE, SANS)
    out += text(W - 38, 30, "API", 6.0, BLUE, SANS, kerning=1.0)
    # IN: a square white pushbutton, its legend and a small red LED
    out += f"fill '#f2f2f0'\nstroke '#8a8a88'\nstroke-width {s(0.5)}\nrectangle {s(IN[0] - 8.5)},{s(IN[1] - 8.5)} {s(IN[0] + 8.5)},{s(IN[1] + 8.5)}\n"
    out += text(IN[0], 85, "IN", 8.2)
    return out


def render(name, mvg, top, bottom):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "api560")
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
    out = os.path.join(here, "..", "..", "assets", "api560", name)
    with tempfile.TemporaryDirectory() as tmp:
        draw = os.path.join(tmp, "b.mvg")
        with open(draw, "w") as f:
            f.write(mvg)
        subprocess.run(["magick", "-size", size, "xc:none", "-draw", f"@{draw}", "-strip", out], check=True)


render("front.svg", front(), "#111112", "#0c0c0d")
# The slider caps (18 x 11): pale grey and red (the 1K band), long side across the slot, soft top highlight
def cap(body, edge, hi):
    return (f"fill '{edge}'\nroundrectangle 0.2,0.2 17.8,10.8 4.4,4.4\nfill '{body}'\nroundrectangle 0.9,0.9 17.1,10.1 3.9,3.9\n"
            f"fill '{hi}'\nroundrectangle 3,1.7 15,4.6 2,2\n")


png("cap.png", f"{CAP_W}x{CAP_H}", cap("#c8c8c8", "#3a3a3c", "#ffffff66"))
png("cap_red.png", f"{CAP_W}x{CAP_H}", cap("#d02020", "#3a0a0a", "#ff9a9a66"))
