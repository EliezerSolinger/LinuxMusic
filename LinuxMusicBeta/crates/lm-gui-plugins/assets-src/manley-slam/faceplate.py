#!/usr/bin/env python3
"""The Manley SLAM! (Stereo Limiter And Micpre) front, drawn in vector (ImageMagick's MVG) from the manufacturer's
own pictures of the unit, measured and redrawn, rendered at twice the size and wrapped in an SVG file that GPUI
draws at the screen's scale.

Sources (looked at and measured; nothing traced or embedded, no photograph is copied into the repository):
- the maker's product page (manley.com, "SLAM! Mic Pre & Stereo Limiter"): the straight-on front picture of the unit
  (3840 x 713) and Thomann's product pictures: the FACE: brushed steel-blue plate (about #52667e at the top to #34445a
  at the bottom), two black brushed control panels with barrel-shaped outlines, the 2U ears (the same plate, a stadium
  slot at each corner, four hex-socket screws each side), the knobs (large INPUT and OUTPUT over their open ring of ticks,
  small serrated ELOP and FET, the small RELEASE with its 11 stops: CLIP, 10, 25, 50, 75 mS, .1, .2, .5, 1, 1.5, 2 Sec, the
  five-position SOURCE: LINE, DI, MIC, MIC (phase), MIC 100Hz), the two chrome three-position toggles SC HZ (200,
  100, FLAT) and ATTACK (VF, F, M), the two cream VU meters (two scales: 20 to 3 in VU and 0 to 100 in percent, the red band
  0 to 3) between two 20-segment LED ladders with a column of six lamps, the black nameplate with the engraved MANLEY
  and SLAM! (a thin high-contrast serif; the wordmark is drawn here as plain text in a similar typeface, no logo
  artwork), the red POWER lamp, LED TRIM, the STEREO LINK and GR / LED / PEAK toggles, two blue LIMIT lamp buttons, the VU
  select (GR, O/P, INPUT) and the VU attenuator (0 dB, -3dB, -6 dB), and the engraved lines "STEREO LIMITER AND MIC PRE,
  & MORE" and "HANDCRAFTED IN CHINO, CALIFORNIA".
- the owner's manual (rev. 4/21/11, "THE FRONT PANEL" page 8): the controls' names and numbering.
The finish is brushed (a horizontal grain, added here as a noise streak). The INPUT/OUTPUT and ELOP/FET knobs, RELEASE, the
toggles (SC HZ, ATTACK, STEREO LINK, GR/LED/PEAK), the LIMIT lamps, the VU needles and the LED ladders are drawn live by
the panel (panels/manley_slam.rs, analogwidgets.rs) over this. The unit's fixed controls (SOURCE at LINE, VU select at
O/P, VU attenuator at 0 dB, the POWER lamp lit) are drawn here as static art: the plugin has no parameter for them.

The panel is a 2U rack unit (lm_gui_plugins::rack_size(2, Full)): 760 x 140 logical pixels (the unit is 19 x 3.5 in); the
photograph is 3840 x 713, scaled by 0.198.

Run from this folder: python3 faceplate.py (writes ../../assets/manley-slam/front.svg).
"""

import base64
import math
import os
import subprocess
import tempfile

W, H, S = 760, 140, 2
FONTS = "/System/Library/Fonts/"
SUPP = FONTS + "Supplemental/"
UI = SUPP + "GillSans.ttc"
SERIF = SUPP + "Didot.ttc"
INK = "#1a1008"
LEGEND = "#d9d9d4"
PLATE_TEXT = "#eef2f6"

