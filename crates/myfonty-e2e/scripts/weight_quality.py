#!/usr/bin/env python3
"""Independent quality gate for a multi-weight font family (python3 + fontTools only).

usage:
  weight_quality.py <family-dir | font files ...> [--base W] [--json out.json] [--report out.txt]
                    [--strict] [--ideal] [--no-ots] [--no-vf] [--no-pairs] [--quiet] [--label NAME]
  weight_quality.py --refs [--ref-filter NAME ...] [--json out.json]   # score real system families

The input is the output folder of a MyFonty build (static `*.ttf`, optional `*-VF.ttf`, `myfonty.json` for
the base weight) or an explicit list of font files (`file.ttc#2` picks face 2). Every static weight is
measured on the same glyphs with the same rules, in 1000-unit em coordinates, always relative to the BASE
weight (the drawn one; `--base W` overrides). Italic styles are measured as their own series.

Checks (id; what it measures; owner of a defect). Limits live in THRESHOLDS (professional tier, the
default: real families on this Mac pass) and IDEAL (`--ideal`: the target for MyFonty's own output).

  stem_target       stem of H/I/l over the cap height vs the base, divided by the calibrated multiplier of
                    crates/myfonty-import/src/weightcal.rs (ln ratio)                           [planner]
  stem_monotonic    stems strictly grow with the weight                                          [planner]
  h_drift           median drift of a height group (flat/round x-height, flat/round cap, ascender,
                    descender, flat/round baseline) vs the base                                  [geometry]
  h_dev             worst glyph of a group vs the group's own drift (x vs z v w, C S vs O, y vs p q) [geometry]
  h_spread          spread of a group's heights inside ONE weight minus the base's spread        [geometry]
  h_overshoot       round minus flat height (x-height, cap height) change vs the base            [geometry]
  bar_centre/ratio  H crossbar centre (fraction of cap) and crossbar/stem ratio vs the base      [geometry]
  gap_loss          (gap_base - gap) / stem growth for stem-sided pairs HH II ll nn oo ...       [spacing]
  rhythm_min        gap / stem of the tightest stem-sided pair                                   [spacing]
  pair_collide      share of all text letter pairs (lower+lower, Upper+lower, Upper+Upper) whose ink
                    overlaps by > 6 units after kerning (HarfBuzz positions), beyond the base    [spacing/kerning]
  pair_touch        share closer than 6 units, beyond the base                                   [spacing/kerning]
  pair_depth        deepest overlap of a pair that had a gap >= 10 units in the base             [spacing/kerning]
  kern_ratio        strongest kern k_w / k_base over classic pairs (AV To ...)                   [kerning]
  counter_floor     narrowest counter channel of o O H n u D over the stem                       [geometry]
  squash_wgrow      ink width growth per unit of stem growth (a glyph that shrinks is squashed)  [geometry]
  selfx_new         glyphs whose contours cross themselves and did not in the base               [geometry]
  advance_ratio     mean advance vs the base for heavier weights                                 [spacing]
  vf_static         the variable font pinned at each static weight vs the static file (shape and
                    advances, in font units)                                                     [VF tables]
  vf_between        the VF at weights between the statics stays inside the neighbours' envelope  [VF tables]
  ots               OpenType Sanitizer accepts every TTF/OTF/WOFF/WOFF2 file                     [sfnt]

Fonts without Latin letters (other scripts, symbols, icons) get the generic checks only: stroke
thickness, per-sample height drift, pairs over an even sample of the cmap, self-intersections, VF, OTS.
Monospaced fonts skip the gap and width checks (fixed pitch).

Exit status 0 unless `--strict` and at least one FAIL. The text report lists every WARN / FAIL with the
weight, glyph or pair, the value, the limit and the owner; `--json` has everything (metrics too).
"""
import argparse
import glob
import io
import json
import math
import os
import re
import shutil
import subprocess
import sys
from collections import defaultdict

from fontTools.pens.basePen import BasePen
from fontTools.pens.boundsPen import BoundsPen
from fontTools.ttLib import TTFont, TTCollection

# --------------------------------------------------------------------------------------------------
# Thresholds. (warn, fail) on the absolute measured deviation, `lo`-style entries are lower bounds.
# Calibrated on real multi-weight families on this Mac (see docs/TESTING.md, "Calibration"): every
# professional family scores `pass` on every check, with the stated margin above the worst of them.
# --------------------------------------------------------------------------------------------------
# Each entry: (warn, fail, mode). mode "abs": |value| above the limit is bad; "hi": value above it is
# bad; "lo": value below it is bad.
THRESHOLDS = {
    # |ln(actual stem multiplier / target multiplier)|; real families sit within +-0.45 (300..900)
    "stem_target": (0.50, 0.80, "abs"),
    # relative step of stem/cap between neighbouring weights (must grow)
    "stem_monotonic": (0.03, 0.0, "lo"),
    # median drift (units, 1000 em) of a whole height group vs the base weight (families do grow the
    # x-height of heavy weights by up to ~65 units: Avenir Next Heavy)
    "h_drift": (75.0, 110.0, "abs"),
    # worst glyph of a group vs the group's own drift (x vs z v w, C S vs O ...)
    "h_dev": (12.0, 20.0, "abs"),
    # spread of a group's heights in ONE weight minus the base spread
    "h_spread": (8.0, 15.0, "abs"),
    # round minus flat height (overshoot) change vs base
    "h_overshoot": (12.0, 20.0, "abs"),
    # crossbar centre of H (fraction of cap) and crossbar/stem (relative)
    "bar_centre": (0.035, 0.06, "abs"),
    "bar_ratio": (0.40, 0.60, "abs"),
    # (gap_base - gap) / (stem - stem_base) for stem-sided pairs: 1.0 = the gap eats the whole stem growth
    # (Arial Bold I, Avenir Roman l do exactly that). Monospaced fonts are skipped.
    "gap_loss": (1.25, 1.60, "hi"),
    # gap / stem of the tightest stem-sided pair (Montserrat Black o-o is 0.18)
    "rhythm_min": (0.08, 0.0, "lo"),
    # share of letter pairs beyond the base that collide (gap < -6) / nearly touch (gap < 6)
    "pair_collide": (0.04, 0.08, "hi"),
    "pair_touch": (0.08, 0.14, "hi"),
    # deepest overlap (units) of a pair that had a gap >= 10 units in the base (Avenir Next Heavy: Tv -96)
    "pair_depth": (70.0, 110.0, "hi"),
    # narrowest counter channel / stem (o O H n u D), heavier weights only
    "counter_floor": (0.30, 0.15, "lo"),
    # glyphs that cross themselves and did not in the base (count)
    "selfx_new": (0, 2, "hi"),
    # ink width growth per unit of stem growth (a glyph that shrinks while its stems thicken is squashed)
    "squash_wgrow": (-0.8, -1.2, "lo"),
    # VF at a static weight vs the static file (font units)
    "vf_static": (3.0, 8.0, "hi"),
    # VF between statics: height / stem outside the neighbours' envelope (units)
    "vf_between": (12.0, 30.0, "hi"),
    # mean advance ratio w/base for heavier weights (real families: >= 1.0)
    "advance_ratio": (0.97, 0.92, "lo"),
    # strongest kern k_w / k_b over the classic pairs (real families: <= 1.5)
    "kern_ratio": (1.9, 3.0, "hi"),
    # sanitiser: 1 = rejected
    "ots": (0.5, 0.5, "hi"),
}

# The IDEAL tier (`--ideal`): what a hand-finished family would score. Professional families do NOT all
# pass it; it is the target for MyFonty's own output, so use it to rank what is left to fix.
IDEAL = {
    "stem_target": (0.25, 0.45, "abs"),
    "h_drift": (45.0, 70.0, "abs"),
    "h_dev": (6.0, 10.0, "abs"),
    "h_spread": (4.0, 8.0, "abs"),
    "h_overshoot": (6.0, 10.0, "abs"),
    "bar_centre": (0.02, 0.035, "abs"),
    "bar_ratio": (0.25, 0.40, "abs"),
    "gap_loss": (0.9, 1.2, "hi"),
    "rhythm_min": (0.18, 0.10, "lo"),
    "pair_collide": (0.006, 0.015, "hi"),
    "pair_touch": (0.03, 0.06, "hi"),
    "pair_depth": (12.0, 30.0, "hi"),
    "kern_ratio": (1.5, 2.2, "hi"),
    "vf_static": (1.5, 4.0, "hi"),
    "vf_between": (8.0, 16.0, "hi"),
}

