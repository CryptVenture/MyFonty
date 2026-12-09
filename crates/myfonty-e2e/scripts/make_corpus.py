#!/usr/bin/env python3
"""Export real system fonts (and procedural fonts) to folders of `U+XXXX.svg` glyphs, build every
folder with MyFonty and (optionally) run the weight-quality harness over the results.

usage:
  make_corpus.py --out DIR                    # write the SVG folders (DIR/svg/<name>/U+XXXX.svg)
  make_corpus.py --out DIR --list             # list the corpus entries
  make_corpus.py --out DIR --only grotesque script   # a subset (substring match on the name)
  make_corpus.py --out DIR --build BIN        # also build each folder with the myfonty binary BIN
                                              #   -> DIR/fonts/<name>/ (static TTF/OTF/WOFF/WOFF2 + VF)
  make_corpus.py --out DIR --build BIN --quality   # ... and run weight_quality.py on every family
                                              #   -> DIR/quality/<name>.json, DIR/quality-summary.json
  make_corpus.py --out DIR --build BIN --webventures /path/to/WebVentures   # add that folder (copied)

Artboard (docs/PLACEMENT.md, "frame" mode): every glyph is a 1000-unit-tall SVG, the baseline sits
800 units below the top, the width is the ink width, so MyFonty infers the spacing itself. Glyphs
are exported at the font's own proportions (1 em = 1000 units); a font whose ink would leave the
artboard (Zapfino) is scaled down uniformly.

The SVGs are derived from third-party fonts: they are written to the folder you give (use a scratch
directory) and must NEVER be committed. Only this script is part of the repository.
"""
import argparse
import json
import logging
import math
import os
import shutil
import subprocess
import sys
import time

from fontTools.pens.basePen import BasePen
from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTCollection, TTFont

logging.getLogger("fontTools").setLevel(logging.CRITICAL)

SYS = ["/System/Library/Fonts", "/System/Library/Fonts/Supplemental", "/Library/Fonts",
       os.path.expanduser("~/Library/Fonts")]

# ---------------------------------------------------------------------------------------------
# character sets
# ---------------------------------------------------------------------------------------------
ASCII = [chr(c) for c in range(0x21, 0x7F)]
LATIN_EXTRA = list("éèêëàâäçñöüßøåæœÉÀÇÑÖÜ€£¥©®™°•–—“”‘’…")
LATIN = ASCII + LATIN_EXTRA
LATIN_MIN = [chr(c) for c in range(0x30, 0x3A)] + [chr(c) for c in range(0x41, 0x5B)] + \
    [chr(c) for c in range(0x61, 0x7B)] + list(".,;:!?-'()&@")
GREEK = [chr(c) for c in list(range(0x391, 0x3AA)) + list(range(0x3B1, 0x3CA)) if c != 0x3A2]
CYRILLIC = [chr(c) for c in list(range(0x410, 0x450)) + [0x401, 0x451]]
ARABIC = [chr(c) for c in list(range(0x627, 0x63B)) + list(range(0x641, 0x64B)) + list(range(0x660, 0x66A))]
HEBREW = [chr(c) for c in range(0x5D0, 0x5EB)]
DEVANAGARI = [chr(c) for c in list(range(0x905, 0x93A)) + list(range(0x93E, 0x94D)) + list(range(0x966, 0x970))]
THAI = [chr(c) for c in list(range(0xE01, 0xE3B)) + list(range(0xE40, 0xE4F)) + list(range(0xE50, 0xE5A))]
KANA = [chr(c) for c in list(range(0x3041, 0x3094)) + list(range(0x30A1, 0x30F7))]
KANJI = list("日一国会人年大十二本中長出三同時政事自行社見月分議後前民生連五発間対上部東者党地合市業内相方四定今回新場金員九入選立開手米力学問高代明実円関決子動京全目表戦経通外最言氏現理調体化田当八六約主題下首意法不来作性的要用制治度務強気小七成期公持野協取都和統以機平総加山思家話世受区領多県続進正安設保改数記院女初北講物身工運票確物活海空気天川水火木土石花草林森鳥魚犬猫車駅店町村道門窓雨雪風雲星光音色赤青白黒")
HANGUL = list("가각간갈감강개거건걸검게경계고곡골곳공과관광구국군궁귀규그극근글금기길김나난날남내냉너널네녀년노논농높누눈뉴느는늘능니다단달담당대더덕도독돌동두둘뒤드든들등디따때또라락란람랑래러런럼렇레려력련로록론루류르른름리린림마막만말맛망매머먹메며면명모목몸무문물미민밀바박반발방배백번벌범법벽변별병보복본봉부북분불비빛사산살삼상새색생서석선설성세소속손솔수숙순술쉬스슬습승시식신실심십아악안알암압앞애야약양어언얼엄업에여역연열염영예오옥온올옷와완왕외요용우운울움원월위유육은을음응의이인일임입자작잔잠장재저적전절점정제조족존종좋주죽준중즐지직진질집차찰참창채처천철첫청체초촌총최추축출춤충취치칠침카")
PUNCT_DIGITS = [chr(c) for c in range(0x30, 0x3A)] + list(".,;:!?-()")


