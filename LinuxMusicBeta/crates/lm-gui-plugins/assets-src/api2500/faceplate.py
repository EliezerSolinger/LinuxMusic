#!/usr/bin/env python3
"""The API 2500+ stereo bus compressor's front panel, drawn in vector (ImageMagick's MVG) from the manufacturer's own
front-panel drawing in the 2500+ operator's manual (API, "2500+ Stereo Bus Compressor Operator's Manual", rev. 23-01-09,
section 3.0 Overview) and, for the legends and the positions of the stepped controls, the 50th Anniversary Edition's
manual (rev. 19-07-18) which draws the same sections: 1U, black plate; the COMPRESSOR section (THRESH with its red
over-threshold LED, ATTACK, RATIO, RELEASE and its VARIABLE knob), TONE (the KNEE, THRUST and TYPE buttons, each with its
LEDs), LINK (L/R LINK and SHAPE), OUTPUT (MANUAL make-up GAIN, GAIN, IN, BYP, BLEND, MIX), the two VU meters, and the VU
section (the METER source button: GR, OUT, IN).
No photograph of the unit with a free licence exists (Wikimedia Commons has the unit only in wide rack shots), so
nothing here is copied from a photograph: the layout was measured from the manual's drawing (the proportions of the
sections along the width; the drawing is shorter than the real 2U, so the heights follow the maker's photograph of the front, 1U) and redrawn;
the manufacturer's logo (the "api" mark) is not reproduced.
The stepped controls are at their real positions: ATTACK, RATIO, RELEASE and L/R LINK have seven positions 35 degrees
apart from -105 to +105 (the top is the 4th); THRESH, GAIN and MIX are continuous over +-135 degrees, THRESH
turning the other way (+20 at the left); the VARIABLE release is logarithmic from 50 ms to 3 s.
What the unit does not draw (the plugin's own choices): TRANSFORMER and the reference unit are on the back
(panels/api2500.rs). Rendered at twice its size and wrapped in an SVG that GPUI draws at the screen's scale.

The panel is a 1U rack unit: 760 x 70 logical pixels (the real 2500+ is 1U, 19 x 1.75 in).
The proportions, colours and the places of every control were measured on the maker's official product photograph of
the front (looked at, never copied or traced; the engraved text, the numbers and the symbols are redrawn). What moves is drawn live by the panel; the places here are
shared with it (run with `python3 faceplate.py`; it prints the places the panel's constants repeat).
"""

import base64
import math
import os
import subprocess
import tempfile

W, H, S = 760, 70, 2
SANS = "/System/Library/Fonts/Helvetica.ttc"
BOLD = "/System/Library/Fonts/Supplemental/Arial Bold.ttf"
BOLDI = "/System/Library/Fonts/Supplemental/Arial Bold Italic.ttf"
SERIF = "/System/Library/Fonts/Supplemental/Times New Roman Bold.ttf"
WHITE = "#f2f2f0"
BLUE = "#3b9cff"
LINEBLUE = "#2f86e8"
PLATE = "#0b0b0c"
SECTION = "#16181d"
OUTLINE = "#4a4d55"
GREY = OUTLINE

# The photograph of the front is measured in three 3x crops of its plate (x 8..1492, y 683..818 in the photo): the
# crop's pixels convert to the panel's logical pixels with these.
KX, KY = W / 1484.0, H / 135.0
CROPS = {"a": 0, "b": 480, "c": 980}


def P(crop, cx, cy):
    ox, oy = CROPS[crop] + cx / 3.0, 680 + cy / 3.0
    return ((ox - 8) * KX, (oy - 683) * KY)


def s(v):
    return v * S


def text(x, y, t, size, fill=WHITE, font=BOLD, anchor="middle", kerning=0.0):
    t = t.replace("'", "\\'")
    return (
        f"push graphic-context\nfont '{font}'\nfont-size {s(size)}\nfill '{fill}'\nstroke none\n"
        f"text-anchor {anchor}\nkerning {s(kerning)}\ntext {s(x)},{s(y)} '{t}'\npop graphic-context\n"
    )


