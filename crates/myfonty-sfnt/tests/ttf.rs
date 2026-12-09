//! Integration tests for the TrueType writer, common tables and validator.

mod fixture;

use std::collections::BTreeMap;
use std::process::Command;

use kurbo::{BezPath, ParamCurveNearest, PathEl, Point, Shape};
use myfonty_model::{Font, Severity};
use myfonty_sfnt::{build_ttf, build_ttf_with_tolerance, table_checksum, validate};
use read_fonts::{FontRef, TableProvider, types::GlyphId};
use skrifa::{
    MetadataProvider,
    instance::{LocationRef, Size},
    outline::{DrawSettings, OutlinePen},
};

#[derive(Default)]
struct Pen(BezPath);
impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to((x as f64, y as f64));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to((x as f64, y as f64));
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.quad_to((a as f64, b as f64), (x as f64, y as f64));
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.curve_to((a as f64, b as f64), (c as f64, d as f64), (x as f64, y as f64));
    }
    fn close(&mut self) {
        self.0.close_path();
    }
}

fn read_outline(font: &FontRef, gid: u32) -> BezPath {
    let mut pen = Pen::default();
    if let Some(g) = font.outline_glyphs().get(GlyphId::new(gid)) {
        g.draw(DrawSettings::unhinted(Size::unscaled(), LocationRef::default()), &mut pen).unwrap();
    }
    pen.0
}

/// Dense sample points along every sub-path (vertices and segment midpoints, closing edge included).
fn samples(path: &BezPath) -> Vec<Point> {
    let mut subpaths: Vec<Vec<Point>> = Vec::new();
    kurbo::flatten(path.iter(), 0.05, |el| match el {
        PathEl::MoveTo(p) => subpaths.push(vec![p]),
        PathEl::LineTo(p) => subpaths.last_mut().unwrap().push(p),
        PathEl::ClosePath => {
            let first = subpaths.last().unwrap()[0];
            subpaths.last_mut().unwrap().push(first);
        }
        _ => {}
    });
    let mut dense = Vec::new();
    for pts in subpaths {
        for w in pts.windows(2) {
            dense.push(w[0]);
            dense.push(w[0].midpoint(w[1]));
        }
        dense.extend(pts.last().copied());
    }
    dense
}

fn max_distance(from: &BezPath, to: &BezPath) -> f64 {
    let segs: Vec<_> = to.segments().collect();
    samples(from)
        .iter()
        .map(|p| segs.iter().map(|s| s.nearest(*p, 1e-3).distance_sq).fold(f64::MAX, f64::min).sqrt())
        .fold(0.0, f64::max)
}

fn all_errors(d: &[myfonty_model::Diagnostic]) -> Vec<String> {
    d.iter().map(|d| format!("{:?} {} {}", d.severity, d.code, d.message)).collect()
}

#[test]
fn builds_and_validates_clean() {
    let font = fixture::sample_font();
    let ttf = build_ttf(&font).unwrap();
    let diags = validate(&ttf);
    assert!(diags.is_empty(), "{:#?}", all_errors(&diags));
    let summary = myfonty_sfnt::describe(&ttf).unwrap();
    assert_eq!(summary.severity, Severity::Info);
    assert!(summary.message.contains("14 glyphs"), "{}", summary.message);
}

#[test]
fn output_is_reproducible() {
    let font = fixture::sample_font();
    assert_eq!(build_ttf(&font).unwrap(), build_ttf(&font).unwrap());
    let mut later = font.clone();
    later.timestamp += 1;
    assert_ne!(build_ttf(&font).unwrap(), build_ttf(&later).unwrap());
}

#[test]
fn checksums_are_correct() {
    let ttf = build_ttf(&fixture::sample_font()).unwrap();
    // whole file sums to the magic constant once checkSumAdjustment is in place
    assert_eq!(table_checksum(&ttf), 0xB1B0_AFBA);
    let n = u16::from_be_bytes([ttf[4], ttf[5]]) as usize;
    let mut prev_tag = [0u8; 4];
    for i in 0..n {
        let rec = &ttf[12 + 16 * i..28 + 16 * i];
        let tag: [u8; 4] = rec[..4].try_into().unwrap();
        assert!(tag > prev_tag, "directory sorted");
        prev_tag = tag;
        let sum = u32::from_be_bytes(rec[4..8].try_into().unwrap());
        let off = u32::from_be_bytes(rec[8..12].try_into().unwrap()) as usize;
        let len = u32::from_be_bytes(rec[12..16].try_into().unwrap()) as usize;
        assert_eq!(off % 4, 0);
        let mut data = ttf[off..off + len].to_vec();
        if &tag == b"head" {
            data[8..12].fill(0);
        }
        assert_eq!(table_checksum(&data), sum, "{}", String::from_utf8_lossy(&tag));
    }
}

