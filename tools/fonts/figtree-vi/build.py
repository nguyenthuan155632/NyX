#!/usr/bin/env python3
"""Adds the Vietnamese letters to Figtree (variable, wght 300-900).

    ../.venv/bin/python build.py [output.ttf]

The font varies between two ends, 300 and 900, so each number that depends on the weight is
a pair (light, black). Existing glyphs are not touched: new ones are appended, with gvar deltas.
"""
import copy, sys, unicodedata
from pathlib import Path
from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.ttLib import TTFont
from fontTools.ttLib.tables import otTables as ot
from fontTools.ttLib.tables._g_l_y_f import Glyph, GlyphComponent, GlyphCoordinates
from fontTools.ttLib.tables.ttProgram import Program
from fontTools.ttLib.tables.TupleVariation import TupleVariation
from fontTools.varLib.hvar import add_HVAR
from fontTools.varLib.instancer import instantiateVariableFont

HERE = Path(__file__).parent
SOURCE = HERE / "figtree-original.ttf"
OUT = Path(sys.argv[1]) if len(sys.argv) > 1 else HERE / "figtree.ttf"
PEAK = {"wght": (0.0, 1.0, 1.0)}
ROUND, METRICS, OVERLAP = 0x4, 0x200, 0x400

font = TTFont(SOURCE)
glyf, gvar, hmtx, cmap = font["glyf"], font["gvar"], font["hmtx"], font.getBestCmap()
old_order = list(font.getGlyphOrder())
ends = [instantiateVariableFont(TTFont(SOURCE), {"wght": w}) for w in (300, 900)]
at = lambda ch: cmap[ord(ch)]


def box(name, m):
    g = ends[m]["glyf"]
    g[name].recalcBounds(g)
    return g[name]


def pair(f):
    return tuple(f(m) for m in (0, 1))


def plus(a, b):
    return tuple(x + y for x, y in zip(a, b))


# --- adding glyphs -------------------------------------------------------------------------

def register(name, glyph, advance, deltas, mark=False):
    glyf[name] = glyph
    glyph.recalcBounds(glyf)
    hmtx[name] = (round(advance[0]), glyph.xMin)
    d = [tuple(map(round, p)) for p in deltas]
    d += [(0, 0), (round(advance[1]) - round(advance[0]), 0), (0, 0), (0, 0)]
    gvar.variations[name] = [TupleVariation(PEAK, d)]
    font["GDEF"].table.GlyphClassDef.classDefs[name] = 3 if mark else 1


def draw(name, outlines, advance=(0, 0), mark=True):
    """outlines(m) gives the contours [[(x, y, on), ...], ...] at the light or the black end."""
    a, b = outlines(0), outlines(1)
    assert [[p[2] for p in c] for c in a] == [[p[2] for p in c] for c in b], name
    turned = []
    for ca, cb in zip(a, b):
        area = lambda c: sum(p[0] * q[1] - q[0] * p[1] for p, q in zip(c, c[1:] + c[:1]))
        assert area(ca) * area(cb) > 0, name
        turned.append((ca, cb) if area(ca) < 0 else (ca[::-1], cb[::-1]))  # outside is clockwise
    pa = [p for ca, _ in turned for p in ca]
    pb = [p for _, cb in turned for p in cb]
    g = Glyph()
    g.numberOfContours = len(turned)
    g.coordinates = GlyphCoordinates([(round(p[0]), round(p[1])) for p in pa])
    g.flags = bytearray(p[2] for p in pa)
    g.flags[0] |= 0x40
    g.endPtsOfContours, n = [], -1
    for ca, _ in turned:
        n += len(ca)
        g.endPtsOfContours.append(n)
    g.program = Program()
    g.program.fromBytecode(b"")
    register(name, g, advance,
             [(round(q[0]) - round(p[0]), round(q[1]) - round(p[1])) for p, q in zip(pa, pb)], mark)


def compose(name, parts, advance, own_metrics=True, mark=False):
    """parts: [(glyph, (x light, x black), (y light, y black)), ...]"""
    g = Glyph()
    g.numberOfContours = -1
    g.components, deltas = [], []
    for i, (part, x, y) in enumerate(parts):
        c = GlyphComponent()
        c.glyphName = part
        c.x, c.y = round(x[0]), round(y[0])
        c.flags = ROUND | (OVERLAP if i == 0 else 0) | (METRICS if i == 0 and own_metrics else 0)
        g.components.append(c)
        deltas.append((round(x[1]) - c.x, round(y[1]) - c.y))
    register(name, g, advance, deltas, mark)


# --- drawing -------------------------------------------------------------------------------

def stroke(nodes):
    """A pen stroke through nodes (x, y, direction x, direction y, width). Curves are quadratic."""
    sides = ([], [])
    for x, y, dx, dy, w in nodes:
        n = (dx * dx + dy * dy) ** 0.5
        nx, ny = -dy / n * w / 2, dx / n * w / 2
        sides[0].append((x + nx, y + ny, dx, dy))
        sides[1].append((x - nx, y - ny, dx, dy))
    path = []
    for k, side in enumerate(sides):
        points = []
        for (x0, y0, ax, ay), (x1, y1, bx, by) in zip(side, side[1:]):
            points.append((x0, y0, 1))
            cross = ax * by - ay * bx
            if abs(cross) > 1e-3:
                t = ((x1 - x0) * by - (y1 - y0) * bx) / cross
                points.append((x0 + ax * t, y0 + ay * t, 0))
            else:
                points.append(((x0 + x1) / 2, (y0 + y1) / 2, 0))
        points.append((*side[-1][:2], 1))
        path += points if k == 0 else points[::-1]
    return [path]


def scaled(name, sx, sy, foot):
    """An existing mark, centred on x = 0, made smaller, with its lowest point at `foot`."""
    def outlines(m):
        g, b = ends[m]["glyf"][name], box(name, m)
        cx, out, start = (b.xMin + b.xMax) / 2, [], 0
        for end in g.endPtsOfContours:
            out.append([((x - cx) * sx[m], foot[m] + (y - b.yMin) * sy[m], f & 1)
                        for (x, y), f in list(zip(g.coordinates, g.flags))[start:end + 1]])
            start = end + 1
        return out
    return outlines


def poly(*points):
    return lambda m: [[(p[0][m], p[1][m], 1) for p in points]]


exec((HERE / "design.py").read_text())   # the shapes and places of the new letters
font.setGlyphOrder(old_order + [n for n in glyf.glyphs if n not in set(old_order)])
glyf.glyphOrder = font.getGlyphOrder()
exec((HERE / "tables.py").read_text())   # cmap, kerning, mark positions, metrics
font.save(OUT)
print("saved", OUT, len(font.getGlyphOrder()) - len(old_order), "glyphs added")
