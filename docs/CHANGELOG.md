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

### Fixed

- Windows: uninstalling the per-user (NSIS) build now removes the recorded install directory, so a later
  per-machine MSI install goes to Program Files instead of the old per-user folder.

## [0.1.0] - 2026-12-10

First public release. MyFonty turns a folder of SVG glyphs into a font family:

- **Formats:** TTF, OTF (CFF), WOFF, WOFF2, EOT and SVG fonts, plus CSS, a specimen page, a JSON manifest and a
  distribution zip package with a chosen licence; all validated structurally and cross-checked with fontTools and OTS.
- **Glyph naming and placement:** files named by code point, character, glyph name, ligature (`f_i`) or alternate
  (`a.alt`, `g.ss01`); tight or shared artboards are placed correctly; optical spacing and automatic kerning.
- **Weights:** automatic Light to Black weights around the weight your drawings really have (detected from the stems),
  or drawn masters per weight, with weight-aware spacing and kerning and one variable font (`avar`, `MVAR`) beside the
  static fonts.
- **Italics:** synthesized or drawn, per weight, with a paired italic variable font.
- **Install and distribute:** per-user font install and uninstall (macOS, Windows, Linux), installers for all three
  platforms, a desktop app (Tauri) and a headless CLI.
- **NeuRounded:** a complete demo project in `NeuRounded/`.

The entries below describe how the pieces reached this state.

### Changed

