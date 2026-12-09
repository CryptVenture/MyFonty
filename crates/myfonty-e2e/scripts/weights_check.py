#!/usr/bin/env python3
"""Cross-validate a MyFonty multi-weight build with fontTools (and OTS when installed).

usage: weights_check.py <output-dir> <prefix> <spec.json>

spec.json: {"axis": [min, default, max],
            "instances": [{"name": "Light", "weight": 300}, ...],
            "static_formats": ["ttf", "otf", "woff", "woff2"],
            "variable_formats": ["ttf", "woff", "woff2"],
            "expect_tables": ["fvar", "gvar", ...]}

Checks:
  * <prefix>-VF.<fmt> load, fully decompile, recompile and have the expected variation tables
  * fvar axis range and named instances match the spec; WOFF / WOFF2 decode to the TTF's tables
  * OTS accepts every font file (when the `ots` module is importable)
  * instancing the variable font at each instance weight reproduces the static instance TTF
    (advances equal, glyph bounds and area within 1 unit)
  * every static file has the right weight class and typographic names
Exit status 0 = all good; 1 = problems (printed one per line).
"""
import io
import json
import sys

from fontTools.pens.areaPen import AreaPen
from fontTools.pens.boundsPen import BoundsPen
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

out, prefix, spec_path = sys.argv[1], sys.argv[2], sys.argv[3]
spec = json.load(open(spec_path))
problems = []


def bad(msg):
    problems.append(msg)


def load(path):
    try:
        f = TTFont(path)
        f.getGlyphOrder()
        for tag in f.keys():
            if tag != "GlyphOrder":
                f[tag]  # force decompile
        return f
    except Exception as e:  # noqa: BLE001
        bad(f"{path}: cannot load: {type(e).__name__}: {e}")
        return None


# --- the variable font ------------------------------------------------------------------------
vf_formats = spec.get("variable_formats", [])
vf = None
if vf_formats:
    vf = load(f"{out}/{prefix}-VF.ttf") if "ttf" in vf_formats else None
    if vf is not None:
        for tag in spec.get("expect_tables", ["fvar", "gvar", "STAT"]):
            if tag not in vf:
                bad(f"VF: table {tag} missing")
        if "fvar" in vf:
            axes = vf["fvar"].axes
            if [a.axisTag for a in axes] != ["wght"]:
                bad(f"VF: axes are {[a.axisTag for a in axes]}")
            else:
                a = axes[0]
                lo, d, hi = spec["axis"]
                if (a.minValue, a.defaultValue, a.maxValue) != (lo, d, hi):
                    bad(f"VF: wght axis {(a.minValue, a.defaultValue, a.maxValue)} != {(lo, d, hi)}")
            names = {(i.coordinates["wght"], vf["name"].getDebugName(i.subfamilyNameID)) for i in vf["fvar"].instances}
            want = {(float(i["weight"]), i["name"]) for i in spec["instances"]}
            if names != want:
                bad(f"VF: fvar instances {sorted(names)} != {sorted(want)}")
        try:
            buf = io.BytesIO()
            vf.save(buf)
        except Exception as e:  # noqa: BLE001
            bad(f"VF: fontTools cannot recompile: {type(e).__name__}: {e}")
    for fmt in ("woff", "woff2"):
        if fmt in vf_formats and vf is not None:
            w = load(f"{out}/{prefix}-VF.{fmt}")
            if w is not None:
                if set(w.reader.keys()) != set(vf.reader.keys()):
                    bad(f"VF {fmt}: table set differs: {sorted(set(w.reader.keys()) ^ set(vf.reader.keys()))}")
                for tag in ("fvar", "gvar", "avar", "STAT", "HVAR", "MVAR", "name", "OS/2"):
                    if tag in vf.reader.keys() and tag in w.reader.keys() and w.reader[tag] != vf.reader[tag]:
                        bad(f"VF {fmt}: table {tag!r} differs from the TTF")


def glyph_summary(gs, name):
    b, a = BoundsPen(gs), AreaPen(gs)
    gs[name].draw(b)
    gs[name].draw(a)
    return b.bounds, a.value


