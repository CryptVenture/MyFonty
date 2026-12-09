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
* **Relative paths** (`input.dir`, `output.dir`, `masters[].dir`) are resolved against the folder that contains the
  `myfonty.toml`, not against the working directory. Paths given on the command line are relative to
  the working directory.
* **Precedence:** built-in default, then `myfonty.toml`, then command-line flags.
* The file can also be JSON (`.json` or `.myfonty`; `myfonty build -c project.json`): same keys, same names. See [PROJECT-FILE.md](PROJECT-FILE.md) for the formats, `format_version`, migration and relative-path rules.
* `myfonty init` writes a template with every key and its documentation comment; it is generated
  from the code, so it can never drift from the defaults listed here.
* **Units.** "Font units" are integers on the em square (default `units_per_em = 1000`, y-up,
  baseline at 0). "SVG units" are the user units of each file's `viewBox`.

Contents: [top level](#top-level) · [`[input]`](#input) · [`[input.limits]`](#inputlimits) · [`[names]`](#names) · [`[style]`](#style) ·
[`[metrics]`](#metrics) · [`[spacing]`](#spacing) · [`[[kerning]]`](#kerning-manual-pairs) · [`[features]`](#features) · [`[[masters]]`](#masters-extra-weights) · [`[[instances]]`](#instances-named-weights) · [`[variable]`](#variable) · [`[synthesis]`](#synthesis) · [`[italic]`](#italic) · [`[output]`](#output) · [`[web]`](#web) ·
[`[glyphs]`](#glyphs-per-glyph-overrides) · [full example](#full-annotated-example)

## Top level

| Key | Type | Default | Meaning |
|---|---|---|---|
| `format_version` | integer | `1` | Version of the project-file format. Written on save; a file without it is version 1; a larger number is refused (upgrade MyFonty), a smaller one is migrated on load. See [PROJECT-FILE.md](PROJECT-FILE.md#versioning-and-migration). |
| `generator` | string, optional | *(none)* | `"myfonty <version>"`, written on save for information; ignored on load. |
| `strict` | bool | `false` | Promote every warning to an error. The build then stops with exit code 1 if any warning was produced (for example an unmappable file name, `MF013`). Recommended for CI. CLI: `--strict` / `--no-strict`. |
| `ignore` | array of strings | `[]` | Diagnostic codes to silence, e.g. `["MF051", "MF052"]`. Info and warning diagnostics with these codes are not shown anywhere (CLI, `--json`, desktop) and never fail a `strict` build; **errors cannot be silenced**. Codes are `MF` plus three digits (any case); anything else is a configuration error. CLI: `--allow MF051,MF052` (repeatable, adds to the file's list). |

```toml
strict = true
# Keep --strict for glyph problems, but accept that this font has no copyright text yet.
ignore = ["MF051"]
```

Why both exist: `strict` is for CI, where a font with the placeholder family name, no copyright or no license
is a real defect, so the metadata review (`MF050`-`MF053`) counts. `ignore` lets a project opt out of a specific
finding on purpose; it is recorded in the project file, so the decision is visible and reviewable.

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

### `[input.limits]`

SVG files can come from anyone, so reading them is bounded. A file that goes over a limit is rejected
with a **warning** diagnostic naming that file; the file is skipped and the build continues with the
others (like an unparsable file), and `--strict` turns it into a failure. Fix the file, or raise the limit
knowingly. All limits must be greater than 0. Only raise them for input you trust: a project file can
raise its own limits, so do not build a project from an untrusted source with relaxed limits. See
[SECURITY.md](SECURITY.md).

| Key | Type | Default | Meaning |
|---|---|---|---|
| `max_file_bytes` | integer | `10485760` (10 MiB) | Largest accepted `.svg` file. Checked before the file is parsed, and while reading. Over it: `MF025`. |
| `max_files` | integer | `20000` | Most `.svg` files in the input folder (with `recursive`, in the whole tree). Over it nothing is imported: `MF026`. |
| `max_points` | integer | `500000` | Most path segments per glyph, counted on the input path and again after stroking / dashing. A dash pattern that would create more segments than this is refused before it is expanded. Over it: `MF027`. |
| `max_contours` | integer | `5000` | Most separate contours per glyph (`MF027`). |
| `max_coordinate` | number | `1e7` | Largest absolute value accepted for the `viewBox`, the image size and any coordinate after transforms, in SVG units. `NaN` / infinity are always refused. Over it: `MF028`. |
| `max_depth` | integer | `128` | Deepest element nesting, counting `<use>` expansion as nesting (`MF027`). |
| `max_elements` | integer | `200000` | Most elements once `<use>` and other `#id` references are expanded. Stops "billion laughs" style files that fan out exponentially from a few KiB (`MF027`). |

```toml
[input.limits]
max_file_bytes = 10485760
max_files = 20000
max_points = 500000
max_contours = 5000
max_coordinate = 10000000.0
max_depth = 128
max_elements = 200000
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

A build reviews these fields and reports `MF050`-`MF059` (default family, empty copyright or license, placeholder vendor ID, malformed version, ...). They are warnings or infos: they only fail a build under `strict`. See [PROJECT-FILE.md](PROJECT-FILE.md#metadata-review-mf050-mf059).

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
| `ascent` | integer | `800` (scaled) | Distance from the baseline up to the top of the line box (hhea / typo ascender). Tall glyphs are never clipped: the Windows ascent is raised to the real glyph bounds automatically. |
| `descent` | integer | `200` (scaled) | Distance **below** the baseline, given as a positive number. `ascent + descent` is normally `units_per_em`. |
| `line_gap` | integer | `0` | Extra space between lines (hhea / typo line gap). |
| `cap_height` | integer | `700` (scaled) | Target cap height. With `scale = "auto"` the capital letters in your set are scaled so that their median height equals this value. |
| `scale` | `"auto"` \| `{ fixed = N }` | `"auto"` | `"auto"`: fit capitals to `cap_height` (tight mode) or the viewBox height to `ascent + descent` (frame mode). `{ fixed = 1.5 }`: use exactly 1.5 font units per SVG unit for every glyph. CLI: `--scale auto` / `--scale 1.5`. |
| `vertical` | `"auto"` \| `"frame"` \| `"tight"` | `"auto"` | How the baseline is found. `frame`: all files share one artboard and the baseline sits at `frame_baseline`. `tight`: each viewBox is cropped to its ink; the baseline is inferred per glyph from letter shapes. `auto`: `frame` when at least 80 % of files have the same viewBox height *and* most of the ink leaves room inside it (padding), else `tight` (equal-height tight crops stay `tight`). |
| `horizontal` | `"auto"` \| `"ink"` \| `"frame"` | `"auto"` | How advance widths are made. `ink`: advance = ink width + 2 x `side_bearing`. `frame`: advance = viewBox width (your own side bearings are kept). `auto`: `ink` when the viewBox hugs the ink for more than half of the files. |
| `frame_baseline` | float 0-1 | `0.8` | Frame mode only: baseline position as a fraction of the viewBox height, measured from the **top** (0.8 = four fifths of the way down). |
| `side_bearing` | integer | `50` (scaled) | Ink mode only: font units of space added on each side of every glyph (5 % of the default em). Negative values tighten. |
| `space_width` | integer, optional | 25 % of the em | Advance of the generated `space` (and `nbspace`) glyph. Omit for 250 at 1000 upem. |
| `tolerance` | float | `0.5` | Maximum error, in font units, when converting cubic curves to the quadratic curves TrueType needs. Smaller is more precise and heavier. Must be greater than 0 and at most 10, otherwise the build fails with a config error. OTF keeps the cubics and ignores it. |

"(scaled)": these four defaults are for a 1000-unit em. With another `units_per_em` (say 2048), a value
still equal to its default is multiplied by `units_per_em / 1000` at import time and an `MF035` info
diagnostic says so; a value you set to anything else is used exactly. See
[PLACEMENT.md](PLACEMENT.md#defaults-and-units_per_em).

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

## `[spacing]`

Side bearings and kerning: how much room each glyph gets on either side, and how letter pairs such as
`AV` or `T.` are pulled together. By default MyFonty spaces every glyph optically and writes a GPOS
`kern` feature; the algorithms and their limits are explained in [SPACING.md](SPACING.md). Every key is
optional, and a font built with an older MyFonty simply gains this behaviour.

| Key | Type | Default | Meaning |
|---|---|---|---|
| `mode` | `"auto"` \| `"uniform"` \| `"keep"` | `"auto"` | `auto`: optical, area-based side bearings measured per glyph, so round letters sit closer than straight ones and the rhythm of a line of text is even. `uniform`: the same `metrics.side_bearing` for every glyph (the behaviour before this section existed). `keep`: keep the bearings of your artboard exactly (frame-mode artwork where you drew the spacing yourself). CLI: `--spacing`. |
| `looseness` | float 0.3-3 | `1.0` | Overall spacing for `auto`: `1.0` normal text, `1.2` looser (small sizes, display tracking), `0.85` tighter. Outside 0.3-3 is a configuration error. CLI: `--looseness`. |
| `depth` | float 0-60 | `15` | How far into open shapes (the mouth of `C`, `E`, `T`, `V`, `A`) the spacing probe may reach, as a percentage of the x-height. 10-25 suits most alphabets; 0 spaces by the outer silhouette only. CLI: `--depth`. |
| `tracking` | integer | `0` | Font units added to **both** side bearings of every glyph after auto-spacing (so a pair gains twice this). Negative values tighten. CLI: `--tracking`. |
| `kerning` | `"auto"` \| `"off"` | `"auto"` | `auto` generates pair kerning (GPOS `kern`, also `<hkern>` in the SVG font). `off` writes no automatic pairs; your `[[kerning]]` pairs are still written. CLI: `--kerning`. |
| `kern_threshold` | integer | `6` | Automatic pairs smaller than this are dropped (keeps the font small and the table readable); given for a 1000-unit em, scaled with `units_per_em`. CLI: `--kern-threshold`. |
| `kern_limit` | integer | `300` | Automatic pairs are clamped to this; given for a 1000-unit em, scaled with `units_per_em`; `0` means no clamp. CLI: `--kern-limit`. |

```toml
[spacing]
mode = "auto"
looseness = 1.1      # a little airier than normal
depth = 15
tracking = 0
kerning = "auto"
kern_threshold = 6
kern_limit = 300
```

The desktop app has the same settings under **Settings > Spacing & kerning**, with a live preview strip.
Per-glyph overrides of the bearings are the `lsb` and `rsb` keys of [`[glyphs]`](#glyphs-per-glyph-overrides).

## `[[kerning]]` (manual pairs)

Manual pairs are a list of tables. They win over automatic kerning for the same pair and are written
even with `spacing.kerning = "off"`, so they are the way to fix one pair or to kern entirely by hand.

| Key | Type | Meaning |
|---|---|---|
| `left` | string | The left glyph: a character (`"A"`), a codepoint (`"U+0056"`) or a glyph name (`"period"`), the same forms a file stem accepts. |
| `right` | string | The right glyph, same forms. |
| `value` | integer | Font units added to the advance of the left glyph: negative pulls the pair closer (`-60`), positive opens it. |

```toml
[[kerning]]
left = "A"
right = "V"
value = -60

[[kerning]]
left = "T"
right = "period"
value = -40
```

A pair naming a glyph that is not in the font is reported as a warning (the `MF060`-`MF063` and `MF150`-`MF153` diagnostics are listed in
[SPACING.md](SPACING.md); a manual value is a base-weight value and is applied unchanged to synthesized weights, see SPACING.md 3a) and skipped. On the command line add pairs with the repeatable `--kern LEFT,RIGHT=VALUE`; they are added to
the pairs from the file, and a pair given again replaces the file's value.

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

## `[[masters]]` (extra weights)

A normal project is one style: the folder in `input.dir` at the weight `style.weight`. That folder is the
**base master**. Each `[[masters]]` entry adds another weight to the same family. Without any
`[[masters]]` MyFonty behaves exactly as before and none of the keys below matter. How the weights are
drawn, synthesized and interpolated is explained in [WEIGHTS.md](WEIGHTS.md); the variable font that comes
out of them in [VARIABLE.md](VARIABLE.md).

| Key | Type | Default | Meaning |
|---|---|---|---|
| `name` | string | *(required)* | Style name, e.g. `"Light"`, `"Bold"`. Used for the instance, the static file name (`<Family>-<name>.ttf`) and the CSS class. Must be plain: not empty, at most 64 characters, no `/`, `\`, `..` or control characters, at least one letter or digit. |
| `weight` | integer | `400` | Position on the weight axis, 1 to 1000 (400 regular, 700 bold). |
| `dir` | path, optional | *(none)* | Folder of SVGs you drew for this weight, with the **same file names** as the base folder. Relative paths resolve against the project file like `input.dir`. Without `dir` the weight is **synthesized** from the base. |
| `grow` | float, optional | automatic | Synthesized masters only: stem growth in font units per side, replacing the automatic value (negative = lighter). Within +-`units_per_em`. Setting it together with `dir` is an error. |

```toml
[style]
weight = 400                  # the base folder (input.dir) is the Regular

[[masters]]
name = "Light"
weight = 300
dir = "Light"                 # drawn by you

[[masters]]
name = "Bold"
weight = 700                  # no dir: synthesized from the Regular
```

Rules (a violation is a configuration error, exit code 2, and nothing is written):

* Weights are 1 to 1000 and **unique across the base and all masters**.
* Names are unique, also as file names and ignoring case (`Semi Bold` and `SemiBold` collide), and
  different from the base style name (`names.subfamily`, or Regular / Bold ... derived from `style`).
* Two masters (or a master and `input.dir`) cannot use the same folder.
* Each master has either a `dir` or a `grow`, not both.
* CLI: `--master NAME:WEIGHT[:DIR]` (repeatable). See [CLI.md](CLI.md#weights).

## `[[instances]]` (named weights)

Extra named points on the weight axis, between the masters. Every master (including the base) is already
a named instance; add entries here for weights such as "Medium" that have no master of their own.

| Key | Type | Default | Meaning |
|---|---|---|---|
| `name` | string | *(required)* | Style name, same rules as a master name. |
| `weight` | integer | `400` | 1 to 1000, **inside the range of the masters** (between the lightest and the heaviest weight). |

```toml
[[instances]]
name = "Medium"
weight = 500
```

An instance must not repeat the weight of a master or of another instance (the style already exists),
and `[[instances]]` without any `[[masters]]` is an error. CLI: `--instance NAME:WEIGHT` (repeatable).

## `[variable]`

What to build when there are masters.

| Key | Type | Default | Meaning |
|---|---|---|---|
| `enabled` | bool | `true` | Write the variable font `<Family>-VF.ttf` (and `.woff` / `.woff2` of it when those formats are selected). CLI: `--no-variable`. |
| `static_instances` | bool | `true` | Also write one static font per instance (every master and every `[[instances]]` entry) in **every selected format**. CLI: `--no-static-instances`. |

Both off with masters present is an error (nothing would be built). If only the variable font is wanted,
`output.formats` must include `ttf`, `woff` or `woff2`.

Output names: the variable font is `<Family>-VF.<ext>`; a static instance is `<Family>-<Instance>.<ext>`
(`HandDrawn-Light.woff2`). `output.basename`, when set, replaces `<Family>` as the prefix
(`<basename>-VF.ttf`, `<basename>-Light.ttf`), as do the CSS (`<prefix>.css`) and specimen
(`<prefix>-specimen.html`) names. Two files that would get the same name (ignoring case) are an error.
The variable font is delivered as TTF, WOFF and WOFF2 only; for the other formats a build prints an
info diagnostic and still writes the static instances:

| Code | Meaning |
|---|---|
| `MF080` | `eot` selected: no variable `.eot` (the format predates variable fonts). |
| `MF081` | `otf` selected: OpenType/CFF output is static instances only (no variable CFF2 writer). |
| `MF082` | `svg` selected: SVG fonts cannot be variable. |

Problems with the weight folders themselves (a missing glyph in a master, an outline that cannot be
matched to the base, an unreadable folder) are reported by the importer as `MF070`-`MF079`; see
[WEIGHTS.md](WEIGHTS.md).

## `[synthesis]`

How masters **without** a `dir` are made from the base. Ignored for drawn masters.

| Key | Type | Default | Meaning |
|---|---|---|---|
| `strength` | float | `1.0` | Scales the automatic growth (1.0 = calibrated so stems change by the weight difference). 0.1 to 4. CLI: `--synth-strength`. |
| `contrast` | float, optional | measured | How much less horizontal strokes change than vertical ones: 0 = equal, 1 = horizontals unchanged. Omit it to measure the base (crossbar of `H` against its stem). 0 to 1. CLI: `--synth-contrast`. |
| `auto_weights` | bool | `false` | With no `[[masters]]`, synthesize the standard weights Light 300 to Black 900 around the base weight, minus the weights the design cannot take cleanly. Listed masters win. CLI: `--auto-weights`. New desktop projects turn it on. |
| `detect_weight` | bool | `false` | Measure the base (stem against cap height, docs/WEIGHTS.md section 4.1) and, when it is 150 or more away from `style.weight`, build the family around the measured weight. `style.weight` itself is never rewritten. CLI: `--detect-weight`. New desktop projects turn it on. |
| `limit_range` | bool | `true` | With `auto_weights`, drop the weights whose growth would close counters or collapse strokes (info `MF079` names them and the reason). `false` forces every standard weight. CLI: `--no-limit-range`. |
| `corners` | `"miter"` \| `"round"` \| `"bevel"` | `"miter"` | How corners of a grown outline are finished: sharp up to `miter_limit`, rounded, or cut. CLI: `--synth-corners`. |
| `miter_limit` | float | `4.0` | Miter limit for `corners = "miter"` (ratio, 1 to 20). CLI: `--synth-miter-limit`. |
| `keep_heights` | bool | `true` | Keep baseline, x-height and cap height where they are instead of letting heavier weights grow taller. CLI: `--no-keep-heights`. |
| `respace` | bool | `true` | Recompute optical side bearings and kerning for each synthesized weight. CLI: `--no-respace`. |

```toml
[synthesis]
strength = 1.2
corners = "round"      # friendly shapes
# contrast = 0.4
```

## `[italic]`

An optional **italic companion** of the family: every style you build also gets an italic. It is synthesized from
the upright glyphs, drawn by you, or both (per glyph). Off by default. See [ITALICS.md](ITALICS.md).

| Key | Type | Default | Meaning |
|---|---|---|---|
| `enabled` | bool | `false` | Build the italic companion: `<Family>-Italic`, `<Family>-BoldItalic`, ... and, with weights, `<Family>-Italic-VF`. CLI: `--make-italic` / `--no-make-italic`. |
| `angle` | float | `12.0` | Lean in degrees to the right, -30 to 30. `0` adds no slant (for fonts that already lean); negative leans left. CLI: `--slant`. |
| `dir` | path, optional | none | Folder of drawn italic glyphs (same file names as `input.dir`); glyphs it lacks are synthesized. Resolved relative to the project file. Must not be `input.dir` or a `masters[].dir`. CLI: `--italic-dir` (implies `--make-italic`). |
| `compensate` | bool | `true` | Widen the strokes of synthesized italics so the slant does not thin them. CLI: `--no-italic-compensate`. |

```toml
[italic]
enabled = true
angle = 12.0
# dir = "Italic"
```

`style.italic` is a different setting: it marks the **base font itself** as italic (nothing is added). The two
cannot be combined: `italic.enabled = true` together with `style.italic = true` is an error.

## `[output]`

| Key | Type | Default | Meaning |
|---|---|---|---|
| `dir` | path | `"dist"` | Where the files are written (created if missing, files overwritten). Relative to the config file. CLI: `-o`, `--out`. |
| `basename` | string, optional | `<family>-<style>` | File name without extension, e.g. `"hand-drawn"` gives `hand-drawn.ttf`. Spaces and unsafe characters are replaced. It must be a plain name: a value containing `/`, `\`, `..` or control characters is a configuration error (exit 2), so it can never name a file outside `output.dir`. A build never overwrites an `.svg` file of the input folder, and writes every file atomically (temp file + rename). CLI: `--basename`. |
| `formats` | list of strings | `["ttf", "otf", "woff", "woff2"]` | Any of `"ttf"`, `"otf"`, `"woff"`, `"woff2"`, `"eot"`, `"svg"`. WOFF, WOFF2 and EOT are wrapped TrueType fonts, so they are built from the same data; asking for only `woff2` still writes only the `.woff2`. CLI: `-f ttf,woff2` or `-f all`. |
| `timestamp` | integer, optional | `SOURCE_DATE_EPOCH`, else now | Unix seconds written into `head.created` / `head.modified`. With a fixed value (or the `SOURCE_DATE_EPOCH` environment variable) the same input always produces byte-identical files. CLI: `--timestamp`. |
| `bump_version` | `"none"` \| `"patch"` \| `"minor"` \| `"major"` | `"none"` | After a **successful** build the front end raises `names.version` (`1.234`: patch `1.235`, minor `1.240`, major `2.000`) and saves it to the project file. `build()` itself never writes files. CLI: `--bump-version`; desktop: *After a successful build, increase the version*. See [PROJECT-FILE.md](PROJECT-FILE.md#version-bump). |

With [`[[masters]]`](#masters-extra-weights) the file names change: `<basename>-VF.ttf` and one
`<basename>-<Instance>.<ext>` per weight (see [`[variable]`](#variable)); a project without masters is
unchanged.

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

## `[package]`

A zip of the build with licence, README and checksums (see [PACKAGING.md](PACKAGING.md)). Relative
`license_file` / `extra` paths are resolved against the project file.

```toml
[package]
enabled = false      # --package / --no-package
name = "Family-1.000"   # omitted = <family>-<version>
license = "auto"     # auto | ofl | apache2 | mit | cc0 | none  (--package-license)
license_file = "my-license.txt"   # used instead of the built-in text (--package-license-file)
readme = true
checksums = true
extra = ["FONTLOG.txt"]  # at most 20 files, 5 MiB each (--package-extra)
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
| `lsb` | float | automatic | Left side bearing in **font units**: the space between the origin and the left edge of the ink. Replaces the value from [`[spacing]`](#spacing); the advance changes with it. A fixed `advance` still wins. |
| `rsb` | float | automatic | Right side bearing in **font units**: the space between the right edge of the ink and the advance. Replaces the automatic value. |

When both `bottom` and `align` are set, `bottom` wins.

```toml
[glyphs."A"]            # tighter on the left than the optical spacing chose
lsb = 12
rsb = 20
```

## Full annotated example

```toml
# myfonty.toml - a complete project file. Delete everything you do not need.

# Format of this file (written by MyFonty; 1 if missing) and who wrote it (ignored on load).
format_version = 1
# generator = "myfonty 0.1.0"

# Turn warnings into errors (good for CI).
strict = false

# Diagnostic codes to silence, e.g. ["MF051"]. Errors always show.
ignore = []

[input]
dir = "glyphs"            # relative to this file
recursive = false
prefer = "error"          # error | first | last | largest
pua = false               # true: unmapped files get U+E000, U+E001, ...

[input.limits]            # resource limits for untrusted SVGs (all optional)
max_file_bytes = 10485760 # 10 MiB per file
max_files = 20000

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

[spacing]
mode = "auto"             # auto | uniform | keep
looseness = 1.0           # 0.3 - 3
depth = 15                # 0 - 60 (percent of the x-height)
tracking = 0
kerning = "auto"          # auto | off
kern_threshold = 6
kern_limit = 300

# Manual kerning pairs (font units, negative = closer).
[[kerning]]
left = "A"
right = "V"
value = -60

[features]
ligatures = true
alternates = true

[output]
dir = "dist"
# basename = "hand-drawn"
formats = ["ttf", "otf", "woff", "woff2"]   # also: "eot", "svg"
# timestamp = 1767225600
bump_version = "none"      # none | patch | minor | major, applied after a successful build

[web]
css = true
specimen = true
font_display = "swap"
url_prefix = ""
unicode_range = false

# Extra weights (omit all of this for a single-style font). input.dir is the base master at style.weight.
# [[masters]]
# name = "Light"
# weight = 300
# dir = "Light"            # folder of SVGs you drew; leave out to synthesize from the base
# [[masters]]
# name = "Bold"
# weight = 700
# grow = 14.0              # synthesized only: stem growth per side in font units (default: automatic)
# [[instances]]
# name = "Medium"
# weight = 500
# [variable]
# enabled = true           # <Family>-VF.ttf / .woff / .woff2
# static_instances = true  # <Family>-<Instance>.<format> for every master and instance
# An italic companion of every weight (see docs/ITALICS.md)
# [italic]
# enabled = true
# angle = 12.0             # -30 .. 30, 0 = no slant
# dir = "Italic"           # optional folder of drawn italic glyphs; the rest is synthesized
# compensate = true
# [synthesis]
# strength = 1.0           # 0.1 .. 4
# contrast = 0.4           # 0 .. 1, omit to measure the base
# corners = "miter"        # miter | round | bevel
# miter_limit = 4.0        # 1 .. 20
# keep_heights = true
# respace = true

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

[glyphs."U+0041"]         # A: override the automatic side bearings (font units)
lsb = 12
rsb = 20
```

## See also

* [PROJECT-FILE.md](PROJECT-FILE.md) - file formats, versioning, relative paths, metadata review, version bump
* [USAGE.md](USAGE.md) - quick start and CI examples
* [CLI.md](CLI.md) - every command-line flag
* [GLYPH-NAMING.md](GLYPH-NAMING.md), [PLACEMENT.md](PLACEMENT.md), [SPACING.md](SPACING.md) - what the settings act on
* [ITALICS.md](ITALICS.md), [WEIGHTS.md](WEIGHTS.md), [VARIABLE.md](VARIABLE.md) - drawn and synthesized weights, the variable font
* [TROUBLESHOOTING.md](TROUBLESHOOTING.md) - when the result is not what you expected
