# Output formats and table coverage

| Format | Extension | Notes |
|---|---|---|
| TrueType | `.ttf` | `glyf` quadratic outlines, `gasp`, `prep`; best Windows rendering |
| OpenType/CFF | `.otf` | `CFF ` (CFF1, Type 2 charstrings), cubic outlines; best for print/macOS/Linux |
| WOFF 1.0 | `.woff` | zlib-compressed tables (TTF or OTF flavour), lossless |
| WOFF 2.0 | `.woff2` | Brotli, glyf/loca + hmtx transforms; the format modern browsers use |
| EOT | `.eot` | Legacy IE ≤ 8 (also read by IE9+ compat modes); uncompressed (version 0x00020001), TrueType only |
| SVG font | `.svg` | Legacy iOS < 5 / old Safari; deprecated, opt-in |
| CSS | `.css` | `@font-face` with ordered `src`, `font-display`, `unicode-range` |
| Specimen | `.html` | Self-contained preview page with a glyph grid and a tester |
| Manifest | `myfonty.json` | Machine-readable build report: files, sizes, SHA-256 hashes, glyph map |

## Required sfnt tables

Both TTF and OTF: `head hhea maxp hmtx cmap name OS/2 post` (+ `gasp` for TTF,
`GSUB` when ligatures/alternates exist, `GPOS` when kerning pairs exist, legacy `kern` for TTF). `cmap`: format 4 (3,1) and, if any codepoint
> U+FFFF, format 12 (3,10); plus Unicode platform (0,3)/(0,4). `name`: IDs 0–14 on
Windows (3,1,0x409) and Mac (1,0,0). `OS/2` version 4: weight/width classes,
`fsSelection` (USE_TYPO_METRICS, REGULAR/ITALIC/BOLD), computed `ulUnicodeRange`,
`ulCodePageRange`, `sxHeight`, `sCapHeight`, `xAvgCharWidth`, win/typo metrics
(`usWinAscent/Descent` ≥ glyph bbox so nothing is clipped). `post` format 2 for TTF
(glyph names kept for debugging) and format 3 for OTF. `head.checksumAdjustment`
and table checksums are correct; tables are 4-byte padded and sorted by tag.

## OpenType/CFF details

`.otf` files are `OTTO` sfnts: the shared tables plus `maxp` 0.5 and a `CFF ` table
(`myfonty-sfnt::cff`, CFF1 with Type 2 charstrings, not CID-keyed).

* **Layout:** Header, Name INDEX (PostScript name), Top DICT, String INDEX (glyph names
  and font strings; standard-string SIDs are reused), empty Global Subr INDEX, charset
  (format 0, 1 or 2, whichever is smallest), CharStrings INDEX, Private DICT. INDEX
  offset sizes are minimal. Top DICT offsets are fixed 5-byte integers, so layout needs
  no iteration. `FontMatrix` is written only when `unitsPerEm != 1000`; `FontBBox` is the
  tight box of the encoded outlines (rounded outwards).
* **Contour direction:** the model delivers TrueType winding (outer contours clockwise,
  y-up). PostScript/CFF wants outer contours counter-clockwise, so every contour is
  reversed (same start point, segment order and control points reversed). The filled
  shape is unchanged.
* **Outlines:** coordinates are rounded to integers (absolute positions are rounded, so
  no drift accumulates); quadratics are raised exactly to cubics before rounding;
  contours close implicitly (a final `lineto` to the start point is dropped, zero-length
  segments and contours without area are removed). Coordinates must satisfy
  `|v| <= 16383`, otherwise the build fails with a clear error.
* **Charstrings:** `hmoveto/vmoveto/rmoveto`, alternating `hlineto/vlineto`, `rlineto`,
  and `hhcurveto/vvcurveto/hvcurveto/vhcurveto/rrcurveto` with the optional extra
  argument forms; operator runs are split at the 48-argument stack limit. The width is
  stored relative to `nominalWidthX` unless it equals `defaultWidthX`; both are chosen
  to minimise the total encoded size.
* **Not implemented:** hinting (`BlueValues`, stems, hintmask), subroutines, `flex`,
  `rcurveline`/`rlinecurve`, fixed-point (16.16) numbers, CID-keyed CFF and CFF2. The
  output is valid and unhinted.

## Shared tables (`myfonty-sfnt::common`)

