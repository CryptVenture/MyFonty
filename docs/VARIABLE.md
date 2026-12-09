# Variable fonts

`myfonty_sfnt::build_variable_ttf(&Font, tolerance) -> Result<Vec<u8>>` writes one variable TrueType
font with a single `wght` axis from a `Font` whose `variation` field is `Some`. The default master is
`Font::glyphs` / `Font::kerning`; the other masters live in `Variation::masters` (see
`myfonty-model`). The static builders (`build_ttf*`, `build_otf`) ignore `variation` and their output
is byte-for-byte unchanged.

Not supported: variable OTF (CFF2), more than one axis. The vertical metrics (ascent, descent, line gap, x-height,
cap-height) are shared by all masters on purpose; only the underline and strikeout thickness vary (`MVAR`).

## Tables written and why

| Table | Content |
|---|---|
| `fvar` | One axis (`wght`, min / default / max = the extent of the masters) plus one named instance per `Variation::instances` entry (subfamily name IDs from 256 up, equal strings share an ID). |
| `gvar` | Per glyph: one tuple per non-default master, covering every point plus the 4 phantom points. Deltas are packed with the usual point/delta run-length encoding; shared tuples are used for the common peaks. Glyphs whose masters are all identical get no data. |
| `glyf` / `loca` | The default master only. Records are padded to 4 bytes, `OVERLAP_SIMPLE` is set on the first point of every simple glyph. |
| `head` / `maxp` | Bounding box and maxima are computed over the **default** master, as the static builder does. |
| `HVAR` | Advance-width deltas (written only when an advance differs between masters). Implicit glyph-id indexes, no mapping table. |
| `STAT` 1.2 | One design axis, format-1 axis values for each instance, `ELIDABLE` on the default weight, `elidedFallbackNameID` set. Browsers and font menus use it to label the axis. |
| `GPOS` | Kerning of the default master. Pair values that change between masters carry an `XAdvDevice` (flag `0x0040`) `VariationIndex` device table. Layouts: format 1 pairs, format 2 classes, the hybrid layout (exceptions as format 1, rest as classes) and Extension lookups, exactly as for static fonts. |
| `GDEF` 1.3 | Holds the `ItemVariationStore` that the `VariationIndex` tables refer to. Absent when no kerning varies. |
| `avar` | Written when the weight map is not the identity (section "Weight map and metrics"): one segment map for `wght` with the masters as fixed points. |
| `MVAR` | `unds`, `undo` and `strs` (underline thickness and position, strikeout size) when the family's underline varies; never the heights or line metrics. |
| other | `name` (instance names, axis name; the style names follow the **default instance**, e.g. `SemiBold`, not the Regular / Bold the weight number alone would give), `OS/2` (`usWeightClass` = default weight, `usWin*` = the family extent), `cmap`, `hhea`, `hmtx`, `post`, `gasp`, `prep` as for a static TTF. |

## Weight map and metrics (`avar`, `MVAR`)

Masters interpolate linearly, but the stem of the calibrated weights does not grow linearly with the weight number
(docs/WEIGHTS.md, 4.1: 0.72 / 1.00 / 1.22 / 1.44 / 1.65 / 1.88 / 2.12 for 300 .. 900). `Variation::tuning`
(`WeightTuning`, filled by the importer, `instance::weight_tuning`) carries two things that the variable font and the
static instances both read, so they agree:

* **`weight_map`** (`avar`). Between two masters `a < b` the user weight `u` is interpolated at the design position
  `a + (b - a) * (m(u) - m(a)) / (m(b) - m(a))` with `m` the calibration curve. The stem of every weight therefore lands on
  the curve whatever the masters are (error 0.0% between two measured masters; without the map up to 1.3% between
  Regular and Black, and the planner added extra masters for it). The map is exact when sampled at the masters and the
  hundreds (the curve is linear in between) and is written as `avar` points on the `F2Dot14` grid, masters being fixed
  points (`WeightTuning::avar_points`). A design that is the identity (all weights are masters) gets no `avar`. The
  shape is independent of what the masters are: drawn, synthesized, any font type.
