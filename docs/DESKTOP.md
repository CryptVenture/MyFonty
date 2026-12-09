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
    weights.js weightseditor.js   multi-weight helpers (pure, tested) and the Weights settings editor
    italics.js italicseditor.js   italic helpers (pure, tested) and the Italics settings editor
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
* Changing anything that affects geometry (input, style, metrics, features, per-glyph overrides, weights, synthesis)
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
| `scan_folder(config)` | `core::scan` plus `core::scan_weights` and, with an italic companion, `core::scan_italic` (as `ScanView`, `italic` = coverage; `masters[]` lists every weight folder with its file count and the stems missing from it, empty without extra weights) |
| `preview_folder(config)` | `core::preview`, on a blocking thread |
| `preview_weight(config, weight)` | `core::preview_weight`: the glyph outlines at `weight` (`null` = base master), interpolated or synthesized exactly as a build makes them. Used by the weight scrubber; nothing is cached |
| `preview_italic(config, weight)` | `core::preview_italic`: the glyph outlines of the italic at `weight` (`null` = base), with `italic_info` listing which glyphs are drawn and which synthesized. Errors when `italic.enabled` is off |
| `italic_defaults()` | `core::italic_defaults`: the default angle and the allowed range (the Italics slider gets its bounds here) |
| `detect_italic_lean(config)` | `core::detect_italic_lean`: the lean of the upright glyphs and of the drawn italic ones, with a suggested angle |
| `build_font(config)` | `core::build` with a `ProgressSink` that emits `progress`; after success also `core::apply_version_bump`, returned as `report.new_version` (the UI applies it) |
| `validate_font(path)` | `core::validate_file`, only for fonts inside a known build output folder |
| `read_font_bytes(path)` | raw bytes (`ArrayBuffer`), same restriction |
| `install_fonts(format, variable, overwrite)` | `core::install` for the fonts of this session's last build (`format` `"ttf"`/`"otf"`/null, plain booleans, **no path**); returns `{status: installed\|up-to-date\|already-installed, ...}`. `already-installed` writes nothing: the UI shows a dialog (*Replace installed copy* / *Cancel*) and only on confirm calls again with `overwrite = true`. The build's output folder must be a trusted output folder |
| `uninstall_fonts()`, `install_status()`, `platform_info()` | `core::uninstall` / `core::install_status` for that build's family; platform name, file-manager name and hint for the button label. See [INSTALL.md](INSTALL.md) |
| `reveal_in_file_manager(path)` | `tauri-plugin-opener` (folder: open, file or `.app`-style folder: reveal); only inside the open project's folders |
| `pick_folder(title, start)`, `pick_project_file`, `pick_save_project(directory, fileName)` | `tauri-plugin-dialog` (called from Rust, so the webview needs no dialog permission). Open accepts `.toml`, `.json`, `.myfonty`; Save has a TOML and a JSON filter and appends `.toml` to a name without a project extension |
| `path_kind(path)` | routes dropped paths (`dir` / `file` / `missing`) |
| `set_document_state(title, dirty)` | window title + close-guard flag |
| `quit_app()` | exit without the guard (after the UI asked) |

**Trust.** Fonts are readable only inside build output folders; project and folder paths only after the user
opened or picked them. Weight folders count as project folders: a master folder in an opened project, or one
chosen with `pick_folder`, may be revealed in the file manager. The same holds for the italic folder
(`italic.dir`). `preview_weight` and `scan_folder` only read the
folders named in the config they are given, like `preview_folder`.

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
  With extra weights, see **Weights** below.
