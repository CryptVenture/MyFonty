//! Kerning output: GPOS `kern` (+ legacy `kern` for TrueType) verified with read-fonts, the
//! validator, and (opt-in, `MYFONTY_PYTHON` = python with fontTools+ots+brotli, `hb-shape` on
//! PATH) fontTools, OTS and HarfBuzz.

use std::collections::BTreeMap;
use std::process::Command;

use kurbo::BezPath;
use myfonty_model::{Font, FontMetrics, FontNames, Glyph, GlyphKind, KernPair, Severity, StyleConfig};
use myfonty_sfnt::{KernLayout, build_otf, build_ttf, kerning_stats, validate};
use read_fonts::{
    FontRef, TableProvider,
    tables::gpos::{PairPos, PositionLookup},
    types::GlyphId,
};

pub const ADVANCE: u16 = 600;

fn square() -> BezPath {
    let mut p = BezPath::new();
    p.move_to((50.0, 0.0));
    p.line_to((50.0, 600.0));
    p.line_to((550.0, 600.0));
    p.line_to((550.0, 0.0));
    p.close_path();
    p
}

/// `.notdef` + A-Z + a-z + a few digits = 60 glyphs, all 600 wide.
pub fn kern_font(pairs: Vec<KernPair>) -> Font {
    let mut glyphs: Vec<Glyph> = Vec::new();
    let names: Vec<(String, char)> = std::iter::once((".notdef".to_string(), '\0'))
        .chain(('A'..='Z').chain('a'..='z').chain('0'..='7').map(|c| (c.to_string(), c)))
        .collect();
    for (name, c) in names {
        glyphs.push(Glyph {
            codepoints: if c == '\0' { vec![] } else { vec![c] },
            name,
            ligature: None,
            feature: None,
            alternate_of: None,
            outline: square(),
            advance: ADVANCE,
            kind: GlyphKind::Imported,
            source: None,
        });
    }
    Font {
        names: FontNames { family: "Kern Test".into(), ..FontNames::default() },
        style: StyleConfig::default(),
        metrics: FontMetrics {
            units_per_em: 1000,
            ascent: 800,
            descent: 200,
            line_gap: 0,
            cap_height: 700,
            x_height: 500,
            underline_position: -100,
            underline_thickness: 50,
        },
        glyphs,
        timestamp: 0,
        kerning: pairs,
        variation: None,
    }
}

fn pair(l: &str, r: &str, v: i16) -> KernPair {
    KernPair { left: l.into(), right: r.into(), value: v }
}

/// Class-structured kerning: left letters in 6 groups, right letters in 6 groups, ~1,500 pairs
/// from 40x40 glyphs (A-Z + a-n left and right).
pub fn structured_pairs() -> Vec<KernPair> {
    let letters: Vec<String> = ('A'..='Z').chain('a'..='n').map(String::from).collect();
    let mut out = Vec::new();
    for (i, l) in letters.iter().enumerate() {
        for (j, r) in letters.iter().enumerate() {
            let v = (((i % 6) * 7 + (j % 6) * 13) % 11) as i16 - 5;
            if v != 0 {
                out.push(pair(l, r, v * 10));
            }
        }
    }
    out
}

fn expected(font: &Font) -> BTreeMap<(String, String), i16> {
    font.kerning.iter().map(|p| ((p.left.clone(), p.right.clone()), p.value)).collect()
}

/// Look a pair up the way a shaper does: first matching subtable of the single lookup.
fn lookup(font: &FontRef, left: u16, right: u16) -> Option<i16> {
    let gpos = font.gpos().unwrap();
    let list = gpos.lookup_list().unwrap();
    let PositionLookup::Pair(l) = list.lookups().get(0).unwrap() else { panic!("not a plain PairPos lookup") };
    for sub in l.subtables().iter() {
        match sub.unwrap() {
            PairPos::Format1(f) => {
                if let Some(i) = f.coverage().unwrap().get(GlyphId::new(left as u32)) {
                    let set = f.pair_sets().get(i as usize).unwrap();
                    for rec in set.pair_value_records().iter() {
                        let rec = rec.unwrap();
                        if rec.second_glyph().to_u16() == right {
                            return rec.value_record1().x_advance();
                        }
                    }
                }
            }
            PairPos::Format2(f) => {
                if f.coverage().unwrap().get(GlyphId::new(left as u32)).is_some() {
                    let c1 = f.class_def1().unwrap().get(GlyphId::new(left as u32)) as usize;
                    let c2 = f.class_def2().unwrap().get(GlyphId::new(right as u32)) as usize;
                    let rows = f.class1_records();
                    let row = rows.get(c1).unwrap();
                    return row.class2_records().get(c2).unwrap().value_record1().x_advance();
                }
            }
            _ => panic!("unexpected format"),
        }
    }
    None
}