def polar(c, a, r):
    t = math.radians(a)
    return (c[0] + r * math.sin(t), c[1] - r * math.cos(t))


def dot(p, r, fill):
    return f"fill '{fill}'\nstroke none\ncircle {s(p[0])},{s(p[1])} {s(p[0] + r)},{s(p[1])}\n"


def line(p, q, w, color):
    return f"stroke '{color}'\nstroke-width {s(w)}\nfill none\nline {s(p[0])},{s(p[1])} {s(q[0])},{s(q[1])}\n"


def poly(points, w, color):
    pts = " ".join(f"{s(x)},{s(y)}" for x, y in points)
    return f"stroke '{color}'\nstroke-width {s(w)}\nfill none\npolyline {pts}\n"


def rrect(x0, y0, x1, y1, r, fill, stroke="none", w=0.0):
    return (f"fill '{fill}'\nstroke '{stroke}'\nstroke-width {s(w)}\nroundrectangle {s(x0)},{s(y0)} {s(x1)},{s(y1)} {s(r)},{s(r)}\n")


def ellipse(c, rx, ry, fill, stroke="none", w=0.0):
    return f"fill '{fill}'\nstroke '{stroke}'\nstroke-width {s(w)}\nellipse {s(c[0])},{s(c[1])} {s(rx)},{s(ry)} 0,360\n"


# The knobs' centres (photo crop pixels)
KNOBS = {
    "thresh": P("a", 340, 258),
    "attack": P("a", 570, 255),
    "ratio": P("a", 800, 255),
    "release": P("a", 1035, 255),
    "variable": P("a", 1265, 262),
    "link": P("b", 518, 243),
    "gain": P("b", 968, 270),
    "mix": P("b", 1272, 270),
}


def pos(name):
    return KNOBS[name]


SEVEN = [-105 + 35 * i for i in range(7)]
DOT = 0.85


def scale(name, radius, marks, dots=None, size=3.4, lab=3.6):
    """marks: (angle, label); dots: the angles of the little blue dots"""
    c = pos(name)
    out = ""
    for a in dots if dots is not None else [m[0] for m in marks]:
        out += dot(polar(c, a, radius), DOT, LINEBLUE)
    for a, label in marks:
        if label:
            p = polar(c, a, radius + lab)
            out += text(p[0], p[1] + size * 0.36, label, size)
    return out


