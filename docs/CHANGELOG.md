# Changelog

All notable changes to MyFonty are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). Pre-1.0, minor versions may contain
breaking changes to the configuration format, the CLI or the Rust API; they are called out under
**Changed** / **Removed**.

To make a release: move the entries of "Unreleased" under a new `## [x.y.z] - YYYY-MM-DD` heading
(the release workflow copies that section into the GitHub release notes), then follow
[RELEASING.md](RELEASING.md).

## [Unreleased]

### Added

- `ignore = ["MF051"]` / `--allow MF051` silences chosen info and warning diagnostics, so `--strict` can stay on
  for real problems while a project opts out of specific findings (errors can never be silenced). The desktop
  app has an Ignored diagnostics setting and an Ignore button on each metadata finding.
- Desktop: the first build of a bare folder project asks for an output folder in a native dialog instead of
  silently writing `<input>/dist` (saved projects and an already changed output folder are not asked again).
- Spacing and kerning settings (`[spacing]`, `[[kerning]]`, per-glyph `lsb` / `rsb`; see `docs/CONFIG.md` and
  `docs/SPACING.md`): optical side bearings (`mode = "auto"`), looseness, depth and tracking, automatic pair
  kerning with threshold and limit, and manual pairs. `format_version` stays `1` (the keys are optional);
  older MyFonty versions reject files that use them as unknown keys.
- CLI: `--spacing`, `--looseness` (0.3-3), `--depth` (0-60), `--tracking`, `--kerning`, `--kern-threshold`,
  `--kern-limit` and the repeatable `--kern LEFT,RIGHT=VALUE`; out-of-range values exit with code 2. `init`
  writes documented `[spacing]` keys and a commented `[[kerning]]` example.
- Core: `preview()` returns `lsb` / `rsb` per glyph and the kerning pair list (`kerning`, `kerning_count`);
  `BuildReport` has `kerning_pairs`; `validate_spacing()` is shared by the CLI, `preview()` and `build()`.
  All JSON changes are additive.
- Desktop: Settings > Spacing & kerning (with a live spacing preview strip, a kerning pair table and a manual
  pair editor), side-bearing overlay and `lsb` / `rsb` fields in the glyph detail pane, diagnostics
  `MF060`-`MF063` with *Go to glyph*.

- Versioned project files (`docs/PROJECT-FILE.md`): `format_version` and `generator` keys, a migration
  chain with a hook for future formats, `.toml` / `.json` / `.myfonty` by extension, atomic saving, relative
  in-folder paths, Windows-style paths accepted, `myfonty_core::{save_config, convert_project,
  migrate_project, read_project}`. Newer files are refused with an upgrade message.
- Metadata review `MF050`-`MF059` (`myfonty_core::metadata_advice`): default family, empty copyright or
  license, placeholder vendor ID, malformed version, missing designer, non-http URLs, bad PostScript name,
  over-long names. Reported by every build (warnings and infos; `--strict` promotes the warnings), by
  `myfonty project show`, and live in the desktop Build view.
- `output.bump_version` (`none` / `patch` / `minor` / `major`) and `myfonty build --bump-version`: the version
  is raised after a successful build and written back to the project file (TOML edited in place). The
  desktop Build view has the same option. `BuildReport` gained `version` and `new_version`.
- CLI: `myfonty init --format toml|json` (or a `*.json` file name), `myfonty project show | convert | migrate`,
  `myfonty.json` is discovered like `myfonty.toml`.
- Desktop: Metadata card at the top of the Build view, TOML and JSON save filters, open and drag and drop for
  all project extensions, recent list with project files and automatic removal of missing entries.

### Changed

- **Fonts built from existing projects change:** the default `spacing.mode = "auto"` replaces the fixed
  side bearing with optical spacing, and `spacing.kerning = "auto"` adds a GPOS `kern` feature. Use
  `spacing.mode = "uniform"` with `spacing.kerning = "off"` for the previous metrics.
- `--strict` now also fails on the metadata review warnings (for example a project that still has the
  default family `MyFont`, an empty copyright or license, or the vendor ID `NONE`). Fill in the metadata, or
  do not use `--strict`.
