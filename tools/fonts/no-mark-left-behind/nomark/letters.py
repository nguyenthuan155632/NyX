"""Letters, digits and punctuation of No Mark Left Behind, with every accented letter.

Skeletons are written once for both weights: a coordinate is the ink edge
moved in by half a pen, so Bold grows into the letter and not into its
neighbour.
"""
import math
import unicodedata
from dataclasses import replace

from fontTools.agl import UV2AGL
from shapely.affinity import rotate
from shapely.geometry import MultiPolygon, Polygon

from . import marks as mk
from .engine import P, Pen, QUAD, dot, line, ring, shift, stroke, taper, tidy, union
from .metrics import Glyph, Metrics

AXIS = 290      # the axis of - = + < > ~ and of the other operators
OS = 10         # overshoot of round shapes


def pick(m, regular, bold):
    return bold if m.bold else regular


class Face:
    """Pens and shared coordinates of one weight."""

    def __init__(self, m: Metrics):
        self.m = m
        s = m.stroke
        self.p = Pen(s, pick(m, 75, 108))                       # most letters
        self.t = Pen(pick(m, 78, 122), pick(m, 73, 98))         # a e s g 2 3 5 8 B
        self.n = Pen(pick(m, 74, 107), pick(m, 71, 94))          # m w M W and dense signs
        self.o = Pen(pick(m, 76, 116), pick(m, 74, 104))        # operators
        self.b = Pen(s, s)      # - = + < >, as thick as the other math signs
        self.X, self.C, self.A, self.D = m.xh, m.cap, m.ascender, m.descender
        self.rs = pick(m, 66, 44)       # ink side of a round
        self.ss = pick(m, 80, 54)       # ink side of a stem

    def r(self, pen):
        return self.rs + pen.x, 600 - self.rs - pen.x

    def s(self, pen):
        return self.ss + pen.x, 600 - self.ss - pen.x


def seat(f, g):
    """Fill the small nick left between a round stem end and the bowl beside it,
    at the baseline and at the x-height. Only Bold needs it."""
    if not f.m.bold or g.is_empty:
        return g
    gap = g.buffer(160, quad_segs=64).buffer(-160, quad_segs=64).difference(g)
    keep = [q for q in getattr(gap, "geoms", [gap])
            if q.area > 4 and (-20 < q.centroid.y < 30 or f.X - 30 < q.centroid.y < f.X + 20)
            and q.bounds[3] - q.bounds[1] < 60]
    return union(g, *[q.buffer(.4) for q in keep])


# ---------------------------------------------------------------- lowercase

def bowl_r(xs, xe, yt, yb, k=.57):
    """Bowl on the right of a stem at xs. Its stem side is a true ellipse, so a
    clear wedge opens between bowl and stem and Bold does not clot there."""
    cx, cy = xs + (xe - xs) * .52, (yt + yb) / 2
    return P(xs, cy).vh(cx, yt, k).hv(xe, cy, k).vh(cx, yb, k).hv(xs, cy, k)


def arch(xs, xe, top, foot):
    cx = xs + (xe - xs) * .53
    return P(xs, top - 196).vh(cx, top, .57).hv(xe, top - 172, .58).L(xe, foot)


def lc_a(f, X=None):
    p = f.t
    X = f.X
    l, r = f.r(p)
    r = 600 - f.ss - p.x
    t, b = X - p.y, p.y
    mid = X * .565
    cx = (l + r) / 2
    return stroke(p, P(l + 24, t - 66).C(l + 78, t - 10, cx - 60, t + OS, cx + 4, t + OS)
                  .hv(r, t - 150, .6, .5).L(r, b),
                  P(r, mid).L(cx + 6, mid).hv(l, (mid + b) / 2 - 4, .62, .55)
                  .vh(cx - 22, b - OS, .55, .58).hv(r, b + 168, .57))


def lc_b(f):
    p = f.p
    l, _ = f.s(p)
    _, r = f.r(p)
    return stroke(p, line((l, f.A - p.y), (l, p.y)), bowl_r(l, r, f.X - p.y + OS, p.y - OS))


def c_path(l, r, t, b, dt, db):
    cx = (l + r) / 2 + 12
    cy = (t + b) / 2
    return (P(r, t - dt).C(r - 58, t - dt * .34, cx + 72, t, cx, t).hv(l, cy)
            .vh(cx, b).C(cx + 72, b, r - 58, b + db * .34, r, b + db))


def lc_c(f):
    p = f.p
    l, r = f.r(p)
    return stroke(p, c_path(l + 6, r - 2, f.X - p.y + OS, p.y - OS, pick(f.m, 90, 78), pick(f.m, 90, 78)))


def d_paths(f, p, dx=0):
    l, _ = f.r(p)
    _, r = f.s(p)
    b = bowl_r(l, r, f.X - p.y + OS, p.y - OS)
    b.pts = [(l + r - x, y) for x, y in b.pts]
    return [line((r, f.A - p.y), (r, p.y)).map(dx=dx), b.map(dx=dx)]


def lc_d(f):
    return stroke(f.p, *d_paths(f, f.p))


def lc_dstroke(f):
    p = f.p
    dx = -16
    r = f.s(p)[1]
    bar = Pen(pick(f.m, 74, 92), pick(f.m, 69, 80))
    y = pick(f.m, 634, 640)
    return union(stroke(p, *d_paths(f, p, dx)),
                 stroke(bar, line((r - pick(f.m, 190, 204), y), (590 - bar.x, y))))


def lc_e(f):
    p = f.t
    l, r = f.r(p)
    t, b = f.X - p.y + OS, p.y - OS
    cx, bar = 302, f.X * .505
    return stroke(p, P(l + 4, bar).L(r, bar).C(r, bar + (t - bar) * .62, cx + (r - cx) * .56, t, cx, t)
                  .hv(l, (t + b) / 2).vh(cx + 12, b).C(cx + 90, b, r - 66, b + 20, r - 12, b + pick(f.m, 66, 58)))


def lc_f(f):
    p = f.p
    x = 262
    t = f.A - p.y
    return stroke(p, P(x, p.y).L(x, t - 150).vh(x + 158, t, .6, .5).C(x + 200, t, x + 228, t - 6, x + 252, t - pick(f.m, 20, 10)),
                  line((96 + p.x * .6, f.X - p.y), (500 - p.x * .3, f.X - p.y)))


def lc_g(f):
    p = f.p
    l, _ = f.r(p)
    _, r = f.s(p)
    b = bowl_r(l, r, f.X - p.y + OS, p.y + pick(f.m, 6, 14))
    b.pts = [(l + r - x, y) for x, y in b.pts]
    d = f.D + p.y - OS
    return stroke(p, b, P(r, f.X - p.y).L(r, d + 135).vh((l + r) / 2 - 4, d, .6, .55)
                  .C((l + r) / 2 - 80, d, l + 64, d + 8, l + 24, d + pick(f.m, 32, 22)))


