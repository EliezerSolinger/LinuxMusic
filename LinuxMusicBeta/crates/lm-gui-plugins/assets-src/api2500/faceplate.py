#!/usr/bin/env python3
"""The API 2500+ stereo bus compressor's front panel, drawn in vector (ImageMagick's MVG) from the manufacturer's own
front-panel drawing in the 2500+ operator's manual (API, "2500+ Stereo Bus Compressor Operator's Manual", rev. 23-01-09,
section 3.0 Overview) and, for the legends and the positions of the stepped controls, the 50th Anniversary Edition's
manual (rev. 19-07-18) which draws the same sections: 2U, black plate; the COMPRESSOR section (THRESH with its red
over-threshold LED, ATTACK, RATIO, RELEASE and its VARIABLE knob), TONE (the KNEE, THRUST and TYPE buttons, each with its
LEDs), LINK (L/R LINK and SHAPE), OUTPUT (MANUAL make-up GAIN, GAIN, IN, BYP, BLEND, MIX), the two VU meters, and the VU
section (the METER source button: GR, OUT, IN).
No photograph of the unit with a free licence exists (Wikimedia Commons has the unit only in wide rack shots), so
nothing here is copied from a photograph: the layout was measured from the manual's drawing (the proportions of the
sections along the width; the drawing is shorter than the real 2U, so the heights are spread over the 2U) and redrawn;
the manufacturer's logo (the "api" mark) is not reproduced.
The stepped controls are at their real positions: ATTACK, RATIO, RELEASE and L/R LINK have seven positions 35 degrees
apart from -105 to +105 (the top is the 4th); THRESH, GAIN and MIX are continuous over +-135 degrees, THRESH
turning the other way (+20 at the left); the VARIABLE release is logarithmic from 50 ms to 3 s.
What the unit does not draw (the plugin's own choices): TRANSFORMER and the reference unit are on the back
(panels/api2500.rs). Rendered at twice its size and wrapped in an SVG that GPUI draws at the screen's scale.

The panel is a 2U rack unit: 760 x 140 logical pixels. What moves is drawn live by the panel; the places here are
shared with it (run with `python3 faceplate.py`; it prints the places the panel's constants repeat).
"""

import base64
import math
import os
import subprocess
import tempfile

W, H, S = 760, 140, 2
SANS = "/System/Library/Fonts/Helvetica.ttc"
BOLD = "/System/Library/Fonts/Supplemental/Arial Bold.ttf"
WHITE = "#f2f2f0"
BLUE = "#2a86f0"
GREY = "#8c8c8a"

# The manual's drawing, in its own pixels at 300 dpi (x from the plate's left edge, y from its top), to the panel's
SX, SY = 0.322, 0.53


def X(x):
    return round((x - 18) * SX, 1)


def Y(y):
    return round((y - 8) * SY, 1)


def s(v):
    return v * S


def text(x, y, t, size, fill=WHITE, font=SANS, anchor="middle", kerning=0.0):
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


# The manual's places (crop pixels, the plate's x from 18)
KNOBS = {
    "thresh": (105, 180),
    "attack": (250, 178),
    "ratio": (400, 180),
    "release": (550, 178),
    "variable": (700, 180),
    "link": (1130, 175),
    "gain": (1425, 182),
    "mix": (1615, 182),
}
BIG, SMALL = 12.0, 9.5  # the knob bodies' radii


def pos(name):
    x, y = KNOBS[name]
    return (X(x), Y(y))


SEVEN = [-105 + 35 * i for i in range(7)]


def scale(name, radius, marks, dots=None, size=4.2):
    """marks: (angle, label); dots: the angles of the little blue dots"""
    c = pos(name)
    out = ""
    for a in dots if dots is not None else [m[0] for m in marks]:
        out += dot(polar(c, a, radius), 0.7, BLUE)
    for a, label in marks:
        if label:
            p = polar(c, a, radius + 3.9)
            out += text(p[0], p[1] + 1.4, label, size, anchor="middle")
    return out


def switch_legends():
    """The buttons' LEDs and legends"""
    return ""


