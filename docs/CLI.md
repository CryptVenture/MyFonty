# `myfonty` command line

The CLI is a thin front end over `myfonty-core`: it parses flags, maps them onto
`Config` (see `crates/myfonty-model/src/config.rs`), calls `scan` / `build` /
`validate_file`, and renders the result. It contains no font logic.

```
myfonty [GLOBAL OPTIONS] <COMMAND>

Commands:
  build        Build font files from a folder of SVGs (default headless pipeline)
  scan         List SVG files and how each name maps to a codepoint / ligature
  validate     Structurally validate existing font files
  init         Write a commented myfonty.toml template
  wizard       Guided prompts, then save myfonty.toml and build   (alias: interactive)
  info         Print names, metrics, glyph count and tables of a font file
  completions  Generate shell completions on stdout
  man          Generate man pages (stdout, or files with --out DIR)
```

Running `myfonty` with no command builds when `./myfonty.toml` exists, otherwise prints help.

## Global options

| Flag | Meaning |
|------|---------|
| `-q`, `--quiet` | Only errors (and `--json` output). |
| `-v`, `--verbose` | Info diagnostics and per-stage progress lines (repeatable). |
| `--color auto\|always\|never` | Colour. `auto` honours `NO_COLOR`, `CLICOLOR`, `CLICOLOR_FORCE` and disables colour when the stream is not a terminal. |
| `-V`, `--version` | Version plus git hash, target triple and profile. |

## Output contract

* **stdout** carries results only: the scan table, `--json` documents, `info`, `init --stdout`,
  completions, man pages.
* **stderr** carries logs: progress, diagnostics, summaries, errors. The indicatif progress bar
  is only drawn when stderr is a terminal and `--quiet` is not set; otherwise `-v` prints one
  line per stage.
* A closed pipe (`myfonty scan | head`) ends quietly with exit 0.

### Exit codes

| Code | Meaning |
|------|---------|
| 0 | Success. |
| 1 | Build or validation failure: diagnostics of severity `error` (or `warning` with `--strict`), pipeline errors. |
| 2 | Usage or configuration error: bad flag value, unknown key in `myfonty.toml`, missing input folder, no formats selected, wizard without a TTY. |
| 3 | I/O error: unreadable/missing config or font file, unwritable output. |

### Diagnostics

Printed on stderr grouped by severity, errors first, then warnings, then (with `-v`) infos:

```
error[MF011] two files map to U+0041
  --> file uni0041.svg, glyph A
warning[MF013] cannot map `logo.svg` to a codepoint
  --> file logo.svg
```

## `myfonty build [DIR] [options]`

`DIR` is the SVG folder (overrides `input.dir`).

**Project file discovery:** `-c/--config FILE` if given; otherwise `DIR/myfonty.toml` when `DIR`
is given and the file exists; otherwise `./myfonty.toml` when no `DIR` is given and it exists;
otherwise built-in defaults. Relative `input.dir` / `output.dir` inside the file are resolved
against the file's folder; `DIR` and `-o` are relative to the working directory. Flags always
override file values; unset flags never touch them.

| Option | `Config` field |
|--------|----------------|
| `--recursive` / `--no-recursive` | `input.recursive` |
| `--prefer error\|first\|last\|largest` | `input.prefer` |
| `--pua` / `--no-pua` | `input.pua` |
| `--family`, `--style`, `--full-name`, `--postscript-name` | `names.family`, `names.subfamily`, `names.full_name`, `names.postscript_name` |
| `--font-version`, `--copyright`, `--trademark`, `--license`, `--license-url`, `--description` | `names.version` ... `names.description` |
| `--designer`, `--designer-url`, `--manufacturer`, `--vendor-url`, `--vendor-id` | `names.designer` ... `names.vendor_id` |
| `--weight 1..1000`, `--width 1..9`, `--italic` / `--no-italic`, `--italic-angle DEG` | `style.*` |
| `--upem`, `--ascent`, `--descent`, `--line-gap`, `--cap-height` | `metrics.units_per_em`, `ascent`, `descent`, `line_gap`, `cap_height` |
| `--scale auto\|N`, `--vertical auto\|frame\|tight`, `--horizontal auto\|ink\|frame` | `metrics.scale`, `vertical`, `horizontal` |
| `--frame-baseline F`, `--side-bearing N`, `--space-width N`, `--tolerance F` | `metrics.frame_baseline`, `side_bearing`, `space_width`, `tolerance` |
| `--ligatures` / `--no-ligatures`, `--alternates` / `--no-alternates` | `features.ligatures`, `features.alternates` |
| `-o, --out DIR`, `--basename NAME` | `output.dir`, `output.basename` |
| `-f, --format ttf,otf,woff,woff2,eot,svg\|all` (comma separated or repeated; replaces the set) | `output.formats` |
| `--timestamp SECONDS` | `output.timestamp` (default `SOURCE_DATE_EPOCH`, else now) |
| `--strict` / `--no-strict` | `strict` |
| `--font-display auto\|block\|swap\|fallback\|optional`, `--url-prefix P` | `web.font_display`, `web.url_prefix` |
| `--unicode-range` / `--no-unicode-range`, `--no-css` / `--css`, `--no-specimen` / `--specimen` | `web.unicode_range`, `web.css`, `web.specimen` |

