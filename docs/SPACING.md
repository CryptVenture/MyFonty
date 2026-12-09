# Spacing and kerning

MyFonty does not pad every glyph by the same fixed amount. After scaling and placement
(docs/PLACEMENT.md) it spaces each glyph **optically** and then kerns pairs. Code:
`crates/myfonty-import/src/spacing.rs` (bearings, size check) and `kerning.rs` (pairs).
Numbers below are font units for a 1000-unit em.

## 1. Research notes (what this is based on)

* **Sidebearings first, kerning second.** Good spacing is mostly the job of side bearings; kerning is
  the exception list for pairs whose shapes cannot be fixed by bearings (diagonals, overhangs,
  punctuation). If bearings are right, few pairs need kerning, and kerning classes keep the table
  small (<https://learn.scannerlicker.net/2014/05/02/tips-on-kerning/>,
  <https://en.wikipedia.org/wiki/Kerning>).
* **HT Letterspacer** (Huerta Tipografica) spaces each glyph by the *visual white area* beside it
  rather than fixed tables. Its parameters are *area* (target white area per side), *depth* (how far
  into open counters the measurement may reach, so `C E T V` do not get absurd bearings), *overshoot*
  and the sampling step; rules per glyph category (script, case, name) carry their own area and depth
  and a reference glyph (e.g. `H`) that defines the vertical zone
  (<https://github.com/huertatipografica/HTLetterspacer>). The README does not spell out the
  formula; the one used here is a re-derivation of the same idea (section 2).
* **Tim Ahrens** (Font Remix Tools: *Metrics Machine*, *Kern On*) and the ATypI panel on automated
  spacing/kerning: spacing strategies are built on equalising the optical area between neighbouring
  profiles for a set of reference pairs, then classes; automatic suggestions are a starting point and
  are sensitive to bad bearings (<https://atypi.org/presentation/automated-kerning-and-spacing-present-and-future>,
  <https://typedrawers.com/discussion/comment/64523>). Simon Cozens' notes on neural kerning discuss the
  same classic pair set and magnitude problem (<https://simoncozens.github.io/neural-kerning-log>).
* **GPOS pair adjustment** (`PairPos` format 1 = glyph pairs, **format 2 = class pairs**): left and right
  glyphs are grouped into classes with identical rows; a value is a signed advance change of the first
  glyph (<https://learn.microsoft.com/en-us/typography/opentype/spec/gpos#pair-adjustment-positioning-subtable>).
  Writers compress `Font.kerning` into classes; equal values for similar shapes make that effective.
* **Typical magnitudes** (1000 upm): `AV AW AY TA` -50 .. -110, `To Te Ty Yo Wo` -40 .. -90, `r.` `y.` `P.`
  -30 .. -70; text pairs between round and straight shapes are 0. Hence defaults `kern_threshold = 6`,
  `kern_limit = 300`, values quantised to 4 units.

## 2. Automatic side bearings (`spacing.mode = "auto"`)

Applies when the placement stage resolved `horizontal = ink` (tight-cropped artwork). With
`horizontal = frame` the designer's artboard bearings are kept (MF060 says so). `uniform` keeps the old
fixed `metrics.side_bearing`; `keep` leaves bearings exactly as placed.

1. **Profile.** Outlines are flattened (0.25 unit) and scanned on a fixed grid of 200 slices per em
   (`y = (k + 0.5) * upem / 200`, same grid for every glyph so pairs line up). Per slice the outermost
   left and right crossing of the outline is kept (counters are ignored; they are not visible from outside).
2. **Zone.** Lowercase (incl. accented, by NFD base): baseline .. x-height. Capitals and digits:
   baseline .. cap height. Punctuation, dashes and symbols: the glyph's own ink extent; brackets and
   slashes: baseline .. cap height. Parts outside the zone (ascenders, descenders, accents, overshoot) do
   not enter the area; if they protrude beyond the zone edge the bearing is reduced by the protrusion.
   (Table `CHAR_RULES`, then Unicode class; alternates follow their base letter.)
3. **Probe area.** Per side, `depth(y)` = distance from the zone's outermost ink to the outline at `y`;
   slices without ink count as the limit. Each is clamped to `depth` (default 15 % of the x-height,
   about 79 units). `P` = mean clamped depth over the zone.
4. **Target.** `target = share(kind) * reference * looseness * shape_factor(side)`; `reference` is the
   x-height for lowercase, else the cap height; `share`: lowercase 0.135, upper 0.118, digit 0.105, other
   punctuation 0.095, symbol 0.08, bracket 0.075, dash 0.06 (`KIND_TARGET`). The side shape (measured from
   the profile: *straight* when 60 % of slices are within 3.5 % of the zone height of the edge; *diagonal*
   when depth is linear in `y` (R^2 >= 0.85); *mixed*; otherwise *round*) scales the target (straight 1.0,
   diagonal 1.0, mixed 1.05, round 1.12; `SHAPE_FACTOR`).
5. **Bearing.** `sb = max(target - P, 0.15 * target)` - a stem keeps the full target, a round shape loses
   its corner area, `T V A` lose the open area up to `depth` but never fall below 15 % of the target. The
   bearing is relative to the *bbox*: `lsb = max(0, sb - protrusion)`.
6. `tracking` is added to both sides, then `lsb` is rounded to an integer and the advance is
   `round(lsb + ink_width + rsb)` (integer). Outline shifts happen in 0.01 steps (output grid kept).
7. `GlyphOverride.lsb` / `rsb` (font units, relative to the ink) replace the computed value; `advance`
   overrides keep the glyph as placed. The generated `space` stays at `space_width` (default 25 % em).

Overshoot is accounted for implicitly: a round glyph's `y` extremes beyond the x-height / cap zone are
outside the measuring band, so `o` is spaced like `n` plus corner area, not by its overshoot tips.

Result for the sample set: median lsb/rsb 37/33 instead of 50/50; stems around 50-60, rounds 30-40,
diagonals 8-20.

## 3. Automatic kerning (`spacing.kerning = "auto"`)

Spacing already equalises white area up to `depth`; kerning supplies what that limit left out.
For a pair `(L, R)` over the band shared by both zones (for small marks `. , : ; ' "`, which behave like
a wall, the band of the other glyph):

* per slice, the facing distance of each side is limited to `edge + d`; the pair's *extra* is the mean
  of `limit(Dk) - limit(D)` summed over both sides, with `D = depth` and `Dk = 2.4 * depth`;
* `kern = -0.9 * max(0, extra - 0.075 * x_height)` (the dead zone stops round/round corners from being kerned);
* never closer than `0.10 * x_height` at the nearest slice (so `TA` cannot touch);
* classic pairs (`AV AW AY AT LT LY PA RT TA TO Ty Te To Tr Ta VA Va We Wo Yo Ya r. r, ...`, table
  `CLASSIC`) are boosted 1.15 and use `kern_threshold`; other pairs need `2 * kern_threshold` (non-classic
  values are always computed from geometry, only the threshold differs);
* clamp to `kern_limit` (0 = off), quantise to `round(4 * upem / 1000)` units, drop zeros. `kern_limit` and
  `kern_threshold` are given for a 1000-unit em and follow `units_per_em` (at 2048 units the default limit is 614).

The class value comes from one representative pair, so every *member* pair is checked on its own: it keeps at
least the engine's clearance (`0.10 * x_height`) at its own nearest approach over every slice both glyphs share
(`AA` no longer inherits the value of `AV`, `fT` no longer kerns the hook into the bar). Letters of Latin
Extended, Greek and Cyrillic take part too; Cyrillic and Greek look-alikes (`А В Е К М Н О Р С Т У Х`,
`Α Β Ε Ζ Η Ι Κ Λ Μ Ν Ο Ρ Τ Υ Χ`, ...) use the classic table of the Latin letter they resemble.

Glyphs are grouped into left and right **classes** by a coarse signature of their facing profile (6 samples,
quantised to upem/8, zone, wall flag); a value is computed once per class pair (a classic pair is preferred
as representative) and applied to every member, so the sfnt writer gets regular rows. Accented variants
(`Eacute`) inherit the base letter's kerning on both sides. Only ASCII letters, digits and `. , : ; ! ? ' " - ( ) / &`
and typographic quotes/dashes are computed; glyphs without ink never kern.

**Manual pairs** (`[[kerning]]`: `left`, `right` as `A`, `U+0041` or a glyph name, `value`) are merged
afterwards: they replace automatic values, `0` removes a pair, an unknown glyph gives `MF061`. The result
is sorted by glyph names (`Font.kerning`), deterministic. `kerning = "off"` keeps manual pairs only.

### 3a. Kerning of synthesized weights

Every synthesized master is kerned from *its own final outlines and advances* (after growth and re-spacing), never
from the base geometry: the engine runs on the master and its pairs are restricted to the base's pair list. The
variable font carries these per-master values as `GPOS` variation (`VariationIndex` devices over the `GDEF` store,
see VARIABLE.md); static instances between two masters interpolate the pair values linearly, exactly like the
variable font does, so a pair never needs a value at a weight no master has.

**Manual `[[kerning]]` pairs are base-weight values.** They are applied unchanged in every weight (they are
optical corrections of the white between two shapes, and the white between shapes is what the re-spacing of
each weight already re-derives); a pair set to `0` is removed in every weight. Where a heavier weight would make
the same value touch, the safety net below loosens it for that weight and the summary says how many manual pairs it
had to change. In the base weight a manual pair is never changed.

### 3b. Kerning safety net (every master)

After the pair table of a master is final, *every letter x letter pair of the font* (letters and digits, capped at
700 glyphs, plus any other pair in the table) is checked at its real distance (advance + kerning): per horizontal
slice (`upem / 200`) the facing ink of the two glyphs is measured and the nearest approach must stay above

* `max(1.2% em, 0.18 * stem)` (never above 5% em), where `stem` is that master's measured stem, and
* for a weight heavier than the base: 85% of the same pair's gap in the base weight (real families keep the white
  between letters nearly constant while the stems grow: measured on Arial / Arial Bold / Arial Black, Verdana,
  Tahoma and Trebuchet, 0.85-1.05 of the regular gap for most pairs). This correction is at most 3% em per pair and
  ignored below 0.4% em; a bigger difference is the shape's doing, not the weight's.

A pair that comes closer gets its kerning *raised* just enough (never beyond +20% em); pairs that were not in the table
are added with a positive value. Two safeguards keep designs intact:

* **Contact that exists in the base weight is intended.** A pair that touches or overlaps in the base master (a
  connected script, deliberate ligature-like contact) is not repaired in the other weights. In the base master itself,
  a design where more than 8% of the lowercase pairs touch is treated as connected and left as drawn (`MF151`).
* Manual pairs of the base master are never touched in the base.

One summary per weight is reported (no per-pair lines): `MF150` (info) says how many pairs were loosened, the minimum
gap in units and as a share of the stem, how many were not in the table before, how many manual pairs changed and the
largest change; `MF152` (warning) appears when a pair still comes closer than allowed after the largest permitted
correction (the side bearings of that weight are too tight for it). The net also runs when `spacing.kerning = "off"`
for synthesized weights (it only ever loosens, and only to prevent contact); it only runs for the base master when
`kerning = "auto"`. Synthesized italic weights go through the same net with the italic default as the pair list;
their summary is not reported.

**Weights between the masters.** Static instances and the variable font interpolate outlines and kerning between two
masters, and the nearest approach of a pair is not linear in that interpolation (a hook moves past a diagonal on the
way): a pair that is clear in both masters can touch in between (measured: `fY` of the WebVentures sans touched at
wght 400 and 500 although both neighbouring masters were clean). After all masters exist, every instance weight that
is not a master is interpolated (`instance_font`, the very font the static output uses), run through the net
(contact only), and the missing amount is added to the kerning of *both neighbouring masters* so that the
interpolated kerning is raised by at least that much anywhere between them (`MF153`). The variable font therefore
reproduces the static instance at every weight, and only a few exotic pairs (hooks, diagonals) are affected.

`crates/myfonty-e2e/scripts/kerning_check.py` (run by `tests/kerning_sanity.rs`) measures the same things
independently from the built fonts with fontTools: no kerned pair overlaps, no new overlap versus the default
weight, values within 30% em, `A V` / `V A` kerned closer, and the variable font instanced at every weight and at the
midpoints reproduces the static kerning.

## 4. Size sanity check (MF063)

Each glyph's ink box is compared with tolerant per-class ranges (`SIZE_RULES`: capitals 0.82-1.22 of the cap
height, lowercase of the x-height / ascender / x-height + descender, digits, bracket aspect <= 0.7, marks no
taller than 0.4-0.9 cap) using the *placed* sizes. Outside the range the glyph gets `MF063` ("expected ~H,
found W x H - check the file name or set glyphs.<stem>.scale/align"). Glyphs with a `scale` override are skipped.

## 5. Parameters (`[spacing]`)

| Key | Default | Meaning |
|---|---|---|
| `mode` | `auto` | `auto` / `uniform` (old fixed bearing) / `keep` |
| `looseness` | 1.0 | multiplies every target (1.2 looser, 0.85 tighter) |
| `depth` | 15 | probe depth, % of x-height |
| `tracking` | 0 | units added to both bearings of every glyph |
| `kerning` | `auto` | `auto` / `off` |
| `kern_threshold` | 6 | smaller automatic pairs are dropped |
| `kern_limit` | 300 | automatic pairs are clamped (0 = no clamp) |

## 6. Data exposed

`ImportResult.spacing: SpacingReport { glyphs: Vec<GlyphSpacing { name, lsb, rsb, advance, source }>,
median_lsb, median_rsb }` (font units; `source` is `auto`, `uniform`, `keep` or `override`; `name` is the
file-derived glyph name before de-duplication). Public API: `spacing::{Ctx, Profile, SideMeasure, categorize,
measure, apply, check_sizes}`, `kerning::build`.

## 7. Diagnostics

| Code | Severity | Meaning |
|---|---|---|
| `MF060` | info | spacing summary (mode, looseness, depth, tracking, median lsb/rsb) |
| `MF061` | warning | manual kerning pair names an unknown glyph; ignored |
| `MF062` | info | kerning summary (pairs, manual overrides) |
| `MF063` | warning | glyph looks mis-sized or mislabeled |
| `MF064` | info | more kerning pairs than the legacy `kern` table holds; TrueType keeps GPOS only |
| `MF150` | info | kerning safety net, one per weight: pairs that came closer than allowed were loosened (counts, minimum gap, largest change) |
| `MF151` | info | kerning safety net skipped: the design is connected (script-like), its contact is intentional |
| `MF152` | warning | pairs still closer than allowed after the largest permitted correction (bearings of that weight too tight) |
| `MF153` | info | kerning safety net for the weights *between* masters: pairs that would touch when interpolated were loosened in the neighbouring masters |

`MF154`-`MF159` are reserved for further kerning diagnostics.

## 7a. Synthesized weights

A synthesized weight does not run the optical engine again: its bearings are the base's, moved per side class with
the stem like real families do (docs/WEIGHTS.md section 4.3), and its pair kerning is recomputed on its own geometry
(3a, 3b).

## 7b. Italics

A synthesized italic is spaced again after the slant by the same engine (bearings and kerning of the sheared
shapes) for letters, digits and symbols of standalone scripts; marks, joined and Indic scripts, CJK and icons
keep their advance. See [ITALICS.md](ITALICS.md).

## 8. Limitations

* Profiles use the outer silhouette; scripts with marks above/below that matter (Arabic, Indic) and
  non-Latin kerning are not handled (no kerning outside ASCII letters/digits/punctuation).
* Shape categories are measured, not looked up; unusual designs may need `lsb`/`rsb` overrides.
* Only horizontal, left-to-right pair kerning; no contextual kerning, no kerning of italic/overhang
  glyphs across the baseline band outside the shared zone.
* Constants (targets, damping) were tuned on one heavy rounded sans; use `looseness` for other weights.
* The safety net measures the nearest horizontal approach per slice of the outer silhouette: it does not
  see a counter-form that two glyphs share (an `o` tucked under a `T` bar is judged by the slices they have in
  common, not by the vertical distance to the bar), and a kerning value is one number per pair for the whole
  word: contextual or mark positioning is not covered.
