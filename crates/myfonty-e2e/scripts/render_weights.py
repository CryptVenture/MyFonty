#!/usr/bin/env python3
"""Visual artefacts for a multi-weight family: stacked-weight sheets and outline overlays (no PIL).

usage:
  render_weights.py <family-dir> --out <dir> [--png] [--text "Hamburgefonstiv"] [--italic]
                    [--quality quality.json] [--pairs ST NO TU kl ...] [--weights 300 600 900]

Writes (SVG always, PNG with --png):
  <out>/words.svg      every weight stacked, shaped with HarfBuzz (kerning included), dashed guides at
                       the BASE weight's baseline / x-height / cap-height / ascender / descender: a
                       glyph that drifts off its guide is a geometry defect you can see
  <out>/alphabet.svg   the alphabet and digits of every weight stacked, same guides
  <out>/overlay.svg    one cell per glyph: lightest weight (blue), base (black), heaviest (red) as
                       outlines on the same origin; a vertical tick marks each weight's advance, so a
                       glyph that grows into its neighbour or collapses shows immediately
  <out>/pairs.svg      the tightest pairs of the heaviest weight (from --quality, or --pairs) at large size,
                       translucent fill: overlap is darker
  <out>/index.html     all of the above on one page

PNG conversion: headless Chrome (/Applications/Google Chrome.app, exact size) else `qlmanage -t` (square
thumbnail) else only SVG. fontTools + the `hb-shape` binary (optional; without it advances are unkerned).
"""
import argparse
import glob
import json
import math
import os
import re
import shutil
import subprocess
import sys

from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont

PALETTE = {"light": "#1f6fd6", "base": "#111111", "heavy": "#d6341f"}
GLYPH_RE = re.compile(r"(\d+)=(\d+)(?:@(-?\d+),(-?\d+))?\+(-?\d+)")


def hb_shape():
    return shutil.which("hb-shape") or ("/opt/homebrew/bin/hb-shape" if os.path.exists("/opt/homebrew/bin/hb-shape") else None)


def chrome():
    for p in ("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
              "/Applications/Chromium.app/Contents/MacOS/Chromium", shutil.which("google-chrome"),
              shutil.which("chromium"), shutil.which("chrome")):
        if p and os.path.exists(p):
            return p
    return None


def to_png(svg, w, h):
    png = svg[:-4] + ".png"
    c = chrome()
    if c:
        cp = subprocess.run([c, "--headless", "--disable-gpu", "--no-sandbox", "--hide-scrollbars",
                             f"--screenshot={png}", f"--window-size={int(w)},{int(h)}", "file://" + os.path.abspath(svg)],
                            capture_output=True, text=True, timeout=120)
        if os.path.exists(png):
            return png
    ql = shutil.which("qlmanage")
    if ql:
        out = os.path.dirname(os.path.abspath(svg))
        subprocess.run([ql, "-t", "-s", str(int(max(w, h))), "-o", out, svg], capture_output=True, timeout=120)
        if os.path.exists(svg + ".png"):
            os.replace(svg + ".png", png)
            return png
    return None


def load_family(folder, italic=False):
    """{weight: (path, TTFont)} for the static TTFs of one style."""
    out = {}
    files = sorted(glob.glob(os.path.join(folder, "*.ttf")))
    for p in files:
        if "-VF" in os.path.basename(p):
            continue
        f = TTFont(p)
        if "fvar" in f:
            continue
        it = bool(f["OS/2"].fsSelection & 1) or f["post"].italicAngle != 0
        if it != italic:
            continue
        out.setdefault(int(f["OS/2"].usWeightClass), (p, f))
    return out


def base_weight_of(folder, weights):
    try:
        info = json.load(open(os.path.join(folder, "myfonty.json")))
        b = int(info["axes"][0]["default"])
        if b in weights:
            return b
    except Exception:
        pass
    return min(weights, key=lambda w: abs(w - 400))


class Row:
    """A font plus the pieces needed to draw text with it."""

    def __init__(self, path, font):
        self.path, self.font = path, font
        self.gs = font.getGlyphSet()
        self.order = font.getGlyphOrder()
        self.cmap = font.getBestCmap() or {}
        self.upm = font["head"].unitsPerEm

    def shape(self, text):
        """[(glyph name, x, advance)] in font units."""
        exe = hb_shape()
        if exe:
            cp = subprocess.run([exe, self.path, text, "--no-glyph-names", "--direction=ltr"], capture_output=True, text=True)
            if cp.returncode == 0:
                out, pen = [], 0
                for m in GLYPH_RE.finditer(cp.stdout):
                    gid, _c, dx, _dy, adv = m.groups()
                    out.append((self.order[int(gid)], pen + (int(dx) if dx else 0), int(adv)))
                    pen += int(adv)
                return out
        out, pen = [], 0
        for ch in text:
            n = self.cmap.get(ord(ch))
            if n:
                adv = self.font["hmtx"].metrics[n][0]
                out.append((n, pen, adv))
                pen += adv
        return out

    def path_d(self, name, x, baseline, size):
        s = size / self.upm
        pen = SVGPathPen(self.gs, ntos=lambda v: ("%.1f" % v).rstrip("0").rstrip("."))
        self.gs[name].draw(TransformPen(pen, (s, 0, 0, -s, x * s, baseline)))
        return pen.getCommands()

    def bounds(self, name):
        bp = BoundsPen(self.gs)
        self.gs[name].draw(bp)
        return bp.bounds