def lc_h(f):
    p = f.p
    l, r = f.s(p)
    return stroke(p, line((l, f.A - p.y), (l, p.y)), arch(l, r, f.X - p.y + OS, p.y))


def i_stem(f):
    p = f.p
    x = 312
    return stroke(p, line((124 + p.x * .5, f.X - p.y), (x, f.X - p.y), (x, p.y)),
                  line((92 + p.x * .4, p.y), (526 - p.x * .4, p.y)))


def tittle(f, x):
    rx, ry = mk.dot_radius(f.m)
    return dot(x, f.X + pick(f.m, 152, 150), rx * 1.04, ry * 1.04)


def lc_i(f):
    return union(i_stem(f), tittle(f, 304))


def lc_j(f):
    p = f.p
    x = 396
    d = f.D + p.y - OS
    return union(stroke(p, P(180 + p.x * .5, f.X - p.y).L(x, f.X - p.y).L(x, d + 140)
                        .vh(x - 150, d, .6, .55).C(x - 206, d, x - 246, d + 8, x - 280, d + pick(f.m, 30, 20))),
                 tittle(f, x - 6))


def lc_k(f):
    p = f.p
    l, r = f.s(p)
    l += 8
    r += 6
    y = 196
    jx = l + (r - l) * .36
    jy = y + (f.X - p.y - y) * .36 * .98
    return stroke(p, line((l, f.A - p.y), (l, p.y)), line((r - 18, f.X - p.y), (l, y)),
                  line((jx, jy), (r, p.y)))


def lc_l(f):
    p = f.p
    x = 274
    return stroke(p, P(104 + p.x * .5, f.A - p.y).L(x, f.A - p.y).L(x, 176).vh(x + 140, p.y - 4, .6, .5)
                  .C(x + 184, p.y - 4, x + 214, p.y + 2, x + 244, p.y + pick(f.m, 20, 8)))


def lc_m(f):
    p = f.n
    l = pick(f.m, 56, 34) + p.x
    r = 600 - l
    t = f.X - p.y + OS

    def half(a, z):
        w = z - a
        return (P(a, t - 130).vh(a + w * .54, t, .56)
                .hv(z, t - 118, .6, .56).L(z, p.y))
    return stroke(p, line((l, f.X - p.y), (l, p.y)), half(l, 300), half(300, r))


def lc_n(f):
    p = f.p
    l, r = f.s(p)
    return stroke(p, line((l, f.X - p.y), (l, p.y)), arch(l, r, f.X - p.y + OS, p.y))


def lc_o(f, dx=0, squeeze=0):
    p = f.p
    l, r = f.r(p)
    return stroke(p, ring(l + dx, r + dx - squeeze, p.y - OS, f.X - p.y + OS))


def lc_p(f):
    p = f.p
    l, _ = f.s(p)
    _, r = f.r(p)
    return stroke(p, line((l, f.X - p.y), (l, f.D + p.y)), bowl_r(l, r, f.X - p.y + OS, p.y - OS))


def lc_q(f):
    p = f.p
    l, _ = f.r(p)
    _, r = f.s(p)
    b = bowl_r(l, r, f.X - p.y + OS, p.y - OS)
    b.pts = [(l + r - x, y) for x, y in b.pts]
    return stroke(p, line((r, f.X - p.y), (r, f.D + p.y)), b)


def lc_r(f):
    p = f.p
    x = 226
    t = f.X - p.y
    return stroke(p, line((102 + p.x * .4, t), (x, t), (x, p.y)),
                  line((92 + p.x * .3, p.y), (392 - p.x * .3, p.y)),
                  P(x, t - 180).vh(x + 184, t + OS, .57)
                  .C(x + 230, t + OS, x + 264, t - 4, x + 294, t - pick(f.m, 42, 26)))


def s_path(l, r, t, b, dt, db, slope=.25):
    cx = (l + r) / 2
    ym = (t + b) / 2 + 2
    yu = ym + (t - ym) * .54
    yl = ym - (ym - b) * .54
    d = (r - l) * .21
    return (P(r - 14, t - dt).C(r - 72, t - dt * .30, cx + 66, t, cx - 2, t)
            .hv(l + 8, yu, .59)
            .C(l + 8, yu - (yu - ym) * .66, cx - d, ym + d * slope, cx, ym)
            .C(cx + d, ym - d * slope, r - 2, yl + (ym - yl) * .66, r - 2, yl)
            .vh(cx, b, .59).C(cx - 74, b, l + 58, b + db * .30, l, b + db))


def lc_s(f):
    p = f.t
    l, r = f.r(p)
    return stroke(p, s_path(l + 12, r - 10, f.X - p.y + OS, p.y - OS, pick(f.m, 68, 58), pick(f.m, 70, 60)))


def lc_t(f):
    p = f.p
    x = 246
    return stroke(p, P(x, pick(f.m, 690, 694) - p.y).L(x, 168).vh(x + 142, p.y - 6, .6, .5)
                  .C(x + 190, p.y - 6, x + 226, p.y + 2, x + 258, p.y + pick(f.m, 22, 8)),
                  line((84 + p.x * .6, f.X - p.y), (504 - p.x * .3, f.X - p.y)))


def u_paths(f, p, l, r):
    a = arch(l, r, f.X - p.y + OS, p.y)
    a.pts = [(l + r - x, f.X - y) for x, y in a.pts]
    return [line((r, f.X - p.y), (r, p.y)), a]


def lc_u(f, dx=0, squeeze=0):
    p = f.p
    l, r = f.s(p)
    return stroke(p, *u_paths(f, p, l + dx, r + dx - squeeze))


def lc_v(f):
    p = f.p
    l = pick(f.m, 66, 42) + p.x
    return stroke(p, line((l, f.X - p.y), (300, p.y), (600 - l, f.X - p.y)))


def lc_w(f):
    p = f.n
    l = pick(f.m, 40, 26) + p.x
    q = pick(f.m, 176, 178)
    return stroke(p, line((l, f.X - p.y), (q, p.y), (300, f.X * .74 - p.y), (600 - q, p.y), (600 - l, f.X - p.y)))


def lc_x(f):
    p = f.p
    l = pick(f.m, 76, 50) + p.x
    return stroke(p, line((l, f.X - p.y), (600 - l, p.y)), line((600 - l, f.X - p.y), (l, p.y)))