#[test]
fn outlines_match_input_within_tolerance() {
    let font = fixture::sample_font();
    let ttf = build_ttf(&font).unwrap();
    let parsed = FontRef::new(&ttf).unwrap();
    assert_eq!(parsed.maxp().unwrap().num_glyphs() as usize, font.glyphs.len());
    let hmtx = parsed.hmtx().unwrap();
    for (gid, g) in font.glyphs.iter().enumerate() {
        let out = read_outline(&parsed, gid as u32);
        assert_eq!(hmtx.advance(GlyphId::new(gid as u32)), Some(g.advance), "advance of {}", g.name);
        if g.outline.elements().is_empty() {
            assert!(out.elements().is_empty(), "{} must be empty", g.name);
            continue;
        }
        // 0.5 curve tolerance + <= 0.71 from rounding + flattening slack
        let d1 = max_distance(&g.outline, &out);
        let d2 = max_distance(&out, &g.outline);
        assert!(d1 < 1.3 && d2 < 1.3, "glyph {} deviates by {d1:.3} / {d2:.3}", g.name);
        // control-polygon free sanity: same area within a small relative error
        let (a1, a2) = (g.outline.area().abs(), out.area().abs());
        assert!((a1 - a2).abs() <= a1 * 0.02 + 50.0, "area of {}: {a1} vs {a2}", g.name);
    }
    // no cubics survive
    assert!(!read_outline(&parsed, 6).elements().iter().any(|e| matches!(e, PathEl::CurveTo(..))));
}

#[test]
fn cmap_names_and_style() {
    let font = fixture::sample_font();
    let ttf = build_ttf(&font).unwrap();
    let parsed = FontRef::new(&ttf).unwrap();
    let cm = parsed.charmap();
    assert_eq!(cm.map('A'), Some(GlyphId::new(4)));
    assert_eq!(cm.map('\u{1F600}'), Some(GlyphId::new(11)));
    assert_eq!(cm.map('z'), None);
    let post = parsed.post().unwrap();
    assert_eq!(post.glyph_name(read_fonts::types::GlyphId16::new(9)), Some("f_i"));
    let os2 = parsed.os2().unwrap();
    assert_eq!(os2.us_weight_class(), 400);
    assert_eq!(os2.version(), 4);
    assert_eq!(os2.us_last_char_index(), 0xFFFF);
    assert_eq!(&os2.ach_vend_id().to_be_bytes(), b"TEST");
    // Windows win metrics enclose every glyph
    let head = parsed.head().unwrap();
    assert!(os2.us_win_ascent() as i32 >= head.y_max() as i32);
    assert!(os2.us_win_descent() as i32 >= -(head.y_min() as i32));
}

#[test]
fn overlap_flag_only_on_overlapping_glyph() {
    let font = fixture::sample_font();
    let ttf = build_ttf(&font).unwrap();
    let parsed = FontRef::new(&ttf).unwrap();
    let (loca, glyf) = (parsed.loca(None).unwrap(), parsed.glyf().unwrap());
    for (gid, g) in font.glyphs.iter().enumerate() {
        let flag = match loca.get_glyf(GlyphId::new(gid as u32), &glyf).unwrap() {
            Some(read_fonts::tables::glyf::Glyph::Simple(s)) => s.has_overlapping_contours(),
            _ => false,
        };
        assert_eq!(flag, g.name == "O", "overlap flag of {}", g.name);
    }
}

#[test]
fn empty_glyphs_have_zero_length_loca_entries() {
    let font = fixture::sample_font();
    let ttf = build_ttf(&font).unwrap();
    let parsed = FontRef::new(&ttf).unwrap();
    let loca = parsed.loca(None).unwrap();
    for gid in [1usize, 2, 3] {
        assert_eq!(loca.get_raw(gid), loca.get_raw(gid + 1), "{}", font.glyphs[gid].name);
    }
}

