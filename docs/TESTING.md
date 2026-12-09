# Testing the quality of synthesized weights

`--auto-weights` turns one drawn weight into Light to Black (and italics). The unit tests of the
planner, the synthesizer and the kerning net check their own invariants. This page describes the
**independent** gate: it reads only the generated font files, knows nothing about the Rust code except
the stem calibration table, and judges the family the way a type designer would look at it (heights,
stems, spacing, kerning collisions, variable-font parity).

Everything lives in `crates/myfonty-e2e`:

| File | What |
|---|---|
| `scripts/weight_quality.py` | The harness (python3 + fontTools only; `ots` optional). Measures a family folder or any font files, prints a report, writes JSON. |
| `scripts/render_weights.py` | Contact sheets: words, alphabet, outline overlay of the lightest/base/heaviest weight, tight pairs. SVG, HTML and (with `--png`) PNG through headless Chrome or `qlmanage`. |
| `scripts/make_corpus.py` | Exports system fonts of many kinds to `U+XXXX.svg` folders (scratch directory only), builds each with MyFonty and runs the harness. |
| `tests/weight_quality.rs` | Rust e2e test: builds the typefixtures, runs the harness, prints the findings, asserts only in strict mode. |

System fonts are never committed; `make_corpus.py` writes them below the `--out` directory you give it.

## Quick start

```sh
# 1. measure a family built by MyFonty (the output folder holds the static TTFs, the VF and myfonty.json)
myfonty build ./svgs --out ./out --auto-weights --detect-weight
python3 crates/myfonty-e2e/scripts/weight_quality.py ./out --report out/quality.txt --json out/quality.json

# 2. look at it
python3 crates/myfonty-e2e/scripts/render_weights.py ./out --out ./sheets --png --quality out/quality.json

# 3. the whole corpus (needs a built myfonty binary; takes some minutes)
python3 crates/myfonty-e2e/scripts/make_corpus.py --out /tmp/corpus --build target/debug/myfonty --quality
#    options: --only NAME... (substring), --italic, --webventures DIR (a folder of SVGs to add),
#             --tag=-after (separate output folders for before/after comparisons), --list, --no-export

# 4. score real professional families (calibration, see below)
python3 crates/myfonty-e2e/scripts/weight_quality.py --refs [--ref-filter Futura Georgia]
```

Useful flags of `weight_quality.py`: `--base W` (override the detected base weight), `--strict` (exit
status 1 on any FAIL), `--ideal` (use the stricter IDEAL tier), `--no-vf`, `--no-ots`, `--no-pairs`.
The base weight is read from `myfonty.json` (the master that was not synthesized); every other weight is
judged relative to it, never to an absolute design.

## What is measured

Every number is in 1000-unit em coordinates. Each check has a **warn** and a **fail** limit and an
**owner**, the subsystem to look at when it fails. Fonts without Latin letters (other scripts, symbols,
icons) get the generic variants only (stroke thickness, sampled heights, pairs over an even cmap sample).
Monospaced fonts skip gap and width checks.