def lc_y(f):
    p = f.p
    l = pick(f.m, 66, 42) + p.x
    d = f.D + p.y - OS
    r = 600 - l
    t = f.X - p.y
    vx, vy = 302, p.y + 8
    k = (r - vx) / (t - vy)
    ey = -86
    ex = vx + k * (ey - vy)
    return stroke(p, line((l, t), (vx, vy)),
                  P(r, t).L(ex, ey).C(ex - 26, ey - 62, ex - 72, d, ex - 128, d))


def lc_z(f):
    p = f.p
    l = pick(f.m, 88, 64) + p.x * .8
    r = 600 - l
    return stroke(p, line((l, f.X - p.y), (r - 6, f.X - p.y), (l, p.y), (r, p.y)))


# ---------------------------------------------------------------- capitals

def uc_A(f, C):
    p = f.p
    l = pick(f.m, 44, 28) + p.x
    t = C - p.y
    y = pick(f.m, 214, 200)
    dx = (300 - l) * (y - p.y) / (t - p.y)
    return stroke(p, line((l, p.y), (300, t), (600 - l, p.y)), line((l + dx, y), (600 - l - dx, y)))


def uc_B(f, C):
    p = f.t
    l = f.ss + p.x
    r = 600 - f.rs - p.x
    t, b = C - p.y, p.y
    ym = b + (t - b) * .53
    cx = 316
    return stroke(p, line((l, t), (l, b)),
                  P(l, t).L(cx, t).hv(r - 28, (t + ym) / 2, .62).vh(cx, ym, .62).L(l, ym),
                  P(cx, ym).hv(r, (ym + b) / 2, .62).vh(cx, b, .62).L(l, b))


def uc_C(f, C):
    p = f.p
    l, r = f.r(p)
    return stroke(p, c_path(l, r - 2, C - p.y + OS, p.y - OS, 112, 112))


def D_paths(f, C, p, l, r):
    t, b = C - p.y, p.y
    return [P(l, b).L(l, t).L(l + 126, t).hv(r, t - 226, .6).L(r, b + 226).vh(l + 126, b, .6).L(l, b)]


def uc_D(f, C):
    p = f.p
    return stroke(p, *D_paths(f, C, p, f.ss + p.x, 600 - f.rs + 4 - p.x))


def uc_Dstroke(f, C):
    p = f.p
    bar = Pen(pick(f.m, 76, 104), pick(f.m, 71, 92))
    return union(stroke(p, *D_paths(f, C, p, f.ss + p.x + 26, 600 - f.rs + 12 - p.x)),
                 stroke(bar, line((12 + bar.x, C / 2 + 4), (322 - bar.x * .5, C / 2 + 4))))


def uc_E(f, C):
    p = f.p
    l, r = f.ss + 8 + p.x, 600 - f.ss + 4 - p.x
    t, b = C - p.y, p.y
    y = b + (t - b) * .525
    return stroke(p, line((r - 6, t), (l, t), (l, b), (r, b)), line((l, y), (r - 44, y)))


def uc_F(f, C):
    p = f.p
    l, r = f.ss + 16 + p.x, 600 - f.ss + 6 - p.x
    t = C - p.y
    y = p.y + (t - p.y) * .49
    return stroke(p, line((r, t), (l, t), (l, p.y)), line((l, y), (r - 46, y)))


def uc_G(f, C):
    p = f.p
    l, r = f.r(p)
    r -= 4
    t, b = C - p.y + OS, p.y - OS
    cx = (l + r) / 2 + 6
    y = pick(f.m, 326, 330)
    return stroke(p, P(r - 6, t - 104).C(r - 60, t - 34, cx + 72, t, cx, t).hv(l, (t + b) / 2)
                  .vh(cx, b).hv(r, b + 176, .58).L(r, y).L(cx + 22, y))


def uc_H(f, C):
    p = f.p
    l, r = f.s(p)
    y = C * .515
    return stroke(p, line((l, C - p.y), (l, p.y)), line((r, C - p.y), (r, p.y)), line((l, y), (r, y)))


def uc_I(f, C):
    p = f.p
    a = pick(f.m, 112, 84) + p.x * .8
    return stroke(p, line((300, C - p.y), (300, p.y)), line((a, C - p.y), (600 - a, C - p.y)),
                  line((a, p.y), (600 - a, p.y)))


def uc_J(f, C):
    p = f.p
    r = 600 - f.ss - 14 - p.x
    l = f.rs + 6 + p.x
    t, b = C - p.y, p.y - OS
    return stroke(p, P(210 + p.x * .5, t).L(r, t).L(r, b + 172).vh((l + r) / 2, b, .58)
                  .C((l + r) / 2 - 74, b, l + 28, b + 40, l, b + 122))


def uc_K(f, C):
    p = f.p
    l, r = f.ss + p.x, 600 - f.ss + 22 - p.x
    y = C * .35
    t = C - p.y
    k = .34
    return stroke(p, line((l, t), (l, p.y)), line((r - 14, t), (l, y)),
                  line((l + (r - 14 - l) * k, y + (t - y) * k), (r, p.y)))


def uc_L(f, C):
    p = f.p
    l, r = f.ss + 26 + p.x, 600 - f.ss + 10 - p.x
    return stroke(p, line((l, C - p.y), (l, p.y), (r, p.y)))


def uc_M(f, C):
    p = f.n
    l = pick(f.m, 62, 40) + p.x
    return stroke(p, line((l, p.y), (l, C - p.y), (300, C * pick(f.m, .43, .40)), (600 - l, C - p.y), (600 - l, p.y)))


def uc_N(f, C):
    p = f.p if not f.m.bold else Pen(122, 104)
    l, r = f.s(p)
    return stroke(p, line((l, p.y), (l, C - p.y), (r, p.y), (r, C - p.y)))


def O_ring(f, C, p, dx=0, squeeze=0):
    l, r = f.r(p)
    return ring(l - 4 + dx, r + 4 + dx - squeeze, p.y - OS, C - p.y + OS, .62)


def uc_O(f, C, dx=0, squeeze=0):
    return stroke(f.p, O_ring(f, C, f.p, dx, squeeze))


def uc_P(f, C):
    p = f.p
    l, r = f.ss + 8 + p.x, 600 - f.rs - p.x
    t = C - p.y
    y = C * .40
    return stroke(p, line((l, t), (l, p.y)), P(l, t).L(310, t).hv(r, (t + y) / 2, .62).vh(310, y, .62).L(l, y))


def uc_Q(f, C):
    p = f.p
    return stroke(p, O_ring(f, C, p), line((318, 176), (600 - 62 - p.x * .6, -58)))


