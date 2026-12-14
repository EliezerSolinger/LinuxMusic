#!/usr/bin/env python3
"""The API 550A and 550B faceplates (500-series modules), drawn in vector (ImageMagick's MVG), rendered at twice
their size and wrapped in SVG files GPUI draws at the screen's scale.

Sources. The maker's product pages (apiaudio.com, 550A and 550B): the module is 1.5 in x 5.25 in (one 500-series slot,
3U); the 550A has three bands, LF 30/40/50/100/200/300/400 Hz, MF .2/.4/.6/.8/1.5/3/5 kHz, HF 2.5/5/7/10/12.5/15/20 kHz (the photo of the panel on the page), stepped
boost/cut of 2/4/6/9/12 dB, peak/shelf on the low and high bands, a band-pass filter switch and an IN switch; the
550B has four bands (LF 30/40/50/100/200/300/400, LMF 75/150/180/240/500/700/1k, HMF 0.8/1.5/3/5/8/10/12.5k, HF
2.5/5/7/10/12.5/15/20k). No photograph with a free licence (Wikimedia Commons CC0 / CC BY / CC BY-SA) of a module's
face was found (the Commons files of the 550A are rack shots from afar, licences not confirmed), so NO photograph
was used or traced: the layout is built from the manufacturer's text above, and the plate colour, the knob caps and
the legends' arrangement are the author's reading of the module (the API blue, black knobs), not measured from a
picture. The "API" and the model names are engraved text in a plain typeface, not the maker's logo artwork.

Rack size: a 500-series module is tall and narrow (1.5 in x 5.25 in), which the rack's grid (four 190 px columns,
70 px units) cannot show; the user's decision is to lay it out horizontally, as a person would on a wide short panel:
the bands run left to right on a Full-width 2U panel (760 x 140 px), both modules the same size. The artwork is the
module's controls re-arranged on that plate (a horizontal layout, not the module's own proportions).

What moves is drawn live by the panel (panels/api550.rs, analogwidgets.rs): the knobs, the SHELF levers, the
band-pass lever and the IN button. The places here are shared with it (they are repeated in the panel's file).
Each band's knob is concentric as on the real module (gain on the outer white knob, frequency on the grey disc).

Run from this folder: python3 faceplate.py (writes ../../assets/api550a/ and api550b/).
"""

import base64
import math
import os
import subprocess
import tempfile

W, H, S = 760, 140, 2
SANS = "/System/Library/Fonts/Helvetica.ttc"
INK = "#eef1f3"
BLUE = "#3aa0e0"

CY = 72.0  # the knobs' centre line
KNOB_DX, MID_DX = -22.0, 54.0  # from the band's centre: the concentric knob, the shelf switch
# per model: the first band's left edge, the band's width, the centres of the band-pass lever and the IN button
LAYOUT = {"a": (110.0, 160.0, 640.0, 700.0), "b": (100.0, 152.0, None, 738.0)}

# name, unit, frequency labels
BANDS = {
    "a": [
        ("LF", "Hz", ["30", "40", "50", "100", "200", "300", "400"], True),
        ("MF", "kHz", [".2", ".4", ".6", ".8", "1.5", "3", "5"], False),
        ("HF", "kHz", ["2.5", "5", "7", "10", "12.5", "15", "20"], True),
    ],
    "b": [
        ("LF", "Hz", ["30", "40", "50", "100", "200", "300", "400"], True),
        ("LMF", "Hz", ["75", "150", "180", "240", "500", "700", "1k"], False),
        ("HMF", "kHz", [".8", "1.5", "3", "5", "8", "10", "12.5"], False),
        ("HF", "kHz", ["2.5", "5", "7", "10", "12.5", "15", "20"], True),
    ],
}
# the gain knob's 13 positions (-12 to 12 in steps of 2; 8 and 10 are both the 9 dB step)
GAIN_LABELS = {2: "2", 4: "4", 6: "6", 8: "9", 12: "12", 0: "0"}


def s(v):
    return v * S


def text(x, y, t, size, fill=INK, anchor="middle", kerning=0.0, bold=0.22):
    t = t.replace("'", "\\'")
    return (
        f"push graphic-context\nfont '{SANS}'\nfont-size {s(size)}\nfill '{fill}'\nstroke '{fill}'\nstroke-width {s(bold)}\n"
        f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n"
    )


def at(center, angle, r):
    a = math.radians(angle)
    return center[0] + r * math.sin(a), center[1] - r * math.cos(a)


def hole(x, y, r=5.0):
    out = f"fill '#050506'\nstroke '#34363a'\nstroke-width {s(0.9)}\ncircle {s(x)},{s(y)} {s(x + r)},{s(y)}\n"
    return out


