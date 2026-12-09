# Prompt 1: the glyph contact sheet

Generates **one image** that holds every glyph of [the glyph set](glyph-set.md), drawn in a single consistent style, with
nothing else on the sheet. Use it with an image-capable model (any current image generator or a chat model with image
output). The result is traced in [prompt 2](02-illustrator-trace-and-export.md).

How to use it: fill in the four values in `STYLE` (or run [prompt 0](00-design-brief.md) first and paste its output),
paste the whole block below into the generator, attach nothing else. Keep the aspect ratio the settings below ask for.

## The prompt

````text
Create ONE image: a type specimen "contact sheet" containing the complete character set of a font, drawn as flat,
pure black solid shapes on a pure white background, as a strict grid of equal square cells.

THE FONT'S STYLE
- Description: [DESCRIBE THE STYLE IN 2-4 SENTENCES. Example: "A friendly, geometric rounded sans-serif with monoline
  strokes, circular bowls, round terminals and a generous x-height."]
- Weight: [THIN / LIGHT / REGULAR / MEDIUM / BOLD / BLACK]. Stroke thickness is identical for every glyph that has the
  same role, and vertical strokes are consistently thicker or thinner than horizontal strokes in the same way everywhere.
- Case and proportions: [e.g. "normal upper and lower case; lowercase x-height about 72% of the cap height"].
- Slant: [UPRIGHT. If this is an italic sheet: "slanted 12 degrees to the right, every glyph at the same angle"].
- Details that must repeat on every glyph: [terminal shape (round / flat / angled / sheared), corner treatment (sharp /
  rounded), contrast, serif shape if any, dot shape for i, j, punctuation].

THE GRID
- 16 columns and 14 rows = 224 equal square cells. The image is square. 223 glyphs; the last cell (row 14, column 16)
  stays empty.
- Place exactly ONE glyph in each cell, centred horizontally, in the order given in GLYPHS below (left to right, top to
  bottom). The cells are invisible: do NOT draw cell borders, grid lines, boxes, rules or dividers of any kind.
- Equal margin around the whole grid, about half a cell.
- Every glyph is drawn at the SAME SCALE: a capital letter is the same height in every cell, an x-height letter is the same
  height in every cell. Never resize a glyph to fill its cell. Wide glyphs (m, w, W, M, @, Æ, æ, Œ, œ, %, ‰) simply take more of the
  cell; narrow glyphs (i, l, ., ,, !, |) take less. Leave at least 12% of the cell empty on every side so no glyph touches
  its cell edge or a neighbour.
- Inside every cell the baseline sits at the same height: 72% of the cell height down from the top of the cell. Capitals
  and digits stand on that baseline; lowercase letters stand on it; descenders (g j p q y Q ç ; , and similar) hang below
  it; accents sit above their letter. Round letters (O, o, c, e, S, s, 0, 3...) overshoot the baseline and the cap line very
  slightly, as in real fonts. Glyphs that sit by design off the baseline (hyphen, quotes, bullets, ° * ^ ~ ` ' " ¨ ´ ¸ ª º
  ¹ ² ³ and so on) keep their natural height relative to that same baseline and cap line.

WHAT THE IMAGE MUST CONTAIN: ONLY THE GLYPHS
- Absolutely no text other than the glyphs themselves: no title, no captions, no labels, no row or column numbers, no code
  points, no names, no watermark, no signature, no sample words.
- No guidelines: no baseline, cap-height, x-height, ascender or descender lines, no metric markers, no grid, no ticks.
- No decoration, no ornaments, no shadows, no outlines around shapes, no textures, no gradients, no anti-aliasing halos,
  no paper or background tint, no perspective, no mockup, no 3D, no colour.
- Flat pure black (#000000) glyph shapes on pure white (#FFFFFF) only. Crisp, clean, high-resolution edges, ready for
  vector tracing. Counters (the holes in a, e, o, B, 8 ...) are white and fully open.
- Each glyph is one clean solid shape (plus its separate pieces where the character has them, such as the dot of i, the
  two dots of a colon or umlaut, the accent over a letter, the bar of a percent sign). No overlapping stroke artefacts,
  no broken or fuzzy outlines.

GLYPHS, in this exact order, 16 per row, one row per line (each character is one glyph; "fi" and "fl" in the last row
are the two single ligature glyphs, each drawn as one connected glyph in one cell, not as two letters):
[PASTE THE SEQUENCE FROM glyph-set.md, SECTION 1]

QUALITY RULES
- Every glyph must be the correct, recognisable character, in the right row and column. Do not skip, repeat, substitute
  or invent characters. Do not swap similar characters (I, l, 1, |; O, 0; ' and `; - and ‐ and −).
- Design the whole set as ONE typeface: the same stroke weight, contrast, terminal shapes, corner radius, proportions
  and rhythm throughout. Accented letters use the same accents (grave, acute, circumflex, tilde, diaeresis, ring,
  cedilla, caron) in the same shapes and heights over every base letter; capital accents are at a consistent height that
  stays inside the cell.
- Distinguish look-alike glyphs clearly (capital I from lowercase l from digit 1 from |; capital O from digit 0).
- Punctuation and symbols are weighted to match the letters; quotation marks are proper curly or straight forms as
  the character calls for; the dashes are different lengths: hyphen < en dash < em dash; minus matches the plus sign width.
- Output only the image.
````

## Settings that matter

| Setting | Value | Why |
|---|---|---|
| Aspect ratio | 1:1 (square) | 16 × 14 cells are drawn as square cells; the top and bottom margins absorb the difference |
| Resolution | As high as the generator allows (4096 px or more if offered) | Tracing is only as good as the edges. At 16 columns, 4096 px gives 256 px per cell |
| Number of images | 1 | A single sheet keeps the style consistent. Ask for several only to pick the best |
| Seed | Keep it when the generator shows one | Re-running with the same prompt and seed reproduces the sheet while you adjust the style text |

## When one sheet is too much

A generator that gets 223 glyphs wrong (missing or garbled characters, repeated rows, merged cells) is better used on
smaller sheets. Use the same prompt and change three things:

| Sheet | Glyphs (from `glyph-set.md`) | Grid | Replace in the prompt |
|---|---|---|---|
| A | 1 to 94, Basic Latin | 16 columns × 6 rows (96 cells, the last 2 empty) | the grid paragraph and the glyph sequence |
| B | 95 to 188, Latin-1 Supplement | 16 columns × 6 rows (96 cells, the last 2 empty) | the same |
| C | 189 to 223, the rest | 16 columns × 3 rows (48 cells, the last 13 empty) | the same |

Keep the STYLE block word for word on all three sheets, and attach sheet A to the request for sheets B and C ("match
the typeface of the attached sheet exactly") if the generator accepts reference images. The tracing prompt accepts one
or several sheets.

## Checking the result before you trace it

1. Count the rows and columns: 14 × 16, last cell empty.
2. Read the sheet against the sequence, row by row. Missing, doubled or malformed glyphs are the usual faults.
3. Check that nothing was added: no labels, lines, grid, shadows or tints.
4. Check that the baseline is level along each row and capitals are the same height everywhere.

If a few glyphs are wrong, do not regenerate the whole sheet: use the repair prompts in
[04-fix-and-refine.md](04-fix-and-refine.md). If the whole sheet is wrong, adjust the style block, not the grid rules.

## Variations

* **Another weight of the same family** (Light, Bold, Black) or **an italic** for MyFonty's drawn masters: see
  [05-weights-and-italics.md](05-weights-and-italics.md). The grid, order and baseline rules stay identical so the sheets
  line up one to one.
* **A non-Latin set** (Greek, Cyrillic, Arabic, Hebrew, Devanagari, symbols, icons): replace the glyph sequence with your
  own list, keep the grid and baseline rules, and give each glyph a `U+XXXX.svg` name by code point. For scripts with
  joining forms (Arabic) draw the isolated form in the cell and list the joining forms as extra sheets with their own
  code points or names ([GLYPH-NAMING.md](../docs/GLYPH-NAMING.md)). For an icon font use cells of the same size and no baseline
  paragraph: each icon fills about 70% of its cell and is named by a private-use code point such as `U+E000.svg`.