* **`line_scale`** (`MVAR`). The underline and strikeout thickness grows with the stem. Measured on this Mac's
  families (Verdana, Tahoma, Times New Roman, Arial, Trebuchet, Georgia, Futura Condensed, Courier New; Apple's own
  families keep it constant) the thickness rises by 0.16 to 1.2 (median 0.45) units per unit of stem growth, so a master's
  thickness is `t0 + 0.45 * (stem - stem0)` using the **measured** stem of that master (a master whose growth was
  held back keeps a thinner line), kept within 0.55x and 2.5x of the base's and above 1.2% of the em. The underline
  position moves by half the thickness change (the top edge stays); the strikeout position stays (centred on half the
  x-height) and its size equals the underline thickness. `MVAR` holds `strs`, `undo`, `unds` in binary tag order;
  ascent, descent, line gap, x-height and cap-height are never in it.

`instance_font` uses `WeightTuning::design_t`: the user weight is snapped to the `F2Dot14` grid, run through the same
`avar` points, snapped again and used as the share between the two bracketing masters. A static instance at weight `w`
is therefore the variable font pinned at `w`, not only at the masters. Advances at the half-unit (a real tie) can differ
by one unit between engines because each rounds its own way.

### Static TrueType instances are evaluated from the variable font's masters

The cubic to quadratic conversion is data dependent (piece count, control points, implied on-curve points), so a static
font converted on its own would not have the variable font's point structure, and on a flat curve half a unit of
difference becomes a large horizontal offset. The static TrueType (`.ttf`, `.woff`, `.woff2`, `.eot`) of a multi-weight
family is therefore never converted again: `build_weights` converts every glyph of every master once
(`QuadMasters::convert`, the conversion below), writes the variable font from it
(`build_variable_ttf_with_quads`), and `build_ttf_instance` writes each static instance from the same points: master
`a` plus `t` times (master `b` minus `a`), rounded to whole units, at the share `t` of `instance_bracket`. At a master
the points are that master's quadratic points; between two masters they are what an engine computes for the variable
font, to within the half unit of the rounding. No on-curve point is dropped, so the point count, the on/off pattern and
the contour ends equal the variable font's, for every glyph of every font type. A glyph whose masters cannot be paired
(different contours or segments: an error for the variable font) is converted from the instance's own outline, only
when no variable font is built. `usWinAscent/Descent` come from the same points (`QuadMasters::win_extent`).

The static OpenType/CFF files (`.otf`) keep the cubic outlines interpolated at the same share: they stay the true
design, and differ from the variable font only by its quadratic approximation (at most about 1.1 units measured on the
corpus, tolerance 0.5 per piece).

## Compatible quadratic conversion

TrueType needs quadratic curves, the masters are cubic. Converting each master on its own would give
different point counts, which `gvar` cannot express. The converter therefore decides the quadratic
structure once per cubic segment:

1. For each cubic segment, find the smallest piece count `n` (at most 8) such that every master's
   segment, split at uniform parameter steps into `n` pieces with one quadratic per piece, stays within
   `tolerance` of the original (two-sided distance, so the control point placement matters, not equal
   parameters). The segment gets the **largest** `n` over all masters.
2. Each piece becomes one quadratic whose control point is the intersection of the end tangents (a
   least-squares fit when the tangents are parallel). On-curve points are never dropped, so the point
   structure is identical in every master.
3. Contour clean-up (removing degenerate segments, choosing the start point) is decided on the default
   master and applied to all masters alike.

The importer guarantees identical contours, segments and point structure across masters; a mismatch is
reported as an error naming the glyph and master. `compatible_master_points` (hidden from the docs) exposes the
resulting points for tests.

## Variation model

