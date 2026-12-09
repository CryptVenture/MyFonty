# MyFonty documentation

All project documentation lives in this folder. Keep it current with the code.

## Using MyFonty
| Document | Purpose |
|---|---|
| [USAGE.md](USAGE.md) | Quick start: folder of SVGs to fonts (desktop, CLI, headless/CI) |
| [CLI.md](CLI.md) | Command reference for the `myfonty` binary |
| [DESKTOP.md](DESKTOP.md) | The Tauri desktop app |
| [INSTALLERS.md](INSTALLERS.md) | Which download to pick (macOS, Windows, Linux, CLI), verifying it, unsigned first run, uninstall |
| [PROJECT-FILE.md](PROJECT-FILE.md) | Project files (TOML/JSON), versioning, metadata review, version bumps |
| [CONFIG.md](CONFIG.md) | Complete `myfonty.toml` reference |
| [GLYPH-NAMING.md](GLYPH-NAMING.md) | Accepted SVG filenames and how they map to Unicode |
| [PLACEMENT.md](PLACEMENT.md) | How tight-viewBox SVGs are scaled, placed on the baseline and spaced |
| [SPACING.md](SPACING.md) | Optical side bearings, automatic kerning, GPOS output and the size sanity check |
| [WEIGHTS.md](WEIGHTS.md) | Multi-weight families: drawn and synthesized masters, instances, interpolation rules |
| [TESTING.md](TESTING.md) | The independent weight-quality gate: metrics, thresholds calibrated on real families, corpus, usage |
| [ITALICS.md](ITALICS.md) | Synthesized and drawn italics: config, naming, output, diagnostics MF140 to MF149, supported font types, limits |
| [VARIABLE.md](VARIABLE.md) | The variable font (`fvar`, `gvar`, `avar`, `STAT`, `HVAR`, `MVAR`) and how it is built |
| [PACKAGING.md](PACKAGING.md) | The distribution zip: layout, licences (catalog, `auto`), reproducibility, `myfonty package` |
| [INSTALL.md](INSTALL.md) | Install the built fonts for the current user (macOS, Windows, Linux), uninstall, `myfonty install` |
| [FORMATS.md](FORMATS.md) | Output formats (TTF, OTF, WOFF, WOFF2, EOT, SVG) and table coverage |
| [WEB-USAGE.md](WEB-USAGE.md) | `@font-face` guidance, format and browser matrix |
| [TROUBLESHOOTING.md](TROUBLESHOOTING.md) | Common problems, installing fonts, web embedding |

## Project
| Document | Purpose |
|---|---|
| [ARCHITECTURE.md](ARCHITECTURE.md) | Workspace layout, crate responsibilities, data flow, DRY rules |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Development workflow, dependency licences |
| [SECURITY.md](SECURITY.md) | Reporting vulnerabilities, threat notes |
| [RELEASING.md](RELEASING.md) | Cutting a release: pipeline, signing secrets, package managers, first-run checklist |
| [ROADMAP.md](ROADMAP.md) | Planned work |
| [CHANGELOG.md](CHANGELOG.md) | Release notes |