def vu_face(x0, y0, w, h):
    """A VU meter's cream window: the arc, the marks, the red zone beyond 0 VU"""
    out = f"fill '#f6f1bd'\nstroke '#262626'\nstroke-width {s(0.6)}\nrectangle {s(x0)},{s(y0)} {s(x0 + w)},{s(y0 + h)}\n"
    pivot = (x0 + w / 2, y0 + h + 18)
    r = 56.0

    def defl(vu):
        return 10 ** (vu / 20.0) / 10 ** (3 / 20.0)

    def ang(vu):
        return -42 + 84 * defl(vu)

    # the arc: black up to 0 VU, red from 0 to +3
    steps = 60
    prev = None
    for i in range(steps + 1):
        vu = -20 + 23 * i / steps
        p = polar(pivot, ang(vu), r)
        if prev is not None:
            color = "#d83a2a" if vu > 0 else "#1a1a1a"
            wd = 2.2 if vu > 0 else 0.7
            out += line(prev, p, wd, color)
        prev = p
    for vu, label in [(-20, "20"), (-10, "10"), (-7, "7"), (-5, "5"), (-3, "3"), (-2, "2"), (-1, "1"), (0, "0"), (1, "1"),
                      (2, "2"), (3, "3")]:
        a = ang(vu)
        color = "#d83a2a" if vu >= 0 else "#1a1a1a"
        out += line(polar(pivot, a, r - 3.5), polar(pivot, a, r + 1), 0.7, color)
        p = polar(pivot, a, r - 8)
        out += text(p[0], p[1] + 1.4, label, 3.6, color, font=BOLD)
    out += text(x0 + w / 2, y0 + h * 0.80, "VU", 6.0, "#1a1a1a")
    out += text(x0 + 6, y0 + 9, "-", 6.0, "#1a1a1a") + text(x0 + w - 6, y0 + 9, "+", 6.0, "#d83a2a")
    return out


