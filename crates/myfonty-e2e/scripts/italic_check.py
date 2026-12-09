#!/usr/bin/env python3
"""Cross-validate the italic files of a MyFonty build with fontTools (and OTS when installed).

usage: italic_check.py <output-dir> <spec.json>

spec.json: {"static":   [{"file": "F-BoldItalic.ttf", "weight": 700, "italic": true, "angle": 12.0,
                          "style": "Bold Italic" | null,        # expected name ID 2 (null: not checked)
                          "typographic": "SemiBold Italic" | null,   # expected name ID 17 (null: absent)
                          "match": "F-Bold.ttf" | null}],       # upright twin (compared loosely)
            "variable": [{"file": "F-Italic-VF.ttf", "italic": true, "angle": 12.0, "axis": [min, default, max],
                          "twins": {"700": "F-BoldItalic.ttf"}}],
            "formats":  ["ttf", "otf", "woff", "woff2"],           # every italic file is also read in these
            "ots": ["F-Italic.woff2", ...]}                        # extra files OTS must accept

Checks per static file: loads and recompiles; post.italicAngle == -angle (and 0 when not italic);
OS/2.fsSelection ITALIC / REGULAR / BOLD bits; head.macStyle; the hhea caret slope; the name IDs 2 / 17;
the weight class; no fvar; WOFF / WOFF2 siblings decode to the same tables.
Checks per variable file: only the wght axis (no `ital` axis in fvar), the STAT table has an `ital` axis
with a "Roman"(0, linked to 1) / "Italic"(1) value, every fvar instance is named like the italic
style, the italic bit and italicAngle are set, instancing at the axis stops and every named weight
works, and the instance matches the static italic twin when one is given.
Exit status 0 = all good; 1 = problems (printed one per line).
"""
import glob
import io
import json
import math
import sys

from fontTools.pens.areaPen import AreaPen
from fontTools.pens.boundsPen import BoundsPen
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

out, spec_path = sys.argv[1], sys.argv[2]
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


def summary(gs, name):
    b, a = BoundsPen(gs), AreaPen(gs)
    gs[name].draw(b)
    gs[name].draw(a)
    return b.bounds, a.value


def check_italic_bits(f, label, italic, angle, weight=None, bold=None):
    os2, head, post, hhea = f["OS/2"], f["head"], f["post"], f["hhea"]
    sel = os2.fsSelection
    if bool(sel & 1) != italic:
        bad(f"{label}: fsSelection italic bit is {bool(sel & 1)}, expected {italic}")
    if italic and (sel & 64):
        bad(f"{label}: fsSelection REGULAR is set on an italic")
    if bool(head.macStyle & 2) != italic:
        bad(f"{label}: macStyle italic bit is {bool(head.macStyle & 2)}, expected {italic}")
    if isinstance(angle, list):  # a range of acceptable leans (fonts whose upright already leans)
        if italic and not (-angle[1] - 0.06 <= post.italicAngle <= -angle[0] + 0.06):
            bad(f"{label}: post.italicAngle {post.italicAngle} outside -{angle[1]}..-{angle[0]}")
        angle = -post.italicAngle  # the caret must follow whatever the angle turned out to be
        want = post.italicAngle
    else:
        want = -angle if italic else 0.0
        if abs(post.italicAngle - want) > 0.06:
            bad(f"{label}: post.italicAngle {post.italicAngle} != {want}")
    if italic and angle != 0:
        run, rise = hhea.caretSlopeRun, hhea.caretSlopeRise
        caret = -math.degrees(math.atan2(run, rise)) if rise else 0.0
        if abs(caret - want) > 1.0:
            bad(f"{label}: hhea caret slope {run}/{rise} (~{caret:.1f} deg) != italicAngle {want}")
    if weight is not None and os2.usWeightClass != weight:
        bad(f"{label}: usWeightClass {os2.usWeightClass} != {weight}")
    if bold is not None and bool(sel & 32) != bold:
        bad(f"{label}: fsSelection BOLD is {bool(sel & 32)}, expected {bold}")


def sanity(f, label):
    gs = f.getGlyphSet()
    for g in f.getGlyphOrder():
        b, _ = summary(gs, g)
        if b is not None and any(not math.isfinite(v) or abs(v) > 20000 for v in b):
            bad(f"{label}: glyph {g} has absurd bounds {b}")


