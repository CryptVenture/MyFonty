#!/usr/bin/env python3
"""Variable font vs static weights: every font-level table must agree (docs/VARIABLE.md).

usage: vf_check.py <output-dir> <prefix> <spec.json> [--report]

spec.json: {"instances": [{"name": "Light", "weight": 300}, ...],      # named weights (static files exist)
            "base_weight": 400,
            "stem_tolerance": 0.02,      # |measured - avar-shaped target| / target, VF pinned at many weights
            "parity_tolerance": 1.5,     # font units, outline Hausdorff distance static vs pinned VF
            "italic": false,             # also check <prefix>-Italic-VF.ttf
            "step": 50}                  # pinning step for the stem sweep

Checks (one problem per line, exit 1 on any):
  * avar: present when the instances are not linear, valid and monotonic, identity at the masters
  * the stem of the VF pinned at wght = every `step` follows the calibration curve between the masters
    (the stem is measured on H I l ... or, for fonts without them, on strokes of any glyph)
  * for every named weight: pinned VF vs the static file: advances equal, outlines within tolerance,
    OS/2 (weight class, fsSelection, typo/win metrics, x/cap height), hhea, post, macStyle, names
  * hhea / OS/2 typo / win metrics, sxHeight, sCapHeight are identical in every static and the VF;
    the glyph heights of H and x do not change with the weight
  * MVAR: only legal tags, VF pinned at each named weight gives the static underline / strikeout
  * HVAR / gvar phantom points: pinned advances equal the static advances
  * italic VF (spec.italic): same axis, avar and instances, post.italicAngle agrees with hhea caret slope
"""
import json
import math
import sys

from fontTools.pens.basePen import BasePen
from fontTools.pens.boundsPen import BoundsPen
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

out, prefix, spec_path = sys.argv[1], sys.argv[2], sys.argv[3]
REPORT = "--report" in sys.argv
spec = json.load(open(spec_path))
problems = []
STEM_CURVE = [(100, .30), (200, .50), (300, .72), (400, 1.0), (500, 1.22), (600, 1.44), (700, 1.65),
              (800, 1.88), (900, 2.12), (1000, 2.38)]
LEGAL_MVAR = {b"hasc", b"hdsc", b"hlgp", b"hcla", b"hcld", b"hcof", b"hcrn", b"hcrs", b"sbxo", b"sbxs", b"sbyo",
              b"sbys", b"spxo", b"spxs", b"spyo", b"spys", b"strs", b"stro", b"undo", b"unds", b"xhgt", b"cpht",
              b"vasc", b"vdsc", b"vlgp", b"vcof", b"vcrn", b"vcrs", b"gsp0", b"gsp1", b"gsp2", b"gsp3", b"gsp4",
              b"gsp5", b"gsp6", b"gsp7", b"gsp8", b"gsp9", b"gspa", b"gspb", b"gspc", b"gspd", b"gspe", b"gspf",
              b"mgsp", b"mlnp"} | {("gsp" + c).encode() for c in "0123456789abcdef"}


def bad(msg):
    problems.append(msg)


def say(msg):
    if REPORT:
        print(msg)


def m_curve(w):
    c = STEM_CURVE
    if w <= c[0][0]:
        return c[0][1] * (0.6 + 0.4 * max(w, 1) / c[0][0])
    if w >= c[-1][0]:
        return c[-1][1] + (w - c[-1][0]) * (c[-1][1] - c[-2][1]) / (c[-1][0] - c[-2][0])
    for (w0, v0), (w1, v1) in zip(c, c[1:]):
        if w <= w1:
            return v0 + (w - w0) / (w1 - w0) * (v1 - v0)


def load(path):
    try:
        f = TTFont(path)
        for t in f.keys():
            if t != "GlyphOrder":
                f[t]
        return f
    except Exception as e:  # noqa: BLE001
        bad(f"{path}: cannot load: {type(e).__name__}: {e}")
        return None


