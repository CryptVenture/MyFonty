"""Independent kerning verification: python3 -I check_kern.py FONT EXPECTED.json

FONT may be .ttf/.otf/.woff/.woff2. EXPECTED.json: {"pairs": [[left, right, value]],
"advance": int, "expect_kern": bool, "samples": [[leftChar, rightChar, leftName, rightName]]}.
Checks: ttx-style dump without warnings, fontTools GPOS pairs == expected (first matching
subtable wins), legacy kern table, OTS accepts the file, HarfBuzz advance for the samples.
"""
import io, json, logging, os, subprocess, sys, tempfile

from fontTools.ttLib import TTFont

path, exp_path = sys.argv[1], sys.argv[2]
exp = json.load(open(exp_path, encoding="utf-8"))
expected = {(l, r): v for l, r, v in exp["pairs"]}

buf = io.StringIO()
h = logging.StreamHandler(buf)
logging.getLogger("fontTools").addHandler(h)
font = TTFont(path)
font.saveXML(os.devnull)
logging.getLogger("fontTools").removeHandler(h)
assert not buf.getvalue().strip(), "fontTools warnings:\n" + buf.getvalue()

gpos = font["GPOS"].table
assert [f.FeatureTag for f in gpos.FeatureList.FeatureRecord] == ["kern"]
assert sorted(s.ScriptTag for s in gpos.ScriptList.ScriptRecord) == ["DFLT", "latn"]
assert len(gpos.LookupList.Lookup) == 1
got = {}
order = font.getGlyphOrder()
for st in gpos.LookupList.Lookup[0].SubTable:
    if st.LookupType == 9:
        st = st.ExtSubTable
    assert st.LookupType == 2
    this = {}
    cov = st.Coverage.glyphs
    if st.Format == 1:
        for left, ps in zip(cov, st.PairSet):
            for rec in ps.PairValueRecord:
                this[(left, rec.SecondGlyph)] = rec.Value1.XAdvance
    else:
        c1, c2 = st.ClassDef1.classDefs, st.ClassDef2.classDefs
        for left in cov:
            row = st.Class1Record[c1.get(left, 0)]
            for right in order:
                v = row.Class2Record[c2.get(right, 0)].Value1
                v = getattr(v, "XAdvance", 0) if v else 0
                if v:
                    this[(left, right)] = v
    for k, v in this.items():
        got.setdefault(k, v)
assert got == expected, f"GPOS mismatch: {len(got)} vs {len(expected)}; diff {list(set(got.items()) ^ set(expected.items()))[:5]}"

if exp["expect_kern"]:
    assert font["kern"].kernTables[0].kernTable == expected, "legacy kern differs"
else:
    assert "kern" not in font, "kern table must not exist"

import ots
ots.sanitize(path, check=True)

tmp = tempfile.mkdtemp()
sfnt = os.path.join(tmp, "f.sfnt")
font.flavor = None
font.save(sfnt)
for lc, rc, ln, rn in exp["samples"]:
    out = subprocess.run(["hb-shape", "--no-glyph-names", "--output-format=text", sfnt, lc + rc],
                         capture_output=True, text=True, check=True).stdout.strip()
    first = int(out.strip("[]").split("|")[0].split("+")[1])
    want = exp["advance"] + expected.get((ln, rn), 0)
    assert first == want, f"hb-shape {lc}{rc}: advance {first}, expected {want} ({out})"
print("OK", os.path.basename(path), len(got), "pairs;", len(exp["samples"]), "shaped")