# Where things are (logical pixels), measured from the photograph: shared with panels/manley_slam.rs
LEFT = {
    "box": (67.7, 15.7, 233.5, 125.6),
    "source": (91.0, 42.5), "input": (148.7, 38.0), "output": (148.7, 100.0), "elop": (90.1, 101.1),
    "sc": (119.8, 70.7), "attack": (181.7, 70.7), "release": (207.9, 42.2), "fet": (207.9, 100.1),
    "screws": ((74.8, 71.1), (227.2, 70.1)), "ear_y": (23.5, 49.7, 92.2, 118.3),
}
RIGHT = {
    "box": (526.7, 13.7, 692.5, 123.7),
    "source": (551.0, 39.3), "input": (611.0, 36.3), "output": (610.4, 99.2), "elop": (550.6, 99.2),
    "sc": (576.7, 68.7), "attack": (638.7, 67.7), "release": (667.8, 40.2), "fet": (671.8, 98.2),
    "screws": ((533.6, 68.7), (685.6, 68.3)), "ear_y": (21.2, 47.1, 89.3, 115.8),
}
LINK = (270.2, 120.7)
METER = (309.8, 120.3)
LIMIT_L = (351.5, 120.3)
LIMIT_R = (409.3, 120.3)
VU_SELECT = (449.4, 119.7)
VU_ATTEN = (490.0, 119.7)
POWER = (380.0, 92.6)
VU_L = (244.4, 13.7, 356.2, 59.9)
VU_R = (404.5, 13.7, 516.3, 59.9)
VU_PIVOT_L = (294.1, 94.2)
VU_PIVOT_R = (454.4, 94.2)
LED_L = (368.6, 14.7, 376.2, 58.3)
LED_R = (384.6, 14.7, 392.0, 58.3)
PLATE_BOX = (245.4, 73.6, 514.6, 103.0)

_adv_cache = {}


def s(v):
    return v * S


def text(x, y, t, size, font=UI, fill=LEGEND, anchor="middle", kerning=0.0, sx=1.0, rot=0.0):
    """Text with its BASELINE at y (logical); sx scales it horizontally, rot turns it (degrees) about (x, y)"""
    t = t.replace("'", "\\'")
    return (
        f"push graphic-context\ntranslate {s(x)},{s(y)}\nrotate {rot}\nscale {sx},1\nfont '{font}'\nfont-size {s(size)}\n"
        f"fill '{fill}'\nstroke none\ntext-anchor {anchor}\nkerning {s(kerning)}\ntext 0,0 '{t}'\npop graphic-context\n"
    )


def ctext(x, cy, t, size, **kw):
    """Text with the middle of its capitals at cy"""
    return text(x, cy + 0.36 * size, t, size, **kw)


def advance(font, size, ch):
    key = (font, size, ch)
    if key not in _adv_cache:
        px = int(size * 20)
        out = subprocess.run(
            ["magick", "-font", font, "-pointsize", str(px), f"label:{ch}", "-trim", "-format", "%w", "info:"],
            capture_output=True, text=True, check=True,
        ).stdout
        _adv_cache[key] = float(out) / 20.0 + 0.28 * size
    return _adv_cache[key]


def polar(c, angle, r):
    a = math.radians(angle)
    return c[0] + r * math.sin(a), c[1] - r * math.cos(a)


def arc_text(c, r, mid, t, size, font=UI, fill=LEGEND, track=0.3):
    """Text along the circle of radius r about c (the middle of its capitals on it), its middle at angle `mid`"""
    widths = [advance(font, size, ch) + track for ch in t]
    total = sum(widths)
    a = mid - math.degrees(total / r) / 2.0
    out = ""
    for ch, w in zip(t, widths):
        a_mid = a + math.degrees(w / 2.0 / r)
        # the baseline is 0.36 em under the capitals' middle, toward the centre
        bx, by = polar(c, a_mid, r - 0.36 * size)
        out += text(bx, by, ch, size, font=font, fill=fill, rot=a_mid)
        a += math.degrees(w / r)
    return out


def line(p0, p1, width, fill):
    return f"stroke '{fill}'\nstroke-width {s(width)}\nfill none\nline {s(p0[0])},{s(p0[1])} {s(p1[0])},{s(p1[1])}\n"


def poly(points, width, fill):
    return f"stroke '{fill}'\nstroke-width {s(width)}\nfill none\npolyline " + " ".join(f"{s(x)},{s(y)}" for x, y in points) + "\n"


def filled(points, fill, stroke="none", width=0.0):
    return (
        f"stroke '{stroke}'\nstroke-width {s(width)}\nfill '{fill}'\npolygon "
        + " ".join(f"{s(x)},{s(y)}" for x, y in points) + "\n"
    )


def circle(x, y, r, fill, stroke="none", width=0.0):
    return f"stroke '{stroke}'\nstroke-width {s(width)}\nfill '{fill}'\ncircle {s(x)},{s(y)} {s(x + r)},{s(y)}\n"


def ring_arc(c, r, a0, a1, width, fill, n=60):
    pts = [polar(c, a0 + (a1 - a0) * i / n, r) for i in range(n + 1)]
    return poly(pts, width, fill)


