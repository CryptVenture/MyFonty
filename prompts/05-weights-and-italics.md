# Prompt 5: more weights and italics

MyFonty can **synthesize** extra weights (and an italic slant) from your glyphs, and it can use **drawn** versions you
supply. Synthesis is fast and consistent; drawn masters look best at the extremes (Light, Black) and for a real italic
with its own letter shapes. These prompts produce drawn sheets that fit MyFonty's way of combining them.

The rule that matters: **a drawn weight is the same design, glyph for glyph.** Same glyph set, same grid, same file names,
same scale and baseline, and the same construction of each shape (same number of contours, holes in the same places).
MyFonty matches glyphs by name and repairs small differences between masters, but a glyph drawn with a different structure
(a two-storey `g` in the Regular and a one-storey `g` in the Bold) cannot be interpolated and stays at the Regular's outline.

## 5a. A drawn weight (Light, Bold, Black...)

Attach the finished Regular contact sheet as the reference.

````text
The attached contact sheet is the Regular weight of a typeface. Draw the SAME typeface in [LIGHT / BOLD / BLACK] weight.
- Every glyph in the same grid position as in the reference (16 columns by 14 rows, same order, same empty last cell).
- Same design: the same letter shapes, construction, proportions of the shapes, terminals and corner treatment, the
  same cap height, x-height, ascender and descender heights and the same baseline in every cell. Only the stroke weight
  changes: [Bold: vertical stems about [1.5] times as thick as in the Regular; Light: about [0.65] times], horizontal strokes change by a smaller
  proportion, as in a real type family; counters stay open; nothing collides.
- Glyph widths grow with the weight the way they would in a real family (a Bold is somewhat wider than a Regular).
  Keep each glyph in its cell, centred, at least 12% empty on every side.
- Every glyph keeps the same structure as in the reference: the same number of strokes, parts, dots and holes.
- Same output rules as the Regular sheet: pure black on pure white, flat shapes, one glyph per cell, NO text, labels,
  guidelines, grid lines, decoration, shadows, outlines or colour. Output only the image.
````

Trace and export it with [prompt 2](02-illustrator-trace-and-export.md) into its own folder, using **the same scale factor
as the Regular** (ask the assistant to reuse the Regular's cap height of 700 units and baseline of 800; the weight sheet
must not be rescaled on its own, or the Bold would come out smaller than the Regular).

Folder layout and build:

```
MyFont/
  Regular/   U+0041.svg  U+0042.svg  ...        (the base: its weight is --weight 400)
  Bold/      U+0041.svg  U+0042.svg  ...        (same file names)
```

```sh
myfonty build MyFont/Regular --weight 400 --master Bold:700:MyFont/Bold
```

MyFonty builds the variable font and every static weight. Any glyph missing from `Bold/` falls back to the Regular's
outline for that master and is reported, so a partial Bold folder still builds. See [docs/WEIGHTS.md](../docs/WEIGHTS.md).
You can mix: draw Bold and let MyFonty synthesize Light (`--master Light:300`) or add `--auto-weights` for the rest.

## 5b. An italic (or oblique) sheet

Attach the Regular sheet.

````text
The attached contact sheet is the upright (roman) typeface. Draw the matching ITALIC, for the same glyph set in the same
grid (16 columns by 14 rows, same order, same empty last cell).
- Style of italic: [OBLIQUE: the same shapes slanted [12] degrees to the right, only slightly corrected so the round
  shapes stay round / TRUE ITALIC: the italic forms a type designer would draw (narrower, a single-storey a, a
  simplified g, a cursive f, calligraphic terminals), slant [8 to 12] degrees to the right].
- Same cap height, x-height, ascender and descender heights and the same baseline in every cell. Same stem weight and
  contrast as the upright. Every glyph slanted at the same angle.
- Glyphs that have no italic form in a real font (digits are often just slanted; most punctuation is just slanted).
- Same output rules: pure black on pure white, one glyph per cell, centred, at least 12% empty on every side, NO text,
  labels, guidelines, grid, decoration, shadows or colour. Output only the image.
````

Trace and export it exactly as the upright: same artboard height 1000, baseline at 800, widths equal to the ink, same
file names (`U+0041.svg` ...) in a separate folder, for example `MyFont/Italic/`.

* **Slanted ("oblique") italics** can be synthesized by MyFonty from the upright, so you only need to draw an italic
  when you want true italic letter shapes.
* **Using a drawn italic folder:** the italic feature of MyFonty (synthesized italics, and an optional folder of drawn italic
  glyphs that it uses where they exist and fills the rest by slanting the upright) is described in
  [docs/ITALICS.md](../docs/ITALICS.md) when your version includes it. Until then, build the italic folder on its own as a
  separate font with `--italic` and a style name such as "Italic".

## 5c. Decide what to draw and what to synthesize

````text
I am making a font family with MyFonty. The Regular weight is drawn: [describe it in one or two sentences, and give the
stem thickness as a % of the cap height if you know it]. I want these styles: [Light ... Black, Italic ...].
For each style say whether I should (a) let MyFonty synthesize it from the Regular, (b) draw it, or (c) draw only the
parts that synthesis would get wrong. Base the decision on the design: contrast (does the design have thin hairlines
that would vanish when lightened?), stroke model (monoline or modulated), terminal and corner shapes, tight counters
that would close up when bolder, and whether the italic needs true italic forms. List the glyphs or glyph groups most at
risk in each synthesized style, and the order in which to draw things so that the family can ship in stages.
````