#[test]
fn style_variants_resolve_names() {
    let mut font = fixture::sample_font();
    font.style.weight = 700;
    font.style.italic = true;
    font.style.italic_angle = -12.0;
    font.names.subfamily = String::new();
    let ttf = build_ttf(&font).unwrap();
    assert!(validate(&ttf).is_empty());
    let parsed = FontRef::new(&ttf).unwrap();
    let name = parsed.name().unwrap();
    let get = |id: u16, plat: u16| {
        name.name_record()
            .iter()
            .find(|r| r.platform_id() == plat && r.name_id().to_u16() == id)
            .map(|r| r.string(name.string_data()).unwrap().to_string())
    };
    assert_eq!(get(2, 3).as_deref(), Some("Bold Italic"));
    assert_eq!(get(6, 3).as_deref(), Some("TestFont-BoldItalic"));
    assert_eq!(get(16, 3), None);
    assert_eq!(get(1, 1).as_deref(), Some("Test Font"));
    let os2 = parsed.os2().unwrap();
    assert!(os2.fs_selection().contains(read_fonts::tables::os2::SelectionFlags::BOLD));
    assert!(os2.fs_selection().contains(read_fonts::tables::os2::SelectionFlags::ITALIC));
    assert!(!os2.fs_selection().contains(read_fonts::tables::os2::SelectionFlags::REGULAR));
    assert_eq!(parsed.post().unwrap().italic_angle().to_f64(), -12.0);
    assert_ne!(parsed.hhea().unwrap().caret_slope_run(), 0);

    // Non-RIBBI style gets typographic names and legacy linking.
    font.style.weight = 600;
    font.style.italic = false;
    font.names.subfamily = "Semibold".into();
    let ttf = build_ttf(&font).unwrap();
    assert!(validate(&ttf).is_empty());
    let parsed = FontRef::new(&ttf).unwrap();
    let name = parsed.name().unwrap();
    let get = |id: u16| {
        name.name_record()
            .iter()
            .find(|r| r.platform_id() == 3 && r.name_id().to_u16() == id)
            .map(|r| r.string(name.string_data()).unwrap().to_string())
    };
    assert_eq!(get(1).as_deref(), Some("Test Font Semibold"));
    assert_eq!(get(2).as_deref(), Some("Regular"));
    assert_eq!(get(16).as_deref(), Some("Test Font"));
    assert_eq!(get(17).as_deref(), Some("Semibold"));
    assert_eq!(get(4).as_deref(), Some("Test Font Semibold"));
    assert_eq!(parsed.os2().unwrap().us_weight_class(), 600);
}

#[test]
fn rejects_bad_input_without_panicking() {
    let mut font = fixture::sample_font();
    font.glyphs[4].outline = fixture::square(0.0, 0.0, 1e9, 10.0, true);
    assert!(build_ttf(&font).is_err());
    let mut font = fixture::sample_font();
    font.glyphs.clear();
    assert!(build_ttf(&font).is_err());
    let mut font = fixture::sample_font();
    font.metrics.units_per_em = 0;
    assert!(build_ttf(&font).is_err());
    // zero-ink font still builds and validates
    let mut font = fixture::sample_font();
    for g in &mut font.glyphs {
        g.outline = BezPath::new();
    }
    let ttf = build_ttf(&font).unwrap();
    assert!(validate(&ttf).is_empty(), "{:#?}", all_errors(&validate(&ttf)));
}

#[test]
fn tolerance_changes_point_count() {
    let font = fixture::sample_font();
    let loose = build_ttf_with_tolerance(&font, 5.0).unwrap();
    let tight = build_ttf_with_tolerance(&font, 0.05).unwrap();
    assert!(loose.len() < tight.len());
    assert!(validate(&loose).iter().all(|d| d.severity != Severity::Error));
    // invalid tolerance falls back to the default
    assert_eq!(build_ttf_with_tolerance(&font, f64::NAN).unwrap(), build_ttf(&font).unwrap());
}