def stadium(cx, cy, w, h, fill, stroke="none", width=0.0):
    return (
        f"stroke '{stroke}'\nstroke-width {s(width)}\nfill '{fill}'\n"
        f"roundrectangle {s(cx - w / 2)},{s(cy - h / 2)} {s(cx + w / 2)},{s(cy + h / 2)} {s(h / 2)},{s(h / 2)}\n"
    )


def hex_screw(x, y, r=2.7):
    out = circle(x, y, r + 1.2, "#0e1319")
    out += circle(x, y, r + 0.4, "#2b323c")
    out += filled([polar((x, y), 30 + 60 * k, r) for k in range(6)], "#aeb2b6", "#5d6166", 0.3)
    out += circle(x - 0.4, y - 0.5, r * 0.5, "#d9dcde")
    out += filled([polar((x, y), 30 + 60 * k, r * 0.46) for k in range(6)], "#4a4e54")
    return out


def barrel(box, bulge, rc, n=30):
    """A barrel outline: the top and bottom edges bow outward by `bulge`, the ends are rounded with radius rc"""
    x0, y0, x1, y1 = box
    xm, hw = (x0 + x1) / 2.0, (x1 - x0) / 2.0
    pts = []
    for i in range(n + 1):
        x = x0 + rc + (x1 - x0 - 2 * rc) * i / n
        pts.append((x, y0 + bulge - bulge * (1 - ((x - xm) / hw) ** 2)))
    for k in range(1, 8):
        a = math.radians(-90 + 90 * k / 8)
        pts.append((x1 - rc + rc * math.cos(a), y0 + bulge + rc + rc * math.sin(a)))
    for i in range(n + 1):
        x = x1 - rc - (x1 - x0 - 2 * rc) * i / n
        pts.append((x, y1 - bulge + bulge * (1 - ((x - xm) / hw) ** 2)))
    for k in range(1, 8):
        a = math.radians(90 + 90 * k / 8)
        pts.append((x0 + rc + rc * math.cos(a), y1 - bulge - rc + rc * math.sin(a)))
    return pts


def tick_ring(c, r, n, length, width, fill, a0=-135.0, a1=135.0):
    out = ring_arc(c, r, a0, a1, width, fill)
    for k in range(n):
        a = a0 + (a1 - a0) * k / (n - 1)
        out += line(polar(c, a, r), polar(c, a, r + length), width, fill)
    return out


def knob_art(c, r, angle):
    """A black knob (static art: the source selector)"""
    x, y = c
    out = circle(x + 0.8, y + 1.4, r + 0.4, "#00000066")
    out += circle(x, y, r, "#101012", "#34343a", 0.3)
    out += circle(x - r * 0.15, y - r * 0.2, r * 0.86, "#1c1c1f")
    out += circle(x - r * 0.3, y - r * 0.4, r * 0.45, "#2c2c30")
    out += line(polar(c, angle, r * 0.1), polar(c, angle, r * 0.82), 1.5, "#f0eee6")
    return out


def toggle_art(c, position):
    """A chrome three-position toggle (static art): position 0 up, 1 middle, 2 down"""
    x, y = c
    nut = [polar(c, 30 + 60 * k, 6.4) for k in range(6)]
    out = filled([(px + 0.7, py + 1.2) for px, py in nut], "#00000066")
    out += filled(nut, "#9ea3a8", "#4c5156", 0.35)
    out += filled([polar(c, 30 + 60 * k, 5.8) for k in range(6)], "#b9bdc0")
    if position == 1:
        out += circle(x + 0.5, y + 1.0, 3.4, "#00000066")
        out += circle(x, y, 3.4, "#aeb2b5", "#6b7074", 0.3)
        out += circle(x - 0.9, y - 1.0, 0.9, "#ffffff")
    else:
        tip = (x, y - 8.0 if position == 0 else y + 8.0)
        out += line((x + 1.2, y + 1.6), (tip[0] + 1.4, tip[1] + 2.0), 3.4, "#00000066")
        out += line((x, y), tip, 2.8, "#c4c8ca")
        out += circle(tip[0], tip[1], 2.3, "#d0d3d5", "#7b8083", 0.3)
        out += circle(tip[0] - 0.7, tip[1] - 0.7, 0.8, "#ffffff")
    return out