| Check | Measures | Owner |
|---|---|---|
| `stem_target` | stem of H/I/l over the cap height vs the base, divided by the multiplier of `weightcal.rs` `STEM_CURVE` (ln of the ratio) | planner |
| `stem_monotonic` | stems grow strictly with the weight | planner |
| `h_drift` | median drift of a height group vs the base: flat and round x-height, flat and round cap height, ascender, descender, flat and round baseline | geometry |
| `h_dev` | the worst glyph of a group minus the group's own drift (x vs z v w, C S vs O, y vs p q): the "x is shorter than o" defect | geometry |
| `h_spread` | spread of a group's heights inside one weight, minus the base's spread | geometry |
| `h_overshoot` | round height minus flat height (x-height and cap height), change vs the base | geometry |
| `bar_centre`, `bar_ratio` | H crossbar centre (fraction of cap height) and bar/stem ratio vs the base | geometry |
| `gap_loss` | loss of the gap of stem-sided pairs (HH II ll nn oo ...) per unit of stem growth | spacing |
| `rhythm_min` | gap / stem of the tightest stem-sided pair ("the glyphs touch") | spacing |
| `pair_collide`, `pair_touch`, `pair_depth` | after kerning (positions from `hb-shape`): share of all text-realistic pairs (lower+lower, Upper+lower, Upper+Upper) that overlap by more than 6 units or are closer than 6 units, beyond the base, and the deepest overlap of a pair that had a 10 unit gap in the base | spacing / kerning |
| `kern_ratio` | strongest kern of a classic pair (AV To Ty ...) vs the base | kerning |
| `counter_floor` | narrowest counter channel of o O H n u D over the stem | geometry |
| `squash_wgrow` | ink-width growth per unit of stem growth; a glyph that shrinks is squashed | geometry |
| `selfx_new` | glyphs whose outline crosses itself and did not in the base | geometry |
| `advance_ratio` | mean advance of heavier weights vs the base (a family that gets narrower) | spacing |
| `vf_static` | the variable font pinned at each static weight (fontTools instancer) vs the static file: row-wise edge difference of shapes (second-largest of 40 rows) and advances; the pinned instance is written and re-read first, so it has whole-unit coordinates like the static files | VF tables |
| `vf_between` | the VF between the static weights stays inside the neighbours' envelope | VF tables |
| `ots` | OpenType Sanitizer accepts every TTF, OTF, WOFF and WOFF2 | sfnt writers |

A family with a single weight (`MF079`: the planner refused the others) gets only the file checks and the
note "a single weight". That is a planner outcome, reported in the corpus table, not a pass.

### Thresholds are calibrated on real families

A gate that fails Futura or Palatino is not measuring quality. `weight_quality.py --refs` scores 26 real
families (Helvetica Neue, Avenir Next, Avenir, Futura, Gill Sans, Georgia, Montserrat, Source Code/Sans
Pro, Arial, Verdana, Trebuchet, Tahoma, Baskerville, Palatino, Optima, Seravek, Charter, PT Sans/Serif,
Hoefler Text, Rockwell, Menlo, Bai Jamjuree, Asap Condensed and SF Pro, built as a variable font through
the instancer) with the same code. The `THRESHOLDS` table is set so they pass; the worst real values are
(family, weight) in the "observed max" column. The `IDEAL` tier (`--ideal`) is the target for MyFonty's
own output; professional families do not all reach it.

