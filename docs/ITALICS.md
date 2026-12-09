# Italics: an italic companion for the family

MyFonty can build an **italic** half of the family next to the upright one. Turn it on and every style you
build (one font, a set of weights, the automatic weights, the variable font) gets an italic version:

* **synthesized**: the upright glyphs are slanted (an oblique, like Word's "italic" but done properly with the
  stems kept at their weight and the font marked and named as an italic);
* **drawn**: you draw some or all of the glyphs as italics in a second folder of SVGs (same file names as the
  upright folder). Those are used as drawn;
* **mixed**: glyphs you did not draw are synthesized, glyphs you drew are used. The choice is made per glyph.

Italic is **off by default**. Nothing changes for a project that does not turn it on.

## 1. Turning it on

```toml
[italic]
enabled = true
angle = 12.0        # degrees of lean to the right; -30 to 30, 0 adds no slant
# dir = "Italic"    # optional folder of drawn italic glyphs (relative to this file)
compensate = true   # widen the vertical strokes of synthesized italics to keep their weight
```

| Where | How |
| --- | --- |
| CLI | `--make-italic` (`--no-make-italic`), `--slant DEG`, `--italic-dir DIR` (implies `--make-italic`), `--no-italic-compensate` |
| Config | the `[italic]` table above (`italic.enabled`, `italic.angle`, `italic.dir`, `italic.compensate`) |
| Desktop app | Settings, **Italics**: a switch, an angle slider with the live value, **Drawn italic glyphs (optional)** with a folder picker, and the Glyphs view gets an **Upright / Italic** switch |

`--italic` and `style.italic` are a **different thing**: they mark the *base font itself* as italic (everything
you drew already leans, you want one italic font, nothing is added). `--make-italic` builds a *companion*.
Using both is refused with a message saying so (a usage error, exit code 2).

## 2. What is written

For a family `Acme` with the weights Light, Regular and Bold:

| File | What |
| --- | --- |
| `Acme-Regular.ttf` | upright, as before |
| `Acme-Italic.ttf` | the italic of Regular |
| `Acme-LightItalic.ttf`, `Acme-BoldItalic.ttf` | the italic of the other weights |
| `Acme-VF.ttf` | the upright variable font |
| `Acme-Italic-VF.ttf` | the italic variable font (a second file, same `wght` axis) |
| `.woff`, `.woff2`, `.otf`, ... | the same for every format you asked for |

With a single style and `output.basename`, the italic is `<basename>-Italic.<ext>`.

The italic style name is the upright one plus "Italic" (`Regular` becomes `Italic`, `Bold` becomes
`Bold Italic`, `SemiBold` becomes `SemiBold Italic`); a style that already says italic or oblique is kept. File
names are `<Family>-<StyleWithoutSpaces>`.

Inside each italic font:

* name table: the regular/bold/italic/bold italic styles use IDs 1 and 2 (the four-style family); every
  other weight uses IDs 16 and 17 (typographic family and style) with an ID 1/2 family per weight, like the upright fonts;
* `post.italicAngle` is the angle (negative leans right, as the format says), `hhea` caret slope matches it,
  `OS/2.fsSelection` has the ITALIC bit (and not REGULAR), `head.macStyle` has the italic bit;
* the variable italic has no `ital` axis (a pair of files is what browsers and operating systems expect),
  but `STAT` carries an `ital` axis value: **Roman 0** on the upright variable font (linked to 1) and
  **Italic 1** on the italic one, so apps can pair them;
* `fvar` instance names use the italic style names.

## 3. Synthesis

The slant is a shear about half the x-height, so the middle of the lowercase stays where it was. Then:

* **stem compensation**: a shear keeps the horizontal width of a stem, so the stroke is `cos(angle)` thinner
  across. The outline is grown by the matching amount per side (an outline offset at the stem width MyFonty
  measured for that weight, capped at 6% of the stem) so the strokes keep their weight
  (`italic.compensate = false` skips that). Fonts without straight-stemmed letters (icons, symbols) have no
  stem to compensate and get none;
* the shear is affine, so heights, the baseline and the point structure of every weight are kept (the weights
  stay point-compatible and the variable italic interpolates exactly like the upright);
* **bearings and kerning** are recomputed by the optical spacing engine on the slanted shapes for letters,
  digits and symbols of standalone scripts (Latin, Greek, Cyrillic, punctuation, currency, arrows, maths).
  Combining marks, joined scripts (Arabic, Syriac, ...), Indic scripts, CJK, zero-width glyphs and unmapped or
  private-use glyphs (icons) keep their advance: a uniform slant keeps joins and mark positions exact, and
  marks slant together with their bases;