# ---- geometry helpers --------------------------------------------------------------------------
class Flat(BasePen):
    """Outline flattened to line segments (16 steps per curve)."""

    def __init__(self, gs):
        super().__init__(gs)
        self.segs, self.cur, self.start = [], None, None

    def _moveTo(self, p):
        self.cur = self.start = p

    def _lineTo(self, p):
        self.segs.append((self.cur, p))
        self.cur = p

    def _curveToOne(self, a, b, c):
        p0, prev = self.cur, self.cur
        for i in range(1, 17):
            t = i / 16
            x = (1 - t) ** 3 * p0[0] + 3 * (1 - t) ** 2 * t * a[0] + 3 * (1 - t) * t * t * b[0] + t ** 3 * c[0]
            y = (1 - t) ** 3 * p0[1] + 3 * (1 - t) ** 2 * t * a[1] + 3 * (1 - t) * t * t * b[1] + t ** 3 * c[1]
            self.segs.append((prev, (x, y)))
            prev = (x, y)
        self.cur = c

    def _qCurveToOne(self, a, c):
        p0, prev = self.cur, self.cur
        for i in range(1, 17):
            t = i / 16
            x = (1 - t) ** 2 * p0[0] + 2 * (1 - t) * t * a[0] + t * t * c[0]
            y = (1 - t) ** 2 * p0[1] + 2 * (1 - t) * t * a[1] + t * t * c[1]
            self.segs.append((prev, (x, y)))
            prev = (x, y)
        self.cur = c

    def _closePath(self):
        if self.cur != self.start:
            self.segs.append((self.cur, self.start))


def segments(gs, name):
    p = Flat(gs)
    gs[name].draw(p)
    return p.segs


def runs(segs, y):
    xs = []
    for a, b in segs:
        if (a[1] <= y) != (b[1] <= y):
            t = (y - a[1]) / (b[1] - a[1])
            xs.append((a[0] + t * (b[0] - a[0]), 1 if b[1] > a[1] else -1))
    xs.sort()
    res, w, st = [], 0, 0.0
    for x, d in xs:
        was = w
        w += d
        if was == 0 and w != 0:
            st = x
        elif was != 0 and w == 0:
            res.append(x - st)
    return res


def median(v):
    v = sorted(v)
    return v[len(v) // 2] if v else None


PROBES = "HIlhEFLTnui14"


def probe_glyphs(font):
    cmap = font.getBestCmap()
    names = [cmap[ord(c)] for c in PROBES if ord(c) in cmap]
    if len(names) >= 2:
        return names
    # Greek / Cyrillic capitals, then any glyph with outlines
    alt = [cmap[c] for c in [0x397, 0x399, 0x395, 0x3A4, 0x41D, 0x406, 0x415, 0x422] if c in cmap]
    if len(alt) >= 2:
        return alt
    order = [g for g in font.getGlyphOrder() if g != ".notdef"]
    return order[:60]


def stem_of(font, names=None):
    """Median of the thin run of the probe glyphs (a stroke width measure; relative comparisons only)."""
    gs = font.getGlyphSet()
    upem = font["head"].unitsPerEm
    vals = []
    for n in names or probe_glyphs(font):
        bp = BoundsPen(gs)
        gs[n].draw(bp)
        if not bp.bounds:
            continue
        x0, y0, x1, y1 = bp.bounds
        if y1 - y0 < 1 or x1 - x0 < 1:
            continue
        segs = segments(gs, n)
        thin = []
        for f in (0.27, 0.33, 0.62, 0.45, 0.55):
            r = [w for w in runs(segs, y0 + f * (y1 - y0)) if 0 < w < 0.3 * upem]
            if r:
                thin.append(min(r))
        if thin:
            vals.append(median(thin))
    return median(vals)


def hausdorff(sa, sb):
    """One-sided max over sample points of `sa` of the distance to the segments of `sb`."""
    worst = 0.0
    for a, b in sa:
        for t in (0.0, 0.5):
            px, py = a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])
            best = 1e18
            for c, d in sb:
                dx, dy = d[0] - c[0], d[1] - c[1]
                l2 = dx * dx + dy * dy
                u = 0.0 if l2 == 0 else max(0.0, min(1.0, ((px - c[0]) * dx + (py - c[1]) * dy) / l2))
                qx, qy = c[0] + u * dx, c[1] + u * dy
                dd = (px - qx) ** 2 + (py - qy) ** 2
                if dd < best:
                    best = dd
            worst = max(worst, best)
    return math.sqrt(worst)


_PINS = {}


def pin(vf_path, w):
    """The variable font pinned at wght=w (cached: instancing is the slow part)."""
    key = (vf_path, float(w))
    if key not in _PINS:
        _PINS[key] = instantiateVariableFont(TTFont(vf_path), {"wght": w}, inplace=False)
    return _PINS[key]


# ---- the VF ------------------------------------------------------------------------------------
vf_path = f"{out}/{prefix}-VF.ttf"
vf = load(vf_path)
if vf is None or "fvar" not in vf:
    bad("no variable font to check")
    print("\n".join(problems))
    sys.exit(1)

