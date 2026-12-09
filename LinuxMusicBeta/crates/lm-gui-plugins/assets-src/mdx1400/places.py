# Places of the MDX1400's panel (logical px), from the front strip of the maker's view: thirds of a 2x crop
def X(i, vx):
    return (vx / 0.827 + 1322 * i) * 0.19165
def Y(vy):
    return ((219 + vy / 0.827 / 2) - 237) * 0.4
KNOB_Y = Y(240)
TOP_Y, BOT_Y, LED_Y = Y(165), Y(272), Y(93)
KNOBS = []
BUTTONS = []
for c, (exp, thr, ratio, atk, rel, out, proc) in enumerate([
    ((0, 245), (0, 535), (0, 712), (0, 890), (0, 1070), (1, 165), (1, 360)),
    ((1, 575), (1, 850), (1, 1030), (2, 115), (2, 300), (2, 485), (2, 690)),
]):
    n = c + 1
    for key, (i, vx), marks, name in (
        ("expThreshold", exp, ["OFF", "35", "-20", "-10", "0", "+10"], "THRESHOLD"),
        ("threshold", thr, ["-40", "-30", "-20", "-10", "0", "+10", "+20"], "THRESHOLD"),
        ("ratio", ratio, ["1", "1.5", "2", "2.5", "5", "8", "∞"], "RATIO"),
        ("attack", atk, ["0.1", "1", "10", "50", "100", "200"], "ATTACK"),
        ("release", rel, ["0.05", "0.3", "0.5", "1", "2", "4"], "RELEASE"),
        ("output", out, ["-20", "-10", "0", "+10", "+20"], "OUTPUT"),
        ("process", proc, ["OFF", "2", "3", "4", "6"], "PROCESS"),
    ):
        KNOBS.append((f"{key}{n}", X(i, vx), marks, name))
b1 = [("expSlow", (0, 343), BOT_Y, 2, "RELEASE"), ("scExt", (0, 443), TOP_Y, -1, "SC EXT"), ("scMon", (0, 443), BOT_Y, -1, "SC MON"),
      ("interactive", (0, 625), TOP_Y, 1, "INTERACTIVE"), ("scFilter", (0, 625), BOT_Y, 2, "SC FILTER"), ("auto", (0, 985), BOT_Y, 2, "AUTO"),
      ("ioMeter", (1, 255), TOP_Y, 1, "I/O METER"), ("engaged", (1, 255), BOT_Y, 1, "IN/OUT")]
b2 = [("expSlow", (1, 668), BOT_Y, 2, "RELEASE"), ("scExt", (1, 762), TOP_Y, -1, "SC EXT"), ("scMon", (1, 762), BOT_Y, -1, "SC MON"),
      ("interactive", (1, 942), TOP_Y, 1, "INTERACTIVE"), ("scFilter", (1, 942), BOT_Y, 2, "SC FILTER"), ("auto", (2, 205), BOT_Y, 2, "AUTO"),
      ("ioMeter", (2, 565), TOP_Y, 1, "I/O METER"), ("engaged", (2, 565), BOT_Y, 1, "IN/OUT")]
for n, bs in ((1, b1), (2, b2)):
    for key, (i, vx), y, light, name in bs:
        BUTTONS.append((f"{key}{n}", X(i, vx), y, light, name))
BUTTONS.append(("couple", X(1, 467), BOT_Y, 3, "COUPLE"))
# LEDs: each channel's threshold pair, its gain reduction row (30 ... 1) and its level row (-30 ... +18)
GR = ["30", "27", "24", "21", "18", "15", "12", "9", "6", "4", "2", "1"]
LEVEL = ["-30", "-24", "-18", "-12", "-6", "-3", "0", "+3", "+6", "+9", "+12", "+18"]
LEDS = {
    1: {"thr": [X(0, 243), X(0, 270)], "gr": [X(0, 548) + k * 30.4 / 0.827 * 0.19165 for k in range(12)],
        "level": [X(1, -2) + k * 30.0 / 0.827 * 0.19165 for k in range(12)]},
    2: {"thr": [X(1, 565), X(1, 595)], "gr": [X(1, 868) + k * 30.4 / 0.827 * 0.19165 for k in range(12)],
        "level": [X(2, 318) + k * 30.2 / 0.827 * 0.19165 for k in range(12)]},
}
SECTIONS = [("EXPANDER / GATE", X(0, 205), X(0, 410)), ("COMPRESSOR / LIMITER", X(0, 415), X(1, 300)), ("ENHANCER", X(1, 305), X(1, 415)),
            ("", X(1, 425), X(1, 515)), ("EXPANDER / GATE", X(1, 520), X(1, 710)), ("COMPRESSOR / LIMITER", X(1, 720), X(2, 615)),
            ("ENHANCER", X(2, 625), X(2, 770))]
WINDOWS = [(X(0, 200), X(0, 905)), (X(0, 1060), X(1, 415)), (X(1, 520), X(2, 130)), (X(2, 300), X(2, 740))]
POWER = (X(2, 825), Y(175))