A port of the fontTools `VariationModel` for one axis.

* Locations are normalised: default maps to 0, min to -1, max to +1 (values rounded to the F2Dot14 grid).
* Each non-default master gets a region `(start, peak, end)`: `peak` is its own location, `start` is the
  neighbouring master towards the default (or the default itself), `end` is the outermost master on that
  side. A default in the middle of the axis therefore gives one region per side.
* Deltas are computed in master order of distance from the default. Each master's delta is its value minus
  the rounded sum of the contributions of the masters already processed, so rounding errors do not
  accumulate and every master reproduces to within 0.5 font units. Intermediate weights interpolate
  piecewise linearly between the masters.

## Kerning variation

Pairs are collected from every master. A pair that is missing in a master counts as value 0 there. The
default master's value is written as the ordinary `XAdvance`; when the value differs in another master the
record also gets a device table whose delta set holds one delta per region. The deltas live in the
`ItemVariationStore` in `GDEF`, using the same regions as `gvar` so a font has a handful of regions in total.
Class layouts keep their classes (the class matrix cells carry the device tables); pairs that only exist
in some masters become exceptions. If every master has identical kerning no `GDEF` store is written.

## Name IDs and STAT

* 1-6 as in the static font (family, subfamily, unique ID, full name, version, PostScript name).
* 16/17 typographic family / subfamily when the default style is not a plain RIBBI style.
* 256 and up: the weight axis name and one ID per distinct instance name (`Light`, `Bold`, ...). Both
  `fvar` instances and `STAT` axis values refer to these.

Static instances produced by `instance_font` (for example subfamily `Light`, weight 300) use the same
naming rules as the static builder: RIBBI styles (Regular, Bold, Italic, Bold Italic) go into names 1/2 and
`fsSelection` / `macStyle`; any other weight name gets family `"Family Light"` in ID 1, subfamily `Regular`
in ID 2, and the typographic pair in IDs 16/17. `OS/2.usWeightClass` is the instance weight.

## Validator codes

`validate()` runs these checks only when the font has variation tables. The existing MF09x / MF10x checks
are unchanged.

| Code | Severity | Meaning |
|---|---|---|
| MF110 | Error | variation tables without `fvar`; `fvar` does not parse, has no axes, has `min <= default <= max` violated or a duplicate tag; axis count of `gvar` / `avar` / a store disagrees with `fvar` |
| MF111 | Error | `fvar` instance coordinate outside the axis range, wrong coordinate count, name ID missing in `name` |
| MF112 | Error / Warning | `STAT` malformed, names a missing name ID or axis index, bad `elidedFallbackNameID`; an `fvar` axis with no STAT design axis (Warning) |
| MF113 | Error / Warning | `avar` axis-map count, ordering or shape wrong; missing -1/0/1 fixed points (Warning) |
| MF114 | Error | `gvar` glyph count != `maxp.numGlyphs`, axis count, shared tuples, data offsets not ascending |
| MF115 | Error | `gvar` glyph data: tuples do not decode, point numbers unsorted or >= glyph points + 4, a dense tuple with the wrong number of deltas, bad region order |
| MF116 | Error | `HVAR` / `MVAR` malformed, or a mapping / record points at a delta set that does not exist |
| MF117 | Error | `GDEF` `ItemVariationStore` malformed (regions, region indexes, delta rows) |
| MF118 | Error | `GPOS` `VariationIndex` references a missing delta set, or `GDEF` has no store |
| MF119 | Warning | `fvar` without `gvar`, CFF-flavoured `fvar`, `OS/2.usWeightClass` != `wght` default |
| MF160 | Error / Warning | `MVAR` value tag repeated or records not in binary tag order (Error), tag not in the registry (Warning) |
| MF161 | Error / Warning | `MVAR` drives underline / strikeout thickness below 1 unit, ascent <= 0, descent >= 0, x-height or cap-height <= 0 at an axis extreme (Error), a line thicker than a third of the em (Warning); unset base values (0) are not judged |
| MF162 | Warning | the named instance at the default weight is not what the font calls itself (name IDs 17 / 2), or `OS/2.fsSelection` BOLD disagrees with name ID 2: the variable font must be named after its default instance |
| MF163 | Warning | an `fvar` instance has no `STAT` axis value, or `STAT` names the weight differently (`Bold Italic` and `Bold` count as the same weight; all plain names count as one) |