def vu_face(x0, y0, w, h):
    """A VU meter's warm cream window, a back-lit amber at the bottom and the sides: the black scale 20..3, the red
    scale (G/R) below it, the red zone beyond 0 VU"""
    out = rrect(x0 - 0.8, y0 - 0.8, x0 + w + 0.8, y0 + h + 0.8, 1.2, "#0a0a0a")
    out += f"fill '#ebdca9'\nstroke none\nrectangle {s(x0)},{s(y0)} {s(x0 + w)},{s(y0 + h)}\n"
    # the amber glow: bands along the bottom and the sides, darker at the edge
    for i in range(14):
        t = i / 14.0
        a = 0.05 + 0.45 * (1 - t) ** 2
        col = f"rgba(214,150,40,{a:.3f})"
        d = 0.32 * i
        out += f"fill '{col}'\nstroke none\nrectangle {s(x0)},{s(y0 + h - d - 0.4)} {s(x0 + w)},{s(y0 + h - d)}\n"
        out += f"fill '{col}'\nstroke none\nrectangle {s(x0 + d)},{s(y0)} {s(x0 + d + 0.35)},{s(y0 + h)}\n"
        out += f"fill '{col}'\nstroke none\nrectangle {s(x0 + w - d - 0.35)},{s(y0)} {s(x0 + w - d)},{s(y0 + h)}\n"
    pivot = (x0 + w / 2, y0 + h + PIVOT_BELOW)
    r = RADIUS
    inkc, red = "#1a1a1a", "#c8281e"

    def defl(vu):
        return 10 ** (vu / 20.0) / 10 ** (3 / 20.0)

    def ang(vu):
        return -SWEEP + 2 * SWEEP * defl(vu)

    steps = 60
    prev = None
    for i in range(steps + 1):
        vu = -20 + 23 * i / steps
        p = polar(pivot, ang(vu), r)
        if prev is not None:
            out += line(prev, p, 1.5 if vu > 0 else 0.55, red if vu > 0 else inkc)
        prev = p
    marks = [(-20, "20"), (-10, "10"), (-7, "7"), (-5, "5"), (-3, "3"), (-2, "2"), (-1, "1"), (0, "0"), (1, "1"), (2, "2"), (3, "3")]
    for vu, label in marks:
        a = ang(vu)
        color = red if vu >= 0 else inkc
        out += line(polar(pivot, a, r - 2.0), polar(pivot, a, r + 0.8), 0.5, color)
        p = polar(pivot, a, r + 3.4)
        out += text(p[0], p[1] + 1.2, label, 3.0, color)
    # the lower, red scale: the gain reduction 20 .. 0
    r2 = r - 4.2
    prev = None
    for i in range(41):
        vu = -20 + 20 * i / 40
        p = polar(pivot, ang(vu) * 0.96, r2)
        if prev is not None:
            out += line(prev, p, 0.45, red)
        prev = p
    for g, vu in ((20, -20), (10, -11), (6, -7), (4, -4.8), (2, -2.6), (0, -0.4)):
        a = ang(vu) * 0.96
        out += line(polar(pivot, a, r2 - 0.8), polar(pivot, a, r2 + 0.8), 0.4, red)
        p = polar(pivot, a, r2 - 3.0)
        out += text(p[0], p[1] + 1.0, str(g), 2.5, red)
    out += text(x0 + 6.0, y0 + h * 0.78, "G/R 20", 2.2, "#4a3a22", anchor="start")
    out += text(x0 + w - 4.5, y0 + 4.3, "VU", 3.2, "#1a1a1a")
    out += text(x0 + 3.2, y0 + 8.0, "-", 3.2, "#1a1a1a") + text(x0 + w - 5.5, y0 + 9.3, "+", 3.0, red)
    return out


# The meters: the cream window and the black housing (taller than the window), the needle's pivot below the window
PIVOT_BELOW = 14.0
RADIUS = 38.0
SWEEP = 42.0
VU_WIN = (68.8, 32.0)


def vu_places():
    """the windows' top-left corners, the housings' x ranges"""
    out = []
    for crop, wx0, wx1, hx0, hx1 in (("b", 1413, 1560, 1388, 1560), ("c", 124, 258, 0, 335)):
        pass
    w1 = P("c", 372, 35)
    w0x = P("c", -85, 35)[0]
    return [(w0x, w1[1]), (w1[0], w1[1])]