def uc_R(f, C):
    p = f.p
    l, r = f.ss + p.x, 600 - f.rs - 8 - p.x
    t = C - p.y
    y = C * .43
    return stroke(p, line((l, t), (l, p.y)), P(l, t).L(300, t).hv(r, (t + y) / 2, .62).vh(300, y, .62).L(l, y),
                  line((318, y), (r + 14, p.y)))


def uc_S(f, C):
    p = f.p if not f.m.bold else Pen(126, 104)
    l, r = f.r(p)
    return stroke(p, s_path(l + 2, r - 2, C - p.y + OS, p.y - OS, 92, 96, .44))


def uc_T(f, C):
    p = f.p
    l = pick(f.m, 58, 36) + p.x * .9
    return stroke(p, line((l, C - p.y), (600 - l, C - p.y)), line((300, C - p.y), (300, p.y)))


def uc_U(f, C, dx=0, squeeze=0):
    p = f.p
    l, r = f.ss - 4 + p.x + dx, 600 - f.ss + 4 - p.x + dx - squeeze
    b = p.y - OS
    return stroke(p, P(l, C - p.y).L(l, b + 204).vh((l + r) / 2, b, .6).hv(r, b + 204, .6).L(r, C - p.y))


def uc_V(f, C):
    p = f.p
    l = pick(f.m, 46, 30) + p.x
    return stroke(p, line((l, C - p.y), (300, p.y), (600 - l, C - p.y)))


def uc_W(f, C):
    p = f.n
    l = pick(f.m, 30, 20) + p.x
    q = pick(f.m, 166, 170)
    return stroke(p, line((l, C - p.y), (q, p.y), (300, C * .66), (600 - q, p.y), (600 - l, C - p.y)))


def uc_X(f, C):
    p = f.p
    l = pick(f.m, 60, 38) + p.x
    return stroke(p, line((l + 10, C - p.y), (600 - l, p.y)), line((590 - l, C - p.y), (l, p.y)))


def uc_Y(f, C):
    p = f.p
    l = pick(f.m, 52, 32) + p.x
    y = C * .43
    return stroke(p, line((l, C - p.y), (300, y), (600 - l, C - p.y)), line((300, y), (300, p.y)))


def uc_Z(f, C):
    p = f.p
    l = pick(f.m, 78, 54) + p.x * .8
    return stroke(p, line((l + 6, C - p.y), (596 - l, C - p.y), (l, p.y), (600 - l, p.y)))


# ---------------------------------------------------------------- digits

def digit_paths(f):
    """Skeletons of 0-9, reused smaller for superscripts and fractions."""
    p = f.t
    l, r = f.r(p)
    C = f.C
    t, b = C - p.y, p.y
    T, B = t + OS, b - OS
    cx = 300
    d = {}
    d["0"] = [ring(l + 2, r - 2, B, T, .62)]
    d["1"] = [line((122 + p.x * .3, t - 122), (308, t), (308, b)), line((100 + p.x * .5, b), (516 - p.x * .5, b))]
    d["2"] = [P(l + 12, t - 116).C(l + 50, t - 36, cx - 76, T, cx, T).hv(r - 16, t - 172, .58, .58)
              .C(r - 16, t - 300, cx - 20, 200, l + 10, b).L(r - 4, b)]
    ym = b + (t - b) * .54
    d["3"] = [P(l + 20, t - 84).C(l + 60, t - 20, cx - 68, T, cx - 8, T).hv(r - 28, (T + ym) / 2 + 4, .6)
              .vh(cx - 10, ym, .6).L(cx - 62, ym),
              P(cx - 10, ym).hv(r - 2, (ym + B) / 2, .6).vh(cx - 14, B, .6)
              .C(cx - 92, B, l + 40, B + 30, l + 4, B + 104)]
    y4 = pick(f.m, 190, 186)
    d["4"] = [line((404, b), (404, t), (l - 8, y4), (r + 10, y4))]
    d["5"] = [P(r - 22, t).L(l + 40, t).L(l + 22, t - 268).C(l + 74, t - 226, cx - 44, t - 218, cx - 2, t - 218)
              .hv(r, (t - 218 + B) / 2, .6).vh(cx - 14, B, .6).C(cx - 92, B, l + 40, B + 28, l + 4, B + 98)]
    y6 = pick(f.m, 432, 440)
    six = [ring(l + 4, r - 4, B, y6 - p.y + 16, .58),
           P(l + 4, (B + y6 - p.y + 16) / 2).C(l + 4, 430, l + 118, t - 80, r - 96, t)]
    d["6"] = six
    d["9"] = [q.turned(300, C / 2) for q in six]
    d["7"] = [line((l + 4, t), (r - 4, t), (232, b))]
    y8 = b + (t - b) * .535
    d["8"] = [ring(l + 30, r - 30, y8, T, .58), ring(l + 2, r - 2, B, y8, .58)]
    return d


def digits(f):
    d = digit_paths(f)
    out = {k: stroke(f.t, *v) for k, v in d.items()}
    q = Pen(pick(f.m, 66, 80), pick(f.m, 64, 76))
    dy = pick(f.m, 104, 92)
    dx = pick(f.m, 62, 46)
    out["0"] = union(out["0"], stroke(q, line((300 - dx, f.C / 2 - dy), (300 + dx, f.C / 2 + dy))))
    return out


def small(f, paths, s, cx, y0, pen):
    """A digit or letter skeleton set small: scaled by s, foot of the ink at y0."""
    return stroke(pen, *[q.map(s, s, cx - 300 * s, y0 + pen.y - f.t.y * s) for q in paths])


# ---------------------------------------------------------------- accents

LOWER = "aeiouyncAEIOUYNC"


def horn_small(f, x, y):
    """Horn of a small letter: leaves the shoulder at (x, y), curls up."""
    p = f.p.scaled(pick(f.m, .92, .74), pick(f.m, .95, .80))
    e = 584 - p.x
    return stroke(p, P(x, y).C(x + (e - x) * .6, y - 6, e, y + 34, e, y + pick(f.m, 156, 164)))


def lc_ohorn(f):
    sq = pick(f.m, 48, 46)
    g = lc_o(f, dx=-pick(f.m, 22, 14), squeeze=sq)
    r = f.r(f.p)[1] - pick(f.m, 22, 14) - sq
    return union(g, horn_small(f, r - pick(f.m, 52, 40), f.X - pick(f.m, 80, 94)))


def lc_uhorn(f):
    sq = pick(f.m, 52, 50)
    dx = -pick(f.m, 26, 18)
    g = seat(f, lc_u(f, dx=dx, squeeze=sq))
    r = f.s(f.p)[1] + dx - sq
    return union(g, horn_small(f, r, f.X - pick(f.m, 56, 66)))