- **The variable font and the static weights agree everywhere.** An `avar` table puts every weight between two masters
  on the calibrated stem (before: linear interpolation, up to 1.3% off between Regular and Black); static instances
  use the same map and land where the variable font does at that weight (outlines within about 1 unit, equal advances
  and kerning). The planner no longer adds extra masters for the stem. `MVAR` (`unds`, `undo`, `strs`) makes the underline
  and strikeout thicken with the weight, in the static instances too (before: the base's thickness in every weight).
  The variable font is named after its default instance (a SemiBold default said `Bold`, with the bold bits), and
  `usWinAscent/Descent` are one value for the whole family, variable font included. New validator codes
  `MF160` to `MF163`; checks in `crates/myfonty-e2e/scripts/vf_check.py` (fontTools instancer, HarfBuzz, OTS).
- **Synthesized weights keep their heights, bars and structure.** Every flat and round extreme that sits on a height
  line of the font (baseline, x-height, cap height, ascender, descender and their overshoots, measured per font as
  dense clusters of glyph tops and bottoms, plus pointed tips such as `<` `>` `A` apexes) has the same height in every
  weight (within 2 units on 100+ glyph fonts; before: up to +50 on the heaviest weight, `x` `L` `n` `1`), bar centres
  (`H` `e` `A` `=` `-`) stay on their centre line, and a vertical warp that is rigid at horizontal strokes and flexible
  along steep edges takes up the rest (`synth/heights.rs`, docs/WEIGHTS.md 4.2). A glyph whose heights cannot be held at
  the full growth is retried at 75, 50 and 30% of it before it is held at its base outline, instead of getting a
  flattened wavy foot. Corner notches (the inside of `V` `w` `N` `M`) no longer block growth, overlapping same-winding
  contours (letters drawn as overlapping strokes) grow as one shape, runaway handles of tiny rounded corners fall back to
  scaling, pixel / tile glyphs (equal abutting cells) are held, and every glyph keeps the same contours and segments in
  every master by construction (a closing line that misses its start by rounding noise used to make a rounded sans `oe`
  fail the build: "master `Black` does not have the same contours and segments as the default master"). The planner
  judges text glyphs strictly and marks / symbols leniently and no longer drops a weight for symbol hairlines alone.
  `geometry_check.py` measures heights, bars, counters, widths and crossings on built fonts (upright and italic).
- **Automatic and synthesized weights are far more faithful.** The weight calibration was refitted to measured
  families (Light 0.72, SemiBold 1.44, Bold 1.65, ExtraBold 1.88, Black 2.12, 1000 at 2.38 times the Regular stem)
  and the stem-to-weight reference is now 13.0% of the cap height. Growth numbers of earlier versions are not
  reproduced; builds of existing projects with synthesized weights change.
- Fixed the main source of distorted synthesized weights: stroke-thickness rays hit the coarse polygon of the
  curve itself, so round shapes grew about half as much as straight ones. Diagonals no longer skew (per-edge
  smoothing of the growth limits).
- Synthesized weights now track the bearings of real families instead of growing into the neighbours' space: each
  side moves by a slope measured on 14 system families (straight stems -0.10, rounds -0.04, diagonals and open sides
  little, dots and `! ?` most, serif tips hardly, the space not at all, times the stem change), scaled by how much the
  glyph really grew, within a floor (a bearing never loses more than half, glyphs never touch) and a ceiling (a Light
  does not fall apart). The weights inherit the base's own spacing; the optical engine is no longer re-run on the grown
  outlines (it made open sides `E F T r` looser and `i` tighter by 10 to 24 units). Rounds no longer tighten as much as
  stems; hyphen-sized dashes no longer lengthen by the whole stem change; `respace = false` / `spacing.mode = keep`
  still keep the left bearing. Artwork that keeps its artboard frame gets the same weight-aware bearings. Calibration
  data, validation against real families and the rhythm test are in docs/WEIGHTS.md section 4.3.
- Every static instance and the variable font carry identical vertical metrics (`usWinAscent/Descent` are taken
  from the whole family, not from each instance).
- A glyph whose grown outline fails the plausibility check is held at its base outline (`MF079`) instead of
  shipping a distorted shape.

### Added

- **Kerning safety net for every weight.** After the pairs of a master are final, every letter x letter pair is checked
  at its real distance and loosened when the ink would touch (minimum gap: 18% of the master's stem, at least 1.2% em)
  or when a heavier weight lost more than 15% of the pair's base-weight gap (`MF150`, one summary per weight; `MF151`
  connected designs are left alone; `MF152` pairs that could not be repaired). `AA` no longer inherits `AV`'s value, `fT`
  no longer kerns the hook into the bar, and Greek, Cyrillic and Latin Extended letters are kerned too. Manual
  `[[kerning]]` values are base-weight values applied unchanged to every weight. `kern_limit` / `kern_threshold` now
  follow `units_per_em` (they are given for a 1000-unit em). Independent check: `crates/myfonty-e2e/scripts/kerning_check.py`.
- **Weight detection.** The base is measured (stem against cap height, fallback to stroke thickness for fonts without
  letters, then "unknown": no automatic adjustment) and compared with `style.weight` (info `MF078`).
  `synthesis.detect_weight` (CLI `--detect-weight`) builds the family around the detected weight; `style.weight` is
  never rewritten.
- **Achievable range.** `synthesis.limit_range` (default on, CLI `--no-limit-range`) drops weights the design cannot
  take cleanly and says why and for which glyphs (`MF079`); extra masters are added where interpolation would
  miss the calibrated stem by more than 2%.
- `myfonty_core::plan_weights` / `WeightPlanReport`; desktop commands `plan_weights` and `standard_weights` (now also
  returns `plan`); the Weights section shows "Detected: SemiBold (stem 18.7% of cap height)", a warning with a
  **Use detected weight** button, and the weights that were made or dropped with the reason. New desktop projects turn
  `detect_weight` on.
- E2E fixtures for eight font types (Didone, monoline script with overlaps, stencil, icons, Cyrillic/Greek,
  digits, heavy and light sans) with fontTools instancer, OTS and geometry checks (`font_types.rs`).

### Fixed

- The validator no longer reports a glyph as outside the head box for float noise (1094.0000000001).
- **A static weight is exactly the variable font at that weight, for every glyph.** The static TrueType files were
  converted from cubic to quadratic on their own, so their points (count, positions, implied on-curve points) differed
  from the variable font's, by up to 3 to 11 units on flat curves of some glyphs (the quality corpus listed 6 failing
  and 59 warning `vf_static` checks). The family's masters are now converted once, the variable font is made of them
  and each static instance is those points evaluated at its weight: same point structure, same coordinates up to the
  rounding. The OpenType/CFF statics keep their cubic outlines. The quality harness writes and re-reads the pinned
  instance before comparing, so both sides have whole-unit coordinates; `vf_check.py` compares point structure and
  coordinates. Quality corpus, `vf_static`: 0 FAIL and 0 WARN in the upright and italic runs.


### Added

- Italics: an optional italic companion of every style, synthesized from the upright, drawn (`italic.dir`) or mixed per glyph, for every weight, the automatic weights and the variable font (`<Family>-Italic-VF`). `[italic]` (`enabled`, `angle`, `dir`, `compensate`), `--make-italic`, `--slant`, `--italic-dir`, `--no-italic-compensate`, an italic coverage report in `myfonty scan`, `font-style: italic` CSS rules, a specimen/tester italic toggle, `italic: true` in the manifest, italic files in the zip and install, validator checks `MF147`-`MF149`, importer diagnostics `MF140`-`MF146`, and an **Italics** section, an Upright/Italic switch in the glyph grid and italic-aware Build, tester, Install and Package in the desktop app. Works with any font (serif, script, icon, non-Latin, digits-only); a glyph that cannot be slanted stays upright and is reported. `style.italic` is unchanged (it marks the base font itself as italic). [docs/ITALICS.md](ITALICS.md)
- Automatic weights: `synthesis.auto_weights` / `--auto-weights` (and a checkbox, on for new projects, in the desktop Weights section) make Light to Black plus the variable font without listing each weight; the desktop app shows the weights and can turn them into an editable list.
- Release pipeline and installers (`docs/INSTALLERS.md`, `docs/RELEASING.md`): a tag builds a macOS universal `.dmg`, Windows
  NSIS (per-user) and MSI installers, Linux `.deb`, `.rpm` and `.AppImage` (GNOME and KDE integration: `.desktop`
  entry, hicolor icons, `.myfonty` MIME type, AppStream metainfo), static Linux/macOS/Windows CLI archives, CLI-only
  `.deb`/`.rpm`, `THIRD-PARTY-LICENSES` for both deliverables, `SHA256SUMS`, build-provenance attestations and a draft
  GitHub release. Optional macOS/Windows signing and notarisation via repository secrets. One-line installers
  (`packaging/install.sh`, `install.ps1`), Homebrew/winget/Scoop templates and a draft Flatpak manifest in `packaging/`.
