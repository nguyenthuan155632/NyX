# Shapes and places. Every pair is (at 300, at 900).

XMAX = {b: pair(lambda m: box(at(b), m).xMax) for b in "ouOU"}
CENTRE = {}   # where marks above stand: the middle of the font's own circumflex on this letter
for b in "aeiouyAEIOUY":
    comp = lambda m: ends[m]["glyf"][at(unicodedata.normalize("NFC", b + "\u0302"))].components[-1]
    CENTRE[b] = pair(lambda m: comp(m).x + (box("uni0302", m).xMin + box("uni0302", m).xMax) / 2)

# Marks for one tone, drawn like the font's own.
def hook(cx, foot, w, h, t):
    """The hook above: the bow of the question mark on a short stem."""
    def outlines(m):
        W, H, T, x, y = w[m], h[m], t[m], cx[m], foot[m]
        l, r = x - W / 2 + T / 2, x + W / 2 - T / 2
        top = y + H - T / 2
        mid = (l + r) / 2
        rx, ry = (r - l) / 2, (r - l) * (.38, .34)[m]
        c = .7071
        return stroke([
            (l + rx * .04, top - ry * 1.02, .16, 1, T * .94),
            (mid - rx * c * .96, top - ry * (1 - c), rx, ry, T * .94),
            (mid, top, 1, 0, T * .96),
            (mid + rx * c, top - ry * (1 - c), rx, -ry, T),
            (r, top - ry, 0, -1, T),
            (mid + rx * c, top - ry * (1 + c), -rx, -ry, T),
            (mid, y + H * .06, 0, -1, T * .90),
            (mid, y, 0, -1, T * .90),
        ])
    return outlines

draw("uni0309", hook((163, 212), (572, 548), (154, 256), (154, 214), (49, 90)))
DOT_Y = pair(lambda m: (-96, -56)[m] - box("uni0307", m).yMax)
dot_w = pair(lambda m: box("uni0307", m).xMax)
compose("uni0323", [("uni0307", (0, 0), DOT_Y)], (0, 0), own_metrics=False, mark=True)

# Smaller marks for letters with two of them.
draw("circumflex.viet", poly(
    ((-146, -190), (586, 560)), ((-38, -80), (700, 698)), ((38, 80), (700, 698)), ((146, 190), (586, 560)),
    ((72, 50), (586, 560)), ((0, 0), (658, 612)), ((-72, -50), (586, 560))))
draw("acute.viet", poly(
    ((-74, -112), (0, 0)), ((12, -12), (112, 128)), ((88, 140), (112, 128)), ((-6, 28), (0, 0))))
draw("grave.viet", poly(
    ((74, 112), (0, 0)), ((-12, 12), (112, 128)), ((-88, -140), (112, 128)), ((6, -28), (0, 0))))
draw("hook.viet", hook((0, 0), (0, 0), (138, 222), (138, 188), (44, 76)))
draw("tilde.viet", scaled("tildecomb", (.90, .86), (.86, .80), (0, 0)))
draw("breve.viet", scaled("uni0306", (.92, .90), (.88, .86), (572, 545)))

# Horns.
def horn(root, tip, t):
    """A quarter of an ellipse out of the letter, level at the root and upright at the tip, where it is widest."""
    def outlines(m):
        (x0, y0), (x1, y1), (a, b, c) = root[m], tip[m], t[m]
        rx, ry, q = x1 - x0, y1 - y0, .7071
        return stroke([(x0, y0, 1, 0, a), (x0 + rx * q, y1 - ry * q, rx, ry, b), (x1, y1, 0, 1, c)])
    return outlines

U_, UU = XMAX["u"], XMAX["U"]
draw("horn.o", horn(((440, 424), (470, 402)), ((556, 604), (600, 604)), ((36, 44, 51), (84, 102, 112))))
draw("horn.u", horn(((U_[0] - 30, 474), (U_[1] - 60, 448)), ((U_[0] + 66, 616), (U_[1] + 72, 620)),
                    ((36, 44, 51), (84, 102, 112))))
draw("horn.O", horn(((606, 592), (650, 564)), ((732, 786), (790, 782)), ((38, 47, 54), (90, 108, 118))))
draw("horn.U", horn(((UU[0] - 30, 673), (UU[1] - 60, 645)), ((UU[0] + 72, 822), (UU[1] + 78, 822)),
                    ((38, 47, 54), (90, 108, 118))))
WIDER = {"o": (26, 66), "u": (40, 84), "O": (22, 60), "U": (52, 104)}

adv = lambda name: pair(lambda m: ends[m]["hmtx"][name][0])
ZERO = (0, 0)
compose("uni031B", [("horn.u", pair(lambda m: -adv("u")[m]), ZERO)], ZERO, own_metrics=False, mark=True)

