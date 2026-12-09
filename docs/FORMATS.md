# Output formats and table coverage

| Format | Extension | Notes |
|---|---|---|
| TrueType | `.ttf` | `glyf` quadratic outlines, `gasp`, `prep`; best Windows rendering |
| OpenType/CFF | `.otf` | `CFF ` (CFF1, Type 2 charstrings), cubic outlines; best for print/macOS/Linux |
| WOFF 1.0 | `.woff` | zlib-compressed tables of the TTF |
| WOFF 2.0 | `.woff2` | Brotli, glyf/loca transform; the format modern browsers use |
| EOT | `.eot` | Legacy IE ≤ 8; uncompressed (version 0x00020001) |
| SVG font | `.svg` | Legacy iOS < 5 / old Safari; deprecated, opt-in |
| CSS | `.css` | `@font-face` with ordered `src`, `font-display`, `unicode-range` |
| Specimen | `.html` | Self-contained preview page with a glyph grid and a tester |
| Manifest | `myfonty.json` | Machine-readable build report: files, sizes, hashes, glyph map |

## Required sfnt tables

Both TTF and OTF: `head hhea maxp hmtx cmap name OS/2 post` (+ `gasp` for TTF,
`GSUB` when ligatures/alternates exist). `cmap`: format 4 (3,1) and, if any codepoint
> U+FFFF, format 12 (3,10); plus Unicode platform (0,3)/(0,4). `name`: IDs 0–14 on
Windows (3,1,0x409) and Mac (1,0,0). `OS/2` version 4: weight/width classes,
`fsSelection` (USE_TYPO_METRICS, REGULAR/ITALIC/BOLD), computed `ulUnicodeRange`,
`ulCodePageRange`, `sxHeight`, `sCapHeight`, `xAvgCharWidth`, win/typo metrics
(`usWinAscent/Descent` ≥ glyph bbox so nothing is clipped). `post` format 2 for TTF
(glyph names kept for debugging) and format 3 for OTF. `head.checksumAdjustment`
and table checksums are correct; tables are 4-byte padded and sorted by tag.

## Validation

`myfonty validate <font>` and the post-build step run structural checks (table
presence, cmap/glyph consistency, bbox/metrics sanity, name table completeness,
checksum) using `read-fonts`. Tests additionally cross-check with fontTools and OTS
when present.
