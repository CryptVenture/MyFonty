# MyFonty desktop app

Tauri 2 shell around `myfonty-core`. The Rust side only delegates and serialises; the UI is static
HTML/CSS/ES modules (no bundler, no network, strict CSP).

```
apps/desktop/
  icons/icon.svg            source of the app icon (edit this, then regenerate, see below)
  src-tauri/                own Cargo workspace + target dir (excluded from the root workspace)
    src/lib.rs              commands (delegate to myfonty-core), window/close guard
    src/dto.rs              wire types only where core types are not Serialize (scan result, errors)
    src/project.rs          pure helpers: open folder/project, trust rules, font path check (tested); project I/O is core's
    src/menu.rs             native menu; custom items just emit a `menu` event with their id
    capabilities/default.json   only `core:event:allow-listen` / `allow-unlisten`
    tauri.conf.json         productName MyFonty, id dev.myfonty.app, frontendDist ../ui, CSP
  ui/
    index.html app.css app.js     shell, routing, project lifecycle
    schema.js                     THE table settings forms are generated from (labels, ranges, help)
    settings.js glyphs.js build.js tester.js welcome.js   views
    spacing.js kerning.js spacinglayout.js   spacing strip, kerning table/editor, pure layout (tested)
    api.js state.js ui.js glyphart.js diagnostics.js fontstack.js   thin helpers
    tests/*.test.mjs              `node --test ui/tests/*.test.mjs` (pure helpers only)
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
  64 MiB cap, canonicalised path that must be inside a build output folder) into `new FontFace(...)`
  for the live tester. The tester sets `font-family` from the name it passed to `new FontFace`
  (`ui/fontstack.js`), never from `face.family`: WebKit returns that getter already quoted, so quoting it
  again made the declaration invalid and the sample text silently used the system font. The status line
  under the sample chips reads `Loaded <file> (<size>)` (or the error).

## Commands

| Command | Delegates to |
|---|---|
| `get_default_config` | `Config::default()` |
| `open_folder(dir)` | `myfonty.toml` (else `myfonty.json`) in the folder if present (`core::load_config`), else fresh config (family = folder name, suggested output `<dir>/dist`). A bare folder has no output folder anyone chose, so the first **Build** opens a native folder dialog (starting in the input folder); cancelling builds nothing. Opened project files, and any output folder changed in the app, are not asked again |
| `load_config_file(path)` / `save_config_file(path, config)` | `core::load_config` (`.toml`, `.json`, `.myfonty` only) / `core::save_config` (format by extension, in-folder paths relative, atomic); saving is limited to a project file that was opened or chosen in the save dialog |
| `metadata_advice(config)` | `core::metadata_advice` (`MF050`-`MF059`), called on every edit for the Build view's live chips |
| `update_project_version(path, version)` | `core::update_project_version`: writes only `names.version` (TOML edited in place); same save restriction |
| `scan_folder(config)` | `core::scan` (as `ScanView`) |
| `preview_folder(config)` | `core::preview`, on a blocking thread |
| `build_font(config)` | `core::build` with a `ProgressSink` that emits `progress`; after success also `core::apply_version_bump`, returned as `report.new_version` (the UI applies it) |
| `validate_font(path)` | `core::validate_file`, only for fonts inside a known build output folder |
| `read_font_bytes(path)` | raw bytes (`ArrayBuffer`), same restriction |
| `reveal_in_file_manager(path)` | `tauri-plugin-opener` (folder: open, file or `.app`-style folder: reveal); only inside the open project's folders |
| `pick_folder`, `pick_project_file`, `pick_save_project(directory, fileName)` | `tauri-plugin-dialog` (called from Rust, so the webview needs no dialog permission). Open accepts `.toml`, `.json`, `.myfonty`; Save has a TOML and a JSON filter and appends `.toml` to a name without a project extension |
| `path_kind(path)` | routes dropped paths (`dir` / `file` / `missing`) |
| `set_document_state(title, dirty)` | window title + close-guard flag |
| `quit_app()` | exit without the guard (after the UI asked) |

Errors reject with `{ kind, message, diagnostics[] }` (`kind`: `io`, `config`, `svg`, `build`,
`not-implemented`, `diagnostics`, `busy`, `other`).

Events to the UI: `progress`, `menu` (payload = menu item id), `close-requested`, plus Tauri's
`tauri://drag-*` events for folder drops.

## Using the app

* **Open**: choose or drop a folder of SVGs (a `myfonty.toml` or `myfonty.json` inside is picked up), or
  open or drop a project file (`.toml`, `.json`, `.myfonty`). Recent folders **and** project files are
  remembered in `localStorage` (folder or file icon, TOML / JSON badge); entries that no longer exist are
  removed when the welcome screen is shown.
* **Glyphs**: search (press `/`), filter by Issues / Imported / Generated / Unencoded / Left out,
  arrow keys move between tiles, Enter jumps to the adjustments. The detail pane shows ascent,
  cap height, x-height, baseline and descent, and writes `bottom`, `align`, `advance`, `scale`,
  `unicode`, `name`, `ignore` into `cfg.glyphs[<file stem>]`. The bottom panel lists diagnostics
  (severity chips, "Go to glyph") and a Files tab with the filename-to-Unicode mapping.
* **Settings**: Names and license, Style, Metrics (auto / frame / tight / ink explained inline plus a
  live metrics diagram), Spacing & kerning, Features, Source files, Output formats, Web.
* **Spacing & kerning** (Settings): side-bearing mode (auto / uniform / keep, explained inline), a looseness
  slider (0.3 to 3, live readout), sampling depth, tracking, automatic kerning on/off with threshold and limit
  (all from `schema.js`, ranges as in `SpacingConfig`). At the top a **spacing strip** draws an editable sample
  string (remembered in `localStorage`) as plain SVG from the preview: glyphs by codepoint at the running
  advance, `preview.kerning` (glyph names) applied to the right glyph of each pair, characters without a glyph
  left blank. Below: an editor for manual pairs (`Config.kerning`: left and right as a character, `U+XXXX` or
  glyph name, value in units; the same pair replaces the old entry) and a read-only, searchable, sortable table
  of the generated pairs ("N pairs"; at most 200 rows are drawn). Spacing and kerning edits re-run the preview
  like geometry edits. The layout maths lives in `spacinglayout.js` (`layoutText`, `filterSortPairs`).
  In the **Glyphs** detail pane the advance box is drawn with the left and right bearings shaded (from
  `glyphs[].lsb/rsb`), the facts list shows both, and "Left bearing" / "Right bearing" fields write
  `glyphs.<stem>.lsb/rsb` (empty or "Reset to automatic" removes the override). A small "In context" strip
  shows the glyph between H and n. Diagnostics `MF060` to `MF063` use the generic list; `MF063` carries a
  glyph, so it gets "Go to glyph". The Build result mentions `kerning_pairs`.
* **Build**: a **Metadata** card (family, style, version, designer, vendor ID, copyright, license, license
  URL; the same controls and labels as Settings, built from `schema.js`, so editing marks the project edited)
  with live review chips from core (`MF050`-`MF059`) and an *Edit all in Settings* link; *After a successful
  build, increase the version*; the Build button (warnings never block it, they only show a notice); progress
  by stage; the version used and what the bump did; file sizes, "Show in Finder / File Explorer", validation
  summary. When a bump applies and a project file is open with no other unsaved changes, the file is updated
  at once; otherwise the project is marked edited and the result says to save. **Test**: edit sample text with the built font and a size slider.
* **Save** writes the open project file (Cmd/Ctrl+S); *Save As* chooses TOML or JSON by extension. The window title shows the project and "Edited";
  closing or switching with unsaved changes asks first.

Shortcuts: Open folder Cmd/Ctrl+Shift+O, Open project Cmd/Ctrl+O, Save Cmd/Ctrl+S, Build
Cmd/Ctrl+B, views Cmd/Ctrl+1 to 4, shortcut list Cmd/Ctrl+/.

## Adding a setting

Add the field to `myfonty-model` first. Then add one entry to `ui/schema.js` (path, label, type,
range, help). Nothing else changes: the form, validation, reset button and project file all follow. To show a
field in the Build view's Metadata card, add its path to `METADATA_PATHS` in `schema.js` (labels are never repeated).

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
permissions; all file access goes through the commands above, which canonicalise paths and only touch
folders of the open project or of a build (see [SECURITY.md](SECURITY.md)).