def uniq(seq):
    seen = set()
    out = []
    for c in seq:
        if c not in seen:
            seen.add(c)
            out.append(c)
    return out


# ---------------------------------------------------------------------------------------------
# font lookup
# ---------------------------------------------------------------------------------------------
_INDEX = None


def font_index():
    """{postscript name: (path, index)} over the system font folders (built once)."""
    global _INDEX
    if _INDEX is None:
        _INDEX = {}
        for d in SYS:
            if not os.path.isdir(d):
                continue
            for fn in sorted(os.listdir(d)):
                p = os.path.join(d, fn)
                try:
                    if fn.lower().endswith(".ttc"):
                        fonts = TTCollection(p, lazy=True).fonts
                    elif fn.lower().endswith((".ttf", ".otf")):
                        fonts = [TTFont(p, lazy=True)]
                    else:
                        continue
                    for i, f in enumerate(fonts):
                        ps = f["name"].getDebugName(6)
                        if ps and ps not in _INDEX:
                            _INDEX[ps] = (p, i)
                except Exception:
                    continue
    return _INDEX


def cmap_of(font):
    """Best Unicode cmap, else the symbol cmap (Webdings, Wingdings: U+F0xx), else {}."""
    c = font.getBestCmap()
    if c:
        return c
    out = {}
    for t in font["cmap"].tables:
        out.update(t.cmap)
    return out


def open_font(ps):
    idx = font_index().get(ps)
    if not idx:
        return None
    p, i = idx
    return TTFont(p, fontNumber=i) if p.lower().endswith(".ttc") else TTFont(p)


# ---------------------------------------------------------------------------------------------
# export
# ---------------------------------------------------------------------------------------------
class SVGGlyphs:
    """Collects (codepoint -> (path d in artboard coordinates, ink width))."""

    def __init__(self):
        self.glyphs = {}
        self.k = 1.0


def export_font(font, chars, outdir, limit=400):
    """Write `U+XXXX.svg` for every char of `chars` the font has; returns the number written."""
    cmap = cmap_of(font)
    gs = font.getGlyphSet()
    upm = font["head"].unitsPerEm
    chosen = []
    for ch in chars:
        name = cmap.get(ord(ch))
        if not name:
            continue
        bp = BoundsPen(gs)
        gs[name].draw(bp)
        if bp.bounds is None:
            continue
        chosen.append((ch, name, bp.bounds))
        if len(chosen) >= limit:
            break
    if not chosen:
        return 0
    s = 1000.0 / upm
    # scale down uniformly if the ink leaves the 1000-unit artboard (baseline at 800)
    ymax = max(b[3] for _, _, b in chosen) * s
    ymin = min(b[1] for _, _, b in chosen) * s
    k = 1.0
    if ymax > 790:
        k = min(k, 790 / ymax)
    if ymin < -190:
        k = min(k, 190 / -ymin)
    s *= k
    os.makedirs(outdir, exist_ok=True)
    for ch, name, b in chosen:
        w = (b[2] - b[0]) * s
        pen = SVGPathPen(gs, ntos=lambda v: ("%.2f" % v).rstrip("0").rstrip("."))
        # font (x, y) -> artboard ((x - xmin) * s, 800 - y * s)
        tp = TransformPen(pen, (s, 0, 0, -s, -b[0] * s, 800))
        gs[name].draw(tp)
        write_svg(outdir, ord(ch), w, pen.getCommands())
    return len(chosen)