def guides(row, size):
    """Heights of the base weight in px per `size` (baseline 0): x-height, cap, ascender, descender."""
    k = size / row.upm
    g = {}
    for key, chars, side in (("xh", "xz", 3), ("round-xh", "o", 3), ("cap", "HE", 3), ("asc", "l", 3), ("desc", "p", 1)):
        v = []
        for c in chars:
            n = row.cmap.get(ord(c))
            if n:
                b = row.bounds(n)
                if b:
                    v.append(b[side])
        if v:
            g[key] = sum(v) / len(v) * k
    return g


def svg_open(w, h):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" '
            f'font-family="Helvetica, Arial, sans-serif">\n<rect width="100%" height="100%" fill="#fff"/>\n')


def stack(rows, base_w, lines, size, width, label_w=150, fill="#111", pad=26):
    """Stacked rows: every weight, every line, guides from the base weight."""
    gd = guides(rows[base_w], size)
    line_h = size * 1.45
    h = pad + len(rows) * len(lines) * line_h + pad
    out = [svg_open(width, int(h))]
    y = pad
    for w in sorted(rows):
        for li, text in enumerate(lines):
            base = y + size * 1.0
            # guides
            for key, col in (("xh", "#2b9348"), ("round-xh", "#8bb174"), ("cap", "#d6341f"), ("asc", "#e09f3e"), ("desc", "#999")):
                if key in gd:
                    out.append(f'<line x1="{label_w - 8}" x2="{width - 10}" y1="{base - gd[key]:.1f}" y2="{base - gd[key]:.1f}" '
                               f'stroke="{col}" stroke-width="0.7" stroke-dasharray="4 3" opacity="0.8"/>')
            out.append(f'<line x1="{label_w - 8}" x2="{width - 10}" y1="{base:.1f}" y2="{base:.1f}" stroke="#444" stroke-width="0.8"/>')
            if li == 0:
                out.append(f'<text x="8" y="{base:.1f}" font-size="15" fill="#333">{w}{" (base)" if w == base_w else ""}</text>')
            r = rows[w]
            ds = []
            for name, x, adv in r.shape(text):
                ds.append(r.path_d(name, x, base, size).replace("M", f"M", 1))
            # translate by label_w via the x offset in each path: wrap in a group
            out.append(f'<g transform="translate({label_w},0)"><path d="{"".join(ds)}" fill="{fill}"/></g>')
            y += line_h
    out.append("</svg>\n")
    return "".join(out), width, int(h)


