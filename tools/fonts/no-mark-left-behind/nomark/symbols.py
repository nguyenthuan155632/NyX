"""Symbols of No Mark Left Behind: boxes, blocks, stars, arrows, shapes, braille.

`build(m)` returns codepoint -> Glyph. Everything is one cell wide, upright,
and drawn from line skeletons and simple solids, so the weight follows
`m.stroke`. Three heights matter:

    AXIS  300  arrows, mathematics
    CAPM  345  full-size shapes, boxes to tick
    XMID  265  record dot, transport signs, small shapes
    STAR  285  the star family (one centre, one outer radius)

Box drawing is centred on the cell itself (300, 350).
"""
import math
import unicodedata

from shapely import affinity
from shapely.geometry import (GeometryCollection, LineString, MultiPolygon,
                              Point, Polygon, box)
from shapely.ops import unary_union

from nomark.metrics import Glyph, Metrics

W, BOT, TOP = 600, -250, 950
CX, CY = 300, 350
AXIS, CAPM, XMID, STAR = 300, 345, 265, 285
STAR_R = 268
CELL = box(0, BOT, W, TOP)
QS = 32

OUT: dict = {}


# ---------------------------------------------------------------- helpers

def U(*gs):
    return unary_union([g for g in gs if g is not None and not g.is_empty])


def disc(x, y, r):
    return Point(x, y).buffer(r, quad_segs=QS)


def ring(x, y, r, w):
    """Ring with outer radius r and thickness w."""
    return disc(x, y, r).difference(disc(x, y, r - w))


def soft(g, r):
    """Round the convex corners by r."""
    return g.buffer(-r, quad_segs=QS, join_style="mitre", mitre_limit=20
                    ).buffer(r, quad_segs=QS)


def line(pts, w, cap="flat", join="mitre", r=None):
    g = LineString(pts).buffer(w / 2, quad_segs=QS, cap_style=cap,
                               join_style=join, mitre_limit=10)
    if cap == "flat":
        g = soft(g, w * 0.14 if r is None else r) if r != 0 else g
    return g


def arc(cx, cy, rx, a0, a1, ry=None, n=96):
    ry = rx if ry is None else ry
    return [(cx + rx * math.cos(math.radians(a0 + (a1 - a0) * i / n)),
             cy + ry * math.sin(math.radians(a0 + (a1 - a0) * i / n)))
            for i in range(n + 1)]


def bez(p0, p1, p2, p3, n=48):
    out = []
    for i in range(n + 1):
        t = i / n
        a, b, c, d = (1-t)**3, 3*t*(1-t)**2, 3*t*t*(1-t), t**3
        out.append((a*p0[0]+b*p1[0]+c*p2[0]+d*p3[0],
                    a*p0[1]+b*p1[1]+c*p2[1]+d*p3[1]))
    return out


def hollow(g, w):
    return g.difference(g.buffer(-w, join_style="mitre", mitre_limit=20))


def mirror(g, x=CX):
    return affinity.scale(g, -1, 1, origin=(x, 0))


def flip(g, y):
    return affinity.scale(g, 1, -1, origin=(0, y))


def turn(g, a, x, y):
    return affinity.rotate(g, a, origin=(x, y))


def put(cp, geom, name=None):
    OUT[cp] = (geom, name)


def even(v):
    return 2 * round(v / 2)


# ------------------------------------------------------------ box drawing

DIRS = {"LEFT": ("L",), "RIGHT": ("R",), "UP": ("U",), "DOWN": ("D",),
        "HORIZONTAL": ("L", "R"), "VERTICAL": ("U", "D")}
WEIGHTS = {"LIGHT": "light", "SINGLE": "light", "HEAVY": "heavy",
           "DOUBLE": "double"}


def arm(d, half, start):
    """Strip from the edge on side d to `start` past the centre."""
    if d == "L":
        return box(0, CY - half, CX + start, CY + half)
    if d == "R":
        return box(CX - start, CY - half, W, CY + half)
    if d == "D":
        return box(CX - half, BOT, CX + half, CY + start)
    return box(CX - half, CY - start, CX + half, TOP)


def junction(arms, lw, hw, rail, off):
    opp = {"L": "R", "R": "L", "U": "D", "D": "U"}
    outer, inner = off + rail / 2, off - rail / 2
    half = {"light": lw / 2, "heavy": hw / 2, "double": outer}
    solids, doubles, channels = [], [], []
    for d, k in arms.items():
        perp = [arms[p] for p in (("U", "D") if d in "LR" else ("L", "R"))
                if p in arms]
        alone = opp[d] not in arms
        reach = max((half[p] for p in perp), default=0)
        if k == "double":
            doubles.append(arm(d, outer, reach))
            channels.append(arm(d, inner, inner if "double" in perp else reach))
        else:
            if "double" in perp and len(perp) == 2 and alone:
                reach = -off          # stops at the near rail
            solids.append(arm(d, half[k], reach))
    return U(U(*doubles).difference(U(*channels)), *solids)