fn check_all_pairs(font: &Font, data: &[u8]) {
    let fref = FontRef::new(data).unwrap();
    let want = expected(font);
    let id = |n: &str| font.glyph_by_name(n).unwrap().0;
    let mut checked = 0;
    for l in 0..font.glyphs.len() as u16 {
        for r in 0..font.glyphs.len() as u16 {
            let key = (font.glyphs[l as usize].name.clone(), font.glyphs[r as usize].name.clone());
            let got = lookup(&fref, l, r).unwrap_or(0);
            assert_eq!(got, want.get(&key).copied().unwrap_or(0), "pair {key:?}");
            checked += 1;
        }
    }
    assert_eq!(checked, font.glyphs.len().pow(2));
    assert!(want.keys().all(|(l, r)| id(l) < 255 && id(r) < 255));
}

fn problems(data: &[u8]) -> Vec<String> {
    validate(data)
        .into_iter()
        .filter(|d| d.severity != Severity::Info)
        .map(|d| format!("{} {}", d.code, d.message))
        .collect()
}

fn tags(data: &[u8]) -> Vec<String> {
    let f = FontRef::new(data).unwrap();
    f.table_directory.table_records().iter().map(|r| r.tag().to_string()).collect()
}

#[test]
fn ttf_and_otf_carry_every_pair() {
    let font = kern_font(structured_pairs());
    assert!(font.kerning.len() > 1400, "{}", font.kerning.len());
    for (data, legacy) in [(build_ttf(&font).unwrap(), true), (build_otf(&font).unwrap(), false)] {
        check_all_pairs(&font, &data);
        assert!(problems(&data).is_empty(), "{:?}", problems(&data));
        let t = tags(&data);
        assert!(t.contains(&"GPOS".to_string()));
        assert_eq!(t.contains(&"kern".to_string()), legacy, "{t:?}");
    }
}

#[test]
fn class_compression_ratio_and_stats() {
    let font = kern_font(structured_pairs());
    let ttf = build_ttf(&font).unwrap();
    let plain = build_ttf(&Font { kerning: vec![], ..font.clone() }).unwrap();
    let st = kerning_stats(&font, myfonty_sfnt::Flavor::TrueType).unwrap();
    assert_eq!(st.layout, Some(KernLayout::Classes));
    assert!(st.pairs_used > 1400);
    assert!(st.gpos_bytes < 1_500, "GPOS is {} bytes for {} pairs", st.gpos_bytes, st.pairs_used);
    assert!(st.gpos_bytes * 8 < st.pairs_used * 4, "no useful compression");
    eprintln!(
        "kerning: {} pairs -> GPOS {} B, kern {} B, +{} B file",
        st.pairs_used,
        st.gpos_bytes,
        st.kern_bytes,
        ttf.len() - plain.len()
    );
}

#[test]
fn gsub_and_gpos_coexist_and_max_context_is_right() {
    let mut font = kern_font(vec![pair("A", "V", -80)]);
    let mut lig = font.glyphs[1].clone();
    lig.name = "f_i".into();
    lig.codepoints = vec![];
    lig.ligature = Some(vec!['f', 'i']);
    font.glyphs.push(lig);
    for data in [build_ttf(&font).unwrap(), build_otf(&font).unwrap()] {
        let t = tags(&data);
        assert!(t.contains(&"GSUB".to_string()) && t.contains(&"GPOS".to_string()), "{t:?}");
        let f = FontRef::new(&data).unwrap();
        assert!(f.gsub().is_ok() && f.gpos().is_ok());
        assert_eq!(f.os2().unwrap().us_max_context(), Some(2));
        assert!(problems(&data).is_empty(), "{:?}", problems(&data));
    }
    // Kerning only: still 2. No kerning, no ligature: 1.
    assert_eq!(
        FontRef::new(&build_ttf(&kern_font(vec![pair("A", "V", -80)])).unwrap())
            .unwrap()
            .os2()
            .unwrap()
            .us_max_context(),
        Some(2)
    );
    assert_eq!(FontRef::new(&build_ttf(&kern_font(vec![])).unwrap()).unwrap().os2().unwrap().us_max_context(), Some(1));
}