def section(k):
    """One control section's black panel and its two screws"""
    pts = barrel(k["box"], 3.2, 9.0)
    out = filled([(px + 0.5, py + 1.0) for px, py in pts], "#00000070")
    out += filled(pts, "#242328", "#0a0a0c", 0.5)
    for (sx_, sy_) in k["screws"]:
        out += hex_screw(sx_, sy_, 2.1)
    return out


def section_top(k):
    out = ""
    src, inp, outp, elop, fet, rel, sc, att = (k[n] for n in ("source", "input", "output", "elop", "fet", "release", "sc", "attack"))
    # SOURCE: five positions, the selector fixed at LINE
    out += knob_art(src, 9.6, -42.0)
    cx_, cy_ = src
    out += poly([(cx_ - 9.0, cy_ - 14.2), (cx_ - 6.0, cy_ - 14.2), (cx_ - 1.8, cy_ - 8.6)], 0.45, LEGEND)
    out += line((cx_ + 0.8, cy_ - 14.5), (cx_ + 0.8, cy_ - 11.0), 0.45, LEGEND)
    out += poly([(cx_ + 11.6, cy_ - 14.2), (cx_ + 9.0, cy_ - 14.0), (cx_ + 6.2, cy_ - 9.4)], 0.45, LEGEND)
    out += poly([(cx_ + 7.0, cy_ - 6.2), (cx_ + 10.0, cy_ - 7.3), (cx_ + 13.0, cy_ - 7.3)], 0.45, LEGEND)
    out += line((cx_ + 8.5, cy_ - 0.6), (cx_ + 13.0, cy_ - 0.6), 0.45, LEGEND)
    out += poly([(cx_ + 23.8, cy_ + 6.9), (cx_ + 26.8, cy_ + 2.9), (cx_ + 36.8, cy_ + 2.9)], 0.45, LEGEND)
    out += ctext(cx_ - 11.9, cy_ - 14.2, "LINE", 5.7, anchor="end")
    out += ctext(cx_ + 0.8, cy_ - 18.6, "DI", 5.7)
    out += ctext(cx_ + 12.6, cy_ - 14.2, "MIC", 5.7, anchor="start")
    out += ctext(cx_ + 14.4, cy_ - 7.3, "MIC Ø", 5.7, anchor="start")
    out += ctext(cx_ + 14.4, cy_ - 0.6, "MIC 100Hz", 5.7, anchor="start")
    out += ctext(cx_ + 0.5, cy_ + 20.0, "SOURCE", 5.8, kerning=0.25)
    # INPUT / OUTPUT: the open ring of ticks
    for c in (inp, outp):
        out += tick_ring(c, 15.8, 11, 2.7, 0.9, LEGEND)
    out += ctext(inp[0], inp[1] + 22.4, "INPUT", 5.8, kerning=0.25)
    out += ctext(outp[0], outp[1] - 21.0, "OUTPUT", 5.8, kerning=0.25)
    # ELOP / FET: the ring, the numbers 6 12 20 26 and dB, the arched LIMITER
    for c, name in ((elop, "ELOP"), (fet, "FET")):
        out += tick_ring(c, 14.6, 8, 2.5, 0.8, LEGEND)
        out += ctext(*polar(c, -63.0, 18.2), "12", 5.6)
        out += ctext(*polar(c, 68.0, 19.4), "20", 5.6)
        out += ctext(*polar(c, -148.0, 16.6), "6", 5.6)
        out += ctext(*polar(c, 140.0, 18.0), "26", 5.6)
        out += ctext(c[0], c[1] + 17.6, "dB", 5.8)
        out += arc_text(c, 19.4, 0.0, "LIMITER", 7.0, track=0.5)
        out += ctext(c[0], c[1] - 24.6, name, 7.0, kerning=0.4)
    # SC HZ toggle (live): its legends
    out += ctext(sc[0] - 10.9, sc[1] - 3.0, "SC", 5.5)
    out += ctext(sc[0] - 10.9, sc[1] + 2.4, "HZ", 5.5)
    out += ctext(sc[0], sc[1] - 10.4, "200", 5.7)
    out += ctext(sc[0] + 7.0, sc[1] - 1.2, "100", 5.7, anchor="start")
    out += ctext(sc[0], sc[1] + 11.8, "FLAT", 5.7)
    # ATTACK toggle (live): the vertical word and VF, F, M
    for i, ch in enumerate("ATTACK"):
        out += ctext(att[0] - 10.9, att[1] - 12.4 + 4.55 * i, ch, 5.4)
    out += ctext(att[0] - 1.2, att[1] - 12.4, "VF", 5.4)
    out += ctext(att[0] + 7.4, att[1] - 1.4, "F", 5.7, anchor="start")
    out += ctext(att[0], att[1] + 10.4, "M", 5.7)
    # RELEASE: eleven stops: CLIP, 10, 25, 50, 75, .1, .2, .5, 1, 1.5, 2 (the knob is live)
    for i in range(11):
        a = -135.0 + 27.0 * i
        out += line(polar(rel, a, 10.7), polar(rel, a, 13.4), 0.5, LEGEND)
    for t, y in [("75", -13.9), ("50", -6.5), ("25", -0.4), ("10", 6.9), ("CLIP", 14.3)]:
        out += ctext(rel[0] - 10.9, rel[1] + y, t, 5.2, anchor="end")
    for t, y in [(".2", -13.5), (".5", -6.9), ("1", -0.6), ("1.5", 6.7), ("2", 14.3)]:
        out += ctext(rel[0] + 16.0, rel[1] + y, t, 5.6, anchor="start")
    out += ctext(rel[0] - 6.9, rel[1] - 17.2, "mS", 5.6)
    out += ctext(rel[0] + 2.0, rel[1] - 17.2, ".1", 5.6)
    out += ctext(rel[0] + 10.0, rel[1] - 17.2, "Sec", 5.6)
    out += ctext(rel[0] + 2.0, rel[1] + 19.2, "RELEASE", 5.8, kerning=0.25)
    return out


