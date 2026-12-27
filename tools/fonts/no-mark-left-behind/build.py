"""Build the four styles of No Mark Left Behind into dist/.

    .venv/bin/python build.py
"""
import itertools
import math
import unicodedata
from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import newTable
from fontTools.feaLib.builder import addOpenTypeFeaturesFromString
from shapely import affinity
from shapely.geometry import MultiPolygon, Polygon
from shapely.geometry.polygon import orient

from nomark import letters
from nomark.engine import P, Pen, stroke, union
from nomark.marks import COMBINING
from nomark.metrics import BOLD, REGULAR, Glyph

try:
    from nomark import symbols
except ImportError:
    symbols = None

FAMILY = "No Mark Left Behind"
PS_FAMILY = FAMILY.replace(" ", "")
VERSION = "1.000"
SLANT = 9.0
EPOCH = 3850070400      # 2026-01-01 in the font epoch, so builds repeat exactly
DIST = Path(__file__).parent / "dist"
STYLES = [("Regular", REGULAR, False), ("Bold", BOLD, False),
          ("Italic", REGULAR, True), ("Bold Italic", BOLD, True)]


def notdef(m):
    p = Pen(m.stroke * .8, m.stroke * .75)
    box = P(90, 40).L(510, 40).L(510, m.cap - 40).L(90, m.cap - 40).L(90, 40)
    return Glyph(".notdef", stroke(p, box, P(90, 40).L(510, m.cap - 40)), upright=True)


def collect(m):
    glyphs = dict(symbols.build(m)) if symbols else {}
    glyphs.update(letters.build(m))
    return glyphs


def slant(g, m, edge=4):
    """Shear around half the x-height, then keep the ink inside the cell.

    A terminal may cut a glyph at its cell, and the horn of a slanted capital
    would be the first thing lost: slide such a letter over, and narrow it by
    the few percent that sliding cannot give. Marks above follow their letter.
    """
    if g.upright or g.geom.is_empty:
        return g.geom
    t = math.tan(math.radians(SLANT))
    shear = lambda q: affinity.affine_transform(q, [1, t, 0, 1, -t * m.xh / 2, 0])
    if g.combining:
        return shear(g.geom)
    base = shear(g.geom if g.above is None else g.base)
    x0, _, x1, _ = base.bounds
    room = m.adv - 2 * edge
    k = min(1, room / (x1 - x0))
    left = min(max(x0, edge), m.adv - edge - (x1 - x0) * k)
    fit = lambda q: affinity.affine_transform(q, [k, 0, 0, 1, left - k * x0, 0])
    base = fit(base)
    if g.above is None:
        return base
    above = fit(shear(g.above))
    over = max(0, above.bounds[2] - (m.adv - edge))
    return union(base, affinity.translate(above, -over, 0))


def outline(geom):
    pen = TTGlyphPen(None)
    if geom.is_empty:
        return pen.glyph()
    polys = geom.geoms if isinstance(geom, MultiPolygon) else [
        q for q in getattr(geom, "geoms", [geom]) if isinstance(q, Polygon)]
    for poly in polys:
        poly = orient(poly, -1)         # TrueType: outside clockwise
        for r in [poly.exterior, *poly.interiors]:
            pts = []
            for x, y in list(r.coords)[:-1]:
                q = (round(x), round(y))
                if not pts or q != pts[-1]:
                    pts.append(q)
            if len(pts) > 1 and pts[0] == pts[-1]:
                pts.pop()
            if len(pts) < 3:
                continue
            pen.moveTo(pts[0])
            for q in pts[1:]:
                pen.lineTo(q)
            pen.closePath()
    return pen.glyph()


def compositions(cmap):
    """(sequence of codepoints) -> codepoint, for every order a mark can come in."""
    out = {}
    for cp in cmap:
        d = unicodedata.normalize("NFD", chr(cp))
        if len(d) < 2 or any(ord(c) not in cmap for c in d):
            continue
        base, marks = d[0], d[1:]
        for order in set(itertools.permutations(marks)):
            for n in range(len(order)):
                head = unicodedata.normalize("NFC", base + "".join(order[:n]))
                if len(head) != 1 or ord(head) not in cmap:
                    continue
                whole = head + "".join(order[n:])
                # two marks above keep their order: the inner one comes first
                if unicodedata.normalize("NFC", whole) == chr(cp):
                    out[tuple(ord(c) for c in whole)] = cp
    return out