def write_svg(outdir, cp, width, d):
    width = max(width, 1.0)
    svg = (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width:.2f} 1000" width="{width:.2f}" '
           f'height="1000"><path d="{d}"/></svg>\n')
    with open(os.path.join(outdir, f"U+{cp:04X}.svg"), "w", encoding="utf-8") as f:
        f.write(svg)


class Flatten(BasePen):
    """Polyline contours from a glyph (curves cut into `n` straight pieces)."""

    def __init__(self, gs, n):
        super().__init__(gs)
        self.n = n
        self.contours = []
        self.cur = None

    def _moveTo(self, p):
        self.cur = [p]

    def _lineTo(self, p):
        self.cur.append(p)

    def _curveToOne(self, a, b, c):
        p0 = self._getCurrentPoint()
        for i in range(1, self.n + 1):
            t = i / self.n
            u = 1 - t
            self.cur.append((u**3 * p0[0] + 3 * u * u * t * a[0] + 3 * u * t * t * b[0] + t**3 * c[0],
                             u**3 * p0[1] + 3 * u * u * t * a[1] + 3 * u * t * t * b[1] + t**3 * c[1]))

    def _qCurveToOne(self, a, b):
        p0 = self._getCurrentPoint()
        for i in range(1, self.n + 1):
            t = i / self.n
            u = 1 - t
            self.cur.append((u * u * p0[0] + 2 * u * t * a[0] + t * t * b[0],
                             u * u * p0[1] + 2 * u * t * a[1] + t * t * b[1]))

    def _closePath(self):
        if self.cur:
            self.contours.append(self.cur)
        self.cur = None

    def _endPath(self):
        self._closePath()


def poly_d(contours, tf):
    parts = []
    for c in contours:
        pts = [tf(x, y) for x, y in c]
        parts.append("M" + " L".join(f"{x:.2f} {y:.2f}" for x, y in pts) + "Z")
    return "".join(parts)


def export_derived(font, chars, outdir, mode, limit=400):
    """Procedural re-drawings of a real font: 'blackletter' (faceted, angular), 'pixel' (5x7 blocks)."""
    cmap = cmap_of(font)
    gs = font.getGlyphSet()
    upm = font["head"].unitsPerEm
    s = 1000.0 / upm
    os.makedirs(outdir, exist_ok=True)
    n = 0
    for ch in chars:
        name = cmap.get(ord(ch))
        if not name:
            continue
        if mode == "blackletter":
            fl = Flatten(gs, 2)
            gs[name].draw(fl)
            if not fl.contours:
                continue
            xs = [x for c in fl.contours for x, _ in c]
            x0, x1 = min(xs), max(xs)
            # a broad-nib look: shear every vertex in x by a function of y (quill angle) and
            # chamfer by dropping the intermediate points of the flattened curves
            allx = [(x - x0) * s + 0.18 * (y * s) for c in fl.contours for x, y in c]
            mn = min(allx)
            d = poly_d(fl.contours, lambda x, y: (((x - x0) * s + 0.18 * (y * s)) - mn, 800 - y * s))
            w = max(allx) - mn
            write_svg(outdir, ord(ch), w, d)
        else:  # pixel
            cell = 100.0
            fl = Flatten(gs, 12)
            gs[name].draw(fl)
            if not fl.contours:
                continue
            bp = BoundsPen(gs)
            gs[name].draw(bp)
            b = bp.bounds
            cols = max(1, round((b[2] - b[0]) * s / cell))
            rows_lo = math.floor(b[1] * s / cell + 0.2)
            rows_hi = math.ceil(b[3] * s / cell - 0.2)
            # coverage sampling at each cell centre
            def inside(px, py):
                wn = 0
                for c in fl.contours:
                    for i in range(len(c)):
                        (ax, ay), (bx, by) = c[i], c[(i + 1) % len(c)]
                        if (ay <= py) != (by <= py):
                            t = (py - ay) / (by - ay)
                            if ax + t * (bx - ax) > px:
                                wn += 1 if by > ay else -1
                return wn != 0

            cells = []
            for r in range(rows_lo, rows_hi):
                for cidx in range(cols):
                    px = b[0] + (cidx + 0.5) * (b[2] - b[0]) / cols
                    py = (r + 0.5) * cell / s
                    if inside(px, py):
                        cells.append((cidx, r))
            if not cells:
                continue
            d = "".join(f"M{c * cell:.0f} {800 - (r + 1) * cell:.0f}h{cell:.0f}v{cell:.0f}h-{cell:.0f}Z" for c, r in cells)
            write_svg(outdir, ord(ch), cols * cell, d)
        n += 1
        if n >= limit:
            break
    return n