# crates/myfonty-import/src/weightcal.rs STEM_CURVE (re-read from the source when it can be found)
STEM_CURVE = [(100.0, 0.30), (200.0, 0.50), (300.0, 0.72), (400.0, 1.00), (500.0, 1.22),
              (600.0, 1.44), (700.0, 1.65), (800.0, 1.88), (900.0, 2.12), (1000.0, 2.38)]


def load_stem_curve():
    here = os.path.dirname(os.path.abspath(__file__))
    cand = os.path.join(here, "../../myfonty-import/src/weightcal.rs")
    try:
        src = open(cand).read()
        m = re.search(r"STEM_CURVE:\s*&\[\(f64,\s*f64\)\]\s*=\s*&\[(.*?)\];", src, re.S)
        pts = re.findall(r"\(\s*([\d.]+)\s*,\s*([\d.]+)\s*\)", m.group(1))
        if len(pts) >= 5:
            return [(float(a), float(b)) for a, b in pts]
    except Exception:
        pass
    return STEM_CURVE


STEM_CURVE = load_stem_curve()


def stem_multiplier(w):
    c = STEM_CURVE
    if w <= c[0][0]:
        return c[0][1] * (0.6 + 0.4 * (max(w, 1.0) / c[0][0]))
    if w >= c[-1][0]:
        return c[-1][1] + (w - c[-1][0]) * (c[-1][1] - c[-2][1]) / (c[-1][0] - c[-2][0])
    for (a, ma), (b, mb) in zip(c, c[1:]):
        if w <= b:
            return ma + (w - a) / (b - a) * (mb - ma)
    return 1.0


# --------------------------------------------------------------------------------------------------
# outlines
# --------------------------------------------------------------------------------------------------
class FlatPen(BasePen):
    """Collects flattened closed contours scaled to a 1000 em."""

    def __init__(self, gs, scale):
        super().__init__(gs)
        self.k = scale
        self.contours = []
        self.cur = None

    def _moveTo(self, p):
        self.cur = [(p[0] * self.k, p[1] * self.k)]

    def _lineTo(self, p):
        self.cur.append((p[0] * self.k, p[1] * self.k))

    def _curveToOne(self, a, b, c):
        p0 = self._getCurrentPoint()
        k = self.k
        ln = (math.dist(p0, a) + math.dist(a, b) + math.dist(b, c)) * k
        n = max(3, min(24, int(ln / 22) + 2))
        for i in range(1, n + 1):
            t = i / n
            u = 1 - t
            self.cur.append(((u**3 * p0[0] + 3 * u * u * t * a[0] + 3 * u * t * t * b[0] + t**3 * c[0]) * k,
                             (u**3 * p0[1] + 3 * u * u * t * a[1] + 3 * u * t * t * b[1] + t**3 * c[1]) * k))

    def _qCurveToOne(self, a, b):
        p0 = self._getCurrentPoint()
        k = self.k
        ln = (math.dist(p0, a) + math.dist(a, b)) * k
        n = max(3, min(24, int(ln / 22) + 2))
        for i in range(1, n + 1):
            t = i / n
            u = 1 - t
            self.cur.append(((u * u * p0[0] + 2 * u * t * a[0] + t * t * b[0]) * k,
                             (u * u * p0[1] + 2 * u * t * a[1] + t * t * b[1]) * k))

    def _closePath(self):
        self._finish()

    def _endPath(self):
        self._finish()

    def _finish(self):
        c = self.cur
        self.cur = None
        if not c:
            return
        out = [c[0]]
        for p in c[1:]:
            if abs(p[0] - out[-1][0]) > 1e-6 or abs(p[1] - out[-1][1]) > 1e-6:
                out.append(p)
        if len(out) > 1 and abs(out[0][0] - out[-1][0]) < 1e-6 and abs(out[0][1] - out[-1][1]) < 1e-6:
            out.pop()
        if len(out) >= 3:
            self.contours.append(out)


def runs_of(xs):
    """Non-zero winding runs from sorted (x, dir)."""
    xs.sort()
    w = 0
    out = []
    start = 0.0
    for x, d in xs:
        nw = w + d
        if w == 0 and nw != 0:
            start = x
        elif w != 0 and nw == 0:
            out.append((start, x))
        w = nw
    return out


class Glyph:
    __slots__ = ("name", "adv", "contours", "bounds", "_e", "_te", "_prof", "_area")

    def __init__(self, name, adv, contours, bounds):
        self.name = name
        self.adv = adv
        self.contours = contours
        self.bounds = bounds  # None for empty glyphs
        self._e = None
        self._te = None
        self._prof = None
        self._area = None

    @property
    def edges(self):
        if self._e is None:
            e = []
            for c in self.contours:
                n = len(c)
                for i in range(n):
                    (x0, y0), (x1, y1) = c[i], c[(i + 1) % n]
                    if y0 != y1:
                        e.append((x0, y0, x1, y1))
            self._e = e
        return self._e

    @property
    def tedges(self):
        if self._te is None:
            te = []
            for c in self.contours:
                n = len(c)
                for i in range(n):
                    (x0, y0), (x1, y1) = c[i], c[(i + 1) % n]
                    if x0 != x1:
                        te.append((x0, y0, x1, y1))
            self._te = te
        return self._te

    def hruns(self, y):
        xs = []
        for x0, y0, x1, y1 in self.edges:
            if y0 <= y < y1:
                xs.append((x0 + (y - y0) * (x1 - x0) / (y1 - y0), 1))
            elif y1 <= y < y0:
                xs.append((x0 + (y - y0) * (x1 - x0) / (y1 - y0), -1))
        return runs_of(xs)

    def vruns(self, x):
        xs = []
        for x0, y0, x1, y1 in self.tedges:  # scan along y at fixed x
            if x0 <= x < x1:
                xs.append((y0 + (x - x0) * (y1 - y0) / (x1 - x0), 1))
            elif x1 <= x < x0:
                xs.append((y0 + (x - x0) * (y1 - y0) / (x1 - x0), -1))
        return runs_of(xs)

    @property
    def lsb(self):
        return self.bounds[0] if self.bounds else 0.0

    @property
    def rsb(self):
        return self.adv - self.bounds[2] if self.bounds else 0.0

    @property
    def ink_w(self):
        return self.bounds[2] - self.bounds[0] if self.bounds else 0.0

    @property
    def ink_h(self):
        return self.bounds[3] - self.bounds[1] if self.bounds else 0.0

    def areas(self):
        """(outer_area, counter_area): shoelace, the largest contour decides the outer sign."""
        if self._area is None:
            ar = []
            for c in self.contours:
                s = 0.0
                for i in range(len(c)):
                    x0, y0 = c[i]
                    x1, y1 = c[(i + 1) % len(c)]
                    s += x0 * y1 - x1 * y0
                ar.append(s / 2)
            if not ar:
                self._area = (0.0, 0.0, 0)
            else:
                big = max(ar, key=abs)
                sign = 1 if big > 0 else -1
                outer = sum(abs(a) for a in ar if a * sign > 0)
                inner = [abs(a) for a in ar if a * sign < 0]
                self._area = (outer, sum(inner), len(inner))
        return self._area

    def profile(self, step=8):
        """row index -> (leftmost ink x, rightmost ink x) at y = row*step + step/2."""
        if self._prof is None:
            prof = {}
            if self.bounds:
                lo = int(math.floor(self.bounds[1] / step))
                hi = int(math.floor(self.bounds[3] / step))
                for k in range(lo, hi + 1):
                    r = self.hruns(k * step + step / 2)
                    if r:
                        prof[k] = (r[0][0], r[-1][1])
            self._prof = prof
        return self._prof


STEP = 8


