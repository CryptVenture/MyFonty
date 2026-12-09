# Configuration reference (`myfonty.toml`)

A MyFonty project is one folder of SVG files plus, optionally, a `myfonty.toml` that describes the
font. The same settings exist in three places and always mean the same thing:

| Front end | How you set it |
|---|---|
| `myfonty.toml` | the keys documented below |
| CLI | flags that **override** the file (`myfonty build --family Foo`); see [CLI.md](CLI.md) |
| Desktop app | the **Settings** view, saved to `myfonty.toml` with *Save Project* |

Rules that apply to the whole file:

* **Every key is optional.** Missing keys take the default listed below, so the smallest valid file
  is an empty file.
* **Unknown keys are errors** (typos such as `famliy` are rejected with exit code 2, never ignored).
* **Relative paths** (`input.dir`, `output.dir`) are resolved against the folder that contains the
  `myfonty.toml`, not against the working directory. Paths given on the command line are relative to
  the working directory.
* **Precedence:** built-in default, then `myfonty.toml`, then command-line flags.
* The file can also be JSON (`myfonty build -c project.json`): same keys, same names.
* `myfonty init` writes a template with every key and its documentation comment; it is generated
  from the code, so it can never drift from the defaults listed here.
* **Units.** "Font units" are integers on the em square (default `units_per_em = 1000`, y-up,
  baseline at 0). "SVG units" are the user units of each file's `viewBox`.