Calibration run 2026-12-09 (`--refs`): 26 families, 23 pass, 3 WARN (Helvetica Neue pair_collide 0.049, Avenir
Next pair_depth 96, Montserrat pair_depth 70: all inside the limits' margin, flagged only as WARN), 0 FAIL
after the documented design exceptions below.

| Check | warn / fail | IDEAL warn / fail | Worst real value |
|---|---|---|---|
| stem_target (ln) | 0.5 / 0.8 | 0.25 / 0.45 | 0.44 Avenir Next 900; 0.78 at the odd weight 275 |
| h_drift | 75 / 110 | 45 / 70 | 66 Avenir Next 900 (display weights; Gill Sans Ultra 142 is excepted) |
| h_dev | 12 / 20 | 6 / 10 | 57 Avenir 500 (excepted), 50 Palatino Bold (excepted), 43 Futura Bold (excepted) |
| h_spread | 8 / 15 | 4 / 8 | 6 Arial Bold flat cap, rest are the excepted Palatino and Futura Bold |
| h_overshoot | 12 / 20 | 6 / 10 | 10 Montserrat 900 |
| bar_centre | 0.035 / 0.06 | 0.02 / 0.035 | 0.028 Menlo 700 |
| bar_ratio | 0.4 / 0.6 | 0.25 / 0.4 | 0.31 Georgia 700 |
| gap_loss | 1.25 / 1.6 | 0.9 / 1.2 | 1.11 PT Sans 700 |
| rhythm_min (lo) | 0.08 / 0.0 | 0.18 / 0.10 | 0.045 Asap Condensed 900 (excepted), 0.088 Baskerville 700 |
| pair_collide | 0.04 / 0.08 | 0.006 / 0.015 | 0.066 Asap Condensed 900 (excepted), 0.049 Helvetica Neue |
| pair_touch | 0.08 / 0.14 | 0.03 / 0.06 | 0.108 Asap Condensed 900 (excepted) |
| pair_depth | 70 / 110 | 12 / 30 | 96 Avenir Next 900 (Tv), 70 Montserrat 900 |
| kern_ratio | 1.9 / 3.0 | 1.5 / 2.2 | 1.71 Source Sans 700 |
| counter_floor (lo) | 0.3 / 0.15 | | 0.43 Avenir Next 900 |
| vf_static | 3 / 8 | 1.5 / 4 | 0 for SF Pro (a real VF) |

Documented design exceptions (`REF_EXCEPTIONS` in the script; the check still prints, as "exception"):
legacy Avenir Roman p/q descend 24 units deeper than in the other cuts and its 900 is lighter than its
800; Palatino Bold h is 50 units short; Futura Bold w apexes sit 43 units low; Hoefler Text serifs of n/u
overlap by design; Asap Condensed is so tight that l-l reaches 0.05 of a stem and rf, Qj overlap; Gill
Sans weight 1000 is the Ultra Bold display redesign. Everything else a professional family does passes.

Two honest findings from the calibration:

* Bearing-based spacing (`gap_loss`, `rhythm_min`) of professional families spans nearly the full range
  of what a synthesizer produces, so these two cannot separate good from bad on their own. "Squashed"
  weights come mainly from heights and shapes that are off and from kern collisions, which is why those
  checks are tight and spacing is judged on realized pairs.
* The pair metric uses every text pair, not a hand-picked list, because kerning collisions (ST, NO, TU,
  kl in the first complaint) hide in pairs nobody chose.

## The corpus

`make_corpus.py` has about 57 entries so that no tuning serves only one design: grotesque, geometric,
rounded and humanist sans; Didone, old-style, slab and mono; script (Zapfino, Snell, Brush, Chancery,
Bradley); display (Impact, Arial Black, Hoefler Black); decorative (Copperplate, Papyrus, Chalkduster,
Marker Felt, Herculanum, Luminari, Phosphate, Trattatello); icons (Zapf Dingbats, Apple Symbols, Webdings,
Wingdings); Greek and Cyrillic; Arabic, Hebrew, Devanagari, Thai, CJK kana/kanji, Hangul; and procedural
fonts (a 5x7 pixel face, a faceted blackletter, emoji-like shapes). Glyphs are exported on the frame-mode
artboard of [PLACEMENT.md](PLACEMENT.md) (1000 tall, baseline at 800, width = ink width), the same way a
user's folder arrives. `--italic` builds italics too, `--webventures DIR` adds a real customer folder
(copy it first, it is read-only).

## The Rust test

`crates/myfonty-e2e/tests/weight_quality.rs` builds the typefixtures (didone, script, stencil, icons,
Greek/Cyrillic, digits, heavy, light) and a 30-letter blocky sans, runs `weight_quality.py` and prints a
findings table. It is **strict by default**: any FAIL at the professional-tier limits fails the test (WARNs are printed).
`MYFONTY_QUALITY_STRICT=0` only prints the table, for work in progress. It also always asserts that the
harness really produced the key checks (`stem_target`, `h_dev`, `h_spread`, `pair_collide`, `selfx_new`,
`ots`), so the gate cannot go silent. One test documents that a design drawn with overlapping strokes
currently gets only its base weight (planner `MF079`).

| Env | Meaning |
|---|---|
| `MYFONTY_PYTHON` | python with fontTools (and `ots`); the test skips without python unless `MYFONTY_REQUIRE_PYTHON=1` |
| `MYFONTY_REQUIRE_PYTHON=1` | fail instead of skip when python or fontTools is missing |
| `MYFONTY_QUALITY_STRICT=0` | do not assert, only print the findings (default: assert on FAIL; the stencil, icons, digits and script fixtures are exempt from the design-specific checks) |
| `MYFONTY_QUALITY_STROKE=1` | also assert that stroke-built letters get at least three weights (known planner gap `MF079`) |
| `MYFONTY_QUALITY_KEEP=DIR` | keep the generated fixtures, fonts and JSON in DIR |

```sh
MYFONTY_PYTHON=$PWD/venv/bin/python MYFONTY_REQUIRE_PYTHON=1 PATH=$PATH:/opt/homebrew/bin \
  cargo test -p myfonty-e2e --test weight_quality -- --nocapture
```

`hb-shape` (HarfBuzz) must be on the PATH for the pair checks; without it they are skipped with a note.

## CI environment

The `test` job of `.github/workflows/ci.yml` (reused by `release.yml` through `workflow_call`) runs the whole
workspace on Ubuntu, macOS and Windows with `MYFONTY_REQUIRE_PYTHON=1`, so a missing tool fails the job
instead of silently skipping the cross-validation. Every runner therefore installs the same set:

| Tool | Used by | Ubuntu | macOS | Windows |
|---|---|---|---|---|
| python 3.12 | all `MYFONTY_PYTHON` tests | `actions/setup-python` | same | same |
| `fonttools`, `brotli`, `opentype-sanitizer` (module `ots`) | `crossval`, `weights`, `italic`, `install`, `font_types`, `vf_parity`, `kerning_sanity`, `weight_quality`, `myfonty-web` round trip | `pip install -r crates/myfonty-e2e/requirements.txt` into a virtualenv (pinned versions) | same | same |
| `hb-shape` | `weights.rs` (kerning and variable-font parity), pair checks of `weight_quality.py` | `apt-get install libharfbuzz-bin` | `brew install harfbuzz` if not preinstalled | pinned upstream release `harfbuzz-win64-<version>.zip` (SHA-256 checked, added to `PATH`) |
| `unzip` | `package.rs` (optional, skipped when absent) | preinstalled | preinstalled | not installed, the check is skipped |

`hb-view`, headless Chrome and `qlmanage` are only used by the manual `render_weights.py` and are not needed in CI.
To reproduce CI locally: `python3 -m venv venv && venv/bin/pip install -r crates/myfonty-e2e/requirements.txt`, install
HarfBuzz's command line tools, then run the command above. When you bump a pinned Python package or the HarfBuzz
version, change it in `requirements.txt` / the `HB_VERSION` and `HB_SHA256` of the Windows step in `ci.yml` together.
`.gitattributes` forces LF checkouts, because the Windows runner would otherwise check golden files and licence texts out with CRLF and byte/hash comparisons would fail.
`cargo test` runs with `--no-fail-fast` in CI so one failing test binary does not hide the others.

## Reading a finding

`FAIL w=700 h_dev x-height flat: -23` means: in weight 700 the flat x-height letters (x z v w) sit 23 units
lower than the group's own drift. The owner column names where to look: `geometry` is `synth.rs` and its
height pass, `spacing` is `respace.rs`, `kerning` is `kerning.rs`, `planner` is `plan.rs` and `weightcal.rs`,
`VF tables` is the `fvar`/`gvar`/`avar` writer, `sfnt` the table writers. Use `render_weights.py` to see it:
the words and alphabet sheets draw the base weight's guides (baseline, x-height, cap height, ascender)
over every weight, the overlay draws lightest (blue), base (black), heaviest (red) on one origin, and the
pairs sheet draws each pair as translucent shapes so an overlap is darker.
