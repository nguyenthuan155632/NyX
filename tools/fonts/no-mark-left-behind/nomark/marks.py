"""Vietnamese and Latin marks, and where they sit on a letter.

Marks are drawn at four levels: over a small letter alone (`lc`) or stacked
(`lc2`), over a capital alone (`uc`) or stacked (`uc2`). A tone next to a
circumflex goes to its upper right; next to a breve it nests in the cup; a
tilde goes above either.
"""
from dataclasses import dataclass, replace

from .engine import P, Pen, dot, line, ring, stroke, taper, union

GRAVE, ACUTE, CIRC, TILDE = 0x300, 0x301, 0x302, 0x303
BREVE, DIAER, HOOK, RING = 0x306, 0x308, 0x309, 0x30A
HORN, DOTB, CEDIL = 0x31B, 0x323, 0x327
COMBINING = (GRAVE, ACUTE, CIRC, TILDE, BREVE, DIAER, HOOK, RING, HORN, DOTB, CEDIL)
TONES = (GRAVE, ACUTE, HOOK, TILDE, DOTB)


@dataclass(frozen=True)
class Level:
    pen: Pen
    gap: float          # letter to mark
    sep: float          # mark to mark
    acute: float        # ink heights
    circ: float
    breve: float
    tilde: float
    hook: float
    spread: float       # half width of circumflex and breve skeletons
    wave: float         # half width of the tilde skeleton
    lean: float         # horizontal run of acute and grave


def levels(m):
    if m.bold:
        return {
            "lc": Level(Pen(112, 90), 54, 26, 180, 164, 156, 152, 214, 112, 128, 88),
            "lc2": Level(Pen(104, 80), 38, 28, 178, 156, 150, 128, 202, 98, 124, 78),
            "uc": Level(Pen(108, 80), 34, 24, 164, 146, 138, 128, 194, 110, 128, 88),
            "uc2": Level(Pen(98, 66), 22, 17, 146, 122, 114, 104, 176, 94, 124, 74),
        }
    return {
        "lc": Level(Pen(72, 68), 54, 28, 172, 150, 140, 124, 200, 102, 122, 92),
        "lc2": Level(Pen(72, 66), 50, 34, 176, 150, 144, 118, 196, 92, 122, 82),
        "uc": Level(Pen(72, 66), 38, 28, 164, 138, 130, 118, 186, 102, 124, 92),
        "uc2": Level(Pen(70, 60), 28, 22, 150, 122, 112, 100, 174, 88, 120, 78),
    }


def acute(v, cx, y0, h=None, flip=1):
    h = h or v.acute
    r1, r0 = v.pen.x * 1.06, v.pen.x * 0.80
    q = v.pen.h / v.pen.w
    d = v.lean / 2
    return taper(cx - flip * d, y0 + r0 * q, r0, cx + flip * d, y0 + h - r1 * q, r1, q)


def grave(v, cx, y0, h=None):
    return acute(v, cx, y0, h, flip=-1)


def circumflex(v, cx, y0):
    b, t = y0 + v.pen.y, y0 + v.circ - v.pen.y
    return stroke(v.pen, line((cx - v.spread, b), (cx, t), (cx + v.spread, b)))


def breve(v, cx, y0):
    b, t = y0 + v.pen.y, y0 + v.breve - v.pen.y
    s = v.spread
    return stroke(v.pen, P(cx - s, t).vh(cx, b, 0.62, 0.56).hv(cx + s, t, 0.56, 0.62))


def tilde(v, cx, y0):
    w = v.wave
    q = (P(cx - w, 0).C(cx - w * .86, 1.28, cx - w * .42, 1.42, cx, .5)
         .C(cx + w * .42, -.42, cx + w * .86, -.28, cx + w, 1))
    lo, hi = min(y for _, y in q.pts), max(y for _, y in q.pts)
    k = (v.tilde - v.pen.h) / (hi - lo)     # the crest and the trough fill the height
    return stroke(v.pen, q.map(1, k, 0, y0 + v.pen.y - lo * k))