# The VU meter's scales, measured on the photograph: the angle from upright about the pivot and the label
VU_BIG = [(-32.6, "20"), (-21.5, "10"), (-14.4, "7"), (-7.5, "5"), (1.2, "3"), (6.2, "2"), (12.4, "1"), (19.8, "0")]
VU_RED = [(26.0, "1"), (33.5, "2"), (41.0, "3")]
VU_MINOR = [-18.0, -10.9, -3.0, 3.6, 9.4, 16.0]
VU_DOTS = [(-32.5, "0"), (-26.0, None), (-22.2, "20"), (-15.6, "40"), (-9.9, None), (-4.5, "60"), (1.2, None),
           (6.4, "80"), (12.5, None), (18.7, "100")]
R_SCALE = 68.3


def window(box):
    x0, y0, x1, y1 = box
    return barrel(box, 2.0, 11.0, 24)


def vu_face(box):
    """The meter's window: a barrel-shaped, recessed bezel round the cream face"""
    x0, y0, x1, y1 = box
    out = ""
    for grow, fill in ((3.0, "#26354a"), (2.2, "#1b2838")):
        out += filled(window((x0 - grow, y0 - grow, x1 + grow, y1 + grow)), fill)
    lip = [p for p in window((x0 - 2.6, y0 - 2.6, x1 + 2.6, y1 + 2.6)) if p[1] > (y0 + y1) / 2 + 6]
    out += poly(lip, 0.7, "#6b809a")
    out += filled(window(box), "#f3bf78")
    return out


def vu_scale(box, pivot):
    """The two scales over the face: 20 to 3 in VU (red from 0), and the 0 to 100 percent dots"""
    x0, y0, x1, y1 = box
    out = ring_arc(pivot, R_SCALE, VU_BIG[0][0], 19.8, 0.55, INK)
    for a, t in VU_BIG:
        out += line(polar(pivot, a, R_SCALE), polar(pivot, a, R_SCALE + (5.6 if t in ("20", "10", "0") else 4.2)), 0.7, INK)
        x, y = polar(pivot, a, R_SCALE + 10.6)
        out += ctext(x, y, t, 9.0, fill=INK)
    for a in VU_MINOR:
        out += line(polar(pivot, a, R_SCALE), polar(pivot, a, R_SCALE + 2.8), 0.5, INK)
    out += ring_arc(pivot, R_SCALE, 19.8, 41.0, 1.9, "#d8302a")
    for a, t in VU_RED:
        out += line(polar(pivot, a, R_SCALE + 0.5), polar(pivot, a, R_SCALE + 4.2), 0.7, "#d8302a")
        x, y = polar(pivot, a, R_SCALE + 10.4)
        out += ctext(x, y, t, 9.0, fill="#d8302a")
    for a, t in VU_DOTS:
        x, y = polar(pivot, a, 63.8)
        out += circle(x, y, 0.75 if t is None else 0.9, INK)
        if t is not None:
            lx, ly = polar(pivot, a, 59.6)
            out += ctext(lx, ly, t, 4.6, fill=INK)
    out += ctext(x1 - 10.0, y1 - 7.6, "VU", 8.4, fill=INK)
    return out


