#!/usr/bin/env python3
"""Cross-validate MyFonty output with fontTools (and OTS when installed).

usage: crossval.py <output-dir> <basename>

Checks, for <dir>/<basename>.{ttf,otf,woff,woff2}:
  * every file loads and fully decompiles with fontTools
  * WOFF / WOFF2 decode back to the identical tables of the TTF (glyf compared per glyph for
    WOFF2, whose glyf/loca streams are transformed)
  * cmap, glyph order and advances agree between TTF and OTF
  * outlines drawn from TTF and OTF agree (bounds within 2 units)
  * every font can be re-saved (compiled) by fontTools
  * OTS (opentype-sanitizer) accepts each file, when the `ots` module is importable
Exit status 0 = all good; 1 = problems (printed one per line).
"""
import io
import sys

from fontTools.pens.boundsPen import BoundsPen
from fontTools.ttLib import TTFont

out, base = sys.argv[1], sys.argv[2]
problems = []


def bad(msg):
    problems.append(msg)


def load(ext, **kw):
    try:
        f = TTFont(f"{out}/{base}.{ext}", **kw)
        f.getGlyphOrder()
        for tag in f.keys():
            if tag != "GlyphOrder":
                f[tag]  # force decompile
        return f
    except Exception as e:  # noqa: BLE001
        bad(f"{ext}: cannot load: {type(e).__name__}: {e}")
        return None


ttf, otf, woff, woff2 = (load(e) for e in ("ttf", "otf", "woff", "woff2"))

# --- compile round trip -------------------------------------------------------------------------
for name, f in (("ttf", ttf), ("otf", otf), ("woff", woff), ("woff2", woff2)):
    if f is None:
        continue
    try:
        buf = io.BytesIO()
        f.save(buf)
    except Exception as e:  # noqa: BLE001
        bad(f"{name}: fontTools cannot recompile: {type(e).__name__}: {e}")

# --- WOFF / WOFF2 == TTF ------------------------------------------------------------------------
if ttf is not None:
    ref = TTFont(f"{out}/{base}.ttf")
    raw = {t: ref.reader[t] for t in ref.reader.keys()}
    for name, path in (("woff", f"{out}/{base}.woff"), ("woff2", f"{out}/{base}.woff2")):
        try:
            w = TTFont(path)
        except Exception as e:  # noqa: BLE001
            bad(f"{name}: cannot open: {e}")
            continue
        if set(w.reader.keys()) != set(raw):
            bad(f"{name}: table set differs: {sorted(set(w.reader.keys()) ^ set(raw))}")
        if w.flavor != name:
            bad(f"{name}: flavor is {w.flavor!r}")
        for tag in sorted(raw):
            if tag not in w.reader.keys():
                continue
            if name == "woff2" and tag in ("glyf", "loca"):
                continue  # compared structurally below
            got, want = w.reader[tag], raw[tag]
            if name == "woff2" and tag == "head" and len(got) == len(want) == 54:
                # WOFF2 spec 5.1: encoders set head.flags bit 11 ("font data is lossless transformed").
                got, want = bytearray(got), bytearray(want)
                if not got[16] & 0x08:
                    bad("woff2: head.flags bit 11 must be set when glyf is transformed")
                got[16] &= ~0x08
                want[16] &= ~0x08
                got, want = bytes(got), bytes(want)
            if got != want:
                bad(f"{name}: table {tag!r} differs from the TTF ({len(w.reader[tag])} vs {len(raw[tag])} bytes)")
        if name == "woff2" and "glyf" in ref:
            if w.getGlyphOrder() != ref.getGlyphOrder():
                bad("woff2: glyph order differs")
            for g in ref.getGlyphOrder():
                a, b = ref["glyf"][g], w["glyf"][g]
                if a.numberOfContours != b.numberOfContours:
                    bad(f"woff2: glyph {g} contour count differs")
                    continue
                if a.numberOfContours > 0:
                    if list(a.coordinates) != list(b.coordinates) or list(a.endPtsOfContours) != list(b.endPtsOfContours):
                        bad(f"woff2: glyph {g} coordinates differ")
                    if [f & 1 for f in a.flags] != [f & 1 for f in b.flags]:
                        bad(f"woff2: glyph {g} on-curve flags differ")

# --- TTF vs OTF ---------------------------------------------------------------------------------
if ttf is not None and otf is not None:
    if ttf.getBestCmap() != otf.getBestCmap():
        bad("cmap differs between TTF and OTF")
    if ttf.getGlyphOrder() != otf.getGlyphOrder():
        bad("glyph order differs between TTF and OTF")
    if ttf["head"].unitsPerEm != otf["head"].unitsPerEm:
        bad("unitsPerEm differs between TTF and OTF")
    gs_t, gs_o = ttf.getGlyphSet(), otf.getGlyphSet()
    for g in ttf.getGlyphOrder():
        if ttf["hmtx"][g][0] != otf["hmtx"][g][0]:
            bad(f"advance of {g} differs between TTF and OTF")
        bt, bo = BoundsPen(gs_t), BoundsPen(gs_o)
        gs_t[g].draw(bt)
        gs_o[g].draw(bo)
        if (bt.bounds is None) != (bo.bounds is None):
            bad(f"{g}: one flavour is empty, the other is not")
        elif bt.bounds is not None and any(abs(x - y) > 2.0 for x, y in zip(bt.bounds, bo.bounds)):
            bad(f"{g}: bounds differ TTF {bt.bounds} vs OTF {bo.bounds}")

# --- generic sanity -----------------------------------------------------------------------------
for name, f in (("ttf", ttf), ("otf", otf)):
    if f is None:
        continue
    cmap = f.getBestCmap() or {}
    if not cmap:
        bad(f"{name}: empty cmap")
    order = set(f.getGlyphOrder())
    for cp, g in cmap.items():
        if g not in order:
            bad(f"{name}: cmap U+{cp:04X} -> unknown glyph {g}")
    names = f["name"]
    for nid in (1, 2, 4, 5, 6):
        if names.getName(nid, 3, 1, 0x409) is None:
            bad(f"{name}: name ID {nid} missing for Windows/English")
    if f["OS/2"].usWinAscent < max(0, f["hhea"].ascent) and f["OS/2"].usWinAscent == 0:
        bad(f"{name}: usWinAscent is zero")

# --- OTS ----------------------------------------------------------------------------------------
try:
    import ots  # type: ignore
except ImportError:
    ots = None
    print("note: opentype-sanitizer not installed; skipping OTS", file=sys.stderr)
if ots is not None:
    for ext in ("ttf", "otf", "woff", "woff2"):
        try:
            ots.sanitize(f"{out}/{base}.{ext}", capture_output=True, check=True)
        except Exception as e:  # noqa: BLE001
            bad(f"{ext}: OTS rejected the font: {getattr(e, 'stderr', e)}")

if problems:
    print("\n".join(problems))
    sys.exit(1)
print("crossval OK")
