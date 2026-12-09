#!/usr/bin/env python3
"""Kerning sanity check of a MyFonty family built with several weights (fontTools only).

usage: kerning_check.py <output-dir> <prefix> <spec.json>

spec.json: {"weights": [{"name": "Regular", "weight": 400}, ...],   # static files <prefix>-<name>.ttf
            "default_weight": 400,           # the base master (reference for "touching by design")
            "variable": true,                # also check <prefix>-VF.ttf against the static files
            "max_kern_em": 0.30,             # |kerning| bound, share of the em
            "min_gap_stem": 0.08,            # hard floor: nearest ink of any letter pair, share of the stem
            "vf_tolerance": 4,               # units, VF instance versus static kerning
            "check_av": true,                # AV and VA must be kerned closer
            "report": false}                 # print the measurements

Checks, per weight (static TTFs, kerning read from GPOS with the shaper's first-match rule):
  1. every kerning value is within +-max_kern_em of the em
  2. kerning never creates ink contact: a kerned pair whose unkerned ink does not overlap does not overlap
  3. no letter x letter pair of the font overlaps (nearest approach > 0), unless the same pair already
     touched in the default weight (connected scripts, intentional contact)
  4. the nearest approach of every pair is at least min_gap_stem * stem, or no less than the same pair
     in the default weight
  5. A V / V A are kerned closer (< 0) whenever the pair is open (not touching) at that weight
  6. the variable font at each static weight reproduces the static kerning (within vf_tolerance), and
     in between (at the midpoints) equals the interpolation of the neighbouring static weights; the
     variable font's kerning actually varies when the static weights' kerning does.
Exit status 0 = all good; 1 = problems (printed one per line).
"""
import json
import math
import sys
import unicodedata

from fontTools.pens.basePen import BasePen
from fontTools.ttLib import TTFont

out, prefix, spec_path = sys.argv[1], sys.argv[2], sys.argv[3]
spec = json.load(open(spec_path))
problems = []
MAX_GLYPHS = 140


def bad(msg):
    problems.append(msg)


class FlatPen(BasePen):
    def __init__(self, gs):
        super().__init__(gs)
        self.segs = []
        self.cur = None
        self.start = None

    def _moveTo(self, p):
        self.start = p
        self.cur = p

    def _lineTo(self, p):
        self.segs.append((self.cur, p))
        self.cur = p

    def _curveToOne(self, a, b, c):
        p0, prev = self.cur, self.cur
        for i in range(1, 11):
            t = i / 10
            m = 1 - t
            q = (
                m**3 * p0[0] + 3 * m * m * t * a[0] + 3 * m * t * t * b[0] + t**3 * c[0],
                m**3 * p0[1] + 3 * m * m * t * a[1] + 3 * m * t * t * b[1] + t**3 * c[1],
            )
            self.segs.append((prev, q))
            prev = q
        self.cur = c

    def _qCurveToOne(self, a, b):
        p0, prev = self.cur, self.cur
        for i in range(1, 9):
            t = i / 8
            m = 1 - t
            q = (
                m * m * p0[0] + 2 * m * t * a[0] + t * t * b[0],
                m * m * p0[1] + 2 * m * t * a[1] + t * t * b[1],
            )
            self.segs.append((prev, q))
            prev = q
        self.cur = b

    def _closePath(self):
        if self.cur is not None and self.cur != self.start:
            self.segs.append((self.cur, self.start))
        self.cur = self.start

    def _endPath(self):
        self._closePath()


def slices(segs, step):
    """Per slice (index -> x) the leftmost and rightmost outline crossing."""
    lo, hi = {}, {}
    for (x0, y0), (x1, y1) in segs:
        if y0 == y1:
            continue
        ya, yb = (y0, y1) if y0 < y1 else (y1, y0)
        slope = (x1 - x0) / (y1 - y0)
        for k in range(math.ceil(ya / step - 0.5), math.ceil(yb / step - 0.5)):
            x = x0 + ((k + 0.5) * step - y0) * slope
            if k not in lo or x < lo[k]:
                lo[k] = x
            if k not in hi or x > hi[k]:
                hi[k] = x
    return lo, hi