def front():
    out = ""
    # the sections' outlines
    boxes = {"COMPRESSOR": (30, 790, 275), "TONE": (795, 1055, 925), "LINK": (1060, 1290, 1175),
             "OUTPUT": (1296, 1690, 1370), "VU": (2268, 2372, 2320)}
    for name, (a, b, tx) in boxes.items():
        out += (f"fill none\nstroke '{GREY}'\nstroke-width {s(0.7)}\nroundrectangle {s(X(a))},{s(Y(20))} "
                f"{s(X(b))},{s(Y(255))} {s(5)},{s(5)}\n")
        anchor = "start" if name == "OUTPUT" else "middle"
        out += text(X(tx) if name != "OUTPUT" else X(1320), Y(47) + 3, name, 8.2, anchor=anchor, kerning=0.4)
    # the screws
    for x, y in ((8, 8), (W - 8, 8), (8, H - 8), (W - 8, H - 8)):
        out += dot((x, y), 2.6, "#1a1a1a") + line((x - 1.6, y), (x + 1.6, y), 0.5, "#555")

    # ---- THRESH: +20 at the left, -20 at the right, a dot every 4 dB
    def th(v):
        return -135 + 270 * (20 - v) / 40
    out += scale("thresh", 12.6, [(th(v), l) for v, l in ((20, "+20"), (8, "+8"), (0, "0"), (-4, "-4"), (-12, "-12"), (-20, "-20"))],
                 dots=[th(v) for v in range(20, -21, -4)], size=4.0)
    p = pos("thresh")
    out += text(p[0], Y(215) + 4, "dB", 3.8, BLUE) + text(p[0], Y(230) + 4.5, "THRESH", 5.0, kerning=0.2)
    # the over-threshold LED's place is the panel's
    # ---- ATTACK, RATIO, RELEASE: seven positions
    out += scale("attack", 15.8, list(zip(SEVEN, [".03", ".1", ".3", "1", "3", "10", "30"])))
    p = pos("attack")
    out += text(p[0], Y(215) + 4, "m/sec", 3.8, BLUE) + text(p[0], Y(230) + 4.5, "ATTACK", 5.0, kerning=0.2)
    out += scale("ratio", 15.8, list(zip(SEVEN, ["1.5", "2", "3", "4", "6", "10", "∞"])))
    p = pos("ratio")
    out += text(p[0], Y(215) + 4, "x:1", 3.8, BLUE) + text(p[0], Y(230) + 4.5, "RATIO", 5.0, kerning=0.2)
    out += scale("release", 15.8, list(zip(SEVEN, [".05", ".1", ".2", ".5", "1", "2", ""])))
    p = pos("release")
    out += text(p[0], Y(215) + 4, "sec", 3.8, BLUE) + text(p[0], Y(230) + 4.5, "RELEASE", 5.0, kerning=0.2)
    # the VARIABLE bracket from the seventh position
    seventh = polar(p, SEVEN[6], 19.0)
    v = pos("variable")
    out += poly([(seventh[0] + 2.0, seventh[1] + 1.0), (seventh[0] + 2.0, Y(238) + 2), (v[0] - 13, Y(238) + 2)], 0.6, BLUE)
    out += text(v[0] + 1, Y(238) + 4.8, "VARIABLE", 4.6, kerning=0.2)

    # VARIABLE: 50 ms to 3 s, logarithmic over +-135 degrees
    def var(t):
        return -135 + 270 * math.log(t / 0.05) / math.log(60)
    out += scale("variable", 12.6, [(var(t), l) for t, l in ((0.05, "50m"), (0.15, ".15s"), (0.25, ".25s"), (0.75, ".75s"), (1.5, "1.5s"), (3.0, "3s"))],
                 dots=[-135 + 27 * i for i in range(11)], size=3.6)
    out += text(v[0], Y(215) + 4, "sec", 3.6, BLUE)

    # ---- the TONE legends: the LEDs' rows, the names under the buttons
    for x, y0, labels in ((827, 86, ("HARD", "MED", "SOFT")), (912, 86, ("LOUD", "MED", "NORM"))):
        for i, label in enumerate(labels):
            out += text(X(x) + 5.4, Y(y0 + 31 * i) + 3.6, label, 4.4, anchor="start")
    for i, label in enumerate(("NEW", "OLD")):
        out += text(X(998) + 5.4, Y(117 + 31 * i) + 3.6, label, 4.4, anchor="start")
    out += text(X(998) + 5.4, Y(117) + 7.6, "F FWD", 3.0, BLUE, anchor="start") + text(X(998) + 5.4, Y(148) + 7.6, "F BACK", 3.0, BLUE, anchor="start")
    # the knee curves beside the KNEE LEDs, the THRUST slopes beside the THRUST LEDs
    kx = X(797)
    out += poly([(kx, Y(86) + 2.5), (kx + 3, Y(86) + 2.5), (kx + 3, Y(86) - 0.5), (kx + 5.0, Y(86) - 2.0)], 0.5, BLUE)
    out += poly([(kx, Y(117) + 2.5), (kx + 2, Y(117) + 2.5), (kx + 3.5, Y(117) + 1.0), (kx + 4.5, Y(117) - 1.2), (kx + 5.5, Y(117) - 2.0)], 0.5, BLUE)
    out += poly([(kx, Y(148) + 2.5), (kx + 1.2, Y(148) + 2.5), (kx + 3, Y(148) + 1.5), (kx + 5.0, Y(148) - 1.0), (kx + 6.0, Y(148) - 2.0)], 0.5, BLUE)
    tx = X(888)
    out += line((tx, Y(86) + 2.5), (tx + 6, Y(86) - 2.5), 0.5, BLUE)
    out += poly([(tx, Y(117) + 2.0), (tx + 1.5, Y(117) + 0.0), (tx + 4, Y(117) + 0.0), (tx + 6, Y(117) - 2.0)], 0.5, BLUE)
    for x, top, name in ((840, "thresh", "KNEE"), (920, "detector", "THRUST"), (1005, "tone", "TYPE")):
        out += text(X(x), Y(222) + 2.4, top, 3.4, BLUE) + text(X(x), Y(237) + 3.6, name, 4.8, kerning=0.2)
    out += text(X(920) + 9.3, Y(237) + 1.6, "®", 2.6)

    # ---- LINK
    out += scale("link", 15.8, list(zip(SEVEN, ["IND", "50", "60", "70", "80", "90", "100"])))
    p = pos("link")
    out += text(p[0], Y(215) + 4, "percent", 3.8, BLUE) + text(p[0], Y(232) + 4, "L/R LINK", 5.0, kerning=0.2)
    out += text(X(1240) + 5.4, Y(115) + 3.6, "FAST", 4.4, anchor="start") + text(X(1240) + 5.4, Y(147) + 3.6, "SLOW", 4.4, anchor="start")
    out += text(X(1250), Y(222) + 2.4, "filter", 3.4, BLUE) + text(X(1250), Y(237) + 3.6, "SHAPE", 4.8, kerning=0.2)
    # ---- OUTPUT
    out += text(X(1335), Y(153) + 3, "MANUAL", 4.4, BLUE) + text(X(1335), Y(222) + 2.4, "make-up", 3.4, BLUE)
    out += text(X(1335), Y(237) + 3.6, "GAIN", 4.8, kerning=0.2)
    g = [(-135 + 270 * v / 24, str(v) if v != 24 else "+24") for v in (0, 3, 6, 9, 12, 18, 24)]
    out += scale("gain", 12.6, g, dots=[-135 + 270 * v / 24 for v in range(0, 25, 3)], size=4.0)
    p = pos("gain")
    out += text(p[0], Y(215) + 4, "dB", 3.6, BLUE) + text(p[0], Y(230) + 4.5, "GAIN", 4.8, kerning=0.2)
    m = [(-135 + 270 * v / 100, str(v)) for v in (0, 20, 40, 60, 80, 100)]
    out += scale("mix", 12.6, m, dots=[-135 + 27 * i for i in range(11)], size=4.0)
    p = pos("mix")
    out += text(p[0], Y(215) + 4, "%comp", 3.6, BLUE) + text(p[0], Y(230) + 4.5, "MIX", 4.8, kerning=0.2)
    out += text(X(1525), Y(92) + 3, "IN", 4.8, kerning=0.2) + text(X(1605), Y(92) + 3, "BYP", 4.8, kerning=0.2)
    out += text(X(1525) + 5.5, Y(115) + 1.6, "×", 6.0, BLUE, anchor="start") + text(X(1525) + 5.5, Y(147) + 1.6, "||", 5.0, BLUE, anchor="start", font=BOLD)
    out += text(X(1525), Y(237) + 3.6, "BLEND", 4.8, kerning=0.2)
    # ---- the VU meters and the METER section
    for x0, name in ((1710, "l"), (1997, "r")):
        hx = X(x0 - 15)
        out += f"fill '#3a3a3a'\nstroke '#161616'\nstroke-width {s(0.6)}\nrectangle {s(hx)},{s(Y(18))} {s(hx + 90)},{s(Y(257))}\n"
        out += vu_face(X(x0), Y(30), 80, 64)
        out += dot((hx + 45, Y(220)), 2.4, "#141414") + line((hx + 43.6, Y(220) - 1.4), (hx + 46.4, Y(220) + 1.4), 0.6, "#777")
    for i, label in enumerate(("GR", "OUT", "IN")):
        out += text(X(2305) + 5.4, Y((86, 116, 147)[i]) + 3.6, label, 4.4, anchor="start")
    out += text(X(2312), Y(217) + 4, "source", 3.4, BLUE) + text(X(2312), Y(232) + 4, "METER", 4.8, kerning=0.2)
    return out