* **Settings**: Names and license, Style, Weights, Metrics (auto / frame / tight / ink explained inline plus a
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
* **Italics** (Settings, see [ITALICS.md](ITALICS.md)): an optional italic companion of every weight.
  * *Build an italic of every style* switches it on; *Lean* is a slider (-30 to 30 degrees, live value, the
    range comes from the core). *Widen strokes* keeps synthesized strokes from thinning.
  * *Italic companion or italic font?* explains the difference from **Style, This font is itself italic**; if both are on,
    a message says so with a button to turn the second off, and building is blocked until it is fixed.
  * *Drawn italic glyphs (optional)*: a folder of SVGs with the same names as the upright folder, chosen with the
    native folder dialog (or typed; **Clear** removes it). Only some glyphs need to be drawn. A **coverage**
    readout says "N drawn / M synthesized, of T glyphs", lists the glyphs that will be slanted from the upright and
    the ones in the folder that are not used. A folder picked this way can be shown in the file manager and is
    trusted when the project is opened, like a weight folder.
  * *Lean*: **Measure the lean of my glyphs** (command `detect_italic_lean`) tells how much the upright and the drawn
    glyphs already lean and offers the matching angle (so a script is not slanted twice).
  * The **Glyphs** view gets an **Upright / Italic** switch (only when an italic is made): the grid shows exactly
    what a build writes, at the chosen weight, with *drawn* / *slanted* badges and an Italic fact in the detail.
  * **Build** groups every italic file with its upright weight and says how many glyphs were drawn; the **tester**
    has an Italic switch; **Install** and **Package** include the italic fonts.
* **Weights** (Settings, see [WEIGHTS.md](WEIGHTS.md) and [VARIABLE.md](VARIABLE.md)): make a family with
  more than one weight.
  * *Make the standard weights for me* (on for new projects): with no weights listed, Light to Black are
    synthesized around the base weight and the list shows them; **Edit these weights** copies them into the
    editable list below. The family comes from the core (command `standard_weights`, which also returns the
    full plan; `plan_weights` returns just the plan).
  * *Detected weight*: the core measures the drawing (stem against cap height) and the section shows
    "Detected: SemiBold (stem 18.7% of cap height)". When it differs from the declared `style.weight` by 150 or
    more, a warning says so and **Use detected weight** sets `style.weight` (the declaration is only ever changed
    by you). *Build the family around the detected weight* (`synthesis.detect_weight`, on for new projects) builds
    the weights around it without touching `style.weight`. Fonts without letters (icons, symbols) say the weight
    could not be measured and no weights are made; the section also lists the weights that were **not** made and
    the reason (*Only make weights the design can take*, `synthesis.limit_range`). This UI is exercised by the
    pure-helper node tests and the Tauri command tests; it has not been viewed in the running desktop app.
  * *Base weight* is a read-only note: your SVG folder at `style.weight` (change it under Style).
  * *Extra weights* is a list (`[[masters]]`): name, weight 1 to 1000 (number box plus presets Thin 100,
    ExtraLight 200, Light 300, Regular 400, Medium 500, SemiBold 600, Bold 700, ExtraBold 800, Black 900), and a
    source: **Synthesize from the base** (optional *growth per side* override, `grow`) or **Folder of SVGs**
    (`dir`, chosen with the native folder dialog that opens next to the base folder; a folder picked this way can
    be shown in the file manager like the input folder, and a project's master folders are trusted when it is
    opened). Rows are checked as you type with the same rules as core (unique weights and names, whole numbers,
    folders needed); a row that is still incomplete is left out of the preview but must be fixed before building.
  * *Extra instances* (`[[instances]]`): named styles between the weights, such as Medium 500; they must lie
    inside the range of the weights and may not repeat one.
  * *What to build*: the variable font (`variable.enabled`) and/or one font file per style
    (`variable.static_instances`); turning both off is an error.
  * *Synthesized weights*: strength, contrast (empty = measured), corners (sharp / rounded / cut), sharp-corner
    limit, keep baseline and heights, space each weight again; each with plain-language help.
  * **Weight scrubber** (Glyphs, above the grid, shown when there are extra weights): a slider over the weight
    range with the master names as ticks (italic = synthesized, accent mark = instance). Dragging it calls
    `preview_weight` (debounced, outlines only, no re-scan), so you SEE a synthesized weight before building. It
    is a preview only: glyph adjustments and spacing you set apply to every weight. *Back to base* returns to the base.
  * **Coverage**: Files and mapping lists every weight folder (files found, glyphs missing) and adds one column
    per drawn weight showing, for each glyph, `missing` (no drawing), `held flat` (the drawing does not match the
    base, so the base shape is used) or `repaired`, taken from the importer diagnostics `MF071` to `MF073`
    (matched by the master name in the message) and the folder comparison. The glyph detail pane shows the same
    states under *Weight folders*; the "Only unmapped files" filter becomes "Only files with issues".
* **Build**: a **Metadata** card (family, style, version, designer, vendor ID, copyright, license, license
  URL; the same controls and labels as Settings, built from `schema.js`, so editing marks the project edited)
  with live review chips from core (`MF050`-`MF059`) and an *Edit all in Settings* link; *After a successful
  build, increase the version*; the Build button (warnings never block it, they only show a notice); progress
  by stage; the version used and what the bump did; file sizes, "Show in Finder / File Explorer", validation
  summary. When a bump applies and a project file is open with no other unsaved changes, the file is updated
  at once; otherwise the project is marked edited and the result says to save. With extra weights the This build
  card has a Weights row (and an Italic row with an italic companion) and the Files list is grouped: the variable font first (`<Family>-VF.*`), then every
  static style by weight with its files, then the web files and manifest, each group with its size (from
  `Artifact.variable` / `instance` / `weight`).
  **Install on this computer** (see [INSTALL.md](INSTALL.md)): a button (*this Mac / this PC / this computer*), a
  format select (TTF default, remembered in `localStorage`; only formats that were built), a "Just for me" note
  (no administrator rights), disabled while building. The result line says "Installed N fonts to <folder>" with
  the OS hint (restart open apps) and **Uninstall**; an already installed, different copy first asks *Replace
  installed copy / Cancel*, an identical one says "already up to date". "Show in Finder" works because the
  server trusts the install destination for reveal after a successful install (see [SECURITY.md](SECURITY.md)).
  Code: `src-tauri/src/install.rs` (commands; the last build report is kept in the app state), `ui/install.js`
  (pure, tested), `ui/installview.js` (the block).
  **Test**: edit sample text with the built font and a size slider. For a variable build the tester loads the
  `-VF` file (`new FontFace(name, bytes, { weight: "min max" })`) and a **Weight** slider sets
  `font-variation-settings: "wght" N` on the sample (the family is still built with `fontStack`); with static
  styles only, a **Style** select picks the instance and the Font select its file.
* **Save** writes the open project file (Cmd/Ctrl+S); *Save As* chooses TOML or JSON by extension. The window title shows the project and "Edited";
  closing or switching with unsaved changes asks first.

Shortcuts: Open folder Cmd/Ctrl+Shift+O, Open project Cmd/Ctrl+O, Save Cmd/Ctrl+S, Build
Cmd/Ctrl+B, views Cmd/Ctrl+1 to 4, shortcut list Cmd/Ctrl+/.

## Licence and distribution package

Names & license has a **License** drop-down above the license text and URL. The list, its texts and the
recognition of what you typed come from `myfonty-core` (`license_options`, `recognize_license`); picking a
standard license fills the two fields (after asking, if they hold text you wrote), "Custom" changes
nothing. The same drop-down is in the Build view's Metadata card. Output formats > Distribution package
switches the zip on (license, own license file, extra files, name). After a build the zip is listed with its
size and a Show in Finder / File Explorer button; **Package now** zips the last build again without building
(command `package_build`). Licence and extra files are chosen with `pick_file`; the app refuses paths
that were not chosen in the dialog or found inside the opened project's own folder (a project file can come from someone else, so a licence or extra file it names elsewhere, such as in your home folder, has to be picked again). Not exercised in a real window: the
visual layout of the new fields.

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
packaging/scripts/prepare-bundle.sh   # from the repo root: licences + metainfo into src-tauri/resources (needs cargo-about)
cargo tauri build --config tauri.bundle.conf.json   # installers (Linux: omit --config) for the host OS (dmg/app, msi/nsis, deb/rpm/AppImage)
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
