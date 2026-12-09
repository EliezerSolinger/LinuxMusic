#!/usr/bin/env python3
"""The dbx 231's front panel (the 2-Series dual 31-band graphic equalizer), drawn in vector (ImageMagick's MVG) from the
front-panel drawing in its manual: 2U, black, the two channels' rows one over the other, each with its OUTPUT LEVEL
LEDs, CLIP, INPUT GAIN, EQ BYPASS, LOW CUT and RANGE at the left and its 31 sliders with their ISO frequencies; the
grey dbx logo, "231 Graphic Equalizer" at the right. Rendered at twice its size and wrapped in SVG files that GPUI
draws at the screen's scale; the slider cap as its own PNG.

The panel is a 2U rack unit (lm_gui_plugins::rack_size(2, Full)): 760 x 140 logical pixels. What moves is drawn live
by the panel (panels/dbx231.rs); the places here are shared with it.

Run from this folder: python3 faceplate.py (writes ../../assets/dbx231/).
"""

import base64
import os
import subprocess
import tempfile

W, H, S = 760, 140, 2
SANS = "/System/Library/Fonts/Helvetica.ttc"
BOLD = "/System/Library/Fonts/Supplemental/Arial Black.ttf"
ITALIC = "/System/Library/Fonts/Supplemental/Arial Bold Italic.ttf"
INK = "#d9dcdf"

ROW = 70.0
SLIDER_X0, SLIDER_DX = 146.0, 17.9
TRACK = (16.0, 60.0)  # top and bottom of a slider's travel within its row
LABELS = ["20", "25", "31.5", "40", "50", "63", "80", "100", "125", "160", "200", "250", "315", "400", "500", "630",
          "800", "1K", "1.25K", "1.6K", "2K", "2.5K", "3.15K", "4K", "5K", "6.3K", "8K", "10K", "12.5K", "16K", "20K"]
LEDS = [("-10", 78.0), ("0", 87.0), ("+10", 96.0), ("+18", 105.0)]


def s(v):
    return v * S


def text(x, y, t, size, fill=INK, font=SANS, anchor="middle", kerning=0.0):
    t = t.replace("'", "\\'")
    return (
        f"push graphic-context\nfont '{font}'\nfont-size {s(size)}\nfill '{fill}'\nstroke none\n"
        f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n"
    )


def front():
    out = f"stroke none\nfill '#ffffff12'\nrectangle 0,0 {s(W)},{s(1)}\n"
    for y in (14.0, 126.0):
        for x in (12.0, W - 12.0):
            out += f"fill '#e8eaec'\nroundrectangle {s(x - 7)},{s(y - 4)} {s(x + 7)},{s(y + 4)} {s(4)},{s(4)}\n"
    out += text(36, 78, "dbx", 15.0, "#7c8085", font=BOLD, kerning=-0.4) + text(36, 85, "PROFESSIONAL PRODUCTS", 2.6)
    out += text(724, 84, "231", 9.0, font=ITALIC) + text(724, 90, "Graphic Equalizer", 3.0, font=ITALIC)
    for r in range(2):
        y0 = r * ROW
        # The recessed field of each row
        out += f"fill '#0a0a0b'\nstroke '#2a2b2d'\nstroke-width {s(0.4)}\nroundrectangle {s(58)},{s(y0 + 4)} {s(700)},{s(y0 + ROW - 4)} {s(2)},{s(2)}\n"
        out += text(91, y0 + 9.5, "OUTPUT LEVEL (dBu)", 2.6)
        for label, x in LEDS:
            out += text(x, y0 + 13.2, label, 2.4)
            out += f"fill '#000000'\nstroke none\nrectangle {s(x - 3)},{s(y0 + 15)} {s(x + 3)},{s(y0 + 18)}\n"
        out += text(66, y0 + 25, "CLIP", 2.6)
        out += text(92, y0 + 61, "INPUT", 2.6) + text(92, y0 + 64.5, "GAIN", 2.6)
        out += text(80, y0 + 56, "-12", 2.4) + text(104, y0 + 56, "+12", 2.4) + text(92, y0 + 22.5, "0", 2.4)
        for name, x in (("EQ BYPASS", 66.0), ("LOW CUT", 114.0), ("RANGE", 128.0)):
            out += text(x, y0 + 64.5, name, 2.3)
        out += text(128, y0 + 67.5, "±12", 2.2)
        # The sliders: their slots, the scale ticks, the frequencies
        for k, label in enumerate(LABELS):
            x = SLIDER_X0 + k * SLIDER_DX
            out += text(x, y0 + 11.5, label, 2.6)
            out += f"fill '#000000'\nstroke '#1e1f21'\nstroke-width {s(0.3)}\nrectangle {s(x - 1)},{s(y0 + TRACK[0])} {s(x + 1)},{s(y0 + TRACK[1])}\n"
            for j in range(9):
                ty = y0 + TRACK[0] + j * (TRACK[1] - TRACK[0]) / 8
                w = 3.5 if j in (0, 4, 8) else 2.2
                out += f"stroke '#6c7074'\nstroke-width {s(0.3)}\nline {s(x - 7)},{s(ty)} {s(x - 7 + w)},{s(ty)}\nline {s(x + 7 - w)},{s(ty)} {s(x + 7)},{s(ty)}\n"
        for label, j in (("+", 0), ("0", 4), ("-", 8)):
            ty = y0 + TRACK[0] + j * (TRACK[1] - TRACK[0]) / 8
            out += text(SLIDER_X0 - 11, ty + 1, label, 3.0)
    return out


def back():
    out = f"stroke none\nfill '#4a4c4f'\nrectangle 0,0 {s(W)},{s(1)}\n"
    out += text(W / 2, 20, "231  REAR", 6.0, "#c8ccce", kerning=1.0)
    return out


def render(name, mvg, top, bottom):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "dbx231")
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
    out = os.path.join(here, "..", "..", "assets", "dbx231", name)
    with tempfile.TemporaryDirectory() as tmp:
        draw = os.path.join(tmp, "b.mvg")
        with open(draw, "w") as f:
            f.write(mvg)
        subprocess.run(["magick", "-size", size, "xc:none", "-draw", f"@{draw}", "-strip", out], check=True)


render("front.svg", front(), "#1c1d1f", "#141516")
render("back.svg", back(), "#2e3033", "#232527")
# The slider cap (12 x 7, its pixels the panel's: the kit's sliders take a handle's size from its image): black, a
# white line across
png("cap.png", "12x7", "fill '#2a2b2d'\nstroke '#000000'\nstroke-width 0.6\nroundrectangle 0.3,0.3 11.7,6.7 1,1\n"
    "fill '#55565a'\nstroke none\nrectangle 1,1 11,2.4\nstroke '#f2f2f2'\nstroke-width 0.9\nline 1.5,3.6 10.5,3.6\n")
for name, lit in (("flip.png", False), ("flip_lit.png", True)):
    plate, ink = ("#e7c46a", "#2a2418") if lit else ("#2b2d30", "#c9cdcf")
    png(name, "22x14", f"fill '{plate}'\nstroke '#000000'\nstroke-width 1\nroundrectangle 0.5,0.5 21.5,13.5 3,3\n"
        f"fill none\nstroke '{ink}'\nstroke-width 1.4\npath 'M 6,9.5 A 5,4 0 1,1 15,9.5'\n"
        f"fill '{ink}'\nstroke none\npolygon 13,7.5 17.5,9 14.5,12.2\n")