def back():
    out = text(W / 2, 20, "2500+  REAR", 6.0, "#c8ccce", kerning=1.0)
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


render("front.svg", front(), "#161617", "#0e0e0f")
render("back.svg", back(), "#2e3033", "#232527")
for name, lit in (("flip.png", False), ("flip_lit.png", True)):
    plate, ink = ("#e7c46a", "#2a2418") if lit else ("#2b2d30", "#c9cdcf")
    png(name, "22x14", f"fill '{plate}'\nstroke '#000000'\nstroke-width 1\nroundrectangle 0.5,0.5 21.5,13.5 3,3\n"
        f"fill none\nstroke '{ink}'\nstroke-width 1.4\npath 'M 6,9.5 A 5,4 0 1,1 15,9.5'\n"
        f"fill '{ink}'\nstroke none\npolygon 13,7.5 17.5,9 14.5,12.2\n")

print("places for panels/api2500.rs:")
for k in KNOBS:
    print(" ", k, pos(k))
for k, v in {"threshold LED": (102, 85), "KNEE": (840, 188), "THRUST": (920, 188), "TYPE": (1005, 188), "SHAPE": (1250, 188),
             "MANUAL": (1335, 188), "IN": (1525, 65), "BYP": (1605, 65), "BLEND": (1525, 188), "METER": (2312, 188)}.items():
    print(" ", k, (X(v[0]), Y(v[1])))
print("  VU faces", X(1710), Y(30), X(1997), Y(30))
