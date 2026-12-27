"""Stroke engine: skeleton paths expanded with an elliptical, round-ended pen.

A pen is wider than it is tall, a little in Regular and more in Bold, so that
letters with three horizontal strokes (a e s) keep their counters open.
"""
from dataclasses import dataclass

import numpy as np
from shapely import affinity
from shapely.geometry import LineString, Point
from shapely.ops import unary_union

SEG = 40        # samples per bezier
QUAD = 32       # samples per quarter of a round end
TOL = 0.25      # simplification tolerance, font units


@dataclass(frozen=True)
class Pen:
    w: float    # thickness of a vertical stroke
    h: float    # thickness of a horizontal stroke

    @property
    def x(self):
        return self.w / 2

    @property
    def y(self):
        return self.h / 2

    def scaled(self, f, g=None):
        return Pen(self.w * f, self.h * (f if g is None else g))


class P:
    """A skeleton path. Every method returns the path, so calls chain."""

    def __init__(self, x, y):
        self.pts = [(float(x), float(y))]

    def L(self, x, y):
        self.pts.append((float(x), float(y)))
        return self

    def C(self, x1, y1, x2, y2, x, y):
        p0 = np.array(self.pts[-1])
        p1, p2, p3 = np.array((x1, y1)), np.array((x2, y2)), np.array((x, y))
        for t in np.linspace(0, 1, SEG + 1)[1:]:
            s = 1 - t
            q = s**3 * p0 + 3 * s * s * t * p1 + 3 * s * t * t * p2 + t**3 * p3
            self.pts.append((float(q[0]), float(q[1])))
        return self

    def hv(self, x, y, k=0.58, k2=None):
        """Quarter turn that leaves horizontally and arrives vertically."""
        x0, y0 = self.pts[-1]
        k2 = k if k2 is None else k2
        return self.C(x0 + k * (x - x0), y0, x, y - k2 * (y - y0), x, y)

    def vh(self, x, y, k=0.58, k2=None):
        """Quarter turn that leaves vertically and arrives horizontally."""
        x0, y0 = self.pts[-1]
        k2 = k if k2 is None else k2
        return self.C(x0, y0 + k * (y - y0), x - k2 * (x - x0), y, x, y)

    def map(self, sx=1, sy=None, dx=0, dy=0):
        sy = sx if sy is None else sy
        q = P(0, 0)
        q.pts = [(x * sx + dx, y * sy + dy) for x, y in self.pts]
        return q

    def turned(self, cx, cy):
        """Half a turn around (cx, cy)."""
        q = P(0, 0)
        q.pts = [(2 * cx - x, 2 * cy - y) for x, y in self.pts]
        return q


def ring(x0, x1, y0, y1, k=0.58):
    cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
    return P(x0, cy).vh(cx, y1, k).hv(x1, cy, k).vh(cx, y0, k).hv(x0, cy, k)


def line(*pts):
    p = P(*pts[0])
    for q in pts[1:]:
        p.L(*q)
    return p


def stroke(pen, *paths):
    f = pen.w / pen.h
    parts = []
    for p in paths:
        pts = [(x, y * f) for x, y in p.pts]
        parts.append(LineString(pts).buffer(pen.w / 2, quad_segs=QUAD))
    return affinity.scale(unary_union(parts), 1, 1 / f, origin=(0, 0))


def dot(x, y, rx, ry=None):
    c = Point(0, 0).buffer(1, quad_segs=QUAD)
    return affinity.translate(affinity.scale(c, rx, rx if ry is None else ry, origin=(0, 0)), x, y)


def taper(x0, y0, r0, x1, y1, r1, squash=1.0):
    """A round-ended stroke whose radius goes from r0 to r1."""
    return dot(x0, y0, r0, r0 * squash).union(dot(x1, y1, r1, r1 * squash)).convex_hull


def union(*geoms):
    return unary_union([g for g in geoms if g is not None and not g.is_empty])


def shift(g, dx=0, dy=0):
    return affinity.translate(g, dx, dy)


def tidy(g):
    return g.simplify(TOL, preserve_topology=True)