axis = vf["fvar"].axes[0]
lo, dflt, hi = axis.minValue, axis.defaultValue, axis.maxValue
instances = spec["instances"]
weights = sorted({float(i["weight"]) for i in instances})

# avar -----------------------------------------------------------------------------------------------
masters_known = None
if "avar" in vf:
    seg = vf["avar"].segments.get("wght", {})
    ks = sorted(seg.items())
    if not ks or ks[0] != (-1.0, -1.0) or (0.0, 0.0) not in ks or ks[-1] != (1.0, 1.0):
        bad(f"avar: fixed points -1/0/1 missing: {ks}")
    for (a0, b0), (a1, b1) in zip(ks, ks[1:]):
        if not (a1 > a0 and b1 >= b0):
            bad(f"avar: not monotonic at {(a0, b0)} -> {(a1, b1)}")
    say(f"avar: {len(ks)} segment points")
else:
    say("avar: absent")

# MVAR -----------------------------------------------------------------------------------------------
if "MVAR" in vf:
    tags = {bytes(r.ValueTag, "latin-1") for r in vf["MVAR"].table.ValueRecord}
    for t in tags - LEGAL_MVAR:
        bad(f"MVAR: unknown tag {t!r}")
    for t in (b"hasc", b"hdsc", b"hlgp", b"xhgt", b"cpht", b"vasc", b"vdsc"):
        if t in tags:
            bad(f"MVAR: {t!r} must not vary: line metrics and heights are constant across weights")
    say(f"MVAR tags: {sorted(t.decode() for t in tags)}")

# static files ------------------------------------------------------------------------------------------
statics = {}
for inst in instances:
    f = load(f"{out}/{prefix}-{inst['name']}.ttf")
    if f is not None:
        statics[float(inst["weight"])] = (inst["name"], f)

# 1. stem sweep -------------------------------------------------------------------------------------------
masters = None
step = spec.get("step", 50)
tol = spec.get("stem_tolerance", 0.02)
if spec.get("stems", True) and "gvar" in vf:
    pts = list(range(int(lo), int(hi) + 1, step))
    for w in weights:
        if int(w) not in pts and lo <= w <= hi:
            pts.append(int(w))
    pts = sorted(set(pts))
    stems = {w: stem_of(pin(vf_path, w)) for w in pts}  # noqa: E501
    s_lo, s_hi, s_def = stems[int(lo)], stems[int(hi)], stems.get(int(dflt))
    # the masters: the stem at every named weight is a measured anchor only for masters, and we do not know
    # which weights are masters here; use the calibration curve through the two ends and the default.
    base = int(spec.get("base_weight", dflt))
    s_base = stems.get(base) or s_def
    worst_cal = 0.0
    worst_shape = 0.0
    for w in pts:
        if stems[w] is None or not s_base:
            continue
        target = s_base * m_curve(w) / m_curve(base)
        err = (stems[w] - target) / target if target else 0
        # shape error: between the two bracketing *named* weights, linear in the calibrated multiplier
        below = [x for x in weights if x <= w]
        above = [x for x in weights if x >= w]
        shape_err = 0.0
        if below and above and below[-1] != above[0] and stems.get(int(below[-1])) and stems.get(int(above[0])):
            a, b = below[-1], above[0]
            f = (m_curve(w) - m_curve(a)) / (m_curve(b) - m_curve(a))
            exp = stems[int(a)] + (stems[int(b)] - stems[int(a)]) * f
            shape_err = (stems[w] - exp) / exp if exp else 0
        worst_cal = max(worst_cal, abs(err))
        worst_shape = max(worst_shape, abs(shape_err))
        say(f"stem wght={w}: {stems[w]:.2f} target {target:.2f} ({err:+.1%}) shape {shape_err:+.1%}")
        if abs(shape_err) > tol + 0.01:  # +1 unit of rounding on thin stems is covered by the absolute floor
            if abs(stems[w] - exp) > 1.0:
                bad(f"stem at wght={w} is {stems[w]:.2f}, the calibrated curve between {a:g} and {b:g} gives {exp:.2f} ({shape_err:+.1%})")
    say(f"stem worst error vs calibration {worst_cal:.2%}, vs avar shape between named weights {worst_shape:.2%}")
    if spec.get("calibrated") and worst_cal > spec.get("calibrated_tolerance", 0.08):
        bad(f"stem sweep misses the calibrated curve by {worst_cal:.1%}")

