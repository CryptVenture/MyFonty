# MyFonty desktop app

Tauri 2 shell around `myfonty-core`. The Rust side only delegates and serialises; the UI is static
HTML/CSS/ES modules (no bundler, no network, strict CSP).

```
apps/desktop/
  icons/icon.svg            source of the app icon (edit this, then regenerate, see below)
  src-tauri/                own Cargo workspace + target dir (excluded from the root workspace)
    src/lib.rs              commands (delegate to myfonty-core), window/close guard
    src/dto.rs              wire types only where core types are not Serialize (scan result, errors)
    src/project.rs          pure helpers: open folder/project, save TOML, font path check (tested)
    src/menu.rs             native menu; custom items just emit a `menu` event with their id
    capabilities/default.json   only `core:event:allow-listen` / `allow-unlisten`
    tauri.conf.json         productName MyFonty, id dev.myfonty.app, frontendDist ../ui, CSP
  ui/
    index.html app.css app.js     shell, routing, project lifecycle
    schema.js                     THE table settings forms are generated from (labels, ranges, help)
    settings.js glyphs.js build.js tester.js welcome.js   views
    api.js state.js ui.js glyphart.js diagnostics.js      thin helpers
    dev/mock.js                   browser-only fake backend (never used inside the app)
```

## Data flow

* The `Config` travels as JSON exactly as `myfonty-model` serialises it. JS edits fields in place by
  path (`metrics.vertical`, `glyphs["U+0067"].bottom`, ...) and sends the whole object back.
  There is no option logic in JS beyond form binding and range checks taken from `schema.js`.
  Defaults come from `get_default_config`; they are only used for the per-field "Reset" button.
* Changing anything that affects geometry (input, style, metrics, features, per-glyph overrides)
  re-runs `scan_folder` + `preview_folder` after a 350 ms debounce; stale results are dropped.
  Names, web and output settings never trigger a preview.
* `Preview` glyphs carry y-flipped path data; `glyphart.js` draws them in a
  `viewBox="x -ascent width ascent+descent"` box with the five metric guide lines.
* `build_font` emits `progress` events (`ProgressEvent`) to the window; the UI maps `Stage` to the
  step list. Only one build runs at a time (`busy` error otherwise).
* After a build the TTF/OTF/WOFF2/WOFF bytes are read with `read_font_bytes` (extension allow-list,
  64 MiB cap) into `new FontFace(...)` for the live tester.

## Commands

| Command | Delegates to |
|---|---|
| `get_default_config` | `Config::default()` |
| `open_folder(dir)` | `myfonty.toml` in the folder if present (`core::load_config`), else fresh config (family = folder name, output `<dir>/dist`) |
| `load_config_file(path)` / `save_config_file(path, config)` | `core::load_config` / TOML via `toml` (in-folder paths saved relative) |
| `scan_folder(config)` | `core::scan` (as `ScanView`) |
| `preview_folder(config)` | `core::preview`, on a blocking thread |
| `build_font(config)` | `core::build` with a `ProgressSink` that emits `progress` |
| `validate_font(path)` | `core::validate_file` |
| `read_font_bytes(path)` | raw bytes (`ArrayBuffer`) |
| `reveal_in_file_manager(path)` | `tauri-plugin-opener` (folder: open, file: reveal) |
| `pick_folder`, `pick_project_file`, `pick_save_project` | `tauri-plugin-dialog` (called from Rust, so the webview needs no dialog permission) |
| `path_kind(path)` | routes dropped paths (`dir` / `file` / `missing`) |
| `set_document_state(title, dirty)` | window title + close-guard flag |
| `quit_app()` | exit without the guard (after the UI asked) |

Errors reject with `{ kind, message, diagnostics[] }` (`kind`: `io`, `config`, `svg`, `build`,
`not-implemented`, `diagnostics`, `busy`, `other`).

Events to the UI: `progress`, `menu` (payload = menu item id), `close-requested`, plus Tauri's
`tauri://drag-*` events for folder drops.

## Using the app

* **Open**: choose or drop a folder of SVGs (a `myfonty.toml` inside is picked up), or open a
  project file. Recent folders are remembered in `localStorage`.
* **Glyphs**: search (press `/`), filter by Issues / Imported / Generated / Unencoded / Left out,
  arrow keys move between tiles, Enter jumps to the adjustments. The detail pane shows ascent,
  cap height, x-height, baseline and descent, and writes `bottom`, `align`, `advance`, `scale`,
  `unicode`, `name`, `ignore` into `cfg.glyphs[<file stem>]`. The bottom panel lists diagnostics
  (severity chips, "Go to glyph") and a Files tab with the filename-to-Unicode mapping.
* **Settings**: Names and license, Style, Metrics (auto / frame / tight / ink explained inline plus a
  live metrics diagram), Features, Source files, Output formats, Web.
* **Build**: Build button, progress by stage, file sizes, "Show in Finder / File Explorer",
  validation summary. **Test**: edit sample text with the built font and a size slider.
* **Save** writes `myfonty.toml` (Cmd/Ctrl+S). The window title shows the project and "Edited";
  closing or switching with unsaved changes asks first.

Shortcuts: Open folder Cmd/Ctrl+Shift+O, Open project Cmd/Ctrl+O, Save Cmd/Ctrl+S, Build
Cmd/Ctrl+B, views Cmd/Ctrl+1 to 4, shortcut list Cmd/Ctrl+/.

## Adding a setting

Add the field to `myfonty-model` first. Then add one entry to `ui/schema.js` (path, label, type,
range, help). Nothing else changes: the form, validation, reset button and project file all follow.

## Develop, build, package

```sh
cd apps/desktop/src-tauri
cargo run                      # debug app (loads ../ui directly)
cargo test                     # helper tests; add MYFONTY_SAMPLE_DIR=... -- --ignored for the e2e smoke test
cargo clippy --all-targets -- -D warnings
cargo install tauri-cli --version '^2' --locked
cargo tauri build              # installers for the host OS (dmg/app, msi/nsis, deb/rpm/AppImage)
```

Linux needs the usual Tauri prerequisites (`webkit2gtk-4.1`, `libayatana-appindicator3`, ...).
The crate version in `src-tauri/Cargo.toml` must equal the workspace version (a unit test checks it).

Icons: edit `icons/icon.svg`, then `cd src-tauri && cargo tauri icon ../icons/icon.svg` and delete the
generated `icons/android` and `icons/ios` folders (desktop only).

### Inspecting the UI without Tauri

`python3 -m http.server -d apps/desktop/ui 8765` and open `http://127.0.0.1:8765/index.html`. With no
`window.__TAURI__` the app loads `dev/mock.js` (synthetic glyphs, fake build). To see real data, run the
ignored e2e test with `MYFONTY_DUMP_DIR=<dir>`, link `<dir>` as `ui/dev/real` and add `?real=1` to the URL.

## Security notes

CSP: `default-src 'self'; script-src 'self'; style-src 'self'`, images/fonts only `self`, `data:`,
`blob:`; no inline script or style anywhere. The webview has no filesystem, dialog or shell
permissions; all file access goes through the commands above.
