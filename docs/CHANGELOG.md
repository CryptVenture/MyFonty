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

[Unreleased]: https://github.com/CryptVenture/MyFonty/commits/main
