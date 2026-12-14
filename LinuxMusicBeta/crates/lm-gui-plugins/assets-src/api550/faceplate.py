#!/usr/bin/env python3
"""The API 550A and 550B faceplates (500-series modules), drawn in vector (ImageMagick's MVG), rendered at twice
their size and wrapped in SVG files GPUI draws at the screen's scale.

Sources. The maker's product pages (apiaudio.com, 550A and 550B): the module is 1.5 in x 5.25 in (one 500-series slot,
3U); the 550A has three bands, LF 50/100/200/300/400 Hz, MF 0.4/0.8/1.5/3/5 kHz, HF 5/7/10/12.5/15 kHz, stepped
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
The real knobs are concentric (frequency and gain on one shaft); here each band has a separate FREQ knob and GAIN knob.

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

CY = 72.0  # the knobs' centre line
FREQ_DX, GAIN_DX, MID_DX = -41.0, 41.0, -1.0  # from the band's centre
# per model: the first band's left edge, the band's width, the centres of the band-pass lever and the IN button
LAYOUT = {"a": (110.0, 160.0, 640.0, 700.0), "b": (100.0, 152.0, None, 738.0)}

# name, unit, frequency labels
BANDS = {
    "a": [
        ("LF", "Hz", ["50", "100", "200", "300", "400"], True),
        ("MF", "kHz", [".4", ".8", "1.5", "3", "5"], False),
        ("HF", "kHz", ["5", "7", "10", "12.5", "15"], True),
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


def text(x, y, t, size, fill=INK, anchor="middle", kerning=0.0):
    t = t.replace("'", "\\'")
    return (
        f"push graphic-context\nfont '{SANS}'\nfont-size {s(size)}\nfill '{fill}'\nstroke none\n"
        f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n"
    )


def at(center, angle, r):
    a = math.radians(angle)
    return center[0] + r * math.sin(a), center[1] - r * math.cos(a)


def screw(x, y, r=4.0):
    out = f"fill '#a4a9ad'\nstroke '#2a2d30'\nstroke-width {s(0.5)}\ncircle {s(x)},{s(y)} {s(x + r)},{s(y)}\n"
    out += f"fill '#d8dbdd'\nstroke none\ncircle {s(x - 1)},{s(y - 1)} {s(x - 1 + r * 0.45)},{s(y - 1)}\n"
    out += f"stroke '#3a3d3f'\nstroke-width {s(0.9)}\nline {s(x - r * 0.7)},{s(y + 0.4)} {s(x + r * 0.7)},{s(y - 0.4)}\n"
    return out


def tick(center, angle, r0, r1, width=0.7):
    p, q = at(center, angle, r0), at(center, angle, r1)
    return f"stroke '{INK}'\nstroke-width {s(width)}\nline {s(p[0])},{s(p[1])} {s(q[0])},{s(q[1])}\n"


def freq_scale(center, labels):
    out = ""
    n = len(labels) - 1
    for k, label in enumerate(labels):
        a = -135.0 + 270.0 * k / n
        out += tick(center, a, 14.5, 17.5, 0.8)
        x, y = at(center, a, 24.0)
        out += text(x, y + 1.8, label, 5.0)
    return out


def gain_scale(center):
    out = ""
    for k in range(13):
        v = -12 + 2 * k
        a = -135.0 + 270.0 * k / 12.0
        out += tick(center, a, 19.0, 22.5 if abs(v) % 4 == 0 or v == 0 else 21.5, 0.8)
        label = GAIN_LABELS.get(abs(v))
        if label is not None and abs(v) != 10:
            x, y = at(center, a, 28.0)
            out += text(x, y + 1.8, label, 5.0)
    # cut at the left, boost at the right
    out += text(center[0] - 21, center[1] + 38.0, "CUT", 4.2, kerning=0.3)
    out += text(center[0] + 21, center[1] + 38.0, "BOOST", 4.2, kerning=0.3)
    return out


def face(model):
    out = f"fill '#00000030'\nstroke none\nrectangle 0,{s(H - 2)} {s(W)},{s(H)}\nfill '#ffffff22'\nrectangle 0,0 {s(W)},{s(1.2)}\n"
    for xy in [(14, 14), (W - 14, 14), (14, H - 14), (W - 14, H - 14)]:
        out += screw(*xy)
    x0, bw, bp_x, in_x = LAYOUT[model]
    # the maker's block
    out += text(60, 62, "API", 24, kerning=3.0)
    out += text(60, 82, "550A" if model == "a" else "550B", 9, kerning=1.2)
    out += text(60, 94, "3 BAND EQUALIZER" if model == "a" else "4 BAND EQUALIZER", 3.8, kerning=0.3)
    for i, (name, unit, labels, shelf) in enumerate(BANDS[model]):
        bx = x0 + i * bw
        c = bx + bw / 2
        out += f"stroke '#ffffff30'\nstroke-width {s(0.6)}\nline {s(bx)},{s(24)} {s(bx)},{s(H - 22)}\n"
        out += text(c, 20, name, 6.5, kerning=1.0)
        out += freq_scale((c + FREQ_DX, CY), labels)
        out += text(c + FREQ_DX, CY + 38.0, "FREQ " + unit, 4.2, kerning=0.3)
        out += gain_scale((c + GAIN_DX, CY))
        if shelf:
            out += text(c + MID_DX, CY - 21.0, "SHELF", 4.0, kerning=0.2)
            out += text(c + MID_DX, CY + 29.0, "PEAK", 4.0, kerning=0.2)
    end = x0 + len(BANDS[model]) * bw
    out += f"stroke '#ffffff30'\nstroke-width {s(0.6)}\nline {s(end)},{s(24)} {s(end)},{s(H - 22)}\n"
    if bp_x:
        out += text(bp_x, CY - 21.0, "BAND PASS", 4.4, kerning=0.3)
    out += text(in_x, CY - 21.0, "IN", 5.0, kerning=0.3)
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
            ["magick", "-size", f"{W * S}x{H * S}", "gradient:#3a5f86-#2b4a6b", "-draw", f"@{draw}",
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