class Face:
    """One font at one weight (a static file or an instantiated variable font)."""

    def __init__(self, font, label, weight, italic=False, path=None):
        self.font = font
        self.label = label
        self.weight = weight
        self.italic = italic
        self.path = path
        self.upm = font["head"].unitsPerEm
        self.k = 1000.0 / self.upm
        self.cmap = font.getBestCmap() or {}
        self.order = font.getGlyphOrder()
        self.gs = font.getGlyphSet()
        self._g = {}
        self._gid = {}
        self.hmtx = font["hmtx"].metrics

    def by_name(self, name):
        g = self._g.get(name)
        if g is None:
            pen = FlatPen(self.gs, self.k)
            self.gs[name].draw(pen)
            bp = BoundsPen(self.gs)
            self.gs[name].draw(bp)
            b = tuple(v * self.k for v in bp.bounds) if bp.bounds else None
            g = Glyph(name, self.hmtx[name][0] * self.k, pen.contours, b)
            self._g[name] = g
        return g

    def glyph(self, ch):
        n = self.cmap.get(ord(ch))
        return self.by_name(n) if n else None

    def has(self, s):
        return all(ord(c) in self.cmap for c in s)


# --------------------------------------------------------------------------------------------------
# stats helpers
# --------------------------------------------------------------------------------------------------
def median(v):
    v = sorted(x for x in v if x is not None and math.isfinite(x))
    if not v:
        return None
    m = len(v) // 2
    return v[m] if len(v) % 2 else (v[m - 1] + v[m]) / 2


def pct(v, p):
    v = sorted(v)
    if not v:
        return None
    i = min(len(v) - 1, max(0, int(round(p * (len(v) - 1)))))
    return v[i]


LOWER = "abcdefghijklmnopqrstuvwxyz"
UPPER = "ABCDEFGHIJKLMNOPQRSTUVWXYZ"
DIGITS = "0123456789"
LETTERS = LOWER + UPPER
CAP_FLAT = "EFHILTZ"
CAP_ROUND = "OCGSQ"
XH_FLAT = "xzvw"
XH_ROUND = "ocesa"
ASC = "bdhkl"
DESC = "pqgy"
STEM_PAIRS = ["HH", "II", "ll", "nn", "HI", "nu", "oo", "HO", "OO", "no", "oh", "ol"]
HEIGHT_GROUPS = [
    ("flat x-height", "xzvw", "top", "h_flat_xh"),
    ("round x-height", "oces", "top", "h_round_xh"),
    ("flat cap height", "EFHILTZ", "top", "h_cap_flat"),
    ("round cap height", "OCGSQ", "top", "h_cap_round"),
    ("ascender", "bdhkl", "top", "h_asc"),
    ("descender", "pqgy", "bottom", "h_desc"),
    ("flat baseline", "HEIxzLTil", "bottom", "h_base_flat"),
    ("round baseline", "OoCcesS", "bottom", "h_base_round"),
]
CW_GLYPHS = "oOHnuD"
KERN_PAIRS = ["AV", "AT", "AY", "AW", "LT", "LV", "LY", "PA", "TA", "TO", "To", "Ta", "Te", "Tr", "VA", "Va",
              "Ve", "Vo", "WA", "Wa", "YA", "Ya", "Yo", "FA", "Fa", "ov", "ow", "oy", "av", "ay", "r.", "y."]


def hb_shape_path():
    return shutil.which("hb-shape") or ("/opt/homebrew/bin/hb-shape" if os.path.exists("/opt/homebrew/bin/hb-shape") else None)


GLYPH_RE = re.compile(r"(\d+)=(\d+)(?:@(-?\d+),(-?\d+))?\+(-?\d+)")


def shape_lines(path, lines):
    """hb-shape each line (a string of characters); returns per line [(gid, x_origin, advance)] or None."""
    exe = hb_shape_path()
    if not exe:
        return None
    import tempfile
    with tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False, encoding="utf-8") as tf:
        tf.write("\n".join(lines) + "\n")
        tn = tf.name
    try:
        cp = subprocess.run([exe, path, "--text-file=" + tn, "--no-glyph-names", "--direction=ltr"],
                            capture_output=True, text=True, timeout=300)
    finally:
        os.unlink(tn)
    if cp.returncode != 0:
        return None
    res = []
    for ln in cp.stdout.strip().splitlines():
        pen = 0
        seq = []
        for m in GLYPH_RE.finditer(ln):
            gid, _cl, dx, dy, adv = m.groups()
            seq.append((int(gid), pen + (int(dx) if dx else 0), int(adv)))
            pen += int(adv)
        res.append(seq)
    return res


# --------------------------------------------------------------------------------------------------
# per-face measurements
# --------------------------------------------------------------------------------------------------
def top(face, chars):
    v = []
    for c in chars:
        g = face.glyph(c)
        if g and g.bounds:
            v.append(g.bounds[3])
    return median(v)


def bottom(face, chars):
    v = []
    for c in chars:
        g = face.glyph(c)
        if g and g.bounds:
            v.append(g.bounds[1])
    return median(v)


def stem_of(face, ch, want_runs, rows=36):
    """Typical stem width of `ch`: the median run width over rows where the glyph has exactly
    `want_runs` runs (H: two stems, I/l: one). Serifs and brackets occupy few rows, so the median is
    the bare stem."""
    g = face.glyph(ch)
    if not g or not g.bounds:
        return None
    w = []
    h = g.ink_h
    for i in range(rows):
        y = g.bounds[1] + h * (0.08 + 0.84 * i / (rows - 1))
        r = g.hruns(y)
        if len(r) == want_runs:
            w.extend(b - a for a, b in r)
    return median(w)


def round_stem(face, ch, ref):
    """Thickness of the walls of a round letter (o) at mid-height: mean of the outermost two runs."""
    g = face.glyph(ch)
    if not g or not g.bounds:
        return None
    mid = (g.bounds[1] + g.bounds[3]) / 2
    ws = []
    for d in (-0.04, 0.0, 0.04):
        r = g.hruns(mid + d * ref)
        if len(r) >= 2:
            ws.append((r[0][1] - r[0][0] + r[-1][1] - r[-1][0]) / 2)
    return median(ws)


def generic_stroke(face, chars):
    """Typical stroke thickness over many glyphs, any script: for each row the short runs; the lower
    quartile of the runs below 25% em; median over glyphs."""
    per = []
    for ch in chars:
        g = face.glyph(ch)
        if not g or not g.bounds or g.ink_h < 50:
            continue
        runs = []
        n = 12
        for i in range(1, n):
            y = g.bounds[1] + g.ink_h * i / n
            for a, b in g.hruns(y):
                if 4 < b - a < 250:
                    runs.append(b - a)
        if runs:
            per.append(pct(runs, 0.3))
    return median(per)


def measure_face(face, sample):
    """All the raw numbers of one face; `sample` is the list of characters used for per-glyph metrics."""
    m = {}
    cap = top(face, CAP_FLAT) or top(face, "ABCDEFGHIJKLMNOPQRSTUVWXYZ")
    m["cap"] = cap
    m["flat_xh"] = top(face, XH_FLAT)
    m["round_xh"] = top(face, "oces")
    m["cap_flat"] = top(face, CAP_FLAT)
    m["cap_round"] = top(face, CAP_ROUND)
    m["asc"] = top(face, ASC)
    m["desc"] = bottom(face, DESC)
    m["base_flat"] = bottom(face, "HEIxz")
    m["base_round"] = bottom(face, "OoCc")
    for ch in "xo":
        g = face.glyph(ch)
        if g and g.bounds:
            m["top_" + ch] = g.bounds[3]
    # stems
    st = {}
    if cap:
        st["H"] = stem_of(face, "H", 2)
        st["I"] = stem_of(face, "I", 1)
        st["l"] = stem_of(face, "l", 1)
        st["o"] = round_stem(face, "o", cap)
        st["O"] = round_stem(face, "O", cap)
    vals = [st.get(c) for c in "HIl" if st.get(c)]
    m["stem"] = median(vals)
    m["stem_o"] = st.get("o")
    m["stems"] = st
    # crossbar of H
    g = face.glyph("H")
    if g and g.bounds and cap:
        cx = (g.bounds[0] + g.bounds[2]) / 2
        r = [(a, b) for a, b in g.vruns(cx) if g.bounds[1] + 0.2 * cap < (a + b) / 2 < g.bounds[1] + 0.85 * cap]
        if r:
            a, b = r[0]
            m["bar_centre"] = ((a + b) / 2 - g.bounds[1]) / cap
            m["bar"] = b - a
    # generic stroke (works without Latin)
    m["stroke"] = generic_stroke(face, sample)
    # per glyph
    glyphs = {}
    for ch in sample:
        g = face.glyph(ch)
        if not g or not g.bounds:
            continue
        outer, inner, n_in = g.areas()
        glyphs[ch] = {"w": g.ink_w, "h": g.ink_h, "lsb": g.lsb, "rsb": g.rsb, "adv": g.adv,
                      "ymin": g.bounds[1], "ymax": g.bounds[3], "cnt": inner, "ink": outer - inner, "n_cnt": n_in}
    m["glyphs"] = glyphs
    advs = [v["adv"] for v in glyphs.values()]
    m["mean_adv"] = sum(advs) / len(advs) if advs else None
    return m