def features(glyphs):
    name = lambda cp: glyphs[cp].name
    subs = sorted(compositions(glyphs).items(), key=lambda kv: (-len(kv[0]), kv[0]))
    rules = "\n".join("    sub %s by %s;" % (" ".join(map(name, k)), name(v)) for k, v in subs)
    marks = " ".join(name(c) for c in COMBINING)
    bases = " ".join(g.name for cp, g in sorted(glyphs.items()) if cp not in COMBINING)
    return f"""
languagesystem DFLT dflt;
languagesystem latn dflt;
languagesystem latn VIT;
feature ccmp {{
  lookup compose {{
{rules}
  }} compose;
}} ccmp;
table GDEF {{
  GlyphClassDef [{bases}], , [{marks}], ;
}} GDEF;
"""


def build_style(style, m, italic, glyphs):
    order = [".notdef"]
    outlines = {".notdef": outline(notdef(m).geom)}
    metrics, cmap = {}, {}
    for cp in sorted(glyphs):
        g = glyphs[cp]
        cmap[cp] = g.name
        if g.name in outlines:
            continue
        order.append(g.name)
        outlines[g.name] = outline(slant(g, m) if italic else g.geom)

    fb = FontBuilder(m.upm, isTTF=True)
    fb.setupGlyphOrder(order)
    fb.setupCharacterMap(cmap)
    fb.setupGlyf(outlines)
    zero = {g.name for g in glyphs.values() if g.combining}
    glyf = fb.font["glyf"]
    for n in order:
        metrics[n] = (0 if n in zero else m.adv, getattr(glyf[n], "xMin", 0) if glyf[n].numberOfContours else 0)
    fb.setupHorizontalMetrics(metrics)
    fb.setupHorizontalHeader(ascent=m.asc, descent=-m.desc, lineGap=0,
                             caretSlopeRise=1000 if italic else 1,
                             caretSlopeRun=round(1000 * math.tan(math.radians(SLANT))) if italic else 0)

    ps = PS_FAMILY + "-" + style.replace(" ", "")
    full = FAMILY if style == "Regular" else f"{FAMILY} {style}"
    fb.setupNameTable({
        "familyName": FAMILY, "styleName": style,
        "uniqueFontIdentifier": f"{VERSION};{ps}",
        "fullName": full, "version": f"Version {VERSION}", "psName": ps,
        "description": "A monospace typeface for the terminal, drawn around the marks of Vietnamese.",
    })
    bold = m.bold
    selection = 1 << 7
    if italic:
        selection |= 1
    if bold:
        selection |= 1 << 5
    if not italic and not bold:
        selection |= 1 << 6
    fb.setupOS2(version=4, xAvgCharWidth=m.adv, usWeightClass=700 if bold else 400, usWidthClass=5, fsType=0,
                sTypoAscender=m.asc, sTypoDescender=-m.desc, sTypoLineGap=0,
                usWinAscent=m.asc, usWinDescent=m.desc, sxHeight=m.xh, sCapHeight=m.cap,
                fsSelection=selection, achVendID="THNH",
                yStrikeoutSize=m.stroke * 3 // 4, yStrikeoutPosition=letters.AXIS + m.stroke * 3 // 8,
                ulCodePageRange1=(1 << 0) | (1 << 8), usDefaultChar=0, usBreakChar=32, usMaxContext=3)
    os2 = fb.font["OS/2"]
    pan = os2.panose
    pan.bFamilyType, pan.bSerifStyle, pan.bWeight, pan.bProportion = 2, 15, 8 if bold else 5, 9
    os2.recalcUnicodeRanges(fb.font)
    os2.recalcCodePageRanges(fb.font)
    fb.setupPost(italicAngle=-SLANT if italic else 0, isFixedPitch=1,
                 underlinePosition=-120, underlineThickness=60 if not bold else 84)
    addOpenTypeFeaturesFromString(fb.font, features(glyphs))

    font = fb.font
    gasp = newTable("gasp")
    gasp.version, gasp.gaspRange = 1, {0xFFFF: 0x000A}      # grey, smoothed in both directions
    font["gasp"] = gasp
    head = font["head"]
    head.fontRevision = float(VERSION)
    head.macStyle = (1 if bold else 0) | (2 if italic else 0)
    head.created = head.modified = EPOCH
    font.recalcTimestamp = False
    path = DIST / f"{ps}.ttf"
    fb.save(path)
    print(f"{path}  {len(order)} glyphs, {path.stat().st_size // 1024} KB")


def main():
    DIST.mkdir(exist_ok=True)
    cache = {}
    for style, m, italic in STYLES:
        if m.bold not in cache:
            cache[m.bold] = collect(m)
        build_style(style, m, italic, cache[m.bold])
    if symbols is None:
        print("note: nomark/symbols.py is missing, built without it")


if __name__ == "__main__":
    main()
