# Prompt 2: trace the contact sheet in Illustrator and export one SVG per glyph

Give this to an AI assistant that can drive Adobe Illustrator (a scripting assistant, an agent with ExtendScript / UXP
access, or a chat model you are working with step by step). It takes the contact sheet from
[prompt 1](01-contact-sheet.md) and produces a folder of correctly named, correctly laid out SVG files that MyFonty
builds without any further configuration. The same steps work in Inkscape or Affinity Designer with that program's
trace and export commands; the artboard rules in the prompt are what matter.

Attach to the request: the contact sheet image(s), and [glyph-set.md](glyph-set.md) (the table in section 3 is how
glyphs are named). Fill in the values in `[BRACKETS]` or leave the defaults.

## The prompt

````text
You are working in Adobe Illustrator. Task: turn the attached glyph contact sheet into one clean vector SVG file per
glyph, named for the MyFonty font builder, in an export folder. Do the whole job, check your own work at each stage, and
tell me plainly about anything you could not do or are unsure of. Do not guess silently: when something does not match the
plan below, stop and report it.

INPUTS
- The attached contact sheet image: pure black glyphs on white, a grid of [16] columns by [14] rows, one glyph per
  cell, left to right and top to bottom, last cell empty. The grid lines are invisible. No labels or guidelines are on the sheet.
- The attached glyph-set.md. Section 3 is the table of what is in each position (row, column, glyph, file name). The
  glyph in position N is the Nth row of that table. [223] glyphs in total.
- Export folder: [~/Desktop/export]. Create it if it does not exist. Never write anywhere else and never delete or
  overwrite anything outside it.