# --------------------------------------------------------------------------------------------------
# self intersection
# --------------------------------------------------------------------------------------------------
def _ccw(ax, ay, bx, by, cx, cy):
    return (bx - ax) * (cy - ay) - (by - ay) * (cx - ax)


def self_crossings(g, min_len=3.0):
    """Number of proper crossings between non-adjacent edges of the SAME contour (loops, bow-ties).
    Edges shorter than `min_len` units are ignored (rounding noise at degenerate corners)."""
    total = 0
    for c in g.contours:
        n = len(c)
        if n < 4:
            continue
        segs = [(c[i], c[(i + 1) % n]) for i in range(n)]
        long_ = [i for i, (a, b) in enumerate(segs) if math.dist(a, b) >= min_len]
        for ii, i in enumerate(long_):
            (ax, ay), (bx, by) = segs[i]
            minx, maxx = min(ax, bx), max(ax, bx)
            miny, maxy = min(ay, by), max(ay, by)
            for j in long_[ii + 1:]:
                if j == i + 1 or (i == 0 and j == n - 1):
                    continue
                (cx, cy), (dx, dy) = segs[j]
                if max(cx, dx) < minx or min(cx, dx) > maxx or max(cy, dy) < miny or min(cy, dy) > maxy:
                    continue
                d1 = _ccw(ax, ay, bx, by, cx, cy)
                d2 = _ccw(ax, ay, bx, by, dx, dy)
                d3 = _ccw(cx, cy, dx, dy, ax, ay)
                d4 = _ccw(cx, cy, dx, dy, bx, by)
                if d1 * d2 < -1e-6 and d3 * d4 < -1e-6:
                    total += 1
    return total


# --------------------------------------------------------------------------------------------------
# pairs
# --------------------------------------------------------------------------------------------------
def kern_values(face, pairs):
    """Kerning (font units, 1000 em) of each pair: shaped advance of the first glyph minus its nominal one."""
    if not (face.path and hb_shape_path()):
        return {}
    seqs = shape_lines(face.path, ["".join(p) for p in pairs])
    out = {}
    if not seqs:
        return out
    for p, seq in zip(pairs, seqs):
        if len(seq) != 2:
            continue
        ga = face.glyph(p[0])
        if ga is None:
            continue
        out[p] = (seq[0][2] * face.k) - ga.adv
    return out


# --------------------------------------------------------------------------------------------------
# families
# --------------------------------------------------------------------------------------------------
class Check:
    def __init__(self, cid, weight, subject, value, owner, msg, unit="", key=None):
        self.id, self.weight, self.subject = cid, weight, subject
        self.value, self.owner, self.msg, self.unit = value, owner, msg, unit
        warn, fail, mode = THRESHOLDS[key or cid]
        self.warn, self.fail, self.mode = warn, fail, mode
        if value is None:
            self.status = "n/a"
        elif mode == "lo":
            self.status = "FAIL" if value < fail else "WARN" if value < warn else "pass"
        elif mode == "hi":
            self.status = "FAIL" if value > fail else "WARN" if value > warn else "pass"
        else:
            self.status = "FAIL" if abs(value) > fail else "WARN" if abs(value) > warn else "pass"

    def as_dict(self):
        v = self.value
        return {"id": self.id, "weight": self.weight, "subject": self.subject,
                "value": None if v is None else round(v, 4), "warn": self.warn, "fail": self.fail,
                "mode": self.mode, "status": self.status, "owner": self.owner, "msg": self.msg}


def pick_sample(face, nmax=62):
    """The characters per-glyph metrics run on: Latin letters + digits, else an even sample of the cmap."""
    latin = [c for c in LETTERS + DIGITS if ord(c) in face.cmap]
    if len([c for c in latin if c in LETTERS]) >= 20:
        return latin
    cps = []
    for cp in sorted(face.cmap):
        if cp < 0x21 or 0x7F <= cp < 0xA0:
            continue
        ch = chr(cp)
        g = face.glyph(ch)
        if g and g.bounds and g.ink_h > 20:
            cps.append(ch)
        if len(cps) > 4000:
            break
    if len(cps) <= nmax:
        return cps
    step = len(cps) / nmax
    return [cps[int(i * step)] for i in range(nmax)]


def channel_width(g):
    """Typical width of the widest inner channel (counter / space between stems) at mid heights."""
    vals = []
    for i in range(9):
        y = g.bounds[1] + g.ink_h * (0.25 + 0.5 * i / 8)
        r = g.hruns(y)
        if len(r) >= 2:
            vals.append(max(r[j + 1][0] - r[j][1] for j in range(len(r) - 1)))
    return median(vals) if len(vals) >= 3 else None


def pair_universe(chars, latin):
    """Letter pairs that occur in text: lower+lower, Upper+lower, Upper+Upper (no camelCase)."""
    out = []
    for a in chars:
        for b in chars:
            if latin and a in LOWER and b in UPPER:
                continue
            out.append((a, b))
    return out


def pair_gaps(face, pairs):
    """{(a, b): min horizontal gap between the inks after kerning (HarfBuzz) in 1000-em units}."""
    seqs = shape_lines(face.path, [a + b for a, b in pairs]) if face.path and hb_shape_path() else None
    out = {}
    for idx, (a, b) in enumerate(pairs):
        ga, gb = face.glyph(a), face.glyph(b)
        if not ga or not gb or not ga.bounds or not gb.bounds:
            continue
        if seqs is not None:
            if idx >= len(seqs) or len(seqs[idx]) != 2:
                continue
            xa, xb = seqs[idx][0][1] * face.k, seqs[idx][1][1] * face.k
        else:
            xa, xb = 0.0, ga.adv
        pa, pb = ga.profile(STEP), gb.profile(STEP)
        best = None
        for k, (_, r) in pa.items():
            v = pb.get(k)
            if v is not None:
                gap = (xb + v[0]) - (xa + r)
                if best is None or gap < best:
                    best = gap
        if best is not None:
            out[(a, b)] = best
    return out


def extras(face, m, sample, latin, pair_chars, opts):
    """Measurements that need more than one glyph: stem-pair bearings, counters, crossings, pair gaps."""
    gaps = {}
    for pr in STEM_PAIRS:
        a, b = face.glyph(pr[0]), face.glyph(pr[1])
        if a and b and a.bounds and b.bounds:
            gaps[pr] = a.rsb + b.lsb
    m["gaps"] = gaps
    cw = {}
    for ch in CW_GLYPHS:
        g = face.glyph(ch)
        if g and g.bounds:
            v = channel_width(g)
            if v is not None:
                cw[ch] = v
    m["cw"] = cw
    sx = {}
    for ch in sample:
        g = face.glyph(ch)
        if g and g.bounds:
            sx[ch] = self_crossings(g)
    m["selfx"] = sx
    if not opts.get("no_pairs"):
        pt = pair_gaps(face, pair_universe(pair_chars, latin))
        m["_pairs"] = pt
        vals = list(pt.values())
        if vals:
            m["pair_hist"] = {str(t): sum(1 for v in vals if v < t) / len(vals) for t in (-24, -12, -6, 0, 6, 12, 20)}
            m["pair_p01"] = pct(vals, 0.01)
            m["pair_p05"] = pct(vals, 0.05)
            m["pair_count"] = len(vals)
        m["kern"] = kern_values(face, KERN_PAIRS) if latin else {}


