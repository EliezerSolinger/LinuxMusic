#!/usr/bin/env python3
"""The Empirical Labs Distressor EL8-X's front panel, drawn in vector (ImageMagick's MVG) from its maker's front view
(empiricallabs.com; the layout of every EL8-X, black with white lettering): the gain reduction bargraph's scale, the
logo, the ratio, detector and audio sections with their legends, the four knobs' section lines, the EL8-X's two
switches' legends, the power rocker. Rendered at twice its size and wrapped in SVG files that GPUI draws at the
screen's scale.

1U (lm_gui_plugins::rack_size(1, Full)): 760 x 70 logical pixels; the places in places.py (shared with
panels/distressor.rs). What moves (the knobs with their dials, the buttons, the LEDs, the switches) is drawn live.

Run from this folder: python3 faceplate.py (writes ../../assets/distressor/).
"""

import base64
import os
import subprocess
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import places as p  # noqa: E402

W, H, S = 760, 70, 2
SANS = "/System/Library/Fonts/Helvetica.ttc"
BOLD = "/System/Library/Fonts/Supplemental/Arial Bold.ttf"
ITALIC = "/System/Library/Fonts/Supplemental/Arial Bold Italic.ttf"
LOGO = "/System/Library/Fonts/Supplemental/Georgia Bold Italic.ttf"
WHITE = "#ecebe6"


def s(v):
    return v * S