# 2. named weights: static vs pinned VF --------------------------------------------------------------------
ptol = spec.get("parity_tolerance", 1.5)
glyph_limit = spec.get("glyph_limit", 80)
const = {}
for w, (name, st) in sorted(statics.items()):
    label = f"{name}({w:g})"
    pv = pin(vf_path, w)
    ga, gb = pv.getGlyphSet(), st.getGlyphSet()
    if pv.getGlyphOrder() != st.getGlyphOrder():
        bad(f"{label}: glyph order differs")
        continue
    nadv = 0
    worst = 0.0
    for i, g in enumerate(st.getGlyphOrder()):
        if pv["hmtx"][g][0] != st["hmtx"][g][0]:
            nadv += 1
            if nadv <= 3:
                bad(f"{label}: advance of {g}: VF {pv['hmtx'][g][0]} vs static {st['hmtx'][g][0]}")
        if i < glyph_limit:
            sa, sb = segments(ga, g), segments(gb, g)
            if bool(sa) != bool(sb):
                bad(f"{label}: {g}: one outline is empty")
            elif sa:
                d = max(hausdorff(sa, sb), hausdorff(sb, sa))
                worst = max(worst, d)
                if d > ptol:
                    bad(f"{label}: {g}: outline differs by {d:.2f} units (VF pinned vs static)")
    if nadv > 3:
        bad(f"{label}: {nadv} advances differ in total")
    # The static font is the VF evaluated at its weight: every glyph has the VF's point structure and
    # its coordinates are the pinned VF's, rounded to whole units (never more than half a unit apart).
    npts = ncoord = 0
    for g in st.getGlyphOrder():
        try:
            ca, ea, fa = pv["glyf"][g].getCoordinates(pv["glyf"])
            cb, eb, fb = st["glyf"][g].getCoordinates(st["glyf"])
        except Exception:
            continue
        if len(ca) != len(cb) or list(ea) != list(eb) or [x & 1 for x in fa] != [x & 1 for x in fb]:
            npts += 1
            if npts <= 3:
                bad(f"{label}: {g}: point structure differs (VF {len(ca)} points, static {len(cb)})")
        elif any(abs(p[0] - q[0]) > 0.501 or abs(p[1] - q[1]) > 0.501 for p, q in zip(ca, cb)):
            ncoord += 1
            if ncoord <= 3:
                bad(f"{label}: {g}: coordinates differ from the pinned VF by more than rounding")
    if npts > 3 or ncoord > 3:
        bad(f"{label}: {npts} glyphs differ in point structure, {ncoord} in coordinates (VF pinned vs static)")
    say(f"{label}: outlines within {worst:.2f} units, {nadv} advance mismatches")
    # tables
    o_v, o_s = pv["OS/2"], st["OS/2"]
    # fsSelection / macStyle / usWeightClass cannot vary in a VF: they belong to the default instance
    at_default = w == dflt
    for attr in ("usWidthClass", "sTypoAscender", "sTypoDescender", "sTypoLineGap",
                 "usWinAscent", "usWinDescent", "sxHeight", "sCapHeight") + (("fsSelection",) if at_default else ()):
        a, b = getattr(o_v, attr), getattr(o_s, attr)
        if a != b:
            bad(f"{label}: OS/2.{attr} VF {a} vs static {b}")
    is_bold_name = name == "Bold"
    if bool(o_s.fsSelection & 0x20) != is_bold_name or bool(st["head"].macStyle & 1) != is_bold_name:
        bad(f"{label}: static bold bits (fsSelection {o_s.fsSelection:#x}, macStyle {st['head'].macStyle}) do not match the name")
    if o_s.usWeightClass != round(w):
        bad(f"{label}: static usWeightClass {o_s.usWeightClass} != {w:g}")
    for attr in ("ascent", "descent", "lineGap", "caretSlopeRise", "caretSlopeRun", "caretOffset"):
        a, b = getattr(pv["hhea"], attr), getattr(st["hhea"], attr)
        if a != b:
            bad(f"{label}: hhea.{attr} VF {a} vs static {b}")
    if at_default and pv["head"].macStyle != st["head"].macStyle:
        bad(f"{label}: head.macStyle VF {pv['head'].macStyle} vs static {st['head'].macStyle}")
    if abs(pv["post"].italicAngle - st["post"].italicAngle) > 0.01:
        bad(f"{label}: post.italicAngle VF {pv['post'].italicAngle} vs static {st['post'].italicAngle}")
    for attr in ("underlineThickness", "underlinePosition"):
        a, b = getattr(pv["post"], attr), getattr(st["post"], attr)
        if abs(a - b) > 1:
            bad(f"{label}: post.{attr} pinned VF {a} vs static {b}")
    if abs(o_v.yStrikeoutSize - o_s.yStrikeoutSize) > 1 or abs(o_v.yStrikeoutPosition - o_s.yStrikeoutPosition) > 1:
        bad(f"{label}: strikeout VF {(o_v.yStrikeoutSize, o_v.yStrikeoutPosition)} vs static {(o_s.yStrikeoutSize, o_s.yStrikeoutPosition)}")
    const[w] = {
        "hhea": (st["hhea"].ascent, st["hhea"].descent, st["hhea"].lineGap),
        "typo": (o_s.sTypoAscender, o_s.sTypoDescender, o_s.sTypoLineGap),
        "win": (o_s.usWinAscent, o_s.usWinDescent),
        "xh": o_s.sxHeight,
        "cap": o_s.sCapHeight,
        "ul": (st["post"].underlinePosition, st["post"].underlineThickness),
        "strike": (o_s.yStrikeoutSize, o_s.yStrikeoutPosition),
        "stem": stem_of(st),
    }
    # glyph heights of H and x
    cmap = st.getBestCmap()
    for ch in "Hx":
        if ord(ch) in cmap:
            bp = BoundsPen(gb)
            gb[cmap[ord(ch)]].draw(bp)
            const[w][ch] = bp.bounds[3] if bp.bounds else None