def analyse(faces, base_weight, opts):
    """faces: Faces of one style (one italic flag, distinct weights).
    Returns (faces, metrics, checks, notes, base_weight)."""
    faces = sorted(faces, key=lambda f: f.weight)
    by_w = {f.weight: f for f in faces}
    if base_weight not in by_w:
        base_weight = min(by_w, key=lambda w: abs(w - base_weight))
    base = by_w[base_weight]
    sample = pick_sample(base)
    sample = [c for c in sample if all(ord(c) in f.cmap for f in faces)]
    notes = []
    checks = []
    latin = len([c for c in sample if c in LETTERS]) >= 20
    if not latin:
        notes.append("non-Latin / symbol font: generic stroke + per-glyph checks; Latin-only checks skipped")
    pair_chars = [c for c in (LETTERS if latin else sample[:40]) if all(ord(c) in f.cmap for f in faces)]
    metrics = {}
    for f in faces:
        m = measure_face(f, sample)
        extras(f, m, sample, latin, pair_chars, opts)
        metrics[f.weight] = m
    mb = metrics[base_weight]

    def stem_of_m(m):
        return m["stem"] if latin and m.get("stem") else m.get("stroke")

    def norm_of_m(m):
        return m["cap"] if latin and m.get("cap") else 1000.0

    mono = False
    ai, am = base.glyph("i"), base.glyph("m")
    if ai and am and ai.adv > 0 and abs(ai.adv - am.adv) / ai.adv < 0.02:
        mono = True
        notes.append("monospaced: stem-pair gap and width-growth checks skipped (fixed pitch)")
    stems_by_w = {}
    for f in faces:
        m = metrics[f.weight]
        st = stem_of_m(m)
        stems_by_w[f.weight] = (st / norm_of_m(m)) if st else None
        m["stem_used"] = st
    stem_b = stem_of_m(mb)
    for f in faces:
        w = f.weight
        m = metrics[w]
        stem = m["stem_used"]
        target = stem_multiplier(w) / stem_multiplier(base_weight)
        actual = ((stem / norm_of_m(m)) / (stem_b / norm_of_m(mb))) if stem and stem_b else None
        m["stem_mult"] = actual
        m["stem_target"] = target
        if w == base_weight:
            continue
        dS = (stem - stem_b) if stem and stem_b else 0.0
        if actual is not None:
            checks.append(Check("stem_target", w, "H/I/l stem" if latin else "stroke", math.log(actual / target),
                                "planner", f"stem x{actual:.2f} vs target x{target:.2f}"))
        # ---- heights
        if latin:
            for gname, chars, side, key in HEIGHT_GROUPS:
                idx = "ymax" if side == "top" else "ymin"
                cur = {c: m["glyphs"][c][idx] for c in chars if c in m["glyphs"]}
                ref = {c: mb["glyphs"][c][idx] for c in chars if c in mb["glyphs"]}
                drifts = {c: cur[c] - ref[c] for c in cur if c in ref}
                if not drifts:
                    continue
                med = median(list(drifts.values()))
                checks.append(Check("h_drift", w, gname, med, "geometry",
                                    f"{gname} moved {med:+.0f} units vs base", unit="units", key="h_drift"))
                dev = {c: d - med for c, d in drifts.items()}
                c, d = max(dev.items(), key=lambda t: abs(t[1]))
                checks.append(Check("h_dev", w, f"{gname}: {c}", d, "geometry",
                                    f"{gname}: glyph {c} drifts {d:+.0f} from its group ("
                                    + " ".join(f"{cc}={dd:+.0f}" for cc, dd in dev.items()) + ")", unit="units"))
                if len(cur) >= 3 and gname in ("flat x-height", "flat cap height", "ascender"):
                    sp = max(cur.values()) - min(cur.values())
                    spb = (max(ref.values()) - min(ref.values())) if len(ref) >= 3 else 0.0
                    checks.append(Check("h_spread", w, gname, sp - spb, "geometry",
                                        f"{gname} spread {sp:.0f} (base {spb:.0f}): "
                                        + " ".join(f"{cc}={vv:.0f}" for cc, vv in cur.items()), unit="units"))
            for key, a, b in (("x-height", "round_xh", "flat_xh"), ("cap height", "cap_round", "cap_flat")):
                if None not in (m[a], m[b], mb[a], mb[b]):
                    ov, ovb = m[a] - m[b], mb[a] - mb[b]
                    checks.append(Check("h_overshoot", w, "round - flat " + key, ov - ovb, "geometry",
                                        f"overshoot {ov:.0f} vs base {ovb:.0f}", unit="units"))
            if m.get("bar_centre") is not None and mb.get("bar_centre") is not None:
                checks.append(Check("bar_centre", w, "H crossbar centre", m["bar_centre"] - mb["bar_centre"],
                                    "geometry", f"{m['bar_centre']:.3f} vs base {mb['bar_centre']:.3f} of cap"))
            if m.get("bar") and mb.get("bar") and stem and stem_b:
                checks.append(Check("bar_ratio", w, "H crossbar / stem",
                                    (m["bar"] / stem) / (mb["bar"] / stem_b) - 1.0, "geometry",
                                    f"bar {m['bar']:.0f} / stem {stem:.0f} (base {mb['bar']:.0f} / {stem_b:.0f})"))
        else:
            for key, fn in (("top (median)", lambda g: g["ymax"]), ("bottom (median)", lambda g: g["ymin"])):
                a = median([fn(g) for g in m["glyphs"].values()])
                b = median([fn(g) for g in mb["glyphs"].values()])
                if a is not None and b is not None:
                    checks.append(Check("h_drift", w, key, a - b, "geometry", f"{a:.0f} vs base {b:.0f}", unit="units"))
        # ---- advance
        if w > base_weight and m["mean_adv"] and mb["mean_adv"]:
            checks.append(Check("advance_ratio", w, "mean advance / base", m["mean_adv"] / mb["mean_adv"], "spacing",
                                f"mean advance {m['mean_adv']:.0f} vs base {mb['mean_adv']:.0f}"))
        # ---- squash and counters per glyph
        if stem and stem_b and abs(dS) > 8 and not mono:
            wg = []
            for ch, gm in m["glyphs"].items():
                gb = mb["glyphs"].get(ch)
                if gb and gb["w"] > 20 and gb["h"] > 20 and (ch in LETTERS + DIGITS or not latin):
                    wg.append(((gm["w"] - gb["w"]) / dS, ch, gb["w"], gm["w"]))
            for v, ch, a, b in sorted(wg)[:2]:
                checks.append(Check("squash_wgrow", w, ch, v, "geometry",
                                    f"ink width {a:.0f}->{b:.0f} while the stem went {stem_b:.0f}->{stem:.0f}"))
            if w > base_weight and m["cw"]:
                fl = min((cw / stem, ch, cw) for ch, cw in m["cw"].items())
                checks.append(Check("counter_floor", w, fl[1], fl[0], "geometry",
                                    f"narrowest counter channel {fl[2]:.0f} units = {fl[0]:.2f} stems"))
        # ---- self intersections
        sx_new = [(ch, n, mb["selfx"].get(ch, 0)) for ch, n in m["selfx"].items() if n > mb["selfx"].get(ch, 0)]
        checks.append(Check("selfx_new", w, " ".join(c for c, _, _ in sx_new[:12]) or "-", float(len(sx_new)),
                            "geometry", "glyphs whose contours cross themselves and did not in the base"))
        # ---- stem-pair rhythm
        if latin and stem and stem_b and m["gaps"] and not mono:
            if abs(dS) > 8:
                gl = []
                for pr, gap in m["gaps"].items():
                    gb_ = mb["gaps"].get(pr)
                    if gb_ is not None:
                        gl.append(((gb_ - gap) / dS, pr, gb_, gap))
                for v, pr, a, b in sorted(gl, reverse=True)[:2]:
                    checks.append(Check("gap_loss", w, pr, v, "spacing",
                                        f"gap {a:.0f} -> {b:.0f} while the stem went {stem_b:.0f}->{stem:.0f}"))
            lo = min((g / stem, pr, g) for pr, g in m["gaps"].items())
            checks.append(Check("rhythm_min", w, lo[1], lo[0], "spacing",
                                f"gap {lo[2]:.0f} = {lo[0]:.2f} stems"))
        # ---- pairs
        pt, pb = m.get("_pairs"), mb.get("_pairs")
        if pt and pb:
            both = [k for k in pt if k in pb]
            if both:
                def share(tab, thr):
                    return sum(1 for k in both if tab[k] < thr) / len(both)
                col, colb = share(pt, -6.0), share(pb, -6.0)
                tou, toub = share(pt, 6.0), share(pb, 6.0)
                deep = sorted(((pt[k], "".join(k), pb[k]) for k in both if pb[k] >= 10.0 and pt[k] < 0.0))
                worst = sorted(both, key=lambda k: pt[k])[:6]
                m["pair_new"] = [(n, round(g, 1), round(gb_, 1)) for g, n, gb_ in deep[:30]]
                m["pair_worst"] = [("".join(k), round(pt[k], 1), round(pb[k], 1)) for k in worst]
                checks.append(Check("pair_collide", w, " ".join("".join(k) for k in worst[:6]), col - colb,
                                    "spacing/kerning",
                                    f"{col * 100:.1f}% of {len(both)} letter pairs collide (gap < -6), base {colb * 100:.1f}%"))
                checks.append(Check("pair_touch", w, "gap < 6 units", tou - toub, "spacing/kerning",
                                    f"{tou * 100:.1f}% nearly touch, base {toub * 100:.1f}%"))
                depth = -deep[0][0] if deep else 0.0
                checks.append(Check("pair_depth", w, " ".join(f"{n}({g:.0f})" for g, n, _ in deep[:6]) or "-", depth,
                                    "spacing/kerning",
                                    "deepest overlap of a pair that had a gap >= 10 units in the base: "
                                    + ", ".join(f"{n} {gb_:.0f}->{g:.0f}" for g, n, gb_ in deep[:4])))
            kb, kw = mb.get("kern") or {}, m.get("kern") or {}
            bad = [(kw[p] / kv, p, kv, kw[p]) for p, kv in kb.items() if abs(kv) >= 30 and p in kw and kw[p] * kv > 0]
            for ratio, p, kv, kwv in sorted(bad, reverse=True)[:2]:
                checks.append(Check("kern_ratio", w, "".join(p), ratio, "kerning", f"kern {kv:.0f} -> {kwv:.0f}"))
    ws = [f.weight for f in faces]
    for a, b in zip(ws, ws[1:]):
        sa, sb = stems_by_w.get(a), stems_by_w.get(b)
        if sa and sb:
            checks.append(Check("stem_monotonic", b, f"{a}->{b}", sb / sa - 1.0, "planner",
                                f"stem/cap {sa:.3f} -> {sb:.3f}"))
    return faces, metrics, checks, notes, base_weight