def export_emoji(outdir):
    """Filled emoji-like shapes: face, heart, star, sun, flower, drop, moon, cloud, flag, diamond..."""
    os.makedirs(outdir, exist_ok=True)

    def circle(cx, cy, r, cw=True):
        k = 0.5523 * r
        pts = [(cx + r, cy), (cx, cy + r), (cx - r, cy), (cx, cy - r)]
        if cw:
            return (f"M{cx + r:.1f} {cy:.1f}C{cx + r:.1f} {cy + k:.1f} {cx + k:.1f} {cy + r:.1f} {cx:.1f} {cy + r:.1f}"
                    f"C{cx - k:.1f} {cy + r:.1f} {cx - r:.1f} {cy + k:.1f} {cx - r:.1f} {cy:.1f}"
                    f"C{cx - r:.1f} {cy - k:.1f} {cx - k:.1f} {cy - r:.1f} {cx:.1f} {cy - r:.1f}"
                    f"C{cx + k:.1f} {cy - r:.1f} {cx + r:.1f} {cy - k:.1f} {cx + r:.1f} {cy:.1f}Z")
        return (f"M{cx + r:.1f} {cy:.1f}C{cx + r:.1f} {cy - k:.1f} {cx + k:.1f} {cy - r:.1f} {cx:.1f} {cy - r:.1f}"
                f"C{cx - k:.1f} {cy - r:.1f} {cx - r:.1f} {cy - k:.1f} {cx - r:.1f} {cy:.1f}"
                f"C{cx - r:.1f} {cy + k:.1f} {cx - k:.1f} {cy + r:.1f} {cx:.1f} {cy + r:.1f}"
                f"C{cx + k:.1f} {cy + r:.1f} {cx + r:.1f} {cy + k:.1f} {cx + r:.1f} {cy:.1f}Z")

    def star(cx, cy, ro, ri, n=5):
        pts = []
        for i in range(2 * n):
            a = -math.pi / 2 + i * math.pi / n
            r = ro if i % 2 == 0 else ri
            pts.append((cx + r * math.cos(a), cy + r * math.sin(a)))
        return "M" + "L".join(f"{x:.1f} {y:.1f}" for x, y in pts) + "Z"

    glyphs = {}
    # smiley: disc with two eyes and a smile cut out (opposite winding)
    glyphs[0x1F600] = circle(350, 450, 330) + circle(240, 560, 45, False) + circle(460, 560, 45, False) + \
        "M170 340Q350 200 530 340Q350 260 170 340Z"
    glyphs[0x2764] = "M350 120C350 120 40 330 40 540C40 680 140 760 240 760C300 760 340 730 350 690C360 730 400 760 460 760C560 760 660 680 660 540C660 330 350 120 350 120Z"
    glyphs[0x2605] = star(350, 440, 340, 140)
    glyphs[0x2600] = circle(350, 450, 150) + "".join(
        f"M{350 + 200 * math.cos(a):.1f} {450 + 200 * math.sin(a):.1f}L{350 + 330 * math.cos(a - 0.12):.1f} "
        f"{450 + 330 * math.sin(a - 0.12):.1f}L{350 + 330 * math.cos(a + 0.12):.1f} {450 + 330 * math.sin(a + 0.12):.1f}Z"
        for a in [i * math.pi / 4 for i in range(8)])
    glyphs[0x1F33C] = "".join(circle(350 + 170 * math.cos(a), 450 + 170 * math.sin(a), 120)
                              for a in [i * 2 * math.pi / 6 for i in range(6)]) + circle(350, 450, 70, False)
    glyphs[0x1F4A7] = "M350 90C350 90 130 400 130 560C130 690 230 790 350 790C470 790 570 690 570 560C570 400 350 90 350 90Z"
    glyphs[0x1F319] = circle(350, 450, 320) + circle(470, 520, 270, False)
    glyphs[0x2601] = circle(230, 500, 150) + circle(380, 560, 190) + circle(520, 500, 130) + "M130 380H620V500H130Z"
    glyphs[0x2666] = "M350 100L620 450L350 800L80 450Z"
    glyphs[0x1F3C1] = "M80 80H130V800H80Z" + "M130 120H600V480H130Z" + "".join(
        f"M{130 + c * 94:.0f} {120 + r * 90:.0f}h94v90h-94Z" for r in range(4) for c in range(5) if (r + c) % 2 == 0)
    glyphs[0x1F512] = "M120 380H580V780H120Z" + "M220 380V280Q220 130 350 130Q480 130 480 280V380H430V280Q430 190 350 190Q270 190 270 280V380Z"
    glyphs[0x2709] = "M60 200H640V700H60Z" + "M60 200L350 480L640 200Z"
    glyphs[0x2B50] = star(350, 440, 330, 170, 5)
    glyphs[0x1F355] = "M350 780L90 220Q350 100 610 220Z" + circle(300, 330, 35, False) + circle(400, 400, 35, False) + circle(330, 520, 35, False)
    glyphs[0x1F697] = "M60 520L140 340H520L620 520V640H60Z" + circle(180, 660, 80) + circle(500, 660, 80)
    glyphs[0x1F3E0] = "M350 100L640 400H560V760H140V400H60Z"
    glyphs[0x1F333] = circle(350, 330, 280) + "M300 560H400V790H300Z"
    glyphs[0x1F40C] = circle(300, 450, 230) + "M300 220Q80 220 80 450Q80 640 250 650" + "M40 700H640V780H40Z"
    n = 0
    for cp, d in glyphs.items():
        write_svg(outdir, cp, 700, d)
        n += 1
    return n