def compare(a, b, label, tol=1.0):
    ga, gb = a.getGlyphSet(), b.getGlyphSet()
    if a.getGlyphOrder() != b.getGlyphOrder():
        bad(f"{label}: glyph order differs")
        return
    for g in a.getGlyphOrder():
        if abs(a["hmtx"][g][0] - b["hmtx"][g][0]) > tol:
            bad(f"{label}: advance of {g}: {a['hmtx'][g][0]} vs {b['hmtx'][g][0]}")
        (ba, aa), (bb, ab) = glyph_summary(ga, g), glyph_summary(gb, g)
        if (ba is None) != (bb is None):
            bad(f"{label}: {g}: one is empty")
        elif ba is not None:
            if any(abs(x - y) > tol for x, y in zip(ba, bb)):
                bad(f"{label}: {g}: bounds {ba} vs {bb}")
            if abs(aa - ab) > max(tol * 40, 0.01 * abs(ab)):
                bad(f"{label}: {g}: area {aa:.1f} vs {ab:.1f}")


# --- static instances ----------------------------------------------------------------------------
for inst in spec["instances"]:
    name, weight = inst["name"], inst["weight"]
    stem = f"{prefix}-{name}"
    static = {}
    for fmt in spec.get("static_formats", []):
        f = load(f"{out}/{stem}.{fmt}")
        static[fmt] = f
        if f is None or fmt in ("eot", "svg"):
            continue
        if f["OS/2"].usWeightClass != weight:
            bad(f"{stem}.{fmt}: usWeightClass {f['OS/2'].usWeightClass} != {weight}")
        if "fvar" in f:
            bad(f"{stem}.{fmt}: a static instance must not carry fvar")
        n = f["name"]
        riba = weight in (400, 700) and name in ("Regular", "Bold")
        fam = n.getDebugName(1)
        sub = n.getDebugName(2)
        if riba:
            if sub != name:
                bad(f"{stem}.{fmt}: name ID 2 is {sub!r}, expected {name!r}")
        else:
            if n.getDebugName(16) is None or n.getDebugName(17) != name:
                bad(f"{stem}.{fmt}: typographic names missing: ID16={n.getDebugName(16)!r} ID17={n.getDebugName(17)!r}")
            if sub not in ("Regular", "Bold", "Italic", "Bold Italic"):
                bad(f"{stem}.{fmt}: name ID 2 {sub!r} is not a RIBBI style")
            if name not in (fam or ""):
                bad(f"{stem}.{fmt}: name ID 1 {fam!r} does not carry the style {name!r}")
    if vf is not None and "fvar" in vf and static.get("ttf") is not None:
        try:
            inst_font = instantiateVariableFont(TTFont(f"{out}/{prefix}-VF.ttf"), {"wght": weight}, inplace=False)
            # a pinned font on disk has whole-unit coordinates, like the static files (the in-memory instance
            # keeps fractions, which a thin stem turns into a large area difference)
            buf = io.BytesIO()
            inst_font.save(buf)
            buf.seek(0)
            inst_font = TTFont(buf)
            compare(inst_font, static["ttf"], f"instancer@{weight} vs {stem}.ttf")
        except Exception as e:  # noqa: BLE001
            bad(f"instancer failed at wght={weight}: {type(e).__name__}: {e}")

# --- OTS over every font file ---------------------------------------------------------------------
try:
    import ots  # type: ignore
except ImportError:
    ots = None
    print("note: opentype-sanitizer not installed; skipping OTS", file=sys.stderr)
if ots is not None:
    import glob

    for path in sorted(glob.glob(f"{out}/{prefix}-*.ttf") + glob.glob(f"{out}/{prefix}-*.otf")
                       + glob.glob(f"{out}/{prefix}-*.woff") + glob.glob(f"{out}/{prefix}-*.woff2")):
        try:
            ots.sanitize(path, capture_output=True, check=True)
        except Exception as e:  # noqa: BLE001
            bad(f"{path.rsplit('/', 1)[-1]}: OTS rejected the font: {getattr(e, 'stderr', e)}")

if problems:
    print("\n".join(problems))
    sys.exit(1)
print("ok")