- Em square: [1000] units. Cap height: [700] units. Baseline: [800] units from the top of the artboard.
  (These match MyFonty's defaults; change them only if I tell you to.)

STEP 1. PLACE AND PREPARE
1. Create a new document in pixels. Place the contact sheet, embedded, at 100%, without scaling or distorting it,
   and with the image alone on the artboard. Keep a copy of the original image on a locked, hidden layer.
2. Do not retouch the picture. Do not change its contrast or colours.

STEP 2. TRACE TO BLACK AND WHITE VECTORS
1. Image Trace with these settings (adjust only the threshold, and only if strokes get lost or merge):
   - Mode: Black and White. Threshold: start at 128; if thin strokes break, lower it; if glyphs fatten, raise it. Check the
     thinnest strokes and the smallest counters (inside e, a, 8, @) at 400% zoom before accepting.
   - Paths: high (about 90% or more). Corners: about 75%, lower for rounded designs and higher for angular ones.
     Noise: 1 to 2 px. Method: Abutting.
   - Output: Fills only. NO strokes. Ignore White: ON, so the white background is transparent rather than white shapes.
   - Snap Curves To Lines: OFF unless the design is made only of straight segments and arcs.
2. Object > Image Trace > Expand, so the result is real paths. Expanding must leave me no live trace object, no
   embedded image and no clipping masks.
3. Make sure the result is pure black (K=100 or #000000) shapes only:
   - No white-filled paths anywhere. White areas inside letters (the counters of a, e, o, B, 8, @ ...) must be genuine
     HOLES in a compound path, not white shapes laid over black. Test this: put a temporary coloured rectangle behind the
     artwork and confirm that the colour shows through every counter, then delete the rectangle.
   - No strokes, no gradients, no effects, no opacity below 100%, no blend modes, no live effects, no raster.
   - Delete the background: no white rectangle, no leftover image.
4. Clean up:
   - Remove stray specks and dirt (tiny shapes smaller than about [0.03]% of one cell's area that are not part of a
     character). Be careful: dots of i and j, periods, commas, colons, quotation marks, accents, the dots of umlauts and
     the bar and circles of % and ‰ are real glyph parts. List every shape you removed (count and size) in your report.
   - Merge overlapping shapes that belong to one stroke into one path (Pathfinder Unite) but never merge two different
     glyphs, and never merge a letter with its accent or dot into a single path if they are separate shapes in the
     design (they stay separate paths inside the same glyph group).
   - Remove redundant anchor points and tidy the curves lightly (Object > Path > Simplify with the lowest curve
     precision loss that still removes redundant points; about 98% to 100% precision). The design must not visibly
     change. Corners stay corners and smooth curves stay smooth.
   - Fix paths so every outer contour winds one way and counters the opposite way (a compound path made with the non-zero
     rule). A glyph must render the same with either fill rule.

STEP 3. SPLIT INTO GLYPHS AND CHECK THE COUNT
1. Work out the grid from the artwork: the glyphs are centred in equal, square, invisible cells. Cluster the shapes into
   one cluster per cell (pieces of the same character, such as the dot and stem of an i, or a letter and its accent, belong to
   one cell and one glyph). Use the cell pitch implied by the whole sheet (fit the 16 × 14 grid to the artwork), not a
   guess from one row.
2. Verify before going on. Report: the number of clusters found (it must equal [223]), the cell pitch, and the row and
   column of any cell where the count is wrong (a glyph split in two, two glyphs merged, an empty cell where a glyph was
   expected, a stray object). If the count is wrong, STOP and show me the problem cells instead of continuing.
3. Group the shapes of each cell into ONE group per glyph and name that group with its file name from the table (for
   example `U+0041`). Check every group against the table: the character in row R, column C is the one the table lists
   for row R, column C. If a glyph is clearly not the character the table expects (wrong, missing or malformed glyph),
   stop and list those cells. Do NOT rename a glyph to make the list fit.

STEP 4. ONE SCALE, ONE BASELINE
1. Find the baseline of each ROW: the median of the bottom edges of the flat-bottomed glyphs in that row (for example
   E F H I L T Z B D K M N P R x z in the letter rows; flat-bottomed digits and symbols in the others), excluding anything
   that is round or hangs below. Compare it with the baseline expected from the cell geometry (72% of the cell
   height from the top of the cell). If they differ by more than 2% of a cell, use the measured baseline and tell me.
2. Find ONE scale for the whole sheet: the median height of the flat capitals E F H I L T Z (from baseline to top edge)
   is [700] units; scale = 700 / that median. Apply this same uniform scale (the same percentage in x and y, keeping the
   proportions) to EVERY glyph. Never scale a glyph individually, never fit a glyph to its cell or artboard, never stretch.
   If the sheet has no capitals, ask me for the cap height before going further.
3. Round coordinates to 3 decimal places at export.

STEP 5. ONE ARTBOARD PER GLYPH, WITH THE SAME VERTICAL FRAME
For each glyph group make an artboard (or an isolated copy of the glyph on its own artboard) with these exact rules.
This layout is what lets MyFonty read the baseline and spacing; getting it right matters more than anything else in this task.
- Height: exactly [1000] units, for EVERY glyph, the same.
- Vertical position: the glyph's row baseline sits at exactly [800] units down from the top of the artboard. So capitals
  (700 high) reach the 100-unit line, lowercase descenders reach 1000 at the bottom, and round letters overshoot the
  baseline slightly. Keep every glyph's position relative to its own row's baseline exactly as drawn. Do not
  re-centre glyphs vertically and do not re-align a glyph to the baseline unless it is a flat-bottomed glyph that is
  more than 1% of the em off the row baseline (then tell me).
- Parts of a glyph that rise above the artboard top (tall capital accents such as Ä Å Ç Ã Ǻ) or hang below it must be left
  where they are, even if they leave the artboard. Do not shrink anything to fit and do not clip.
- Width: exactly the width of the glyph's visible shapes (the tight bounding box of the paths, no stroke weight, no
  extra margin). The artboard's left edge touches the leftmost point of the glyph and its right edge the rightmost point.
  MyFonty adds the side spacing automatically, so do not add side bearings or padding. For a glyph in several
  pieces (i, j, a colon, an umlaut, %, ‰, ligatures fi and fl) the width spans all its pieces.
- Origin: the artboard's top-left corner is (0, 0). The glyph's coordinates are measured from it.
- Do not add a background rectangle, frame, guide, label, or invisible helper object to the artboard.
- Keep one compound or group per glyph: nothing else on the artboard.

STEP 6. EXPORT
Export each glyph's artboard as its own SVG file into [~/Desktop/export]. File name: the file name from the table
(`U+0041.svg`, `U+0061.svg`, `U+00C4.svg`, `f_i.svg`, ...). Upper-case hex, at least four digits, exactly as in the table, extension `.svg`. One file per glyph. Never name a file after the
character itself (`A.svg` and `a.svg` would overwrite each other on macOS and Windows) and never add spaces,
numbers, row or column suffixes.
SVG options:
- SVG Profile: SVG 1.1. Fonts: Convert to outline (there should be no text anyway). Images: none.
- Styling: Presentation Attributes (no internal CSS classes). Object IDs: Minimal or Layer Names, not "Unique".
- Decimal places: 3. Minify: ON. Responsive: OFF (so `width`, `height` and `viewBox` are written and equal the artboard size).
- Include no XML comments or metadata beyond Illustrator's defaults if they cannot be switched off. Do not include
  slices, editing capabilities or Adobe extensions.
Each exported file must contain only: a `viewBox="0 0 W 1000"` that matches the artboard, one group (or paths), all
filled black with no stroke, no clipPath, no mask, no filter, no `<image>`, no `<text>`, no gradient.

STEP 7. VERIFY THE EXPORT, THEN REPORT
Open the export folder and check, then give me a short report with these items:
1. The number of files exported (it must equal [223]) and the list of file names that were NOT exported and why.
2. The artboard height of every file is exactly 1000 (list any exception), and the viewBox width of each file equals the
   width of its ink (list any exception greater than 0.5 unit).
3. Spot checks, with the actual numbers: for `U+0048.svg` (H), `U+0045.svg` (E) and `U+0049.svg` (I) the ink goes from y=100 to
   y=800; for `U+0070.svg` (p) it goes from y=[about 300] to y=[about 1000] (the descender reaches the bottom); round
   letters such as `U+006F.svg` (o) overshoot 800 by a few units at most.
4. Count of glyphs with holes (counters) and confirmation that the counters are holes, not white shapes.
5. Everything you removed, merged, scaled or measured differently from the plan, with numbers; and every glyph you doubt.
6. Do not claim the export is correct unless you checked it. If you could not check something, say so.
````

## What you get

A folder such as

```
export/
  U+0021.svg  U+0022.svg  ...  U+0041.svg  U+0042.svg  ...  U+0061.svg  ...  U+00C4.svg  ...  U+20AC.svg  ...
  f_i.svg  f_l.svg
```

with **1000-unit-tall artboards, baseline 800 units from the top, widths equal to the ink**. MyFonty reads that layout
as `vertical = frame, horizontal = ink, scale = 1.0` (reported in its `MF030` message), places every glyph on the
baseline, keeps capital accents that rise above the artboard, and spaces the letters optically. Build it:

```sh
myfonty build ./export --family "My Font" --weight 400
```

or open the folder in the desktop app. Next: [03-build-with-myfonty.md](03-build-with-myfonty.md).

## If the assistant cannot script Illustrator

Do the same steps by hand, one stage at a time, and use the assistant for the checks: ask it to review a screenshot of
the traced sheet, the grid fit, and the report of artboard sizes. The numbers that matter are: **artboard height 1000
for all glyphs, baseline at 800 from the top, cap height 700, width equal to the ink, file names from the table.**
The file name rule matters as much as the geometry: a wrong name is a wrong or missing character in the font.

## Notes

* **Why a shared height but a tight width.** MyFonty detects a shared artboard (all heights equal and the ink not filling
  it), so every baseline is known exactly, and ink-width artboards (width equal to the ink) mean "no designer
  side bearings": it computes balanced optical spacing and kerning for you. If you would rather set the spacing
  yourself, make each artboard as wide as the glyph's advance (the ink plus the side bearings you want) and MyFonty
  will keep your spacing.
* **Tracing quality limits.** Tracing a raster can never be better than the raster. If edges are soft or strokes broke, regenerate
  the sheet at a higher resolution instead of tuning the trace for a long time.
* **Other weights and italics** use the same procedure on their own sheets, one export folder per style:
  [05-weights-and-italics.md](05-weights-and-italics.md).