def compare(a, b, label, tol=1.5):
    ga, gb = a.getGlyphSet(), b.getGlyphSet()
    if a.getGlyphOrder() != b.getGlyphOrder():
        bad(f"{label}: glyph order differs")
        return
    for g in a.getGlyphOrder():
        if abs(a["hmtx"][g][0] - b["hmtx"][g][0]) > tol:
            bad(f"{label}: advance of {g}: {a['hmtx'][g][0]} vs {b['hmtx'][g][0]}")
        (ba, aa), (bb, ab) = summary(ga, g), summary(gb, g)
        if (ba is None) != (bb is None):
            bad(f"{label}: {g}: one is empty")
        elif ba is not None:
            if any(abs(x - y) > tol for x, y in zip(ba, bb)):
                bad(f"{label}: {g}: bounds {ba} vs {bb}")
            if abs(aa - ab) > max(tol * 40, 0.01 * abs(ab)):
                bad(f"{label}: {g}: area {aa:.1f} vs {ab:.1f}")


# --- static files ---------------------------------------------------------------------------------
for item in spec.get("static", []):
    path = f"{out}/{item['file']}"
    f = load(path)
    if f is None:
        continue
    label = item["file"]
    italic = item["italic"]
    check_italic_bits(f, label, italic, item.get("angle", 0.0), item.get("weight"), item.get("bold"))
    if "fvar" in f:
        bad(f"{label}: a static font must not carry fvar")
    n = f["name"]
    if item.get("style") is not None and n.getDebugName(2) != item["style"]:
        bad(f"{label}: name ID 2 is {n.getDebugName(2)!r}, expected {item['style']!r}")
    typo = item.get("typographic")
    if "typographic" not in item:
        pass
    elif typo is None:
        if n.getDebugName(17) not in (None, n.getDebugName(2)):
            bad(f"{label}: unexpected name ID 17 {n.getDebugName(17)!r}")
    else:
        if n.getDebugName(17) != typo or n.getDebugName(16) is None:
            bad(f"{label}: typographic names ID16={n.getDebugName(16)!r} ID17={n.getDebugName(17)!r}, expected {typo!r}")
    ps = n.getDebugName(6) or ""
    if italic and "Italic" not in ps:
        bad(f"{label}: PostScript name {ps!r} does not say Italic")
    full = n.getDebugName(4) or ""
    if italic and "Italic" not in full:
        bad(f"{label}: full name {full!r} does not say Italic")
    try:
        f.save(io.BytesIO())
    except Exception as e:  # noqa: BLE001
        bad(f"{label}: fontTools cannot recompile: {type(e).__name__}: {e}")
    sanity(f, label)
    twin = item.get("match")
    if twin:
        t = load(f"{out}/{twin}")
        if t is not None:
            if t.getGlyphOrder() != f.getGlyphOrder():
                bad(f"{label}: glyph order differs from {twin}")
            same = sum(1 for g in f.getGlyphOrder() if summary(f.getGlyphSet(), g) == summary(t.getGlyphSet(), g))
            if italic and item.get("expect_change", True) and item.get("angle", 0) != 0 and f.getGlyphOrder() and same == len(f.getGlyphOrder()):
                bad(f"{label}: no glyph differs from the upright {twin}: nothing was slanted")
    for fmt in spec.get("formats", []):
        if fmt in ("woff", "woff2") and path.endswith(".ttf"):
            w = load(path[:-3] + fmt)
            if w is not None and set(w.reader.keys()) != set(f.reader.keys()):
                bad(f"{label}: {fmt} table set differs from the ttf")
        if fmt == "otf" and path.endswith(".ttf"):
            o = load(path[:-3] + "otf")
            if o is not None:
                check_italic_bits(o, label[:-3] + "otf", italic, item.get("angle", 0.0), item.get("weight"), item.get("bold"))