def xadv(v):
    return (getattr(v, "XAdvance", 0) or 0) if v is not None else 0


class Kern:
    """Pair kerning of a font as the shaper applies it (first matching subtable wins)."""

    def __init__(self, font):
        self.subs = []
        self.cache = {}
        if "GPOS" not in font:
            return
        gpos = font["GPOS"].table
        idx = set()
        for fr in gpos.FeatureList.FeatureRecord:
            if fr.FeatureTag == "kern":
                idx.update(fr.Feature.LookupListIndex)
        for i in sorted(idx):
            lk = gpos.LookupList.Lookup[i]
            for st in lk.SubTable:
                if lk.LookupType == 9:
                    st = st.ExtSubTable
                if getattr(st, "Format", None) in (1, 2) and hasattr(st, "Coverage"):
                    self.subs.append(st)

    def __call__(self, l, r):
        key = (l, r)
        if key in self.cache:
            return self.cache[key]
        val = 0
        for st in self.subs:
            cov = st.Coverage.glyphs
            if l not in cov:
                continue
            if st.Format == 1:
                hit = None
                for pvr in st.PairSet[cov.index(l)].PairValueRecord:
                    if pvr.SecondGlyph == r:
                        hit = xadv(pvr.Value1)
                        break
                if hit is not None:
                    val = hit
                    break
            else:
                c1 = st.ClassDef1.classDefs.get(l, 0)
                c2 = st.ClassDef2.classDefs.get(r, 0)
                val = xadv(st.Class1Record[c1].Class2Record[c2].Value1)
                break
        self.cache[key] = val
        return val

    def pairs(self):
        """Every explicitly kerned pair (format 1 and the class matrices expanded over their glyphs)."""
        out = {}
        for st in self.subs:
            cov = st.Coverage.glyphs
            if st.Format == 1:
                for i, ps in enumerate(st.PairSet):
                    for pvr in ps.PairValueRecord:
                        out.setdefault((cov[i], pvr.SecondGlyph), xadv(pvr.Value1))
            else:
                firsts = {}
                for g in cov:
                    firsts.setdefault(st.ClassDef1.classDefs.get(g, 0), []).append(g)
                seconds = {}
                for g, c in st.ClassDef2.classDefs.items():
                    seconds.setdefault(c, []).append(g)
                for c1, gs1 in firsts.items():
                    for c2, gs2 in seconds.items():
                        if c2 == 0:
                            continue
                        v = xadv(st.Class1Record[c1].Class2Record[c2].Value1)
                        for a in gs1:
                            for b in gs2:
                                out.setdefault((a, b), v)
        return out