#[test]
fn unknown_names_are_skipped_and_output_is_deterministic() {
    let mut pairs = vec![pair("A", "V", -80), pair("nope", "V", -10), pair("A", "ghost", -10), pair("T", "o", -60)];
    let font = kern_font(pairs.clone());
    let st = kerning_stats(&font, myfonty_sfnt::Flavor::Cff).unwrap();
    assert_eq!((st.pairs_input, st.pairs_unknown_glyph, st.pairs_used), (4, 2, 2));
    assert_eq!(build_ttf(&font).unwrap(), build_ttf(&font).unwrap());
    assert_eq!(build_otf(&font).unwrap(), build_otf(&font).unwrap());
    pairs.retain(|p| p.left != "nope" && p.right != "ghost");
    // Skipped pairs leave no trace in the bytes.
    assert_eq!(build_ttf(&font).unwrap(), build_ttf(&kern_font(pairs)).unwrap());
}

#[test]
fn corrupted_gpos_is_reported() {
    use myfonty_sfnt::{Flavor, assemble};
    let font = kern_font(vec![pair("A", "V", -80), pair("T", "o", -60)]);
    let data = build_ttf(&font).unwrap();
    let f = FontRef::new(&data).unwrap();
    let mut tables: Vec<([u8; 4], Vec<u8>)> = f
        .table_directory
        .table_records()
        .iter()
        .map(|r| (r.tag().to_be_bytes(), f.table_data(r.tag()).unwrap().as_bytes().to_vec()))
        .collect();
    // Format 1 coverage list: patch the first covered glyph id to 0x7FFF (>= numGlyphs).
    let gpos = tables.iter_mut().find(|t| &t.0 == b"GPOS").unwrap();
    let pos = gpos.1.windows(4).position(|w| w == [0, 1, 0, 2]).expect("coverage format 1, 2 glyphs");
    gpos.1[pos + 4] = 0x7F;
    gpos.1[pos + 5] = 0xFF;
    let bad = assemble(tables.clone(), Flavor::TrueType);
    let p = problems(&bad);
    assert!(p.iter().any(|m| m.starts_with("MF101")), "{p:?}");
    // Unsorted legacy kern pairs.
    let kern = tables.iter_mut().find(|t| &t.0 == b"kern").unwrap();
    kern.1[18..20].copy_from_slice(&[0, 200]);
    let bad = assemble(tables, Flavor::TrueType);
    assert!(problems(&bad).iter().any(|m| m.starts_with("MF10")), "{:?}", problems(&bad));
}

// ---------------------------------------------------------------------------------------------
// fontTools + OTS + HarfBuzz (opt-in)
// ---------------------------------------------------------------------------------------------

fn python() -> Option<String> {
    let py = std::env::var("MYFONTY_PYTHON").ok().filter(|p| !p.is_empty())?;
    let ok = Command::new(&py).args(["-I", "-c", "import fontTools, ots, brotli"]).output().ok()?.status.success();
    ok.then_some(py)
}

/// Run `check_kern.py` against `bytes` saved as `name`.
pub fn external_check(font: &Font, name: &str, bytes: &[u8], expect_kern: bool) {
    let Some(py) = python() else {
        eprintln!("skipping external kerning check: set MYFONTY_PYTHON (fontTools, ots, brotli)");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    let ch = |n: &str| font.glyph_by_name(n).unwrap().1.codepoints[0].to_string();
    let samples: Vec<[String; 4]> = font
        .kerning
        .iter()
        .step_by((font.kerning.len() / 12).max(1))
        .map(|p| [ch(&p.left), ch(&p.right), p.left.clone(), p.right.clone()])
        .collect();
    let json = serde_json_like(font, &samples, expect_kern);
    let exp = dir.path().join("expected.json");
    std::fs::write(&exp, json).unwrap();
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/py/check_kern.py");
    let out = Command::new(&py).arg("-I").arg(script).arg(&path).arg(&exp).output().unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "check_kern.py failed for {name}:\n{text}");
    eprintln!("{}", text.trim());
}

/// Minimal JSON writer (the glyph names here are plain ASCII letters/digits).
fn serde_json_like(font: &Font, samples: &[[String; 4]], expect_kern: bool) -> String {
    let pairs: Vec<String> =
        font.kerning.iter().map(|p| format!("[\"{}\",\"{}\",{}]", p.left, p.right, p.value)).collect();
    let samples: Vec<String> =
        samples.iter().map(|s| format!("[\"{}\",\"{}\",\"{}\",\"{}\"]", s[0], s[1], s[2], s[3])).collect();
    format!(
        "{{\"pairs\":[{}],\"advance\":{ADVANCE},\"expect_kern\":{expect_kern},\"samples\":[{}]}}",
        pairs.join(","),
        samples.join(",")
    )
}

