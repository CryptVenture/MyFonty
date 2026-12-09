# Troubleshooting

Start with `myfonty scan <folder>` (what does each file name map to?) and `myfonty build -v <folder>`
(which modes and scale were detected?). The desktop app shows the same information in the **Glyphs**
view. Both print diagnostics with a stable code; this page is organised around them.

* [Diagnostic codes](#diagnostic-codes)
* [Case-insensitive file systems](#case-insensitive-file-systems)
* [Baseline and scale problems (tight viewBoxes)](#baseline-and-scale-problems-tight-viewboxes)
* [Mislabelled files](#mislabelled-files)
* [Characters Windows will not allow in file names](#characters-windows-will-not-allow-in-file-names)
* [Missing glyphs](#missing-glyphs)
* [Ligatures and alternates do not show](#ligatures-and-alternates-do-not-show)
* [Installing the fonts](#installing-the-fonts) (macOS, Windows, Linux, Android, iOS)
* [Refreshing the font cache](#refreshing-the-font-cache)
* [Using the fonts on the web](#using-the-fonts-on-the-web)
* [Reporting a bug](#reporting-a-bug)

## Diagnostic codes

`error` stops the build (or fails validation); `warning` is reported (and stops the build with
`--strict` / `strict = true`); `info` is shown with `-v`.

| Code | Severity | Meaning | What to do |
|---|---|---|---|
| `MF010` | error | No input folder, or the path is not a folder | Pass the folder as `DIR` or set `input.dir` |
| `MF011` | error | Two files map to the same codepoint | [Resolve the conflict](#case-insensitive-file-systems) |
| `MF012` | warning | File names differ only in letter case | [Use `U+XXXX` names](#case-insensitive-file-systems) |
| `MF013` | warning | The name cannot be mapped to a character; glyph kept unencoded | [Rename or map it](#missing-glyphs) |
| `MF014` | warning | A folder or entry could not be read | Check permissions |
| `MF020` | warning | SVG could not be parsed; that file is skipped | Open it in a browser or editor and re-export |
| `MF021` | warning | Gradient or pattern replaced by a flat fill | Expected: fonts are single-colour |
| `MF022` | warning | Unsupported content ignored (text, images, filters, clip paths, masks) | Convert text to outlines, drop effects |
| `MF023` | info | Invisible content skipped (`display:none`, transparent, no fill/stroke) | Usually harmless |
| `MF024` | warning | SVG has no drawable outline | Empty artboard, or everything was invisible |
| `MF025` | warning | SVG file is larger than `input.limits.max_file_bytes` (10 MiB) | Simplify or re-export the file; raise the limit only for input you trust |
| `MF026` | error | More than `input.limits.max_files` (20000) SVG files | Split the project, or raise the limit |
| `MF027` | warning | SVG too complex: too many segments / contours / elements, nested too deeply, or a dash pattern that would create millions of segments | Simplify the drawing; expand or remove tiny dashes; see [CONFIG.md](CONFIG.md#inputlimits) |
| `MF028` | warning | Non-finite or huge coordinate or `viewBox` (above `input.limits.max_coordinate`) | Fix the artboard size; check for `NaN` / `1e30` values |
| `MF029` | warning | Contours of one path cross each other (even-odd overlap); the font fills the overlap | Merge the shapes (path union) in your editor |
| `MF030` | info | The detected vertical/horizontal mode, scale and reference heights | Read it when placement looks wrong |
| `MF031` | info | Reference letters missing; defaults used | Add `E H x p ...` or use overrides |
| `MF032` | warning | Unknown `align` name in an override | See [PLACEMENT.md](PLACEMENT.md) |
| `MF033`, `MF034` | warning | Advance clamped / invalid fixed scale | Check `advance` and `scale` |
| `MF035` | info | Default metrics scaled to your `units_per_em` | Informational; set the metric explicitly to override |
| `MF040` | info | Generated glyphs (`.notdef`, `space`, ...) | Informational |
| `MF041`, `MF042` | info / warning | Private Use assignment / range exhausted | Informational |
| `MF043` | info | Alternate tag without an OpenType feature | Use `ssNN`, `salt`, `smcp` |
| `MF044` | warning | Alternate whose base glyph is missing | Add the base letter |
| `MF045` | error | Nothing importable | Wrong folder, or every file failed |
| `MF050`-`MF059` | warning / info | Metadata review: default family, empty copyright / license, placeholder vendor ID, bad version, ... | Fill in the field; only `--strict` turns the warnings into failures. See [PROJECT-FILE.md](PROJECT-FILE.md#metadata-review-mf050-mf059) |
| `MF09x` | error / warning | Structural font validation (`myfonty validate`) | Please [report](#reporting-a-bug) a bug if it was a fresh MyFonty build |

## Case-insensitive file systems

macOS (default APFS/HFS+) and Windows (NTFS) treat `a.svg` and `A.svg` as **the same file**: copying
both into one folder silently overwrites one of them, or git shows only one. Linux keeps both, so a
project can build on Linux but lose glyphs after a trip through macOS or Windows.

* `MF012` is raised when two names differ only in case. On a case-insensitive disk you will usually
  never see it, because one file is already gone; the symptom is a missing letter.
* **Fix:** name letters by codepoint: `U+0041.svg` (A) and `U+0061.svg` (a), or by keyword:
  `upper_a.svg` / `lower_a.svg`, `capital-A.svg`. Digits, punctuation and symbols are unaffected.
* Do this *before* committing to git on a case-sensitive system, and set `git config core.ignorecase
  false` on Linux. Check a folder with `myfonty scan`.
* `MF011` (two files, one codepoint) also happens with `A.svg` plus `U+0041.svg`. Delete one, add
  `[glyphs."draft"] ignore = true` for the stray file, or choose with `input.prefer`
  (`first`, `last`, `largest`).
* macOS stores accented file names decomposed (NFD), most other systems composed (NFC). MyFonty
  normalises names, so `é.svg` from either system maps to U+00E9.

## Baseline and scale problems (tight viewBoxes)

Design tools can export each glyph on an artboard cropped to its ink (a `viewBox` exactly as big as
the drawing). The drawing then no longer says where the baseline is: a `g` and an `o` arrive as boxes
of different heights. MyFonty has two strategies ([PLACEMENT.md](PLACEMENT.md)):

* **frame** - every SVG shares one artboard and the baseline is a fixed line in it.
* **tight** - the baseline is inferred glyph by glyph (flat capitals sit on it, `g p q y` hang below
  with their top at the x-height, round letters overshoot a little, `-` and `+` float on the
  math axis, and so on).

`auto` picks one (frame when at least 80 % of the files have the same viewBox height). Check what it
chose:

```sh
myfonty build my-font -v 2>&1 | grep MF030
# info[MF030] placement: vertical=tight (...), horizontal=ink (...), scale=11.6667 font units per SVG unit ...
```

| Symptom | Likely cause | Fix |
|---|---|---|
| Everything is sized to fill the line, tall and wide | `frame` was detected, but the files are actually cropped (all happen to be the same height) | `vertical = "tight"` |
| Descenders (`g p q y j`) float on the baseline, or other letters sink | `tight` was detected but your files share an artboard | `vertical = "frame"` and set `frame_baseline` to where the baseline really is (0.8 = 80 % down from the top) |
| One glyph is too high or too low | The heuristic does not know that shape | `[glyphs."U+0067"] bottom = -24.0` (ink bottom, in SVG units, relative to the baseline; negative = below) or `align = "top-xheight"` |
| Letters look the wrong size (too small / too large) | Few capitals in the set, so the reference height is guessed (`MF031`) | Set `cap_height`, or force `scale = { fixed = N }` font units per SVG unit |
| One symbol is optically too small or large | - | `[glyphs."U+00A9"] scale = 1.1` |
| Letters touch, or are too far apart | Spacing in `ink` mode | Adjust `side_bearing`, or set per-glyph `advance` |
| Spacing is irregular although my sidebearings are carefully drawn | `ink` mode discards your sidebearings | `horizontal = "frame"` keeps them (advance = viewBox width) |
| The accented letters are lower or higher than the base | Accent changes the ink height | `bottom` override for those glyphs, e.g. `ç`, `ą`, `ý` |
| Clipped tops or bottoms in some apps | Line metrics too small | Raise `ascent` / `descent`; the Windows metrics are already computed from the real outlines |

A good workflow for a tight set: build, open the specimen page (`*-specimen.html`), find the wrong
glyphs, add overrides, rebuild with `--watch`. Overrides are in [CONFIG.md](CONFIG.md#glyphs-per-glyph-overrides).

Remember that `width` / `height` attributes of the `<svg>` element are ignored; only the `viewBox`
decides, so export with a viewBox.

## Mislabelled files

The font is only as right as the file names. Typical accidents:

* A capital drawn in `a.svg`, or the other way round (case swapped when exporting).
* `0.svg` / `O.svg` or `1.svg` / `l.svg` / `I.svg` mixed up.
* Exports from a tool that numbers the artboards (`Artboard 1.svg`, `glyph_017.svg`).

How to find and fix them:

1. `myfonty scan my-font` lists `FILE  MAPPING  GLYPH`. Compare the mapping with what you drew; the
   specimen page shows each glyph under its character.
2. Rename files, or map without renaming. The key is the file stem, case included:

   ```toml
   [glyphs."glyph_017"]
   unicode = "U+0041"

   [glyphs."Artboard 1"]
   unicode = "g"
   ```
3. Names made of several letters (`ab.svg`) are not ligatures; ligatures use underscores
   (`a_b.svg`), see [GLYPH-NAMING.md](GLYPH-NAMING.md).
4. Use `[glyphs."stem"] ignore = true` for drafts and duplicates instead of deleting them.

## Characters Windows will not allow in file names

Windows (and many sync tools) reject `" * / : < > ? \ |`, names ending in a dot or a space, and the
device names `CON PRN AUX NUL COM1-9 LPT1-9`. Names such as `.svg` (a hidden file on Unix) also do
not work. Name those glyphs by codepoint or by Adobe Glyph List name:

| Character | File name |
|---|---|
| `.` | `period.svg` or `U+002E.svg` |
| `/` `\` `:` `*` `?` `"` `<` `>` `\|` | `U+002F.svg` `U+005C.svg` `U+003A.svg` `U+002A.svg` `U+003F.svg` `U+0022.svg` `U+003C.svg` `U+003E.svg` `U+007C.svg` |
| space | `space.svg` or `U+0020.svg` |
| a letter, safe on every disk | `U+0041.svg` |

The `U+XXXX` form works for every character on every platform, so when in doubt use it.
Names are limited to 255 bytes on most file systems, which also limits the length of ligature names:
for long sequences write `U+0066_U+0066_U+0069.svg`, or use a short name and an override
(`unicode = "f_f_i"`).

## Missing glyphs

A character does not appear in the font, or shows a box or the fallback font. Work through:

1. **Is the file mapped?** `myfonty scan` shows `unmapped` for names that did not resolve (`MF013`).
   Rename, add `[glyphs."stem"] unicode = ...`, or enable `input.pua` for icons.
2. **Was it dropped by a conflict?** `MF011` stops the build, but with `input.prefer` set one file
   wins; the losing files are not in the font.
3. **Was it ignored?** `ignore = true` overrides, or hidden files (names starting with a dot).
   Sub-folders are skipped unless `recursive` is on.
4. **Is it empty?** `MF024` / `MF022`: the SVG contains only text, an image, a filter or invisible
   shapes. Convert text to outlines (Inkscape: *Path > Object to Path*; Illustrator: *Type > Create
   Outlines*) and expand strokes if the editor offers it. Check `fill="none"` shapes without a stroke.
5. **Does the font contain it?** `myfonty info font.ttf` shows the glyph count; for the cmap use any
   font tool (for example `fc-query --format '%{charset}\n' font.ttf` on Linux/macOS with
   fontconfig, or `ttx -t cmap`).
6. **Is the app using your font?** If the font looks right in the specimen page but not in an app,
   it is installation or caching: [refresh the cache](#refreshing-the-font-cache), and check that
   the app is not substituting a similar-named font.
7. **Space and no-break space** are generated automatically (`MF040`). Give `space` an SVG only to
   control its drawing; its width is `metrics.space_width`.

## Ligatures and alternates do not show

* The file must be named with underscores: `f_i.svg`, and both `f` and `i` must exist as glyphs.
* `features.ligatures` and `features.alternates` must be on (both default to on).
* Applications decide when to apply `liga`: it is on by default in browsers and most layout
  engines, but many design apps need *Ligatures* enabled in the character panel. In CSS:
  `font-variant-ligatures: common-ligatures;`.
* Alternates (`g.ss01.svg`) are reached through the feature, not by typing: CSS
  `font-feature-settings: "ss01";`, or *Stylistic Sets* in apps. Tags without a feature
  mapping stay in the font but cannot be reached from text (`MF043`).

## Installing the fonts

Pick the right file: **TTF** for Windows and Android, **OTF** for macOS, Linux and iOS (either works
almost everywhere). Do not install the TTF and OTF of the same family together: duplicates confuse
font menus. WOFF/WOFF2/EOT are for web servers, not for installing.

### macOS

* Double-click the `.otf`/`.ttf` and press **Install Font** in Font Book, or drag it into Font Book.
* Per user: copy to `~/Library/Fonts`. For all users: `/Library/Fonts` (administrator).
* Font Book > *Validate Font* checks the file. Quit and reopen apps to see the font.

### Windows

* Right-click the file > **Install** (current user) or **Install for all users**; or drop it into
  *Settings > Personalization > Fonts*.
* Per-user fonts live in `%LOCALAPPDATA%\Microsoft\Windows\Fonts`, system fonts in `C:\Windows\Fonts`.
* Restart Word, Excel, Photoshop and so on; they only read the list at start-up.

### Linux

```sh
mkdir -p ~/.local/share/fonts
cp dist/HandDrawn-Regular.otf ~/.local/share/fonts/
fc-cache -f ~/.local/share/fonts
fc-list | grep -i "hand drawn"
```

System-wide: `/usr/local/share/fonts` (then `sudo fc-cache -f`). Sandboxed Flatpak/Snap apps may not
see `~/.local/share/fonts`; Flatpak apps can be given `--filesystem=xdg-data/fonts:ro`.

### Android

Android has no user-level font installation. Options: bundle the TTF in an app you control
(`res/font/` or `assets/` and load it with `Typeface`), use a launcher or a font-changing app that
supports your device's theming (manufacturer dependent), or serve it as a web font in WebView/Chrome.
Use the **TTF**.

### iOS and iPadOS

Fonts are installed per device through a configuration profile (`.mobileconfig`) created with Apple
Configurator or an MDM, or through an installer app such as AnyFont (the app registers the font on
your behalf; the exact steps depend on the app). An app of your own can register the
file with Core Text (`CTFontManagerRegisterFontsForURL`) or list it in `UIAppFonts` in
`Info.plist`. Use the **OTF** (TTF also works). After installing, restart the app that should use it.
Safari renders the **WOFF2** from a web page without installation.

## Refreshing the font cache

Operating systems cache font lists and glyph data. If a rebuilt font looks unchanged, or an old
version keeps appearing:

1. Quit every app that used the font; remove the old file first. Installing a font with the same
   name over an old one sometimes keeps the old copy in memory.
2. Bump `names.version` and consider a new `postscript_name`; some apps key their caches on it.
3. Clear the cache for your OS:

| OS | Command / action |
|---|---|
| macOS | Font Book: remove the font, then re-add it. Log out and in. Older macOS: `atsutil databases -removeUser` (then `sudo atsutil server -shutdown`), and restart. |
| Windows | Run in an administrator PowerShell: `Stop-Service FontCache; Remove-Item -Force "$env:WINDIR\ServiceProfiles\LocalService\AppData\Local\FontCache\*"; Remove-Item -Force "$env:WINDIR\System32\FNTCACHE.DAT" -ErrorAction SilentlyContinue; Start-Service FontCache`, then restart the apps (or the PC). |
| Linux | `fc-cache -f -v`, then restart the application (some, like Firefox and LibreOffice, only read fonts at start-up). |
| Browsers | Hard reload (`Ctrl/Cmd+Shift+R`); for web fonts also disable cache in DevTools, or change the file name (`HandDrawn-Regular.v2.woff2`) / add a query string. |
| Android / iOS | Restart the app or the device. |

## Using the fonts on the web

Use the generated `*.css` (it already has the right `src` order), copy the font files next to it (or
set `web.url_prefix`), and apply the family:

```css
@font-face {
  font-family: "Hand Drawn";
  src: url("/assets/fonts/HandDrawn-Regular.woff2") format("woff2"),
       url("/assets/fonts/HandDrawn-Regular.woff") format("woff");
  font-weight: 400;
  font-style: normal;
  font-display: swap;
}
body { font-family: "Hand Drawn", system-ui, sans-serif; }
```

* **Serve WOFF2.** All current browsers support it; add WOFF only if you must support old browsers.
  EOT is for IE 8 and older, the SVG font for iOS Safari before 5; both are off by default.
* **MIME types:** `font/woff2`, `font/woff`, `font/ttf`, `font/otf`. Most servers are configured for
  them; a wrong type does not break loading in modern browsers but wastes compression.
* **Cross-origin fonts need CORS.** Fonts served from another origin (a CDN) must send
  `Access-Control-Allow-Origin`, otherwise the browser silently refuses to use them.
* **Cache for a long time** (`Cache-Control: public, max-age=31536000, immutable`) and put a version
  in the file name when the font changes.
* **Preload** the one file used above the fold:
  `<link rel="preload" href="/assets/fonts/HandDrawn-Regular.woff2" as="font" type="font/woff2" crossorigin>`
  (the `crossorigin` attribute is required even for same-origin fonts).
* **`font-display`:** `swap` shows fallback text immediately; use `optional` to avoid layout shift,
  `block` for icon fonts. Set it with `web.font_display`.
* **`unicode-range`** (`web.unicode_range`) lets browsers skip the download if no covered
  character is on the page; useful for large symbol sets.
* **Icon fonts:** `input.pua` plus a `[glyphs."stem"] unicode = "U+E001"` per icon gives stable
  codepoints for CSS `content: "\e001"`.
* Check the result in the browser console (*Network* tab, filter *Font*) and with the
  `document.fonts.check('16px "Hand Drawn"')` call.

## Reporting a bug

Please include `myfonty --version`, your OS, the failing command or UI steps, `myfonty.toml`, and
the diagnostics of `myfonty build -v`. A minimal folder of SVGs that reproduces the problem (or even
just the file names) is the most useful attachment. Use the issue templates on GitHub. For anything
that could be a security problem, follow [SECURITY.md](SECURITY.md) instead.
