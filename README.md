# MyFonty

Turn a folder of SVG glyphs into a complete, cross-platform font family: **TTF, OTF, WOFF, WOFF2, EOT
and SVG fonts**, plus an `@font-face` stylesheet and a specimen page. Use it from a desktop app, from
the command line, or headless in CI. One Rust engine behind all three, so every setting means the same
thing everywhere.

> Status: early development (0.1, unreleased). See the [roadmap](docs/ROADMAP.md).

## Features

* **Name files by character:** `U+0041.svg`, `a.svg`, `period.svg`, `f_i.svg` (ligature), `a.alt.svg`
  and `g.ss01.svg` (alternates). Case-insensitive disks (macOS, Windows) are handled and warned about.
  [Naming rules](docs/GLYPH-NAMING.md)
* **Works with tight viewBoxes.** SVGs exported "cropped to artwork" lose their baseline; MyFonty
  recovers it from the letter shapes (descenders, round overshoot, dashes on the axis). Shared
  artboards are supported too. Everything is overridable per glyph. [Placement](docs/PLACEMENT.md)
* **Six formats** with correct tables, checksums and metrics, validated structurally and
  cross-checked against fontTools and OTS in CI. [Formats](docs/FORMATS.md)
* **Web-ready:** CSS with ordered `src`, `font-display`, optional `unicode-range`; a specimen page with
  a type tester; a JSON manifest.
* **Multi-weight families and variable fonts:** add weights by drawing them (one folder per weight) or
  by synthesizing them from your base drawings; get a variable TTF/WOFF/WOFF2 plus static fonts per weight.
  [Weights](docs/WEIGHTS.md), [Variable fonts](docs/VARIABLE.md)
* **Italics:** an optional italic companion of every weight (and of the variable font), synthesized from the
  upright, drawn by you, or mixed per glyph; works with any kind of font. [Italics](docs/ITALICS.md)
* **Reproducible:** same input and settings give byte-identical files (`--timestamp` /
  `SOURCE_DATE_EPOCH`).
* **No network, no unsafe code**, MIT licensed.

## Install

Prebuilt downloads are attached to each [GitHub release](https://github.com/CryptVenture/MyFonty/releases):

| Platform | CLI | Desktop app |
|---|---|---|
| macOS (Apple silicon and Intel) | `myfonty-X.Y.Z-macos-universal.tar.gz` | `.dmg` |
| Windows x64 | `myfonty-X.Y.Z-windows-x64.zip` | `.msi` / `.exe` installer |
| Linux x64, arm64 (CLI) | `myfonty-X.Y.Z-linux-{x64,arm64}.tar.gz` | `.deb`, `.rpm`, `.AppImage` |

Verify downloads with `SHA256SUMS.txt`. Builds are unsigned unless the release notes say otherwise.

From source (stable Rust; the minimum version is `rust-version` in `Cargo.toml`):

```sh
git clone https://github.com/CryptVenture/MyFonty && cd MyFonty
cargo install --path crates/myfonty-cli --locked     # installs `myfonty`
```

The desktop app lives in `apps/desktop` (its own Cargo workspace; see
[CONTRIBUTING](docs/CONTRIBUTING.md#setup) for prerequisites).

## Quick start

Want to see it work first? [`NeuRounded/`](NeuRounded/) is a complete demo project (223 glyphs). Build it with
`myfonty build -c NeuRounded/NeuRounded.toml`, or open it in the desktop app.

### Command line

```sh
myfonty scan my-glyphs                         # how will each file name be read?
myfonty build my-glyphs --family "Hand Drawn"  # writes ./dist: ttf, otf, woff, woff2, css, specimen
myfonty build my-glyphs -f all --strict        # all six formats; warnings fail the build
myfonty init my-glyphs                         # write a commented myfonty.toml, then just run `myfonty`
myfonty validate dist/*.ttf dist/*.otf
```

### Desktop app

Open MyFonty, drop your folder of SVGs on the window, check the **Glyphs** view for naming problems,
adjust **Settings**, press **Build**, and try the font in **Test**. *Save Project* writes the same
`myfonty.toml` the command line uses.

### In CI

```yaml
- run: myfonty build glyphs --strict --timestamp "$(git log -1 --format=%ct)"
- run: myfonty validate dist/*.ttf dist/*.otf
```

A complete GitHub Actions workflow is in [docs/USAGE.md](docs/USAGE.md#5-headless-and-ci).

## Documentation

| | |
|---|---|
| [USAGE](docs/USAGE.md) | Folder layout, desktop, CLI, headless/CI, what you get |
| [CONFIG](docs/CONFIG.md) | Every `myfonty.toml` option with defaults and an annotated example |
| [CLI](docs/CLI.md) | Commands, flags, exit codes, JSON output |
| [TROUBLESHOOTING](docs/TROUBLESHOOTING.md) | Collisions, baselines, mislabelled files, installing fonts, web embedding |
| [GLYPH-NAMING](docs/GLYPH-NAMING.md), [PLACEMENT](docs/PLACEMENT.md), [FORMATS](docs/FORMATS.md), [WEIGHTS](docs/WEIGHTS.md), [ITALICS](docs/ITALICS.md), [VARIABLE](docs/VARIABLE.md) | How it works |
| [prompts/](prompts/README.md) | Prompts for an image model and for Illustrator: a contact sheet of every glyph, traced and exported as correctly named SVGs, plus weights, italics, metadata and troubleshooting prompts |
| [ARCHITECTURE](docs/ARCHITECTURE.md) | Crates, data flow, design rules |
| [CONTRIBUTING](docs/CONTRIBUTING.md), [SECURITY](docs/SECURITY.md), [RELEASING](docs/RELEASING.md) | Project |
| [CHANGELOG](docs/CHANGELOG.md), [ROADMAP](docs/ROADMAP.md) | History and plans |

The index is [docs/README.md](docs/README.md).

## License

[MIT](LICENSE). Third-party dependency licenses are restricted to a permissive allow-list
(see [CONTRIBUTING](docs/CONTRIBUTING.md#dependency-licenses)).