#[test]
fn external_tools_accept_ttf_and_otf() {
    let font = kern_font(structured_pairs());
    external_check(&font, "k.ttf", &build_ttf(&font).unwrap(), true);
    external_check(&font, "k.otf", &build_otf(&font).unwrap(), false);
    // Few exact pairs (format 1 only) as well.
    let small = kern_font(vec![pair("A", "V", -80), pair("T", "o", -60), pair("V", "A", -70)]);
    external_check(&small, "s.ttf", &build_ttf(&small).unwrap(), true);
    external_check(&small, "s.otf", &build_otf(&small).unwrap(), false);
}

#[test]
fn external_tools_accept_more_than_a_thousand_pairs_beyond_legacy_limit() {
    // 60 glyphs: >10,920 pairs is impossible, so exercise the hybrid layout with outliers.
    let mut pairs = structured_pairs();
    pairs.retain(|p| p.left != "Q" && p.left != "R");
    for (i, r) in ["A", "B", "c", "d", "e", "f", "g"].iter().enumerate() {
        pairs.push(pair("Q", r, -(i as i16) - 1));
        pairs.push(pair("R", r, -(2 * i as i16) - 3));
    }
    let font = kern_font(pairs);
    let st = kerning_stats(&font, myfonty_sfnt::Flavor::TrueType).unwrap();
    eprintln!("outlier font: {st:?}");
    assert_ne!(st.layout, Some(KernLayout::Pairs));
    check_all_pairs(&font, &build_ttf(&font).unwrap());
    external_check(&font, "h.ttf", &build_ttf(&font).unwrap(), true);
}

/// Structured body plus glyphs with unique, sparse rows: the layout becomes `Hybrid`.
fn hybrid_pairs() -> Vec<KernPair> {
    let body: Vec<String> = ('A'..='Z').map(String::from).collect();
    let mut out = Vec::new();
    for (i, l) in body.iter().enumerate() {
        for (j, r) in body.iter().enumerate() {
            let v = (((i % 3) * 5 + (j % 3) * 7) % 9) as i16 - 4;
            if v != 0 {
                out.push(pair(l, r, v * 10));
            }
        }
    }
    // Unique sparse rows for a..h, and one right-side outlier column ("0").
    for (k, l) in ('a'..='h').enumerate() {
        for m in 0..3usize {
            out.push(pair(&l.to_string(), &body[(k * 3 + m * 7) % 26], -(7 + (k * 3 + m) as i16)));
        }
    }
    out
}

#[test]
fn hybrid_layout_is_read_back_and_accepted() {
    let font = kern_font(hybrid_pairs());
    let st = kerning_stats(&font, myfonty_sfnt::Flavor::TrueType).unwrap();
    eprintln!("hybrid font: {st:?}");
    assert_eq!(st.layout, Some(KernLayout::Hybrid));
    assert!(st.exact_pairs > 0 && st.right_classes > 1);
    check_all_pairs(&font, &build_ttf(&font).unwrap());
    check_all_pairs(&font, &build_otf(&font).unwrap());
    external_check(&font, "hy.ttf", &build_ttf(&font).unwrap(), true);
    external_check(&font, "hy.otf", &build_otf(&font).unwrap(), false);
}

#[test]
fn extension_lookup_for_large_unstructured_kerning() {
    // 3,000 glyphs, ~36,000 random pairs: > 64 KiB of PairPos, so type 9 Extension is required.
    let mut font = kern_font(vec![]);
    let template = font.glyphs[1].clone();
    for i in 0..3000u32 {
        let mut g = template.clone();
        g.name = format!("x{i}");
        g.codepoints = vec![char::from_u32(0x10_0000 + i).unwrap()];
        font.glyphs.push(g);
    }
    let mut x = 777u32;
    let mut map = BTreeMap::new();
    for l in 0..3000u32 {
        for _ in 0..12 {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            map.insert((l, (x >> 8) % 3000), -(((x >> 22) % 100) as i16) - 1);
        }
    }
    font.kerning = map.iter().map(|((l, r), v)| pair(&format!("x{l}"), &format!("x{r}"), *v)).collect();
    let st = kerning_stats(&font, myfonty_sfnt::Flavor::TrueType).unwrap();
    eprintln!("big font: {st:?}");
    assert!(st.extension && st.legacy_kern_skipped);
    for data in [build_ttf(&font).unwrap(), build_otf(&font).unwrap()] {
        assert!(problems(&data).is_empty(), "{:?}", &problems(&data)[..problems(&data).len().min(3)]);
        assert!(!tags(&data).contains(&"kern".to_string()));
    }
    external_check(&font, "big.ttf", &build_ttf(&font).unwrap(), false);
    external_check(&font, "big.otf", &build_otf(&font).unwrap(), false);
}
