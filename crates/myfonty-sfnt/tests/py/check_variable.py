"""Independent variable-font verification: python3 -I check_variable.py FONT EXPECTED.json

EXPECTED.json: {"outlines": [{"weight", "kind": "master"|"mid", "glyphs": {name: {"advance",
"points": [[x, y, on]]}}}], "kerning": [{"weight", "pairs": [[left, right, value]]}],
"codepoints": {name: cp}, "glyph_order": [...]}.

Checks, in order:
  * fontTools decompiles every table (fvar/gvar/HVAR/STAT/GDEF/GPOS...) and recompiles with no warnings;
  * fontTools' instancer, run at every master location and at the midpoints between masters,
    reproduces the expected point coordinates (<= 1 unit) and advances, with HVAR and without it
    (the advance then comes from the gvar phantom points) and the expected kerning;
  * OTS accepts the file;
  * HarfBuzz (hb-shape --variations) gives advance + kerning at those weights.
"""
import io, json, logging, os, subprocess, sys, tempfile

from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

path, exp_path = sys.argv[1], sys.argv[2]
exp = json.load(open(exp_path, encoding="utf-8"))

# ---- 1. decompile + recompile without warnings ---------------------------------------------------
buf = io.StringIO()
handler = logging.StreamHandler(buf)
handler.setLevel(logging.WARNING)
root = logging.getLogger()
root.addHandler(handler)
old_level = root.level
root.setLevel(logging.WARNING)
font = TTFont(path)
tags = [t for t in font.keys() if t != "GlyphOrder"]
for t in tags:
    font[t]
font.saveXML(os.devnull)
out = io.BytesIO()
font.save(out)
again = TTFont(io.BytesIO(out.getvalue()))
for t in tags:
    again[t]
root.removeHandler(handler)
root.setLevel(old_level)
assert not buf.getvalue().strip(), "fontTools warnings:\n" + buf.getvalue()

for needed in ("fvar", "gvar", "HVAR", "STAT", "glyf"):
    assert needed in font, f"missing {needed}"
assert "avar" not in font and "MVAR" not in font
assert [a.axisTag for a in font["fvar"].axes] == ["wght"]
assert font["gvar"].variations, "gvar has no glyph variations"
order = exp["glyph_order"]
assert font.getGlyphOrder() == order, "glyph order differs"
if exp["kerning"][0]["pairs"]:
    assert "GPOS" in font
    assert font["GPOS"].table.LookupList.Lookup, "GPOS has no lookup"

# ---- 2. instancer ---------------------------------------------------------------------------------


def instance(w, drop_hvar=False):
    f = TTFont(path)
    if drop_hvar:
        del f["HVAR"]
    return instancer.instantiateVariableFont(f, {"wght": w}, inplace=False)


def kern_pairs(f):
    if "GPOS" not in f:
        return {}
    gpos = f["GPOS"].table
    got = {}
    glyph_order = f.getGlyphOrder()
    for lk in gpos.LookupList.Lookup:
        for st in lk.SubTable:
            if st.LookupType == 9:
                st = st.ExtSubTable
            assert st.LookupType == 2
            this = {}
            cov = st.Coverage.glyphs
            if st.Format == 1:
                for left, ps in zip(cov, st.PairSet):
                    for rec in ps.PairValueRecord:
                        v = rec.Value1
                        this[(left, rec.SecondGlyph)] = getattr(v, "XAdvance", 0) if v else 0
            else:
                c1, c2 = st.ClassDef1.classDefs, st.ClassDef2.classDefs
                for left in cov:
                    row = st.Class1Record[c1.get(left, 0)]
                    for right in glyph_order:
                        v = row.Class2Record[c2.get(right, 0)].Value1
                        this[(left, right)] = getattr(v, "XAdvance", 0) if v else 0
            for k, v in this.items():
                got.setdefault(k, v)
    return {k: v for k, v in got.items() if v}


def check_outlines(f, want, w, tol, label):
    glyf, hmtx = f["glyf"], f["hmtx"]
    for name, e in want["glyphs"].items():
        g = glyf[name]
        pts = e["points"]
        if g.numberOfContours == 0:
            assert not pts, f"{label} wght={w} {name}: expected {len(pts)} points, glyph is empty"
        else:
            coords = list(g.coordinates)
            assert len(coords) == len(pts), f"{label} wght={w} {name}: {len(coords)} points, expected {len(pts)}"
            for i, ((x, y), fl, (ex, ey, on)) in enumerate(zip(coords, g.flags, pts)):
                assert abs(x - ex) <= tol and abs(y - ey) <= tol, (
                    f"{label} wght={w} {name} point {i}: ({x},{y}) vs expected ({ex},{ey})"
                )
                assert (fl & 1) == on, f"{label} wght={w} {name} point {i}: on-curve flag"
        adv = hmtx[name][0]
        assert abs(adv - e["advance"]) <= max(tol, 1), f"{label} wght={w} {name}: advance {adv} vs {e['advance']}"


kern_by_weight = {k["weight"]: {(l, r): v for l, r, v in k["pairs"]} for k in exp["kerning"]}
n_checked = 0
for want in exp["outlines"]:
    w = want["weight"]
    tol = 1 if want["kind"] == "master" else 1.5
    for drop_hvar in (False, True):
        f = instance(w, drop_hvar)
        label = "no-HVAR" if drop_hvar else "HVAR"
        check_outlines(f, want, w, tol, label)
        if drop_hvar:
            continue
        # kerning (all pairs, union of both sides; a pair absent on one side is 0)
        want_k = kern_by_weight[w]
        got_k = kern_pairs(f)
        for k in set(want_k) | set(got_k):
            a, b = want_k.get(k, 0), got_k.get(k, 0)
            assert abs(a - b) <= (0 if want["kind"] == "master" else 1), f"wght={w} kern {k}: {b} vs expected {a}"
    n_checked += 1

# ---- 3. OTS ---------------------------------------------------------------------------------------
import ots

ots.sanitize(path, check=True)

# ---- 4. HarfBuzz ----------------------------------------------------------------------------------
cps = exp["codepoints"]
n_shaped = 0
for want in exp["outlines"]:
    w = want["weight"]
    pairs = sorted(kern_by_weight[w].items())
    sample = pairs[:: max(1, len(pairs) // 14)] if pairs else []
    # always include a few glyph pairs without kerning
    names = [n for n in cps if n in want["glyphs"]]
    sample += [((names[i], names[(i + 3) % len(names)]), 0) for i in range(0, min(6, len(names)))]
    for (l, r), v in sample:
        if l not in cps or r not in cps:
            continue
        unicodes = f"U+{cps[l]:04X},U+{cps[r]:04X}"
        res = subprocess.run(
            ["hb-shape", "--no-glyph-names", "--output-format=text", f"--variations=wght={w}",
             f"--unicodes={unicodes}", path],
            capture_output=True, text=True, check=True,
        ).stdout.strip()
        first = int(res.strip("[]").split("|")[0].split("+")[1])
        base = want["glyphs"][l]["advance"]
        expected = base + kern_by_weight[w].get((l, r), 0)
        assert abs(first - expected) <= (1 if want["kind"] == "master" else 1.6), (
            f"hb-shape wght={w} {l}{r}: advance {first}, expected {expected} ({res})"
        )
        n_shaped += 1

print("OK", os.path.basename(path), len(exp["outlines"]), "weights;", n_shaped, "shaped runs")