def hook(v, cx, y0, h=None):
    """A question mark without its dot, drawn thinner so that it stays open."""
    h = h or v.hook
    p = v.pen.scaled(0.86 if v.pen.w < 90 else 0.74, 0.88 if v.pen.w < 90 else 0.78)
    b, t = y0 + p.y, y0 + h - p.y
    r = h * 0.33
    ry = (t - b) * .36
    return stroke(p, P(cx - r, t - ry * .72).C(cx - r * .78, t - ry * .1, cx - r * .35, t, cx, t)
                  .hv(cx + r, t - ry, .56)
                  .C(cx + r, t - ry * 2.05, cx, t - ry * 1.75, cx, b))


def ringmark(v, cx, y0, h=None):
    h = h or v.hook * (0.98 if v.pen.w < 90 else 1.02)
    p = v.pen.scaled(0.78 if v.pen.w < 90 else 0.56, 0.78 if v.pen.w < 90 else 0.62)
    rx = (h - p.h) / 2 * 1.04
    return stroke(p, ring(cx - rx, cx + rx, y0 + p.y, y0 + h - p.y, .5523))


def dot_radius(m):
    return (80, 77) if m.bold else (59, 58)


def dot_below(m, cx, top=None):
    rx, ry = dot_radius(m)
    y = -235 + ry + (6 if m.bold else 32)
    return dot(cx, y, rx, ry)


def diaeresis(m, v, cx, y0):
    rx, ry = dot_radius(m)
    rx, ry = rx * .9, ry * .9
    d = 112 if m.bold else 104
    return union(dot(cx - d, y0 + ry, rx, ry), dot(cx + d, y0 + ry, rx, ry))


def cedilla(m, v, cx):
    p = v.pen.scaled(.86)
    return stroke(p, P(cx + 4, 20).L(cx - 6, -62).C(cx + 70, -58, cx + 92, -100, cx + 78, -138)
                  .C(cx + 62, -184, cx - 10, -190, cx - 62, -168))


def single(m, v, mark, cx, y0):
    if mark == ACUTE:
        return acute(v, cx + 14, y0)
    if mark == GRAVE:
        return grave(v, cx - 14, y0)
    if mark == CIRC:
        return circumflex(v, cx, y0)
    if mark == TILDE:
        return tilde(v, cx, y0)
    if mark == BREVE:
        return breve(v, cx, y0)
    if mark == HOOK:
        return hook(v, cx, y0)
    if mark == DIAER:
        return diaeresis(m, v, cx, y0 + 6)
    if mark == RING:
        return ringmark(v, cx, y0 - 8)
    raise KeyError(hex(mark))


TOP = 935       # no ink above this


def clear(fixed, place, start, step, gap):
    """Move a mark along one axis until it stands `gap` away from another."""
    at = start
    while place(at).distance(fixed) < gap:
        at += step
    return place(at)


def stacked(m, v, shape, tone, cx, y0):
    """Circumflex or breve together with a tone above."""
    p = v.pen
    low = circumflex if shape == CIRC else breve
    if tone == TILDE:
        c = low(v, cx, y0)
        # the wave follows the arms of a breve and the slopes of a circumflex
        return union(c, clear(c, lambda y: tilde(v, cx, y), y0 + p.h, 2, v.sep))
    if shape == BREVE:
        # the foot of the tone stands over the middle of the cup
        c = breve(v, cx, y0)
        t = replace(v, lean=v.lean * .8)
        d = t.lean / 2
        place = {ACUTE: lambda y: acute(t, cx + d - 4, y, min(v.acute, TOP - y)),
                 GRAVE: lambda y: grave(t, cx - d + 4, y, min(v.acute, TOP - y)),
                 HOOK: lambda y: hook(v, cx + 2, y, min(v.hook, TOP - y))}[tone]
        return union(c, clear(c, place, y0 + p.h, 2, v.sep))
    c0 = cx - pick_left(m)
    c = circumflex(v, c0, y0)
    up = y0 + v.circ * .50
    room = TOP - up
    if tone == HOOK:
        t = clear(c, lambda x: hook(v, x, up, min(v.hook * 1.1, room)), c0 + 90, 3, v.sep)
    elif tone == ACUTE:
        t = clear(c, lambda x: acute(v, x, up, min(v.acute, room)), c0 + 90, 3, v.sep)
    else:
        t = clear(c, lambda x: grave(v, x, up + 10, min(v.acute, room - 10)), c0 + 60, 3, v.sep)
    return union(c, t)


def pick_left(m):
    return 66 if m.bold else 58