def boxes(m):
    lw = even(m.stroke)
    hw = 2 * lw
    rail = even(lw * 0.7)
    off = even(rail * 1.1)
    dashes = {"DOUBLE": 2, "TRIPLE": 3, "QUADRUPLE": 4}
    for cp in range(0x2500, 0x2580):
        words = unicodedata.name(chr(cp)).replace("BOX DRAWINGS ", "")
        if "DIAGONAL" in words:
            up = LineString([(-60, BOT - 120), (W + 60, TOP + 120)]
                            ).buffer(lw / 2, cap_style="flat")
            down = mirror(up)
            put(cp, {0x2571: up, 0x2572: down, 0x2573: U(up, down)}[cp])
        elif "ARC" in words:
            r = 250
            g = U(box(CX - lw/2, BOT, CX + lw/2, CY - r),
                  box(CX + r, CY - lw/2, W, CY + lw/2),
                  ring(CX + r, CY - r, r + lw/2, lw).intersection(
                      box(CX - lw, CY - r, CX + r, CY + lw)))
            if "LEFT" in words:
                g = mirror(g)
            if "UP" in words:
                g = flip(g, CY)
            put(cp, g)
        elif "DASH" in words:
            weight, count, _, way = words.split()
            n, t = dashes[count], lw if weight == "LIGHT" else hw
            if way == "HORIZONTAL":
                p, gap = W / n, (W / n) * 0.36
                put(cp, U(*[box(i*p + gap/2, CY - t/2, (i+1)*p - gap/2, CY + t/2)
                            for i in range(n)]))
            else:
                p = (TOP - BOT) / n
                gap = p * 0.3
                put(cp, U(*[box(CX - t/2, BOT + i*p + gap/2, CX + t/2,
                                BOT + (i+1)*p - gap/2) for i in range(n)]))
        else:
            arms, weight = {}, None
            for part in words.split(" AND "):
                ws = part.split()
                weight = next((WEIGHTS[x] for x in ws if x in WEIGHTS), weight)
                for x in ws:
                    for d in DIRS.get(x, ()):
                        arms[d] = weight
            put(cp, junction(arms, lw, hw, rail, off))


# ---------------------------------------------------------------- blocks

def blocks(m):
    H = TOP - BOT
    put(0x2580, box(0, CY, W, TOP))
    for n in range(1, 9):
        put(0x2580 + n, box(0, BOT, W, BOT + H * n / 8))
    for n in range(1, 8):
        put(0x2590 - n, box(0, BOT, W * n / 8, TOP))
    put(0x2590, box(CX, BOT, W, TOP))

    def halftone(r):
        # Staggered dots, period 100 across and 200 down: tiles in both ways.
        return U(*[disc(x + (50 if j % 2 else 0), BOT + 50 + 100*j, r)
                   for j in range(12) for x in range(0, 601, 100)]
                 ).intersection(CELL)
    put(0x2591, halftone(28))
    put(0x2592, halftone(40))
    put(0x2593, CELL.difference(halftone(28)))
    put(0x2594, box(0, TOP - H / 8, W, TOP))
    put(0x2595, box(W * 7 / 8, BOT, W, TOP))
    q = {"ul": box(0, CY, CX, TOP), "ur": box(CX, CY, W, TOP),
         "ll": box(0, BOT, CX, CY), "lr": box(CX, BOT, W, CY)}
    for i, ks in enumerate(["ll", "lr", "ul", "ul ll lr", "ul lr", "ul ur ll",
                            "ul ur lr", "ur", "ur ll", "ur ll lr"]):
        put(0x2596 + i, U(*[q[k] for k in ks.split()]))


# ----------------------------------------------------------------- stars

def petals(n, tip, root, rot=90, R=STAR_R, start=0.0, power=1.5, bend=0.0):
    """n teardrops from the centre, swelling from `root` to a round `tip`."""
    end = R - tip
    steps, discs = 28, []
    for i in range(steps + 1):
        t = start + (1 - start) * i / steps
        a = math.radians(bend * t)
        discs.append(disc(end*t*math.cos(a), end*t*math.sin(a),
                          root + (tip - root) * t**power))
    one = U(*[U(a, b).convex_hull for a, b in zip(discs, discs[1:])])
    return affinity.translate(
        U(*[affinity.rotate(one, rot + 360*k/n, origin=(0, 0))
            for k in range(n)]), CX, STAR)


def star(n, R, r, rot=90, x=CX, y=STAR, dip=0.0):
    """Pointed star; dip > 0 pulls the sides inwards into curves."""
    pts = []
    for k in range(n):
        a = math.radians(rot + 360*k/n)
        b = math.radians(rot + 360*(k+.5)/n)
        c = math.radians(rot + 360*(k+1)/n)
        P = (x + R*math.cos(a), y + R*math.sin(a))
        Q = (x + r*math.cos(b), y + r*math.sin(b))
        S = (x + R*math.cos(c), y + R*math.sin(c))
        if dip:
            k1 = r * (1 - dip)
            C = (x + k1*math.cos(b), y + k1*math.sin(b))
            pts += bez(P, C, C, S)[:-1]
        else:
            pts += [P, Q]
    return Polygon(pts)


def stars(m):
    b = m.bold
    v = lambda reg, bold: bold if b else reg
    # The spinner, in the order it is played: each frame is heavier.
    put(0x2722, petals(4, v(46, 60), v(17, 28)))
    put(0x2733, petals(8, v(37, 43), v(14, 20)))
    put(0x2736, soft(star(6, STAR_R + v(26, 22), v(128, 158)), v(12, 12)))
    put(0x273B, petals(6, v(60, 70), v(24, 36)))
    put(0x273D, petals(6, v(80, 84), v(40, 58), power=1.35))
    # The rest of the family.
    put(0x2731, petals(6, v(48, 62), v(40, 56), power=1))
    put(0x2732, petals(6, v(56, 66), v(26, 34)).difference(
        disc(CX, STAR, v(62, 72))))
    put(0x2734, soft(star(8, STAR_R + 14, v(120, 145)), 8))
    put(0x2737, soft(star(8, STAR_R + 14, v(150, 170), rot=90), 8))
    put(0x2738, soft(star(8, STAR_R + 10, v(185, 200), rot=90), 8))
    put(0x2739, soft(star(12, STAR_R + 10, v(165, 185)), 6))
    put(0x273A, petals(16, v(24, 29), v(8, 10), power=1))
    put(0x274B, petals(8, v(56, 62), v(18, 28), bend=-34))
    four = star(4, 290, v(110, 135), dip=.35)
    put(0x2726, soft(four, 7))
    put(0x2727, soft(four, 7).difference(
        star(4, v(168, 140), v(62, 48), dip=.35)))
    put(0x2605, soft(star(5, 300, v(128, 138), y=CAPM - 20), 10))
    five = soft(star(5, 300, v(134, 148), y=CAPM - 20), 10)
    put(0x2606, five.difference(
        five.buffer(-v(50, 74), join_style="mitre", mitre_limit=20)))