# --------------------------------------------------------------------------------------------------
# variable font and files
# --------------------------------------------------------------------------------------------------
def vf_checks(vf_path, statics, metrics, base_weight, sample_chars, opts):
    from fontTools.varLib import instancer
    checks = []
    notes = []
    vf = TTFont(vf_path)
    if "fvar" not in vf:
        return checks, ["not a variable font"], []
    ax = [a for a in vf["fvar"].axes if a.axisTag == "wght"]
    if not ax:
        return checks, ["no wght axis"], []
    lo, hi = ax[0].minValue, ax[0].maxValue
    sw = sorted(statics)
    pins = [w for w in sw if lo <= w <= hi]
    mids = []
    for a, b in zip(pins, pins[1:]):
        mids.append(round((a + b) / 2))
    extra = []
    inst_faces = []
    for w in pins + mids:
        try:
            inst = instancer.instantiateVariableFont(TTFont(vf_path), {"wght": w}, inplace=False)
            # Write and re-read it: a pinned font on disk has whole-unit coordinates, like the static files
            # (the in-memory instance keeps fractions, which a flat curve turns into a large horizontal offset).
            buf = io.BytesIO()
            inst.save(buf)
            buf.seek(0)
            inst = TTFont(buf)
        except Exception as e:  # noqa
            checks.append(Check("vf_static", w, "instantiate", 999.0, "VF tables", f"instancer failed: {e}"))
            continue
        inst_faces.append((w, inst))
    # compare with statics: same shapes (outline structure may differ: compare the filled area row by row)
    for w, inst in inst_faces:
        if w in statics:
            st = statics[w]
            fi = Face(inst, f"VF@{w}", w)
            dev, worst, nmis = 0.0, "", 0
            adv_dev = 0.0
            for ch in sample_chars:
                g1, g2 = st.glyph(ch), fi.glyph(ch)
                if not g1 or not g2:
                    continue
                d, bad = shape_dev(g1, g2)
                if d > dev:
                    dev, worst = d, ch
                if bad:
                    nmis += 1
            for name, (a, _) in st.hmtx.items():
                if name in fi.hmtx:
                    adv_dev = max(adv_dev, abs(a - fi.hmtx[name][0]) * st.k)
            npts = 0
            for name in st.font.getGlyphOrder():
                try:
                    c1 = st.font["glyf"][name].getCoordinates(st.font["glyf"])[0]
                    c2 = inst["glyf"][name].getCoordinates(inst["glyf"])[0]
                    npts += len(c1) != len(c2)
                except Exception:
                    pass
            if npts:
                notes.append(f"w{w}: {npts} glyphs have a different point count in the VF and the static file")
            checks.append(Check("vf_static", w, worst or "-", max(dev, adv_dev),
                                "VF tables", f"VF pinned at {w} vs static: shape {dev:.1f}, advance {adv_dev:.1f} units"
                                + (f", {nmis} glyphs differ in topology" if nmis else "")))
    # between statics: stem monotone and key heights inside the neighbours' envelope
    for w, inst in inst_faces:
        if w in statics:
            continue
        lo_w = max([x for x in sw if x < w], default=None)
        hi_w = min([x for x in sw if x > w], default=None)
        if lo_w is None or hi_w is None:
            continue
        # make a Face from the instance (no path: no shaping)
        fc = Face(inst, f"VF@{w}", w)
        m = measure_face(fc, sample_chars)
        ml, mh = metrics[lo_w], metrics[hi_w]
        dev = 0.0
        what = ""
        for key in ("flat_xh", "round_xh", "cap_flat", "asc", "desc"):
            v, a, b = m.get(key), ml.get(key), mh.get(key)
            if None in (v, a, b):
                continue
            span_lo, span_hi = min(a, b), max(a, b)
            out_ = max(span_lo - v, v - span_hi, 0.0)
            if out_ > dev:
                dev, what = out_, key
        checks.append(Check("vf_between", w, what or "heights", dev, "VF tables",
                            f"VF at {w} (between {lo_w} and {hi_w}): key height outside the neighbours by {dev:.0f} units"))
        sv, sl, sh = m.get("stem"), ml.get("stem"), mh.get("stem")
        if None not in (sv, sl, sh):
            tol = 0.04 * (sh - sl if sh > sl else 1) + 4
            out_ = max(min(sl, sh) - tol - sv, sv - (max(sl, sh) + tol), 0.0)
            checks.append(Check("vf_between", w, "stem", out_, "VF tables",
                                f"VF at {w}: stem {sv:.0f} vs neighbours {sl:.0f}/{sh:.0f}"))
    return checks, notes, [w for w, _ in inst_faces]


