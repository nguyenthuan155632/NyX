"""Shared contract of No Mark Left Behind: the cell, the weights, and what a glyph is.

Every glyph module returns `dict[int, Glyph]` (codepoint -> Glyph) from a
function `build(m: Metrics)`. Geometry is a shapely (Multi)Polygon in font
units, origin at the left end of the baseline, y up. build.py turns it into
outlines, applies the slant of the italic styles and writes the font files.
"""
from dataclasses import dataclass, field
from typing import Any


@dataclass(frozen=True)
class Metrics:
    upm: int = 1000
    adv: int = 600          # every glyph is exactly this wide
    asc: int = 950          # top of the cell (hhea/typo/win ascent)
    desc: int = 250         # depth of the cell below the baseline (positive)
    xh: int = 530           # x-height
    cap: int = 690          # capital height
    ascender: int = 740     # b d f h k l
    descender: int = -200   # g j p q y
    stroke: int = 80        # stem weight: 80 Regular, 132 Bold
    bold: bool = False
    # The room above the letters is kept for Vietnamese marks:
    # lowercase marks live in xh+50 .. asc-20, capital marks in cap+40 .. asc-20.

    @property
    def cell_top(self) -> int:
        return self.asc

    @property
    def cell_bottom(self) -> int:
        return -self.desc


REGULAR = Metrics()
BOLD = Metrics(stroke=132, bold=True)


@dataclass
class Glyph:
    name: str               # glyph name, e.g. "a", "uni1EA5", "uni2500"
    geom: Any               # shapely Polygon / MultiPolygon (may be empty)
    upright: bool = False   # True: never slanted in italic (box drawing, blocks, symbols)
    anchors: dict = field(default_factory=dict)  # optional, e.g. {"top": (300, 530)}
    # Set on accented letters: the letter and the marks above it apart, so the
    # italic can pull the marks back into the cell after the slant.
    base: Any = None
    above: Any = None
    combining: bool = False  # True: advance 0, drawn over the previous cell