# ---------------------------------------------------------------- arrows

def head(tip, ang, w, hl):
    """Open arrow head whose sharp point is exactly at `tip`."""
    v = w / math.sqrt(2)
    g = line([(-v - hl, hl), (-v, 0), (-v - hl, -hl)], w, r=w * .1)
    return affinity.translate(affinity.rotate(g, ang, origin=(0, 0)), *tip)


def shaft(pts, tip_ang, w, hl):
    """Stroke along pts with an arrow head at the last point."""
    a = math.radians(tip_ang)
    x, y = pts[-1]
    end = (x - w*.7*math.cos(a), y - w*.7*math.sin(a))
    return U(line(list(pts[:-1]) + [end], w), head((x, y), tip_ang, w, hl))


def arrows(m):
    # In Bold the arrows are a little lighter than the stems and have longer
    # barbs, so the head stays open instead of closing into a diamond.
    w = 106 if m.bold else m.stroke
    hl = 208 if m.bold else 162
    A = AXIS

    def straight(L, ang, both=False, w=w, hl=hl):
        g = shaft([(-L/2, 0), (L/2, 0)], 0, w, hl)
        if both:
            g = U(shaft([(0, 0), (L/2, 0)], 0, w, hl))
            g = U(g, affinity.scale(g, -1, 1, origin=(0, 0)), box(-20, -w/2, 20, w/2))
        return affinity.translate(affinity.rotate(g, ang, origin=(0, 0)), CX, A)

    for cp, a in ((0x2190, 180), (0x2191, 90), (0x2192, 0), (0x2193, 270)):
        put(cp, straight(530 if a % 180 == 0 else 620, a))
    put(0x2194, straight(590, 0, True, w=88, hl=168) if m.bold
        else straight(570, 0, True, hl=hl - 14))
    put(0x2195, straight(720, 90, True))
    for cp, a in ((0x2196, 135), (0x2197, 45), (0x2198, 315), (0x2199, 225)):
        put(cp, straight(610, a))
    put(0x27F5, straight(596, 180, hl=hl - 14))
    put(0x27F6, straight(596, 0, hl=hl - 14))

    def dashed(ang, L):
        cut = U(*[box(-L/2 + k*L, -w/2 - 5, -L/2 + (k + .11)*L, w/2 + 5)
                  for k in (.17, .43)])
        g = shaft([(-L/2, 0), (L/2, 0)], 0, w, hl).difference(cut)
        return affinity.translate(affinity.rotate(g, ang, origin=(0, 0)), CX, A)
    for cp, a in ((0x21E0, 180), (0x21E1, 90), (0x21E2, 0), (0x21E3, 270)):
        put(cp, dashed(a, 540 if a % 180 == 0 else 640))

    # Double arrows.
    def double(L, ang, both=False, dw=86 if m.bold else 64, dh=212, do=82):
        v = L/2 - dw/math.sqrt(2)
        x1 = v - do
        rails = [line([(-x1 if both else -L/2, s*do), (x1, s*do)], dw, r=0 if both else None)
                 for s in (1, -1)]
        g = U(head((L/2, 0), 0, dw, dh), *rails)
        if both:
            g = U(g, head((-L/2, 0), 180, dw, dh))
        return affinity.translate(affinity.rotate(g, ang, origin=(0, 0)), CX, A)
    for cp, a in ((0x21D0, 180), (0x21D1, 90), (0x21D2, 0), (0x21D3, 270)):
        put(cp, double(540 if a % 180 == 0 else 620, a))
    put(0x21D4, double(596, 0, True, *((72, 190, 72) if m.bold else (58, 200, 74))))
    put(0x21D5, double(720, 90, True))

    # Hooks: back along the same way.
    y0, y1 = A - 110, A + 150
    r = (y1 - y0) / 2
    hk = [(200, y1), (420, y1)] + arc(420, (y0+y1)/2, r, 90, -90)[1:] + [(30, y0)]
    hook = shaft(hk, 180, w, hl - 20)
    put(0x21A9, hook)
    put(0x21AA, mirror(hook))

    # Elbows.
    def elbow(y_from, y_to, tip_x, stem_x):
        return shaft([(stem_x, y_from), (stem_x, y_to), (tip_x, y_to)],
                     0 if tip_x > stem_x else 180, w, hl)
    ex = 110 + (w - 80) / 3
    put(0x21B3, elbow(640, 200, 560, ex))
    put(0x21B2, mirror(OUT[0x21B3][0]))
    put(0x21B1, elbow(-10, 430, 560, ex))
    put(0x21B0, mirror(OUT[0x21B1][0]))
    put(0x21B5, elbow(560, 230, 40, 600 - ex))

    # Turning arrows.
    R = 205
    hh = 125 if m.bold else 115
    g = U(line(arc(CX, A - 20, R, 158, 450, n=160), w),
          soft(Polygon([(310, A - 20 + R + hh), (310, A - 20 + R - hh),
                        (135, A - 20 + R)]), 10))
    put(0x21BA, g)
    put(0x21BB, mirror(g))

    # Solid arrows for prompts.
    hw = 150 if m.bold else 128
    s = Polygon([(570, A), (315, A+235), (315, A-235)])
    put(0x2794, U(soft(s, 14), soft(box(35, A - hw/2, 340, A + hw/2), 14)))
    t = hw
    v = t / math.sqrt(2)
    ch = LineString([(560-v-215, A+200), (560-v, A), (560-v-215, A-200)]).buffer(
        t/2, quad_segs=QS, cap_style="round", join_style="round")
    put(0x279C, U(ch, LineString([(35+t/2, A), (560-v, A)]).buffer(t/2, quad_segs=QS)))

    # Downwards zigzag arrow.
    zz = [(385, 740), (175, 370), (425, 420), (235, -20)]
    ang = math.degrees(math.atan2(zz[3][1]-zz[2][1], zz[3][0]-zz[2][0]))
    put(0x21AF, shaft(zz, ang, w * .8, 105))


