# Weights: masters, instances and synthesis

MyFonty can build a **family of weights** from one set of SVG glyphs. The weights are masters on a single
`wght` axis (1..1000, like CSS and OS/2 `usWeightClass`); the importer produces one `Font` whose default
master is your normal import and whose `variation` field carries the others. Variable-font tables
(`fvar`, `gvar`, ...) are described in docs/VARIABLE.md; this document covers how masters are loaded,
repaired, synthesized and interpolated. Code: `crates/myfonty-import/src/{weights,compat,synth,instance,geom}.rs`.

## 1. Concept

* The **base master** is `input.dir`, drawn at `style.weight` (default 400). It decides everything global:
  the scale, placement mode, class table, metrics, glyph list and the kerning pair list.
* `[[masters]]` are **additional weights**. With `dir` the master is drawn by the designer: a folder of SVGs that
  uses the same file names (and naming rules, see docs/GLYPH-NAMING.md) as the base folder. Without `dir` it is
  **synthesized** from the base outlines.
* `[[instances]]` are extra named weights between the masters (they get their own entry in the variable font and
  their own static file). Every master, including the base, is an instance too.
* Result of `myfonty_import::import`: `Font.glyphs` / `kerning` = default master;
  `Font.variation = Some(Variation { axes: [wght min/default/max], masters (non-default, sorted by weight),
  instances (sorted, unique weights) })`. Without `[[masters]]` nothing changes (`variation = None`, output unchanged).
* Every `Master.glyphs[i]` is index-aligned with `Font.glyphs[i]` and has **exactly** the same contours, segment
  kinds and points, so the masters interpolate point by point.

```toml
[input]
dir = "svg/regular"            # base master (weight = style.weight)

[style]
weight = 400

[[masters]]                    # drawn by the designer
name = "Bold"
weight = 700
dir = "svg/bold"               # relative paths resolve against the project file

[[masters]]                    # synthesized from svg/regular
name = "Light"
weight = 300

[[masters]]
name = "Black"
weight = 900
grow = 38                      # optional: font units per side, replaces the calibrated growth

[[instances]]
name = "Medium"
weight = 500

[synthesis]                    # applies to every master without `dir`
strength = 1.0                 # scales the calibrated growth
contrast = 0.15                # 0..1; omit = measured (H crossbar vs stem)
corners = "miter"              # miter | round | bevel
miter_limit = 4.0
keep_heights = true
respace = true
```

Names default to the standard weight name (`weight_name`: 100 Thin, 200 ExtraLight, 300 Light, 400 Regular,
500 Medium, 600 SemiBold, 700 Bold, 800 ExtraBold, 900 Black, above that ExtraBlack). The base master is named
after `names.subfamily`, or the standard name of `style.weight`.

Configuration errors (`Error::Config`): a weight outside 1..=1000, two masters/instances with one weight, an
instance with the weight of a master, a duplicate or empty name (case-insensitive, base name included), a master
folder that does not exist, is the base folder or is shared by two masters, `grow` on a drawn master,
`synthesis.strength < 0`, `miter_limit < 1`, `contrast` outside 0..=1. A drawn master folder without any importable
glyph is an error diagnostic (`MF070`, plus the usual `MF010`/`MF045`). Instances outside the range of the masters
are *dropped with a warning* (`MF077`).

### Automatic standard weights