def led_bar(box):
    x0, y0, x1, y1 = box
    out = f"stroke '#05060a'\nstroke-width {s(0.5)}\nfill '#101114'\nroundrectangle {s(x0 - 1.4)},{s(y0 - 1.2)} {s(x1 + 1.4)},{s(y1 + 1.2)} {s(0.8)},{s(0.8)}\n"
    out += f"stroke '#2c2e34'\nstroke-width {s(0.3)}\nfill 'none'\nrectangle {s(x0 - 0.7)},{s(y0 - 0.6)} {s(x1 + 0.7)},{s(y1 + 0.6)}\n"
    return out


def led_lamps():
    out = ""
    cx = (LED_L[2] + LED_R[0]) / 2.0
    for y in (16.3, 24.1, 32.0, 40.2, 48.0, 56.5):
        out += circle(cx, y, 0.95, "#f0f3f6", "#5b6a7d", 0.2)
    return out


def nameplate():
    x0, y0, x1, y1 = PLATE_BOX
    out = f"stroke 'none'\nfill '#00000070'\nroundrectangle {s(x0 + 0.5)},{s(y0 + 1.0)} {s(x1 + 0.5)},{s(y1 + 1.0)} {s(2.2)},{s(2.2)}\n"
    out += f"stroke '#0a0a0c'\nstroke-width {s(0.5)}\nfill '#1a191d'\nroundrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)} {s(2.2)},{s(2.2)}\n"
    return out


def nameplate_top():
    # MANLEY: a thin, high-contrast serif; SLAM! the same as an outline (the inline look)
    out = text(272.0, 97.2, "MANLEY", 28.0, font=SERIF, fill="#cfcfcb", anchor="start", sx=0.62, kerning=1.6)
    out += (
        f"push graphic-context\ntranslate {s(408.5)},{s(97.2)}\nscale 0.62,1\nfont '{SERIF}'\nfont-size {s(28.0)}\n"
        f"fill 'none'\nstroke '#d4d4d0'\nstroke-width {s(0.42)}\ntext-anchor start\nkerning {s(1.6)}\ntext 0,0 'SLAM!'\npop graphic-context\n"
    )
    out += hex_screw(250.0, 88.5, 1.5)
    out += hex_screw(510.2, 88.0, 1.5)
    # the POWER lamp: a red jewel in a black bezel (always lit here)
    px, py = POWER
    out += circle(px + 0.4, py + 0.8, 7.4, "#00000080")
    out += circle(px, py, 7.1, "#0d0d0f", "#2b2b30", 0.4)
    out += circle(px, py, 5.6, "#b8281c")
    out += circle(px - 0.3, py - 0.4, 4.2, "#ee4a30")
    out += circle(px - 0.6, py - 1.0, 2.4, "#ff8a62")
    out += circle(px - 0.9, py - 1.6, 1.0, "#ffd2bc")
    return out


