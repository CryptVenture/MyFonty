# MyFonty

Turn a folder of SVG glyphs into a complete, cross-platform font family: **TTF, OTF, WOFF, WOFF2, EOT
and SVG fonts**, plus an `@font-face` stylesheet and a specimen page. Use it from a desktop app, from
the command line, or headless in CI. One Rust engine behind all three, so every setting means the same
thing everywhere.

> **Status: [v0.1.0 is released](https://github.com/CryptVenture/MyFonty/releases/latest)** (first public release,
> December 2026). Early software: the file formats and `myfonty.toml` options may still change before 1.0. See the
> [changelog](docs/CHANGELOG.md) and the [roadmap](docs/ROADMAP.md).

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

Download the latest build from the **[Releases page](https://github.com/CryptVenture/MyFonty/releases/latest)**
(replace `X.Y.Z` with the version):

| Platform | Desktop app | Command line |
|---|---|---|
| **macOS** (Apple silicon and Intel, macOS 10.15+) | `MyFonty_X.Y.Z_universal.dmg` | `myfonty-X.Y.Z-universal-apple-darwin.tar.gz` |
| **Windows 10/11** (x64) | `MyFonty_X.Y.Z_x64-setup.exe` (per user, no admin) or `MyFonty_X.Y.Z_x64_en-US.msi` (per machine) | `myfonty-X.Y.Z-x86_64-pc-windows-msvc.zip` |
| **Linux** (x64 and arm64) | `myfonty-desktop_X.Y.Z_amd64.deb`, `myfonty-desktop-X.Y.Z-1.x86_64.rpm` or `myfonty-desktop_X.Y.Z_amd64.AppImage` (arm64 equivalents are attached too) | `myfonty-X.Y.Z-{x86_64,aarch64}-unknown-linux-musl.tar.gz`, or the `.deb` / `.rpm` |

Every file is listed in `SHA256SUMS` (`shasum -a 256 -c SHA256SUMS --ignore-missing`). All options, the
one-line CLI installer and package-manager notes are in [docs/INSTALLERS.md](docs/INSTALLERS.md).

### First launch on macOS and Windows (unsigned builds)

The v0.1.0 builds are **not notarised by Apple and not code-signed for Windows**, because that needs paid developer
certificates. The files are not tampered with (check the SHA-256), but the operating system will warn you the first
time. You only need to do this once per download.

**macOS: "Apple could not verify MyFonty is free of malware" (buttons: Done, Move to Bin)**

1. Drag MyFonty into **Applications** and try to open it once. Press **Done** (not Move to Bin).
2. Open **System Settings > Privacy & Security** and scroll down to the **Security** section.
3. Next to "MyFonty was blocked to protect your Mac", click **Open Anyway** and enter your password.
   MyFonty then opens normally from now on.

Or, in Terminal, remove the download quarantine flag and open the app as usual:

```sh
xattr -cr /Applications/MyFonty.app
```

(On macOS 14 and older you can also right-click MyFonty, choose **Open**, then **Open** again.) The command-line
tool from the `.tar.gz` needs the same treatment if a browser downloaded it: `xattr -d com.apple.quarantine myfonty`.
The `install.sh` one-liner downloads it with `curl`, which is never quarantined.

**Windows: "Windows protected your PC" (SmartScreen)**

Click **More info**, then **Run anyway**.

**Linux** has nothing to bypass.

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