# Places.
CAP = lambda b: (170, 170) if b == "Y" else (170, 200)
CAP2 = (150, 176)           # letters with two marks above sit a little lower
TILDE = (23, 5)             # the font's own tilde stands this far right of the middle
TONES = {"\u0300": "gravecomb", "\u0301": "acutecomb", "\u0309": "uni0309", "\u0303": "tildecomb"}
VIET = {"\u0300": "grave.viet", "\u0301": "acute.viet", "\u0309": "hook.viet", "\u0303": "tilde.viet"}
SHIFT = (-34, -54)          # the circumflex makes room for the tone at its right
BESIDE = {"\u0301": ((158, 246), (696, 678)), "\u0300": ((118, 192), (699, 682)),
          "\u0309": ((134, 226), (676, 652))}
DOT_X = {"y": (124, 206), "Y": (0, 0)}

new_letters = {}   # code point -> (glyph, letter without its new parts, for kerning)
for code in [0x128, 0x129, 0x168, 0x169, 0x1A0, 0x1A1, 0x1AF, 0x1B0, *range(0x1EA0, 0x1EFA)]:
    if code in cmap:   # Ỳ and ỳ
        continue
    nfd = unicodedata.normalize("NFD", chr(code))
    b, marks = nfd[0], set(nfd[1:])
    cap, cx = b.isupper(), CENTRE[b]
    horned, dot = "\u031b" in marks, "\u0323" in marks
    shape = next((m for m in "\u0302\u0306" if m in marks), None)
    tone = next((m for m in TONES if m in marks), None)
    above = shape or tone
    body = "dotlessi" if b == "i" and above else at(b)
    parts, advance = [(body, ZERO, ZERO)], adv(at(b))
    if horned:
        parts.append(("horn." + b, ZERO, ZERO))
        advance = plus(advance, WIDER[b])
    up = (CAP2 if shape and tone else CAP(b)) if cap else ZERO
    place = lambda mark, x, y: parts.append((mark, x, y))
    if shape and tone:
        if shape == "\u0302" and tone in BESIDE:
            x = plus(cx, SHIFT)
            place("circumflex.viet", x, up)
            place(VIET[tone], plus(x, BESIDE[tone][0]), plus(BESIDE[tone][1], up))
        elif shape == "\u0302":
            place("circumflex.viet", cx, up)
            place(VIET[tone], cx, plus((728, 722), up))
        else:
            place("breve.viet", cx, up)
            y = {"\u0303": (728, 718), "\u0309": (704, 698)}.get(tone, (724, 716))
            x = {"\u0301": (14, 6), "\u0300": (-14, -6)}.get(tone, ZERO)
            place(VIET[tone], plus(cx, x), plus(y, up))
    elif above:
        slim = b in "iI" and tone == "\u0303"   # the full tilde would lie over the letters beside an i
        mark = {"\u0302": "uni0302", "\u0306": "uni0306"}.get(shape) or TONES[tone]
        model = unicodedata.normalize("NFC", b + above)
        ready = len(model) == 1 and ord(model) in cmap and ends[0]["glyf"][at(model)].isComposite()
        if slim:
            place("tilde.viet", cx, plus((580, 556), up))
        elif ready:   # the place the font itself gives this mark
            comp = lambda m: ends[m]["glyf"][at(model)].components[-1]
            place(mark, pair(lambda m: comp(m).x), pair(lambda m: comp(m).y))
        elif mark == "acutecomb":   # acutes on capitals are outlines in the font; the others stand here from the grave
            grave = at(unicodedata.normalize("NFC", b + "\u0300"))
            comp = lambda m: ends[m]["glyf"][grave].components[-1]
            place(mark, pair(lambda m: comp(m).x - (40, 120)[m]), up)
        else:
            mid = pair(lambda m: (box(mark, m).xMin + box(mark, m).xMax) / 2 if mark != "uni0309" else (163, 212)[m])
            nudge = TILDE if mark == "tildecomb" else ZERO
            place(mark, pair(lambda m: cx[m] - mid[m] + nudge[m]), up)
    if dot:
        x = plus(cx, DOT_X.get(b, ZERO))
        place("uni0323", pair(lambda m: x[m] - dot_w[m] / 2), ZERO)
    name = "uni%04X" % code
    compose(name, parts, advance, own_metrics=not horned)
    near = at(b) if not above else at(unicodedata.normalize("NFC", b + "\u0302"))
    new_letters[code] = (name, near, horned)

# The dong sign: the d with a stroke, on a line.
d = at("đ")
draw("dong.bar", poly(((90, 60), (-140, -190)), ((90, 60), (-86, -62)), ((507, 560), (-86, -62)), ((507, 560), (-140, -190))),
     mark=False)
compose("dong", [(d, ZERO, ZERO), ("dong.bar", ZERO, ZERO)], adv(d))