def shape_dev(g1, g2):
    """Largest horizontal run-edge difference (units) between two glyphs sampled on shared rows, and
    whether the row topology (number of runs) differs on more than two rows."""
    if (g1.bounds is None) != (g2.bounds is None):
        return 999.0, True
    if g1.bounds is None:
        return 0.0, False
    y0 = min(g1.bounds[1], g2.bounds[1])
    y1 = max(g1.bounds[3], g2.bounds[3])
    devs, bad = [], 0
    n = 40
    for i in range(n):
        y = y0 + (y1 - y0) * (i + 0.37) / n
        r1 = g1.hruns(y)
        r2 = g2.hruns(y)
        if len(r1) != len(r2):
            # a vertex of one outline sits on this row: a topology flip of one row, not a shape change
            bad += 1
            continue
        devs.append(max([0.0] + [max(abs(a - c), abs(b - dd)) for (a, b), (c, dd) in zip(r1, r2)]))
    # the second-largest row: one row can sit exactly on a serif edge or a vertex and differ by a lot
    devs.sort(reverse=True)
    dev = devs[1] if len(devs) > 1 else 0.0
    return (999.0 if bad > 2 else dev), bad > 0


def ots_checks(files, opts):
    checks = []
    try:
        import ots
    except ImportError:
        return [], ["ots not installed: sanitiser check skipped"]
    for f in files:
        try:
            ots.sanitize(f, capture_output=True, check=True)
            st = 0.0
            msg = "accepted"
        except Exception as e:  # noqa
            st = 1.0
            err = getattr(e, "stderr", b"") or b""
            msg = "rejected: " + (err.decode("utf-8", "replace") if isinstance(err, bytes) else str(err))[:160]
        checks.append(Check("ots", 0, os.path.basename(f), st, "sfnt", msg))
    return checks, []


# --------------------------------------------------------------------------------------------------
# loading
# --------------------------------------------------------------------------------------------------
def os2_weight(font):
    try:
        return int(font["OS/2"].usWeightClass)
    except Exception:
        return 400


def is_italic(font):
    try:
        return bool(font["OS/2"].fsSelection & 1) or font["post"].italicAngle != 0
    except Exception:
        return False


def load_dir(paths, base=None):
    """Returns dict with statics [(path, TTFont)], vf path list, other files, base weight."""
    files = []
    for p in paths:
        if os.path.isdir(p):
            files += sorted(glob.glob(os.path.join(p, "*")))
        else:
            files.append(p)
    fonts = [f for f in files if re.search(r"\.(ttf|otf|ttc|woff2?)(#\d+)?$", f, re.I)]
    info = {}
    for p in paths:
        if os.path.isdir(p) and os.path.exists(os.path.join(p, "myfonty.json")):
            try:
                info = json.load(open(os.path.join(p, "myfonty.json")))
            except Exception:
                pass
    statics, vfs = [], []
    for f in fonts:
        if not re.search(r"\.(ttf|otf)(#\d+)?$", f, re.I):
            continue
        idx = 0
        path = f
        m = re.match(r"(.*)#(\d+)$", f)
        if m:
            path, idx = m.group(1), int(m.group(2))
        font = TTFont(path, fontNumber=idx) if path.lower().endswith(".ttc") else TTFont(path)
        if "fvar" in font:
            vfs.append(path)
            continue
        statics.append((path, font))
    return statics, vfs, fonts, info


def faces_from(statics, only_ttf=True):
    by_style = defaultdict(dict)
    for path, font in statics:
        if only_ttf and not path.lower().endswith((".ttf", ".ttc")) and any(p.lower().endswith(".ttf") for p, _ in statics):
            continue
        it = is_italic(font)
        w = os2_weight(font)
        if w in by_style[it]:
            continue
        by_style[it][w] = Face(font, os.path.basename(path), w, it, path)
    return by_style


def run_family(paths, args, label=None):
    statics, vfs, files, info = load_dir(paths)
    if not statics:
        raise SystemExit("no static fonts found in " + ", ".join(paths))
    by_style = faces_from(statics)
    base = args.base
    if base is None and info:
        try:
            base = int(info["font"]["weight"])
            real = [w for w in info.get("weights", []) if not w.get("synthetic")]
            if real:
                base = int(real[0]["weight"])
            base = int(info["axes"][0]["default"]) if info.get("axes") else base
        except Exception:
            base = None
    if base is None:
        base = 400
    result = {"family": label or os.path.basename(os.path.normpath(paths[0])), "base_weight": base, "series": {}}
    all_checks = []
    for it, fdict in by_style.items():
        faces = list(fdict.values())
        if len(faces) < 1:
            continue
        opts = {"no_pairs": args.no_pairs}
        faces, metrics, checks, notes, b = analyse(faces, base, opts)
        if len(faces) == 1:
            notes.append("a single weight: nothing to compare (only the file checks ran); see the planner message MF079")
        key = "italic" if it else "upright"
        statics_map = {f.weight: f for f in faces}
        vf_notes = []
        vf_weights = []
        if vfs and not args.no_vf:
            for vp in vfs:
                vf_font = TTFont(vp)
                if (is_italic(vf_font)) != it:
                    continue
                sample = pick_sample(faces[0])
                sample = [c for c in sample if all(ord(c) in f.cmap for f in faces)]
                try:
                    vc, vn, vw = vf_checks(vp, statics_map, metrics, b, sample, opts)
                except Exception as e:  # noqa
                    vc, vn, vw = [Check("vf_static", 0, "vf", 999.0, "VF tables", f"VF analysis crashed: {e}")], [], []
                checks += vc
                vf_notes += vn
                vf_weights = vw
        result["series"][key] = {
            "weights": [f.weight for f in faces], "base": b, "notes": notes + vf_notes,
            "vf_pins": vf_weights,
            "metrics": {str(w): strip(m) for w, m in metrics.items()},
        }
        all_checks += [(key, c) for c in checks]
    if not args.no_ots:
        oc, on = ots_checks([f for f in files if re.search(r"\.(ttf|otf|woff2?)$", f, re.I)], args)
        all_checks += [("files", c) for c in oc]
        result.setdefault("notes", []).extend(on)
    result["checks"] = [dict(c.as_dict(), series=s) for s, c in all_checks]
    result["summary"] = summarise(result["checks"])
    result["tier"] = "ideal" if THRESHOLDS["h_dev"] == IDEAL["h_dev"] else "professional"
    return result


def strip(m):
    out = {k: v for k, v in m.items() if k not in ("glyphs", "stems") and not k.startswith("_")}
    out["glyphs_sampled"] = len(m.get("glyphs", {}))
    out["kern"] = {"".join(k) if isinstance(k, tuple) else k: round(v, 1) for k, v in (m.get("kern") or {}).items()}
    return out


def summarise(checks):
    s = {"pass": 0, "WARN": 0, "FAIL": 0, "n/a": 0, "exception": 0}
    by_id = defaultdict(lambda: {"pass": 0, "WARN": 0, "FAIL": 0})
    for c in checks:
        s[c["status"]] = s.get(c["status"], 0) + 1
        if c["status"] in ("pass", "WARN", "FAIL"):
            by_id[c["id"]][c["status"]] += 1
    s["by_check"] = dict(by_id)
    s["verdict"] = "FAIL" if s["FAIL"] else "WARN" if s["WARN"] else "pass"
    return s


def report(result, out=sys.stdout, verbose=False):
    p = lambda *a: print(*a, file=out)
    sm = result["summary"]
    p(f"== {result['family']}  (base weight {result['base_weight']})  verdict: {sm['verdict']}  "
      f"pass {sm['pass']}  warn {sm['WARN']}  fail {sm['FAIL']}")
    fmt = lambda v, f="{:5.0f}": f.format(v) if v is not None else "    -"
    for key, s in result["series"].items():
        p(f"  [{key}] weights {s['weights']} base {s['base']}" + (f" vf-pins {s['vf_pins']}" if s["vf_pins"] else ""))
        for n in s["notes"]:
            p("   note:", n)
        ms = s["metrics"]
        p("   weight  stem  x/tgt  flat-xh round-xh   cap   asc   desc  bar-c  collide  touch   p05gap  mean-adv")
        for w in s["weights"]:
            m = ms[str(w)]
            h = m.get("pair_hist") or {}
            p(f"   {w:5d} {fmt(m.get('stem_used'))} {fmt(m.get('stem_mult'), '{:5.2f}')}/{fmt(m.get('stem_target'), '{:4.2f}')} "
              f"{fmt(m.get('flat_xh'))}   {fmt(m.get('round_xh'))}   {fmt(m.get('cap_flat'))} {fmt(m.get('asc'))} {fmt(m.get('desc'))} "
              f"{fmt(m.get('bar_centre'), '{:6.3f}')} "
              f"{fmt(h['-6'] * 100 if '-6' in h else None, '{:6.1f}%')} {fmt(h['6'] * 100 if '6' in h else None, '{:6.1f}%')} "
              f"{fmt(m.get('pair_p05'), '{:7.1f}')} {fmt(m.get('mean_adv'))}")
    bad = [c for c in result["checks"] if c["status"] in ("WARN", "FAIL")]
    if bad:
        p("  findings:")
        for c in sorted(bad, key=lambda c: (c["status"] != "FAIL", c["id"], c["weight"])):
            v = c["value"]
            p(f"   {c['status']:4s} {c['id']:14s} w={c['weight']:<4} {str(c['subject'])[:34]:34s} "
              f"{v if v is not None else '-':>9}  (warn {c['warn']}, fail {c['fail']}, {c['mode']})  [{c['owner']}]  {c['msg']}")
    else:
        p("  no findings")


