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
  init         Write a commented myfonty.toml (or myfonty.json) template
  project      Show, convert and migrate project files (show | convert | migrate)
  install      Install the built fonts for the current user (see INSTALL.md)
  uninstall    Remove fonts that `myfonty install` installed
  wizard       Guided prompts, then save myfonty.toml and build   (alias: interactive)
  info         Print names, metrics, glyph count and tables of a font file
  completions  Generate shell completions on stdout
  man          Generate man pages (stdout, or files with --out DIR)
```

Running `myfonty` with no command builds when `./myfonty.toml` (or `./myfonty.json`) exists, otherwise prints help.

## Global options

| Flag | Meaning |
|------|---------|
| `-q`, `--quiet` | Hide progress, summaries, info and warnings. Errors, and every diagnostic that made the command fail (including warnings promoted by `--strict`), are always printed together with the error line. `--json` output is unaffected. |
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
| 2 | Usage or configuration error: bad flag value, unknown key in the project file (the message names the key and the file), a project file with a newer `format_version`, `--format toml|json` outside `init`, input path (the `DIR` argument or `input.dir`) that does not exist or is not a folder, no formats selected, unsafe `output.basename`, wizard without a TTY. |
| 3 | I/O error: unreadable/missing config or font file, an input folder that exists but cannot be read, unwritable output. |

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

**Project file discovery:** `-c/--config FILE` if given (`.toml` is TOML, `.json` / `.myfonty` are JSON, see
[PROJECT-FILE.md](PROJECT-FILE.md)); otherwise `DIR/myfonty.toml` (then `DIR/myfonty.json`) when `DIR`
is given and the file exists; otherwise `./myfonty.toml` (then `./myfonty.json`) when no `DIR` is given and it exists;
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
| `--spacing auto\|uniform\|keep`, `--looseness N`, `--depth N`, `--tracking N` | `spacing.mode`, `looseness` (0.3-3), `depth` (0-60), `tracking` |
| `--kerning auto\|off`, `--kern-threshold N`, `--kern-limit N` | `spacing.kerning`, `kern_threshold`, `kern_limit` |
| `--kern LEFT,RIGHT=VALUE` (repeatable) | adds to `[[kerning]]`; a pair given again replaces the file's value |
| `--ligatures` / `--no-ligatures`, `--alternates` / `--no-alternates` | `features.ligatures`, `features.alternates` |
| `--master NAME:WEIGHT[:DIR]` (repeatable), `--instance NAME:WEIGHT` (repeatable) | `[[masters]]`, `[[instances]]` (see [Weights](#weights)) |
| `--no-variable`, `--no-static-instances` | `variable.enabled = false`, `variable.static_instances = false` |
| `--synth-strength N`, `--synth-contrast N`, `--synth-corners miter\|round\|bevel`, `--synth-miter-limit N`, `--no-keep-heights`, `--no-respace` | `synthesis.strength`, `contrast`, `corners`, `miter_limit`, `keep_heights`, `respace` |
| `-o, --out DIR`, `--basename NAME` | `output.dir`, `output.basename` |
| `-f, --format ttf,otf,woff,woff2,eot,svg\|all` (comma separated or repeated; replaces the set) | `output.formats` |
| `--timestamp SECONDS` | `output.timestamp` (default `SOURCE_DATE_EPOCH`, else now) |
| `--strict` / `--no-strict` | `strict` |
| `--allow CODE[,CODE...]` (repeatable) | adds to `ignore`: silences these info/warning diagnostics (e.g. `--allow MF051,MF052`), so they are neither shown nor fatal under `--strict`. Errors cannot be silenced; a mistyped code is a usage error (exit 2) |
| `--font-display auto\|block\|swap\|fallback\|optional`, `--url-prefix P` | `web.font_display`, `web.url_prefix` |
| `--unicode-range` / `--no-unicode-range`, `--no-css` / `--css`, `--no-specimen` / `--specimen` | `web.unicode_range`, `web.css`, `web.specimen` |

Per-glyph overrides (`[glyphs."<stem>"]`, including `lsb` / `rsb`) exist only in `myfonty.toml`.

**Spacing and kerning flags** (help heading *Spacing & kerning*; see [SPACING.md](SPACING.md) and
[CONFIG.md](CONFIG.md#spacing)). `--looseness` must be 0.3 to 3 and `--depth` 0 to 60 (percent of the
x-height), otherwise the command exits with code 2 and names the bad value; the same ranges are checked for
values that come from a project file. `--tracking` takes a negative number (`--tracking -8`).
`--kern A,V=-60` adds a manual pair (LEFT and RIGHT are a character, `U+XXXX` or a glyph name, VALUE is
whole font units, negative = closer); for a comma use `U+002C`. `--kern` can be repeated and works on
`build`, `scan` and `init` (where the pairs are written to the generated project file).

```sh
myfonty build ./glyphs --looseness 1.15 --kern A,V=-60 --kern T,period=-40
myfonty build ./glyphs --kerning off          # no automatic pairs; manual pairs still written
myfonty build ./glyphs --spacing keep         # keep the spacing drawn in the artboards
```

### Weights

A project with extra weights (see [WEIGHTS.md](WEIGHTS.md) and [CONFIG.md](CONFIG.md#masters-extra-weights))
builds a variable font and one static font per weight. The base master is the folder `DIR` / `input.dir` at
`--weight` (default 400). The flags are shared by `build`, `scan` and `init`, and only override fields:

* `--master NAME:WEIGHT[:DIR]` adds a weight. `NAME` and `WEIGHT` are read from the left, everything after
  the second `:` is the folder, so Windows paths work (`--master Bold:700:C:\fonts\Bold`). Without `DIR`
  the weight is synthesized from the base; with it, the folder holds the SVGs you drew for that weight, with
  the same file names as the base. A relative `DIR` is relative to the working directory.
* `--instance NAME:WEIGHT` adds a named weight between the masters (for example `Medium:500`).
* **Replacement rule:** when at least one `--master` is given it **replaces** the whole `[[masters]]` list
  of the project file; likewise `--instance` replaces `[[instances]]`. Without these flags the lists from the
  file are used unchanged. (Replacing keeps the weights unique and the result predictable; repeat the
  flag for every master you want.)
* `--no-variable` skips `<Family>-VF.*`; `--no-static-instances` skips the per-weight files. Switching both
  off with masters present is an error.
* `--auto-weights`: with no `--master`, synthesize the standard weights Light (300) to Black (900) around `--weight` (config: `synthesis.auto_weights`).
* `--detect-weight`: build the automatic family around the weight the drawing measures (stem against cap height) when it differs from `--weight` by 150 or more (config: `synthesis.detect_weight`). `--weight` itself is never rewritten.
* `--no-limit-range`: with `--auto-weights`, make every standard weight even where the design cannot take it cleanly (config: `synthesis.limit_range = false`).
* `--synth-strength N` (0.1 to 4), `--synth-contrast N` (0 to 1), `--synth-corners miter|round|bevel`,
  `--synth-miter-limit N` (1 to 20), `--no-keep-heights`, `--no-respace` tune synthesized weights.

### Italics

* `--make-italic` also builds an italic of every style (synthesized, or drawn where `--italic-dir` has the glyph);
  `--no-make-italic` turns off what the project file enabled. Config: `italic.enabled`.
* `--slant DEG` sets the lean (-30 to 30; default 12; `0` adds no slant, for fonts that already lean). Config: `italic.angle`.
* `--italic-dir DIR` is a folder of drawn italic glyphs (same file names as the input folder). It implies `--make-italic`. Config: `italic.dir`.
* `--no-italic-compensate` skips the stroke compensation of synthesized italics. Config: `italic.compensate`.

`--italic` (and `--italic-angle`) are different: they mark the base font itself as italic. Combining them with
`--make-italic` is a usage error. See [ITALICS.md](ITALICS.md).

An invalid value (`--master Bold` without a weight, weight 0 or 1001, a duplicate weight or name, an
instance outside the masters, a missing master folder, `--synth-contrast 2`) is a usage error, exit 2, and
nothing is built.

```sh
myfonty build ./Regular --master Light:300:./Light --master Bold:700:./Bold   # drawn Light and Bold
myfonty build ./Regular --master Light:300 --master Bold:700 --instance Medium:500   # all synthesized
myfonty build ./Regular --master Bold:700 --synth-corners round --no-static-instances
```

Output: the variable font `<Family>-VF.ttf` (+ `.woff`, `.woff2` when selected), then one static font per
weight `<Family>-<Instance>.<ext>` in every selected format. With `--format` containing `eot`, `otf` or `svg`
the variable font is skipped for that format with an info diagnostic (`MF080` EOT, `MF081` OTF, `MF082` SVG)
and the static instances are still written.

CLI-only options: `--json` (print core's `BuildReport` on stdout), `--watch`, `--bump-version`.

**`--bump-version none|patch|minor|major`.** Overrides `output.bump_version`. After a **successful** build
(never after a failure, never with `--watch`) the font version is increased (`1.234`: patch `1.235`, minor
`1.240`, major `2.000`; see [PROJECT-FILE.md](PROJECT-FILE.md#version-bump)) and written back to the project file
the configuration was loaded from: TOML files are edited in place (comments stay), JSON files are rewritten, and
other flags are never saved into the file. If no project file was loaded, nothing is written and the next
version is printed. The build itself uses the version before the bump.

**`--json`.** On success stdout is exactly the serde form of `BuildReport`
(`family`, `subfamily`, `version`, `new_version`, `glyph_count`, `kerning_pairs`, `output_dir`, `artifacts[]`, `diagnostics[]`, `weights[]`; `new_version` is `null` unless a bump was applied). With extra weights, `weights` is `[{name, weight, synthetic}]` sorted by weight (empty otherwise) and font artifacts carry `variable: true` (the variable font and its WOFF/WOFF2) or `instance` and `weight` (static fonts); those keys are absent for ordinary builds. With an italic companion the italic files carry `italic: true` and the report has `italic: {angle, drawn, synthesized}` (absent otherwise). On failure
stdout is `{"error": "<message>", "diagnostics": [Diagnostic...]}` and the exit code is non-zero.
`Diagnostic` is `{severity: "info"|"warning"|"error", code, message, file, glyph}`.

**`--watch`.** Polls modification times and sizes of the `*.svg` files in the input folder
(recursively when `input.recursive`) plus the project file every 500 ms (`--poll-interval MS`,
hidden), rebuilds on change, re-reads `myfonty.toml` (flags still apply), and keeps running after
failed builds. The output folder is excluded so an SVG font written into it cannot retrigger a
build. Stop with Ctrl-C.

**Output listing.** After a successful build the files are listed on stderr, grouped: the variable font
first, then the static fonts by weight, then the CSS, specimen and manifest. The summary line mentions the
number of weights for a multi-weight family. With `--make-italic` the italic files are listed with their upright
weight and a line says how many glyphs were drawn and how many synthesized.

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

With extra weights (`--master` or `[[masters]]`) the summary also lists the weight folders: for each weight
its name, weight, folder (or `synthesized`), file count and which glyphs of the base folder it lacks. A
missing glyph is held flat or repaired from the base when building (diagnostics `MF070`-`MF079`, see
[WEIGHTS.md](WEIGHTS.md)).

With an italic companion (`--make-italic` or `--italic-dir`) the summary also reports the **italic coverage**:
how many glyphs are drawn, which ones will be synthesized, and files in the italic folder that are not used
(`MF141`, `MF142`). `--json` adds an `italic` object (`enabled`, `angle`, `dir`, `files`, `drawn`, `synthesized`,
`total`, `fallback[]`, `extra[]`, `diagnostics[]`).

`mapping.kind` is one of `notdef`, `codepoint` (`codepoint`, `text`), `ligature`
(`codepoints[]`, `text`), `alternate` (`base` = another mapping, `tag`), `unmapped`.
(`myfonty-import`'s `Mapping` is not `Serialize`, so the CLI owns this documented wire shape.)

## `myfonty validate FONT... [--strict] [--json]`

Runs `validate_file` on each font. Per file stdout shows `ok`/`FAIL` with counts; diagnostics go
to stderr. `--json` prints `[{"file", "ok", "error", "diagnostics": [...]}]`. Exit 1 if any
file fails, 3 if any file could not be read.

## `myfonty init [DIR|FILE] [--format toml|json] [--force] [--stdout] [config flags]`

Writes `DIR/myfonty.toml` (default `.`), or `DIR/myfonty.json` with `--format json`. An argument that ends in
`.toml`, `.json` or `.myfonty` is used as the project file itself (`myfonty init proj.json`); the format then
comes from the name, and `--format` must agree with it (exit 2 otherwise). `--format` is the same flag as the
font `--format ttf,woff2`: `toml` / `json` select the project syntax, any other value is a font format
(`init --format json,ttf`); other commands reject `toml` / `json`. JSON projects have no comments; they carry
`format_version` and `generator`. The template is `Config::default()` (plus any flags,
e.g. `--family Acme`) serialised through `toml`, so defaults can never drift from the model, with a
documentation comment on every key. Optional keys that are `None` by default (`full_name`,
`postscript_name`, `space_width`, `basename`, `timestamp`) appear commented out, and a commented
`[glyphs."..."]` example and a commented `[[kerning]]` example are appended. Refuses to overwrite without `--force` (exit 2). A unit test
fails if a new `Config` key lacks a doc comment in `crates/myfonty-cli/src/template.rs`.

## `myfonty project <show | convert | migrate>`

Thin wrappers over `myfonty-core`'s project API ([PROJECT-FILE.md](PROJECT-FILE.md)).

* `myfonty project show FILE [--json] [--strict]` loads the file (migrating in memory), prints a summary
  on stdout (project, font and version, designer, copyright, license, vendor ID, input, output and formats,
  bump setting, number of per-glyph overrides, and a **Weights** section for multi-weight projects: base
  weight, each master with its weight and folder or `synthesized`, the instances and the variable /
  static switches) and the metadata review (`MF050`-`MF059`, infos included) on
  stderr. Exit 0, or 1 with `--strict` when the review has warnings. `--json` prints
  `{file, format, declared_format_version, current_format_version, needs_migration, config, advice[]}` where
  `config` is the resolved configuration (relative paths made absolute).
* `myfonty project convert FROM TO [--force]` writes `FROM` as `TO` in the format of `TO`'s extension
  (`.toml`, `.json`, `.myfonty`), re-basing relative paths. Exit 2 if `TO` exists (without `--force`), has
  another extension, or is the same file as `FROM`.
* `myfonty project migrate FILE` rewrites `FILE` in the current `format_version` and keeps the original as
  `FILE.bak` (`.bak.1`, ... if taken). A file that is already current is not touched.

Errors use the usual codes: 2 for an invalid or too-new project file, 3 for a missing or unwritable one.

## `myfonty package [DIR|CONFIG] [config flags] [--json]`

Zips an existing build (found through the `myfonty.json` in its output folder) without rebuilding: fonts,
web files, licence, README, checksums. `DIR` is a project folder or an output folder; `CONFIG` a project
file. Honours `--package-license`, `--package-license-file`, `--package-extra`, `--package-name`, `--strict`.
`myfonty build --package` does the same after building. See [PACKAGING.md](PACKAGING.md). Exit 2 for a bad
`[package]` setting, 1 when a file changed since the build (`MF124`).

## `myfonty licenses [--json]`

Lists the licence catalog: id, name, SPDX id and the matching `--package-license` value.

## `myfonty install [DIR|CONFIG|FONT...]` and `myfonty uninstall [DIR|CONFIG]`

Per-user install of the built TTF/OTF fonts; no administrator rights, never the system font folders. Full
behaviour per platform: [INSTALL.md](INSTALL.md).

| Option | Meaning |
|---|---|
| `DIR\|CONFIG\|FONT...` | a folder of fonts, a project folder / project file (its `output.dir`), or font files; none = the project in the working folder |
| `-f, --format ttf\|otf` | one format only (default: TTF, OTF for a style without TTF; never both) |
| `--variable` | install the variable font instead of the static fonts |
| `-y, --yes` | replace an installed copy without asking |
| `--dest DIR` | only copy into `DIR` (no `fc-cache`, no registry); also the folder of its install record |
| `--json` | stdout: `{"status": "installed"\|"up-to-date"\|"already-installed", ...}` |

If the fonts are already installed and identical: "already up to date", exit 0. If they differ, a terminal gets
`Replace the installed copy? [y/N]`; without a terminal or with `--json` nothing is replaced and the exit code is 1
unless `--yes`. Refused fonts (`MF133`), nothing to install (`MF136`) and write failures (`MF134`) exit 1; a bad
argument exits 2. `uninstall` removes only the files listed in the install record (`--family NAME`, repeatable,
needs no build output; `--dest DIR` for a copy-only install) and says so when nothing was installed.

`myfonty build ... --install` (with `--install-format ttf|otf`, `--install-variable`, `--yes`) installs after a
successful, validated build; exit code 1 when the install fails. Not combinable with `--watch`. With `--json`
stdout carries the build report followed by the install result.

## `myfonty wizard [DIR] [-c FILE]` (alias `interactive`)

Scans `DIR` (default `.`), reports what it found, then asks for family, style, version,
designer, copyright, license, formats, output folder, ligatures and PUA, "Add more weights? (none /
synthesize / folders)" (it asks for a comma separated `NAME:WEIGHT` list such as `Light:300,Bold:700`; with
`folders` each weight's SVGs are expected in a folder named like it next to the input folder unless you give
`NAME:WEIGHT:DIR`), optionally advanced
metrics and web options; then offers to save `myfonty.toml` and to build immediately. Enter
accepts the `[default]`. An existing project file can be used as the starting point.

The wizard requires stdin **and** stderr to be terminals. Otherwise it exits 2 immediately with a
message pointing to `init` + `build` instead of hanging.

## `myfonty info FONT [--json]`

Reads a TTF/OTF with `read-fonts` and prints file size, flavour (`truetype`/`cff`), family,
style, full and PostScript names, version, designer, copyright, license, glyph count, units per
em, ascent/descent/line gap, cap height, x-height, weight/width class, italic angle and the
table directory. For a **variable font** it also lists the axes (`wght` minimum, default, maximum) and the
named instances. WOFF/WOFF2 files are compressed, so only the container header is summarised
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
myfonty build --looseness 1.1 --kern A,V=-60            # airier spacing and one manual kerning pair
myfonty build --bump-version patch                      # 1.000 -> 1.001 in myfonty.toml after success
myfonty build ./Regular --master Light:300 --master Bold:700   # variable font + static Light/Regular/Bold
myfonty project show myfonty.toml --strict              # review the metadata without building
myfonty project convert myfonty.toml myfonty.json
```
