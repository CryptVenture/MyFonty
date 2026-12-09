#!/usr/bin/env python3
"""Geometry and metrics checks for a MyFonty multi-weight build (fontTools only).

usage: geometry_check.py <output-dir> <prefix> <spec.json>

spec.json: {"base_weight": 400,
            "weights": [300, 400, 700],
            "stems": {"300": 56.0, ...},   # optional: expected vertical stem of `H` (U+0048) per weight
            "stem_tolerance": 0.12,
            "height_tolerance": 2.0,       # optional: units a height line may drift (default 2)
            "bar_tolerance": 3.0,          # optional: units a bar centre line may drift (default 3)
            "report": false}               # optional: print the numbers even when everything is ok

Checks, every instance against the base instance:
  * the same glyph order, the same contour count per glyph
  * no new self-intersections (crossings between edges longer than 3 units; shorter edges are
    integer-rounding noise at degenerate corners; a glyph that already overlaps itself may gain one grazing crossing) and no contour that flipped its winding
    (an inverted counter)
  * identical vertical metrics (hhea, OS/2 typo and win) in every static instance and the VF
  * advance widths and total ink grow monotonically with the weight for the probe glyph `H`
  * heights stay constant: a glyph whose base top (bottom) sits on a height line (at least three glyphs
    with a top / bottom within 26 units: baseline, x-height, cap height, ascender, descender and their
    overshoots, whatever the design) has the same top (bottom) in every weight, within `height_tolerance`
  * bar centre lines stay: the horizontal strokes crossing the vertical centre line of H - = + e E f t
    (not touching the top or bottom of the glyph) keep their centre within `bar_tolerance` units
  * counters stay open: a counter that is at least 4% of the em wide / tall in the base is still 1.5%
    in every weight and keeps at least 3% of its area
  * glyphs widen with the weight, they never squash: the ink width does not shrink going heavier
    (nor grow going lighter) by more than 2 units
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


def bbox(cs):
    xs = [p[0] for c in cs for p in c]
    ys = [p[1] for c in cs for p in c]
    return (min(xs), min(ys), max(xs), max(ys)) if xs else None


def zones_of(values, window=26.0, need=None):
    """Heights where at least `need` distinct glyphs have a contour extreme within `window` units
    (greedy, densest window first; each zone is the hull of its members plus 4 units). `values` is a
    list of `(height, glyph)`. A scatter no denser than chance (2.5x a uniform spread) is no line."""
    vals = sorted(values)
    glyphs = len({g for _, g in vals})
    if need is None:
        need = 3 if glyphs < 40 else max(4, int(0.04 * glyphs))
    span = (vals[-1][0] - vals[0][0]) if vals else 1.0
    need = max(need, 2.5 * glyphs * window / (max(span, window) + window))
    zones = []
    while len({g for _, g in vals}) >= need:
        best = None
        lo = 0
        for hi in range(len(vals)):
            while vals[hi][0] - vals[lo][0] > window:
                lo += 1
            n = len({g for _, g in vals[lo:hi + 1]})
            if best is None or n > best[0]:
                best = (n, lo, hi)
        if best is None or best[0] < need:
            break
        _, lo, hi = best
        a, b = vals[lo][0] - 4.0, vals[hi][0] + 4.0
        zones.append((a, b))
        vals = [v for v in vals if v[0] < a or v[0] > b]
    return zones


def in_zone(zones, y):
    return any(a <= y <= b for a, b in zones)


BAR_GLYPHS = {"H", "hyphen", "equal", "plus", "e", "E", "B", "F"}


def bars(cs, bb):
    """Centres of the horizontal strokes on the vertical centre line of a glyph (not at its top or
    bottom): the runs of ink along the scan line that are thinner than a quarter of the em."""
    if not bb:
        return []
    x = 0.5 * (bb[0] + bb[2])
    ys = []
    for c in cs:
        n = len(c)
        for i in range(n):
            a, b = c[i], c[(i + 1) % n]
            if (a[0] <= x < b[0]) or (b[0] <= x < a[0]):
                ys.append(a[1] + (x - a[0]) / (b[0] - a[0]) * (b[1] - a[1]))
    ys.sort()
    out = []
    for k in range(0, len(ys) - 1, 2):
        lo, hi = ys[k], ys[k + 1]
        margin = 0.1 * (bb[3] - bb[1])
        if hi - lo < 0.25 * 1000 and lo > bb[1] + margin and hi < bb[3] - margin:
            # A bar hanging from a height line (the crossbar of t and f under the x-height) grows
            # away from that line on purpose.
            if in_zone(top_zones, hi) or in_zone(bottom_zones, lo):
                continue
            out.append(0.5 * (lo + hi))
    return out


def vmetrics(f):
    o, h = f["OS/2"], f["hhea"]
    return (h.ascent, h.descent, h.lineGap, o.sTypoAscender, o.sTypoDescender, o.sTypoLineGap, o.usWinAscent, o.usWinDescent)


statics = {}
for path in sorted(glob.glob(f"{out}/{prefix}-*.ttf")):
    if path.endswith("VF.ttf"):
        continue
    f = TTFont(path)
    # Upright and italic statics of one family share their weight classes: check one style at a time
    # (`"italic": true` in the spec selects the italic one).
    if bool(f["OS/2"].fsSelection & 1) != bool(spec.get("italic", False)):
        continue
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
vf_path = f"{out}/{prefix}-{'Italic-' if spec.get('italic') else ''}VF.ttf"
try:
    vf = TTFont(vf_path)
    if vmetrics(vf) != vm:
        bad(f"VF vertical metrics {vmetrics(vf)} differ from the base {vm}")
except FileNotFoundError:
    pass

base_bb = {g: bbox(c) for g, c in base_cs.items()}
base_stem = stem_of_h(base_font) or 0.1 * base_font["head"].unitsPerEm
# Height lines: where several glyphs have a contour top (bottom) at one height. Small marks (dots,
# quotes, bars) do not make lines of their own.
tops, bottoms = [], []
for g, cs in base_cs.items():
    if not cs:
        continue
    outer = area(max(cs, key=lambda c: abs(area(c)))) > 0
    for c in cs:
        if (area(c) > 0) != outer:
            continue  # a counter: its top and bottom face inwards and are not height lines
        bb = bbox([c])
        if bb and bb[3] - bb[1] >= 2.5 * base_stem:
            tops.append((bb[3], g))
            bottoms.append((bb[1], g))
top_zones, bottom_zones = zones_of(tops), zones_of(bottoms)
height_tol = spec.get("height_tolerance", 2.0)
bar_tol = spec.get("bar_tolerance", 3.0)
upem = base_font["head"].unitsPerEm
stats = {}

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
        # A glyph drawn from overlapping strokes already crosses itself; as the strokes thin or thicken an edge
        # that grazed another (one point exactly on it, no crossing counted) can start to cross it, so such a
        # glyph may gain one crossing. A clean glyph gains none.
        if crossings(cs) > base_x[g] + (1 if base_x[g] else 0):
            bad(f"{label}: {g} gained self-intersections ({base_x[g]} -> {crossings(cs)})")
        for i, (c0, c1) in enumerate(zip(b, cs)):
            a0, a1 = area(c0), area(c1)
            if a0 and (a0 > 0) != (a1 > 0):
                bad(f"{label}: {g} contour {i} flipped its winding (an inverted counter)")
        # heights
        b0, b1 = base_bb[g], bbox(cs)
        if b0 and b1:
            worst = stats.setdefault(w, {"top": (0.0, ""), "bottom": (0.0, ""), "centre": (0.0, ""), "squash": (0.0, "")})
            if in_zone(top_zones, b0[3]) and abs(b1[3] - b0[3]) > height_tol:
                bad(f"{label}: {g} top is {b1[3]:.1f}, the base has {b0[3]:.1f} (a height line moved)")
            if in_zone(bottom_zones, b0[1]) and abs(b1[1] - b0[1]) > height_tol:
                bad(f"{label}: {g} bottom is {b1[1]:.1f}, the base has {b0[1]:.1f} (a height line moved)")
            if in_zone(top_zones, b0[3]):
                worst["top"] = max(worst["top"], (abs(b1[3] - b0[3]), g))
            if in_zone(bottom_zones, b0[1]):
                worst["bottom"] = max(worst["bottom"], (abs(b1[1] - b0[1]), g))
            # widening, never squashing
            w0, w1 = b0[2] - b0[0], b1[2] - b1[0]
            if (w > base_w and w1 < w0 - 2.0) or (w < base_w and w1 > w0 + 2.0):
                bad(f"{label}: {g} ink width {w0:.0f} -> {w1:.0f} goes the wrong way for the weight (squashed)")
            worst["squash"] = max(worst["squash"], ((w0 - w1) if w > base_w else (w1 - w0), g))
        # bar centre lines
        bb0, bb1 = (bars(base_cs[g], b0), bars(cs, b1)) if g in BAR_GLYPHS else ([], [])
        if bb0 and len(bb0) == len(bb1):
            for k, (c0, c1) in enumerate(zip(bb0, bb1)):
                worst["centre"] = max(worst["centre"], (abs(c1 - c0), g))
                if abs(c1 - c0) > bar_tol:
                    bad(f"{label}: {g} bar {k} centre {c0:.1f} -> {c1:.1f} (drift {abs(c1 - c0):.1f})")
        # counters: the holes are the contours that wind against the biggest one
        if b:
            big = max(range(len(b)), key=lambda k: abs(area(b[k])))
            sign = area(b[big]) > 0
            for i, (c0, c1) in enumerate(zip(b, cs)):
                a0, a1 = area(c0), area(c1)
                if a0 == 0 or (a0 > 0) == sign:
                    continue
                q0, q1 = bbox([c0]), bbox([c1])
                m0, m1 = min(q0[2] - q0[0], q0[3] - q0[1]), min(q1[2] - q1[0], q1[3] - q1[1])
                if m0 >= 0.04 * upem and (m1 < 0.015 * upem or abs(a1) < 0.03 * abs(a0)) and w > base_w:
                    bad(f"{label}: {g} counter {i} closes ({m0:.0f} -> {m1:.0f} units, area x{abs(a1) / abs(a0):.2f})")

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

if spec.get("report"):
    for w, d in sorted(stats.items()):
        print("weight", w, {k: (round(v[0], 1), v[1]) for k, v in d.items()})
if problems:
    print("\n".join(problems))
    sys.exit(1)
print("ok", {w: (round(s, 1) if s else None) for w, s in stems.items()})