# ------------------------------------------------------- interface signs

def interface(m):
    w, b = m.stroke, m.bold
    v = lambda reg, bold: bold if b else reg
    thin = v(60, 88)

    put(0x23FA, disc(CX, XMID, v(222, 236)))
    # Result elbow.
    ex, ey, r = 190, XMID, 130
    put(0x23BF, U(box(ex - w/2, ey + r, ex + w/2, TOP),
                  ring(ex + r, ey + r, r + w/2, w).intersection(
                      box(ex - w, ey - w, ex + r, ey + r)),
                  soft(box(ex + r - 40, ey - w/2, 560, ey + w/2), w*.14)
                  .union(box(ex + r - 40, ey - w/2, ex + r + 40, ey + w/2))
                  .difference(box(0, ey - w, ex + r, ey + w))))

    def chev(x0, x1, y, h, t):
        return soft(Polygon([(x0, y+h), (x0+t, y+h), (x1, y), (x0+t, y-h),
                             (x0, y-h), (x1-t, y)]), w*.14)
    put(0x276F, chev(128, v(478, 498), AXIS, 262, v(158, 194)))
    put(0x276E, mirror(chev(128, v(478, 498), AXIS, 262, v(158, 194))))

    tri = soft(Polygon([(85, XMID+250), (545, XMID), (85, XMID-250)]), 26)
    put(0x23F5, tri)
    put(0x23F4, mirror(tri))
    up = soft(Polygon([(50, XMID-220), (550, XMID-220), (300, XMID+235)]), 26)
    put(0x23F6, up)
    put(0x23F7, flip(up, XMID))
    bw = v(140, 168)
    put(0x23F8, U(*[soft(box(x - bw/2, XMID-220, x + bw/2, XMID+220), 24)
                    for x in (CX - 125, CX + 125)]))
    put(0x23F9, soft(box(CX-215, XMID-215, CX+215, XMID+215), 26))

    # Ticks and crosses.
    tick = [(70, 262), (222, 92), (520, 540)]
    put(0x2713, line(tick, w * v(1.1, .92)))
    put(0x2714, line([(80, 270), (230, 118), (505, 530)], w * v(1.85, 1.5)))
    X = lambda cx, cy, d, t: U(line([(cx-d, cy-d), (cx+d, cy+d)], t),
                               line([(cx-d, cy+d), (cx+d, cy-d)], t))
    put(0x2717, X(CX, 305, 205, w * v(1.1, .92)))
    put(0x2718, X(CX, 305, 190, w * v(1.85, 1.5)))
    s = 260
    frame = hollow(soft(box(CX-s, CAPM-s, CX+s, CAPM+s), 26), v(64, 96))
    put(0x2610, frame)
    put(0x2611, U(frame, line([(165, 350), (262, 242), (438, 470)], v(70, 90))))
    put(0x2612, U(frame, X(CX, CAPM, v(112, 100), v(70, 90))))

    # Warning, lightning, heart, information.
    out = soft(Polygon([(-22, 30), (622, 30), (300, 680)]), 40)
    inn = out.buffer(-v(58, 72), quad_segs=QS, join_style="mitre")
    bar = v(66, 78)
    put(0x26A0, U(out.difference(inn),
                  soft(Polygon([(CX-bar/2-4, 420), (CX+bar/2+4, 420),
                                (CX+bar/2-8, 240), (CX-bar/2+8, 240)]), 10),
                  disc(CX, 172 + v(0, 4), bar * .58)))
    k = v(0, 18)
    put(0x26A1, soft(Polygon([(400+k, 720), (90-k, 290-k), (275-k, 290-k), (200-k, -30),
                              (510+k, 410+k), (325+k, 410+k)]), 12))
    hr = 143
    put(0x2665, soft(U(*[U(disc(x, 440, hr), Point(CX, 70).buffer(2)).convex_hull
                         for x in (CX-122, CX+122)]), 8))
    iw = v(120, 160)
    put(0x2139, U(disc(CX, 625, v(82, 98)), box(CX-iw/2, 40, CX+iw/2, 450),
                  soft(box(130, 0, 470, v(88, 120)), 12),
                  soft(box(150, 450-v(88, 120), CX+iw/2, 450), 12)))

    # Keyboard.
    t = v(60, 82)
    a, r = v(82, 88), v(84, 78)
    sq = box(CX-a-t/2, AXIS-a-t/2, CX+a+t/2, AXIS+a+t/2).difference(
        box(CX-a+t/2, AXIS-a+t/2, CX+a-t/2, AXIS+a-t/2))
    loops = []
    for sx in (1, -1):
        for sy in (1, -1):
            x, y = CX + sx*(a+r), AXIS + sy*(a+r)
            rg = ring(x, y, r + t/2, t)
            inner = box(*sorted((x, CX))[:1], min(y, AXIS), max(x, CX), max(y, AXIS))
            loops += [rg.difference(inner),
                      box(min(x, x-sx*r), y-sy*r-t/2, max(x, x-sx*r), y-sy*r+t/2),
                      box(x-sx*r-t/2, min(y, y-sy*r), x-sx*r+t/2, max(y, y-sy*r))]
    put(0x2318, U(sq, *loops))
    kw = w * v(.95, .85)
    put(0x2325, U(line([(40, 510), (205, 510), (405, 90), (560, 90)], kw),
                  line([(365, 510), (560, 510)], kw)))
    put(0x2303, soft(Polygon([(40, 250), (300, 560), (560, 250),
                              (560-v(125, 175), 250), (300, 560-v(149, 209)),
                              (40+v(125, 175), 250)]), w*.1))
    shift = Polygon([(300, 640), (585, 335), (430, 335), (430, 0), (170, 0),
                     (170, 335), (15, 335)])
    put(0x21E7, hollow(shift, t))
    ret = Polygon([(15, 215), (265, 465), (265, 330), (355, 330), (355, 570),
                   (585, 570), (585, 100), (265, 100), (265, -35)])
    put(0x23CE, hollow(ret, v(56, 72)))
    ew = w * v(.85, .68)
    esc = line(arc(CX+25, AXIS-25, 215, 135-62, 135-298, n=160), ew)
    put(0x238B, U(esc, shaft([(CX+45, AXIS-45), (45, 555)], 135, ew, v(125, 120))))
    tw = v(76, 100)
    tab = U(shaft([(25, AXIS), (500, AXIS)], 0, tw, v(150, 180)),
            line([(545, AXIS-210), (545, AXIS+210)], tw))
    put(0x21E5, tab)
    put(0x21E4, mirror(tab))
    er = soft(Polygon([(12, AXIS), (190, AXIS+225), (588, AXIS+225),
                       (588, AXIS-225), (190, AXIS-225)]), 14)
    er = U(hollow(er, v(58, 70)), X(v(352, 355), AXIS, v(85, 84), v(58, 64)))
    put(0x232B, er)
    put(0x2326, mirror(er))
    put(0x2423, line([(60, 80), (60, -90), (540, -90), (540, 80)], w))

    # Two overlapping sheets: a selection taken from an editor.
    f = v(56, 80)
    back = hollow(box(190, 210, 570, 610), f)
    front = box(30, 60, 410, 460)
    put(0x29C9, U(hollow(front, f), back.difference(front.buffer(0))))
    # Reference mark.
    dg = v(200, 200)
    dr = v(44, 58)
    put(0x203B, U(X(CX, AXIS, dg + 30, w * .8), *[
        disc(CX + dx, AXIS + dy, dr)
        for dx, dy in ((0, dg), (0, -dg), (dg, 0), (-dg, 0))]))


