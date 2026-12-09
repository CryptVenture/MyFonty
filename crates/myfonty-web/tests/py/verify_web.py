"""Helper for crates/myfonty-web/tests/python_roundtrip.rs (fontTools + brotli required).

  verify_web.py gen    <dir>                      write synthetic fonts into <dir>
  verify_web.py verify <src> <woff> <woff2> [eot] compare decoded outputs with the source font
"""
import io
import random
import struct
import sys

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.t2CharStringPen import T2CharStringPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTFont
from fontTools.ttLib.tables import ttProgram


# ---------------------------------------------------------------- generation

def _contour(rng, pen, n):
    cx, cy = rng.randint(0, 600), rng.randint(0, 600)
    pts = [(cx + rng.randint(-300, 700), cy + rng.randint(-300, 700)) for _ in range(n)]
    pen.moveTo(pts[0])
    i = 1
    while i < len(pts):
        if i + 1 < len(pts) and rng.random() < 0.5:
            pen.qCurveTo(pts[i], pts[i + 1])
            i += 2
        else:
            pen.lineTo(pts[i])
            i += 1
    pen.closePath()


def _program(code):
    p = ttProgram.Program()
    p.fromBytecode(bytes(code))
    return p


def make_truetype(path, n_glyphs, lsb_matches=True, seed=1):
    rng = random.Random(seed)
    order = [".notdef", "space"] + [f"g{i}" for i in range(n_glyphs)] + ["comp", "comp2"]
    glyphs = {}
    pen = TTGlyphPen(None)
    pen.moveTo((50, 0)); pen.lineTo((450, 0)); pen.lineTo((450, 700)); pen.lineTo((50, 700)); pen.closePath()
    glyphs[".notdef"] = pen.glyph()
    glyphs["space"] = TTGlyphPen(None).glyph()
    for i in range(n_glyphs):
        pen = TTGlyphPen(None)
        for _ in range(rng.randint(1, 3)):
            _contour(rng, pen, rng.randint(3, 40))
        g = pen.glyph()
        if i % 7 == 0:
            g.program = _program([0xB0, i % 256, 0x2B])
        glyphs[f"g{i}"] = g
    pen = TTGlyphPen(glyphs)
    pen.addComponent("g0", (1, 0, 0, 1, 100, -20))
    pen.addComponent("g1", (1, 0, 0, 1, -3000, 300))  # word-sized offsets
    glyphs["comp"] = pen.glyph()
    glyphs["comp"].program = _program([0xB0, 0x00])
    pen = TTGlyphPen(glyphs)
    pen.addComponent("g2", (0.5, 0, 0, 0.5, 10, 20))  # scaled component
    pen.addComponent("g3", (0.5, 0.25, -0.25, 0.75, 0, 0))  # 2x2 transform
    glyphs["comp2"] = pen.glyph()

    fb = FontBuilder(1000, isTTF=True)
    fb.setupGlyphOrder(order)
    cmap = {0x20: "space"}
    cmap.update({0x41 + i: f"g{i}" for i in range(min(n_glyphs, 26))})
    cmap[0xE000] = "comp"
    fb.setupCharacterMap(cmap)
    fb.setupGlyf(glyphs)
    glyf = fb.font["glyf"]
    metrics = {}
    for name in order:
        g = glyf[name]
        xmin = getattr(g, "xMin", 0) if g.numberOfContours != 0 else 0
        metrics[name] = (500 + len(name) * 10, xmin if lsb_matches else xmin + 3)
    fb.setupHorizontalMetrics(metrics)
    fb.setupHorizontalHeader(ascent=800, descent=-200)
    fb.setupNameTable({"familyName": "Synthetic", "styleName": "Regular", "uniqueFontIdentifier": "Synthetic;1", "fullName": "Synthetic Regular", "psName": "Synthetic-Regular", "version": "Version 1.5"})
    fb.setupOS2(sTypoAscender=800, sTypoDescender=-200, usWinAscent=900, usWinDescent=300, achVendID="TEST", usWeightClass=700, fsSelection=0x21)
    fb.setupPost()
    fb.font["head"].macStyle = 3
    fb.font["head"].fontRevision = 1.5
    fb.save(path)


