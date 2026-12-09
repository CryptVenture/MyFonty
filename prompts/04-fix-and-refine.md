# Prompt 4: fix and refine (QA of the sheet, repairs, consistency)

Image generators get most of a sheet right and a few glyphs wrong. These prompts repair single glyphs and harmonise a
set without regenerating everything, so the glyphs that were already good stay exactly as they are.

## 4a. Audit a generated sheet

Attach the contact sheet and [glyph-set.md](glyph-set.md).

````text
Audit the attached contact sheet against the attached glyph list (section 1 is the expected order, 16 per row).
Do not generate any image. Go row by row and report, in a table with columns Row, Col, Expected, Found, Problem:
- every cell that is empty, doubled or holds a different character than expected;
- every glyph that is malformed (broken or merged strokes, wrong or missing accent, wrong counter, unreadable);
- every glyph whose stroke weight, width, terminals, corners or proportions break from the rest of the set;
- any extra element that does not belong (labels, lines, grid, shadow, tint, text);
- glyphs touching a cell edge or a neighbour, and baselines that wander along a row.
Then give: the total number of problem cells; the 10 most serious; and, for each problem cell, a one-sentence fix
instruction I can paste into a repair prompt. If you cannot tell for certain, say "unsure" and why. Do not claim
the sheet is correct unless you checked every cell.
````

## 4b. Regenerate a few glyphs in the same style

Attach the good contact sheet as the style reference.

````text
The attached contact sheet is the reference typeface. Draw ONLY these characters, in exactly the same style, weight,
contrast, terminals, corner treatment and proportions as the reference: [LIST, e.g. "g, Q, @, ß, Å"].
Layout: a single row of equal square cells, one glyph per cell, in the order I listed them, each glyph centred in its cell,
at exactly the same scale as in the reference sheet (a capital is as tall as the reference capital), on the same invisible
baseline at 72% of the cell height from the top, with at least 12% empty space around every glyph.
Pure black (#000000) shapes on pure white (#FFFFFF), nothing else: no text, labels, guidelines, grid lines, decoration,
shadows, outlines or colour. Output only the image.
````

Trace the repaired glyphs with [prompt 2](02-illustrator-trace-and-export.md) as a short sheet (change the grid size and
give it the glyph list), using the same scale you used for the main sheet: ask the assistant to take the capital height
from the main sheet's scale factor, not from the new sheet.

## 4c. Make one glyph match the family

Attach the full sheet and a crop of the one glyph that looks wrong.

````text
In the attached reference sheet, the glyph [X] (row [R], column [C]) is inconsistent with the rest: [stems too thin /
terminal too sharp / counter too small / too wide ...]. Redraw only that glyph so it matches the family exactly. Keep its
height, baseline and approximate width. Same output rules as before: black on white, one glyph, centred in a square cell,
no text, guidelines or decoration.
````

## 4d. Review the vector glyphs (before building)

Attach three or four exported SVGs (for example `U+0048.svg`, `U+006F.svg`, `U+0067.svg`, `U+00C4.svg`) and, if you can, a screenshot of the contact sheet of
all exports.

````text
These SVG glyphs were traced and exported for the MyFonty font builder. Check them against these rules and report each
rule as OK, FAIL or unknown, with the evidence:
1. Every file has a viewBox "0 0 W 1000": height exactly 1000, width W equal to the ink width.
2. Capitals (H, E, I) span y=100 to y=800; the baseline is at y=800; lowercase descenders go to y=1000.
3. All shapes are filled black; there is no stroke, no white fill, no gradient, no clip-path, mask, filter, text or image.
4. Counters are holes in the same compound path, not white shapes on top.
5. The number of anchor points is reasonable (no thousands of tiny segments on a smooth curve) and corners are crisp.
6. There is no tiny speck outside the glyph, and no off-by-a-few-units edge on flat-bottomed glyphs.
List any file that breaks a rule and the exact change needed.
````