# ----------------------------------------------------------- mathematics

def maths(m):
    w, b = m.stroke, m.bold
    v = lambda reg, bold: bold if b else reg
    A = AXIS
    x0, x1 = 65, 535
    bar = lambda y, t=w: soft(box(x0, y - t/2, x1, y + t/2), t*.14)
    t = w * v(1, .86)

    put(0x2212, bar(A))
    less = U(line([(x1-10, A+90+190), (x0+t*.9, A+90), (x1-10, A+90-190)], t),
             bar(A - 235, t))
    put(0x2264, less)
    put(0x2265, mirror(less))
    eq = v(100, 118)
    put(0x2260, U(bar(A+eq), bar(A-eq),
                  line([(175, A-300), (425, A+300)], t)))
    put(0x2261, U(bar(A), bar(A+v(185, 208), t), bar(A-v(185, 208), t)))

    def wave(y, amp):
        return line([(x0 + (x1-x0)*i/80, y + amp*math.sin(2*math.pi*i/80))
                     for i in range(81)], t)
    put(0x2248, U(wave(A+v(108, 122), v(52, 46)), wave(A-v(108, 122), v(52, 46))))
    iw = v(72, 98)
    a = 300 - iw/2 - 8
    pts = []
    for i in range(241):
        s = 2*math.pi*i/240
        d = 1 + math.sin(s)**2
        pts.append((CX + a*math.cos(s)/d,
                    A + v(1.42, 1.5)*a*math.sin(s)*math.cos(s)/d))
    put(0x221E, U(LineString(pts).buffer(iw/2, quad_segs=QS), disc(*pts[0], iw/2)))
    put(0x221A, line([(25, 330), (125, 360), (245, 30), (400, 700), (590, 700)], t*.92))
    put(0x2211, line([(520, 560), (520, 650), (100, 650), (345, 325), (100, 0),
                      (520, 0), (520, 90)], t))
    put(0x220F, U(bar(690 - w/2 - 0), *[
        soft(box(x-w/2, -20, x+w/2, 690), w*.14) for x in (150, 450)]))
    bowl = Polygon(arc(285, 205, 215, 0, 360, 215)).difference(
        Polygon(arc(285, 205, 215-t, 0, 360, 215-t)))
    put(0x2202, U(bowl, line(bez((150, 610), (330, 740), (480, 560), (500-t/2, 205)), t)))
    put(0x2206, hollow(Polygon([(12, 0), (588, 0), (300, 690)]), t*.85))

    s = 215
    def cup(cx=CX+20):   # opens to the right, like a C with straight arms
        return line([(x1, A+s)] + arc(cx, A, s, 90, 270) + [(x1, A-s)], t)
    sub = cup()
    put(0x2282, sub)
    put(0x2283, mirror(sub))
    el = U(sub, line([(105+t/2, A), (x1, A)], t))
    put(0x2208, el)
    put(0x2209, U(el, line([(190, A-320), (440, A+320)], t*.85)))
    cap = line([(CX-200, 40)] + arc(CX, 360, 200, 180, 0) + [(CX+200, 40)], w)
    put(0x2229, cap)
    put(0x222A, flip(cap, AXIS))
    wedge = line([(90, 40), (300, 40+505-t*.6), (510, 40)], t)
    put(0x2227, wedge)
    put(0x2228, flip(wedge, AXIS))
    put(0x2205, U(ring(CX, A, 235, t*.95), line([(75, A-285), (525, A+285)], t*.85)))
    put(0x2200, U(line([(60, 690), (300, 45), (540, 690)], t),
                  box(170, 440-t/2, 430, 440+t/2)).intersection(box(0, 0, W, 690)))
    put(0x2203, U(soft(U(box(480-w/2, 0, 480+w/2, 690), box(110, 0, 480, t),
                         box(110, 690-t, 480, 690), box(145, 345-t/2, 480, 345+t/2)),
                       w*.12)))
    dot = v(54, 76)
    put(0x2219, disc(CX, A, v(76, 106)))
    put(0x22C5, disc(CX, A, dot))
    put(0x22EE, U(*[disc(CX, A + d, dot) for d in (-220, 0, 220)]))
    put(0x22EF, U(*[disc(CX + d, A, dot) for d in (-200, 0, 200)]))

    def prime(x):
        k = v(48, 66)
        return soft(Polygon([(x+20-k, 740), (x+20+k, 740), (x-20+k*.1, 450),
                             (x-20-k*.75, 450)]), 10)
    put(0x2032, prime(CX))
    put(0x2033, U(prime(CX - v(95, 110)), prime(CX + v(95, 110))))
    put(0x2016, U(*[soft(box(x-w/2, -130, x+w/2, 770), w*.14)
                    for x in (CX-v(105, 120), CX+v(105, 120))]))