Built once by `common_tables(font, flavor)` and used by both writers; `assemble()` writes
the sfnt (tag-sorted directory, per-table checksums, 4-byte padding,
`head.checkSumAdjustment`). Nothing reads the clock: `head.created/modified` come from
`Font::timestamp`, so identical input gives identical bytes.

* **`head`:** `flags` = bit 0 (baseline at y=0) + bit 1 (every `hmtx` lsb equals the
  glyph's `xMin`); `macStyle` bold/italic from the resolved style; `fontRevision` parsed
  from the version string; `lowestRecPPEM` 6; `indexToLocFormat` is patched by the
  TrueType writer (`set_loca_format`).
* **`hhea`/`hmtx`:** ascent/descent/lineGap equal the OS/2 typo values;
  `advanceWidthMax`, `minLeftSideBearing`, `minRightSideBearing`, `xMaxExtent` are
  computed from the glyph boxes; trailing glyphs with the same advance are stored as
  bare left side bearings (`numberOfHMetrics` optimisation); caret slope is derived from
  the italic angle.
* **`cmap`:** format 4 for (0,3) and (3,1); when any code point is above U+FFFF also
  format 12 for (0,4) and (3,10) (covering the BMP too).
* **`name`:** IDs 0-14 (empty optional strings are omitted; 1-6 are always present) plus
  16/17 for non-RIBBI styles, written for Windows (3,1,0x409) and Macintosh (1,0,0);
  characters MacRoman cannot encode become `?` in the Mac records.
  Style linking follows the RIBBI rule. `Regular/Italic/Bold/Bold Italic`: ID 1 = family,
  ID 2 = style. Any other style (`Light`, `Semibold Italic`, `Oblique`, ...): ID 1 =
  `Family Light`, ID 2 = `Regular` or `Italic`, ID 16 = family, ID 17 = the style as
  given. ID 4 = `Family Style`, ID 6 = `Family-Style` without spaces (printable ASCII,
  no `[](){}<>/%`, max 63) unless `names.postscript_name` is set (sanitised the same
  way), ID 3 = `version;vendor;PSName`, ID 5 = `Version x.yyy`. Bold is style-linked only
  for the exact style `Bold`; `usWeightClass` always carries the configured weight.
* **`OS/2` v4:** `fsType` 0, `fsSelection` = `USE_TYPO_METRICS` plus `REGULAR` /
  `ITALIC` / `BOLD` (and `OBLIQUE` for an "Oblique" style); `xAvgCharWidth` = mean of the
  non-zero advances; `usWin*` = max(typo metric, glyph extent) so nothing clips on
  Windows; panose all zero; `achVendID` from `names.vendor_id` (invalid characters are
  dropped, space padded, `NONE` when empty).
  `ulUnicodeRange1-4`: a bit is set when the cmap has any code point in that block
  (fontTools convention, bit 57 for any non-BMP character).
  `ulCodePageRange1-2`: a legacy code-page bit is set only when the cmap covers that
  page's entire non-ASCII repertoire (single-byte pages only); bit 0 (Latin 1) is also set
  for fonts that cover `0-9A-Za-z`. `usMaxContext` = longest ligature.
* **`post`:** format 2 (TTF; names are the glyph names, invalid or duplicate names become
  `glyphNNN`) or format 3 (OTF); `isFixedPitch` is set when every non-zero advance is
  equal; `italicAngle`, underline position/thickness from the metrics.
* **`GSUB`:** only when glyphs carry `ligature` or `feature`/`alternate_of` data. Scripts
  `DFLT` and `latn` share one language system. `liga` = LigatureSubst (lookup 4), longest
  ligature first; each stylistic feature (`ss01`, `salt`, `smcp`, ...) is a SingleSubst
  (lookup 1), or an AlternateSubst (lookup 3) when a base glyph has several alternates.
  Ligatures with an unmapped component and features whose tag is not 4 printable ASCII
  characters are skipped.

## Kerning: `GPOS` `kern` and legacy `kern` (`myfonty-sfnt::gpos`)

Input is `Font::kerning`: `(left glyph name, right glyph name, value)` where `value` font
units are added to the left glyph's advance (negative = tighter). Names that do not exist
are skipped and counted, zero values need no record, and a repeated pair keeps its last
value. `kerning_stats(&Font, Flavor)` returns the counts (`pairs_input`,
`pairs_unknown_glyph`, `pairs_zero`, `pairs_duplicate`, `pairs_used`), the chosen layout and
sizes, so a front end can report skipped pairs. Output is deterministic.

* **`GPOS`** (TrueType and CFF flavours): scripts `DFLT` + `latn` (default language system),
  feature `kern`, one lookup of type 2 (PairPos). Values are XAdvance of the first glyph
  only (`valueFormat1 = 0x0004`, `valueFormat2 = 0`).
* **Class compression:** left glyphs with identical kerning rows share a class (the largest
  group is class 0, free in the ClassDef), right glyphs with identical columns share a class
  (class 0 = all-zero column). The `Coverage` lists the left glyphs; Coverage and ClassDef pick
  whichever of their two formats is smaller. Result: a structured 1,466-pair font becomes a 354-byte
  `GPOS` (a plain pair list would be ~5.9 KB).
* **Hybrid and fallback:** glyphs whose row/column is unique (they would only widen the matrix)
  become exact **PairPos format 1** records placed *before* the class subtable, so they take
  precedence (a lookup uses the first matching subtable). Pure classes, hybrid and pure format 1
  are all built; the smallest wins (ties: classes, hybrid, pairs). The split is a heuristic, not
  an optimal partition.
* **Offsets:** format 1 subtables are split so every `PairSet` offset fits 16 bits; when subtable
  offsets inside the lookup would still exceed 16 bits the lookup becomes type 9 (Extension)
  automatically. The format 2 class matrix sits right after the header, so a matrix larger than
  ~64 KiB is rejected in favour of format 1 (+ Extension).
* **`OS/2.usMaxContext`** is raised to 2 when kerning is present (maximum of GSUB ligature
  length and 2). GSUB and GPOS coexist; both lists are independent.
* **Legacy `kern`** (TrueType `.ttf` only, never OTF): version 0 header, one horizontal
  format 0 subtable, pairs sorted by `(left gid, right gid)`. It needs `14 + 6n <= 65535`, so it is
  written only for up to 10,920 pairs and skipped otherwise (`KerningStats::legacy_kern_skipped`).
  GDI/old apps use it; modern shapers use `GPOS` when it has a `kern` feature.
* WOFF copies every table; WOFF2 knows `GPOS` and `kern` as directory tags and stores them
  untransformed.

Verified against read-fonts (every glyph pair), fontTools (`ttx` dump without warnings, GPOS
and `kern` pairs equal the input), HarfBuzz (`hb-shape` advance reduced by the pair value for
TTF, OTF and decoded WOFF/WOFF2) and OTS (TTF, OTF, WOFF, WOFF2, including a 36,000-pair font
that needs the Extension lookup).

## TrueType details (`myfonty-sfnt::truetype`)

* Cubics become quadratic splines with kurbo (`approx_spline`), max error 0.5 font unit by
  default (`build_ttf_with_tolerance` changes it); coordinates are rounded to integers.
  On-curve points that are exact midpoints of two off-curve points are dropped (implied
  points). Contours are closed implicitly; zero-area contours are removed.
  Winding direction is passed through unchanged (the importer owns it).
* `glyf` bounding boxes are the control box of the emitted points; `hmtx` lsb = `xMin`;
  the font-wide boxes in `head`, `hhea`, `OS/2` are built from the same numbers.
* Glyphs whose contours cross each other (or nest with the same winding) get
  `OVERLAP_SIMPLE` on their first point. Empty glyphs (`space`, `CR`, `.null`) are
  zero-length `loca` entries; `loca` is short unless the glyf data exceeds 128 KiB.
* `maxp` 1.0 with real `maxPoints/maxContours`; `gasp` v1 (`0xFFFF` -> gridfit, dogray,
  symmetric gridfit, symmetric smoothing); `prep` = `B8 01 FF 85 B0 04 8D` (SCANCTRL +
  SCANTYPE, the fontmake default). No hinting instructions are generated.
* Coordinates must satisfy `|v| <= 16383`; glyph lists must be non-empty and <= 65535;
  `unitsPerEm` must be 16..=16384. Violations are `Error::Build`, never panics.

## Web formats and companion files (`myfonty-web`)

All encoders are pure functions; malformed or truncated sfnt input is an `Err`, never a
panic. They accept TrueType- and CFF-flavoured sfnts unless noted. Shared directory
parsing lives in `sfnt_reader.rs`.

### WOFF 1.0 (`woff`)

Header (44 bytes) + directory sorted by tag + table data. Every table is zlib-compressed
(level 9) and the compressed copy is used only when it is strictly smaller; otherwise the
table is stored verbatim with `compLength == origLength`. `flavor` is copied from the sfnt
(`0x00010000` or `OTTO`), `origChecksum` is copied from the sfnt directory,
`totalSfntSize` is the exact size of the sfnt (header + directory + 4-byte padded
tables), table blocks are 4-byte aligned, `majorVersion/minorVersion` come from
`head.fontRevision` (16.16 fraction scaled to thousandths). No metadata or private block.
Decoding yields the input byte for byte.

### WOFF 2.0 (`woff2`)

* One Brotli stream (quality 11, `lgwin` 22, `BROTLI_MODE_FONT`) over the concatenated
  table data; `totalCompressedSize` is the stream length, the file is padded to 4 bytes.
* Directory: flags byte with the 6-bit known-tag index (63 + literal tag for others) and
  the transform version in bits 6-7, `origLength` / `transformLength` as `UIntBase128`.
  Tables are in tag order except that `loca` directly follows `glyf`.
* **`glyf`/`loca` transform (version 0)** for TrueType outlines: the seven streams
  (nContour, nPoints as `255UInt16`, flags, triplet-coded glyph data with the instruction
  length, composite data, bounding-box bitmap + boxes, instructions) and the optional
  `overlapSimpleBitmap` (written only if some glyph carries `OVERLAP_SIMPLE`). The
  bounding box of a simple glyph is stored only when it differs from the box of its
  points; composite glyphs always store theirs. `loca` is transformed to zero length;
  `indexFormat` equals the source `head.indexToLocFormat` (the decoder checks the rebuilt
  `loca` size against `origLength`). Header-only glyphs (`numberOfContours == 0` with
  data) decode as empty glyphs.
* **`hmtx` transform (version 1)** when every proportional and/or monospaced left side
  bearing equals the glyph `xMin` (flags bit 0 / bit 1); skipped when no bearing array can
  be dropped or the table has non-canonical size.
* `head.flags` bit 11 ("lossless") is set and `indexToLocFormat` is kept consistent with
  the stream; all other `head` bytes are unchanged.
* `DSIG` is dropped (a signature cannot survive re-encoding). CFF-flavoured input keeps
  all tables untransformed (version 0), so only Brotli applies.
* Not written: the extended metadata block and private data; font collections (`ttcf`)
  are rejected.

Verified against fontTools' independent decoder (see "Cross-checks" below): every glyph
(coordinates, on-curve flags, composites, instructions, bounding boxes), `hmtx`, `cmap`
and all remaining tables decode to the source values. On real system fonts the output is
within +-2 % of fontTools' own WOFF2 writer (usually smaller) and 20-30 % smaller than
WOFF 1.0.

### EOT (`eot`)

Version `0x00020001`, little-endian, `Flags` = 0 (no MTX compression, no XOR), so the font
data is the unmodified TrueType file. `EOTSize` and `FontDataSize` are exact; `FontPANOSE`,
`Italic` (OS/2 `fsSelection` bit 0), `Weight` (`usWeightClass`), `fsType`,
`UnicodeRange1-4`, `CodePageRange1-2` (OS/2 v1+) and `CheckSumAdjustment` are copied from
the font; `Charset` = `DEFAULT_CHARSET`; `MagicNumber` 0x504C; `Padding1-5` = 0.
`FamilyName`, `StyleName`, `VersionName`, `FullName` (name IDs 1, 2, 5, 4) are UTF-16LE,
taken from the Windows (3,1) record (English first), else any Unicode-platform record,
else the Macintosh ASCII record. `RootString` is empty so the file is valid from any URL.
Without `OS/2`/`name` tables defaults are used (weight from `head.macStyle`, empty strings).
CFF fonts are rejected: IE cannot load them, so EOT is only produced from the `.ttf`.

### SVG font (`svg_font`)

SVG 1.1 `<font>` inside `<defs>`: `<font-face>` (`units-per-em`, `ascent`, **negative**
`descent` as FontForge/IcoMoon write it, `cap-height`, `x-height`, `bbox`,
`underline-*`, `font-weight/style/stretch`, `unicode-range`, all-zero `panose-1`),
`<missing-glyph>` from `.notdef`, and one `<glyph>` per code point
(`unicode`, `glyph-name`, `horiz-adv-x`, `d`). Coordinates are font units, y-up (what SVG
fonts expect, unlike the y-flipped preview paths). Ligature glyphs come first with a
multi-character `unicode`; aliases (several code points on one glyph) become separate
`<glyph>` elements because a multi-character `unicode` means "ligature"; alternates and
unencoded glyphs carry only `glyph-name`. Characters XML cannot carry are omitted from
`unicode`; non-graphic characters (space, NBSP, private use) are written as `&#x..;`.
Kerning becomes `<hkern g1="left" g2="right" k="N"/>` elements after the glyphs, addressed by glyph name
(every `<glyph>` carries one except extra aliases); `k` is the positive amount to *reduce* the
advance (the negated model value, SVG 1.1), pairs with unknown names, `.notdef` or value 0 are
omitted. Numbers have at most two decimals. The `<font id>` is the output basename
(`Font::file_basename`), which the CSS `src:` fragment (`#id`) references. No timestamps:
identical input gives identical bytes.

### CSS (`css`)

One `@font-face` (family, `font-style`, `font-weight`, `font-stretch` only when not
normal, `font-display`, optional `unicode-range` merged into compact ranges) plus a
utility class named after the family. `src` order: WOFF2, WOFF, TrueType, OpenType, SVG
(`url(...#fontid)`); with EOT present a plain `src: url(x.eot);` line comes first and the
main list starts with `x.eot?#iefix` (see `docs/WEB-USAGE.md`). URLs are
`web.url_prefix` + the percent-encoded file name; family names and URLs are escaped for
CSS strings (and `<`/`>`/`&` so the sheet can also sit in an HTML `<style>`).

### Specimen (`specimen`, `specimen_with_font`)

A single HTML file without external requests: inline CSS and JS, best font embedded as a
`data:` URI (WOFF2, else WOFF/TTF/OTF; read from `cfg.output.dir`, falling back to a
relative URL when the file cannot be read or exceeds 6 MiB). Light/dark via
`prefers-color-scheme` plus a theme toggle, responsive grid of every encoded glyph (code
points, name, advance), ligature and alternate sections, live type tester (`font-kerning: normal; font-feature-settings: "kern"`, so `GPOS` kerning is
explicitly on) with size
slider (weight is fixed, a specimen shows one style), metrics, licence/designer info
(links only for `http(s)`), and the CSS snippet. All font- and config-derived strings are
HTML-escaped; keyboard/screen-reader friendly (labels, skip link, `aria-live` detail
panel, visible focus, reduced motion). `specimen_with_font` is the I/O-free variant.

### Manifest (`manifest`, `sha256_hex`)

Pretty-printed JSON with a stable key order: `schema` (1), `tool {name, version}`,
`font` (family, style, version, weight, width, italic, optional designer/license/
copyright), `metrics`, `glyph_count`, `encoded_glyph_count`, `kerning {pairs}` (only when the font has kerning; the
count of distinct non-zero resolvable pairs), `glyphs[]` (id, name,
code points, advance, generated, optional ligature/feature/alternate_of) and
`artifacts[]` sorted by file name (file_name, kind, format, mime, size, `sha256` when
`Artifact::sha256` is set). `sha256_hex(bytes)` is the helper the build uses to fill it.

### Cross-checks

`crates/myfonty-web/tests/python_roundtrip.rs` (opt-in: set `MYFONTY_PYTHON` to a python
with `fonttools` and `brotli`; optional `MYFONTY_TEST_FONTS=a.ttf:b.otf` adds real fonts)
generates synthetic TrueType/CFF fonts with fontTools, runs the encoders and verifies:
WOFF tables byte-identical, WOFF2 glyph-by-glyph equal, EOT header fields and strings
against the font's own tables.

## Validation

`myfonty validate <font>` and the post-build step call `myfonty_sfnt::validate(&[u8])`
(read-fonts + skrifa; works for TrueType and CFF flavours). It returns only warnings and
errors, so an empty list means clean; `describe(&[u8])` returns the one-line `MF090` Info
summary. Tests additionally cross-check with fontTools (`ttx` dump without warnings, and a
recompile that must reproduce our `head`/`hhea`/`maxp` numbers) when it is installed.

| Code | Severity | Check |
|---|---|---|
| MF090 | Info | summary from `describe` |
| MF091 | Error | not an sfnt / a table does not parse / table outside the file |
| MF092 | Error | required table missing (TTF: `glyf`,`loca`; OTF: `CFF `) |
| MF093 | Error | table checksum, `head.checkSumAdjustment`, directory order, alignment, overlap |
| MF094 | Error/Warning | cmap points past the last glyph or has no Unicode subtable; glyph 0 is not `.notdef`; code points mapped to `.notdef` |
| MF095 | Error | `hhea.numberOfHMetrics`/`hmtx` size, `loca` length/order/range, `maxp` maxima, `post` name count |
| MF096 | Error/Warning | glyph outside the `head` box (Error); glyph outside its `glyf` header box, `hmtx` lsb != xMin, `usWinAscent/Descent` smaller than the glyph extents (Warning) |
| MF097 | Error/Warning | name IDs 1-6 missing or empty on Windows (3,1,0x409) or Macintosh (1,0,0); invalid PostScript name (Warning) |
| MF098 | Error/Warning | `unitsPerEm`, magic number, `indexToLocFormat`, weight/width class, `achVendID`; `macStyle` vs `fsSelection`, `fsType` != 0 (Warning) |
| MF099 | Warning | invalid or duplicate `post` glyph names |
| MF100 | Error | `GPOS` does not parse, or a script/feature/lookup index dangles |
| MF101 | Error | a `GPOS` coverage/class/pair glyph id, or a legacy `kern` glyph id, is >= `maxp.numGlyphs` |
| MF102 | Error | `GPOS` coverage not strictly ascending / count mismatch, ClassDef unsorted or class >= class count, class matrix truncated, PairSet unsorted |
| MF103 | Error | legacy `kern`: bad version/length, pairs not sorted by `(left, right)`, wrong `searchRange/entrySelector/rangeShift` |
| MF110 | Error | variation tables present without `fvar`; `fvar` does not parse / has no axes / `min <= default <= max` violated / duplicate tag; axis count of `gvar`, `avar`, a store region list disagrees with `fvar` (variable fonts, see [VARIABLE.md](VARIABLE.md)) |
| MF111 | Error | `fvar` instance: coordinate outside the axis range, wrong coordinate count, subfamily / PostScript / axis name ID missing from `name` |
| MF112 | Error/Warning | `STAT` does not parse, a design axis or axis value names a missing name ID or axis index, bad `elidedFallbackNameID`; an `fvar` axis without a STAT design axis (Warning) |
| MF113 | Error/Warning | `avar` axis-map count, ordering or segment shape wrong; missing -1/0/1 fixed points (Warning) |
| MF114 | Error | `gvar` axis count or glyph count (!= `maxp.numGlyphs`), shared tuples, glyph data offsets |
| MF115 | Error | `gvar` glyph data: tuples do not decode, point numbers unsorted or >= glyph points + 4 phantom points, dense tuple with the wrong delta count, bad region order |
| MF116 | Error | `HVAR` / `MVAR` do not parse, store malformed, or a mapping / value record points at a missing delta set |
| MF117 | Error | `GDEF` `ItemVariationStore` malformed (regions, region indexes, delta rows) |
| MF118 | Error | `GPOS` `VariationIndex` device tables reference a missing delta set, or `GDEF` has no store |
| MF119 | Warning | variable-font consistency: `fvar` without `gvar`, CFF-flavoured `fvar`, `OS/2.usWeightClass` != `wght` default |
| MF160 | Error/Warning | `MVAR` value tag repeated / records out of binary order (Error); tag not in the registry (Warning) |
| MF161 | Error/Warning | `MVAR` drives underline / strikeout thickness, ascent, descent, x-height or cap-height to an impossible value at an axis extreme (Error); a line thicker than a third of the em (Warning) |
| MF162 | Warning | the named instance at the default weight disagrees with the font's style name, or `fsSelection` BOLD with name ID 2 |
| MF163 | Warning | an `fvar` instance has no `STAT` axis value, or `STAT` names it differently |
| MF147 | Warning | italic consistency: the italic bit of `OS/2.fsSelection` and `head.macStyle` disagree (see [ITALICS.md](ITALICS.md)) |
| MF148 | Warning | the style name (IDs 2 / 17) disagrees with the italic bit, or `REGULAR` is set together with `ITALIC` |
| MF149 | Warning | `hhea` caret slope does not match `post.italicAngle` |