Per-glyph overrides (`[glyphs."<stem>"]`) exist only in `myfonty.toml`.

CLI-only options: `--json` (print core's `BuildReport` on stdout), `--watch`.

**`--json`.** On success stdout is exactly the serde form of `BuildReport`
(`family`, `subfamily`, `glyph_count`, `output_dir`, `artifacts[]`, `diagnostics[]`). On failure
stdout is `{"error": "<message>", "diagnostics": [Diagnostic...]}` and the exit code is non-zero.
`Diagnostic` is `{severity: "info"|"warning"|"error", code, message, file, glyph}`.

**`--watch`.** Polls modification times and sizes of the `*.svg` files in the input folder
(recursively when `input.recursive`) plus the project file every 500 ms (`--poll-interval MS`,
hidden), rebuilds on change, re-reads `myfonty.toml` (flags still apply), and keeps running after
failed builds. The output folder is excluded so an SVG font written into it cannot retrigger a
build. Stop with Ctrl-C.

## `myfonty scan [DIR] [-c FILE] [config flags] [--json]`

Prints a table (`FILE  MAPPING  GLYPH`) on stdout and diagnostics + a summary line on stderr.
Exit 1 when there are error diagnostics (or warnings with `--strict`).

`--json` prints:

```json
{
  "entries": [
    {"file": "dir/A.svg", "stem": "A",
     "mapping": {"kind": "codepoint", "codepoint": 65, "text": "A"},
     "glyph_name": "A"}
  ],
  "diagnostics": []
}
```

`mapping.kind` is one of `notdef`, `codepoint` (`codepoint`, `text`), `ligature`
(`codepoints[]`, `text`), `alternate` (`base` = another mapping, `tag`), `unmapped`.
(`myfonty-import`'s `Mapping` is not `Serialize`, so the CLI owns this documented wire shape.)

## `myfonty validate FONT... [--strict] [--json]`

Runs `validate_file` on each font. Per file stdout shows `ok`/`FAIL` with counts; diagnostics go
to stderr. `--json` prints `[{"file", "ok", "error", "diagnostics": [...]}]`. Exit 1 if any
file fails, 3 if any file could not be read.

## `myfonty init [DIR] [--force] [--stdout] [config flags]`

Writes `DIR/myfonty.toml` (default `.`). The template is `Config::default()` (plus any flags,
e.g. `--family Acme`) serialised through `toml`, so defaults can never drift from the model, with a
documentation comment on every key. Optional keys that are `None` by default (`full_name`,
`postscript_name`, `space_width`, `basename`, `timestamp`) appear commented out, and a commented
`[glyphs."..."]` example is appended. Refuses to overwrite without `--force` (exit 2). A unit test
fails if a new `Config` key lacks a doc comment in `crates/myfonty-cli/src/template.rs`.

## `myfonty wizard [DIR] [-c FILE]` (alias `interactive`)

Scans `DIR` (default `.`), reports what it found, then asks for family, style, version,
designer, copyright, license, formats, output folder, ligatures and PUA, optionally advanced
metrics and web options; then offers to save `myfonty.toml` and to build immediately. Enter
accepts the `[default]`. An existing project file can be used as the starting point.

The wizard requires stdin **and** stderr to be terminals. Otherwise it exits 2 immediately with a
message pointing to `init` + `build` instead of hanging.

## `myfonty info FONT [--json]`

Reads a TTF/OTF with `read-fonts` and prints file size, flavour (`truetype`/`cff`), family,
style, full and PostScript names, version, designer, copyright, license, glyph count, units per
em, ascent/descent/line gap, cap height, x-height, weight/width class, italic angle and the
table directory. WOFF/WOFF2 files are compressed, so only the container header is summarised
(flavour, table count, WOFF table tags); run `info` on the TTF/OTF. Exit 3 if unreadable, 1 if
it is not a font.

## `myfonty completions <bash|zsh|fish|powershell|elvish>`

Writes the completion script to stdout, e.g.
`myfonty completions zsh > ~/.zfunc/_myfonty`.

## `myfonty man [--out DIR]`

Without `--out` prints the top-level man page (roff) on stdout. With `--out DIR` writes
`myfonty.1` and one `myfonty-<command>.1` per subcommand.

## Examples

```sh
myfonty init ./my-glyphs --family "Hand Drawn" --designer "Me"
myfonty scan ./my-glyphs
myfonty build ./my-glyphs -f ttf,woff2 --font-display swap -o dist
myfonty build --json --strict --timestamp 1700000000   # reproducible CI build
myfonty build --watch                                   # rebuild while you draw
myfonty validate dist/*.ttf && myfonty info dist/HandDrawn-Regular.ttf
```