# ------------------------------------------------------ geometric shapes

def shapes(m):
    b = m.bold
    v = lambda reg, bold: bold if b else reg
    ol, fine = v(64, 96), v(46, 66)
    C = CAPM
    S = 260

    def sq(s, y=C, r=0):
        g = box(CX-s, y-s, CX+s, y+s)
        return soft(g, r) if r else g
    put(0x25A0, sq(S))
    put(0x25A1, hollow(sq(S), ol))
    put(0x25A2, hollow(soft(sq(S), 95), ol))
    put(0x25A3, U(hollow(sq(S), v(56, 72)), sq(v(140, 128))))
    edge = hollow(sq(S), fine)
    span = [-S + fine/2 + (2*S - fine)*i/4 for i in (1, 2, 3)]
    hs = v(46, 60)
    hor = U(*[box(CX-S, C+d-hs/2, CX+S, C+d+hs/2) for d in span])
    ver = turn(hor, 90, CX, C)
    dia = U(*[LineString([(CX-700, C+700+k), (CX+700, C-700+k)]).buffer(hs/2)
              for k in range(-520, 521, 174)]).intersection(sq(S))
    for cp, h in ((0x25A4, hor), (0x25A5, ver), (0x25A6, U(hor, ver)),
                  (0x25A7, dia), (0x25A8, mirror(dia)), (0x25A9, U(dia, mirror(dia)))):
        put(cp, U(edge, h))
    put(0x25AA, sq(v(130, 142), XMID))
    put(0x25AB, hollow(sq(v(140, 158), XMID), v(56, 82)))
    put(0x25AC, box(20, C-110, 580, C+110))
    put(0x25AD, hollow(box(20, C-v(130, 150), 580, C+v(130, 150)), ol))
    put(0x25AE, box(CX-130, C-S-40, CX+130, C+S+40))
    put(0x25AF, hollow(box(CX-v(140, 160), C-S-40, CX+v(140, 160), C+S+40), ol))
    par = Polygon([(170, C+140), (590, C+140), (430, C-140), (10, C-140)])
    put(0x25B0, par)
    put(0x25B1, hollow(par, v(54, 76)))

    # Triangles, drawn pointing up or right and mirrored for the rest.
    def tri(big, h, y, solid, line_, up, right, down, left):
        a = Polygon([(CX-big, y-h), (CX+big, y-h), (CX, y+h)])
        r = Polygon([(CX-h, y-big), (CX-h, y+big), (CX+h, y)])
        for g, cps in ((a, (up, down)), (r, (right, left))):
            other = flip(g, y) if g is a else mirror(g)
            for q, cp in ((g, cps[0]), (other, cps[1])):
                put(cp + 0, q)
                put(cp + 1, hollow(q, line_))
    tri(285, 255, C, True, v(58, 82), 0x25B2, 0x25B6, 0x25BC, 0x25C0)
    tri(v(165, 185), v(145, 162), XMID, True, v(48, 64), 0x25B4, 0x25B8, 0x25BE, 0x25C2)
    p = Polygon([(35, C-180), (35, C+180), (575, C)])
    put(0x25BA, p)
    put(0x25BB, hollow(p, v(52, 70)))
    put(0x25C4, mirror(p))
    put(0x25C5, mirror(hollow(p, v(52, 70))))

    d = Polygon([(CX, C+290), (590, C), (CX, C-290), (10, C)])
    put(0x25C6, d)
    put(0x25C7, hollow(d, v(60, 88)))
    put(0x25C8, U(hollow(d, v(50, 64)),
                  affinity.scale(d, v(.5, .46), v(.5, .46), origin=(CX, C))))
    loz = Polygon([(CX, C+375), (520, C), (CX, C-375), (80, C)])
    put(0x25CA, hollow(loz, v(66, 96)))

    # Circles.
    R = 270
    full, line_ = disc(CX, C, R), ring(CX, C, R, ol)
    L, Rt = box(0, BOT, CX, TOP), box(CX, BOT, W, TOP)
    up, dn = box(0, C, W, TOP), box(0, BOT, W, C)
    put(0x25CF, full)
    put(0x25CB, line_)
    put(0x25C9, U(ring(CX, C, R, v(56, 72)), disc(CX, C, v(142, 132))))
    put(0x25CE, U(ring(CX, C, R, v(54, 70)), ring(CX, C, v(146, 136), v(54, 70))))
    n = 8
    put(0x25CC, U(*[disc(CX+(R-34)*math.cos(2*math.pi*k/n + math.pi/8),
                         C+(R-34)*math.sin(2*math.pi*k/n + math.pi/8), v(36, 52))
                    for k in range(n)]))
    put(0x25CD, U(ring(CX, C, R, fine), ver.intersection(full)))
    for cp, half in ((0x25D0, L), (0x25D1, Rt), (0x25D2, dn), (0x25D3, up),
                     (0x25D4, up.intersection(Rt)),
                     (0x25D5, CELL.difference(up.intersection(L)))):
        put(cp, U(line_, full.intersection(half)))
    put(0x25D6, affinity.translate(full.intersection(L), R/2))
    put(0x25D7, affinity.translate(full.intersection(Rt), -R/2))
    put(0x25D8, CELL.difference(disc(CX, CY, 150)))
    put(0x25D9, CELL.difference(ring(CX, CY, 230, ol)))
    put(0x25DA, box(0, CY, W, TOP).difference(ring(CX, CY, 230, ol)))
    put(0x25DB, box(0, BOT, W, CY).difference(ring(CX, CY, 230, ol)))
    q = line_
    put(0x25DC, q.intersection(up).intersection(L))
    put(0x25DD, q.intersection(up).intersection(Rt))
    put(0x25DE, q.intersection(dn).intersection(Rt))
    put(0x25DF, q.intersection(dn).intersection(L))
    put(0x25E0, q.intersection(up))
    put(0x25E1, q.intersection(dn))
    put(0x25E6, ring(CX, XMID, v(138, 156), v(56, 80)))
    put(0x25EF, ring(CX, C, 296, v(56, 86)))

    lr = Polygon([(CX-S, C-S), (CX+S, C-S), (CX+S, C+S)])
    ll, ul = mirror(lr), None
    ul = flip(lr, C)
    ur = ul
    ul = mirror(ur)
    for cp, g in ((0x25E2, lr), (0x25E3, ll), (0x25E4, ul), (0x25E5, ur)):
        put(cp, g)
    for cp, g in ((0x25F8, ul), (0x25F9, ur), (0x25FA, ll), (0x25FF, lr)):
        put(cp, hollow(g, v(58, 82)))
    fr = hollow(sq(S), ol)
    for cp, h in ((0x25E7, L), (0x25E8, Rt), (0x25E9, ul), (0x25EA, lr)):
        put(cp, U(fr, h.intersection(sq(S))))
    put(0x25EB, U(fr, box(CX-ol/2, C-S, CX+ol/2, C+S)))
    big = Polygon([(CX-285, C-255), (CX+285, C-255), (CX, C+255)])
    to = hollow(big, v(54, 74))
    put(0x25EC, U(to, disc(CX, C-75, v(56, 60))))
    put(0x25ED, U(to, big.intersection(L)))
    put(0x25EE, U(to, big.intersection(Rt)))
    f2 = v(54, 74)
    f, fc = hollow(sq(S), f2), ring(CX, C, R, f2)
    for i, (sx, sy) in enumerate(((-1, 1), (-1, -1), (1, -1), (1, 1))):
        cross = U(box(min(CX, CX+sx*S), C-f2/2, max(CX, CX+sx*S), C+f2/2),
                  box(CX-f2/2, min(C, C+sy*S), CX+f2/2, max(C, C+sy*S)),
                  box(CX-f2/2, C-f2/2, CX+f2/2, C+f2/2))
        put(0x25F0 + i, U(f, cross))
        put(0x25F4 + i, U(fc, cross.intersection(full)))
    put(0x25FB, hollow(sq(215), ol))
    put(0x25FC, sq(215))
    put(0x25FD, hollow(sq(v(170, 180), XMID), v(58, 86)))
    put(0x25FE, sq(v(170, 180), XMID))