# --- variable files -------------------------------------------------------------------------------
for item in spec.get("variable", []):
    path = f"{out}/{item['file']}"
    vf = load(path)
    if vf is None:
        continue
    label = item["file"]
    italic = item["italic"]
    check_italic_bits(vf, label, italic, item.get("angle", 0.0))
    if "fvar" not in vf:
        bad(f"{label}: no fvar")
        continue
    if [a.axisTag for a in vf["fvar"].axes] != ["wght"]:
        bad(f"{label}: fvar axes {[a.axisTag for a in vf['fvar'].axes]} (the italic is a separate font, no ital axis)")
    lo, d, hi = item["axis"]
    a = vf["fvar"].axes[0]
    if (a.minValue, a.defaultValue, a.maxValue) != (lo, d, hi):
        bad(f"{label}: wght axis {(a.minValue, a.defaultValue, a.maxValue)} != {(lo, d, hi)}")
    for inst in vf["fvar"].instances:
        nm = vf["name"].getDebugName(inst.subfamilyNameID) or ""
        if italic and "Italic" not in nm:
            bad(f"{label}: fvar instance {nm!r} does not say Italic")
        if not italic and "Italic" in nm:
            bad(f"{label}: upright fvar instance {nm!r} says Italic")
        if inst.postscriptNameID not in (0xFFFF, None):
            ps = vf["name"].getDebugName(inst.postscriptNameID) or ""
            if italic and "Italic" not in ps:
                bad(f"{label}: fvar instance PostScript name {ps!r} does not say Italic")
    if "STAT" not in vf:
        bad(f"{label}: no STAT")
    else:
        stat = vf["STAT"].table
        axes = [r.AxisTag for r in stat.DesignAxisRecord.Axis]
        if "ital" not in axes:
            bad(f"{label}: STAT has no ital axis ({axes})")
        else:
            idx = axes.index("ital")
            found = {}
            for v in (stat.AxisValueArray.AxisValue if stat.AxisValueArray else []):
                fmt = v.Format
                if fmt == 4:
                    continue
                if v.AxisIndex == idx:
                    name = vf["name"].getDebugName(v.ValueNameID)
                    found[name] = (v.Value, getattr(v, "LinkedValue", None))
            want = "Italic" if italic else "Roman"
            if want not in found:
                bad(f"{label}: STAT ital values {found} lack {want!r}")
            elif italic and found[want][0] != 1.0:
                bad(f"{label}: STAT Italic value {found[want]}")
            elif not italic and (found[want][0] != 0.0 or found[want][1] != 1.0):
                bad(f"{label}: STAT Roman value {found[want]} (expected value 0 linked to 1)")
    try:
        vf.save(io.BytesIO())
    except Exception as e:  # noqa: BLE001
        bad(f"{label}: fontTools cannot recompile: {type(e).__name__}: {e}")
    sanity(vf, label)
    stops = {lo, d, hi} | {float(k) for k in item.get("twins", {})}
    for w in sorted(stops):
        try:
            inst = instantiateVariableFont(TTFont(path), {"wght": w}, inplace=False)
        except Exception as e:  # noqa: BLE001
            bad(f"{label}: instancer failed at wght={w}: {type(e).__name__}: {e}")
            continue
        sanity(inst, f"{label}@{w}")
        twin = item.get("twins", {}).get(str(int(w)))
        if twin:
            t = load(f"{out}/{twin}")
            if t is not None:
                # a pinned font on disk has whole-unit coordinates, like the static twin
                buf = io.BytesIO()
                inst.save(buf)
                buf.seek(0)
                compare(TTFont(buf), t, f"instancer@{w} vs {twin}")
    for fmt in ("woff", "woff2"):
        p = path[:-3] + fmt
        if fmt in spec.get("formats", []):
            w = load(p)
            if w is not None and set(w.reader.keys()) != set(vf.reader.keys()):
                bad(f"{item['file'][:-3] + fmt}: table set differs from the ttf")

# --- OTS over every font file ---------------------------------------------------------------------
try:
    import ots  # type: ignore
except ImportError:
    ots = None
    print("note: opentype-sanitizer not installed; skipping OTS", file=sys.stderr)
if ots is not None:
    for path in sorted(glob.glob(f"{out}/*.ttf") + glob.glob(f"{out}/*.otf")
                       + glob.glob(f"{out}/*.woff") + glob.glob(f"{out}/*.woff2")):
        try:
            ots.sanitize(path, capture_output=True, check=True)
        except Exception as e:  # noqa: BLE001
            bad(f"{path.rsplit('/', 1)[-1]}: OTS rejected the font: {getattr(e, 'stderr', e)}")

if problems:
    print("\n".join(problems))
    sys.exit(1)
print("ok")