def glyph(kind, x, y):
    """A tiny shelf (step) or peak (bump) curve, 10 wide, centred at x,y"""
    if kind == "shelf":
        pts = [(-5, 2), (-1.5, 2), (0, 0.2), (1.5, -2), (5, -2)]
    else:
        pts = [(-5, 2), (-2.5, 2), (-1.2, 0), (0, -2), (1.2, 0), (2.5, 2), (5, 2)]
    d = " ".join(f"{s(x + px)},{s(y + py)}" for px, py in pts)
    return f"fill none\nstroke '{INK}'\nstroke-width {s(0.8)}\nstroke-linejoin round\npolyline {d}\n"


def tick(center, angle, r0, r1, width=0.7, ink=INK):
    p, q = at(center, angle, r0), at(center, angle, r1)
    return f"stroke '{ink}'\nstroke-width {s(width)}\nline {s(p[0])},{s(p[1])} {s(q[0])},{s(q[1])}\n"


def freq_scale(center, labels):
    """The blue frequency figures on the outer arc, one per disc position"""
    out = ""
    n = len(labels) - 1
    for k, label in enumerate(labels):
        a = -135.0 + 270.0 * k / n
        x, y = at(center, a, 43.0 if abs(abs(a) - 90) < 1 else 40.5)
        out += text(x, y + 2.2, label, 6.2, fill=BLUE)
    return out


def gain_scale(center):
    """The white gain figures on the inner arc (13 ticks), - and + at the ends of the travel"""
    out = ""
    for k in range(13):
        v = -12 + 2 * k
        a = -135.0 + 270.0 * k / 12.0
        out += tick(center, a, 21.0, 23.5 if abs(v) % 4 == 0 or v == 0 else 22.5, 0.8)
        label = GAIN_LABELS.get(abs(v))
        if label is not None and abs(v) != 10:
            x, y = at(center, a, 29.5)
            out += text(x, y + 2.1, label, 5.8)
    for sign, a in (("-", -158.0), ("+", 158.0)):
        x, y = at(center, a, 29.0)
        out += text(x, y + 2.4, sign, 7.0)
    return out


def face(model):
    out = f"fill '#00000030'\nstroke none\nrectangle 0,{s(H - 2)} {s(W)},{s(H)}\nfill '#ffffff12'\nrectangle 0,0 {s(W)},{s(1.2)}\n"
    out += hole(14, CY) + hole(W - 14, CY)
    x0, bw, bp_x, in_x = LAYOUT[model]
    # the maker's block: small blue "API" text and the model number in blue
    out += text(60, 52, "API", 15, fill=BLUE, kerning=2.0)
    out += text(60, 84, "550A" if model == "a" else "550b", 11, fill=BLUE, kerning=0.6)
    for i, (name, unit, labels, shelf) in enumerate(BANDS[model]):
        bx = x0 + i * bw
        c = bx + bw / 2
        k = (c + KNOB_DX, CY)
        out += text(k[0], 19, name, 7.0, kerning=1.0)
        out += freq_scale(k, labels)
        out += text(k[0], CY + 42.0, unit, 4.8, fill=BLUE, kerning=0.3)
        out += gain_scale(k)
        if shelf:
            tag = "LF" if i == 0 else "HF"
            if model == "a":
                out += glyph("shelf", c + MID_DX, CY + 14.0)
                out += text(c + MID_DX, CY + 25.0, tag, 4.8, kerning=0.3)
            else:
                out += glyph("shelf", c + MID_DX, CY - 22.0)
                out += glyph("peak", c + MID_DX, CY + 21.0)
                out += text(c + MID_DX, CY + 33.0, tag, 4.8, kerning=0.3)
    if bp_x:
        out += text(bp_x, CY + 24.0, "FLTR", 5.4, kerning=0.3)
    out += text(in_x, CY + 29.0 if model == "a" else CY + 33.0, "IN", 6.0, kerning=0.3)
    return out


def render(model):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "api550" + model)
    os.makedirs(out_dir, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        draw = os.path.join(tmp, "panel.mvg")
        png = os.path.join(tmp, "panel.png")
        with open(draw, "w") as f:
            f.write(face(model))
        subprocess.run(
            ["magick", "-size", f"{W * S}x{H * S}", "gradient:#171719-#0d0d0f", "-draw", f"@{draw}",
             "-strip", "-define", "png:compression-level=9", png],
            check=True,
        )
        data = base64.b64encode(open(png, "rb").read()).decode()
    svg = (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}">'
        f'<image width="{W}" height="{H}" href="data:image/png;base64,{data}"/></svg>\n'
    )
    with open(os.path.join(out_dir, "front.svg"), "w") as f:
        f.write(svg)


render("a")
render("b")