def make_cff(path):
    order = [".notdef", "space", "A", "B"]
    cs = {}
    for name in order:
        pen = T2CharStringPen(600, None)
        if name == "A":
            pen.moveTo((0, 0)); pen.lineTo((300, 700)); pen.lineTo((600, 0)); pen.closePath()
        elif name == "B":
            pen.moveTo((50, 0)); pen.curveTo((100, 400), (500, 400), (550, 0)); pen.closePath()
        cs[name] = pen.getCharString()
    fb = FontBuilder(1000, isTTF=False)
    fb.setupGlyphOrder(order)
    fb.setupCharacterMap({0x20: "space", 0x41: "A", 0x42: "B"})
    fb.setupCFF("Synthetic-Regular", {"FullName": "Synthetic Regular"}, cs, {})
    fb.setupHorizontalMetrics({n: (600, 0) for n in order})
    fb.setupHorizontalHeader(ascent=800, descent=-200)
    fb.setupNameTable({"familyName": "SyntheticCFF", "styleName": "Regular"})
    fb.setupOS2(sTypoAscender=800, sTypoDescender=-200, usWinAscent=900, usWinDescent=300)
    fb.setupPost()
    fb.save(path)


def gen(d):
    make_truetype(f"{d}/small.ttf", 12)
    make_truetype(f"{d}/small_lsb_mismatch.ttf", 12, lsb_matches=False, seed=2)
    make_truetype(f"{d}/medium.ttf", 300, seed=3)
    make_truetype(f"{d}/big_longloca.ttf", 2200, seed=4)
    make_cff(f"{d}/cff.otf")


# ---------------------------------------------------------------- verification

def fail(msg):
    print("FAIL:", msg)
    sys.exit(1)


def check(cond, msg):
    if not cond:
        fail(msg)


def program_bytes(g):
    p = getattr(g, "program", None)
    return bytes(p.getBytecode()) if p is not None else b""


def compare_glyph(name, a, b):
    check(a.numberOfContours == b.numberOfContours, f"{name}: contour count")
    if a.numberOfContours == 0:
        return
    for attr in ("xMin", "yMin", "xMax", "yMax"):
        check(getattr(a, attr) == getattr(b, attr), f"{name}: {attr} {getattr(a, attr)} != {getattr(b, attr)}")
    if a.isComposite():
        check(len(a.components) == len(b.components), f"{name}: component count")
        for ca, cb in zip(a.components, b.components):
            check(ca.glyphName == cb.glyphName, f"{name}: component glyph")
            check((ca.x, ca.y) == (cb.x, cb.y), f"{name}: component offset")
            check(ca.flags == cb.flags, f"{name}: component flags {ca.flags:#x} vs {cb.flags:#x}")
            check(getattr(ca, "transform", None) == getattr(cb, "transform", None), f"{name}: component transform")
    else:
        check(list(a.coordinates) == list(b.coordinates), f"{name}: coordinates")
        check(list(a.endPtsOfContours) == list(b.endPtsOfContours), f"{name}: endPts")
        mask = 0x41  # on-curve + overlap-simple
        check([f & mask for f in a.flags] == [f & mask for f in b.flags], f"{name}: flags")
    check(program_bytes(a) == program_bytes(b), f"{name}: instructions")


def compare_fonts(src, out, label, lossless_raw):
    check(src.sfntVersion == out.sfntVersion, f"{label}: sfnt version")
    expected_tags = sorted(t for t in src.reader.keys() if lossless_raw or t != "DSIG")  # WOFF2 drops DSIG
    check(expected_tags == sorted(out.reader.keys()), f"{label}: table set {expected_tags} vs {sorted(out.reader.keys())}")
    check(src.getGlyphOrder() == out.getGlyphOrder(), f"{label}: glyph order")
    transformed = {"glyf", "loca", "hmtx"} if not lossless_raw else set()
    for tag in expected_tags:
        if tag in transformed or tag == "head":
            continue
        check(bytes(src.reader[tag]) == bytes(out.reader[tag]), f"{label}: table {tag!r} differs")
    # head: only flags bit 11 (lossless marker) and indexToLocFormat may differ for WOFF2
    h1, h2 = bytearray(src.reader["head"]), bytearray(out.reader["head"])
    if lossless_raw:
        check(h1 == h2, f"{label}: head differs")
    else:
        h1[16] &= ~0x08; h2[16] &= ~0x08
        h1[50:52] = h2[50:52] = b"\0\0"
        check(h1 == h2, f"{label}: head differs beyond flag bit 11 / indexToLocFormat")
    if lossless_raw or not out.reader.tables["hmtx"].transformed:
        out_list = [out["hmtx"].metrics[n] for n in out.getGlyphOrder()]
    else:
        # fontTools re-compiles a reconstructed hmtx and trims repeated trailing advances without
        # updating the outer `hhea`, so read the metrics from the reader's own reconstruction
        # (whose glyph names are synthetic: compare by glyph index).
        out.reader["hmtx"]
        rt = out.reader.ttFont
        out_list = list(rt["hmtx"].metrics.values())  # insertion order == glyph order
    src_list = [src["hmtx"].metrics[n] for n in src.getGlyphOrder()]
    if src_list != out_list:
        diff = [(i, a, b) for i, (a, b) in enumerate(zip(src_list, out_list)) if a != b][:3]
        fail(f"{label}: hmtx metrics differ, e.g. {diff} (lengths {len(src_list)}/{len(out_list)})")
    check(src.getBestCmap() == out.getBestCmap(), f"{label}: cmap")
    if "glyf" in src:
        sg, og = src["glyf"], out["glyf"]
        for name in src.getGlyphOrder():
            compare_glyph(name, sg[name], og[name])
        check(len(src["loca"].locations) == len(out["loca"].locations), f"{label}: loca length")
    if lossless_raw:
        # The decoded font must be re-serialisable by fontTools.
        buf = io.BytesIO()
        out.flavor = None
        out.save(buf)
        TTFont(io.BytesIO(buf.getvalue()))


