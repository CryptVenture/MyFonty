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
| `vertical` | detects | **`frame`** only if ≥ 80 % of glyphs share the same viewBox height (±0.5 %) **and** a clear majority (≥ 60 %) of the glyphs have ink that does *not* fill that height (padding = shared artboard); otherwise **`tight`** |
| `vertical = frame` | | y = `frame_baseline` (fraction of viewBox height from the top, default 0.8) is the baseline for every glyph |
| `vertical = tight` | | per-glyph baseline inferred (below) |
| `horizontal` | detects | If viewBox width ≈ ink width (±2 %) for more than half of the glyphs ⇒ **`ink`**, else **`frame`** |
| `horizontal = ink` | | advance = ink width + 2 × `side_bearing` |
| `horizontal = frame` | | advance = viewBox width (designer's sidebearings are kept) |

Equal viewBox heights alone are not evidence of a shared artboard: tight-cropped caps such as `H`, `E`,
`L` that all happen to be 20 units tall fill their viewBox completely (ink height within 2 % of the
viewBox height), so they are treated as `tight` and sit on the baseline. A single glyph is judged the same way.
Force a mode with `vertical = "frame"` / `"tight"` when the heuristic is wrong for your set.

The decision is made once for the whole set and reported as an `MF030` info diagnostic
(modes, why, scale, reference metrics). A per-glyph `bottom` or `align` override forces
`tight` placement for that glyph even in a `frame` set. Coordinates are SVG user units
(viewBox units, origin at the viewBox corner), regardless of `width`/`height` attributes (any unit,
percentage or missing value) and of `preserveAspectRatio`: the fit transform the SVG would use to
draw itself (uniform scale and alignment, or the stretch of `none`) is undone exactly, so a glyph is
never distorted or shifted when the file's size has a different aspect ratio than its viewBox.

### Defaults and `units_per_em`

`ascent` (800), `descent` (200), `cap_height` (700) and `side_bearing` (50) are defaults for a 1000-unit
em. When `units_per_em` is not 1000 and one of these still equals its 1000-unit default, it is scaled by
`units_per_em / 1000` (2048: 1638 / 410 / 1434 / 102; 1024: 819 / 205 / 717 / 51) and an `MF035` info
diagnostic lists what was scaled. Values that differ from the default are used exactly as written (so
`ascent = 1500` stays 1500). The stored defaults themselves do not change. To use the literal
1000-unit number with another em, change it by one unit.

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

Bearings and kerning are generated by the spacing stage; see **docs/SPACING.md** for the algorithm
(optical area-based side bearings per glyph category, automatic pair kerning, `[spacing]` settings,
`lsb`/`rsb` overrides, `MF060`-`MF063`). `spacing.mode = "uniform"` restores the old fixed
`metrics.side_bearing` (default 5 % of the em) on each side of the ink; in `frame` mode the designer's
artboard bearings are kept. `space_width` defaults to 25 % em; `nbspace` copies the space advance.
A per-glyph `advance` override centres the ink in `ink` mode and keeps the designer's bearing in
`frame` mode. Advances are rounded to integer font units (clamped to 0..=65535, `MF033`).
Kerning is never read from the SVG files.

## 6. Output geometry

* Contours are flattened only for hit-testing; curves are preserved. Degenerate (zero-area)
  contours, zero-length segments and duplicated closing points are removed. Coordinates are rounded
  to 0.001 SVG units while parsing and to 0.01 font units on output.
* Strokes are converted to fills (round/square/butt caps, joins honoured).
* Even-odd fills are re-oriented by nesting depth so non-zero fonts render
  identically; non-zero fills are normalised so outer contours are **clockwise in y-up font
  space** (TrueType convention; the CFF/PostScript writer must reverse them). Each SVG path
  is normalised separately, then all paths of a glyph are concatenated.
  Re-orientation works on nesting, so contours that *cross* each other inside one path (for example
  `M0 0H10V10H0Z M5 5H15V15H5Z` with `fill-rule="evenodd"`, whose overlap is a hole in the SVG) are
  not reproduced exactly: the overlap is filled in the font. Such paths give an `MF029` warning;
  merge the shapes (path union) in your editor. Same-direction overlaps under non-zero fill are a
  plain union and are exact. No boolean operations are attempted.
* Cubic → quadratic for TrueType uses an error budget of 0.5 font unit
  (`tolerance` configurable); OTF keeps the cubics.
* Unsupported SVG features never disappear silently: gradient/pattern fills become flat fills
  (`MF021`); `<text>`, raster `<image>`, filters, clip paths and masks are ignored with an `MF022`
  warning (convert text to outlines in your editor); `display:none`, fully transparent or
  `fill="none"` content is skipped with an `MF023` info; unparsable files give `MF020` (warning,
  only that file is dropped).

## 7. Diagnostic codes (geometry stage)

| Code | Severity | Meaning |
|---|---|---|
| `MF020` | warning | SVG unreadable/unparsable; that file is skipped |
| `MF021` | warning | gradient/pattern fill flattened |
| `MF022` | warning | unsupported feature ignored (text, image, filter, clip-path, mask) |
| `MF023` | info | invisible content skipped |
| `MF024` | warning | SVG has no drawable outline (and is not a whitespace glyph) |
| `MF025` | warning | SVG file larger than `input.limits.max_file_bytes`; that file is skipped |
| `MF026` | error | more `.svg` files than `input.limits.max_files`; nothing is imported |
| `MF027` | warning | SVG too complex (segments, contours, elements, nesting, dash explosion; see `[input.limits]`) |
| `MF028` | warning | non-finite or out-of-range coordinate / viewBox (`input.limits.max_coordinate`) |
| `MF029` | warning | contours of one path cross each other (even-odd, or opposite winding under non-zero); the result may differ from the SVG |
| `MF030` | info | detected modes, scale and reference metrics |
| `MF031` | info | reference metrics defaulted (letters missing) |
| `MF032` | warning | unknown `align` override |
| `MF033` | warning | advance clamped to the `u16` range |
| `MF034` | warning | invalid fixed `scale`; auto used |
| `MF035` | info | default `ascent` / `descent` / `cap_height` / `side_bearing` scaled to a non-1000 `units_per_em` |
| `MF040` | info | generated glyphs (`.notdef`, `.null`, `CR`, `space`, `nbspace`) |
| `MF041` / `MF042` | info / warning | PUA assignment / PUA range exhausted |
| `MF043` | info | alternate tag with no GSUB feature (`ssNN`, `salt`/`alt`, `smcp`/`sc` are mapped) |
| `MF044` | warning | alternate whose base glyph is missing |
| `MF045` | error | nothing importable (empty folder or every file failed) |
| `MF060`-`MF063`, `MF150`-`MF152` | info / warning | spacing and kerning stage (and the kerning safety net of every weight), see docs/SPACING.md |