* **weights**: each weight is slanted from its own upright master (or, for synthesized weights, from the
  synthesized outline). A drawn italic glyph is de-slanted, repaired against the upright masters (the same
  repair ladder as drawn weights, [WEIGHTS.md](WEIGHTS.md#the-repair-ladder)), and re-slanted for each weight, with the
  upright's `master - base` difference carried over, so a single drawn italic follows every weight;
* **kerning** is the upright kerning of that weight.

### Fonts that already lean

An upright that already leans (a script, a brush face, a hand-drawn "slanted roman") must not be slanted twice.
MyFonty measures the lean of the glyph stems (the median of long straight edges, and only if at least half of
the measured length agrees within 3.5 degrees):

* if the upright leans more than 4 degrees and you drew no italic, the build warns (`MF144`) and suggests
  setting `italic.angle = 0`. Angle 0 builds a font marked as an italic with the outline kept: the right result
  for a script;
* if you do slant the upright, the angle of the lean is **added** to the configured angle in the font's italic
  angle, so `post.italicAngle` and the caret stay true;
* the desktop app has **Measure the lean of my glyphs** (command `detect_italic_lean`) which reports the lean of
  the upright and of your drawn italics and offers to use the suggested angle.

Negative angles (a backslant, leaning left) are allowed.

## 4. Drawn italics

`italic.dir` names a folder of SVGs with the **same file names as the upright folder** (`A.svg`, `U+0041.svg`,
`a.alt.svg`, `fi.svg`, ...), drawn on the same artboard size and baseline. You can draw as few as one glyph.

* glyphs in the folder are used as drawn; glyphs not in it are synthesized (`MF141` lists them);
* files only in the italic folder (no upright to pair with) are ignored (`MF142`);
* a drawn glyph that cannot be made point-compatible with the upright weights falls back to the synthesized
  slant with a warning (`MF143`); the build continues;
* the drawing's lean is measured; when it differs from `italic.angle` by more than 4 degrees the build warns (`MF144`) and says which angle matches;
* the cap height of the drawing is compared with the upright's; more than 4% apart warns (`MF146`), to catch artboards of another size;
* the folder has to exist and must not be the base folder or a `masters[].dir`.

The desktop app shows the result as a **coverage readout**: "N drawn / M synthesized, of T glyphs", the glyphs
that are slanted from the upright instead, and the glyph grid marks each italic glyph as *drawn* or *slanted*.

## 5. Which fonts are supported

The aim is that **every kind of font builds**. A glyph that cannot be handled is kept upright and reported
(`MF145`); the build never fails because of the italic.

| Kind of font | Result |
| --- | --- |
| Sans, serif, slab | sheared with compensation; overlapping contours (a slab drawn as stacked rectangles) are fine |
| Script, brush, handwriting (already leaning) | detected; use `italic.angle = 0` to keep the lean, or a small angle to add |
| Monoline, stencil, inline | sheared (the optional compensation can be turned off with `italic.compensate = false` if it would close a fine gap) |
| Display faces | sheared; a drawn italic can replace any glyph |
| Icon fonts, symbols, no letters at all | built; there is no stem to measure, so no lean is detected and no compensation is applied; icons keep their advance; the italic files still get the italic names and metadata |
| Non-Latin scripts (Greek, Cyrillic, Hebrew, Arabic, Devanagari, CJK) | outlines are sheared; advances are kept for scripts that join or have marks; marks move with their bases |
| Digits only, a handful of glyphs, a single glyph | built |
| Extreme coordinates, huge or tiny artboards | a result that fails a sanity check (non-finite, or beyond what the font format can store) keeps the upright outline for that glyph and says so (`MF145`) |

Limits:

* the shear is a geometric oblique, not a redesign. True italics (a single-storey `a`, a cursive `f`) must be drawn, which is what `italic.dir` is for;
* there is one angle for the whole family (no per-weight angle);
* a variable italic font has the same `wght` axis as the upright (there is no italic axis; two files);
* `italic.angle` is limited to -30 to 30 degrees;
* the italic uses the glyph set of the upright: extra glyphs only in the italic folder are ignored.

## 6. Web, packages and installing

* **CSS** gets `@font-face` rules with `font-style: italic` for the italic files; the upright keep `normal`.
  The variable italic is a separate `@font-face` with `font-style: italic` and the same weight range.
* **Specimen page** has an *Italic* toggle; the **tester** previews the italic of any weight.
* **myfonty.json** marks every italic file with `"italic": true`.
* The **zip package** includes the italic files, and its README lists the italic styles.
* **Install** treats an italic style as a style of its own: installing a family installs the upright and the italic fonts. Uninstalling removes both.
* `myfonty scan` reports the italic coverage (drawn, synthesized, ignored) and the build summary lists the italic files.

## 7. Diagnostics

| Code | Severity | Meaning |
| --- | --- | --- |
| MF140 | Info | Summary: lean, glyphs drawn, glyphs synthesized, how many weights |
| MF141 | Info | Glyphs not in the italic folder, or an unusable folder (they are synthesized from the upright) |
| MF142 | Info | Glyphs that exist only in the italic folder and are ignored |
| MF143 | Warning | A drawn italic glyph could not be made compatible with the upright weights; the synthesized slant is used |
| MF144 | Warning | Lean mismatch: the drawn italic leans differently from `italic.angle`, or the upright already leans and would be slanted twice |
| MF145 | Info/Warning | Synthesis note (shear, compensation, respacing); or a glyph that could not be slanted and keeps its upright outline |
| MF146 | Warning | The drawn italic's cap height differs from the upright's by more than 4% (check the artboard sizes) |
| MF147 | Warning | Validator: the italic bit of `OS/2.fsSelection` and `head.macStyle` disagree |
| MF148 | Warning | Validator: the style name does not match the italic bit, or REGULAR is set together with ITALIC |
| MF149 | Warning | Validator: the `hhea` caret slope does not match `post.italicAngle` |

MF140 to MF146 come from the build (importer), MF147 to MF149 from the font validator (they are checked on
every written font, upright ones included, so a hand-made font with a wrong italic bit is also caught).

## 8. Decisions made

These were decided on the user's behalf. They are easy to change.

1. Italic is off by default; the default angle is 12 degrees; the range is -30 to 30.
2. Two files for the variable font (no `ital` axis in `fvar`), `STAT` pairs them.
3. Respacing only for standalone scripts; everything that joins or carries marks keeps its advance.
4. The synthesized italic is an oblique with stem compensation, not a redesign.
5. A single angle for the family; no per-weight (`italic_dir`) angle, and no per-master drawn italic folder.
6. A problem with one glyph keeps that glyph upright and reports it; it never fails the build.
7. `style.italic` stays as it was (mark the base font as italic); combining it with the companion is refused.