You do not have to list weights one by one. `[synthesis] auto_weights = true` (CLI `--auto-weights`, a checkbox in the
desktop app's Weights section, on for new desktop projects) plans the family when no `[[masters]]` are listed:
Light 300, Regular 400, Medium 500, SemiBold 600, Bold 700, ExtraBold 800 and Black 900, except the base weight
itself, **minus the weights this design cannot take cleanly** (section 4.5). The lightest and heaviest of the family
(base included) become synthesized masters, extra masters are added where the interpolation would miss the calibrated
stem by more than 2% (section 4.6), and the weights between are instances. Listed `[[masters]]` always win, and
listed `[[instances]]` replace the automatic ones.

**Which weight is the base?** `style.weight` is what you declare and is never rewritten. MyFonty also *measures* the
drawing (section 4.1). With `[synthesis] detect_weight = true` (CLI `--detect-weight`, on for new desktop projects)
the family is built around the measured weight whenever it is 150 or more away from the declaration; the base file
is still your drawing, only its place in the family (`usWeightClass`, the `wght` default, the weights around it) is
the detected one. With `detect_weight = false` (the default for existing projects, so nothing changes under you) the
family is built around `style.weight` as before and `MF078` tells you when the measurement disagrees. The rule lives
in `myfonty_core::plan_weights` (`WeightPlanReport`), which the desktop app and the CLI both use, so it is defined
once. The desktop button **Edit these weights** copies the automatic family into the list so you can rename, remove
or point a weight at a folder you drew.

## 2. Drawn masters

Same pipeline as the base (scan, naming, SVG parsing, placement, orient, optical spacing, `input.limits`; one bad
file is a warning, not an abort) with these differences:

* **Scale, vertical mode, horizontal mode and the default metrics are taken from the base.** The base's auto scale
  (from its cap height) is reused, not recomputed, otherwise a bolder master whose caps are drawn 3% taller would
  drift and break the interpolation. The master's *own* vertical metrics are still measured and reported
  (`MF070`: cap height and x-height versus the base; a warning when the cap height differs by more than 4%).
  Per-glyph overrides (`[glyphs.*]`) apply to every master by file stem.
* Glyphs are **matched by resolved glyph name**, not by file name. A glyph the base has and the master lacks keeps
  the base outline and advance in that master (flat, no variation): `MF071`. A glyph only the master has is
  ignored: `MF074`.
* Advances and bearings follow the drawing; `spacing.mode` applies as for the base (`auto` re-spaces each master
  with the optical engine, `keep` / `uniform` as configured). Kerning is recomputed from each master's geometry
  over **the base's pair list** (values missing in a master are 0), manual `[[kerning]]` pairs apply unchanged.

### The repair ladder

Compatibility is judged on the final cubic path structure (quadratics are promoted to cubics exactly, the closing
line is an explicit segment). For each glyph the master is fitted to the base (and to every earlier master) in
this order; nothing changes unless the whole glyph can be repaired.

1. **Direction.** `orient.rs` already normalises winding by nesting (outer clockwise in y-up, holes opposite). The
   contour counts and the winding of corresponding contours must agree; a contour that is a hole in one drawing and
   solid in the other cannot be repaired (it would change the fill).
2. **Contour matching.** Min-cost assignment (Hungarian) on area-weighted centroid, bounding box, area and winding,
   so contours drawn in another order are paired by position.
3. **Start-point alignment.** Each master contour is rotated to the start that minimises the squared node distance
   after mapping its bounding box onto the base contour's box.
4. **Segment-count equalisation.** A cyclic sequence alignment (dynamic programming over node distance, gap cost
   equal to a node 2 * 0.03 em apart) pairs the nodes in order. A surplus node on either side is inserted into the
   other contour by *exact subdivision* (the shape is preserved) at the same arc-length fraction between its matched
   neighbours. Because the base can receive nodes, the same subdivisions are applied to every earlier master. Limits:
   at most `max(8, n/2)` surplus nodes per contour and a mean node distance below 12% of the em.
5. **Type unification and final check.** Where a line faces a curve, the line becomes a degenerate cubic in every
   master; finally the structures are verified to be equal.

A glyph that still cannot be made compatible keeps the base outline in that master (`MF072`, naming the reason:
contour count, winding, "outlines differ too much", too many surplus nodes). The summary `MF073` (one line per
master) counts the repairs; per-glyph details are capped at 20 lines, then a total.

## 3. Instances

`myfonty_import::instance_font(&Font, name, weight) -> Result<Font>` (re-exported at the crate root) returns a
**static** font: piecewise-linear interpolation of outlines, advances (rounded to `u16`) and kerning (per pair,
rounded to `i16`) across the default master and the masters, with the weight clamped to the axis range (`MF077`
is reported for configured instances only, since the function returns no diagnostics). `names.subfamily = name`,
`style.weight = weight.round()`, everything else is kept. At a master's weight the result reproduces that master
exactly. It is deterministic and cheap (about a millisecond for a hundred glyphs), so static-instance outputs and the
desktop preview of a weight share it.

## 4. Synthesis (`synth.rs`)

A synthesized master is the base outline moved point by point, so it always interpolates with the base.

### 4.1 Calibration and measuring the base weight

`weightcal.rs` owns the calibration; `synth.rs` re-exports it.

* **Measurement fallback chain.** (1) *Letters*: scanline stems of the probe letters `H I l h E F L T n u i` plus the
  digits `1 4`, or the Greek / Cyrillic capitals `Η Ι Ε Τ Π Ν` / `Н Е Т П И` when the Latin ones are missing. The median
  vertical stem is divided by the cap height (or the letter height when there is no Latin cap reference). This is the
  only method that can say *which weight* a drawing is. (2) *Strokes*: for symbols, icons and any set without probe
  letters, the stroke thickness is sampled with scanlines over every glyph (median of the interior run lengths,
  capped at a plausible share of the glyph size). It is enough to scale weights relative to the base, not to tell
  which weight the drawing is, so the declared `style.weight` is trusted. (3) *Unknown*: nothing measurable (solid
  blobs, no outlines). Then **no automatic adjustment is made**: only the base is built and an info (`MF078`) says
  so.
* **Contrast** is `1 - bar / stem` from the `H` crossbar and the `T`, `E`, `L` arms (clamped to 0..0.9; the Didone
  fixture measures 0.8+). `synthesis.contrast` overrides it. Fonts without those letters use 0.
* **Stem to weight.** `stem_multiplier(w)` is the stem relative to Regular, fitted to measured real families
  (fonts from the system measured with the same probes, plus published tables); linear in between, extrapolated
  beyond 100 and 1000:

  | wght | 100 | 200 | 300 | 400 | 500 | 600 | 700 | 800 | 900 | 1000 |
  |---|---|---|---|---|---|---|---|---|---|---|
  | `m` | 0.30 | 0.50 | 0.72 | 1.00 | 1.22 | 1.44 | 1.65 | 1.88 | 2.12 | 2.38 |

  The multiplier is relative; the *absolute* calibration needed to say "this is SemiBold" is the typical Regular
  stem: **13.0% of the cap height** (`TYPICAL_REGULAR_STEM_CAP`; measured Regular text faces of very different
  design sit between 11.8% and 14.2%, the serif and slab ones included). `implied weight = weight_for_multiplier(stem
  / (0.13 * cap))`. Published cross-checks: Bigelow & Holmes' Lucida weight table
  (<https://lucidafonts.com/blogs/bigelow-holmes-blog/typeface-weights-1>) and the `usWeightClass` definition
  (<https://learn.microsoft.com/en-us/typography/opentype/spec/os2#usweightclass>). Earlier versions used
  0.75 / 1.42 / 1.62 / 1.85 / 2.10 / 2.35 for 300 / 600 / 700 / 800 / 900 / 1000; the table above replaces them and
  the old growth numbers are no longer reproduced (the pinned unit tests were updated).
* **Detected vs declared.** The detected weight is the implied weight rounded to the nearest 100. It "disagrees" with
  the declaration at 150 or more. Heavy rounded sans designs commonly measure 18 to 19% of the cap height (SemiBold
  by this table) while an editor's default declaration is 400: declared 400, the old rule asked Black for a stem 2.1x
  an already heavy one.
* **Growth per side** (vertical strokes) `= strength * (target - stem) / 2`, `target = stem * m(w) / m(base)`.
  `MasterConfig.grow` replaces it.

### 4.2 Offsetting

* On-curve nodes move along the angle bisector by `g / cos(theta / 2)`, clamped by `miter_limit` (corner nodes);
  smooth nodes move along the averaged tangent normal. Cubic handles follow the **Tiller-Hanson** construction
  (the control-polygon edges are offset by `g` and adjacent offset edges intersected), which keeps handle directions
  and has a robust fall-back when edges are parallel or degenerate (Tiller & Hanson, IEEE CG&A 1984; Pomax, A Primer
  on Bezier Curves, <https://pomax.github.io/bezierinfo/#offsetting>). The number of points never changes.
* **Anisotropy.** Horizontals grow `1 - contrast` times as much as verticals, computed in a space stretched
  vertically by `1 / (1 - contrast)`.
* **Damage prevention** (per node, per segment middle): rays along the normal measure the local stroke thickness
  (into the ink) and the local gap (into the counter). Rays are cast against a *finely flattened* copy of the outline
  (tolerance 0.04) and start 0.2 units off the surface. Earlier versions used the coarse flattening and a start that
  could hit the polygon chord of the curve itself, which read as a "wall" at a fraction of a unit and made every
  round shape grow about half as much as straight ones (O and o looked thinner than H in Bold): that was the main
  source of distorted weights. Thinning is limited to 52% of the local thickness (and never below 1% of the em),
  thickening to what leaves `max(25 units, 22% of the gap)` open. The limits become per-node factors smoothed along
  the contour, and along each straight edge the factor is smoothed with a tilt allowance so a diagonal never
  skews. The result is flattened and tested for **new** crossings; factors of the segments involved are halved and
  the master rebuilt (six passes, then zero there).
* **Per-glyph safe fallback.** After growing, a glyph is checked for plausibility (finite coordinates, same winding
  for every contour, area ratio 0.02 to 16, bounding box within `(miter_limit + 1) * |g| + 2`). A glyph that fails is
  **held at its base outline** (the `MF072`-style hold-flat, reported in `MF079`) instead of shipping garbage.
* **`keep_heights`** (module `synth/heights.rs`). What is held, in order of how the font tells us:
  1. *Height lines (zones).* Per font, the highest top and lowest bottom of every contour that is at least 2.5
     stems tall (counters, dots and small marks excluded; pointed tips count through the glyph's bounding box) are
     collected, and a window of 0.026 em that holds at least 3 distinct glyphs (4% of the glyphs, and 2.5 times
     what a uniform scatter would put there) becomes a zone, padded by 0.004 em; at most 16 per side. Baseline,
     x-height, cap height, ascender, descender and their overshoots come out of any design, serif, script, digits
     only, Cyrillic or Greek, without being assumed. The band around the font's own measured metrics is added.
  2. *Extremes.* Every flat node extreme and every extreme inside a curve (round `o`, `s`, `3`) whose height is in a
     zone, plus the ends of long strokes (a contour 2.5 stems tall keeps its own highest and lowest points), is a
     held extreme. Rounded or bevelled corners drawn as zero-length pairs hold on the node of the horizontal edge.
  3. *Warp.* A monotone vertical map built from knots (grown height -> base height) moves every held extreme back.
     Its slope is 1 at horizontal strokes (rigid, so a bar keeps its thickness) and `0.2` to `1` along steep edges
     (they absorb the compression), so bars are not squashed and curves do not kink. Bar centres of `H e E A = - +`
     (two parallel edges between the pinned lines) are two rigid knots that put the bar back on its old centre line.
     A second round removes what curve extremes left. `fine_tune` moves the nodes of a segment up or down by what a smooth warp
     could not do (two near-equal extremes a few units apart, `K`, serif feet; at most 0.07 em), `remove_bumps` pulls back the handle
     of a curve that rises steadily in the base and overshot its end in the grown outline (the shoulder of an `n`).
  4. *Guard.* Nothing may stand beyond the base's top or bottom line on a zone; pointed tips are clamped and curves that
     bulge past it have their handles pulled in. If the corrections needed here or by the warp exceed 2.5 units,
     the glyph is regrown at 75%, 50% and 30% of the growth, and held at its base outline only if all fail; its
     `coverage` carries the reduction to the planner.

  Result on `WebVentures` (100 glyphs, Light to Black): the largest height drift went from +50 (`x L n 1` at Black) to
  below 1 unit, bar centres from 20+ to 0.8 at most. `corners` is as before: `round` / `bevel` insert zero-length
  segments at sharp convex corners of the base and every drawn master.
* **Structure by construction.** Offsetting never changes the number of segments. The one thing the stored path
  loses is a closing line that already ends on the start, so a drawing whose last line misses the start by 1e-14 and a
  grown copy snapped to the 0.01 grid disagree: the grown contour is made to agree with the base and the round trip
  through the path is checked for every glyph; a glyph that still differs is held at its base outline, never a build
  error. Equal-sized abutting rectangles (pixel fonts) are held as a whole: the cell size is the weight of such a design.
* **Overlap and wedges.** Same-winding contours that overlap in the base (letters drawn as overlapping strokes) are one
  shape: their rays ignore each other and their new crossings are no damage. A narrow gap between a segment and its own
  neighbours within three segments (the inside of `V` `w` `N`, under 0.045 em) is a corner notch and does not limit
  thickening. A handle longer than 1.5 times its new chord (a tiny rounded corner) falls back to scaling.
* Overlapping non-zero-winding contours are grown contour by contour; crossings that exist in the base are not
  counted as damage. Round-capped monoline scripts (stroked paths) and stencils (separate pieces) are handled
  the same way.

### 4.3 Advances, bearings and kerning

* With `respace = true` the bearings of a synthesized master are the base's, moved with the stem (next bullet), and
  the pair kerning is recomputed on that master's final geometry, restricted to the base's
  pair list (docs/SPACING.md 3a); the kerning safety net then checks every letter pair of the master and loosens the
  ones whose ink would touch or that lost more than 15% of their base-weight gap (`MF150`, docs/SPACING.md 3b).
  Manual `[[kerning]]` values are base-weight values, applied unchanged in every weight. The variable font carries
  the per-master kerning as `GPOS` variation.
* **Weight-aware bearings** (`respace.rs`, `synth_bearings`). A synthesized master *inherits the base's own spacing*
  (whatever made it: the optical engine, the artboard frame, `lsb` / `rsb` overrides) and moves every side bearing
  with the stem like real families do. The optical engine is no longer run again on the grown outlines: its response
  to a thicker stroke was noise next to the trend (on a test family it gave `E F T r` 10 to 17 units more on their open
  side, and `i` 24 less).

  `bearing' = bearing + slope(kind, shape) * (2 * growth) * rho`, per side, where `kind` and `shape` are the classes
  of the optical engine (docs/SPACING.md: lower, upper, digit, punctuation, bracket, dash, symbol, other; each side
  straight, mixed, round or diagonal, measured on the *base* outline, so every script and every kind of drawing is
  classified the same way), `2 * growth` is the stem change and `rho` (0..1) is how much of the growth the glyph
  really got (a glyph held at its base outline, or limited by a counter, does not move). Slopes, per unit of stem
  change and side (negative = tighter when heavier, looser when lighter):

  | side | straight | mixed | round | diagonal |
  |---|---|---|---|---|
  | lowercase | -0.10 | -0.07 | -0.04 | -0.08 |
  | capitals | -0.07 | -0.055 | -0.03 | -0.04 |
  | digits | -0.08 | -0.04 | -0.05 | -0.065 |
  | `. , : ; ' "` (small marks) | -0.16 | | | |
  | `! ? ...` other punctuation | -0.12 | | | |
  | brackets, slashes | -0.07 | | | |
  | dashes, symbols | -0.025 | | | |
  | anything else (icons, other scripts) | -0.065 | | | |
  | a side whose outermost ink is a **serif** tip | -0.015 | | | |

  A serifed side is detected from the profile (a plateau of constant depth, the stem set back from the tip, with the
  serifs at the very edge), not from the font name; the space glyph does not change at all. The result is clamped:
  a bearing never loses more than half of itself (at least 0.8% of the em stays), so glyphs never touch, and never
  gains more than 3% of the em or 60% of itself, so a Light does not fall apart. Advance = new ink width + new
  bearings (rounded to whole units like the engine). Glyphs with `fixed_advance` keep advance and position, a
  `lsb` / `rsb` override protects its side, a side that cannot be classified keeps its base bearing.
  Hyphen-sized dashes gain 0.4 of the stem change in length instead of the whole of it (real families: hyphen 0.39,
  en dash, em dash, minus and underscore 0.0; an offset lengthens every bar by the full stem change), see
  `hold_bar_length`.
* **Where the slopes come from** (calibration done with `fontTools` on the system families of a Mac: Helvetica Neue,
  Avenir, Avenir Next, SF, SF Rounded, SF Compact, Futura, Optima, Gill Sans, Arial, Verdana as sans; Georgia, Charter,
  Palatino, Baskerville, Times as serif, every face from Light to Black where it exists, `wght` instanced at 100..900
  for the variable ones). For each glyph side the bounding-box bearing was fitted linearly against the vertical stem
  (the `H` stem at 25% of the cap height) per family; the table is the median over the families, per (kind, shape) of
  the engine. The gap between two neighbouring glyphs (the two facing bearings) per unit of stem change, lightest to
  heaviest of each family:

  | family | stem (units) | `H-H` | `n-n` | `o-o` | `l-l` |
  |---|---|---|---|---|---|
  | Helvetica Neue | 44 to 157 | +0.11 | -0.04 | +0.10 | -0.12 |
  | Avenir Next | 22 to 238 | -0.37 | -0.44 | -0.28 | -0.45 |
  | Avenir | 66 to 156 | -0.56 | -0.54 | -0.42 | -0.78 |
  | SF | 36 to 187 | -0.12 | -0.29 | -0.28 | -0.28 |
  | SF Rounded | 36 to 187 | -0.13 | -0.21 | -0.08 | -0.23 |
  | SF Compact | 40 to 184 | -0.43 | -0.38 | -0.39 | -0.44 |
  | Futura | 114 to 196 | -0.27 | -0.19 | -0.12 | -0.18 |
  | Optima | 84 to 227 | -0.27 | -0.29 | -0.07 | -0.55 |
  | Gill Sans | 53 to 330 | -0.06 | -0.07 | -0.03 | -0.09 |
  | Arial | 95 to 221 | -0.10 | -0.13 | +0.01 | 0.00 |
  | Verdana | 97 to 188 | -0.11 | -0.17 | -0.19 | -0.18 |
  | Georgia | 104 to 173 | -0.44 | -0.22 | +0.01 | -0.11 |
  | Charter | 90 to 178 | -0.07 | -0.04 | 0.00 | -0.11 |
  | Baskerville | 95 to 173 | -0.17 | -0.30 | 0.00 | -0.14 |
  | **median** | | **-0.13** | **-0.20** | **-0.07** | **-0.16** |

  So real families *also* tighten when they get heavier (the white between two stems shrinks by 15 to 25% of the stem change, so
  the white-to-stem ratio of a Black is typically 40 to 60% of its Regular's), they do it least for rounds and
  open shapes, and the spread between designers is large (+0.1 to -0.5 for the same pair). There is no single true
  curve; the table sits on the looser half of the spread (the medians times 0.8) on purpose. Three more facts from the
  same data: the `space` advance does not change with the weight (slope 0.000); dots and `! ?` tighten twice as much
  as stems (-0.2 per side; the dot itself grows by 0.9 of the stem change); a hyphen grows by 0.39 and an en/em dash
  and the underscore by 0.0 of it.
* **Validation against real families.** The Regular of a family was converted to SVG (artwork cropped to the ink) and
  synthesized to the weight of the family's real Bold / Black / Light with `grow` set to the real stem change; the
  bearing change per side was compared with the real face (13 families, sans and serif, 20 weight pairs, the letters and
  digits: 36 straight, 23 round and 26 diagonal sides per pair). Mean signed error of the change (ours minus real, in units, scaled to the stem the synthesis really
  reached) and mean absolute error, before this change (uniform `0.25 * growth` after re-running the engine) and now:

  | sides | before: mean | before: mean abs | now: mean | now: mean abs |
  |---|---|---|---|---|
  | straight stems | -2.9 | 6.2 | +2.3 | 5.7 |
  | rounds | -7.0 | 8.0 | +0.3 | 3.6 |
  | diagonals / open | -3.0 | 5.8 | +2.6 | 4.6 |

  (Negative = tighter than the real family.) Rounds were the worst: they tightened as much as stems, real families
  barely move them. The errors that remain are the spread between the real families themselves.
* **Spacing rhythm.** `crates/myfonty-e2e/tests/spacing_rhythm.rs` forces the whole standard family (`limit_range =
  false`) on each of the eight `typefixtures` (high-contrast serif, monoline script, stencil, icons, Cyrillic/Greek,
  digits, heavy and light sans) and checks, glyph by glyph against the base: no bearing loses more than half of itself,
  none gains more than 3% of the em or 60%, `advance = lsb + ink + rsb` for every glyph, the space does not change and
  the *gap shrink per unit of stem change* (the two facing bearings of a glyph next to itself, base minus master,
  divided by the median change of the ink width) stays between -0.08 and 0.40 (real families: 0.1 to 0.25 for
  stem pairs). Measured on the fixtures it is 0.08 to 0.15. On the WebVentures sans (stem 66 to 193) the stem-to-stem
  gaps from Regular to Black are `H-H` 170 to 155, `n-n` 122 to 102, `o-o` 75 to 61, `l-l` 150 to 129
  (before: 174 to 149, 117 to 109, 84 to 50, 152 to 128).
* Artwork that keeps its **frame** (artboard bearings) gets the same treatment (the bearings are the designer's, moved
  with the weight). `respace = false` or `spacing.mode = keep`: the outline keeps its left bearing and the advance
  changes by the change of the ink width, nothing else.
* **Vertical metrics are identical in every instance.** Ascent, descent, line gap (hhea, typo) and the win metrics are
  computed once for the *whole family* (`myfonty_sfnt::family_win_extent`) and written to every static instance and
  the variable font, so a text line does not jump when the weight changes. (Before, each static instance sized
  `usWinAscent/Descent` from its own, slightly different glyph extremes: 835/281 in one instance and 829/276 in
  another.) The variable font returns the very extent its static siblings use (`build_variable_ttf_with_extent`).
* **Underline and strikeout follow the weight** (real families: 0.16 to 1.2 units of line thickness per unit of stem
  growth, median 0.45): `post.underlineThickness` and the strikeout size of an instance are the base's plus 0.45 times
  its measured stem change, the underline position moves by half the change. The variable font carries the same as
  `MVAR` (`unds`, `undo`, `strs`). Heights and line metrics stay constant. See docs/VARIABLE.md.

### 4.4 Evidence

Measured with `hb-view` renders of static instances and throw-away scripts (stems by scanline at 25%
of the glyph height; crossings and inverted contours against the base with fontTools; `hb-shape` for kerning):

* Heavy rounded sans declared 400 (stem 130.6 = 18.7% of cap height): detected SemiBold 598. Built around 600 with
  `detect_weight`, every static instance hits the calibrated stem within about 1% (Light 300 ... Black 900), no new
  crossings, no inverted contours, identical `usWin`.
* Before the ray fix a Bold made from the same design had round stems about 55% as grown as straight stems.
* Across 15 other system fonts converted to SVG (serif, Didone, slab, script, display, rounded, Cyrillic-only,
  Greek-only, digits-only, dingbats) and the eight synthetic fixtures of `crates/myfonty-e2e/tests/font_types.rs` the pipeline builds, the plan drops weights it cannot make cleanly with a reason, and the
  geometry checks pass except for sub-unit integer-rounding crossings at degenerate corners in a handful of glyphs
  (section 6).

* Heights, bars and widths (`geometry_check.py`, built statics Light to Black): WebVentures (100 glyphs) tops and
  bottoms on a height line within 0.8 units, bar centres within 0.6, no glyph narrower when heavier, no new
  crossing; a rounded sans (223 glyphs, upright and italic, 7 weights) within 2.7 / 1.7 / 0.9 (the largest of
  it a descender with a drawn flat foot); Helvetica Neue, Avenir, Futura, Gill Sans, Verdana, Times, Georgia,
  Baskerville, Courier, Rockwell, Cyrillic and Greek families within 2 units everywhere. The corpus
  (`make_corpus.py`, 57 fonts through `weight_quality.py --ideal`): no height, spread or overshoot warning or
  failure, no failing bar centre, self-intersection warnings 8 -> 5, `vf_static` failures 60 -> 5 (the
  remaining ones compare differently converted quadratic outlines, not the masters).
* Known limits: calligraphic scripts (Chancery, Snell, Marker Felt) keep their heights to 17 to 40 units at tips and
  slanted bars; a few single glyphs gain one sub-unit crossing at a sharp inner corner (`a` of Didot Bold,
  `dollar` of Verdana Black); the grown outline of a design with hairline-thin serifs refuses the heaviest weights.

### 4.5 Achievable range

A weight is only offered if the design can take it. For each candidate the planner runs the real growth on every
glyph and measures the share of the requested growth that each glyph had to give up (`coverage`). Glyphs are judged in
two classes, because a design is read through its letters:

| Class | Who | Accepted while |
|---|---|---|
| Text | glyphs with an alphanumeric codepoint (or all, when fewer than 6 of them) | mean loss <= 6% (`MAX_LOSS_MEAN`) and <= 12% of the glyphs lose more than 30% (`MAX_LOSS_GLYPHS`) |
| Marks | punctuation, symbols, dingbats | mean loss <= 30% (`MARK_LOSS_MEAN`) and <= 25% of them lose more than 60% (`MARK_LOSS_GLYPHS` / `MARK_LOSS_GLYPH`) |

The weights are tried outwards from the base on each side; once one fails, everything beyond it is dropped too
("beyond 600 (SemiBold), which cannot be made"). Thin targets are also refused when the stem would fall below 1.8% of
the em (`STEM_FLOOR_EM`). `MF079` says which weight, what it needs per side, and which glyphs would lose counters or
strokes. Turn this off with `synthesis.limit_range = false` (CLI `--no-limit-range`) to force every standard weight.

Per-glyph fallback comes before dropping a weight: a glyph that cannot take the full growth is grown by what it can
take (limits, 75 / 50 / 30% retries when its heights cannot be held) or held at its base outline, so a few hard glyphs
(`K`, `&`, a hairline `5`) lower the mean instead of removing the weight. The thresholds were set against 57 system
and procedural families; they leave out weights only where that many text glyphs really cannot take them (Didone
hairlines and thin weights, tight serifs, stencil bridges, tile / pixel fonts).

### 4.6 Intermediate weights

Interpolating two masters is linear in the design position, while the calibrated curve is not linear in the weight.
The variable font therefore carries an `avar` segment map (and static instances use the same one,
`instance::weight_tuning`): between two masters the weight is interpolated at the position that puts its stem on the
calibrated curve, so any weight between two masters hits the curve (0.0% error between measured masters). The planner's
accuracy check is avar-aware: it measures the interpolation *through that map*, which is exact, so extra masters are
no longer added for the sake of the stem (they were needed when interpolation was linear: up to 1.3% between
Regular and Black).

### 4.7 Font types: support and honest limits

| Font type | Treatment |
|---|---|
| Sans, geometric, rounded | The reference case: measured, detected, all reachable weights made. |
| Serif, slab | Measured from `H I l ...` (serifs excluded by scanning at stem height); stems grow, serifs grow with them; range limited by tight serif gaps. |
| High-contrast (Didone) | Contrast measured (~0.8); hairlines grow little, stems grow; thin weights are usually refused (hairline cannot get thinner), heavy ones are limited by the hairline gaps. |
| Monoline script, letters drawn as overlapping strokes | Overlapping same-winding contours grow as one shape (rays and crossings ignore the partner strokes); round caps stay round; range limited by tight loops. |
| Stencil, inline / outline | Separate pieces grow; bridges (gaps) limit thickening, so heavier weights are usually dropped with the glyphs named. |
| Symbols, icons, dingbats, no letters | Stroke-thickness fallback (or `unknown`): weights scale from the declared one when strokes are measurable; solid shapes are not adjusted (info). |
| Greek, Cyrillic, digits only | Probe capitals / digits used; height reference is the letter height when no Latin cap exists. |
| Overlapping non-zero contours, compound holes | Contour-wise growth, holes shrink as stems grow (limited by the counter rule). |
| Pixel (equal abutting cells) | Held glyph by glyph (the cell size is the weight), so only the base is built. |
| Blackletter, emoji-like | Corpus-tested (`make_corpus.py`): no Latin stems means the stroke fallback or `unknown`, and any glyph the growth would distort is held at its base outline. |
| CJK, Arabic, Hebrew, Indic | Run on system fonts through the corpus (Hiragino kana and kanji, Apple SD Gothic Neo, Geeza, Al Bayan, Arial Hebrew, Kohinoor Devanagari, Thonburi): they build, validate and keep heights; stroke contrast of CJK is not modelled. By construction: per-glyph growth works on any outline; the weight is measured from strokes (no Latin probes), so declared weight is trusted; large sets are slow (every glyph is grown per master); the Arabic joining / mark positioning of the base is kept, but bearings are not re-tuned per weight for connected scripts. |
| Extremely thin / heavy designs | Detected as Thin / Black; the range planner leaves only the directions that remain clean. |

Honest limits: this is an offset, not a redesign. It cannot invent a lighter weight than the hairlines allow, it
does not modulate stems by direction beyond the measured contrast, it does not redraw terminals, ink traps or
serifs, and the stem calibration is a documented judgement (13% of the cap height for Regular). Designs far from
text faces (display, stencil, script) should be checked by eye; the diagnostics list the glyphs that were held or
limited. Sub-unit self-crossings can remain at degenerate corners after integer rounding (below 3 units, invisible
under non-zero fill); they are not counted as damage by the test suite for the same reason.

## 5. Diagnostics

| Code | Severity | Meaning |
|---|---|---|
| `MF070` | info / warning / error | weight summary (axis, masters, instances); per drawn master: scale, cap height and x-height versus the base; warning when the cap height drifts > 4%; error when a master folder has no importable glyph |
| `MF071` | warning | glyph missing in a master: it keeps the base outline and advance there (flat) |
| `MF072` | warning | glyph could not be made compatible (reason given): flat in that master |
| `MF073` | info | repairs: one summary per master (counts), then at most 20 per-glyph lines and a total |
| `MF074` | info | glyphs that exist only in a master folder are ignored |
| `MF075` | info | synthesis: per master the measured stem, target, growth per side, contrast, options; corner segments added; base heavier / lighter than its declared weight |
| `MF076` | info | synthesis reduced growth for N glyphs to protect counters / thin strokes |
| `MF077` | warning | instance outside the axis range (dropped); weights beyond the masters are never extrapolated |
| `MF078` | info / warning | the measured base: stem, percentage of cap height, typical weight, how it was measured (letters / strokes), disagreement with `style.weight`, or "no stroke could be measured: automatic weights are not made" |
| `MF079` | info | the plan: weights dropped (with the reason and the glyphs), extra masters added, glyphs held at their base outline, "no other weight can be made faithfully" |

| `MF150`-`MF153` | info / warning | kerning safety net per weight: pairs loosened, skipped for connected designs, still too close, or loosened in the masters so the weights between them stay clear (docs/SPACING.md 3b) |

`ignore = ["MF074"]` silences codes as usual. Drawn-master diagnostics from the normal import stages (`MF024`,
`MF063`, ...) are repeated with the prefix `master `Name`:`; their info lines are dropped.

## 5b. Italics

Every weight, drawn or synthesized, can have an italic companion (`[italic] enabled = true`): the weights are
built first and the italic of each is derived from it, so the italic follows every weight and the variable
font. See [ITALICS.md](ITALICS.md).

## 6. Limitations

* One axis (`wght`); no width, slant or optical size.
* Hand-drawn masters must match the base's contour count and hole/solid roles; merged or split shapes are held flat.
  The repair assumes the masters are the same design (mean node distance under 12% of the em).
* Synthesis is an offset, not a redesign: no stroke modulation, no corner rounding of concave corners, no new
  overlaps, no serif or terminal logic (section 4.7). Targets beyond what the counters or strokes allow are dropped
  by the range planner or the glyph is held; large offsets on tight curvature may need a drawn master.
* `contrast` is measured from `H` / `T` / `E` / `L` only; fonts without them use no contrast.
* `round` / `bevel` insert duplicate points in the default master.
* The weight-to-stem table is a documented judgement fitted to measured families, not a standard.
* The weight map is the calibration curve, not a per-design fit; the underline relation (0.45 units per unit of stem) is
  the median of the measured families, which differ widely (0 for Apple's, 1.2 for Trebuchet).