def front():
    out = ""
    # the ears: the plate is flat black; the right end is a shade lighter in the photograph
    out += rrect(0, 0, W, H, 0.6, PLATE)
    out += rrect(P("c", 795, 12)[0] + 12.0, 0.8, W - 0.8, H - 0.8, 1.0, "#1d1e21")
    for c in ((14.2, 9.2), (14.7, 59.7), (752.0, 8.5), (751.0, 58.5)):
        out += ellipse(c, 5.6, 4.9, "#040405", "#3a3b40", 0.5)
    for c in (P("a", 222, 128), P("a", 215, 290)):
        out += ellipse(c, 2.7, 2.7, "#050505", "#3a3b3f", 0.5) + ellipse(c, 1.1, 1.1, "#1c1c1e")
        out += line((c[0] - 0.9, c[1]), (c[0] + 0.9, c[1]), 0.4, "#555")
    # the sections' boxes: fill and outline
    boxes = {"COMPRESSOR": ("a", 278, 1447, 828), "TONE": ("b", 10, 410, 210), "LINK": ("b", 415, 775, 585),
             "OUTPUT": ("b", 780, 1380, 925)}
    for name, (crop, a, b, tx) in boxes.items():
        x0, y0 = P(crop, a, 25)
        x1, y1 = P(crop, b, 395)
        out += rrect(x0, y0, x1, y1, 3.5, SECTION, OUTLINE, 0.5)
        tpos = P(crop, tx, 62)
        out += text(tpos[0] - (14.0 if name == "OUTPUT" else 0.0) + (7.0 if name == "OUTPUT" else 0.0), tpos[1] + 3.2, name, 8.0, kerning=0.2)
    # the VU section
    x0, y0 = P("c", 795, 12)
    x1, y1 = P("c", 945, 390)
    out += rrect(x0, y0, x1, y1, 3.5, SECTION, OUTLINE, 0.5)
    t = P("c", 857, 60)
    out += text(t[0], t[1] + 3.0, "VU", 7.4)

    # ---- the VU meters: the housings touch, a thin gap between them
    hx = [(P("b", 1388, 0)[0], P("c", 335, 0)[0]), (P("c", 352, 0)[0], P("c", 790, 0)[0])]
    wins = vu_places()
    for (a, b), (wx, wy) in zip(hx, wins):
        out += rrect(a, 0.0, b, H, 0.8, "#111113", "#26272b", 0.4)
        out += vu_face(wx, wy, *VU_WIN)
        sc = (wx + VU_WIN[0] / 2, P("c", 0, 325)[1])
        out += ellipse(sc, 2.3, 2.3, "#050505", "#2e2e32", 0.4) + line((sc[0] - 1.2, sc[1] - 0.2), (sc[0] + 1.2, sc[1] + 0.9), 0.55, "#7a7a7a")

    # ---- THRESH: +20 at the left, -20 at the right, a dot every 4 dB
    def th(v):
        return -135 + 270 * (20 - v) / 40
    out += scale("thresh", 12.4, [(th(v), l) for v, l in ((20, "+20"), (8, "0"), (0, "-4"), (-4, "-12"), (-20, "-20")) if False] +
                 [(th(v), l) for v, l in ((20, "+20"), (0, "0"), (-4, "-4"), (-12, "-12"), (-20, "-20"))],
                 dots=[th(v) for v in range(20, -21, -4)], size=3.3, lab=3.6)
    p = pos("thresh")
    out += text(p[0] + 1.0, P("a", 0, 348)[1] + 1.2, "dB", 3.0, BLUE) + text(p[0] + 1.0, P("a", 0, 367)[1] + 1.4, "THRESH", 3.9, kerning=0.1)
    # ---- ATTACK, RATIO, RELEASE: seven positions
    def names(key, unit, label):
        c = P("a", 0, 0)
        p = pos(key)
        return text(p[0], P("a", 0, 325)[1] + 1.2, unit, 3.0, BLUE) + text(p[0], P("a", 0, 347)[1] + 1.4, label, 3.9, kerning=0.1)
    out += scale("attack", 16.8, list(zip(SEVEN, [".03", ".1", ".3", "1", "3", "10", "30"])), size=3.3, lab=3.3)
    out += names("attack", "m/sec", "ATTACK")
    out += scale("ratio", 16.8, list(zip(SEVEN, ["1.5", "2", "3", "4", "6", "10", "∞"])), size=3.3, lab=3.3)
    out += names("ratio", "x:1", "RATIO")
    out += scale("release", 16.8, list(zip(SEVEN, [".05", ".1", ".2", ".5", "1", "2", ""])), size=3.3, lab=3.3)
    out += names("release", "sec", "RELEASE")
    # the VARIABLE bracket from the seventh position
    p = pos("release")
    seventh = polar(p, SEVEN[6], 16.8)
    v = pos("variable")
    by = P("a", 0, 368)[1]
    out += poly([(seventh[0] + 0.6, seventh[1] + 1.6), (seventh[0] + 0.6, by), (v[0] - 13.0, by)], 0.6, LINEBLUE)
    out += text(v[0] + 2.0, by + 1.6, "VARIABLE", 3.9, kerning=0.1)

    # VARIABLE: 50 ms to 3 s, logarithmic over +-135 degrees
    def var(t):
        return -135 + 270 * math.log(t / 0.05) / math.log(60)
    out += scale("variable", 13.6, [(var(t), l) for t, l in ((0.05, "50m"), (0.15, ".15"), (0.25, ".25s"), (0.75, ".75s"), (1.5, "1.5s"), (3.0, "3s"))],
                 dots=[-135 + 27 * i for i in range(11)], size=3.0, lab=3.6)
    out += text(v[0] + 2.0, P("a", 0, 347)[1] + 1.2, "sec", 3.0, BLUE)

    # ---- the TONE legends: the rows' names (the LEDs are the panel's, live), the curve icons
    for lx, labels in ((50, ("HARD", "MED", "SOFT")), (180, ("LOUD", "MED", "NORM"))):
        for i, label in enumerate(labels):
            q = P("b", lx, (125, 172, 218)[i])
            out += text(q[0] + 4.2, q[1] + 1.3, label, 3.4, anchor="start")
    for i, (label, extra) in enumerate((("NEW", "F FWD"), ("OLD", "F BACK"))):
        q = P("b", 312, (172, 218)[i])
        out += text(q[0] + 4.2, q[1] + 1.3, label, 3.4, anchor="start")
        out += text(q[0] + 4.7, q[1] + 4.3, extra, 2.0, BLUE, anchor="start")
    # the knee curves above-left of each KNEE LED row: a corner that rounds off from hard to soft
    for i, y in enumerate((108, 157, 205)):
        q = P("b", 22, y)
        if i == 0:
            pts = [(q[0], q[1] + 1.8), (q[0] + 3.2, q[1] + 1.8), (q[0] + 3.2, q[1] + 0.2), (q[0] + 6.2, q[1] - 1.2)]
        elif i == 1:
            pts = [(q[0], q[1] + 1.8), (q[0] + 2.2, q[1] + 1.8), (q[0] + 3.6, q[1] + 0.8), (q[0] + 4.6, q[1] - 0.4), (q[0] + 6.2, q[1] - 1.2)]
        else:
            pts = [(q[0], q[1] + 1.8), (q[0] + 1.4, q[1] + 1.6), (q[0] + 3.0, q[1] + 0.9), (q[0] + 4.6, q[1] - 0.3), (q[0] + 6.2, q[1] - 1.2)]
        out += poly(pts, 0.55, LINEBLUE)
    # the THRUST slopes: a line that steepens
    for i, y in enumerate((100, 150, 205)):
        q = P("b", 158, y)
        pts = [[(q[0], q[1] + 1.8), (q[0] + 6.4, q[1] - 1.6)],
               [(q[0], q[1] + 1.2), (q[0] + 2.5, q[1] + 0.3), (q[0] + 6.4, q[1] - 1.2)],
               [(q[0], q[1] + 0.6), (q[0] + 6.4, q[1] + 0.6)]][i]
        out += poly(pts, 0.55, LINEBLUE)
    for x, top, name, face in ((62, "thresh", "KNEE", BOLD), (195, "detector", "THRUST", BOLDI), (325, "tone", "TYPE", BOLD)):
        q = P("b", x, 328)
        out += text(q[0], q[1] + 1.0, top, 2.9, BLUE)
        q = P("b", x, 350)
        out += text(q[0], q[1] + 1.2, name, 3.7, font=face, kerning=0.1)
        if name == "THRUST":
            out += line((q[0] - 6.0, q[1] + 2.3), (q[0] + 6.0, q[1] + 2.3), 0.35, WHITE)
            out += text(q[0] + 7.4, q[1] - 0.6, "®", 2.0)

    # ---- LINK
    out += scale("link", 16.8, list(zip(SEVEN, ["IN", "50", "60", "70", "80", "90", "100"])), size=3.3, lab=3.3)
    p = pos("link")
    out += text(p[0], P("b", 0, 328)[1] + 1.0, "percent", 3.0, BLUE) + text(p[0], P("b", 0, 350)[1] + 1.2, "L/R LINK", 3.9, kerning=0.1)
    q = P("b", 682, 172)
    out += text(q[0] + 4.4, q[1] + 1.3, "FAST", 3.4, anchor="start")
    q = P("b", 682, 215)
    out += text(q[0] + 4.4, q[1] + 1.3, "SLOW", 3.4, anchor="start")
    # the filter icon: the bracket from FAST to SLOW with the two response curves
    a, b = P("b", 645, 175), P("b", 645, 215)
    out += poly([(a[0] + 3.2, a[1]), (a[0] - 1.4, a[1]), (b[0] - 1.4, b[1] + 0.2), (b[0] + 3.2, b[1] + 0.2)], 0.5, LINEBLUE)
    for x, y in ((P("b", 725, 175)), (P("b", 725, 232))):
        out += poly([(x - 3.2, y + 1.0), (x - 0.6, y + 1.0), (x + 0.8, y - 0.8), (x + 3.4, y - 0.8)], 0.5, LINEBLUE)
    for x, top, name in ((695, "filter", "SHAPE"),):
        q = P("b", x, 328)
        out += text(q[0], q[1] + 1.0, top, 2.9, BLUE)
        q = P("b", x, 350)
        out += text(q[0], q[1] + 1.2, name, 3.7, kerning=0.1)
    # ---- OUTPUT
    q = P("b", 833, 230)
    out += text(q[0], q[1] + 1.2, "MANUAL", 3.0, BLUE)
    q = P("b", 830, 328)
    out += text(q[0], q[1] + 1.0, "make-up", 2.9, BLUE)
    q = P("b", 830, 350)
    out += text(q[0], q[1] + 1.2, "GAIN", 3.7, kerning=0.1)
    g = [(-135 + 270 * v / 24, str(v) if v != 24 else "+24") for v in (0, 3, 6, 9, 12, 18, 24)]
    out += scale("gain", 12.0, g, dots=[-135 + 270 * v / 24 for v in range(0, 25, 3)], size=3.2, lab=3.4)
    p = pos("gain")
    out += text(p[0], P("b", 0, 348)[1] + 1.0, "dB", 3.0, BLUE) + text(p[0], P("b", 0, 368)[1] + 1.2, "GAIN", 3.9, kerning=0.1)
    m = [(-135 + 270 * v / 100, str(v)) for v in (0, 20, 40, 60, 80, 100)]
    out += scale("mix", 12.0, m, dots=[-135 + 27 * i for i in range(11)], size=3.2, lab=3.4)
    p = pos("mix")
    out += text(p[0], P("b", 0, 348)[1] + 1.0, "%comp", 3.0, BLUE) + text(p[0], P("b", 0, 368)[1] + 1.2, "MIX", 3.9, kerning=0.1)
    q = P("b", 1122, 135)
    out += text(q[0], q[1] + 1.2, "IN", 3.4)
    q = P("b", 1242, 135)
    out += text(q[0], q[1] + 1.2, "BYP", 3.4)
    q = P("b", 1140, 172)
    out += text(q[0], q[1] + 1.8, "×", 5.0, BLUE)
    q = P("b", 1140, 218)
    out += text(q[0], q[1] + 1.4, "||", 4.0, BLUE)
    q = P("b", 1120, 342)
    out += text(q[0], q[1] + 1.2, "BLEND", 3.7, kerning=0.1)

    # ---- the METER section
    for i, label in enumerate(("GR", "OUT", "IN")):
        q = P("c", 832, (123, 170, 217)[i])
        out += text(q[0] + 4.2, q[1] + 1.3, label, 3.4, anchor="start")
    q = P("c", 850, 323)
    out += text(q[0], q[1] + 1.0, "source", 2.9, BLUE)
    q = P("c", 850, 350)
    out += text(q[0], q[1] + 1.2, "METER", 3.7, kerning=0.1)

    # ---- the right end: the wordmark text (no logo artwork), the power light and button
    q = P("c", 1090, 325)
    out += text(q[0], q[1] + 4.6, "2500+", 13.0, font=SERIF)
    q = P("c", 1088, 378)
    out += text(q[0], q[1] + 1.0, "BUS COMPRESSOR", 4.3, font=SERIF)
    q = P("c", 1233, 203)
    out += ellipse(q, 2.1, 2.1, "#06121f", "#103a70", 0.4) + ellipse(q, 1.5, 1.5, "#3d8dff") + ellipse((q[0] - 0.3, q[1] - 0.4), 0.55, 0.55, "#d6e8ff")
    q = P("c", 1235, 282)
    out += ellipse(q, 5.2, 5.2, "#050506", "#2b2b2f", 0.5) + ellipse(q, 3.3, 3.3, "#151517") + ellipse((q[0] + 0.4, q[1] + 0.2), 1.6, 1.6, "#0a0a0b")
    for q in (P("c", 1370, 120), P("c", 1370, 288)):
        out += ellipse(q, 3.2, 3.2, "#060607", "#2a2a2d", 0.5) + ellipse(q, 1.7, 1.7, "#16161a")
    return out


