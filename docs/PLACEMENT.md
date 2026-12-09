# Scaling, baseline placement and spacing

SVG glyphs from design tools are very often **exported with tight viewBoxes**
(each artboard cropped to its artwork). That discards the baseline: `g` and `a`
look like boxes of different heights. MyFonty recovers it with a documented
heuristic, or uses the SVG coordinate system directly when artboards are shared.

All values below are in **SVG user units** until the final scale step; the output is
integer **font units** (default `units_per_em = 1000`, y-up, baseline y = 0).

## 1. Modes (`metrics.vertical`, `metrics.horizontal`)

| Setting | `auto` (default) | Meaning |
|---|---|---|
| `vertical` | detects | If ≥ 80 % of glyphs share the same viewBox height ⇒ **`frame`**, else **`tight`** |
| `vertical = frame` | | y = `frame_baseline` (fraction of viewBox height from the top, default 0.8) is the baseline for every glyph |
| `vertical = tight` | | per-glyph baseline inferred (below) |
| `horizontal` | detects | If viewBox width ≈ ink width (±2 %) ⇒ **`ink`**, else **`frame`** |
| `horizontal = ink` | | advance = ink width + 2 × `side_bearing` |
| `horizontal = frame` | | advance = viewBox width (designer's sidebearings are kept) |

## 2. Scale

`scale = auto`: pick a reference height `H_ref` = median height of the flat capitals
present (`E F H I L T Z`) and set `scale = cap_height / H_ref` (`cap_height`
default 700 font units). Fallback when no capital exists: tallest glyph ⇒ 90 % of
`ascent`. `scale = <number>` uses font-units per SVG-unit directly. `frame` mode scales
viewBox height to `ascent + descent`.

## 3. Reference metrics (tight mode)

Measured from the set itself, with defaults if letters are missing:

* `cap`  = median height of `E F H I L T Z`
* `xh`   = median height of `x z v w u n r m` (flat-topped lowercase)
* `asc`  = median height of `l h k`
* `desc` = median of `h(p) − xh`, `h(q) − xh`, `h(g) − xh`, `h(y) − xh`
* `overshoot` = `max(0, (h(O) − cap) / 2)`

Defaults when missing: `xh = 0.74 cap`, `asc = 1.06 cap`, `desc = 0.3 cap`.

## 4. Vertical placement classes (tight mode)

Each glyph gets `bottom` = y of the ink's lowest point relative to the baseline.

| Class | Rule | Applies to |
|---|---|---|
| `Baseline` | `bottom = 0` | flat capitals, digits, non-descending lowercase, `. : ! ?` and unknown glyphs |
| `Round` | `bottom = −overshoot_for(h, ref)`, only if `0 < h − ref ≤ 12 % ref` | `O C G S U J Q? o c e s a 0 3 6 8 9` (`ref` = `cap` for capitals/digits, `xh` for lowercase) |
| `TopXHeight` | `bottom = xh − h` | `g p q y` |
| `TopSameAs(i)` | `bottom = h(i) − h` | `j` (aligned to `i`) |
| `TopCap` | `bottom = cap − h` | `Q` (tail), `' " ` ^ * ™ °` (marks hang from cap-height) |
| `Comma` | `bottom = w − h` (dot sits on baseline, tail below) | `,` |
| `SemiColon` | `bottom = h(:) − h(;)` | `;` |
| `Axis` | centre on axis: `bottom = axis − h/2`, `axis = 0.5·cap` (`+ = < > × ÷ ± ~ −`) or `0.55·xh` (`- – —`) | operators, dashes |
| `Underscore` | `bottom = −desc` | `_` |
| `Span` | centre on `(cap − desc)/2` | `( ) [ ] { } \| / \` |
| `CenterCap` | centre on `cap/2` | `@ © ®` |

Accented/decomposable characters (`é`, `ñ`, …) inherit the class of their NFD base
letter, with `Round` overshoot disabled (the accent changes the height).
Everything is overridable per glyph (`[glyphs."U+0067"] bottom = -24.5` in SVG
units, or `align = "top-xheight"`).

## 5. Spacing

`side_bearing` (default 5 % of the em, = 50 units) is added left and right of the ink
in `ink` mode. `space_width` defaults to 25 % em (or `width(i) + 2·sb` if present).
Per-glyph `advance` / `lsb` overrides exist. Kerning from files is not read in v1.

## 6. Output geometry

* Contours are flattened only for hit-testing; curves are preserved.
* Strokes are converted to fills (round/square/butt caps, joins honoured).
* Even-odd fills are re-oriented by nesting depth so non-zero fonts render
  identically; non-zero fills are normalised to TrueType (outer = clockwise) /
  PostScript (outer = counter-clockwise) winding.
* Cubic → quadratic for TrueType uses an error budget of 0.5 font unit
  (`tolerance` configurable); OTF keeps the cubics.
* Unsupported SVG features (text, raster images, filters, gradients — flat fill is
  taken from the first stop) yield `MF02x` warnings, never silent drops.