- Distribution package: `[package]` / `--package` write one reproducible zip (fonts, web files, licence,
  README, checksums); `myfonty package` zips an existing build; `myfonty licenses` lists the licence
  catalog; the desktop app has a License drop-down, a Distribution package group and a Package now button
  (docs/PACKAGING.md; diagnostics MF120-MF125).

- Install the built fonts for the current user: `myfonty install`, `myfonty uninstall` and
  `myfonty build --install`, plus **Install on this Mac / PC / computer** and **Uninstall** in the desktop
  Build view (`docs/INSTALL.md`). macOS copies to `~/Library/Fonts`; Linux to
  `$XDG_DATA_HOME/fonts/MyFonty/<Family>/` and runs `fc-cache`; Windows copies to
  `%LOCALAPPDATA%\Microsoft\Windows\Fonts` and registers the font under `HKCU` (no administrator rights anywhere).
  One file per style (TTF by default, `--format otf`), static instances by default, `--variable` for the variable
  font. An installed copy is never replaced without confirmation (`--yes` / a dialog); identical fonts report
  "already up to date". Fonts are validated first, copied atomically, and an install record makes uninstall remove
  only what was installed. New diagnostics `MF130` to `MF138`; `myfonty-core` exports `install`, `uninstall`,
  `install_status` and the `Platform` trait. New dependency: `windows-sys` (Windows only).
- Multi-weight families and variable fonts (`docs/WEIGHTS.md`, `docs/VARIABLE.md`): `[[masters]]` (extra
  weights, drawn in a folder of SVGs with the same file names as the base, or synthesized from the base),
  `[[instances]]` (named weights between the masters), `[variable]` (`enabled`, `static_instances`) and
  `[synthesis]` (`strength`, `contrast`, `corners`, `miter_limit`, `keep_heights`, `respace`); see
  `docs/CONFIG.md`. `input.dir` is the base master at `style.weight`. A project without masters builds
  exactly as before. `format_version` stays `1` (the keys are optional; older MyFonty versions reject files
  that use them as unknown keys, and a saved default project now contains `masters = []`,
  `instances = []`, `[variable]` and `[synthesis]`).
- Build output for masters: the variable TrueType font `<Family>-VF.ttf` (+ `.woff` / `.woff2`) and one static
  font per weight `<Family>-<Instance>.<ext>` in every selected format, built in parallel; `output.basename`
  becomes the prefix. Info diagnostics `MF080` (no variable EOT), `MF081` (OTF is static instances only),
  `MF082` (SVG fonts cannot be variable); weight-folder problems are `MF070`-`MF079`. Master folders are
  resolved and saved relative to the project file like `input.dir`, and are protected from being
  overwritten like it.
- CSS and specimen for weights: a variable `@font-face` with a `font-weight: min max` range (`tech(variations)`
  and `-variations` format hints), static faces inside `@supports not (font-variation-settings: normal)`, a
  utility class per instance, and a specimen with a weight slider and named-weight buttons. The manifest has
  `axes`, `weights` and per-artifact `instance` / `variable` / `weight`.
- CLI: `--master NAME:WEIGHT[:DIR]`, `--instance NAME:WEIGHT`, `--no-variable`, `--no-static-instances`,
  `--synth-strength`, `--synth-contrast`, `--synth-corners`, `--synth-miter-limit`, `--no-keep-heights`,
  `--no-respace`; the wizard asks "Add more weights?"; `scan`, `info` and `project show` summarise weights;
  the build lists the variable font first, then the instances.
- Core: `preview_weight(cfg, weight)` (glyph outlines at any weight), `scan_weights(cfg)`,
  `validate_weights(cfg)`; `Artifact` gained optional `instance`, `variable`, `weight`; `BuildReport` and
  `Preview` gained `weights` (all JSON changes are additive).
- Desktop: a Weights settings section, a weight scrubber in the glyph pane, per-master glyph coverage, the
  variable font and instances grouped in the Build view, and a weight slider in the tester.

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

- Desktop app: an opened project's licence and extra files are trusted for packaging only when they are inside the project's own folder; files elsewhere must be picked again in the file dialog, so a project from someone else cannot make the app pack a private file.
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