def back():
    out = text(W / 2, 12, "2500+  REAR", 5.0, "#c8ccce", kerning=1.0)
    return out


def render(name, mvg, top, bottom):
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "..", "..", "assets", "api2500")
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
    out = os.path.join(here, "..", "..", "assets", "api2500", name)
    with tempfile.TemporaryDirectory() as tmp:
        draw = os.path.join(tmp, "b.mvg")
        with open(draw, "w") as f:
            f.write(mvg)
        subprocess.run(["magick", "-size", size, "xc:none", "-draw", f"@{draw}", "-strip", out], check=True)


render("front.svg", front(), PLATE, PLATE)
render("back.svg", back(), "#2e3033", "#232527")
for name, lit in (("flip.png", False), ("flip_lit.png", True)):
    plate, ink = ("#e7c46a", "#2a2418") if lit else ("#2b2d30", "#c9cdcf")
    png(name, "22x14", f"fill '{plate}'\nstroke '#000000'\nstroke-width 1\nroundrectangle 0.5,0.5 21.5,13.5 3,3\n"
        f"fill none\nstroke '{ink}'\nstroke-width 1.4\npath 'M 6,9.5 A 5,4 0 1,1 15,9.5'\n"
        f"fill '{ink}'\nstroke none\npolygon 13,7.5 17.5,9 14.5,12.2\n")


def r1(p):
    return (round(p[0], 1), round(p[1], 1))


print("places for panels/api2500.rs (x, y):")
for k in KNOBS:
    print(" ", k, r1(pos(k)))
for k, v in {"threshold LED": P("a", 378, 125), "KNEE": P("b", 62, 283), "THRUST": P("b", 195, 283), "TYPE": P("b", 325, 283),
             "SHAPE": P("b", 695, 283), "MANUAL": P("b", 830, 283), "IN": P("b", 1122, 88), "BYP": P("b", 1242, 88),
             "BLEND": P("b", 1120, 283), "METER": P("c", 850, 285)}.items():
    print(" ", k, r1(v))
for k, (c, x, ys) in {"KNEE LEDs": ("b", 50, (125, 172, 218)), "THRUST LEDs": ("b", 180, (125, 172, 218)), "TYPE LEDs": ("b", 312, (172, 218)),
                      "SHAPE LEDs": ("b", 682, (172, 215)), "BLEND LEDs": ("b", 1108, (172, 218)), "METER LEDs": ("c", 832, (123, 170, 217))}.items():
    print(" ", k, [r1(P(c, x, y)) for y in ys])
print("  VU faces", [r1(w) for w in vu_places()], VU_WIN)