#[test]
fn validator_detects_corruption() {
    let ttf = build_ttf(&fixture::sample_font()).unwrap();
    assert!(validate(&[]).iter().any(|d| d.code == "MF091"));
    assert!(validate(b"not a font at all").iter().any(|d| d.code == "MF091"));
    // flip a byte inside the last table => checksum failure
    let mut bad = ttf.clone();
    let last = bad.len() - 5;
    bad[last] ^= 0xFF;
    assert!(validate(&bad).iter().any(|d| d.code == "MF093" && d.severity == Severity::Error));
    // truncated file
    let cut = &ttf[..ttf.len() / 2];
    assert!(validate(cut).iter().any(|d| d.severity == Severity::Error));
    // never panics on arbitrary truncations
    for n in (0..ttf.len()).step_by(7) {
        let _ = validate(&ttf[..n]);
    }
    // missing required table: rename `gasp`... instead drop `glyf` by tag edit
    let mut renamed = ttf.clone();
    let n = u16::from_be_bytes([renamed[4], renamed[5]]) as usize;
    for i in 0..n {
        if &renamed[12 + 16 * i..16 + 16 * i] == b"glyf" {
            renamed[12 + 16 * i..16 + 16 * i].copy_from_slice(b"glyg");
        }
    }
    assert!(validate(&renamed).iter().any(|d| d.code == "MF092"));
}