def horn_cap(f, x, y, h):
    p = f.p.scaled(pick(f.m, .92, .78), pick(f.m, .95, .80))
    e = 592 - p.x
    return stroke(p, P(x, y).C(x + (e - x) * .6, y - 6, e, y + 34, e, y + h))


def uc_Ohorn(f, C):
    sq = pick(f.m, 44, 42)
    dx = -pick(f.m, 26, 16)
    g = uc_O(f, C, dx=dx, squeeze=sq)
    r = f.r(f.p)[1] + 4 + dx - sq
    return union(g, horn_cap(f, r - pick(f.m, 40, 34), C - pick(f.m, 104, 112), 150))


def uc_Uhorn(f, C):
    sq = pick(f.m, 48, 48)
    dx = -pick(f.m, 30, 20)
    g = uc_U(f, C, dx=dx, squeeze=sq)
    r = 600 - f.ss + 4 - f.p.x + dx - sq
    return union(g, horn_cap(f, r, C - pick(f.m, 78, 88), 142))


# where marks centre, when it is not the middle of the cell
CENTRE = {"i": 304, "a": 300, "j": 390, "horn_o": 262, "horn_u": 258, "horn_O": 256, "horn_U": 250, "L": 300}


def accented(f, lower, upper, ch, parts):
    """Geometry of a letter with marks: (base with horn and dot, marks above)."""
    base, marks = parts[0], [ord(c) for c in parts[1:]]
    small_letter = base.islower()
    above = [k for k in marks if k in (mk.GRAVE, mk.ACUTE, mk.CIRC, mk.TILDE, mk.BREVE, mk.DIAER, mk.HOOK, mk.RING)]
    lv = mk.levels(f.m)
    double = len(above) == 2
    v = lv[("lc" if small_letter else "uc") + ("2" if double else "")]
    top = f.X
    cap = f.C
    if not small_letter:
        if double:
            cap = pick(f.m, 672, 660)
        elif mk.RING in above:
            cap = pick(f.m, 660, 650)
        top = cap
    cx = CENTRE.get(base, 300)
    if mk.HORN in marks:
        g = {"o": lambda: lc_ohorn(f), "u": lambda: lc_uhorn(f),
             "O": lambda: uc_Ohorn(f, cap), "U": lambda: uc_Uhorn(f, cap)}[base]()
        cx = CENTRE["horn_" + base]
    elif base == "i":
        g = i_stem(f) if above else lc_i(f)     # only a mark above takes the dot's place
    elif small_letter:
        g = lower[base](f)
    else:
        g = upper[base](f, cap)
    if mk.DOTB in marks:
        g = union(g, mk.dot_below(f.m, 440 if base == "y" else (300 if mk.HORN not in marks else cx + 6)))
    if mk.CEDIL in marks:
        g = union(g, mk.cedilla(f.m, v, 304))
    y0 = top + v.gap
    if mk.HORN in marks:
        v = replace(v, wave=v.wave * .88)       # room between the wave and the horn
    if double:
        shape, tone = above
        a = mk.stacked(f.m, v, shape, tone, cx, y0)
    elif above:
        a = mk.single(f.m, v, above[0], cx, y0)
    else:
        a = MultiPolygon()
    if mk.HORN in marks and not a.is_empty:
        while a.distance(g) < v.sep * .8 and a.bounds[0] > 20:
            a = shift(a, -3)
    return g, a


# ---------------------------------------------------------------- punctuation