def text(x, y, t, size, fill=WHITE, font=BOLD, anchor="middle", kerning=0.0):
    t = t.replace("'", "\\'")
    return (f"push graphic-context\nfont '{font}'\nfont-size {s(size)}\nfill '{fill}'\nstroke none\n"
            f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n")


def line(x0, y0, x1, y1, width=0.45, color=WHITE):
    return f"fill none\nstroke '{color}'\nstroke-width {s(width)}\nline {s(x0)},{s(y0)} {s(x1)},{s(y1)}\n"


def path(d, width=0.45, color=WHITE):
    return f"fill none\nstroke '{color}'\nstroke-width {s(width)}\npath '{d}'\n"


def front():
    out = "stroke none\n"
    for k in range(0, H * S, 3):
        out += f"stroke '#ffffff05'\nstroke-width 1\nline 0,{k} {s(W)},{k}\n"
    for x, y in p.EARS:
        out += f"fill '#050505'\nstroke '#2c2c2c'\nstroke-width {s(0.4)}\nroundrectangle {s(x - 7)},{s(y - 4.2)} {s(x + 7)},{s(y + 4.2)} {s(4)},{s(4)}\n"
    # The maker's mark: "el" in its rounded block, and the logo
    out += f"fill '{WHITE}'\nstroke none\nroundrectangle {s(25)},{s(22)} {s(43)},{s(46)} {s(3)},{s(3)}\n"
    out += text(34, 39.5, "el", 12.5, "#111111", font=BOLD)
    out += text(90, 40.5, "Distressor", 11.5, font=LOGO)
    # The frame round the bargraph and the logo, the ratio bracket
    out += path(f"M {s(64)},{s(44)} L {s(64)},{s(8.5)} Q {s(64)},{s(6)} {s(66.5)},{s(6)} L {s(280)},{s(6)} "
                f"Q {s(283)},{s(6)} {s(283)},{s(8.5)} L {s(283)},{s(40)}")
    out += path(f"M {s(97)},{s(52)} L {s(97)},{s(66.8)} L {s(155)},{s(66.8)}")
    out += path(f"M {s(181)},{s(66.8)} L {s(268)},{s(66.8)} Q {s(271)},{s(66.8)} {s(271)},{s(63.8)} L {s(271)},{s(57)}")
    for x, db in zip(p.GR_X, p.GR_DB):
        out += text(x, 8.6, str(db), 3.0)
    out += text(177, 21.6, "GAIN REDUCTION", 4.0)
    out += text(p.BYPASS_LED[0] - 3.2, p.BYPASS_LED[1] + 1.4, "BY", 3.4, anchor="end")
    out += text(p.BYPASS_LED[0] + 3.2, p.BYPASS_LED[1] + 1.4, "PASS", 3.4, anchor="start")
    for x, name in zip(p.RATIO_X, p.RATIOS):
        if name == "1:1":
            out += text(x, 53.5, "Brit", 2.9) + text(x, 63.6, "1:1", 2.9)
        elif name == "NUKE":
            out += text(x, 53.5, "NUKE", 3.0, font=ITALIC)
        else:
            out += text(x, 53.5, name, 2.9)
    out += text(p.RATIO_X[5], 63.6, "Opto", 2.9)
    out += text(168, 68.4, "RATIO", 4.4)
    # The THD lights: the sine and its legends
    out += path(f"M {s(220)},{s(29.5)} C {s(222.5)},{s(23)} {s(225)},{s(23)} {s(227.5)},{s(29.5)} "
                f"S {s(232.5)},{s(36)} {s(235)},{s(29.5)}", 0.5)
    out += line(220, 29.5, 235, 29.5, 0.35)
    out += text(p.REDLINE[0] + 3.6, p.REDLINE[1] + 1.3, "REDLINE", 3.6, anchor="start")
    out += text(p.THD[0] + 3.6, p.THD[1] + 1.3, "1% THD", 3.6, anchor="start")
    # The buttons' legends, the detector's and the audio's
    for (x, y), name in ((p.RATIO_BUTTON, "RATIO"), (p.DETECTOR_BUTTON, "DETECTOR"), (p.AUDIO_BUTTON, "AUDIO")):
        out += text(x, y + 13.0, name, 4.2)
    out += path(f"M {s(241)},{s(48)} L {s(241)},{s(63.5)} M {s(274)},{s(48)} L {s(274)},{s(56)}")
    out += line(286, 6, 320, 6) + line(326, 6, 360, 6)
    out += line(286, 63.5, 282, 63.5)
    hp = lambda x, y: path(f"M {s(x - 5)},{s(y + 1.6)} L {s(x - 2)},{s(y - 1.6)} L {s(x + 5)},{s(y - 1.6)}", 0.45)
    out += hp(p.DETECTOR_LEDS[0][0] - 12, p.DETECTOR_LEDS[0][1]) + text(p.DETECTOR_LEDS[0][0] - 10.5, p.DETECTOR_LEDS[0][1] + 0.8, "HP", 3.4)
    bx, by = p.DETECTOR_LEDS[1][0] - 12, p.DETECTOR_LEDS[1][1]
    out += path(f"M {s(bx - 6)},{s(by + 2)} C {s(bx - 1.5)},{s(by + 2)} {s(bx - 1.5)},{s(by - 2.5)} {s(bx)},{s(by - 2.5)} "
                f"C {s(bx + 1.5)},{s(by - 2.5)} {s(bx + 1.5)},{s(by + 2)} {s(bx + 6)},{s(by + 2)}", 0.45)
    out += text(p.DETECTOR_LEDS[2][0] - 4, p.DETECTOR_LEDS[2][1] + 1.3, "Link", 3.6, anchor="end")
    out += hp(p.AUDIO_LEDS[0][0] - 12, p.AUDIO_LEDS[0][1]) + text(p.AUDIO_LEDS[0][0] - 10.5, p.AUDIO_LEDS[0][1] + 0.8, "HP", 3.4)
    out += text(p.AUDIO_LEDS[1][0] - 4, p.AUDIO_LEDS[1][1] + 1.3, "Dist 2", 3.6, anchor="end")
    out += text(p.AUDIO_LEDS[2][0] - 4, p.AUDIO_LEDS[2][1] + 1.3, "Dist 3", 3.6, anchor="end")
    # The knobs' section lines along the top, their names in the gaps; each dial's reading mark
    # (the names sit up and left of their knobs, as on the unit; the lines run between them)
    names = [("INPUT", 372.0), ("ATTACK", 450.0), ("RELEASE", 529.0), ("OUTPUT", 610.0), ("POWER", 689.7)]
    half = lambda name: len(name) * 1.6 + 2.5
    out += line(362.0, 4.2, names[0][1] - half(names[0][0]), 4.2)
    for (a, xa), (b, xb) in zip(names, names[1:]):
        out += line(xa + half(a), 4.2, xb - half(b), 4.2)
    out += line(names[-1][1] + half(names[-1][0]), 4.2, 712.0, 4.2)
    for name, x in names:
        out += text(x, 5.6, name, 4.4)
    for key, x in p.KNOBS:
        out += f"fill '{WHITE}'\nstroke none\npolygon {s(x - 1.3)},{s(10.2)} {s(x + 1.3)},{s(10.2)} {s(x)},{s(12.4)}\n"
    out += text(508.0, 66.5, "Opto(10)", 3.2, font=ITALIC)
    out += text(589.0, 66.5, "Opto(0)", 3.2, font=ITALIC)
    for (key, x), lines in zip(p.TOGGLES, (("Stereo", "Image Link"), ("British", "Mode (1:1)"))):
        out += text(x, 15.6, lines[0], 3.2, font=ITALIC) + text(x, 19.8, lines[1], 3.2, font=ITALIC)
    # The power rocker's bezel, the model
    x, y = p.POWER
    out += f"fill '#050505'\nstroke '#3a3a3a'\nstroke-width {s(0.5)}\nroundrectangle {s(x - 9)},{s(y - 14)} {s(x + 9)},{s(y + 14)} {s(1.2)},{s(1.2)}\n"
    out += f"fill '#1c1c1c'\nstroke none\nrectangle {s(x - 6.5)},{s(y - 11)} {s(x + 6.5)},{s(y + 11)}\n"
    out += f"fill '#2a2a2a'\nrectangle {s(x - 6.5)},{s(y - 11)} {s(x + 6.5)},{s(y - 1)}\n"
    out += text(722.5, 36.0, "EL8-X", 6.0, font=BOLD)
    return out


def back():
    out = f"stroke none\nfill '#3a3a3a'\nrectangle 0,0 {s(W)},{s(1)}\n"
    out += text(W / 2, 16, "DISTRESSOR EL8-X  REAR", 6.0, "#c8c8c8", kerning=1.0)
    return out


def render(name, mvg, top, bottom):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "distressor")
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
    out = os.path.join(here, "..", "..", "assets", "distressor", name)
    with tempfile.TemporaryDirectory() as tmp:
        draw = os.path.join(tmp, "b.mvg")
        with open(draw, "w") as f:
            f.write(mvg)
        subprocess.run(["magick", "-size", size, "xc:none", "-draw", f"@{draw}", "-strip", out], check=True)


render("front.svg", front(), "#1c1c1c", "#101010")
render("back.svg", back(), "#2e3033", "#232527")
for name, lit in (("flip.png", False), ("flip_lit.png", True)):
    plate_c, ink = ("#e7c46a", "#2a2418") if lit else ("#2b2d30", "#c9cdcf")
    png(name, "22x14", f"fill '{plate_c}'\nstroke '#000000'\nstroke-width 1\nroundrectangle 0.5,0.5 21.5,13.5 3,3\n"
        f"fill none\nstroke '{ink}'\nstroke-width 1.4\npath 'M 6,9.5 A 5,4 0 1,1 15,9.5'\n"
        f"fill '{ink}'\nstroke none\npolygon 13,7.5 17.5,9 14.5,12.2\n")