def overlay(rows, base_w, chars, cols=13, cell=190, size=150):
    ws = sorted(rows)
    lo, hi = ws[0], ws[-1]
    n = len(chars)
    rcount = math.ceil(n / cols)
    w, h = cols * cell, rcount * cell + 60
    out = [svg_open(w, h)]
    out.append(f'<text x="10" y="22" font-size="16">outline overlay on a shared origin: <tspan fill="{PALETTE["light"]}">{lo}</tspan>, '
               f'<tspan fill="{PALETTE["base"]}">{base_w} (base)</tspan>, <tspan fill="{PALETTE["heavy"]}">{hi}</tspan>; '
               f'ticks mark each advance</text>\n')
    for i, ch in enumerate(chars):
        cx, cy = (i % cols) * cell, (i // cols) * cell + 40
        ox, base = cx + 28, cy + size * 0.95
        out.append(f'<rect x="{cx + 2}" y="{cy + 2}" width="{cell - 4}" height="{cell - 4}" fill="none" stroke="#ddd"/>')
        out.append(f'<line x1="{cx + 2}" x2="{cx + cell - 2}" y1="{base:.1f}" y2="{base:.1f}" stroke="#aaa" stroke-width="0.6"/>')
        for wt, col in ((hi, PALETTE["heavy"]), (lo, PALETTE["light"]), (base_w, PALETTE["base"])):
            r = rows[wt]
            nm = r.cmap.get(ord(ch))
            if not nm:
                continue
            adv = r.font["hmtx"].metrics[nm][0] * size / r.upm
            out.append(f'<path d="{r.path_d(nm, 0, base, size)}" transform="translate({ox},0)" fill="{col}" fill-opacity="0.12" '
                       f'stroke="{col}" stroke-width="1.1"/>')
            out.append(f'<line x1="{ox + adv:.1f}" x2="{ox + adv:.1f}" y1="{base + 4:.1f}" y2="{base + 14:.1f}" stroke="{col}" stroke-width="2"/>')
        out.append(f'<text x="{cx + 6}" y="{cy + 18}" font-size="12" fill="#888">{ch}</text>')
    out.append("</svg>\n")
    return "".join(out), w, h


def pairs_sheet(rows, base_w, weights, pairs, size=170, width=1500):
    out_h = 40 + len(weights) * (size * 1.5)
    out = [svg_open(width, int(out_h))]
    out.append(f'<text x="10" y="24" font-size="16">tightest pairs; translucent fill, so overlap is darker</text>\n')
    y = 40
    for wt in weights:
        r = rows[wt]
        base = y + size
        out.append(f'<text x="8" y="{base:.1f}" font-size="15" fill="#333">{wt}</text>')
        x = 90
        for p in pairs:
            seq = r.shape(p)
            adv_total = 0
            paths = []
            for name, gx, adv in seq:
                paths.append(f'<path d="{r.path_d(name, gx, base, size)}" fill="#111" fill-opacity="0.5"/>')
                adv_total = gx + adv
            out.append(f'<g transform="translate({x},0)">{"".join(paths)}</g>')
            x += adv_total * size / r.upm + 40
            if x > width - 200:
                break
        y += size * 1.5
    out.append("</svg>\n")
    return "".join(out), width, int(out_h)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("family")
    ap.add_argument("--out", required=True)
    ap.add_argument("--png", action="store_true")
    ap.add_argument("--text", default="Hamburgefonstiv ST NO TU kl HHoo")
    ap.add_argument("--italic", action="store_true")
    ap.add_argument("--quality")
    ap.add_argument("--pairs", nargs="*")
    ap.add_argument("--weights", nargs="*", type=int)
    ap.add_argument("--chars", default="ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789")
    args = ap.parse_args(argv)
    fam = load_family(args.family, args.italic)
    if not fam:
        sys.exit("no static TTFs in " + args.family)
    if args.weights:
        fam = {w: v for w, v in fam.items() if w in args.weights}
    rows = {w: Row(p, f) for w, (p, f) in fam.items()}
    base_w = base_weight_of(args.family, rows)
    os.makedirs(args.out, exist_ok=True)
    made = []

    def emit(name, svg_wh):
        svg, w, h = svg_wh
        p = os.path.join(args.out, name + ".svg")
        open(p, "w", encoding="utf-8").write(svg)
        item = {"svg": p, "w": w, "h": h}
        if args.png:
            item["png"] = to_png(p, w, h)
        made.append(item)

    base_cmap = rows[base_w].cmap
    latin = sum(1 for c in "HOnxl" if ord(c) in base_cmap) == 5
    if latin:
        words, alpha = [args.text, "ABCDEFGHIJKLMNOPQRSTUVWXYZ"], ["abcdefghijklmnopqrstuvwxyz", "0123456789 &@?!"]
        chars = [c for c in args.chars if all(ord(c) in r.cmap for r in rows.values())]
    else:
        # no Latin: an even sample of what the font has (every weight has it)
        common = sorted(set.intersection(*[set(r.cmap) for r in rows.values()]))
        common = [cp for cp in common if cp > 0x20 and not 0x7F <= cp < 0xA0]
        step = max(1, len(common) // 52)
        chars = [chr(cp) for cp in common[::step][:52]]
        txt = "".join(chars)
        words, alpha = [txt[:13], txt[13:26]], [txt[26:39], txt[39:52]]
    emit("words", stack(rows, base_w, words, 66, 1700))
    emit("alphabet", stack(rows, base_w, alpha, 56, 1700))
    emit("overlay", overlay(rows, base_w, chars))
    pairs = args.pairs or []
    if not pairs and args.quality and os.path.exists(args.quality):
        q = json.load(open(args.quality))
        ser = q["series"].get("italic" if args.italic else "upright") or next(iter(q["series"].values()))
        hw = max(ser["weights"])
        pairs = [p[0] for p in (ser["metrics"].get(str(hw), {}).get("pair_worst") or [])][:7]
    if not pairs:
        pairs = ["ST", "NO", "TU", "kl", "oo", "HH", "nn", "AV"]
    wsel = sorted({min(rows), base_w, max(rows)})
    emit("pairs", pairs_sheet(rows, base_w, wsel, pairs))
    page = ["<!doctype html><meta charset=utf-8><title>weights</title><body style='font-family:sans-serif'>"]
    for m in made:
        src = os.path.basename(m.get("png") or m["svg"])
        page.append(f"<h3>{os.path.basename(m['svg'])}</h3><img src='{src}' style='max-width:100%'>")
    open(os.path.join(args.out, "index.html"), "w").write("\n".join(page))
    for m in made:
        print(m.get("png") or m["svg"])
    return 0


if __name__ == "__main__":
    sys.exit(main())
