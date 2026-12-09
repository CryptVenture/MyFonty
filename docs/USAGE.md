# Using MyFonty

MyFonty turns a folder of SVG files, one file per character, into a font family: TTF, OTF, WOFF,
WOFF2, EOT and SVG fonts, plus an `@font-face` stylesheet and a specimen page. You can drive it from
the desktop app, from the command line, or headless in CI. All three use the same engine and the
same settings, so a project that builds in one builds identically in the others.

## 1. Prepare the folder

One SVG per glyph, named after the character it represents:

```
my-font/
  U+0041.svg        capital A   (letters: use U+XXXX so case-insensitive disks cannot mix a/A up)
  U+0042.svg
  ...
  a.svg             literal names work for lowercase, digits and most symbols
  b.svg
  0.svg  1.svg  2.svg
  period.svg        names from the Adobe Glyph List: space, comma, hyphen, ampersand, Aacute ...
  é.svg       (é) accented names are Unicode-normalised, so either spelling works
  f_i.svg           ligature: "f" followed by "i"
  a.alt.svg         alternate of "a"; g.ss01.svg is picked up by the "ss01" feature
  myfonty.toml      optional project file (see CONFIG.md)
```

Tips:

* **Name files by character.** The rules, in order of priority, are in
  [GLYPH-NAMING.md](GLYPH-NAMING.md). A file that cannot be mapped (`logo.svg`) is kept but unencoded
  and reported as `MF013`; map it explicitly in `myfonty.toml` or give it a Private Use codepoint
  with `--pua`.
* **Tight viewBoxes are fine.** Exports that crop each artboard to its artwork lose the baseline;
  MyFonty recovers it from the letter shapes ([PLACEMENT.md](PLACEMENT.md)). If you can, export all
  glyphs on one shared artboard instead and the baseline is exact.
* **Use plain shapes.** Paths, rectangles, circles, polygons and strokes work. Text, bitmaps,
  filters, masks and clip paths are ignored with a warning; convert text to outlines first.
  Gradients become flat fills. Fonts are single-colour.