# ------------------------------------------------------ braille, prompts

def braille(m):
    r = 98 if m.bold else 76
    at = [(150, 800), (150, 500), (150, 200), (450, 800), (450, 500),
          (450, 200), (150, -100), (450, -100)]
    dots = [disc(x, y, r) for x, y in at]
    for n in range(256):
        put(0x2800 + n, MultiPolygon([dots[i] for i in range(8) if n >> i & 1]))


def powerline(m):
    w, b = m.stroke, m.bold
    v = lambda reg, bold: bold if b else reg
    solid = Polygon([(0, BOT), (W, CY), (0, TOP)])
    # The chevron keeps its outer edge on the edge of the solid triangle.
    thin = solid.difference(affinity.translate(solid, -w * math.sqrt(2)))
    put(0xE0B0, solid)
    put(0xE0B1, thin)
    put(0xE0B2, mirror(solid))
    put(0xE0B3, mirror(thin))
    # Round ends of a prompt chip; the outline keeps one weight all around.
    egg = affinity.scale(disc(0, CY, W), 1, (TOP - BOT) / 2 / W, origin=(0, CY))
    cap = egg.intersection(CELL)
    rim = cap.difference(egg.buffer(-w, quad_segs=QS))
    put(0xE0B4, cap)
    put(0xE0B5, rim)
    put(0xE0B6, mirror(cap))
    put(0xE0B7, mirror(rim))
    n = v(88, 108)
    put(0xE0A0, U(disc(165, 640, n), disc(165, 20, n), disc(435, 520, n),
                  line([(165, 20), (165, 640)], w),
                  line([(435, 520)] + bez((435, 420), (435, 230), (165, 330), (165, 130)),
                       w, join="round")))
    t = v(66, 96)
    ell = line([(60, 850), (60 + t/2, 850)], 1, r=0)
    ell = soft(U(box(60, 390, 60+t, 850), box(60, 390, 320, 390+t)), 8)
    nn = soft(U(box(250, -150, 250+t, 310), box(540-t, -150, 540, 310),
                Polygon([(250, 310), (250+t*1.15, 310), (540, -150), (540-t*1.15, -150)])), 8)
    put(0xE0A1, U(ell, nn))
    body = soft(box(70, 0, 530, 400), 40)
    key = U(disc(CX, 235, v(52, 56)), box(CX-v(24, 28), 100, CX+v(24, 28), 235))
    sh = line([(CX-140, 380), (CX-140, 510)] + arc(CX, 510, 140, 180, 0)[1:]
              + [(CX+140, 380)], w)
    put(0xE0A2, U(body.difference(key), sh))


