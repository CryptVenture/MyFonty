# Project files

A MyFonty **project file** stores every setting of a font: names and license, style, metrics,
per-glyph overrides, output formats and the version. The command line, the desktop app and the
library all read and write the same file, so you can build in the app today, fix a metric in a text
editor tomorrow and rebuild in CI next week. All logic lives in `myfonty-core` (`project.rs`); the CLI
and the app only call it.

Contents: [formats](#formats-and-file-names) · [versioning and migration](#versioning-and-migration) ·
[TOML and JSON side by side](#toml-and-json-side-by-side) · [paths](#relative-paths) ·
[metadata review](#metadata-review-mf050-mf059) · [version bump](#version-bump) ·
[workflows](#recompile-and-fix-workflow) · [git](#committing-projects-to-git)

## Formats and file names

| Extension | Syntax | Notes |
|---|---|---|
| `.toml` (and anything unrecognised) | TOML | The default. `myfonty init` writes a fully commented template. |
| `.json` | JSON | Same keys, same names. Pretty-printed, stable key order, ends with a newline. |
| `.myfonty` | JSON | A distinct extension for double-click association. Identical to `.json`. |

The format is chosen **by extension only** (case-insensitive). `myfonty.toml` is the conventional
name; when no `-c FILE` is given the CLI looks for `myfonty.toml`, then `myfonty.json`, in `DIR` (or
the working directory). The desktop app opens a folder the same way and accepts any of the three
extensions for *Open project*, *Save As* and drag and drop.

Convert between the two syntaxes at any time:

```sh
myfonty project convert myfonty.toml myfonty.json     # paths are re-based onto the new folder
myfonty project convert project.json myfonty.toml
```

## Versioning and migration

Every file written by MyFonty starts with two keys:

```toml
format_version = 1
generator = "myfonty 0.1.0"
```

* `format_version` is the version of the **file format** (not of the font, not of MyFonty). A file
  without it is version 1 (all files written before versioning existed).
* `generator` records which MyFonty saved the file. It is informational: it is **ignored on load** and
  rewritten on every save.

Policy:

1. **Additive changes keep the version.** A new optional key (with a default) does not bump
   `format_version`: old files keep loading and old MyFonty versions reject the new key as unknown
   (unknown keys are always errors that name the key and the file).
2. **Anything else bumps it** (renamed or removed keys, changed meaning or units). The new MyFonty ships
   a migration step `n -> n + 1` in `myfonty-core`, so older files load transparently: the file is
   parsed to a generic value, migrated step by step to the current version, and only then turned into
   the configuration. Nothing on disk changes until you save.
3. **A file with a newer `format_version` is refused** with a message telling you to upgrade MyFonty;
   it is never half-read.
4. `myfonty project migrate FILE` rewrites a file in the current version (and stamps a file that has
   no `format_version`). The original is kept as `FILE.bak` (`FILE.bak.1`, ... if that exists). A file
   that already declares the current version is left alone.

**Spacing and kerning (added without a version bump).** The `[spacing]` table, the `[[kerning]]` list
and the `lsb` / `rsb` keys of `[glyphs."..."]` are optional additions, so `format_version` stays `1`.
A project written before they existed loads unchanged and gets the defaults (`spacing.mode = "auto"`,
automatic kerning), which means its font is now spaced optically and kerned the next time it is built
(set `spacing.mode = "uniform"` and `spacing.kerning = "off"` to keep the old metrics). The reverse does
not hold: a file that uses these keys is rejected by an older MyFonty as an unknown key. A saved project
always spells the `[spacing]` table out and omits `[[kerning]]` when there are no manual pairs
(TOML) or writes `"kerning": []` (JSON).

Saving always writes the current `format_version`, so opening an old project in the app and saving
upgrades it. Saving **does not keep comments or layout** (the file is regenerated); the only exception
is the version write-back below, which edits one line in place.

## TOML and JSON side by side

The same project (every key is optional; this is what `myfonty init` writes, shortened):

```toml
format_version = 1
generator = "myfonty 0.1.0"
strict = false
ignore = []

[input]
dir = "svgs"
recursive = true

[names]
family = "Hand Drawn"
version = "1.200"
copyright = "Copyright (c) 2026 Example Ltd"
license_url = "https://openfontlicense.org"
vendor_id = "EXMP"

[spacing]
mode = "auto"
looseness = 1.1
tracking = 0
kerning = "auto"

[[kerning]]
left = "A"
right = "V"
value = -60

[output]
dir = "dist"
formats = ["ttf", "woff2"]
bump_version = "patch"

[glyphs."U+0067"]
bottom = -24.5
lsb = 30
```

```json
{
  "format_version": 1,
  "generator": "myfonty 0.1.0",
  "input": { "dir": "svgs", "recursive": true },
  "names": {
    "family": "Hand Drawn",
    "version": "1.200",
    "copyright": "Copyright (c) 2026 Example Ltd",
    "license_url": "https://openfontlicense.org",
    "vendor_id": "EXMP"
  },
  "spacing": { "mode": "auto", "looseness": 1.1, "tracking": 0, "kerning": "auto" },
  "kerning": [{ "left": "A", "right": "V", "value": -60 }],
  "output": { "dir": "dist", "formats": ["ttf", "woff2"], "bump_version": "patch" },
  "glyphs": { "U+0067": { "bottom": -24.5, "lsb": 30 } },
  "strict": false,
  "ignore": []
}
```

A multi-weight project adds the optional `[[masters]]`, `[[instances]]`, `[variable]` and `[synthesis]`
keys (see [CONFIG.md](CONFIG.md#masters-extra-weights)); in JSON they are the arrays `"masters"` and
`"instances"` and the objects `"variable"` and `"synthesis"`:

```toml
[[masters]]
name = "Light"
weight = 300
dir = "Light"          # relative to this file, like input.dir

[[masters]]
name = "Bold"
weight = 700           # no dir: synthesized

[variable]
enabled = true
static_instances = true
```

An italic companion adds the optional `[italic]` table (`enabled`, `angle`, `dir`, `compensate`, see
[CONFIG.md](CONFIG.md#italic) and [ITALICS.md](ITALICS.md)). It is optional too, and `format_version` stays `1`.

These keys are optional and **`format_version` stays `1`**: a project without masters is read and built as
before. Because they are new keys, an older MyFonty (which rejects unknown keys) cannot open a project that
uses them. A saved file always contains the whole configuration, so even a single-style project written by
this version contains `masters = []`, `instances = []`, `[variable]` and `[synthesis]` with their defaults
(`synthesis.detect_weight = false`, `synthesis.limit_range = true`; both are additive keys, `format_version` stays 1).

The full key list is in [CONFIG.md](CONFIG.md). `tests/fixtures/mini/` contains `myfonty.toml` and
`myfonty.json` that a test proves load to the same configuration.

## Relative paths

* On **load**, a relative `input.dir` / `output.dir` / `masters[].dir` is resolved against the folder that contains the
  project file (not the working directory). Command-line paths are relative to the working directory.
* On **save**, `input.dir`, `output.dir` and every `masters[].dir` and `italic.dir` that live **inside** the project's folder are written
  relative (`"svgs"`, `"out/fonts"`, `"."` for the folder itself) with `/` separators, so the whole
  folder can be moved, zipped or committed. Paths outside the folder stay absolute.
* **Windows-style paths** are accepted everywhere: `dir = "..\\glyphs\\caps"` (TOML) or
  `"..\\glyphs\\caps"` (JSON) work on macOS and Linux too, because relative paths have `\` read as
  `/`. A Windows absolute path (`C:\Users\me\glyphs`, `\\server\share`) is kept exactly as written; it
  can only be used on Windows.
* Saving is **atomic**: the file is written to a temporary file in the same folder and renamed over the
  target, so a crash or a full disk never leaves a half-written project. A symlinked project file is
  written through the link.

## Metadata review (MF050-MF059)

`myfonty_core::metadata_advice(&Config)` reviews the fields that end up in the font's `name` table.
It never changes anything and never fails a build by itself.

* `build()` appends the findings to `BuildReport.diagnostics`, so the CLI prints them and `--json`
  includes them. They are **Warnings or Infos, never Errors**: a normal build succeeds. **`--strict` /
  `strict = true` promotes the warnings** like any other, so `myfonty build --strict` fails on a fresh
  `init` project until the metadata is filled in (infos never fail). A project can opt out of single
  findings with `ignore = ["MF051"]` (CLI `--allow MF051`; in the desktop app the **Ignore** button next to
  a finding, or Settings > Output formats > Ignored diagnostics): ignored codes are not reported and never
  fail `--strict`. Under `-q` they are hidden unless
  they made the build fail.
* The desktop app calls the same function (command `metadata_advice`) on every edit and shows the
  results live in the Build view; building with warnings shows a notice but is never blocked.
* `myfonty project show FILE` prints the review for a file without building.

| Code | Severity | Raised when |
|---|---|---|
| `MF050` | warning | `names.family` is empty or still the default `MyFont`. |
| `MF051` | warning | `names.copyright` is empty. |
| `MF052` | warning | `names.license` and `names.license_url` are both empty. |
| `MF053` | warning | `names.vendor_id` is the placeholder `NONE` or not exactly four printable ASCII characters. |
| `MF054` | warning | `names.version` is not `Major.Minor` (digits, a dot, 1 to 3 digits; `1.000`, not `v1` or `Version 1.000`). |
| `MF055` | info | `names.designer` is empty. |
| `MF056` | info | `designer_url`, `vendor_url` or `license_url` is set but is not an `http://` or `https://` URL (one finding per field). |
| `MF057` | warning | `names.postscript_name` contains characters PostScript forbids (space, non-ASCII, `[](){}<>/%`) or is longer than 63; the build cleans it up. Only an explicit name is checked. |
| `MF058` | info | `names.family` or `names.subfamily` is longer than 31 characters; older Windows programs truncate such names. |
| `MF059` | warning | `output.bump_version` is set but `names.version` is not `Major.Minor`, so it cannot be bumped. |

The licence fields (`names.license`, `names.license_url`) can be filled from the standard licence
catalog: in the desktop app with the License drop-down, on the command line from `myfonty licenses`. The
`MF052` review clears once either field has text. See [PACKAGING.md](PACKAGING.md#licence).

## Version bump

`output.bump_version = "none" | "patch" | "minor" | "major"` (default `none`) raises `names.version`
**after a successful build**, so the next build of the same project gets the next version. The build
itself uses the version that was in the project when it started and reports it (`BuildReport.version`).
`build()` never writes project files and never bumps; front ends call
`apply_version_bump(&mut cfg, &report)` once a build succeeded (never after a failure), then store the
result (`BuildReport.new_version`).

The three digits after the dot are read as a two-digit **minor** and a one-digit **patch**:
`1.234` = major 1, minor 23, patch 4. Versions are `Major.Minor`; a short minor is a decimal fraction
(`1.5` is `1.500`) and the result always has three digits.

| Kind | Effect | `1.234` becomes | Carry examples |
|---|---|---|---|
| `patch` | +0.001 | `1.235` | `1.999` -> `2.000` |
| `minor` | +0.010, patch digit reset to 0 | `1.240` | `1.990` -> `2.000` |
| `major` | +1.000, minor and patch reset | `2.000` | |

Anything that is not `Major.Minor` (or a major above 32767) cannot be bumped: nothing changes and
`MF059` explains why.

* **CLI:** `myfonty build --bump-version patch|minor|major|none` (overrides `output.bump_version`).
  The new version is written to the project file the configuration was loaded from; TOML files are
  edited **in place** (one line, comments kept), JSON files are rewritten. Other flags such as `-o`
  are never written into the file. Without a project file nothing is saved and the suggested next
  version is printed. `--bump-version` conflicts with `--watch` (a setting in the file is ignored there).
  `--json` shows `version` and `new_version`.
* **Desktop:** the Build view has *After a successful build, increase the version*. When the build
  succeeds the version field updates. If a project file is open and there are no other unsaved
  changes, the file is updated immediately (project stays clean). Otherwise the project is marked
  edited and the result says so; save it to keep the new version.

## Recompile and fix workflow

**In the app.** Open the project file (or its folder, or drop it on the window; recents list both).
Fix glyph placement or metadata (Build view, *Metadata*), build, check the *Review* chips, Save.
Choose *Save As* with `.json` to switch format.

**On the command line.**

```sh
myfonty project show myfonty.toml            # summary + metadata review (add --strict to gate on warnings)
myfonty build -c myfonty.toml --bump-version patch
myfonty project migrate old-project.toml     # after upgrading MyFonty; keeps old-project.toml.bak
myfonty init --format json                   # new myfonty.json (or: myfonty init proj.json)
```

## Committing projects to git

Commit the project file and the SVG folder; ignore the output folder (or commit it deliberately).
Because in-folder paths are relative, the project works in any checkout. Prefer TOML for hand edits
(comments survive until the app saves it) and JSON when the file is machine-generated. Pin
`output.timestamp` for byte-identical rebuilds ([USAGE.md](USAGE.md#reproducible-builds)). Run
`myfonty build --strict` in CI to keep the metadata complete.