def verify_eot(src_path, eot_path):
    data = open(eot_path, "rb").read()
    src = open(src_path, "rb").read()
    eot_size, font_size, version, flags = struct.unpack_from("<IIII", data, 0)
    check(eot_size == len(data), "EOT: EOTSize")
    check(version == 0x00020001, "EOT: version")
    check(flags == 0, "EOT: flags")
    check(struct.unpack_from("<H", data, 34)[0] == 0x504C, "EOT: magic")
    check(data[len(data) - font_size:] == src, "EOT: FontData is the source font")
    tt = TTFont(io.BytesIO(src))
    os2 = tt["OS/2"]
    p = os2.panose
    check(list(data[16:26]) == [p.bFamilyType, p.bSerifStyle, p.bWeight, p.bProportion, p.bContrast, p.bStrokeVariation, p.bArmStyle, p.bLetterForm, p.bMidline, p.bXHeight], "EOT: panose")
    check(struct.unpack_from("<I", data, 28)[0] == os2.usWeightClass, "EOT: weight")
    check(data[27] == (1 if os2.fsSelection & 1 else 0), "EOT: italic")
    check(struct.unpack_from("<I", data, 60)[0] == tt["head"].checkSumAdjustment, "EOT: checksum adjustment")
    pos = 82
    got = []
    for _ in range(4):
        n = struct.unpack_from("<H", data, pos)[0]
        got.append(data[pos + 2:pos + 2 + n].decode("utf-16-le"))
        pos += 2 + n + 2  # string + following padding
    name = tt["name"]
    want = [name.getName(i, 3, 1, 0x409) or name.getName(i, 1, 0, 0) for i in (1, 2, 5, 4)]
    want = [w.toUnicode() if w else "" for w in want]
    check(got == want, f"EOT: strings {got} vs {want}")
    check(struct.unpack_from("<H", data, pos)[0] == 0, "EOT: RootStringSize")
    check(pos + 2 + font_size == len(data), "EOT: layout")


def verify(src_path, woff_path, woff2_path, eot_path=None):
    src = TTFont(src_path)
    w1 = TTFont(woff_path)
    check(w1.flavor == "woff", "woff flavor")
    compare_fonts(src, w1, "woff", lossless_raw=True)
    w2 = TTFont(woff2_path)
    check(w2.flavor == "woff2", "woff2 flavor")
    compare_fonts(TTFont(src_path), w2, "woff2", lossless_raw=False)
    if eot_path:
        verify_eot(src_path, eot_path)
    # Reference size: what fontTools' own WOFF2 writer produces.
    ref = io.BytesIO()
    r = TTFont(src_path)
    r.flavor = "woff2"
    r.save(ref)
    import os
    print(f"OK {os.path.basename(src_path)}: sfnt={os.path.getsize(src_path)} woff={os.path.getsize(woff_path)} "
          f"woff2={os.path.getsize(woff2_path)} fonttools_woff2={len(ref.getvalue())}")


if __name__ == "__main__":
    cmd = sys.argv[1]
    if cmd == "gen":
        gen(sys.argv[2])
    elif cmd == "verify":
        verify(*sys.argv[2:])
    else:
        fail("unknown command")