- Saving a project rewrites the file in the current format and does not keep comments (the version
  write-back after a build edits one line in place and does keep them).
- Rust workspace: `myfonty-model` (config, font, diagnostics), `myfonty-import` (folder scan, file-name
  to codepoint mapping, SVG to outlines, scaling, baseline placement and spacing), `myfonty-sfnt`
  (TrueType and OpenType/CFF writers, structural validator), `myfonty-web` (WOFF, WOFF2, EOT, SVG font,
  CSS, specimen, manifest), `myfonty-core` (scan / preview / build / validate facade).
- `myfonty` command line: `build` (with `--watch` and `--json`), `scan`, `validate`, `info`, `init`,
  `wizard`, `completions`, `man`; every setting is available as a flag and in `myfonty.toml`.
- Desktop app (Tauri 2) with glyph table and preview, settings, build and tester views, and project
  files shared with the CLI.
- Glyph naming rules: `U+XXXX`, `uniXXXX`, literal characters, Adobe Glyph List names, case keywords
  (`upper_a`), ligatures (`f_i`), alternates and stylistic sets (`a.alt`, `g.ss01`), explicit overrides.
- Placement for tight-viewBox exports (baseline inference, descenders, round overshoot, math axis) and
  for shared-artboard exports; per-glyph `bottom` / `align` / `advance` / `scale` overrides.
- Diagnostics with stable `MFxxx` codes, `--strict`, case-collision (`MF012`) and conflict (`MF011`)
  detection.
- Reproducible output: fixed timestamps via `--timestamp` or `SOURCE_DATE_EPOCH`.
- End-to-end test crate `myfonty-e2e` (synthetic fixtures, read-fonts / skrifa verification, WOFF
  round-trip, determinism, CLI smoke tests, optional fontTools and OTS cross-validation, ignored
  500-glyph benchmark) and a small committed fixture set in `tests/fixtures/mini`.
- CI (fmt, clippy, tests on Linux / macOS / Windows, MSRV, rustdoc, desktop build, `cargo deny`),
  tag-triggered release workflow (CLI archives with checksums, Tauri bundles, draft release),
  Dependabot, issue and pull request templates.
- Documentation: usage, configuration reference, troubleshooting, architecture, formats, naming,
  placement, CLI, contributing, security, roadmap and release guides.

### Fixed

- SVGs whose `width`/`height` aspect differs from the `viewBox` (or use `preserveAspectRatio`) are no
  longer distorted or shifted: glyph geometry is always in viewBox units with the viewBox corner as origin.
- `vertical = auto` no longer mistakes equal-height tight crops (for example every capital cropped to the
  same height) for a shared artboard; `frame` needs padding evidence in the ink as well.
- A single unparsable or over-limit SVG (`MF020`, `MF025`, `MF027`, `MF028`) is skipped with a warning
  instead of aborting the build (`--strict` still fails on it).
- `metrics.tolerance` / `--tolerance` is applied to the TrueType output and validated (0 < value <= 10).
- Default `ascent`, `descent`, `cap_height` and `side_bearing` follow `units_per_em` when it is not 1000
  (`MF035`).
- Paths whose contours cross each other (even-odd overlaps) get an `MF029` warning.

### Security

- Untrusted-input limits for SVG files (`[input.limits]`): file size (`MF025`), file count (`MF026`),
  path segments / contours / elements / nesting / dash explosion (`MF027`) and coordinate range
  (`MF028`), including protection against `<use>` "billion laughs" files and very deep nesting.
- Output safety: `output.basename` with separators or `..` is rejected; outputs are written atomically
  after everything was built; a build never overwrites an `.svg` in the input folder.
- Desktop app: font reads, validation, "show in file manager" and project saves are restricted to
  folders and files the app knows about (paths are canonicalised); project files must be `.toml` / `.json`.

### Changed

- CLI: `-q` no longer hides the cause of a failure (warnings promoted by `--strict` are printed);
  a missing or non-folder input path is exactly exit 2, an unreadable input folder exit 3.
- Desktop app: saving a project opened from a `.json` file now writes JSON.

[Unreleased]: https://github.com/CryptVenture/MyFonty/commits/main
