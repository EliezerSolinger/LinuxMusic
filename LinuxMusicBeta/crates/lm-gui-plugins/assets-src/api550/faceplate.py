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

Rack size: the rack grid is four columns of 190 px by whole units of 70 px; one 500-series slot is 1.5 in wide
(1/12.7 of a 19 in rack) which the grid cannot show, so the module takes ONE column (Quarter, 190 px) and 9 units
(630 px): 3.3:1, the module's own 5.25:1.5 = 3.5:1 within 5 %. The artwork is the module scaled to that box (it is
a bigger drawing of the module, not at the rack's scale).

What moves is drawn live by the panel (panels/api550.rs, analogwidgets.rs): the knobs, the SHELF levers, the
band-pass lever and the IN button. The places here are shared with it (they are repeated in the panel's file).

Run from this folder: python3 faceplate.py (writes ../../assets/api550a/ and api550b/).
"""

import base64
import math
import os
import subprocess
import tempfile

W, H, S = 190, 630, 2
SANS = "/System/Library/Fonts/Helvetica.ttc"
INK = "#eef1f3"

FREQ_X, GAIN_X, MID_X = 46.0, 142.0, 96.0
KNOB_DY = 64.0  # the knobs' centre below the band's top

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
TOP = {"a": 80.0, "b": 70.0}
PITCH = {"a": 150.0, "b": 126.0}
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
        out += tick(center, a, 17.0, 20.5, 0.8)
        x, y = at(center, a, 27.0)
        out += text(x, y + 1.8, label, 5.2)
    return out


def gain_scale(center):
    out = ""
    for k in range(13):
        v = -12 + 2 * k
        a = -135.0 + 270.0 * k / 12.0
        out += tick(center, a, 21.0, 24.5 if abs(v) % 4 == 0 or v in (0,) else 23.5, 0.8)
        label = GAIN_LABELS.get(abs(v))
        if label is not None and abs(v) != 10:
            x, y = at(center, a, 31.0)
            out += text(x, y + 1.8, label, 5.0)
    # cut at the left, boost at the right
    out += text(center[0] - 24, center[1] + 40.0, "CUT", 4.2, kerning=0.3)
    out += text(center[0] + 24, center[1] + 40.0, "BOOST", 4.2, kerning=0.3)
    return out


def face(model):
    out = f"fill '#00000030'\nstroke none\nrectangle 0,{s(H - 2)} {s(W)},{s(H)}\nfill '#ffffff22'\nrectangle 0,0 {s(W)},{s(1.2)}\n"
    out += f"fill '#00000040'\nrectangle 0,0 {s(1.2)},{s(H)}\nfill '#ffffff18'\nrectangle {s(W - 1.2)},0 {s(W)},{s(H)}\n"
    for xy in [(14, 14), (W - 14, 14), (14, H - 14), (W - 14, H - 14)]:
        out += screw(*xy)
    # the maker's block
    out += text(W / 2, 46, "API", 26, kerning=3.0)
    out += text(W / 2, 62, "550A" if model == "a" else "550B", 9, kerning=1.2)
    out += f"stroke '{INK}'\nstroke-width {s(0.6)}\nline {s(30)},{s(66 if model == 'a' else 64)} {s(W - 30)},{s(66 if model == 'a' else 64)}\n"
    top, pitch = TOP[model], PITCH[model]
    for i, (name, unit, labels, shelf) in enumerate(BANDS[model]):
        y0 = top + i * pitch
        cy = y0 + KNOB_DY
        out += text(W / 2, y0 + 8, name, 6.5, kerning=1.0)
        out += f"stroke '{INK}'\nstroke-width {s(0.5)}\nline {s(14)},{s(y0 + 12)} {s(W - 14)},{s(y0 + 12)}\n"
        out += freq_scale((FREQ_X, cy), labels)
        out += text(FREQ_X, cy + 40.0, "FREQ " + unit, 4.2, kerning=0.3)
        out += gain_scale((GAIN_X, cy))
        if shelf:
            out += text(MID_X, cy - 21.0, "SHELF", 4.0, kerning=0.2)
            out += text(MID_X, cy + 29.0, "PEAK", 4.0, kerning=0.2)
    bottom = top + len(BANDS[model]) * pitch
    out += f"stroke '{INK}'\nstroke-width {s(0.6)}\nline {s(14)},{s(bottom - 6)} {s(W - 14)},{s(bottom - 6)}\n"
    if model == "a":
        out += text(58, 560.0 - 22.0, "BAND PASS", 4.4, kerning=0.3)
        out += text(134, 560.0 - 22.0, "IN", 5.0, kerning=0.3)
    else:
        out += text(W / 2, 584.0, "IN", 5.0, kerning=0.3)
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