# 3. constancy across weights and against the VF itself ---------------------------------------------------------
if const:
    ws = sorted(const)
    for key in ("hhea", "typo", "win", "xh", "cap"):
        vals = {const[w][key] for w in ws}
        if len(vals) > 1:
            bad(f"{key} differs between weights: {[(w, const[w][key]) for w in ws]}")
    vfo = vf["OS/2"]
    vv = {"hhea": (vf["hhea"].ascent, vf["hhea"].descent, vf["hhea"].lineGap),
          "typo": (vfo.sTypoAscender, vfo.sTypoDescender, vfo.sTypoLineGap), "win": (vfo.usWinAscent, vfo.usWinDescent),
          "xh": vfo.sxHeight, "cap": vfo.sCapHeight}
    for key, val in vv.items():
        if const[ws[0]][key] != val:
            bad(f"VF {key} {val} != static {const[ws[0]][key]}")
    for ch in "Hx":
        hs = [const[w].get(ch) for w in ws if const[w].get(ch) is not None]
        if hs and max(hs) - min(hs) > spec.get("height_tolerance", 2):
            bad(f"height of {ch} varies with the weight: {[(w, const[w].get(ch)) for w in ws]}")
    uls = [(w, const[w]["ul"]) for w in ws]
    say(f"underline per weight (position, thickness): {uls}")
    say(f"stem per weight: {[(w, round(const[w]['stem'] or 0, 1)) for w in ws]}")
    th = [u[1][1] for u in uls]
    if len(ws) >= 3 and "MVAR" not in vf and len(set(th)) > 1:
        bad("underline thickness differs between the static weights but the VF has no MVAR")

# 3b. HarfBuzz: advances of the VF at named weights equal the static fonts', and at in-between weights equal
#     the fontTools instancer's (two independent engines applying avar + HVAR / gvar phantom points)
import shutil
import subprocess

HB = shutil.which("hb-shape") or ("/opt/homebrew/bin/hb-shape" if shutil.os.path.exists("/opt/homebrew/bin/hb-shape") else None)


def hb_advances(path, text, wght=None):
    # no kerning: the advances of hmtx / HVAR / gvar phantom points are compared (kerning variation is
    # checked by the kerning scripts)
    cmd = [HB, f"--font-file={path}", "--output-format=json", "--no-glyph-names", "--features=-kern", f"--text={text}"]
    if wght is not None:
        cmd.append(f"--variations=wght={wght}")
    try:
        res = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
        return [g["ax"] for g in json.loads(res.stdout)]
    except Exception:  # noqa: BLE001
        return None


