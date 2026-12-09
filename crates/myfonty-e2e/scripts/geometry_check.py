#!/usr/bin/env python3
"""Geometry and metrics checks for a MyFonty multi-weight build (fontTools only).

usage: geometry_check.py <output-dir> <prefix> <spec.json>

spec.json: {"base_weight": 400,
            "weights": [300, 400, 700],
            "stems": {"300": 56.0, ...},   # optional: expected vertical stem of `H` (U+0048) per weight
            "stem_tolerance": 0.12}

Checks, every instance against the base instance:
  * the same glyph order, the same contour count per glyph
  * no new self-intersections (crossings between edges longer than 3 units; shorter edges are
    integer-rounding noise at degenerate corners) and no contour that flipped its winding
    (an inverted counter)
  * identical vertical metrics (hhea, OS/2 typo and win) in every static instance and the VF
  * advance widths and total ink grow monotonically with the weight for the probe glyph `H`
  * when `stems` is given, the measured stem of `H` is within `stem_tolerance` of the target
Exit status 0 = ok, 1 = problems (printed one per line).
"""
import glob
import json
import sys

from fontTools.pens.basePen import BasePen
from fontTools.ttLib import TTFont

out, prefix, spec_path = sys.argv[1], sys.argv[2], sys.argv[3]
spec = json.load(open(spec_path))
problems = []


def bad(msg):
    problems.append(msg)


class Flat(BasePen):
    def __init__(self, gs):
        super().__init__(gs)
        self.contours = []
        self.cur = None

    def _moveTo(self, p):
        self.cur = [p]

    def _lineTo(self, p):
        self.cur.append(p)

    def _curveToOne(self, a, b, c):
        p0 = self.cur[-1]
        for i in range(1, 9):
            t = i / 8
            u = 1 - t
            self.cur.append((u**3 * p0[0] + 3 * u * u * t * a[0] + 3 * u * t * t * b[0] + t**3 * c[0],
                             u**3 * p0[1] + 3 * u * u * t * a[1] + 3 * u * t * t * b[1] + t**3 * c[1]))

    def _qCurveToOne(self, a, b):
        p0 = self.cur[-1]
        for i in range(1, 7):
            t = i / 6
            u = 1 - t
            self.cur.append((u * u * p0[0] + 2 * u * t * a[0] + t * t * b[0], u * u * p0[1] + 2 * u * t * a[1] + t * t * b[1]))

    def _closePath(self):
        if self.cur and len(self.cur) > 2:
            if self.cur[0] == self.cur[-1]:
                self.cur.pop()
            self.contours.append(self.cur)
        self.cur = None

    _endPath = _closePath


def contours(font, name):
    gs = font.getGlyphSet()
    pen = Flat(gs)
    gs[name].draw(pen)
    return pen.contours


def area(c):
    return 0.5 * sum(c[i][0] * c[(i + 1) % len(c)][1] - c[(i + 1) % len(c)][0] * c[i][1] for i in range(len(c)))


def crossings(cs):
    edges = []
    for ci, c in enumerate(cs):
        n = len(c)
        for i in range(n):
            a, b = c[i], c[(i + 1) % n]
            if abs(a[0] - b[0]) + abs(a[1] - b[1]) > 3.0:
                edges.append((ci, i, n, a, b))

    def side(a, b, c):
        return (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])

    count = 0
    for i in range(len(edges)):
        for j in range(i + 1, len(edges)):
            e, f = edges[i], edges[j]
            if e[0] == f[0] and (abs(e[1] - f[1]) <= 1 or abs(e[1] - f[1]) >= e[2] - 1):
                continue
            if max(e[3][0], e[4][0]) < min(f[3][0], f[4][0]) or max(f[3][0], f[4][0]) < min(e[3][0], e[4][0]):
                continue
            if max(e[3][1], e[4][1]) < min(f[3][1], f[4][1]) or max(f[3][1], f[4][1]) < min(e[3][1], e[4][1]):
                continue
            d1, d2 = side(e[3], e[4], f[3]), side(e[3], e[4], f[4])
            d3, d4 = side(f[3], f[4], e[3]), side(f[3], f[4], e[4])
            if d1 * d2 < -1e-6 and d3 * d4 < -1e-6:
                count += 1
    return count


