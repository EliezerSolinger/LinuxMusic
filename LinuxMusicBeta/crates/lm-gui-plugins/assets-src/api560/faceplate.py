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

SLIDER_X0, SLIDER_DX = 216.0, 50.0
TRACK = (24.0, 100.0)  # top (+12) and bottom (-12) of a slider's travel
LABELS = ["31", "63", "125", "250", "500", "1K", "2K", "4K", "8K", "16K"]
SCALE = [("+12", 0), ("+6", 1), ("0", 2), ("-6", 3), ("-12", 4)]
IN = (725.0, 66.0)


def s(v):
    return v * S


def text(x, y, t, size, fill=INK, font=SANS, anchor="middle", kerning=0.0):
    t = t.replace("'", "\\'")
    return (
        f"push graphic-context\nfont '{font}'\nfont-size {s(size)}\nfill '{fill}'\nstroke none\n"
        f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n"
    )


def front():
    out = f"stroke none\nfill '#ffffff14'\nrectangle 0,0 {s(W)},{s(1)}\n"
    for y in (14.0, H - 14.0):
        for x in (12.0, W - 12.0):
            out += f"fill '#c9cccf'\nstroke '#000000'\nstroke-width {s(0.3)}\ncircle {s(x)},{s(y)} {s(x + 3.2)},{s(y)}\n"
            out += f"stroke '#2a2b2d'\nstroke-width {s(0.6)}\nline {s(x - 2.2)},{s(y)} {s(x + 2.2)},{s(y)}\n"
    out += text(88, 66, "560", 26.0, font=BOLD, kerning=0.8)
    out += text(88, 80, "GRAPHIC EQUALIZER", 5.4, kerning=1.0)
    out += text(88, 91, "10 BAND  \u00b112 dB", 4.2, "#9a9ea2", kerning=0.6)
    # The recessed field of the sliders
    out += f"fill '#0b0b0c'\nstroke '#3a3b3e'\nstroke-width {s(0.4)}\nroundrectangle {s(160)},{s(10)} {s(W - 70)},{s(H - 10)} {s(2)},{s(2)}\n"
    for label, j in SCALE:
        ty = TRACK[0] + j * (TRACK[1] - TRACK[0]) / 4
        out += text(176, ty + 1.4, label, 4.2)
        for k in range(10):
            x = SLIDER_X0 + k * SLIDER_DX
            for a, b in ((x - 9, x - 4), (x + 4, x + 9)):
                out += f"stroke '#8a8e92'\nstroke-width {s(0.3)}\nline {s(a)},{s(ty)} {s(b)},{s(ty)}\n"
    for k, label in enumerate(LABELS):
        x = SLIDER_X0 + k * SLIDER_DX
        out += f"fill '#000000'\nstroke '#4a4c50'\nstroke-width {s(0.3)}\nrectangle {s(x - 1.2)},{s(TRACK[0])} {s(x + 1.2)},{s(TRACK[1])}\n"
        out += text(x, 121.5, label, 4.4)
    out += text(176, 121.5, "Hz", 3.8, "#9a9ea2")
    # IN
    out += text(IN[0], 99, "IN", 4.6, kerning=0.5)
    out += f"fill '#0b0b0c'\nstroke '#3a3b3e'\nstroke-width {s(0.4)}\ncircle {s(IN[0])},{s(IN[1])} {s(IN[0] + 8.5)},{s(IN[1])}\n"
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


render("front.svg", front(), "#2f3134", "#232427")
# The slider cap (12 x 8): dark knob with a white line across
png("cap.png", "12x8", "fill '#1a1b1d'\nstroke '#000000'\nstroke-width 0.6\nroundrectangle 0.3,0.3 11.7,7.7 1,1\n"
    "fill '#4a4c50'\nstroke none\nrectangle 1,1 11,2.4\nstroke '#f2f2f2'\nstroke-width 0.9\nline 1.5,4.6 10.5,4.6\n")