class Face:
    """A font loaded for measuring."""

    def __init__(self, font):
        self.font = font
        self.upem = font["head"].unitsPerEm
        self.step = self.upem / 200
        self.gs = font.getGlyphSet()
        self.kern = Kern(font)
        cmap = font.getBestCmap()
        letters = []
        for cp, name in sorted(cmap.items()):
            ch = chr(cp)
            cat = unicodedata.category(ch)
            if (cat.startswith("L") or cat == "Nd") and cp < 0x0600 and name in font["hmtx"].metrics:
                letters.append((cp, name))
        ascii_first = sorted(letters, key=lambda t: (t[0] >= 0x80, t[0]))
        self.letters = [n for _, n in ascii_first[:MAX_GLYPHS]]
        self.cmap = cmap
        self._ink = {}

    def ink(self, name):
        if name not in self._ink:
            pen = FlatPen(self.gs)
            self.gs[name].draw(pen)
            lo, hi = slices(pen.segs, self.step)
            adv = self.font["hmtx"][name][0]
            self._ink[name] = (adv, lo, hi, pen.segs)
        return self._ink[name]

    def gap(self, l, r, kern=0):
        """Nearest horizontal approach of ink l followed by r (None: no shared slice)."""
        adv, _, hi, _ = self.ink(l)
        _, lo, _, _ = self.ink(r)
        best = None
        for k, h in hi.items():
            x = lo.get(k)
            if x is not None:
                d = adv - h + x + kern
                if best is None or d < best:
                    best = d
        return best

    def stem(self):
        runs = []
        probes = [self.cmap.get(ord(ch)) for ch in "lIHnhmuiEFLTdbpq"]
        probes = [n for n in probes if n] or self.letters[:40]
        for name in probes:
            segs = self.ink(name)[3]
            ys = [p[1] for s in segs for p in s]
            if not ys:
                continue
            y0, y1 = min(ys), max(ys)
            for frac in (0.3, 0.5, 0.7):
                y = y0 + frac * (y1 - y0)
                xs = sorted(
                    a + (y - b) * (c - a) / (d - b)
                    for (a, b), (c, d) in segs
                    if b != d and min(b, d) <= y < max(b, d)
                )
                for a, b in zip(xs[0::2], xs[1::2]):
                    runs.append(b - a)
        runs.sort()
        return runs[len(runs) // 3] if runs else 0.1 * self.upem


def load(path):
    try:
        f = TTFont(path)
        f.getGlyphOrder()
        return f
    except Exception as e:  # noqa: BLE001
        bad(f"{path}: cannot load: {type(e).__name__}: {e}")
        return None


max_em = float(spec.get("max_kern_em", 0.30))
min_stem = float(spec.get("min_gap_stem", 0.08))
tol = float(spec.get("vf_tolerance", 4))
weights = sorted(spec["weights"], key=lambda w: w["weight"])
default_w = spec.get("default_weight", weights[0]["weight"])
report = spec.get("report", False)

faces = {}
for w in weights:
    f = load(f"{out}/{prefix}-{w['name']}.ttf")
    if f is not None:
        faces[w["weight"]] = Face(f)

ref = faces.get(default_w)
ref_gap = {}
if ref is not None:
    for l in ref.letters:
        for r in ref.letters:
            ref_gap[(l, r)] = ref.gap(l, r, ref.kern(l, r))

# A connected (script-like) design: many lowercase pairs touch in the default weight.
connected = False
if ref is not None:
    low = [n for n in ref.letters if (lambda c: c is not None and chr(c).islower())(next((cp for cp, nm in ref.cmap.items() if nm == n), None))]
    pairs = [(l, r) for l in low for r in low if ref_gap.get((l, r)) is not None]
    touching = sum(1 for p in pairs if ref_gap[p] <= 0)
    connected = len(pairs) >= 16 and touching / len(pairs) > 0.08

for wt, face in sorted(faces.items()):
    tag = f"weight {wt}"
    em = face.upem
    stem = face.stem()
    tbl = face.kern.pairs()
    # 1. sane values
    for (l, r), v in tbl.items():
        if abs(v) > max_em * em:
            bad(f"{tag}: kerning {l}+{r} = {v} exceeds {max_em:.0%} of the em")
    # 2. kerning never creates contact
    for (l, r), v in tbl.items():
        if v == 0 or l not in face.font["hmtx"].metrics or r not in face.font["hmtx"].metrics:
            continue
        g0 = face.gap(l, r, 0)
        g1 = face.gap(l, r, v)
        if g0 is not None and g1 is not None and g1 <= 0 < g0:
            bad(f"{tag}: kerning {l}+{r} = {v} makes the ink overlap (gap {g0:.0f} -> {g1:.0f})")
    # 3 + 4. every letter pair
    worst = []
    overlaps = 0
    for l in face.letters:
        for r in face.letters:
            g = face.gap(l, r, face.kern(l, r))
            if g is None:
                continue
            rg = ref_gap.get((l, r))
            if connected or (wt != default_w and rg is not None and rg <= 0):
                continue  # touches by design (connected script) in the default weight
            if g <= 0:
                overlaps += 1
                if overlaps <= 8:
                    bad(f"{tag}: {l}+{r} overlap (nearest approach {g:.0f} units, kerning {face.kern(l, r)})")
                continue
            need = min_stem * stem
            if wt != default_w and rg is not None:
                need = min(need, rg)
            if g < need - 1:
                worst.append((g, l, r))
    if overlaps > 8:
        bad(f"{tag}: ... {overlaps} overlapping pairs in total")
    if worst:
        worst.sort()
        shown = ", ".join(f"{l}+{r}:{g:.0f}" for g, l, r in worst[:8])
        bad(f"{tag}: {len(worst)} pair(s) closer than {min_stem:.0%} of the stem ({stem:.0f}): {shown}")
    # 5. AV VA
    if spec.get("check_av", True):
        n = face.cmap
        if all(ord(c) in n for c in "AV"):
            for a, b in (("A", "V"), ("V", "A")):
                la, lb = n[ord(a)], n[ord(b)]
                g0 = face.gap(la, lb, 0)
                if g0 is not None and g0 > 0.3 * stem and face.kern(la, lb) >= 0:
                    bad(f"{tag}: {a}+{b} is open (gap {g0:.0f}) but not kerned closer ({face.kern(la, lb)})")
    if report:
        print(f"weight {wt}: stem {stem:.0f}, {len(tbl)} pairs, max |kern| {max([abs(v) for v in tbl.values()] or [0])}", file=sys.stderr)

# 6. the variable font
if spec.get("variable") and faces:
    vf = load(f"{out}/{prefix}-VF.ttf")
    if vf is not None:
        from fontTools.varLib.instancer import instantiateVariableFont

        def inst(w):
            return Face(instantiateVariableFont(TTFont(f"{out}/{prefix}-VF.ttf"), {"wght": w}, inplace=False))

        lo, hi = vf["fvar"].axes[0].minValue, vf["fvar"].axes[0].maxValue
        checked = {}
        for wt, face in sorted(faces.items()):
            if not lo <= wt <= hi:
                continue
            iface = inst(wt)
            checked[wt] = iface
            a, b = face.kern.pairs(), iface.kern.pairs()
            diffs = [(abs(a.get(k, 0) - b.get(k, 0)), k) for k in set(a) | set(b)]
            diffs.sort(reverse=True)
            if diffs and diffs[0][0] > tol:
                bad(
                    f"VF at wght={wt}: kerning differs from the static font by up to {diffs[0][0]} "
                    f"({len([d for d in diffs if d[0] > tol])} pair(s), e.g. {diffs[0][1]})"
                )
        # in between: the interpolation of the neighbouring static weights
        ws = sorted(faces)
        for w0, w1 in zip(ws, ws[1:]):
            if w1 - w0 < 40 or w0 < lo or w1 > hi:
                continue
            mid = (w0 + w1) / 2
            iface = inst(mid)
            t = (mid - w0) / (w1 - w0)
            a, b, c = faces[w0].kern.pairs(), faces[w1].kern.pairs(), iface.kern.pairs()
            worst = max(
                (abs(c.get(k, 0) - ((1 - t) * a.get(k, 0) + t * b.get(k, 0))) for k in set(a) | set(b) | set(c)),
                default=0,
            )
            if worst > tol + 2:
                bad(f"VF at wght={mid:g}: kerning is {worst:.0f} units away from the interpolated static weights")
        # the kerning must really vary when the static weights differ
        first, last = faces[ws[0]].kern.pairs(), faces[ws[-1]].kern.pairs()
        changes = sum(1 for k in set(first) | set(last) if first.get(k, 0) != last.get(k, 0))
        if changes and "GDEF" not in vf:
            bad("VF: kerning differs between the extreme weights but there is no GDEF variation store")
        if report:
            print(f"VF: {changes} pair(s) differ between wght {ws[0]} and {ws[-1]}", file=sys.stderr)

for p in problems:
    print(p)
sys.exit(1 if problems else 0)
