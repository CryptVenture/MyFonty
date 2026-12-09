# Variable fonts

`myfonty_sfnt::build_variable_ttf(&Font, tolerance) -> Result<Vec<u8>>` writes one variable TrueType
font with a single `wght` axis from a `Font` whose `variation` field is `Some`. The default master is
`Font::glyphs` / `Font::kerning`; the other masters live in `Variation::masters` (see
`myfonty-model`). The static builders (`build_ttf*`, `build_otf`) ignore `variation` and their output
is byte-for-byte unchanged.

Not supported: variable OTF (CFF2), more than one axis, `avar` remapping, `MVAR` (the vertical metrics
are shared by all masters, so there is nothing to vary).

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
| `avar` | Not written: masters are placed linearly on the axis so no remapping is needed. |
| `MVAR` | Not written: no metric varies. |
| other | `name` (instance names, axis name), `OS/2` (`usWeightClass` = default weight), `cmap`, `hhea`, `hmtx`, `post`, `gasp`, `prep` as for a static TTF. |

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

## Verification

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
* One axis (`wght`); `avar` and `MVAR` are not written.
* Masters must share contour and segment structure (the importer guarantees it); anything else is an error.
* Cubic to quadratic conversion is bounded by `tolerance` per master, and the segment piece count is capped at 8.
* No hinting: `prep` only enables the usual smart dropout control, and `gvar` carries no `cvar`.