def punctuation(f):
    m = f.m
    p, o, n, t = f.p, f.o, f.n, f.t
    X, C = f.X, f.C
    g = {}
    R, Ry = pick(m, 66, 90), pick(m, 64, 84)
    ax = AXIS
    top, bot = 790, -120                # reach of brackets and bars

    def comma(x, y=None, s=1.0):
        y = Ry - 4 if y is None else y
        return union(dot(x, y, R * s, Ry * s),
                     taper(x + R * .34 * s, y - 6, R * .66 * s, x - R * .72 * s, y - Ry * 2.35 * s, R * .36 * s))

    period = lambda x, y=None: dot(x, Ry - 4 if y is None else y, R, Ry)
    hi = X - Ry - 6
    g["."] = period(300)
    g[","] = comma(306)
    g[":"] = union(period(300), period(300, hi))
    g[";"] = union(comma(306), period(306, hi))
    g["…"] = union(*[dot(x, R * .8, R * .82, Ry * .82) for x in (100, 300, 500)])
    g["·"] = dot(300, 285, pick(m, 66, 75))      # also a frame of the spinner

    # quotes
    qt, qb = 760, 520
    r1, r2 = p.x * 1.08, p.x * .72
    tick = lambda x: taper(x, qt - r1, r1, x, qb + r2, r2)
    q2 = pick(m, 96, 104)
    g["'"] = tick(300)
    g['"'] = union(tick(300 - q2), tick(300 + q2))
    g["`"] = taper(206 + r1 * .4, 758 - r1, r1, 368, 602, r2)
    g["^"] = stroke(o, line((300 - 148, 520), (300, 742 - o.y), (300 + 148, 520)))

    def curl(x, y):     # a 9-shaped quote: dot on top, tail down to the left
        return comma(x, y, .92)

    cq = 700 - (Ry - 60)
    q3 = pick(m, 104, 116)
    turn = lambda geom, x, y: rotate(geom, 180, origin=(x, y))
    g["’"] = curl(312, cq)
    g["‘"] = turn(curl(312, cq), 306, 640)
    g["”"] = union(curl(306 - q3, cq), curl(306 + q3, cq))
    g["“"] = turn(g["”"], 300, 640)
    g["‚"] = curl(312, Ry * .9)
    g["„"] = union(curl(306 - q3, Ry * .9), curl(306 + q3, Ry * .9))

    # stems with a dot
    dy = Ry - 4
    g["!"] = union(taper(300, 740 - p.x * 1.1, p.x * 1.1, 300, 250, p.x * .78), dot(300, dy, R, Ry))
    qm = stroke(p, P(112 + p.x * .7, 616).C(172, 680, 226, 740 - p.y + 4, 300, 740 - p.y + 4)
                .hv(486 - p.x * .4, 566, .58).C(486 - p.x * .4, 440, 296, 440, 296, 256))
    g["?"] = union(qm, dot(296, dy, R, Ry))
    g["¡"] = turn(g["!"], 300, 265)
    g["¿"] = turn(g["?"], 300, 265)

    # brackets
    tb, bb = top - o.y, bot + o.y
    ym = (top + bot) / 2
    par = P(424, tb).C(286, tb - 120, 222, ym + 170, 222, ym).C(222, ym - 170, 286, bb + 120, 424, bb)
    if m.bold:
        par = par.map(dx=2)
    flip = lambda q: q.map(-1, 1, 600, 0)
    g["("] = stroke(o, par)
    g[")"] = stroke(o, flip(par))
    sq = line((436, tb), (238, tb), (238, bb), (436, bb))
    g["["] = stroke(o, sq)
    g["]"] = stroke(o, flip(sq))
    x0, x1 = 472 - o.x * .3, 296
    nib = 130 + o.x * .4
    br = [P(x0, tb).L(x0 - 40, tb).hv(x1, tb - 112, .6).L(x1, ym + 104).vh(nib, ym, .62, .5),
          P(x0, bb).L(x0 - 40, bb).hv(x1, bb + 112, .6).L(x1, ym - 104).vh(nib, ym, .62, .5)]
    g["{"] = stroke(o, *br)
    g["}"] = stroke(o, *[flip(q) for q in br])
    g["|"] = stroke(o, line((300, 830 - o.y), (300, -170 + o.y)))
    g["¦"] = stroke(o, line((300, 830 - o.y), (300, 420)), line((300, 240), (300, -170 + o.y)))
    sl = line((88 + o.x, -90 + o.y), (512 - o.x, 780 - o.y))
    g["/"] = stroke(o, sl)
    g["\\"] = stroke(o, flip(sl))

    # operators on the axis
    q = f.b
    a, z = 65 + q.x, 535 - q.x
    e = pick(m, 100, 118)
    arm = (z - a) / 2
    g["-"] = stroke(q, line((116 + q.x, ax), (484 - q.x, ax)))
    g["–"] = stroke(q, line((50 + q.x, ax), (550 - q.x, ax)))
    g["—"] = stroke(q, line((10 + q.x, ax), (590 - q.x, ax)))
    g["="] = stroke(q, line((a, ax + e), (z, ax + e)), line((a, ax - e), (z, ax - e)))
    g["+"] = stroke(q, line((a, ax), (z, ax)), line((300, ax - arm), (300, ax + arm)))
    g["±"] = union(stroke(o, line((a, ax + 56), (z, ax + 56)), line((300, ax - 110), (300, ax + 222))),
                   stroke(o, line((a, o.y), (z, o.y))) if not m.bold else stroke(o, line((a, o.y - 6), (z, o.y - 6))))
    h = 192
    lt = line((z - 4, ax + h), (a + 4, ax), (z - 4, ax - h))
    g["<"] = stroke(q, lt)
    g[">"] = stroke(q, flip(lt))
    c = 150
    g["×"] = stroke(o, line((300 - c, ax - c), (300 + c, ax + c)), line((300 - c, ax + c), (300 + c, ax - c)))
    dv = pick(m, 164, 178)
    g["÷"] = union(stroke(o, line((a, ax), (z, ax))), dot(300, ax + dv, R * .94, Ry * .94), dot(300, ax - dv, R * .94, Ry * .94))
    g["¬"] = stroke(o, line((a, ax + 60), (z, ax + 60), (z, ax - 110)))
    w, amp = 300 - (62 + o.x), pick(m, 62, 58)
    g["~"] = stroke(o, P(300 - w, ax - amp).C(300 - w * .9, ax + amp * 1.5, 300 - w * .42, ax + amp * 1.9, 300, ax)
                    .C(300 + w * .42, ax - amp * 1.9, 300 + w * .9, ax - amp * 1.5, 300 + w, ax + amp))
    g["_"] = stroke(o, line((44 + o.x, -110), (556 - o.x, -110)))
    st = pick(m, 176, 178)
    sp = Pen(pick(m, 72, 100), pick(m, 72, 96))
    ay = 275
    g["*"] = stroke(sp, *[line((300 - st * math.cos(q), ay - st * math.sin(q)), (300 + st * math.cos(q), ay + st * math.sin(q)))
                          for q in (math.pi / 2, math.pi / 6, -math.pi / 6)])

    # dense signs
    hs = Pen(pick(m, 68, 92), pick(m, 68, 86))
    g["#"] = stroke(hs, line((178, 24 + hs.y), (244, 666 - hs.y)), line((356, 24 + hs.y), (422, 666 - hs.y)),
                    line((66 + hs.x, 460), (554 - hs.x, 460)), line((46 + hs.x, 228), (534 - hs.x, 228)))
    pp = Pen(pick(m, 68, 88), pick(m, 66, 80))
    rw, rh = pick(m, 98, 98), pick(m, 118, 122)
    ox, oy = 44 + pp.x + rw, C - pp.y - rh + 6
    g["%"] = stroke(pp, ring(ox - rw, ox + rw, oy - rh, oy + rh), ring(600 - ox - rw, 600 - ox + rw, C - oy - rh, C - oy + rh),
                    line((506, C - pp.y), (94, pp.y)))
    ap = Pen(pick(m, 74, 104), pick(m, 72, 92))
    g["&"] = stroke(ap, P(552 - ap.x, ap.y).L(206, 470).C(176, 508, 166, 534, 166, 566)
                    .vh(278, C - ap.y + OS, .58).hv(386, 578, .58)
                    .C(386, 470, 46 + ap.x, 400, 46 + ap.x, 196).vh(236, ap.y - OS, .58)
                    .C(380, ap.y - OS, 470, 130, 500, 330))
    at = Pen(pick(m, 62, 78), pick(m, 60, 70))
    al, ar = 34 + at.x, 566 - at.x
    g["@"] = stroke(at, P(ar - 44, -66).C(ar - 90, -108, 380, -120, 322, -120).hv(al, 290, .6).vh(312, 700 - at.y, .6)
                    .hv(ar, 480, .6).L(ar, 236).C(ar, 90, ar - 118, 90, ar - 118, 220),
                    P(ar - 118, 440).L(ar - 118, 220),
                    ring(al + pick(m, 126, 122), ar - 118, 130 + at.y, 480 - at.y))
    dp = f.t
    l, r = f.r(dp)
    s = s_path(l + 4, r - 4, 640 - dp.y, 50 + dp.y, 84, 88, .38)
    g["$"] = union(stroke(dp, s), stroke(n, line((300, 750 - n.y), (300, 640 - dp.y)), line((300, 50 + dp.y), (300, -60 + n.y))))

    # guillemets
    gp = pick(m, Pen(72, 70), Pen(104, 92))
    gh, gw = 142, pick(m, 118, 104)
    ang = lambda x: line((x + gw, ax - 20 + gh), (x, ax - 20), (x + gw, ax - 20 - gh))
    gx = pick(m, 112, 100)
    g["‹"] = stroke(gp, ang(300 - gw / 2))
    g["›"] = stroke(gp, flip(ang(300 - gw / 2)))
    g["«"] = stroke(gp, ang(gx), ang(gx + pick(m, 176, 190)))
    g["»"] = stroke(gp, flip(ang(gx)), flip(ang(gx + pick(m, 176, 190))))
    return g


