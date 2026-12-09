# Prompts

Ready-made prompts that speed up the creative side of making a font for MyFonty: from an idea, to a contact sheet
of all the glyphs, to tidy named SVG files, to a finished, licensed font family. Copy a prompt, fill in the `[BRACKETS]`,
paste it into the tool named in the file. They are plain Markdown on purpose: nothing here is executed.

```
idea  ->  00 design brief  ->  01 contact sheet (image model)  ->  02 trace + export (Illustrator)
                                       |                                   |
                                04 fix and refine  <---------------  check the result
                                                                           |
        05 weights and italics  ->  03 build with MyFonty  ->  06 metadata and licence  ->  07 troubleshoot
```

| File | Use it for | Give it to |
|---|---|---|
| [glyph-set.md](glyph-set.md) | The master list: 223 glyphs, grid positions, file names (`U+XXXX.svg`) | Reference for every prompt |
| [00-design-brief.md](00-design-brief.md) | Turn an idea into a design brief and the style block for the contact sheet | A chat model |
| [01-contact-sheet.md](01-contact-sheet.md) | One image holding every glyph: black on white, no labels, guidelines or decoration | An image generator |
| [02-illustrator-trace-and-export.md](02-illustrator-trace-and-export.md) | Trace to black and white, expand, remove the background and white areas, group each glyph, export one correctly named and laid-out SVG per glyph | An AI assistant that drives Illustrator |
| [03-build-with-myfonty.md](03-build-with-myfonty.md) | The build command or `myfonty.toml` for your project | A chat model with the MyFonty docs |
| [04-fix-and-refine.md](04-fix-and-refine.md) | Audit the sheet, redraw single glyphs, make a glyph match the family, check the SVGs | Image model / chat model |
| [05-weights-and-italics.md](05-weights-and-italics.md) | Drawn Light/Bold/Black and italic sheets that line up with the Regular; what to draw vs synthesize | Image model / chat model |
| [06-metadata-and-licence.md](06-metadata-and-licence.md) | Names, copyright, licence, vendor ID | A chat model |
| [07-troubleshoot-the-build.md](07-troubleshoot-the-build.md) | Explain build messages and fix them | A chat model with the MyFonty docs |

## The conventions that tie them together

These are what make the output of one step the input of the next. Every prompt repeats them where it matters.

* **Glyph order and names** come from [glyph-set.md](glyph-set.md): 16 columns, left to right, top to bottom; files named `U+XXXX.svg`
  (`f_i.svg` and `f_l.svg` for the ligatures).
* **One scale and one baseline.** All glyphs share one scale (capital height 700 of a 1000-unit em). Artboards are
  **1000 units tall with the baseline 800 from the top**, and **as wide as the ink**. MyFonty then reads the baseline from the
  artboard and spaces the letters optically. This was checked against the app: it reports `vertical=frame,
  horizontal=ink, scale=1.0`, puts capitals at 700 and the descender at -200, and keeps accents that rise above the artboard.
* **Pure black on white, fills only.** Counters are holes, not white shapes. Strokes are expanded to outlines.

## Be honest with the tools

Image generators do not reliably draw 200+ glyphs in one go, and a trace can only be as good as the picture. Each prompt tells the
model to say what it could not do. Check the sheet (see 04a) before you trace it, and check the SVGs (04d) before you build.
The prompts were written against MyFonty's documented behaviour; the artboard rules were tested with the app, the
prompts themselves were not run through a particular generator or through Illustrator.