fn have_fonttools() -> bool {
    Command::new("python3")
        .current_dir(std::env::temp_dir())
        .args(["-c", "import fontTools"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

const PY_CHECK: &str = r#"
import sys, io, logging
from fontTools.ttLib import TTFont
logging.basicConfig(level=logging.WARNING)
path = sys.argv[1]
f = TTFont(path)
f.getGlyphOrder()
for t in f.keys():
    if t != 'GlyphOrder':
        f[t]
buf = io.BytesIO()
f.save(buf)            # recompiles and recalculates head/hhea/maxp bounds
g = TTFont(io.BytesIO(buf.getvalue()))
for tab, keys in ({} if 'glyf' not in f else {
    'head': ['xMin', 'yMin', 'xMax', 'yMax', 'unitsPerEm', 'indexToLocFormat'],
    'hhea': ['advanceWidthMax', 'minLeftSideBearing', 'minRightSideBearing', 'xMaxExtent', 'numberOfHMetrics'],
    'maxp': ['numGlyphs', 'maxPoints', 'maxContours'],
}).items():
    for k in keys:
        a, b = getattr(f[tab], k), getattr(g[tab], k)
        assert a == b, f"{tab}.{k}: written {a}, fontTools recomputes {b}"
assert f['cmap'].getBestCmap()[0x41]
print("OK")
"#;

fn run_python_checks(bytes: &[u8], stem: &str) {
    if !have_fonttools() {
        eprintln!("fontTools not available; skipping");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(stem);
    std::fs::write(&file, bytes).unwrap();

    // 1. ttx must dump the whole font with no warnings or errors.
    let out = Command::new("python3")
        .current_dir(dir.path())
        .args(["-m", "fontTools.ttx", "-o"])
        .arg(dir.path().join("out.ttx"))
        .arg(&file)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "ttx failed: {stderr}");
    assert!(!stderr.to_lowercase().contains("warn") && !stderr.to_lowercase().contains("error"), "ttx noise: {stderr}");

    // 2. Recompiling in fontTools reproduces our bounds and maxima (TrueType only checks maxp).
    let out = Command::new("python3").current_dir(dir.path()).arg("-c").arg(PY_CHECK).arg(&file).output().unwrap();
    assert!(
        out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "OK",
        "fontTools check failed:\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn fonttools_accepts_the_ttf() {
    let ttf = build_ttf(&fixture::sample_font()).unwrap();
    run_python_checks(&ttf, "sample.ttf");
}

#[test]
fn fonttools_accepts_styled_ttf() {
    let mut font = fixture::sample_font();
    font.style.weight = 300;
    font.names.subfamily = "Light Italic".into();
    font.style.italic = true;
    font.style.italic_angle = -9.5;
    font.names.version = "Version 2.5".into();
    font.names.copyright = "Copyright © 2026 Müller".into(); // non-ASCII, MacRoman-representable
    font.names.license_url = "https://example.com/日本".into(); // not MacRoman
    let ttf = build_ttf(&font).unwrap();
    assert!(validate(&ttf).is_empty(), "{:#?}", all_errors(&validate(&ttf)));
    run_python_checks(&ttf, "styled.ttf");
}

#[test]
fn many_glyphs_use_long_loca_and_stay_valid() {
    // 1,500 glyphs with curves force > 128 KiB of glyf data => long loca.
    let mut font: Font = fixture::sample_font();
    let template = font.glyphs[6].clone(); // the ring "o"
    for i in 0..1500u32 {
        let mut g = template.clone();
        g.name = format!("g{i}");
        g.codepoints = vec![char::from_u32(0xE000 + i).unwrap()];
        font.glyphs.push(g);
    }
    let ttf = build_ttf(&font).unwrap();
    let parsed = FontRef::new(&ttf).unwrap();
    assert_eq!(parsed.head().unwrap().index_to_loc_format(), 1);
    let diags = validate(&ttf);
    assert!(diags.is_empty(), "{:#?}", all_errors(&diags));
    let mut counts: BTreeMap<u16, usize> = BTreeMap::new();
    for r in parsed.name().unwrap().name_record() {
        *counts.entry(r.name_id().to_u16()).or_default() += 1;
    }
    assert_eq!(counts[&1], 2);
    run_python_checks(&ttf, "big.ttf");
}

const PY_GSUB: &str = r#"
import sys
from fontTools.ttLib import TTFont
g = TTFont(sys.argv[1])['GSUB'].table
out = []
for fr in g.FeatureList.FeatureRecord:
    for li in fr.Feature.LookupListIndex:
        lk = g.LookupList.Lookup[li]
        for st in lk.SubTable:
            if lk.LookupType == 4:
                for first, ligs in st.ligatures.items():
                    out.append(f"{fr.FeatureTag}:{first}=" + ",".join(l.LigGlyph for l in ligs))
            elif lk.LookupType == 3:
                for k, v in st.alternates.items():
                    out.append(f"{fr.FeatureTag}:{k}=" + ",".join(v))
            elif lk.LookupType == 1:
                for k, v in st.mapping.items():
                    out.append(f"{fr.FeatureTag}:{k}={v}")
print(";".join(sorted(out)))
"#;

#[test]
fn gsub_ligature_order_and_alternates() {
    use myfonty_model::{Glyph, GlyphKind};
    let mut font = fixture::sample_font();
    let mk = |name: &str, comps: Option<Vec<char>>, feat: Option<(&str, &str)>| Glyph {
        name: name.into(),
        codepoints: vec![],
        ligature: comps,
        feature: feat.map(|f| f.0.to_string()),
        alternate_of: feat.map(|f| f.1.to_string()),
        outline: fixture::square(0.0, 0.0, 300.0, 300.0, true),
        advance: 400,
        kind: GlyphKind::Imported,
        source: None,
    };
    font.glyphs.push(mk("f_f", Some(vec!['f', 'f']), None));
    font.glyphs.push(mk("f_f_i", Some(vec!['f', 'f', 'i']), None));
    font.glyphs.push(mk("f_x_unmapped", Some(vec!['f', '\u{2603}']), None));
    font.glyphs.push(mk("B.alt1", None, Some(("salt", "B"))));
    font.glyphs.push(mk("B.alt2", None, Some(("salt", "B"))));
    font.glyphs.push(mk("o.sc", None, Some(("smcp", "o"))));
    font.glyphs.push(mk("bad.feat", None, Some(("toolong", "o"))));
    let ttf = build_ttf(&font).unwrap();
    assert!(validate(&ttf).is_empty(), "{:#?}", all_errors(&validate(&ttf)));
    // longest ligature first (usMaxContext = 3)
    assert_eq!(FontRef::new(&ttf).unwrap().os2().unwrap().us_max_context(), Some(3));
    if !have_fonttools() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("gsub.ttf");
    std::fs::write(&file, &ttf).unwrap();
    let out = Command::new("python3").current_dir(dir.path()).arg("-c").arg(PY_GSUB).arg(&file).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "liga:f=f_f_i,f_f,f_i;salt:B=B.alt1,B.alt2;smcp:o=o.sc;ss01:A=A.ss01"
    );
}

#[test]
fn no_gsub_without_features() {
    let mut font = fixture::sample_font();
    font.glyphs.retain(|g| g.ligature.is_none() && g.feature.is_none());
    let ttf = build_ttf(&font).unwrap();
    assert!(FontRef::new(&ttf).unwrap().table_data(read_fonts::types::Tag::new(b"GSUB")).is_none());
}

#[test]
fn otf_passes_the_same_validation() {
    let font = fixture::sample_font();
    let otf = myfonty_sfnt::build_otf(&font).unwrap();
    let diags = validate(&otf);
    assert!(diags.is_empty(), "{:#?}", all_errors(&diags));
    assert_eq!(&otf[..4], b"OTTO");
    run_python_checks(&otf, "sample.otf");
}

/// Regression: rounding a curve's control points can move its extremum outside the box computed
/// from the raw outline. A single-glyph font made that visible (head box == that glyph's box).
#[test]
fn single_glyph_font_with_rounding_sensitive_curve_validates() {
    use myfonty_model::{Glyph, GlyphKind};
    let mut font = fixture::sample_font();
    let mut p = BezPath::new();
    p.move_to((0.0, 0.0));
    p.curve_to((0.0, -266.51), (300.4, -266.51), (300.4, 0.0));
    p.curve_to((300.4, 266.51), (0.0, 266.51), (0.0, 0.0));
    p.close_path();
    font.glyphs.truncate(1);
    font.glyphs[0].outline = BezPath::new();
    font.glyphs.push(Glyph {
        name: "A".into(),
        codepoints: vec!['A'],
        ligature: None,
        feature: None,
        alternate_of: None,
        outline: p,
        advance: 500,
        kind: GlyphKind::Imported,
        source: None,
    });
    for (label, bytes) in [("ttf", build_ttf(&font).unwrap()), ("otf", myfonty_sfnt::build_otf(&font).unwrap())] {
        let diags = validate(&bytes);
        assert!(diags.is_empty(), "{label}: {:#?}", all_errors(&diags));
    }
    let otf = myfonty_sfnt::build_otf(&font).unwrap();
    let head = FontRef::new(&otf).unwrap().head().unwrap();
    assert!(head.y_min() <= -200 && head.y_max() >= 200);
}

#[test]
fn glyph_records_are_four_byte_aligned() {
    let ttf = build_ttf(&fixture::sample_font()).unwrap();
    let parsed = FontRef::new(&ttf).unwrap();
    let loca = parsed.loca(None).unwrap();
    for gid in 0..=14usize {
        assert_eq!(loca.get_raw(gid).unwrap() % 4, 0, "loca[{gid}]");
    }
    assert_eq!(parsed.glyf().unwrap().offset_data().len() % 4, 0);
}

/// MF147-MF149: the italic bits, the style name and the caret slope must tell the same story.
#[test]
fn italic_consistency_is_checked() {
    let codes = |bytes: &[u8]| -> Vec<String> { validate(bytes).into_iter().map(|d| d.code).collect() };
    let mut font = fixture::sample_font();
    font.style.italic = true;
    font.style.italic_angle = -12.0;
    font.names.subfamily = "Italic".into();
    let good = build_ttf(&font).unwrap();
    assert!(!codes(&good).iter().any(|c| matches!(c.as_str(), "MF147" | "MF148" | "MF149")), "{:?}", validate(&good));

    // table directory: find a table and patch a big-endian u16 inside it
    let patch = |bytes: &[u8], tag: &[u8; 4], offset: usize, f: &dyn Fn(u16) -> u16| -> Vec<u8> {
        let mut b = bytes.to_vec();
        let n = u16::from_be_bytes([b[4], b[5]]) as usize;
        for i in 0..n {
            let e = 12 + i * 16;
            if &b[e..e + 4] == tag {
                let off = u32::from_be_bytes([b[e + 8], b[e + 9], b[e + 10], b[e + 11]]) as usize + offset;
                let v = f(u16::from_be_bytes([b[off], b[off + 1]]));
                b[off..off + 2].copy_from_slice(&v.to_be_bytes());
                return b;
            }
        }
        panic!("no {tag:?}");
    };
    // OS/2.fsSelection (offset 62): clear the italic bit while head.macStyle keeps it
    let bad = patch(&good, b"OS/2", 62, &|v| v & !1);
    assert!(codes(&bad).contains(&"MF147".to_string()), "{:?}", validate(&bad));
    // ... and ITALIC together with REGULAR (bit 6)
    let bad = patch(&good, b"OS/2", 62, &|v| v | 64);
    assert!(codes(&bad).contains(&"MF148".to_string()), "{:?}", validate(&bad));
    // hhea.caretSlopeRun (offset 20): a caret that does not lean the way the angle does
    let bad = patch(&good, b"hhea", 20, &|_| 0);
    assert!(codes(&bad).contains(&"MF149".to_string()), "{:?}", validate(&bad));
}