Contents: [top level](#top-level) · [`[input]`](#input) · [`[names]`](#names) · [`[style]`](#style) ·
[`[metrics]`](#metrics) · [`[features]`](#features) · [`[output]`](#output) · [`[web]`](#web) ·
[`[glyphs]`](#glyphs-per-glyph-overrides) · [full example](#full-annotated-example)

## Top level

| Key | Type | Default | Meaning |
|---|---|---|---|
| `strict` | bool | `false` | Promote every warning to an error. The build then stops with exit code 1 if any warning was produced (for example an unmappable file name, `MF013`). Recommended for CI. CLI: `--strict` / `--no-strict`. |

```toml
strict = true
```

## `[input]`

Where the glyphs are and how file names are read. See [GLYPH-NAMING.md](GLYPH-NAMING.md).

| Key | Type | Default | Meaning |
|---|---|---|---|
| `dir` | path | *(none)* | Folder with the `.svg` files. Required, either here or as the `DIR` argument of `myfonty build`. Resolved relative to the config file. |
| `recursive` | bool | `false` | Also read sub-folders. Handy for `uppercase/`, `lowercase/`, `digits/` layouts, but file names still decide the mapping, so two folders may not contain the same character. CLI: `--recursive`. |
| `prefer` | `"error"` \| `"first"` \| `"last"` \| `"largest"` | `"error"` | What to do when two files map to the same codepoint (`MF011`). `error` stops the build; `first` / `last` keep the first / last file in sorted path order; `largest` keeps the bigger **file** (in bytes). CLI: `--prefer`. |
| `pua` | bool | `false` | Give glyphs that have no Unicode mapping a Private Use Area codepoint, starting at `U+E000` (`MF041`), instead of leaving them unencoded. Useful for icon fonts where `logo.svg` should be reachable from text. CLI: `--pua`. |

```toml
[input]
dir = "glyphs"
recursive = true
prefer = "largest"
pua = false
```

## `[names]`

Strings written into the OpenType `name` table (and the CSS / specimen). All are plain text.

| Key | Type | Default | Meaning |
|---|---|---|---|
| `family` | string | `"MyFont"` | Family name shown in font menus (name ID 1, or 16 for non-RIBBI styles). The desktop app proposes the folder name. CLI: `--family`. |
| `subfamily` | string | `""` | Style name, e.g. `"Regular"`, `"Bold Italic"`, `"Light"`. Empty = derived from `[style]`: `Regular`, `Bold` (weight >= 600), `Italic`, `Bold Italic`. Styles other than Regular/Bold/Italic/Bold Italic (for example `"Semibold"`) are written the way font menus expect: the legacy family becomes `"<family> Semibold"` and the typographic family/subfamily (IDs 16/17) carry the clean names. CLI: `--style`. |
| `full_name` | string, optional | derived | Full font name (ID 4). Default: `"<family> <style>"`. |
| `postscript_name` | string, optional | derived | PostScript name (ID 6). Default: `"<Family>-<Style>"` without spaces. Always sanitised to printable ASCII without `[](){}<>/%`, at most 63 characters. |
| `version` | string | `"1.000"` | Version, written as `Version 1.000` (ID 5). A leading `Version` is accepted and not doubled. CLI: `--font-version`. |
| `copyright` | string | `""` | Copyright notice (ID 0). |
| `trademark` | string | `""` | Trademark notice (ID 7). |
| `license` | string | `""` | License description (ID 13). |
| `license_url` | string | `""` | License URL (ID 14). |
| `description` | string | `""` | Description (ID 10). |
| `designer` | string | `""` | Designer (ID 9). |
| `designer_url` | string | `""` | Designer URL (ID 12). |
| `manufacturer` | string | `""` | Manufacturer / foundry (ID 8). |
| `vendor_url` | string | `""` | Vendor URL (ID 11). |
| `vendor_id` | string | `"NONE"` | Four-character OS/2 vendor tag (`achVendID`). Shorter values are space padded. Use your own registered tag if you have one. |

```toml
[names]
family = "Hand Drawn"
subfamily = ""            # derived: Regular
version = "1.200"
copyright = "Copyright 2026 Example Ltd"
license = "SIL Open Font License 1.1"
license_url = "https://openfontlicense.org"
designer = "Ada Example"
vendor_id = "EXMP"
```

> The file base name (`HandDrawn-Regular.ttf`) is built from `family` and the style, with spaces
> removed and unsafe characters replaced by `_`. Override it with `output.basename`.

## `[style]`

| Key | Type | Default | Meaning |
|---|---|---|---|
| `weight` | integer 1-1000 | `400` | CSS / `OS/2.usWeightClass` weight: 400 regular, 700 bold. Also decides whether the derived style is "Bold" (>= 600). The CSS `font-weight` follows it. CLI: `--weight`. |
| `width` | integer 1-9 | `5` | `OS/2.usWidthClass`: 1 ultra-condensed ... 5 normal ... 9 ultra-expanded. This is a *label*; it does not stretch the outlines. CLI: `--width`. |
| `italic` | bool | `false` | Sets the italic bit and `fsSelection`. It does **not** slant your drawings; draw them slanted or provide an angle. CLI: `--italic`. |
| `italic_angle` | float | `0.0` | `post.italicAngle` in degrees, counter-clockwise from vertical (a right-leaning italic is negative, e.g. `-12.0`). CLI: `--italic-angle`. |

```toml
[style]
weight = 700
italic = true
italic_angle = -12.0
```

## `[metrics]`

Scale, vertical metrics and placement. The algorithms are described in [PLACEMENT.md](PLACEMENT.md);
`myfonty build -v` prints what was detected (`MF030`).

| Key | Type | Default | Meaning |
|---|---|---|---|
| `units_per_em` | integer 16-16384 | `1000` | The em square. 1000 is the PostScript convention, 2048 the TrueType one. Everything else in this table is in these units. CLI: `--upem`. |
| `ascent` | integer | `800` | Distance from the baseline up to the top of the line box (hhea / typo ascender). Tall glyphs are never clipped: the Windows ascent is raised to the real glyph bounds automatically. |
| `descent` | integer | `200` | Distance **below** the baseline, given as a positive number. `ascent + descent` is normally `units_per_em`. |
| `line_gap` | integer | `0` | Extra space between lines (hhea / typo line gap). |
| `cap_height` | integer | `700` | Target cap height. With `scale = "auto"` the capital letters in your set are scaled so that their median height equals this value. |
| `scale` | `"auto"` \| `{ fixed = N }` | `"auto"` | `"auto"`: fit capitals to `cap_height` (tight mode) or the viewBox height to `ascent + descent` (frame mode). `{ fixed = 1.5 }`: use exactly 1.5 font units per SVG unit for every glyph. CLI: `--scale auto` / `--scale 1.5`. |
| `vertical` | `"auto"` \| `"frame"` \| `"tight"` | `"auto"` | How the baseline is found. `frame`: all files share one artboard and the baseline sits at `frame_baseline`. `tight`: each viewBox is cropped to its ink; the baseline is inferred per glyph from letter shapes. `auto`: `frame` when at least 80 % of files have the same viewBox height, else `tight`. |
| `horizontal` | `"auto"` \| `"ink"` \| `"frame"` | `"auto"` | How advance widths are made. `ink`: advance = ink width + 2 x `side_bearing`. `frame`: advance = viewBox width (your own side bearings are kept). `auto`: `ink` when the viewBox hugs the ink for more than half of the files. |
| `frame_baseline` | float 0-1 | `0.8` | Frame mode only: baseline position as a fraction of the viewBox height, measured from the **top** (0.8 = four fifths of the way down). |
| `side_bearing` | integer | `50` | Ink mode only: font units of space added on each side of every glyph (5 % of the default em). Negative values tighten. |
| `space_width` | integer, optional | 25 % of the em | Advance of the generated `space` (and `nbspace`) glyph. Omit for 250 at 1000 upem. |
| `tolerance` | float | `0.5` | Maximum error, in font units, when converting cubic curves to the quadratic curves TrueType needs. Smaller is more precise and heavier. OTF keeps the cubics and ignores it. |

```toml
[metrics]
units_per_em = 1000
ascent = 800
descent = 200
cap_height = 700
scale = "auto"           # or: scale = { fixed = 2.5 }
vertical = "auto"        # "frame" when every SVG shares one artboard
horizontal = "auto"
frame_baseline = 0.8
side_bearing = 50
# space_width = 250
```

## `[features]`

| Key | Type | Default | Meaning |
|---|---|---|---|
| `ligatures` | bool | `true` | Build a GSUB `liga` feature from ligature files such as `f_i.svg` (`f` followed by `i` is replaced by that glyph). CLI: `--ligatures` / `--no-ligatures`. |
| `alternates` | bool | `true` | Expose alternate glyphs such as `g.ss01.svg` (stylistic sets), `a.salt.svg`, `a.sc.svg` through the matching GSUB features. Alternates without a known feature tag are kept in the font, unencoded (`MF043`). CLI: `--alternates` / `--no-alternates`. |

```toml
[features]
ligatures = true
alternates = true
```

## `[output]`

| Key | Type | Default | Meaning |
|---|---|---|---|
| `dir` | path | `"dist"` | Where the files are written (created if missing, files overwritten). Relative to the config file. CLI: `-o`, `--out`. |
| `basename` | string, optional | `<family>-<style>` | File name without extension, e.g. `"hand-drawn"` gives `hand-drawn.ttf`. Spaces and unsafe characters are replaced. CLI: `--basename`. |
| `formats` | list of strings | `["ttf", "otf", "woff", "woff2"]` | Any of `"ttf"`, `"otf"`, `"woff"`, `"woff2"`, `"eot"`, `"svg"`. WOFF, WOFF2 and EOT are wrapped TrueType fonts, so they are built from the same data; asking for only `woff2` still writes only the `.woff2`. CLI: `-f ttf,woff2` or `-f all`. |
| `timestamp` | integer, optional | `SOURCE_DATE_EPOCH`, else now | Unix seconds written into `head.created` / `head.modified`. With a fixed value (or the `SOURCE_DATE_EPOCH` environment variable) the same input always produces byte-identical files. CLI: `--timestamp`. |

Besides the fonts, a build writes `<basename>.css` and `<basename>-specimen.html` (see `[web]`) and
`myfonty.json`, a manifest with the file list, sizes, hashes and the glyph map.

```toml
[output]
dir = "dist"
basename = "hand-drawn"
formats = ["ttf", "otf", "woff2"]
timestamp = 1767225600   # 2026-01-01T00:00:00Z, for reproducible builds
```

## `[web]`

| Key | Type | Default | Meaning |
|---|---|---|---|
| `css` | bool | `true` | Write an `@font-face` stylesheet with the formats in an ideal `src` order. CLI: `--no-css`. |
| `specimen` | bool | `true` | Write a self-contained HTML specimen page (glyph grid and type tester). CLI: `--no-specimen`. |
| `font_display` | `"auto"` \| `"block"` \| `"swap"` \| `"fallback"` \| `"optional"` | `"swap"` | Value of the CSS `font-display` descriptor. CLI: `--font-display`. |
| `url_prefix` | string | `""` | Prepended to every font URL in the CSS, e.g. `"/assets/fonts/"` or a CDN origin. Empty gives relative URLs next to the CSS. CLI: `--url-prefix`. |
| `unicode_range` | bool | `false` | Add a `unicode-range` descriptor listing the codepoints in the font, so browsers download the file only when a covered character is used. CLI: `--unicode-range`. |

```toml
[web]
css = true
specimen = false
font_display = "swap"
url_prefix = "/assets/fonts/"
unicode_range = true
```

## `[glyphs]` (per-glyph overrides)

Overrides are tables named after the **file stem** (the file name without `.svg`), exactly as the
file is spelled, including case. Quote names that contain `+` or `.`:

```toml
[glyphs."U+0067"]
bottom = -24.0

[glyphs."logo"]
unicode = "U+E000"
```

Every field is optional; unset fields keep the automatic behaviour. Keys are matched after Unicode
NFC normalisation, but an override whose stem matches no file is silently unused: if an override
seems to have no effect, check the spelling of the stem with `myfonty scan`.

| Key | Type | Default | Meaning |
|---|---|---|---|
| `unicode` | string | automatic | Force the mapping. Accepted forms: `"U+0067"` (codepoint), `"g"` (a character), or several for a ligature, joined with `_` (`"f_i"`, `"U+0066_U+0069"`). Beats every naming rule in [GLYPH-NAMING.md](GLYPH-NAMING.md). |
| `name` | string | automatic | PostScript glyph name (must be `[A-Za-z0-9._]`, at most 63 characters, not starting with a digit; made unique if it collides). |
| `ignore` | bool | `false` | Leave this file out of the font (drafts, notes, duplicates). Suppresses the unmappable-name warning for it. |
| `advance` | integer | automatic | Advance width in font units. In ink mode the ink is centred in the new width; in frame mode your side bearing is kept. |
| `bottom` | float | automatic | Where the **ink bottom** sits relative to the baseline, in **SVG units** (the glyph's own `viewBox` units, scaled with everything else): `0` on the baseline, `-24` for a descender reaching 24 units below it, `+19` for a hyphen floating above it. Forces tight placement for this glyph, even in a frame set. |
| `align` | string | automatic | Pick a named placement class instead of the automatic one: `baseline`, `top-xheight`, `top-cap`, `axis`, `dash`, `comma`, `semicolon`, `underscore`, `span`, `center-cap`, `round-cap`, `round-xheight`, `top-same-as:<char>` ... The full list and the rules are in [PLACEMENT.md](PLACEMENT.md). An unknown name is a warning (`MF032`) and falls back to automatic. |
| `scale` | float | `1.0` | Extra multiplier on top of the global scale for this glyph only (for example `1.1` for an optically small symbol). |

When both `bottom` and `align` are set, `bottom` wins.

## Full annotated example

```toml
# myfonty.toml - a complete project file. Delete everything you do not need.

# Turn warnings into errors (good for CI).
strict = false

[input]
dir = "glyphs"            # relative to this file
recursive = false
prefer = "error"          # error | first | last | largest
pua = false               # true: unmapped files get U+E000, U+E001, ...

[names]
family = "Hand Drawn"
subfamily = ""            # "" = derived from [style]
# full_name = "Hand Drawn Regular"
# postscript_name = "HandDrawn-Regular"
version = "1.000"
copyright = "Copyright 2026 Example Ltd"
trademark = ""
license = "SIL Open Font License 1.1"
license_url = "https://openfontlicense.org"
description = "Marker alphabet drawn on a tablet."
designer = "Ada Example"
designer_url = "https://example.com/ada"
manufacturer = "Example Ltd"
vendor_url = "https://example.com"
vendor_id = "EXMP"

[style]
weight = 400
width = 5
italic = false
italic_angle = 0.0

[metrics]
units_per_em = 1000
ascent = 800
descent = 200
line_gap = 0
cap_height = 700
scale = "auto"            # or { fixed = 2.5 }
vertical = "auto"         # auto | frame | tight
horizontal = "auto"       # auto | ink | frame
frame_baseline = 0.8
side_bearing = 50
# space_width = 250
tolerance = 0.5

[features]
ligatures = true
alternates = true

[output]
dir = "dist"
# basename = "hand-drawn"
formats = ["ttf", "otf", "woff", "woff2"]   # also: "eot", "svg"
# timestamp = 1767225600

[web]
css = true
specimen = true
font_display = "swap"
url_prefix = ""
unicode_range = false

# Per-glyph overrides, keyed by file stem.
[glyphs."U+0067"]         # g.svg exported with a tight viewBox: hang it 24 units below the baseline
bottom = -24.0

[glyphs."logo"]           # an oddly named file, mapped explicitly
unicode = "U+E000"

[glyphs."U+002D"]
align = "dash"

[glyphs."draft"]
ignore = true

[glyphs."U+0069"]         # i.svg: a wider advance than the automatic one
advance = 320
```

## See also

* [USAGE.md](USAGE.md) - quick start and CI examples
* [CLI.md](CLI.md) - every command-line flag
* [GLYPH-NAMING.md](GLYPH-NAMING.md), [PLACEMENT.md](PLACEMENT.md) - what the settings act on
* [TROUBLESHOOTING.md](TROUBLESHOOTING.md) - when the result is not what you expected
