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

### Details and clarifications

* Matching is case-insensitive for `U+`, `uni`, `u`, `0x`, `&#x`, the rule 5 keywords and
  `.notdef`; hex digits may be either case. AGL names (rule 8) are case-sensitive.
* Rule 3/4 results must be encodable: surrogates, values above U+10FFFF, control characters
  (C0, DEL, C1) and noncharacters (U+FDD0–FDEF, U+xFFFE/xFFFF) are rejected: the stem
  is unmapped (`MF013`).
* `uniXXXXYYYY…` (two or more groups of four hex digits, AGL sequence form) is a ligature.
* Rule 7 ignores a trailing variation selector (`❤️` = U+2764 + U+FE0F is U+2764).
* Rule 9 components are single codepoints (rules 3–5, 7, 8); an empty component (`f__i`, `f_`) is invalid.
* Rule 10: the tag starts with a letter, then ASCII letters/digits, optional `.`-separated
  further segments (`alt`, `ss01`, `alt.2`). The base is the shortest prefix, split at a `.`,
  that resolves by rules 3–9 (so `f_i.alt` is an alternate of the `fi` ligature and `1.5` is unmapped).
* Case-keyword forms (rule 5) take the case from the keyword: `upper_é` is `É`. Letters that
  upper-case to several characters (`ß`) are rejected.
* `[glyphs]` `unicode` accepts any stem form, or a comma/space separated component list for
  a ligature (`"U+0066 U+0069"`, `"f, i"`). An unusable value gives `MF013` (no silent fallback
  to the stem). `name` is sanitised to a valid glyph name. Keys are matched NFC-normalised, exactly.
* Files are collected in a deterministic order (sorted by path relative to the input folder).
  Hidden files and macOS AppleDouble files (`._x.svg`) are skipped, as are hidden folders when
  scanning recursively; `.notdef.svg` is the one dot-file that is a glyph. Symlinked files are
  followed; symlink loops are broken.

### Conflicts and diagnostics

| Code | Severity | When |
|------|----------|------|
| `MF010` | Error | input folder missing / not a folder / unlistable / no `.svg` files (or all ignored) |
| `MF011` | Error | two or more files produce the same glyph (same codepoint, ligature, alternate or `.notdef`); one diagnostic naming all files |
| `MF011` | Info | same, but `--prefer first\|last\|largest` resolved it; the loser is dropped (`largest` = bigger file, ties keep the first file) |
| `MF012` | Warning | names that differ only in letter case (`a.svg` / `A.svg`), with advice to use `U+0061.svg` / `U+0041.svg` |
| `MF013` | Warning | stem not mappable (or unusable `[glyphs]` override); glyph kept unencoded |
| `MF014` | Warning | file or sub-folder could not be read; it is skipped |

* `[glyphs]` overrides (and `ignore = true`) resolve `MF011` without `--prefer`.
* Duplicate generated glyph names are made unique with a `.1`, `.2`, … suffix.

### Glyph names

PostScript glyph names follow AGL (`A`, `aacute`, `period`), else `uniXXXX`
(BMP) / `uXXXXX` (astral). Names are ≤ 63 chars, `[A-Za-z0-9._]`, not starting
with a digit — enforced for CFF charset and `post` table. Ligatures join component names
with `_` (`f_i`), alternates append the tag (`a.alt`). Unmapped stems are sanitised
(`my logo` → `my_logo`, `3d` → `_3d`, non-ASCII characters → `uXXXX`).

### Auto-generated glyphs

`.notdef` (box), `.null`, `CR` (TrueType-recommended), `space` (U+0020) and `nbspace`
(U+00A0) are generated when absent and recorded as `GlyphKind::Generated`.