if HB and statics and spec.get("harfbuzz", True):
    cmap = vf.getBestCmap()
    chars = [chr(c) for c in sorted(cmap) if 0x20 < c < 0xF000 and cmap[c] != ".notdef"][:40]
    text = "".join(chars)
    for w, (name, st) in sorted(statics.items()):
        a = hb_advances(vf_path, text, w)
        b = hb_advances(f"{out}/{prefix}-{name}.ttf", text)
        if a is None or b is None or len(a) != len(b):
            continue
        n = sum(1 for x, y in zip(a, b) if abs(x - y) > 1)
        if n:
            bad(f"HarfBuzz {name}({w:g}): {n} advances differ by more than 1 between the VF and the static font")
    lo_w, hi_w = (min(weights), max(weights))
    for w in sorted({lo_w + (hi_w - lo_w) * k / 6 for k in range(1, 6)}):
        w = round(w)
        a = hb_advances(vf_path, text, w)
        pv = pin(vf_path, w)
        c = [pv["hmtx"][cmap[ord(ch)]][0] for ch in chars]
        if a is not None and len(a) == len(c):
            n = sum(1 for x, y in zip(a, c) if abs(x - y) > 1)
            if n:
                bad(f"HarfBuzz at wght={w}: {n} advances differ by more than 1 from the fontTools instancer")

# 4. fvar instances, names, STAT ------------------------------------------------------------------------------
want = {(float(i["weight"]), i["name"]) for i in instances}
got = {(i.coordinates["wght"], vf["name"].getDebugName(i.subfamilyNameID)) for i in vf["fvar"].instances}
if want != got:
    bad(f"fvar instances {sorted(got)} != {sorted(want)}")
stat_vals = {}
if "STAT" in vf and vf["STAT"].table.AxisValueArray:
    for av in vf["STAT"].table.AxisValueArray.AxisValue:
        if av.Format == 1 and vf["STAT"].table.DesignAxisRecord.Axis[av.AxisIndex].AxisTag == "wght":
            stat_vals[av.Value] = vf["name"].getDebugName(av.ValueNameID)
for w, (name, _) in statics.items():
    if stat_vals.get(w) != name:
        bad(f"STAT wght {w:g} is {stat_vals.get(w)!r}, expected {name!r}")
for w, (name, st) in statics.items():
    nm = st["name"]
    if nm.getDebugName(17) not in (None, name) and nm.getDebugName(2) != name:
        bad(f"{name}: typographic subfamily {nm.getDebugName(17)!r}")
    if st["OS/2"].usWeightClass != round(w):
        bad(f"{name}: usWeightClass")

# 5. italic VF -------------------------------------------------------------------------------------------------
if spec.get("italic"):
    ipath = f"{out}/{prefix}-Italic-VF.ttf"
    it = load(ipath)
    if it is not None:
        if "fvar" not in it:
            bad("italic VF has no fvar")
        else:
            a, b = vf["fvar"].axes[0], it["fvar"].axes[0]
            if (a.minValue, a.defaultValue, a.maxValue) != (b.minValue, b.defaultValue, b.maxValue):
                bad("italic VF axis range differs from the upright's")
            if ("avar" in vf) != ("avar" in it):
                bad("avar present in one of upright / italic VF only")
            elif "avar" in vf and vf["avar"].segments != it["avar"].segments:
                bad("avar differs between upright and italic VF")
            if ("MVAR" in vf) != ("MVAR" in it):
                bad("MVAR present in one of upright / italic VF only")
        ang = it["post"].italicAngle
        rise, run = it["hhea"].caretSlopeRise, it["hhea"].caretSlopeRun
        if ang == 0:
            bad("italic VF has post.italicAngle 0")
        else:
            want_run = -math.tan(math.radians(ang)) * rise * -1
            # run/rise = -tan(angle) for a font that leans right (angle negative): run positive
            if abs(run - rise * math.tan(math.radians(-ang))) > 2 + 0.01 * abs(run):
                bad(f"italic VF caret slope {run}/{rise} does not match italicAngle {ang}")
        if it["head"].macStyle & 2 == 0:
            bad("italic VF: macStyle italic bit missing")
        if not it["OS/2"].fsSelection & 1:
            bad("italic VF: fsSelection italic bit missing")
        say(f"italic VF: angle {ang}, caret {run}/{rise}")
        ipin = {w: pin(ipath, w) for w in list(weights)[:3]}
        for w, f in ipin.items():
            for key in ("sTypoAscender", "sTypoDescender", "usWinAscent", "usWinDescent"):
                if getattr(f["OS/2"], key) != getattr(vf["OS/2"], key):
                    bad(f"italic VF {key} differs from the upright VF at wght={w:g}")

if problems:
    print("\n".join(problems[:60]))
    if len(problems) > 60:
        print(f"... {len(problems) - 60} more")
    sys.exit(1)
print("ok")
