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
| `vertical` | detects | If ≥ 80 % of glyphs share the same viewBox height (±0.5 %) ⇒ **`frame`**, else **`tight`** |
| `vertical = frame` | | y = `frame_baseline` (fraction of viewBox height from the top, default 0.8) is the baseline for every glyph |
| `vertical = tight` | | per-glyph baseline inferred (below) |
| `horizontal` | detects | If viewBox width ≈ ink width (±2 %) for more than half of the glyphs ⇒ **`ink`**, else **`frame`** |
| `horizontal = ink` | | advance = ink width + 2 × `side_bearing` |
| `horizontal = frame` | | advance = viewBox width (designer's sidebearings are kept) |

The decision is made once for the whole set and reported as an `MF030` info diagnostic
(modes, why, scale, reference metrics). A per-glyph `bottom` or `align` override forces
`tight` placement for that glyph even in a `frame` set. Coordinates are SVG user units
(viewBox units), regardless of `width`/`height` attributes.

## 2. Scale

`scale = auto`: pick a reference height `H_ref` = median height of the flat capitals
present (`E F H I L T Z`) and set `scale = cap_height / H_ref` (`cap_height`
default 700 font units). Fallback when no capital exists: tallest glyph ⇒ 90 % of
`ascent`. `scale = <number>` uses font-units per SVG-unit directly. `frame` mode scales
the (modal) viewBox height to `ascent + descent`. The per-glyph `scale` override multiplies the
global scale for that glyph only; reference metrics are unaffected.

## 3. Reference metrics (tight mode)

Measured from the set itself, with defaults if letters are missing:

* `cap`  = median height of `E F H I L T Z`
* `xh`   = median height of `x z v w u n r m` (flat-topped lowercase)
* `asc`  = median height of `l h k`
* `desc` = median of `h(p) − xh`, `h(q) − xh`, `h(g) − xh`, `h(y) − xh`
* `overshoot` = `max(0, (h(O) − cap) / 2)`

Defaults when missing: `xh = 0.74 cap`, `asc = 1.06 cap`, `desc = 0.3 cap`; if no capital is
present `cap` is the configured `cap_height`. Defaulted metrics are listed in an `MF031` info
diagnostic. `FontMetrics.cap_height` / `x_height` are measured from the *placed* glyphs
(median top of `E F H I L T Z` / `x z v w u n r m`), with the reference value as fallback.

## 4. Vertical placement classes (tight mode)

Each glyph gets `bottom` = y of the ink's lowest point relative to the baseline
(negative = below the baseline). `h` is the glyph's ink height, `w` its ink width, all in font
units after scaling. The class table lives in one place (`CLASS_TABLE` in
`crates/myfonty-import/src/placement.rs`); characters that are not listed are `Baseline`.

| Class (`align` name) | Rule | Applies to |
|---|---|---|
| `baseline` | `bottom = 0` | flat capitals, digits, non-descending lowercase, `. : ! ?` and unknown glyphs |
| `round-cap` / `round-xheight` | `bottom = −(h − ref)/2` (round at both ends), only if `0 < h − ref ≤ 12 % ref` (`ref` = `cap` / `xh`), else baseline | `O C G S 0 3 6 8 9` / `o c e a s` |
| `round-cap-bottom` / `round-xheight-bottom` / `round-ascender-bottom` | `bottom = −(h − ref)` (flat top, round bottom), same 12 % gate | `U J` / `u` / `b d` |
| `top-xheight` | `bottom = xh − h` | `g p q y` |
| `top-same-as-i` (`top-same-as:<char>` for any glyph) | `bottom = top(i) − h`; `top(i)` falls back to `asc` | `j` |
| `semicolon` | `bottom = top(:) − h`; falls back to `xh` | `;` |
| `top-cap` | `bottom = cap − h` | `Q ' " ` ^ * ™ ° ‘ ’ “ ” ¹ ² ³ ª º` |
| `comma` | `bottom = w − h` (dot sits on baseline, tail below) | `, ‚ „` |
| `axis` | centre on `0.5·cap`: `bottom = 0.5·cap − h/2` | `+ = < > × ÷ ± ~ −` |
| `dash` | centre on `0.55·xh` | `- – —` |
| `underscore` | `bottom = −desc` | `_` |
| `span` | centre on `(cap − desc)/2` | `( ) [ ] { } \| / \` |
| `center-cap` | centre on `cap/2` | `@ © ® $ §` |

Accented/decomposable characters (`é`, `ñ`, …) inherit the class of their NFD base
letter, with `Round` overshoot disabled (the accent changes the height). Letters with marks
below the baseline (`ç`, `ą`, …) or descender letters with accents (`ý`, `ğ`) can be fixed with
a `bottom` override. Alternates (`a.alt`) use their base letter's class.
Everything is overridable per glyph: `[glyphs."U+0067"] bottom = -24.5` (SVG units, negative =
below the baseline, scaled by the global scale) or `align = "top-xheight"` (any `align` name above;
unknown names give an `MF032` warning and fall back to automatic).

## 5. Spacing

`side_bearing` (default 5 % of the em, = 50 units) is added left and right of the ink
in `ink` mode. `space_width` defaults to 25 % em; `nbspace` copies the space advance.
A per-glyph `advance` override centres the ink in `ink` mode and keeps the designer's bearing in
`frame` mode. Advances are rounded to integer font units (clamped to 0..=65535, `MF033`).
Kerning from files is not read in v1.

## 6. Output geometry

* Contours are flattened only for hit-testing; curves are preserved. Degenerate (zero-area)
  contours, zero-length segments and duplicated closing points are removed. Coordinates are rounded
  to 0.001 SVG units while parsing and to 0.01 font units on output.
* Strokes are converted to fills (round/square/butt caps, joins honoured).
* Even-odd fills are re-oriented by nesting depth so non-zero fonts render
  identically; non-zero fills are normalised so outer contours are **clockwise in y-up font
  space** (TrueType convention; the CFF/PostScript writer must reverse them). Each SVG path
  is normalised separately, then all paths of a glyph are concatenated.
* Cubic → quadratic for TrueType uses an error budget of 0.5 font unit
  (`tolerance` configurable); OTF keeps the cubics.
* Unsupported SVG features never disappear silently: gradient/pattern fills become flat fills
  (`MF021`); `<text>`, raster `<image>`, filters, clip paths and masks are ignored with an `MF022`
  warning (convert text to outlines in your editor); `display:none`, fully transparent or
  `fill="none"` content is skipped with an `MF023` info; unparsable files give `MF020` (error,
  only that file is dropped).

## 7. Diagnostic codes (geometry stage)

| Code | Severity | Meaning |
|---|---|---|
| `MF020` | error | SVG unreadable/unparsable; that file is skipped |
| `MF021` | warning | gradient/pattern fill flattened |
| `MF022` | warning | unsupported feature ignored (text, image, filter, clip-path, mask) |
| `MF023` | info | invisible content skipped |
| `MF024` | warning | SVG has no drawable outline (and is not a whitespace glyph) |
| `MF030` | info | detected modes, scale and reference metrics |
| `MF031` | info | reference metrics defaulted (letters missing) |
| `MF032` | warning | unknown `align` override |
| `MF033` | warning | advance clamped to the `u16` range |
| `MF034` | warning | invalid fixed `scale`; auto used |
| `MF040` | info | generated glyphs (`.notdef`, `.null`, `CR`, `space`, `nbspace`) |
| `MF041` / `MF042` | info / warning | PUA assignment / PUA range exhausted |
| `MF043` | info | alternate tag with no GSUB feature (`ssNN`, `salt`/`alt`, `smcp`/`sc` are mapped) |
| `MF044` | warning | alternate whose base glyph is missing |
| `MF045` | error | nothing importable (empty folder or every file failed) |