def switch_art():
    out = ""
    pt = PLATE_TEXT
    out += ctext(LINK[0] + 3.4, 108.2, "STEREO LINK", 5.7, fill=pt)
    out += filled([(LINK[0] - 14.6, 108.2), (LINK[0] - 12.4, 106.8), (LINK[0] - 12.4, 109.6)], pt)
    out += ctext(LINK[0] - 9.0, LINK[1] - 2.5, "DUAL", 5.7, fill=pt, anchor="end")
    out += ctext(LINK[0] - 9.0, LINK[1] + 2.6, "MONO", 5.7, fill=pt, anchor="end")
    out += ctext(LINK[0], 132.5, "BOTH & EXT", 5.7, fill=pt)
    out += ctext(METER[0] + 1.4, 108.2, "GR", 5.7, fill=pt)
    out += ctext(METER[0] - 13.3, METER[1] + 0.2, "LED", 5.7, fill=pt)
    out += ctext(METER[0] + 19.7, METER[1] + 0.2, "PEAK", 5.7, fill=pt)
    out += ctext(METER[0] + 1.7, 132.5, "MODE & RESET", 5.7, fill=pt)
    for c, side in ((LIMIT_L, "LEFT"), (LIMIT_R, "RIGHT")):
        out += ctext(c[0], 108.2, "LIMIT", 5.7, fill=pt)
        out += ctext(c[0], 132.5, side, 5.7, fill=pt)
    out += ctext(381.0, 107.6, "POWER", 5.7, fill=pt)
    out += circle(380.5, 120.3, 1.9, "#050506", "#2b3a4d", 0.3)
    out += ctext(380.5, 127.6, "LED TRIM", 4.5, fill=pt)
    # VU select (GR / O/P / INPUT; fixed in the middle: O/P) and VU attenuator (0 dB / -3dB / -6 dB; fixed at 0 dB)
    out += toggle_art(VU_SELECT, 1)
    out += ctext(VU_SELECT[0], 108.0, "GR", 5.7, fill=pt)
    out += ctext(VU_SELECT[0] - 14.0, 120.3, "VU", 5.7, fill=pt)
    out += ctext(VU_SELECT[0] + 16.6, 120.3, "O/P", 5.7, fill=pt)
    out += ctext(VU_SELECT[0], 132.2, "INPUT", 5.7, fill=pt)
    out += toggle_art(VU_ATTEN, 0)
    out += ctext(VU_ATTEN[0], 107.7, "VU 0 dB", 5.7, fill=pt)
    out += ctext(VU_ATTEN[0] + 15.8, 120.0, "-3dB", 5.7, fill=pt)
    out += ctext(VU_ATTEN[0], 132.2, "VU -6 dB", 5.7, fill=pt)
    out += ctext(152.6, 133.1, "STEREO LIMITER AND MIC PRE, & MORE", 4.3, fill="#cfd8e2", kerning=0.15)
    out += ctext(610.2, 131.2, "HANDCRAFTED IN CHINO, CALIFORNIA", 4.3, fill="#cfd8e2", kerning=0.15)
    return out


def ears():
    out = ""
    for x in (13.9, W - 13.9):
        for y in (11.8, 130.6):
            out += stadium(x, y, 14.0, 9.6, "#0b0e12", "#2b3441", 0.4)
            out += stadium(x, y - 0.4, 12.6, 7.6, "#161b22")
    for x, k in ((54.4, LEFT), (W - 54.4, RIGHT)):
        for y in k["ear_y"]:
            out += hex_screw(x, y, 2.6)
    return out


def body():
    out = ears() + section(LEFT) + section(RIGHT) + nameplate()
    for box in (VU_L, VU_R):
        out += vu_face(box)
    return out + led_bar(LED_L) + led_bar(LED_R)


def top():
    out = vu_scale(VU_L, VU_PIVOT_L) + vu_scale(VU_R, VU_PIVOT_R) + led_lamps()
    return out + section_top(LEFT) + section_top(RIGHT) + nameplate_top() + switch_art()


def render(name):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "manley-slam")
    os.makedirs(out_dir, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        b, t, png = (os.path.join(tmp, n) for n in ("body.mvg", "top.mvg", "panel.png"))
        open(b, "w").write(body())
        open(t, "w").write(top())
        size = f"{W * S}x{H * S}"
        grain = os.path.join(tmp, "grain.png")
        # the brushed grain: horizontal streaks (one random value per row)
        subprocess.run(
            [
                "magick",
                "(", "-size", f"1x{H * S}", "xc:gray50", "+noise", "Random", "-colorspace", "Gray", "-scale", f"{W * S}x{H * S}!", ")",
                "-auto-level", "-level", "10%,90%", grain,
            ],
            check=True,
        )
        subprocess.run(
            [
                "magick", "-size", size, "gradient:#566e8c-#34475f",
                "-draw", f"@{b}",
                grain, "-compose", "blend", "-define", "compose:args=4", "-composite",
                "-compose", "over",
                "-draw", f"@{t}",
                "-strip", "-define", "png:compression-level=9", png,
            ],
            check=True,
        )
        data = base64.b64encode(open(png, "rb").read()).decode()
    svg = (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}">'
        f'<image width="{W}" height="{H}" href="data:image/png;base64,{data}"/></svg>\n'
    )
    with open(os.path.join(out_dir, name), "w") as f:
        f.write(svg)


render("front.svg")