def signs(f):
    """Currency, legal and typographic signs, superscripts and fractions."""
    m = f.m
    p, n, t, o = f.p, f.n, f.t, f.o
    C, X = f.C, f.X
    d = digit_paths(f)
    g = {}
    sp = Pen(pick(m, 56, 78), pick(m, 54, 68))
    for ch, k in (("¹", "1"), ("²", "2"), ("³", "3")):
        g[ch] = small(f, d[k], .54, 300, 360, sp)
    g["°"] = stroke(Pen(pick(m, 62, 84), pick(m, 60, 74)), ring(300 - 96, 300 + 96, 520, 520 + 180, .5523))
    under = lambda y: stroke(sp, line((170, y), (430, y)))
    a2 = [P(210, 640).C(236, 676, 268, 690, 304, 690).hv(398, 600).L(398, 432),
          P(398, 576).L(300, 576).hv(196, 504).vh(290, 436).C(340, 436, 384, 458, 398, 504)]
    g["ª"] = union(stroke(Pen(pick(m, 54, 70), pick(m, 52, 58)), *a2), under(330))
    g["º"] = union(stroke(sp, ring(194, 406, 446, 690)), under(330))
    fp = Pen(pick(m, 48, 62), pick(m, 48, 56))
    bar = stroke(fp, line((70, 262), (530, 428)))
    fr = lambda a, b: union(small(f, d[a], .42, 168, 408, fp), bar, small(f, d[b], .42, 432, 0, fp))
    g["¼"], g["½"], g["¾"] = fr("1", "4"), fr("1", "2"), fr("3", "4")

    rp = Pen(pick(m, 54, 66), pick(m, 54, 64))
    circle = ring(26 + rp.x, 574 - rp.x, 345 - 274 + rp.y, 345 + 274 - rp.y, .5523)
    ip = Pen(pick(m, 54, 72), pick(m, 52, 66))
    g["©"] = union(stroke(rp, circle), stroke(ip, c_path(204, 392, 470, 220, 58, 58)))
    g["®"] = union(stroke(rp, circle), stroke(ip, line((226, 474), (226, 216)),
                                              P(226, 474).L(310, 474).hv(386, 410, .6).vh(310, 346, .6).L(226, 346),
                                              line((316, 346), (390, 216))))
    tp = Pen(pick(m, 50, 64), pick(m, 50, 60))
    g["™"] = stroke(tp, line((46, 664), (246, 664)), line((146, 664), (146, 400)),
                    line((318, 400), (318, 664), (436, 500), (554, 664), (554, 400)))
    g["¶"] = union(stroke(n, line((372, C - n.y), (372, -90)), line((500, C - n.y), (500, -90)),
                          line((250, C - n.y), (500, C - n.y))),
                   Polygon(ring(76, 380, 318, C, .6).pts))
    g["†"] = stroke(o, line((300, 740 - o.y), (300, -90 + o.y)), line((116 + o.x, 520), (484 - o.x, 520)))
    g["§"] = stroke(n, P(432, 640).C(400, 690, 350, 704, 300, 704).hv(168, 610, .6).C(168, 520, 450, 470, 450, 330)
                    .C(450, 270, 400, 232, 340, 214),
                    P(168, 50).C(200, 0, 250, -14, 300, -14).hv(432, 80, .6).C(432, 170, 150, 220, 150, 360)
                    .C(150, 420, 200, 458, 260, 476))

    l, r = f.r(p)
    c = c_path(l + 8, r - 8, X + 56 - p.y, 56 + p.y - OS, 88, 88)
    g["¢"] = union(stroke(p, c), stroke(n, line((312, X + 140 - n.y), (312, X + 40)), line((312, 90), (312, -40 + n.y))))
    g["£"] = stroke(p, P(506 - p.x * .4, C - 118).C(470, C - 58, 420, C - p.y + OS, 352, C - p.y + OS)
                    .hv(214, C - 190, .6).L(214, 200).C(214, 110, 170, p.y, 92 + p.x * .4, p.y).L(530 - p.x * .6, p.y),
                    line((86 + p.x * .5, 330), (436 - p.x * .4, 330)))
    q = Pen(pick(m, 74, 92), pick(m, 69, 80))
    lx = pick(m, 52, 32) + p.x
    g["¥"] = union(stroke(p, line((lx, C - p.y), (300, 330), (600 - lx, C - p.y)), line((300, 330), (300, p.y))),
                   stroke(q, line((108 + q.x, pick(m, 296, 304)), (492 - q.x, pick(m, 296, 304))),
                          line((108 + q.x, 160), (492 - q.x, 160))))
    el, er = 130 + p.x * .7, r + 4
    g["€"] = union(stroke(p, c_path(el, er, C - p.y + OS, p.y - OS, 104, 104)),
                   stroke(q, line((34 + q.x, 345 + pick(m, 66, 72)), (404 - q.x * .4, 345 + pick(m, 66, 72))),
                          line((34 + q.x, 345 - pick(m, 66, 72)), (380 - q.x * .4, 345 - pick(m, 66, 72)))))

    # the dong sign: a d with its bar, standing on a rule
    k = pick(m, .80, .79)
    y0 = pick(m, 142, 150)
    dp = Pen(p.w * pick(m, .96, .9), p.h * pick(m, .92, .80))
    rr = f.s(p)[1]
    body = [z.map(1, k, 0, y0) for z in d_paths(f, p, -16)]
    yb = pick(m, 648, 652)
    g["₫"] = union(stroke(dp, *body), stroke(q, line((rr - pick(m, 184, 196), yb), (590 - q.x, yb))),
                   stroke(q, line((82 + q.x, 14), (518 - q.x, 14))))

    lu, ru = f.s(p)
    g["µ"] = stroke(p, *u_paths(f, p, lu, ru), line((lu, X - p.y), (lu, f.D + p.y)))

    # letters of Latin-1 that carry no mark
    ls = Pen(pick(m, 66, 84), pick(m, 64, 78))
    g["ø"] = union(lc_o(f), stroke(ls, line((74 + ls.x, -46 + ls.y), (526 - ls.x, X + 46 - ls.y))))
    g["Ø"] = union(uc_O(f, C), stroke(ls, line((70 + ls.x, -50 + ls.y), (530 - ls.x, C + 50 - ls.y))))
    a = Pen(pick(m, 70, 88), pick(m, 68, 82))
    t1, b1 = X - a.y + OS, a.y - OS
    e0, e1, mid = 300, 572 - a.x, X * .505
    ering = (P(e0, mid).L(e1, mid).C(e1, mid + 150, e1 - 40, t1, (e0 + e1) / 2, t1).hv(e0, (t1 + b1) / 2, .6)
             .vh((e0 + e1) / 2 + 12, b1, .6).C(e1 - 52, b1, e1 - 26, b1 + 20, e1 - 6, b1 + 58))
    al = 28 + a.x
    g["æ"] = stroke(a, ering, P(al + 16, t1 - 66).C(al + 34, t1 - 16, al + 70, t1, al + 112, t1).hv(e0, t1 - 130, .6),
                    P(e0, X * .54).L(al + 104, X * .54).hv(al, (X * .54 + b1) / 2, .6).vh(al + 100, b1, .6)
                    .hv(e0, b1 + 130, .6))
    g["œ"] = stroke(a, ering, ring(al, e0, b1, t1))
    g["Æ"] = stroke(a, line((566 - a.x, C - a.y), (300, C - a.y), (26 + a.x, a.y)), line((324, C - a.y), (324, a.y), (572 - a.x, a.y)),
                    line((324, C * .52), (536 - a.x, C * .52)), line((130, 210), (324, 210)))
    g["Œ"] = stroke(a, line((572 - a.x, C - a.y), (316, C - a.y), (316, a.y), (576 - a.x, a.y)), line((316, C * .52), (540 - a.x, C * .52)),
                    P(316, C - a.y).L(250, C - a.y).hv(28 + a.x, C / 2, .62).vh(250, a.y, .62).L(316, a.y))
    b = f.t
    L = f.ss + b.x
    g["ß"] = stroke(b, P(L, b.y).L(L, 560).vh(290, 740 - b.y, .58).hv(442, 600, .58).C(442, 500, 300, 510, 300, 420)
                    .C(300, 330, 600 - f.rs - b.x, 340, 600 - f.rs - b.x, 180).vh(360, b.y - OS, .58)
                    .C(320, b.y - OS, 290, b.y, 262, b.y + 14))
    lb, _ = f.s(p)
    rb = f.r(p)[1]
    g["þ"] = stroke(p, line((lb, f.A - p.y), (lb, f.D + p.y)), bowl_r(lb, rb, X - p.y + OS, p.y - OS))
    g["Þ"] = stroke(p, line((lb, C - p.y), (lb, p.y)), P(lb, C - 130).L(310, C - 130).hv(rb, (C - 130 + 150) / 2, .62)
                    .vh(310, 150, .62).L(lb, 150))
    th = f.t
    lo, ro = f.r(th)
    g["ð"] = stroke(th, ring(lo, ro, th.y - OS, X - 40 - th.y), P(ro, 240).C(ro, 460, 380, 640, 200, f.A - th.y),
                    line((210, 566), (430, 700)))
    return g


