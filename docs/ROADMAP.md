# Roadmap

What is planned, in rough priority order. Nothing here is a promise; priorities follow user feedback.
Open an issue to discuss or to vote for something. Items marked *needs design* require a short design
note in an issue before implementation.

## 0.1 (current): from SVG folder to fonts

SVG import, naming rules, tight and shared-artboard placement, TTF / OTF / WOFF / WOFF2 / EOT / SVG
output, CSS and specimen, CLI, desktop app, reproducible builds, CI and release automation.

## Next

* **Kerning.** Read pair kerning from a small `kerning.toml` / CSV, and optionally derive pairs from
  glyph shapes (for example optical gaps at `AV`, `T.`). Emit `GPOS` `kern` for TTF and OTF, and the
  legacy `kern` table where it is still useful. *Needs design.*
* **Auto-spacing.** Beyond the fixed `side_bearing`: shape-aware side bearings (area-balanced, as in
  HT Letterspacer) with per-class tuning, so that round and straight letters look evenly spaced.
* **Glyph batch rename and mapping UI.** In the desktop app: select many files, apply a naming scheme
  (`glyph_017` to `U+0041`, case swap, prefix/suffix), drag a file onto a character in a keyboard grid,
  see conflicts live, and write the result as renames on disk or as `[glyphs]` overrides.
* **Placement preview and manual guides.** Draggable baseline / x-height / cap-height guides per glyph
  in the app, writing `bottom` overrides back to `myfonty.toml`.
* **More precise vertical classes** for accented and non-Latin scripts (Cyrillic, Greek, Vietnamese
  stacks, currency, arrows).
* **Hinting and rendering quality.** Optional `ttfautohint` integration (when installed) and
  better `gasp` / `prep` defaults for TrueType on Windows, plus an optional overlap-removal pass.

## Later

* **Variable fonts.** Interpolate two or more masters (folders with the same file names) into an
  `fvar` / `gvar` (TrueType) or `CFF2` variable font; weight axis first. *Needs design.*
* **Colour glyphs.** `COLR` / `CPAL` (v0 layered, then v1 gradients) and an optional `SVG ` table
  from multi-colour SVGs, with flat monochrome fallback outlines.
* **GPOS marks and composition.** Mark-to-base and mark-to-mark attachment, automatic composition of
  accented letters from base + accent glyphs, anchors read from SVG metadata.
* **More OpenType features.** Contextual alternates, small caps, numerals variants, fractions,
  `locl`; a small declarative feature file for advanced users.
* **Plugin API.** A stable extension surface so third parties can add input readers (other vector
  formats, image tracing), glyph post-processors (stroke-contrast, rounding, outline simplification)
  and output formats without forking. Candidates: a Rust trait set in `myfonty-model`, plus an
  out-of-process JSON-over-stdio protocol for scripting languages. *Needs design.*
* **Multiple styles per project.** Build a whole family (Regular, Bold, Italic) from one project file
  with shared metrics, linked style names and a combined CSS.
* **Packaging.** Signed installers everywhere, Homebrew / winget / Scoop / AUR packages, a Docker
  image and a ready-made GitHub Action (`uses: CryptVenture/MyFonty-action`).
* **Library API stabilisation** and publication of the crates on crates.io once the public types settle.
* **Localisation** of the desktop app.

## Not planned

* Drawing or editing glyph outlines (use a vector editor; MyFonty starts where you export SVG).
* Bitmap and emoji strike formats (`sbix`, `CBDT`) and Type 1 / PFB output.
* Network features such as font hosting, accounts or telemetry.