# ---------------------------------------------------------------------------------------------
# the corpus
# ---------------------------------------------------------------------------------------------
# (name, kind, spec). kind: "font" (postscript name, chars) or special procedural entries.
def cjk_chars():
    return uniq(KANA + KANJI)[:300]


CORPUS = [
    # grotesque / neo-grotesque
    ("grotesque-helvetica", "font", ("HelveticaNeue", LATIN)),
    ("grotesque-arial", "font", ("ArialMT", LATIN)),
    ("grotesque-sf", "font", (".SFNS-Regular", LATIN)),
    # geometric / rounded
    ("geometric-futura", "font", ("Futura-Medium", LATIN)),
    ("geometric-avenir", "font", ("AvenirNext-Regular", LATIN)),
    ("geometric-montserrat", "file", ("Montserrat-Regular.ttf", LATIN)),
    ("rounded-arial", "font", ("ArialRoundedMTBold", LATIN)),
    ("rounded-sf", "font", (".SFNSRounded-Regular", LATIN)),
    # humanist
    ("humanist-gillsans", "font", ("GillSans", LATIN)),
    ("humanist-optima", "font", ("Optima-Regular", LATIN)),
    ("humanist-seravek", "font", ("Seravek", LATIN)),
    ("humanist-trebuchet", "font", ("TrebuchetMS", LATIN)),
    # Didone / transitional / old-style
    ("didone-bodoni", "font", ("BodoniSvtyTwoITCTT-Book", LATIN)),
    ("didone-didot", "font", ("Didot", LATIN)),
    ("oldstyle-baskerville", "font", ("Baskerville", LATIN)),
    ("oldstyle-palatino", "font", ("Palatino-Roman", LATIN)),
    ("oldstyle-hoefler", "font", ("HoeflerText-Regular", LATIN)),
    ("serif-georgia", "font", ("Georgia", LATIN)),
    ("serif-times", "font", ("TimesNewRomanPSMT", LATIN)),
    # slab
    ("slab-rockwell", "font", ("Rockwell-Regular", LATIN)),
    ("slab-typewriter", "font", ("AmericanTypewriter", LATIN)),
    ("slab-clarendon", "font", ("Superclarendon-Regular", LATIN)),
    # monospace
    ("mono-menlo", "font", ("Menlo-Regular", LATIN)),
    ("mono-courier", "font", ("CourierNewPSMT", LATIN)),
    # script
    ("script-zapfino", "font", ("Zapfino", LATIN)),
    ("script-snell", "font", ("SnellRoundhand", LATIN)),
    ("script-brush", "font", ("BrushScriptMT", LATIN)),
    ("script-chancery", "font", ("Apple-Chancery", LATIN)),
    ("script-bradley", "font", ("BradleyHandITCTT-Bold", LATIN)),
    # display / heavy
    ("display-impact", "font", ("Impact", LATIN)),
    ("display-arialblack", "font", ("Arial-Black", LATIN)),
    ("display-hoeflerblack", "font", ("HoeflerText-Black", LATIN)),
    # decorative / stencil-like
    ("deco-copperplate", "font", ("Copperplate", LATIN)),
    ("deco-papyrus", "font", ("Papyrus", LATIN)),
    ("deco-chalkduster", "font", ("Chalkduster", LATIN)),
    ("deco-markerfelt", "font", ("MarkerFelt-Thin", LATIN)),
    ("deco-herculanum", "font", ("Herculanum", LATIN)),
    ("deco-luminari", "font", ("Luminari-Regular", LATIN)),
    ("deco-phosphate", "font", ("Phosphate-Inline", LATIN)),
    ("deco-trattatello", "font", ("Trattatello", LATIN)),
    # dingbats / icons
    ("icons-zapfdingbats", "font", ("ZapfDingbatsITC", None)),
    ("icons-applesymbols", "font", ("AppleSymbols", None)),
    ("icons-webdings", "font", ("Webdings", None)),
    ("icons-wingdings", "font", ("Wingdings-Regular", None)),
    # non-Latin
    ("greekcyr-arial", "font", ("ArialMT", GREEK + CYRILLIC)),
    ("greekcyr-times", "font", ("TimesNewRomanPSMT", GREEK + CYRILLIC)),
    ("arabic-geeza", "font", ("GeezaPro", ARABIC)),
    ("arabic-albayan", "font", ("AlBayan", ARABIC)),
    ("hebrew-arial", "font", ("ArialHebrew", HEBREW)),
    ("devanagari-kohinoor", "font", ("KohinoorDevanagari-Regular", DEVANAGARI)),
    ("thai-thonburi", "font", ("Thonburi", THAI + PUNCT_DIGITS)),
    ("cjk-hiragino", "font", ("HiraginoSans-W3", cjk_chars())),
    ("hangul-sdgothic", "font", ("AppleSDGothicNeo-Regular", HANGUL)),
    # procedural
    ("pixel-5x7", "pixel", ("Menlo-Bold", LATIN_MIN)),
    ("blackletter-faceted", "blackletter", ("Baskerville-Bold", LATIN_MIN)),
    ("emoji-shapes", "emoji", None),
]


