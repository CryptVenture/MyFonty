# NeuRounded: demo project

A complete, ready-to-build MyFonty project: a rounded sans-serif drawn as 223 SVG glyphs
(Latin letters, digits, punctuation, accented letters, symbols and the `f_i` / `f_l` ligatures),
with its project file `NeuRounded.toml`. It is released under the MIT licence, like MyFonty.

The project asks MyFonty to detect the drawn weight and to make the other weights
(Light to Black) automatically, plus matching italics and a variable font.

## Build it

From the repository root:

```sh
myfonty build -c NeuRounded/NeuRounded.toml
```

Or open `NeuRounded/NeuRounded.toml` in the MyFonty desktop app (**Open project**) and press **Build**.

The fonts, CSS and specimen page are written to `NeuRounded/dist/` (not tracked by git):

- static TTF, OTF, WOFF and WOFF2 for every weight, upright and italic
- `NeuRounded-VF` and `NeuRounded-Italic-VF`, the variable fonts
- `NeuRounded.css` and `NeuRounded-specimen.html`, to see the family in a browser

## What to look at

- the glyph file names: `U+0041.svg` for `A`, `f_i.svg` for the ligature; see
  [docs/GLYPH-NAMING.md](../docs/GLYPH-NAMING.md)
- `[synthesis]` and `[italic]` in the project file, and [docs/WEIGHTS.md](../docs/WEIGHTS.md) and
  [docs/ITALICS.md](../docs/ITALICS.md) for how the extra weights are made