# --------------------------------------------------------------------------------------------------
# reference families on this machine
# --------------------------------------------------------------------------------------------------
FONT_DIRS = ["/System/Library/Fonts", "/System/Library/Fonts/Supplemental", "/Library/Fonts",
             os.path.expanduser("~/Library/Fonts")]

REF_FAMILIES = ["Helvetica Neue", "Avenir Next", "Avenir", "Futura", "Gill Sans", "Georgia", "Montserrat",
                "Source Code Pro", "Source Sans Pro", "Arial", "Verdana", "Trebuchet MS", "Tahoma", "Baskerville",
                "Palatino", "Optima", "Seravek", "Charter", "PT Sans", "PT Serif", "Hoefler Text", "Rockwell",
                "Menlo", "Bai Jamjuree", "Asap Condensed", "SF Pro (VF)"]


# Design quirks of professional families (not defects of the harness): checks that stay informational
# for that family in `--refs`. Everything else a reference family does must pass.
REF_EXCEPTIONS = {
    "Avenir": {"h_dev": "legacy Avenir Roman: p and q descend 24 units deeper than in the other cuts",
               "stem_monotonic": "the 900 cut is lighter than the 800 cut"},
    "Palatino": {"h_dev": "Palatino Bold: h is 50 units shorter than b d k l", "h_spread": "same: Bold h"},
    "Futura": {"h_dev": "Futura Bold: w apexes sit 43 units below x z v", "h_spread": "same: Bold w"},
    "Gill Sans": {"h_drift": "weight 1000 is Gill Sans Ultra Bold, a display redesign (x-height +140)"},
    "Hoefler Text": {"rhythm_min": "serifs of n and u overlap by design (negative side-bearing sum)"},
    "Asap Condensed": {"rhythm_min": "a condensed face: l-l gap is 0.05 of the stem at weight 900",
                       "pair_collide": "overlapping descender hooks (rf, Qj) in the heavy weights",
                       "pair_touch": "same"},
}


def family_name(font):
    n = font["name"]
    for nid in (16, 1):
        r = n.getDebugName(nid)
        if r:
            return r
    return None


def scan_system_fonts():
    fams = defaultdict(list)
    for d in FONT_DIRS:
        for p in sorted(glob.glob(os.path.join(d, "*"))):
            if not re.search(r"\.(ttf|otf|ttc)$", p, re.I):
                continue
            try:
                if p.lower().endswith(".ttc"):
                    col = TTCollection(p, lazy=True)
                    items = [(i, f) for i, f in enumerate(col.fonts)]
                else:
                    items = [(0, TTFont(p, lazy=True))]
                for i, f in items:
                    if "fvar" in f:
                        continue
                    fam = family_name(f)
                    if fam:
                        fams[fam].append((p, i))
            except Exception:
                continue
    return fams


def load_ref(fam, fams, want_italic=False):
    """Faces of a reference family (upright), by distinct usWeightClass."""
    out = {}
    for p, i in fams.get(fam, []):
        font = TTFont(p, fontNumber=i) if p.lower().endswith(".ttc") else TTFont(p)
        if is_italic(font) != want_italic:
            continue
        sub = font["name"].getDebugName(17) or font["name"].getDebugName(2) or ""
        if re.search(r"condensed|narrow|compressed|extended|rounded|oblique|cond\b", sub, re.I):
            continue
        w = os2_weight(font)
        if not font.getBestCmap() or not all(ord(c) in font.getBestCmap() for c in "HIlnoxOe"):
            continue
        if w not in out:
            out[w] = Face(font, f"{os.path.basename(p)}#{i}", w, want_italic, p)
    return out


def ref_vf(args):
    from fontTools.varLib import instancer
    p = "/System/Library/Fonts/SFNS.ttf"
    if not os.path.exists(p):
        return None
    faces = {}
    for w in (200, 300, 400, 500, 600, 700, 800, 900):
        font = instancer.instantiateVariableFont(TTFont(p), {"wght": w, "opsz": 17}, inplace=False)
        faces[w] = Face(font, f"SF@{w}", w, False, None)
    return faces


def run_refs(args):
    fams = scan_system_fonts()
    results = []
    wanted = args.ref_filter or REF_FAMILIES
    for name in wanted:
        if name == "SF Pro (VF)":
            faces = ref_vf(args)
        else:
            faces = load_ref(name, fams)
        if not faces or len(faces) < 2:
            print(f"skip {name}: {len(faces) if faces else 0} usable weights", file=sys.stderr)
            continue
        base = 400 if 400 in faces else min(faces, key=lambda w: abs(w - 400))
        # faces without a path cannot be shaped: dump them to temp files so hb-shape works
        for f in faces.values():
            if f.path is None:
                import tempfile
                tmp = tempfile.mktemp(suffix=".ttf")
                f.font.save(tmp)
                f.path = tmp
            elif f.path.lower().endswith(".ttc") or True:
                # hb-shape needs a face index for ttc: write a single-face file
                if f.path.lower().endswith(".ttc"):
                    import tempfile
                    tmp = tempfile.mktemp(suffix=".ttf")
                    f.font.save(tmp)
                    f.path = tmp
        opts = {"no_pairs": args.no_pairs}
        fl = list(faces.values())
        fl, metrics, checks, notes, b = analyse(fl, base, opts)
        for c in checks:
            why = REF_EXCEPTIONS.get(name, {}).get(c.id)
            if why and c.status in ("WARN", "FAIL"):
                c.status = "exception"
                c.msg += f"  [design exception: {why}]"
        res = {"family": name, "base_weight": b,
               "series": {"upright": {"weights": [f.weight for f in fl], "base": b, "notes": notes, "vf_pins": [],
                                      "metrics": {str(w): strip(m) for w, m in metrics.items()}}},
               "checks": [dict(c.as_dict(), series="upright") for c in checks]}
        res["summary"] = summarise(res["checks"])
        results.append(res)
        report(res)
    return results


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("paths", nargs="*")
    ap.add_argument("--base", type=int)
    ap.add_argument("--json")
    ap.add_argument("--report")
    ap.add_argument("--strict", action="store_true")
    ap.add_argument("--no-ots", action="store_true")
    ap.add_argument("--no-vf", action="store_true")
    ap.add_argument("--no-pairs", action="store_true")
    ap.add_argument("--quiet", action="store_true")
    ap.add_argument("--refs", action="store_true")
    ap.add_argument("--ref-filter", nargs="*")
    ap.add_argument("--label")
    ap.add_argument("--ideal", action="store_true", help="use the stricter IDEAL tier instead of the professional-family limits")
    args = ap.parse_args(argv)
    if args.ideal:
        THRESHOLDS.update(IDEAL)
    if args.refs:
        results = run_refs(args)
        if args.json:
            json.dump(results, open(args.json, "w"), indent=1)
        return 0
    if not args.paths:
        ap.error("give a family folder or font files")
    result = run_family(args.paths, args, args.label)
    if args.json:
        json.dump(result, open(args.json, "w"), indent=1)
    if args.report:
        with open(args.report, "w") as fh:
            report(result, fh)
    if not args.quiet:
        report(result)
    return 1 if args.strict and result["summary"]["FAIL"] else 0


if __name__ == "__main__":
    sys.exit(main())