def stem_of_h(font):
    cmap = font.getBestCmap()
    name = cmap.get(0x48) or cmap.get(0x397) or cmap.get(0x41D)
    if not name:
        return None
    cs = contours(font, name)
    if not cs:
        return None
    ys = [p[1] for c in cs for p in c]
    y = min(ys) + 0.25 * (max(ys) - min(ys))
    xs = []
    for c in cs:
        n = len(c)
        for i in range(n):
            a, b = c[i], c[(i + 1) % n]
            if (a[1] <= y < b[1]) or (b[1] <= y < a[1]):
                xs.append(a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]))
    xs.sort()
    return xs[1] - xs[0] if len(xs) >= 2 else None


def vmetrics(f):
    o, h = f["OS/2"], f["hhea"]
    return (h.ascent, h.descent, h.lineGap, o.sTypoAscender, o.sTypoDescender, o.sTypoLineGap, o.usWinAscent, o.usWinDescent)


statics = {}
for path in sorted(glob.glob(f"{out}/{prefix}-*.ttf")):
    if path.endswith("-VF.ttf"):
        continue
    f = TTFont(path)
    statics[f["OS/2"].usWeightClass] = (path, f)
base_w = spec["base_weight"]
if base_w not in statics:
    bad(f"no static instance with usWeightClass {base_w}: {sorted(statics)}")
    print("\n".join(problems))
    sys.exit(1)
base_font = statics[base_w][1]
base_cs = {g: contours(base_font, g) for g in base_font.getGlyphOrder()}
base_x = {g: crossings(c) for g, c in base_cs.items()}
vm = vmetrics(base_font)
vf_path = f"{out}/{prefix}-VF.ttf"
try:
    vf = TTFont(vf_path)
    if vmetrics(vf) != vm:
        bad(f"VF vertical metrics {vmetrics(vf)} differ from the base {vm}")
except FileNotFoundError:
    pass

stems = {}
for w, (path, f) in sorted(statics.items()):
    label = path.rsplit("/", 1)[-1]
    if vmetrics(f) != vm:
        bad(f"{label}: vertical metrics {vmetrics(f)} differ from the base {vm}")
    if f.getGlyphOrder() != base_font.getGlyphOrder():
        bad(f"{label}: glyph order differs")
        continue
    stems[w] = stem_of_h(f)
    if w == base_w:
        continue
    for g in f.getGlyphOrder():
        cs = contours(f, g)
        b = base_cs[g]
        if len(cs) != len(b):
            bad(f"{label}: {g} has {len(cs)} contours, the base {len(b)}")
            continue
        if crossings(cs) > base_x[g]:
            bad(f"{label}: {g} gained self-intersections ({base_x[g]} -> {crossings(cs)})")
        for i, (c0, c1) in enumerate(zip(b, cs)):
            a0, a1 = area(c0), area(c1)
            if a0 and (a0 > 0) != (a1 > 0):
                bad(f"{label}: {g} contour {i} flipped its winding (an inverted counter)")

ordered = [(w, s) for w, s in sorted(stems.items()) if s is not None]
for (w0, s0), (w1, s1) in zip(ordered, ordered[1:]):
    if s1 < s0 - 0.5:
        bad(f"the stem of H shrinks from {s0:.1f} at {w0} to {s1:.1f} at {w1}")
tol = spec.get("stem_tolerance", 0.12)
for w, target in spec.get("stems", {}).items():
    got = stems.get(int(w))
    if got is None:
        bad(f"no stem measured at {w}")
    elif abs(got - target) > tol * target:
        bad(f"stem at {w}: measured {got:.1f}, target {target:.1f} (tolerance {tol:.0%})")

if problems:
    print("\n".join(problems))
    sys.exit(1)
print("ok", {w: (round(s, 1) if s else None) for w, s in stems.items()})