# ------------------------------------------------- icons a prompt prints

def icons(m):
    v = lambda reg, bold: bold if m.bold else reg
    C, t = CAPM, v(66, 92)

    # Two notes under one beam.
    note = lambda x, y: affinity.rotate(
        affinity.scale(disc(x, y, 100), v(1.12, 1.18), .84), 18)
    xl, xr = 248 - t/2, 575 - t/2
    put(0xF001, U(note(xl + t/2 - 102, 90), note(xr + t/2 - 102, 150),
                  box(xl - t/2, 90, xl + t/2, 560), box(xr - t/2, 150, xr + t/2, 620),
                  soft(Polygon([(xl - t/2, 625), (xr + t/2, 690), (xr + t/2, 690 - v(135, 160)),
                                (xl - t/2, 625 - v(135, 160))]), 10)))
    put(0xF017, U(ring(CX, C, 280, t),
                  line([(CX, C + 172), (CX, C), (CX + 128, C - 74)], v(60, 80))))
    put(0xF019, U(shaft([(CX, 700), (CX, 178)], 270, v(78, 100), v(142, 140)),
                  line([(35 + t/2, 190), (35 + t/2, t/2 - 10), (565 - t/2, t/2 - 10),
                        (565 - t/2, 190)], t)))
    frame = soft(box(15, C - 265, 585, C + 265), 34)
    hill = Polygon([(60, 120), (60, 215), (185, 335), (275, 250), (400, 420),
                    (540, 265), (540, 120)])
    put(0xF03E, U(hollow(frame, v(58, 78)), hill, disc(190, 455, v(54, 54))))
    screen = soft(box(12, 195, 588, 675), 34)
    put(0xF108, U(hollow(screen, t), box(CX - v(60, 75), 40, CX + v(60, 75), 220),
                  soft(box(135, 10, 465, 10 + t), 12)))
    page = Polygon([(70, -5), (530, -5), (530, 480), (315, 695), (70, 695)])
    fold = Polygon([(315, 695), (315, 480), (530, 480)])
    put(0xF0219, U(hollow(soft(page, 16), v(60, 82)), fold.intersection(soft(page, 16)),
                   *[box(185, y - v(27, 34), 415, y + v(27, 34)) for y in v((310, 175), (325, 180))]))
    folder = Polygon([(12, 50), (588, 50), (588, 545), (300, 545), (235, 640), (12, 640)])
    # No code mark inside: at 14 px it only turns the folder grey.
    outer = soft(folder, 30)
    put(0xF0C8B, U(hollow(outer, t), outer.intersection(
        box(0, 385, W, 480))))


# ----------------------------------------------------------------- build

def clean(g):
    """Clip to the cell, drop stray points, keep polygons only."""
    if g.is_empty:
        return MultiPolygon()
    g = g.simplify(0.3).intersection(CELL)
    if not g.is_valid:
        g = g.buffer(0)
    if isinstance(g, GeometryCollection) and not isinstance(g, MultiPolygon):
        g = U(*[p for p in g.geoms if p.area > 0])
    if isinstance(g, MultiPolygon):
        g = MultiPolygon([p for p in g.geoms if p.area > 4])
    return g


def build(m: Metrics) -> dict:
    OUT.clear()
    for part in (boxes, blocks, stars, arrows, interface, maths, shapes,
                 braille, powerline, icons):
        part(m)
    done = {}
    for cp, (geom, name) in sorted(OUT.items()):
        g = clean(geom)
        tag = name or (f"uni{cp:04X}" if cp < 0x10000 else f"u{cp:X}")
        assert g.is_valid, tag
        assert cp == 0x2800 or not g.is_empty, tag
        assert g.is_empty or CELL.buffer(1e-6).contains(g), tag
        done[cp] = Glyph(name=tag, geom=g, upright=True)
    return done