## Verification

`crates/myfonty-e2e/scripts/vf_check.py` (driven by `crates/myfonty-e2e/tests/vf_parity.rs` for the geometric sans, every
font type of `typefixtures.rs` with automatic and with forced weights, and the italic pair) checks, with fontTools'
instancer, HarfBuzz (`hb-shape`) and OTS:

* the stem of the variable font pinned every 50 weight units follows the calibration curve between the named weights
  (error 0.00% between named weights; 0.3 to 0.7% against the absolute calibration of a synthesized family);
* every named weight: the pinned variable font and the static file have the same advances, outlines within 1.5 units
  (Hausdorff over the first glyphs), the same point structure in every glyph and coordinates equal to the pinned font's
  within the rounding (half a unit), `OS/2`, `hhea`, `post` underline / strikeout, bold bits and names;
* `hhea`, `OS/2` typo and win metrics and `sxHeight` / `sCapHeight` are identical in every static font and the variable
  font; `H` and `x` do not change height with the weight;
* HarfBuzz advances: the variable font at the named weights equals the static font, at in-between weights equals the
  instancer (kerning excluded);
* the italic variable font has the same axis, `avar` and `MVAR` as the upright one, a caret slope that matches
  `post.italicAngle`, the italic bits.

Tests are in `crates/myfonty-sfnt/tests/variable.rs` (fixtures built in-process) and
`tests/py/check_variable.py`. Set `MYFONTY_PYTHON` to a Python with fontTools, `opentype-sanitizer`
and `uharfbuzz` (or `hb-shape` on the path), and `MYFONTY_REQUIRE_PYTHON=1` to fail instead of skip.

* fontTools loads and decompiles every table with no warnings, and re-compiles it.
* The fontTools instancer reproduces each master within 1 unit and an intermediate weight within the
  expected interpolation error, with and without `HVAR`; kerning is compared the same way.
* HarfBuzz `hb-shape --variations=wght=...` gives the expected advances and kerning.
* OTS accepts the font.
* skrifa / read-fonts interpolate outlines, advances and kerning at the masters and at midpoints.
* Fixtures: 3 uneven masters (300 / 400 / 900, default in the middle), 2 masters with the default at an end,
  400 + 100 + 700, kerning that differs per master (pairs and class layouts), a glyph with no contours, flat
  glyphs (no variation data), and a 3000-glyph font with enough pairs to need Extension lookups.

## Size

For the test font (53 glyphs, 3 masters, about 1500 kerning pairs per master):

| | bytes |
|---|---|
| variable TTF | 7 676 (glyf 1 664, gvar 1 886, GPOS 1 564, GDEF 138, HVAR 164, fvar 76, STAT 84, name 807) |
| the three static TTFs | 38 844 |

The variable font is about one fifth of the sum of its masters. Kerning stays compact because class
layouts carry the variation in the class matrix rather than per glyph pair.

## Limitations

* TrueType outlines only: no variable OTF / CFF2.
* One axis (`wght`). The weight map is the calibration curve of docs/WEIGHTS.md, not a per-design fit: drawn masters
  whose stems are far from the curve still interpolate between their own stems, only the shape between them follows it.
* Masters must share contour and segment structure (the importer guarantees it); anything else is an error.
* Cubic to quadratic conversion is bounded by `tolerance` per master, and the segment piece count is capped at 8.
* No hinting: `prep` only enables the usual smart dropout control, and `gvar` carries no `cvar`.
