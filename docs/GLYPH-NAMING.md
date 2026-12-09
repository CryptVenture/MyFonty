# Glyph file naming

The file stem (name without `.svg`, case-insensitive extension) is NFC-normalised
and then matched against these rules, **in order**. First match wins.

| # | Rule | Examples | Result |
|---|------|----------|--------|
| 1 | Explicit map in `myfonty.toml` (`[glyphs."<stem>"] unicode = ...`) | | as configured |
| 2 | `.notdef` | `.notdef.svg`, `notdef.svg` | the missing-glyph |
| 3 | Unicode scalar prefix `U+XXXX[X[X]]` (case-insensitive hex, 4–6 digits) | `U+0041`, `u+1F600` | that codepoint |
| 4 | `uniXXXX`, `uXXXX`, `uXXXXX[X]`, `0xXXXX`, `&#xXXXX;`, `&#NNN;` | `uni0041`, `u1F600`, `0x41` | that codepoint |
| 5 | Case-keyword form: `<kw>_<letter>` or `<letter>_<kw>` with kw in `upper`, `uppercase`, `capital`, `cap`, `lower`, `lowercase`, `small` (separator `_`, `-` or space) | `upper_u`, `u_lower`, `capital-U` | `U` / `u` |
| 6 | Doubled-letter case marker: `<letter>-` suffix is **not** supported (ambiguous) | | — |
| 7 | Single Unicode scalar (grapheme) | `A`, `a`, `7`, `€`, `😀`, `_`, `-` | that character |
| 8 | Adobe Glyph List / Unicode name (`space`, `Aacute`, `period`, `ampersand`, `uni00A0`) | `Aacute`, `period` | via AGL |
| 9 | Ligature: components joined by `_` where each component matches rules 3–8 | `f_i`, `f_f_l`, `U+0066_U+0069` | GSUB `liga` |
| 10 | Alternate/variant suffix `<name>.<tag>` (`.alt`, `.ss01`, `.sc`…) | `a.alt`, `g.ss01` | unencoded glyph, named, exposed as feature when tag is `ssNN`/`salt`/`smcp` |
| — | anything else | `logo.svg` | `MF013` warning; glyph kept **unencoded** (PUA assignment only with `--pua`) |

### Why `U+0041` style exists

`A.svg` and `a.svg` are the *same file* on default macOS and Windows volumes. Use
`U+0041.svg` / `U+0061.svg` (or rule 5) for letters, and keep literal names for
characters that are legal in filenames. Characters illegal in filenames
(`" * . / : < > ? \ |`) **must** use the `U+XXXX` form. Rule 7 handles the rest.

### Conflicts

* Two files resolving to the same codepoint → `MF011` error naming both files;
  `[glyphs]` overrides or `--prefer first|last|largest` resolves it.
* Case-only collisions on a case-insensitive filesystem → `MF012` warning.
* Duplicate generated glyph names are made unique with a numeric suffix.

### Glyph names

PostScript glyph names follow AGL (`A`, `aacute`, `period`), else `uniXXXX`
(BMP) / `uXXXXX` (astral). Names are ≤ 63 chars, `[A-Za-z0-9._]`, not starting
with a digit — enforced for CFF charset and `post` table.

### Auto-generated glyphs

`.notdef` (box), `.null`, `CR` (TrueType-recommended), `space` (U+0020) and `nbspace`
(U+00A0) are generated when absent and recorded as `GlyphKind::Generated`.