# ---------------------------------------------------------------- assembly

VIET = ("ăâêôơưđĂÂÊÔƠƯĐ" "àáảãạằắẳẵặầấẩẫậèéẻẽẹềếểễệìíỉĩịòóỏõọồốổỗộờớởỡợùúủũụừứửữựỳýỷỹỵ"
        "ÀÁẢÃẠẰẮẲẴẶẦẤẨẪẬÈÉẺẼẸỀẾỂỄỆÌÍỈĨỊÒÓỎÕỌỒỐỔỖỘỜỚỞỠỢÙÚỦŨỤỪỨỬỮỰỲÝỶỸỴ")
LATIN1 = "ÀÁÂÃÄÅÇÈÉÊËÌÍÎÏÑÒÓÔÕÖÙÚÛÜÝàáâãäåçèéêëìíîïñòóôõöùúûüýÿŸ"


def required():
    """Every codepoint this module promises."""
    s = set(range(0x20, 0x7F)) | {0xA0, 0x131}
    s |= {ord(c) for c in VIET + LATIN1 + "ßæÆøØœŒþÞðÐ"}
    s |= {ord(c) for c in "¡¿«»‹›·•…–—‘’“”‚„°±×÷§©®™¶†¢£¥€₫¦¬µªº¹²³¼½¾"}
    return s | set(mk.COMBINING)


def name_of(cp):
    n = UV2AGL.get(cp)
    return n if n and not n.startswith("afii") else ("uni%04X" % cp if cp < 0x10000 else "u%05X" % cp)


def build(m: Metrics) -> dict[int, Glyph]:
    f = Face(m)
    lower = {k[3:]: v for k, v in globals().items() if k.startswith("lc_") and len(k) == 4}
    upper = {k[3:]: v for k, v in globals().items() if k.startswith("uc_") and len(k) == 4}
    base, top = {}, {}

    def seated(fn):
        return lambda f: seat(f, fn(f))

    empty = MultiPolygon()
    for ch, fn in list(lower.items()):
        lower[ch] = seated(fn) if ch in "abdghmnpqru" else fn
        base[ch] = lower[ch](f)
    for ch, fn in upper.items():
        base[ch] = fn(f, f.C)
    base.update(digits(f))
    base.update(punctuation(f))
    base.update(signs(f))
    base["đ"], base["Đ"] = seat(f, lc_dstroke(f)), uc_Dstroke(f, f.C)
    base["Ð"] = base["Đ"]
    base["ı"] = i_stem(f)
    base["•"] = dot(300, AXIS, pick(m, 128, 150), pick(m, 128, 146))
    base[" "] = base["\u00a0"] = empty
    for ch in dict.fromkeys(VIET + LATIN1):
        if ch in base:
            continue
        base[ch], top[ch] = accented(f, lower, upper, ch, unicodedata.normalize("NFD", ch))

    out = {}
    for ch, g in base.items():
        cp = ord(ch)
        a = top.get(ch, empty)
        out[cp] = Glyph(name_of(cp), tidy(union(g, a)) if not (g.is_empty and a.is_empty) else empty)
        if not a.is_empty:
            out[cp].base, out[cp].above = tidy(g), tidy(a)

    # combining marks: no width, drawn over the cell before them
    v = mk.levels(m)["lc"]
    for cp in mk.COMBINING:
        if cp == mk.HORN:
            g = horn_small(f, f.r(f.p)[1] - 40, f.X - 60)
        elif cp == mk.DOTB:
            g = mk.dot_below(m, 300)
        elif cp == mk.CEDIL:
            g = mk.cedilla(m, v, 304)
        else:
            g = mk.single(m, v, cp, 300, m.xh + v.gap)
        out[cp] = Glyph("uni%04X" % cp, tidy(shift(g, -600)))
        out[cp].combining = True
    return out