* Sub-folders are only read with `input.recursive = true` (`--recursive`).
* **Spacing and kerning are automatic.** MyFonty sets the space around each glyph optically and writes
  pair kerning (`AV`, `T.`...). To adjust: `--looseness 1.15` for airier text, `--tracking 10` for a
  uniform extra gap, `--kern A,V=-60` for one pair, `--spacing keep` to keep the spacing you drew, or
  `--kerning off`. Details in [SPACING.md](SPACING.md) and [CONFIG.md](CONFIG.md#spacing); the desktop
  app shows the effect live (Settings > Spacing & kerning).

## 2. Build

### Desktop app

1. Start MyFonty and choose **File > Open Folder...** (`Ctrl/Cmd+Shift+O`), or drop the folder on
   the window. An existing project file (`myfonty.toml` or `myfonty.json`) is loaded automatically.
2. **Glyphs** (`Ctrl/Cmd+1`): every file with its resolved character and a live preview drawn with
   the real placement. Problems (unmappable names, conflicts, unsupported SVG features) are listed
   with their `MFxxx` code; fix names or add per-glyph overrides.
3. **Settings** (`Ctrl/Cmd+2`): names, style, metrics, features, output formats, web options.
   Hover a field for its meaning; the keys match [CONFIG.md](CONFIG.md) one to one.
4. **Build** (`Ctrl/Cmd+B`, or the Build button): first check the **Metadata** card at the top (family,
   style, version, designer, copyright, license, vendor ID; chips list what is missing). Then build: the files
   go to the output folder and the report shows the version used. Optionally choose *After a successful build,
   increase the version*. *Show Output Folder* opens the folder.
5. **Test** (`Ctrl/Cmd+4`): type with the freshly built font before installing it.
6. **File > Save Project** (`Ctrl/Cmd+S`) writes `myfonty.toml` next to your SVGs (*Save As* can also
   write `.json`), so the same project can later be reopened in the app, fixed and rebuilt, or built from the
   command line or CI. See [PROJECT-FILE.md](PROJECT-FILE.md).

### Command line

```sh
# one-off, everything default (writes ./dist)
myfonty build my-font

# a few options
myfonty build my-font --family "Hand Drawn" --designer "Ada Example" \
    -f ttf,otf,woff2 -o dist --font-display swap

# inspect without building: how does each file name map?
myfonty scan my-font

# create a commented project file once, edit it, then just run `myfonty`
myfonty init my-font --family "Hand Drawn"
cd my-font && myfonty                       # no subcommand + myfonty.toml present = build

# review the metadata, convert, raise the version after a good build
myfonty project show my-font/myfonty.toml
myfonty build my-font --bump-version patch

# check results
myfonty validate dist/*.ttf dist/*.otf
myfonty info dist/HandDrawn-Regular.ttf

# rebuild whenever a file changes while you keep drawing
myfonty build my-font --watch
```

The full flag list is in [CLI.md](CLI.md). Exit codes: `0` success, `1` build/validation errors
(or warnings with `--strict`), `2` usage or configuration error, `3` I/O error. Logs go to stderr and
`--json` results to stdout, so pipelines can parse them.

### Library

Rust programs can call the same pipeline: `myfonty_core::load_config`, `save_config`, `scan`, `preview`, `build`,
`validate_file`, `metadata_advice`, `bump_version`. See [ARCHITECTURE.md](ARCHITECTURE.md).

## 3. What you get

For a family called "Hand Drawn" (the base name is `HandDrawn-Regular`, change it with
`output.basename`):

| File | Use |
|---|---|
| `HandDrawn-Regular.ttf` | Install on Windows / Android, desktop apps, and as a web fallback |
| `HandDrawn-Regular.otf` | Install on macOS / Linux / iOS, print workflows (CFF outlines) |
| `HandDrawn-Regular.woff2` | The web format to serve (smallest, supported by every current browser) |
| `HandDrawn-Regular.woff` | Web fallback for old browsers (optional) |
| `HandDrawn-Regular.eot`, `.svg` | Legacy IE <= 8 and old iOS Safari (opt-in with `-f all`) |
| `HandDrawn-Regular.css` | `@font-face` rule with ordered `src`, `font-display`, optional `unicode-range` |
| `HandDrawn-Regular-specimen.html` | Open in a browser: glyph grid and a live type tester |
| `myfonty.json` | Manifest: files, sizes, hashes, glyph map (for scripts) |

With extra weights the names and the set of files differ: see [4. Making a multi-weight family](#4-making-a-multi-weight-family).

Use it on a web page:

```html
<link rel="stylesheet" href="HandDrawn-Regular.css">
<p style="font-family: 'Hand Drawn'">The quick brown fox</p>
```

Installing on a computer or phone: see [TROUBLESHOOTING.md](TROUBLESHOOTING.md#installing-the-fonts).


### Installing the fonts on this computer

Press **Install on this Mac / PC / computer** in the Build view, or run `myfonty install` (or
`myfonty build --install`). The TTFs (or OTFs with `--format otf`) are installed for your user only, with no
administrator rights; a family with weights installs its static instances (`--variable` installs the variable
font instead). If the fonts are already installed you are asked before the installed copy is replaced. Restart
apps that were already open. Details, locations and removal: [INSTALL.md](INSTALL.md).

## 4. Making a multi-weight family

One family with several weights (Light, Regular, Bold ...) becomes a **variable font** (one file that
holds every weight and everything in between) plus ordinary **static fonts** for each weight. Your folder
is the **base master**; you add weights either by drawing them or by letting MyFonty synthesize them. The
design background is in [WEIGHTS.md](WEIGHTS.md), the variable font in [VARIABLE.md](VARIABLE.md).

**A. Draw every weight.** One folder per weight, **the same file names in each**:

```
my-font/
  Regular/   A.svg  B.svg  ...  myfonty.toml
  Light/     A.svg  B.svg  ...
  Bold/      A.svg  B.svg  ...
```

```toml
# my-font/Regular/myfonty.toml  (or a myfonty.toml next to the three folders)
[input]
dir = "."                      # the Regular folder is the base master
[style]
weight = 400

[[masters]]
name = "Light"
weight = 300
dir = "../Light"

[[masters]]
name = "Bold"
weight = 700
dir = "../Bold"
```

```sh
myfonty build my-font/Regular -c my-font/Regular/myfonty.toml
# or without a project file
myfonty build my-font/Regular --master Light:300:my-font/Light --master Bold:700:my-font/Bold
```

**B. Synthesize.** Draw only the Regular and let MyFonty grow and thin the outlines:

```sh
myfonty build my-font/Regular --master Light:300 --master Bold:700 --instance Medium:500
```

Tune the result with `--synth-strength`, `--synth-corners round` (soft shapes) or per master `grow`; the
desktop app previews the synthesized weights with a slider before you build. Mix both: drawn Bold, synthesized
Light.

**What you get** (for the family "Hand Drawn"; spaces are dropped from file names):

| File | Use |
|---|---|
| `HandDrawn-VF.woff2` / `.woff` / `.ttf` | The variable font: every weight in one file |
| `HandDrawn-Light.ttf` ... `HandDrawn-Bold.woff2` | One static font per weight, in every selected format |
| `HandDrawn.css`, `HandDrawn-specimen.html`, `myfonty.json` | `@font-face` rules, specimen with a weight slider, manifest |

Switch parts off with `--no-variable` or `--no-static-instances`. EOT, OTF and SVG have no variable form, so
for those formats you only get the static instances (info `MF080`-`MF082`). Static `.otf` and `.eot` files
are written per weight like any other format.

**Use it on a page.** The stylesheet declares one variable `@font-face` with a weight range and, for old
browsers, the static fonts:

```css
@import url("HandDrawn.css");
h1 { font-family: "Hand Drawn"; font-weight: 300; }   /* a named weight */
p  { font-family: "Hand Drawn"; font-weight: 450; }   /* any value in the range works with the variable font */
.fine { font-variation-settings: "wght" 350; }        /* same axis, low level; font-weight is preferred */
```

Prefer `font-weight`: it also picks the right static file when only static instances are served.
`font-variation-settings` always overrides it, so mixing them is confusing. Details in
[WEB-USAGE.md](WEB-USAGE.md#variable-fonts-and-weights).

**When something is off:**

* *A diagnostic about a missing glyph in a master* (importer diagnostics `MF070`-`MF079`): the Bold folder
  lacks a file or has a different file name. The glyph is held flat or repaired from the base so the build goes
  on; fix the name or add the file. `myfonty scan` lists missing glyphs per weight folder, and the desktop
  glyph table shows them per master.
* A master whose outline has a different structure from the base (other number of contours or points) cannot
  be interpolated; draw it with the same structure or synthesize that weight.
* Configuration errors (duplicate weight, an instance outside the masters, an empty name) stop the build
  with exit code 2 before anything is written; see [CONFIG.md](CONFIG.md#masters-extra-weights).

### Hand the font to others: the distribution package

`myfonty build ./svgs --package` (or Settings > Output formats > Distribution package) adds one zip
to the output folder with every font and web file, the licence, a README and checksums. See
[PACKAGING.md](PACKAGING.md).

## 5. Headless and CI

### Reproducible builds

A build is a pure function of the SVGs and the settings. The only moving part is the creation
timestamp inside the font; pin it and two builds are byte-identical:

```sh
myfonty build --strict --timestamp "$(git log -1 --format=%ct)"
# or
SOURCE_DATE_EPOCH="$(git log -1 --format=%ct)" myfonty build --strict
```

`--strict` makes every warning (unmappable name, ignored SVG feature...) fail the build, which keeps
a font repository tidy. Use `--json` to get the report as JSON on stdout.

### GitHub Actions: build the fonts of your repository

```yaml
# .github/workflows/fonts.yml (in the repository that holds your SVG glyphs)
name: Build fonts
on:
  push:
    branches: [main]
  pull_request:

jobs:
  fonts:
    runs-on: ubuntu-latest
    env:
      MYFONTY_VERSION: "0.1.0"
    steps:
      - uses: actions/checkout@v4

      # Option A: download a released binary. While the MyFonty repository is private, the token
      # needs read access to it (store a fine-grained token as the MYFONTY_TOKEN secret).
      - name: Install myfonty
        env:
          GH_TOKEN: ${{ secrets.MYFONTY_TOKEN }}
        run: |
          gh release download "v${MYFONTY_VERSION}" --repo CryptVenture/MyFonty \
            --pattern "myfonty-${MYFONTY_VERSION}-linux-x64.tar.gz" --dir "$RUNNER_TEMP"
          tar -xzf "$RUNNER_TEMP/myfonty-${MYFONTY_VERSION}-linux-x64.tar.gz" -C "$RUNNER_TEMP"
          echo "$RUNNER_TEMP/myfonty-${MYFONTY_VERSION}-linux-x64" >> "$GITHUB_PATH"

      # Option B: build from source instead (slower, needs the same access):
      #   - uses: dtolnay/rust-toolchain@stable
      #   - run: cargo install --locked --git https://github.com/CryptVenture/MyFonty --tag "v${MYFONTY_VERSION}" myfonty-cli

      - name: Build
        run: myfonty build glyphs --config myfonty.toml --strict --timestamp "$(git log -1 --format=%ct)"

      - name: Validate
        run: myfonty validate dist/*.ttf dist/*.otf --strict

      - uses: actions/upload-artifact@v4
        with:
          name: fonts
          path: dist/
```

Publish the files with a release on tags by adding a step with `gh release upload "$GITHUB_REF_NAME"
dist/*` (and `permissions: contents: write`), or deploy `dist/` to your CDN / GitHub Pages.

### Other CI systems and scripts

The CLI is a single binary with no runtime dependencies and no network access. Any
system that can download it works the same way:

```sh
tar -xzf myfonty-0.1.0-linux-x64.tar.gz
./myfonty-0.1.0-linux-x64/myfonty build glyphs --strict --json > report.json
jq '.diagnostics[] | select(.severity != "info")' report.json
```

Shell completions and man pages: `myfonty completions zsh`, `myfonty man --out ./man`.

## 6. Where to go next

| Question | Document |
|---|---|
| Every option | [CONFIG.md](CONFIG.md), [CLI.md](CLI.md) |
| How are files mapped to characters? | [GLYPH-NAMING.md](GLYPH-NAMING.md) |
| How are spacing and kerning made, and how do I adjust them? | [SPACING.md](SPACING.md), [CONFIG.md](CONFIG.md#spacing) |
| Why is my `g` floating? | [PLACEMENT.md](PLACEMENT.md), [TROUBLESHOOTING.md](TROUBLESHOOTING.md) |
| What is inside the files? | [FORMATS.md](FORMATS.md) |
| Several weights, variable fonts? | [WEIGHTS.md](WEIGHTS.md), [VARIABLE.md](VARIABLE.md) |
| How is it built? | [ARCHITECTURE.md](ARCHITECTURE.md) |
