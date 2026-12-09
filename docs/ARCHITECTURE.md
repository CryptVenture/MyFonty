# MyFonty architecture

MyFonty turns a folder of SVG glyphs into a complete font family: **TTF, OTF
(CFF), WOFF, WOFF2, EOT, SVG font**, plus CSS, a specimen page and a manifest.
It runs interactively (Tauri desktop app), from the command line, or headless
(CI / scripts) — all three front ends call the *same* Rust library.

```
 folder of SVGs ──► import ──► Font model ──► sfnt (TTF / OTF) ──► web (WOFF/WOFF2/EOT/SVG/CSS)
                      ▲             ▲                                    │
                  Config (TOML/JSON/CLI/UI) ──────────────────► core::build() ──► files + BuildReport
```

## Workspace layout

```
Cargo.toml                    workspace, shared dependency versions
crates/
  myfonty-model/              pure data: Config, Font, Glyph, Codepoint, Diagnostic, Error. No I/O.
  myfonty-import/             folder scan, filename→codepoint, SVG→outline, scaling/placement/spacing
  myfonty-sfnt/               TTF (glyf) + OTF (CFF) writers; shared table builders
  myfonty-web/                WOFF, WOFF2, EOT, SVG font, CSS, specimen HTML, manifest
  myfonty-core/               facade: scan() / preview() / build() / validate(); progress events
  myfonty-cli/                `myfonty` binary (clap)
apps/desktop/                 Tauri 2 app: src-tauri/ (thin commands over core) + ui/ (static HTML/JS/CSS)
docs/                         all documentation
tests/fixtures/               small synthetic SVG sets used by tests
```

## DRY rules

1. **One source of truth per concept.** Types live in `myfonty-model`; nothing
   else redefines config, glyph or diagnostic structures.
2. **Front ends contain no font logic.** CLI and Tauri only parse input, call
   `myfonty-core`, and render results. Every option that exists in the UI exists
   in `Config` and therefore in the CLI and `myfonty.toml`.
3. **Shared sfnt tables.** `head/hhea/maxp/hmtx/cmap/name/OS/2/post/gasp` are built
   once (`myfonty-sfnt::common`) and reused by both the TrueType and CFF paths. Only
   `glyf+loca` and `CFF ` differ.
4. **Formats are pure functions** `fn(&[u8] sfnt) -> Vec<u8>` or `fn(&Font) -> String`,
   so they are trivially testable and reusable.
5. **Progress and diagnostics are data**, never `println!` in libraries
   (`ProgressEvent`, `Diagnostic`); front ends decide how to show them.
6. **Config is serde**: the same struct is loaded from `myfonty.toml`, JSON (UI),
   and built from CLI flags (flags only override fields).

## Data flow and contracts

* `myfonty_import::import(&Config) -> ImportResult { font: Font, diagnostics }`
  — `Font` holds glyphs already in **font units, y-up, baseline at y=0**,
  cubic-or-quadratic `kurbo::BezPath` outlines, advances, codepoints, metrics.
* `myfonty_sfnt::build_ttf(&Font) -> Result<Vec<u8>>`,
  `build_otf(&Font) -> Result<Vec<u8>>`.
* `myfonty_web::{woff, woff2, eot}(&[u8]) -> Result<Vec<u8>>`,
  `svg_font(&Font) -> String`, `css(&Font, &Config, &[Artifact]) -> String`,
  `specimen(&Font, &Config, &[Artifact]) -> String`.
* `myfonty_core::build(&Config, &dyn ProgressSink) -> Result<BuildReport>` runs all of
  the above, in parallel across formats (rayon), and writes the output folder.

Diagnostics (`Severity::{Info, Warning, Error}`) carry a stable `code`
(`MF0xx`), a message and an optional glyph/file. A build fails only on
`Error`; `--strict` promotes warnings.

## Quality gates

* `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test --workspace`.
* Every generated font is re-parsed with `read-fonts`/`skrifa` in tests (outlines
  compared to input), and — where available — validated with fontTools and OTS.
* CI builds the CLI and the Tauri app on macOS, Windows and Linux.

## Platform notes

* Filenames are NFC-normalised (macOS stores NFD). Case-only collisions
  (`a.svg` vs `A.svg` on a case-insensitive disk) are reported with advice to use
  `U+0041` style names.
* All paths use `std::path` / UTF-8 lossy only for display; no shell-outs.
* Output is byte-for-byte reproducible: timestamps honour `SOURCE_DATE_EPOCH`
  or `--timestamp`.