def find_file(name):
    for d in SYS:
        p = os.path.join(d, name)
        if os.path.exists(p):
            return TTFont(p)
    return None


def build_entry(name, kind, spec, outdir):
    d = os.path.join(outdir, name)
    shutil.rmtree(d, ignore_errors=True)
    if kind == "emoji":
        return export_emoji(d)
    ps, chars = spec
    font = find_file(ps) if kind == "file" else open_font(ps)
    if font is None:
        return -1
    if chars is None:  # symbol fonts: every mapped glyph with ink, up to 300
        cmap = cmap_of(font)
        chars = [chr(c) for c in sorted(cmap) if c > 0x20 and not 0x7F <= c < 0xA0]
        chars = chars[:2000]
        out = export_font(font, chars, d, limit=300)
        return out
    if kind in ("font", "file"):
        return export_font(font, chars, d, limit=400)
    return export_derived(font, chars, d, kind, limit=400)


def run(cmd, cwd=None, timeout=600):
    t = time.time()
    try:
        cp = subprocess.run(cmd, capture_output=True, text=True, cwd=cwd, timeout=timeout)
        return cp.returncode, cp.stdout, cp.stderr, time.time() - t
    except subprocess.TimeoutExpired:
        return 124, "", "timeout", time.time() - t


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", required=True)
    ap.add_argument("--only", nargs="*")
    ap.add_argument("--list", action="store_true")
    ap.add_argument("--build", metavar="BIN")
    ap.add_argument("--italic", action="store_true", help="also pass --make-italic")
    ap.add_argument("--quality", action="store_true")
    ap.add_argument("--webventures", metavar="DIR", help="copy this folder in as an extra entry")
    ap.add_argument("--no-export", action="store_true", help="reuse the SVG folders already in --out/svg")
    ap.add_argument("--tag", default="", help="suffix for fonts/quality folders (compare runs)")
    args = ap.parse_args()

    entries = [e for e in CORPUS if not args.only or any(o in e[0] for o in args.only)]
    if args.list:
        for n, k, s in entries:
            print(n, k, s[0] if s else "")
        return 0
    svg_root = os.path.join(args.out, "svg")
    os.makedirs(svg_root, exist_ok=True)
    summary = []
    if args.webventures:
        wv = os.path.join(svg_root, "webventures")
        if not args.no_export:
            shutil.rmtree(wv, ignore_errors=True)
            shutil.copytree(args.webventures, wv)
        entries = list(entries) + [("webventures", "copied", None)]
    for name, kind, spec in entries:
        if kind == "copied":
            n = len([f for f in os.listdir(os.path.join(svg_root, name)) if f.endswith(".svg")])
        elif args.no_export:
            p = os.path.join(svg_root, name)
            n = len(os.listdir(p)) if os.path.isdir(p) else -1
        else:
            n = build_entry(name, kind, spec, svg_root)
        rec = {"name": name, "glyphs": n}
        if n <= 0:
            rec["status"] = "missing font" if n < 0 else "no glyphs"
            summary.append(rec)
            print(f"{name:26s} {rec['status']}")
            continue
        print(f"{name:26s} {n:4d} glyphs", end="")
        if args.build:
            fonts = os.path.join(args.out, "fonts" + args.tag, name)
            shutil.rmtree(fonts, ignore_errors=True)
            cmd = [args.build, "build", os.path.join(svg_root, name), "--out", fonts, "--family", "Q" + name.replace("-", "")[:20],
                   "--auto-weights", "--detect-weight", "-v"]
            if args.italic:
                cmd.append("--make-italic")
            rc, so, se, dt = run(cmd)
            plan = [ln.strip()[:240] for ln in ((so or "") + "\n" + (se or "")).splitlines()
                    if "MF078" in ln or "MF079" in ln or "MF074" in ln or "MF075" in ln]
            rec.update({"build_rc": rc, "build_s": round(dt, 1), "planner": plan,
                        "build_err": "" if rc == 0 else (se or "").strip()[-400:]})
            ttfs = sorted(f for f in os.listdir(fonts)) if os.path.isdir(fonts) else []
            rec["files"] = len(ttfs)
            print(f"  build rc={rc} {dt:.1f}s files={len(ttfs)}", end="")
            if rc == 0 and args.quality:
                here = os.path.dirname(os.path.abspath(__file__))
                qdir = os.path.join(args.out, "quality" + args.tag)
                os.makedirs(qdir, exist_ok=True)
                qj = os.path.join(qdir, name + ".json")
                rc2, so2, se2, dt2 = run([sys.executable, os.path.join(here, "weight_quality.py"), fonts, "--json", qj,
                                          "--report", os.path.join(qdir, name + ".txt"), "--quiet", "--label", name], timeout=1800)
                rec.update({"quality_rc": rc2, "quality_s": round(dt2, 1)})
                if rc2 == 0 and os.path.exists(qj):
                    q = json.load(open(qj))
                    rec["verdict"] = q["summary"]["verdict"]
                    rec["counts"] = {k: q["summary"][k] for k in ("pass", "WARN", "FAIL")}
                else:
                    rec["quality_err"] = (se2 or "")[-400:]
                print(f"  quality {rec.get('verdict', 'ERROR')} ({dt2:.0f}s)", end="")
        print()
        summary.append(rec)
    with open(os.path.join(args.out, f"corpus-summary{args.tag}.json"), "w") as f:
        json.dump(summary, f, indent=1)
    return 0


if __name__ == "__main__":
    sys.exit(main())
