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
desktop app's Weights section, on for new desktop projects) fills in the standard family when no `[[masters]]` are
listed: Light 300, Regular 400, Medium 500, SemiBold 600, Bold 700, ExtraBold 800 and Black 900, except the base
weight itself. The lightest and heaviest of the family (base included) become synthesized masters and the weights
between them are instances, so the variable font covers Light to Black and every weight gets a static file too.
Listed `[[masters]]` always win, and listed `[[instances]]` replace the automatic ones. Set `style.weight` to what your
drawing really looks like first: the family is built around it (a heavy design declared as 400 gives extreme Bold and
Black). The rule lives in `myfonty_core::standard_weight_family`, which the desktop app asks, so it is defined once.
The desktop button **Edit these weights** copies the automatic family into the list so you can rename, remove or point
a weight at a folder you drew.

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

### 4.1 Calibration

* **Measured on the base** with scanlines through `H I l h E F L T n u` (vertical stem width, median) and the
  `H` crossbar / `T`, `E`, `L` arms (horizontal thickness). `contrast = 1 - bar / stem` (clamped 0..0.7) keeps the
  bar-to-stem ratio constant when horizontals grow by `bar / stem` of the stem growth. `synthesis.contrast`
  overrides it.
* **Weight to stem width.** The target stem for weight `w` is `stem_base * m(w) / m(base_weight)` where `m` is the
  typical stem width relative to Regular:

  | wght | 100 | 200 | 300 | 400 | 500 | 600 | 700 | 800 | 900 | 1000 |
  |---|---|---|---|---|---|---|---|---|---|---|
  | `m` | 0.30 | 0.52 | 0.75 | 1.00 | 1.22 | 1.42 | 1.62 | 1.85 | 2.10 | 2.35 |

  Linear in between, extrapolated linearly above 1000 and towards a hairline below 100. Sources for the table:
  Bigelow & Holmes' Lucida weight table gives stem-to-x-height ratios 1:22 (UltraThin), 1:11 (Thin), 1:7.3 (Lite),
  1:5.5 (Normal), 1:4.4 (Dark), 1:3.7 (Bold), 1:3.2 (UltraBold), 1:2.8 (Black), i.e. relative stems 0.25, 0.5, 0.75, 1,
  1.25, 1.5, 1.7, 1.95 (<https://lucidafonts.com/blogs/bigelow-holmes-blog/typeface-weights-1>). Their numbering is the
  older CSS scale, where "Bold" is 600; modern 700 sits between their Bold and UltraBold. Type-design course material
  that builds families from the measured `H` stem uses Light 55 : Regular 85 : Bold 150 : Black 200 (relative 0.65, 1,
  1.76, 2.35; <https://typetype.org/fr/blog/universitty-lesson-4-planning-a-font-family/>, found by search; the page was not retrievable when checked), the upper end of the range, which is why the table lands
  between the two. The OS/2 `usWeightClass` values are defined as the `wght` axis scale
  (<https://learn.microsoft.com/en-us/typography/opentype/spec/os2#usweightclass>).
* **Growth per side** (vertical strokes) `= strength * (target - stem) / 2`, clamped to `[-0.45 stem, 0.2 em]`.
  `MasterConfig.grow` replaces it. The target is relative to the drawing, not absolute: a base that is much heavier
  than its declared weight is reported (`MF075`, "typical of weight ~N") and still synthesizes sensibly.

### 4.2 Offsetting

* On-curve nodes move along the angle bisector by `g / cos(theta / 2)`, clamped by `miter_limit` (corner nodes);
  smooth nodes move along the averaged tangent normal (the same formula). Cubic handles follow the **Tiller-Hanson**
  construction: the three control-polygon edges are offset by `g` and adjacent offset edges intersected, which keeps
  handle directions (smooth joins stay smooth) and has a robust fall-back when edges are parallel or degenerate
  (Tiller & Hanson, "Offsets of two-dimensional profiles", IEEE CG&A 1984; Pomax, A Primer on Bezier Curves,
  <https://pomax.github.io/bezierinfo/#offsetting>; the same idea as FreeType's `FT_Outline_Embolden`,
  <https://freetype.org/freetype2/docs/reference/ft2-outline_processing.html>). The number of points never changes.
* **Anisotropy.** Horizontals grow `1 - contrast` times as much as verticals. The offset is computed in a space
  stretched vertically by `1 / (1 - contrast)` and mapped back, which is exact for strokes of every direction
  (diagonals grow proportionally).
* **Damage prevention.** Per node, and at the middle of every segment, a ray along the normal measures the local
  stroke thickness (into the ink) and the local gap (into the counter). Thinning is limited to 45% of the half
  thickness; thickening to what leaves `max(25 units, 22% of the gap)` open. The limits become per-node factors,
  smoothed along the contour (neighbouring factors differ by at most 0.5) so no kinks appear. The grown outline is
  then flattened and tested for **new** crossings (crossings already present in the base, such as intended overlaps,
  are ignored); the factors of the segments involved are halved and the master rebuilt, up to six passes, then set to
  zero there. Clamped glyphs are counted in `MF076`.
* **`keep_heights`.** After growing, baseline, x-height, cap height, ascender and descender (and the overshoot
  bands) are restored: every outline extreme that sits at one of these levels in the base becomes a knot of a
  piecewise-linear vertical map that sends its grown height back to the base height; all points are mapped through
  it. The counter-scaling is local (zones between levels), so round overshoots stay as the base has them, to within
  the 0.01 unit output grid. With `keep_heights = false` flat tops simply grow taller.
* **`corners`.** `miter` keeps the point count. `round` / `bevel` need extra points. When any master is synthesized
  with these styles, a zero-length segment (a line for bevel, a degenerate cubic for round) is inserted at every
  sharp (> 25 degrees) **convex** corner of the base *and of every drawn master*; it does not change how any master
  looks. In a grown master it opens into a bevel line or a circular arc around the corner point (`4/3 tan(a/4)`
  handles). Trade-off: the default master carries a few duplicate points (legal in TrueType and CFF, a few bytes
  more) and only convex corners round (concave corners of thinned weights stay mitered; thinning a convex corner
  is a plain miter).
* Accents, composites and marks are treated like any outline. Generated glyphs: `.notdef` is synthesized like any
  outline, empty glyphs stay empty.

### 4.3 Advances, bearings and kerning

* `respace = true` (default) with `horizontal = ink` and `spacing.mode != keep`: the optical spacing engine
  (docs/SPACING.md) runs on each synthesized master's outlines (per-glyph `lsb` / `rsb` / `advance` overrides and
  categories as for the base), giving bearings and advances. Pair kerning uses the same machinery on that master's
  geometry, restricted to the **base's pair list** (so the union is the base list) and clamped like the base.
* Otherwise (respace off, frame artwork, `keep`): bearings are kept: the outline is shifted so the left bearing
  stays and the advance changes by the change of the ink width (`2 * growth` for a stem-width glyph).

### 4.4 Before / after notes

Tested on the WebVentures sample (a heavy rounded sans: measured stem 130.7, 18.7% of the cap height, typical of
weight ~600), rendered with `hb-view` from static instances:

* declared 400 and synthesized Light 300 / Bold 700 / Black 900: stems 98 / 212 / 274 (growth -16, +40, +72 per side);
  clean, but Black from a stem that is already heavy is extreme (tight counters in `a e g`, still open). Declaring
  the base as 600 (`style.weight = 600`) gives Light 69 / Black 193 and a very even family; heights stayed within 1
  unit of the base for all flat and round glyphs, counters stayed open, no kinks at round joins.
* Thin (100) from this heavy base is limited by the 45% rule (stem about 55% of the base) instead of the 21% the
  curve asks for; the diagnostics say so (`MF076`).
* `round` / `bevel` change nothing visible on this already rounded design.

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
  overlaps, no serif or terminal logic. Very heavy targets are limited by the counters; very light ones by the 45%
  rule. Large offsets on tight curvature may need a drawn master.
* `contrast` is measured from `H` / `T` / `E` / `L` only; fonts without them use no contrast.
* `round` / `bevel` insert duplicate points in the default master.
* The weight-to-stem table is a documented judgement between published ranges, not a standard.
