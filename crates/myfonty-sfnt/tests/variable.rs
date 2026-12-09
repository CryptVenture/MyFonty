//! Variable TrueType output (`build_variable_ttf`): structure, interpolation at and between master
//! locations (read back with skrifa / read-fonts), kerning variation through the GDEF
//! `ItemVariationStore`, the validator, and (opt-in via `MYFONTY_PYTHON`) fontTools' instancer,
//! OTS and HarfBuzz.

use std::collections::BTreeMap;
use std::process::Command;

use kurbo::{BezPath, PathEl, Point};
use myfonty_model::{
    Axis, Font, FontMetrics, FontNames, Glyph, GlyphKind, Instance, KernPair, Master, MasterGlyph, Severity,
    StyleConfig, Variation,
};
use myfonty_sfnt::{
    QuadMasters, build_otf, build_ttf, build_ttf_instance, build_variable_ttf, build_variable_ttf_with_quads,
    compatible_master_points, validate,
};
use read_fonts::{
    FontRef, TableProvider,
    tables::{
        gpos::{ExtensionSubtable, PairPos, PositionLookup},
        layout::DeviceOrVariationIndex,
        variations::DeltaSetIndex,
    },
    types::{F2Dot14, GlyphId},
};
use skrifa::{
    MetadataProvider,
    instance::Size,
    metrics::GlyphMetrics,
    outline::{DrawSettings, OutlinePen},
};

// ---------------------------------------------------------------------------------------------
// Fixture: a small family drawn procedurally at any weight
// ---------------------------------------------------------------------------------------------

fn rect(x0: f64, y0: f64, x1: f64, y1: f64, cw: bool) -> BezPath {
    let mut p = BezPath::new();
    p.move_to((x0, y0));
    if cw {
        p.line_to((x0, y1));
        p.line_to((x1, y1));
        p.line_to((x1, y0));
    } else {
        p.line_to((x1, y0));
        p.line_to((x1, y1));
        p.line_to((x0, y1));
    }
    p.close_path();
    p
}

/// Four cubic arcs, clockwise (so the same structure at every radius).
fn circle(cx: f64, cy: f64, r: f64, cw: bool) -> BezPath {
    let k = 0.552_284_749_8 * r;
    let mut p = BezPath::new();
    if cw {
        p.move_to((cx - r, cy));
        p.curve_to((cx - r, cy + k), (cx - k, cy + r), (cx, cy + r));
        p.curve_to((cx + k, cy + r), (cx + r, cy + k), (cx + r, cy));
        p.curve_to((cx + r, cy - k), (cx + k, cy - r), (cx, cy - r));
        p.curve_to((cx - k, cy - r), (cx - r, cy - k), (cx - r, cy));
    } else {
        p.move_to((cx - r, cy));
        p.curve_to((cx - r, cy - k), (cx - k, cy - r), (cx, cy - r));
        p.curve_to((cx + k, cy - r), (cx + r, cy - k), (cx + r, cy));
        p.curve_to((cx + r, cy + k), (cx + k, cy + r), (cx, cy + r));
        p.curve_to((cx - k, cy + r), (cx - r, cy + k), (cx - r, cy));
    }
    p.close_path();
    p
}

fn stem(w: f64) -> f64 {
    30.0 + 0.12 * w
}

struct Drawn {
    name: String,
    cps: Vec<char>,
    outline: BezPath,
    advance: u16,
}

const LETTERS: usize = 40;

fn letter_name(i: usize) -> String {
    format!("L{i:02}")
}
fn letter_char(i: usize) -> char {
    char::from_u32(0xE000 + i as u32).unwrap()
}

/// Every glyph at weight `w`. The point structure never depends on `w`.
fn draw(w: f64) -> Vec<Drawn> {
    let s = stem(w);
    let d = |name: &str, c: &[char], outline: BezPath, advance: f64| Drawn {
        name: name.into(),
        cps: c.to_vec(),
        outline,
        advance: advance.round() as u16,
    };
    let mut v = Vec::new();
    let mut notdef = rect(50.0, 0.0, 450.0, 700.0, true);
    notdef.extend(rect(100.0, 50.0, 400.0, 650.0, false));
    v.push(d(".notdef", &[], notdef, 500.0));
    // zero contours, advance varies a little
    v.push(d("space", &[' '], BezPath::new(), 250.0 + 0.02 * w));

    // A: triangle with a triangular hole (lines only)
    let mut a = BezPath::new();
    a.move_to((20.0, 0.0));
    a.line_to((300.0, 700.0));
    a.line_to((580.0, 0.0));
    a.close_path();
    a.move_to((160.0 + 0.5 * s, 60.0));
    a.line_to((440.0 - 0.5 * s, 60.0));
    a.line_to((300.0, 480.0 - 0.5 * s));
    a.close_path();
    v.push(d("A", &['A'], a, 600.0 + 0.5 * s));

    // B: D shape, lines + one cubic, with a counter
    let mut b = BezPath::new();
    b.move_to((80.0, 0.0));
    b.line_to((80.0, 700.0));
    b.line_to((230.0, 700.0));
    b.curve_to((230.0 + 200.0 + s, 700.0), (230.0 + 200.0 + s, 0.0), (230.0, 0.0));
    b.close_path();
    b.move_to((80.0 + s, 100.0));
    b.line_to((230.0, 100.0));
    b.curve_to((230.0 + 60.0 + 0.2 * s, 100.0), (230.0 + 60.0 + 0.2 * s, 600.0), (230.0, 600.0));
    b.line_to((80.0 + s, 600.0));
    b.close_path();
    v.push(d("B", &['B'], b, 560.0 + 1.2 * s));

    // o: ring of cubic circles
    let mut o = circle(300.0, 250.0, 250.0 + 0.1 * s, true);
    o.extend(circle(300.0, 250.0, 250.0 - s, false));
    v.push(d("o", &['o'], o, 600.0 + 0.4 * s));

    v.push(d("I", &['I'], rect(80.0, 0.0, 80.0 + s, 700.0, true), 160.0 + s * 1.5));
    // H: three overlapping rects
    let mut h = rect(60.0, 0.0, 60.0 + s, 700.0, true);
    h.extend(rect(340.0 - s, 0.0, 340.0, 700.0, true));
    h.extend(rect(60.0, 300.0, 340.0, 300.0 + s * 0.6, true));
    v.push(d("H", &['H'], h, 400.0 + s));
    // period: identical in every master
    v.push(d("period", &['.'], rect(60.0, 0.0, 160.0, 100.0, true), 260.0));
    // i: identical outline, advance still varies
    v.push(d("i", &['i'], rect(80.0, 0.0, 200.0, 520.0, true), 280.0 + 0.04 * w));
    for (name, c) in [("V", 'V'), ("T", 'T'), ("W", 'W'), ("Y", 'Y')] {
        v.push(d(name, &[c], rect(40.0, 0.0, 520.0 + 0.05 * w, 700.0 - s * 0.1, true), 560.0 + 0.05 * w));
    }
    for i in 0..LETTERS {
        let adv = 500.0 + (i % 5) as f64 * 20.0 + 0.1 * w;
        v.push(d(&letter_name(i), &[letter_char(i)], rect(40.0, 0.0, adv - 40.0, 600.0 + i as f64, true), adv));
    }
    v
}

fn pair(l: &str, r: &str, v: i16) -> KernPair {
    KernPair { left: l.into(), right: r.into(), value: v }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kern {
    None,
    /// a pure class-structured matrix over the letters, values scaling with the weight
    Structured,
    /// the same plus an outlier row, special pairs and pairs present in only some masters
    Classes,
    /// a handful of pairs
    Few,
}

/// Kerning at weight `w` (what the master at that weight carries).
fn kerning(kind: Kern, w: f64) -> Vec<KernPair> {
    match kind {
        Kern::None => vec![],
        Kern::Few => {
            let mut v = vec![pair("A", "V", (-60.0 - 0.05 * w).round() as i16), pair("T", "o", -40)];
            if w >= 700.0 {
                v.push(pair("V", "A", -25)); // only in the heavy masters
            }
            v
        }
        Kern::Structured => {
            let mut v = Vec::new();
            for i in 0..LETTERS {
                for j in 0..LETTERS {
                    let base = (((i % 5) * 7 + (j % 5) * 13) % 11) as f64 - 5.0;
                    let val = (base * 10.0 * (0.4 + w / 700.0)).round() as i16;
                    if val != 0 {
                        v.push(pair(&letter_name(i), &letter_name(j), val));
                    }
                }
            }
            v
        }
        Kern::Classes => {
            let mut v = Vec::new();
            for i in 0..LETTERS {
                for j in 0..LETTERS {
                    let base = (((i % 5) * 7 + (j % 5) * 13) % 11) as f64 - 5.0;
                    let mut val = (base * 10.0 * (0.4 + w / 700.0)).round() as i16;
                    // an outlier row with its own values
                    if i == 7 {
                        val = ((j as f64 - 20.0) * (1.0 + w / 900.0)).round() as i16;
                    }
                    if val != 0 {
                        v.push(pair(&letter_name(i), &letter_name(j), val));
                    }
                }
            }
            v.push(pair("A", "V", (-70.0 - 0.05 * w).round() as i16));
            v.push(pair("T", "o", -30)); // identical in every master: no device table
            if w >= 800.0 {
                v.push(pair("V", "A", -25));
            }
            if w <= 300.0 {
                v.push(pair("W", "o", 15));
            }
            v
        }
    }
}

fn base_font(w: f64, kind: Kern) -> Font {
    let glyphs: Vec<Glyph> = draw(w)
        .into_iter()
        .map(|d| Glyph {
            name: d.name,
            codepoints: d.cps,
            ligature: None,
            feature: None,
            alternate_of: None,
            outline: d.outline,
            advance: d.advance,
            kind: GlyphKind::Imported,
            source: None,
        })
        .collect();
    Font {
        names: FontNames { family: "Var Test".into(), vendor_id: "TEST".into(), ..FontNames::default() },
        style: StyleConfig { weight: w as u16, ..StyleConfig::default() },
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
        timestamp: 1_700_000_000,
        kerning: kerning(kind, w),
        variation: None,
    }
}

/// A variable font with the default master at `default` and extra masters at `others`.
fn var_font(default: f64, others: &[f64], kind: Kern, instances: &[(&str, f32)]) -> Font {
    let mut font = base_font(default, kind);
    font.names.subfamily = if default == 400.0 { "Regular".into() } else { format!("W{default}") };
    let mut masters: Vec<Master> = others
        .iter()
        .map(|&w| {
            let drawn = draw(w);
            Master {
                name: format!("W{w}"),
                location: w as f32,
                glyphs: drawn.into_iter().map(|d| MasterGlyph { outline: d.outline, advance: d.advance }).collect(),
                kerning: kerning(kind, w),
                synthetic: false,
            }
        })
        .collect();
    masters.sort_by(|a, b| a.location.total_cmp(&b.location));
    let all = others.iter().copied().chain([default]);
    let min = all.clone().fold(f64::MAX, f64::min) as f32;
    let max = all.fold(f64::MIN, f64::max) as f32;
    font.variation = Some(Variation {
        axes: vec![Axis { tag: "wght".into(), name: "Weight".into(), min, default: default as f32, max }],
        masters,
        instances: instances.iter().map(|(n, w)| Instance { name: n.to_string(), weight: *w }).collect(),
        stat_ital: false,
        tuning: Default::default(),
    });
    font
}

fn three_master() -> Font {
    var_font(
        400.0,
        &[300.0, 900.0],
        Kern::Classes,
        &[("Light", 300.0), ("Regular", 400.0), ("Medium", 500.0), ("Black", 900.0)],
    )
}

// ---------------------------------------------------------------------------------------------
// Reading back
// ---------------------------------------------------------------------------------------------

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

fn outline_at(font: &FontRef, gid: u32, wght: f32) -> BezPath {
    let loc = font.axes().location([("wght", wght)]);
    let mut pen = Pen::default();
    if let Some(g) = font.outline_glyphs().get(GlyphId::new(gid)) {
        g.draw(DrawSettings::unhinted(Size::unscaled(), &loc), &mut pen).unwrap();
    }
    pen.0
}

fn advance_at(font: &FontRef, gid: u32, wght: f32) -> f32 {
    let loc = font.axes().location([("wght", wght)]);
    GlyphMetrics::new(font, Size::unscaled(), &loc).advance_width(GlyphId::new(gid)).unwrap_or(0.0)
}

fn dense(path: &BezPath) -> Vec<Point> {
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
    let mut out = Vec::new();
    for pts in subpaths {
        for w in pts.windows(2) {
            out.push(w[0]);
            out.push(w[0].midpoint(w[1]));
        }
        out.extend(pts.last().copied());
    }
    out
}

/// Largest distance from a sample of `a` to the closest point of `b`.
fn max_distance(a: &BezPath, b: &BezPath) -> f64 {
    use kurbo::ParamCurveNearest;
    let segs: Vec<_> = b.segments().collect();
    if segs.is_empty() {
        return if a.elements().is_empty() { 0.0 } else { f64::MAX };
    }
    dense(a)
        .iter()
        .map(|p| segs.iter().map(|s| s.nearest(*p, 1e-3).distance_sq).fold(f64::MAX, f64::min).sqrt())
        .fold(0.0, f64::max)
}

/// Linear interpolation of two outlines with the same structure.
fn lerp_path(a: &BezPath, b: &BezPath, t: f64) -> BezPath {
    let mix = |p: Point, q: Point| p.lerp(q, t);
    let mut out = BezPath::new();
    for (x, y) in a.elements().iter().zip(b.elements()) {
        out.push(match (x, y) {
            (PathEl::MoveTo(p), PathEl::MoveTo(q)) => PathEl::MoveTo(mix(*p, *q)),
            (PathEl::LineTo(p), PathEl::LineTo(q)) => PathEl::LineTo(mix(*p, *q)),
            (PathEl::QuadTo(p1, p), PathEl::QuadTo(q1, q)) => PathEl::QuadTo(mix(*p1, *q1), mix(*p, *q)),
            (PathEl::CurveTo(p1, p2, p), PathEl::CurveTo(q1, q2, q)) => {
                PathEl::CurveTo(mix(*p1, *q1), mix(*p2, *q2), mix(*p, *q))
            }
            (PathEl::ClosePath, PathEl::ClosePath) => PathEl::ClosePath,
            _ => panic!("outlines do not share a structure"),
        });
    }
    out
}

/// Kerning of `(left, right)` at the normalised `coords`, found like a shaper does (first matching
/// subtable of the `kern` lookup, deltas through the GDEF store).
fn kern_at(font: &FontRef, left: u16, right: u16, coords: &[F2Dot14]) -> f64 {
    let Ok(gpos) = font.gpos() else { return 0.0 };
    let list = gpos.lookup_list().unwrap();
    let store = font.gdef().ok().and_then(|g| g.item_var_store()).and_then(Result::ok);
    let value = |rec: read_fonts::tables::gpos::ValueRecord| -> f64 {
        let base = f64::from(rec.x_advance().unwrap_or(0));
        let delta = match rec.x_advance_device() {
            Some(Ok(DeviceOrVariationIndex::VariationIndex(vi))) => {
                let idx = DeltaSetIndex { outer: vi.delta_set_outer_index(), inner: vi.delta_set_inner_index() };
                store.as_ref().expect("GDEF store").compute_delta(idx, coords).unwrap().to_f64()
            }
            Some(other) => panic!("unexpected device {:?}", other.is_ok()),
            None => 0.0,
        };
        base + delta
    };
    let mut subs: Vec<PairPos> = Vec::new();
    match list.lookups().get(0).unwrap() {
        PositionLookup::Pair(l) => subs.extend(l.subtables().iter().map(Result::unwrap)),
        PositionLookup::Extension(l) => {
            for s in l.subtables().iter() {
                match s.unwrap() {
                    ExtensionSubtable::Pair(e) => subs.push(e.extension().unwrap()),
                    _ => panic!("non-pair extension"),
                }
            }
        }
        _ => panic!("unexpected lookup type"),
    }
    for sub in subs {
        match sub {
            PairPos::Format1(f) => {
                if let Some(i) = f.coverage().unwrap().get(GlyphId::new(left as u32)) {
                    let set = f.pair_sets().get(i as usize).unwrap();
                    for rec in set.pair_value_records().iter() {
                        let rec = rec.unwrap();
                        if rec.second_glyph().to_u16() == right {
                            return value(*rec.value_record1());
                        }
                    }
                }
            }
            PairPos::Format2(f) => {
                if f.coverage().unwrap().get(GlyphId::new(left as u32)).is_some() {
                    let c1 = f.class_def1().unwrap().get(GlyphId::new(left as u32)) as usize;
                    let c2 = f.class_def2().unwrap().get(GlyphId::new(right as u32)) as usize;
                    let row = f.class1_records().get(c1).unwrap();
                    return value(*row.class2_records().get(c2).unwrap().value_record1());
                }
            }
            _ => panic!("unexpected PairPos format"),
        }
    }
    0.0
}

fn coords_at(font: &FontRef, wght: f32) -> Vec<F2Dot14> {
    font.axes().location([("wght", wght)]).coords().to_vec()
}

fn problems(data: &[u8]) -> Vec<String> {
    validate(data)
        .into_iter()
        .filter(|d| d.severity != Severity::Info)
        .map(|d| format!("{} {}", d.code, d.message))
        .collect()
}

/// Weights of every master of `font`, default first then by location.
fn master_weights(font: &Font) -> Vec<f64> {
    let var = font.variation.as_ref().unwrap();
    std::iter::once(var.axes[0].default as f64).chain(var.masters.iter().map(|m| m.location as f64)).collect()
}

/// Outline and advance of glyph `gid` in the master at weight `w`.
fn master_glyph(font: &Font, w: f64, gid: usize) -> (BezPath, u16) {
    let var = font.variation.as_ref().unwrap();
    if w == var.axes[0].default as f64 {
        return (font.glyphs[gid].outline.clone(), font.glyphs[gid].advance);
    }
    let m = var.masters.iter().find(|m| m.location as f64 == w).unwrap();
    (m.glyphs[gid].outline.clone(), m.glyphs[gid].advance)
}

fn master_kerning(font: &Font, w: f64) -> BTreeMap<(String, String), i16> {
    let var = font.variation.as_ref().unwrap();
    let src = if w == var.axes[0].default as f64 {
        &font.kerning
    } else {
        &var.masters.iter().find(|m| m.location as f64 == w).unwrap().kerning
    };
    src.iter().map(|p| ((p.left.clone(), p.right.clone()), p.value)).collect()
}

/// Check outlines/advances at every master and an intermediate weight, kerning everywhere.
fn check_font(font: &Font, data: &[u8]) {
    let f = FontRef::new(data).expect("parses");
    let weights = master_weights(font);
    let mut sorted = weights.clone();
    sorted.sort_by(f64::total_cmp);

    // tables the contract promises
    let has_kern = !font.kerning.is_empty();
    assert_eq!(f.table_data(read_fonts::types::Tag::new(b"GPOS")).is_some(), has_kern);
    for tag in [b"fvar", b"gvar", b"STAT", b"HVAR", b"glyf"] {
        assert!(f.table_data(read_fonts::types::Tag::new(tag)).is_some(), "missing {}", String::from_utf8_lossy(tag));
    }
    assert!(f.table_data(read_fonts::types::Tag::new(b"avar")).is_none());
    assert!(f.table_data(read_fonts::types::Tag::new(b"MVAR")).is_none());
    assert_eq!(f.gvar().unwrap().glyph_count() as usize, font.glyphs.len());

    // outlines and advances at the masters
    for &w in &weights {
        for (gid, g) in font.glyphs.iter().enumerate() {
            let (want_outline, want_adv) = master_glyph(font, w, gid);
            let got = outline_at(&f, gid as u32, w as f32);
            let dist = max_distance(&want_outline, &got).max(max_distance(&got, &want_outline));
            assert!(dist <= 1.6, "glyph {} at wght {w}: outline deviates {dist}", g.name);
            let adv = advance_at(&f, gid as u32, w as f32);
            assert!((adv - want_adv as f32).abs() <= 0.5, "glyph {} at wght {w}: advance {adv} vs {want_adv}", g.name);
        }
    }
    // between masters: the interpolation of the neighbouring masters
    for pair in sorted.windows(2) {
        let mid = (pair[0] + pair[1]) / 2.0;
        let t = 0.5;
        for (gid, g) in font.glyphs.iter().enumerate() {
            let (a, adv_a) = master_glyph(font, pair[0], gid);
            let (b, adv_b) = master_glyph(font, pair[1], gid);
            let want = lerp_path(&a, &b, t);
            let got = outline_at(&f, gid as u32, mid as f32);
            let dist = max_distance(&want, &got).max(max_distance(&got, &want));
            assert!(dist <= 2.5, "glyph {} at wght {mid}: interpolation deviates {dist}", g.name);
            let adv = advance_at(&f, gid as u32, mid as f32);
            let want_adv = (adv_a as f32 + adv_b as f32) / 2.0;
            assert!((adv - want_adv).abs() <= 1.01, "glyph {} at wght {mid}: advance {adv} vs {want_adv}", g.name);
        }
    }

    // kerning: every pair at each master and halfway between masters
    let names: Vec<String> = font.glyphs.iter().map(|g| g.name.clone()).collect();
    for &w in &weights {
        let want = master_kerning(font, w);
        let coords = coords_at(&f, w as f32);
        for (l, ln) in names.iter().enumerate() {
            for (r, rn) in names.iter().enumerate() {
                let expect = want.get(&(ln.clone(), rn.clone())).copied().unwrap_or(0) as f64;
                let got = kern_at(&f, l as u16, r as u16, &coords);
                assert!((got - expect).abs() < 0.01, "kern {ln} {rn} at {w}: {got} vs {expect}");
            }
        }
    }
    for pair in sorted.windows(2) {
        let mid = (pair[0] + pair[1]) / 2.0;
        let (ka, kb) = (master_kerning(font, pair[0]), master_kerning(font, pair[1]));
        let coords = coords_at(&f, mid as f32);
        for (l, ln) in names.iter().enumerate() {
            for (r, rn) in names.iter().enumerate() {
                let key = (ln.clone(), rn.clone());
                let (a, b) = (ka.get(&key).copied().unwrap_or(0) as f64, kb.get(&key).copied().unwrap_or(0) as f64);
                let got = kern_at(&f, l as u16, r as u16, &coords);
                assert!((got - (a + b) / 2.0).abs() <= 0.51, "kern {ln} {rn} at {mid}: {got} vs {}", (a + b) / 2.0);
            }
        }
    }
    assert!(problems(data).is_empty(), "{:#?}", problems(data));
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[test]
fn three_uneven_masters_default_in_the_middle() {
    let font = three_master();
    let data = build_variable_ttf(&font, 0.5).unwrap();
    check_font(&font, &data);
    let f = FontRef::new(&data).unwrap();

    // fvar: one axis 300/400/900 with the four named instances
    let fvar = f.fvar().unwrap();
    let axes = fvar.axes().unwrap();
    assert_eq!(axes.len(), 1);
    assert_eq!(axes[0].axis_tag(), read_fonts::types::Tag::new(b"wght"));
    assert_eq!(
        (axes[0].min_value().to_f64(), axes[0].default_value().to_f64(), axes[0].max_value().to_f64()),
        (300.0, 400.0, 900.0)
    );
    assert_eq!(fvar.instance_count(), 4);
    let n = f.name().unwrap();
    let name_of = |id: u16| {
        n.name_record()
            .iter()
            .find(|r| r.platform_id() == 3 && r.name_id().to_u16() == id)
            .map(|r| r.string(n.string_data()).unwrap().to_string())
    };
    let inst = fvar.instances().unwrap();
    let rows: Vec<(String, f64, Option<String>)> = (0..4)
        .map(|i| {
            let r = inst.get(i).unwrap();
            (
                name_of(r.subfamily_name_id.to_u16()).unwrap(),
                r.coordinates[0].get().to_f64(),
                r.post_script_name_id.and_then(|p| name_of(p.to_u16())),
            )
        })
        .collect();
    assert_eq!(rows[0], ("Light".into(), 300.0, Some("VarTest-Light".into())));
    assert_eq!(rows[2], ("Medium".into(), 500.0, Some("VarTest-Medium".into())));
    assert_eq!(rows[3].1, 900.0);
    assert_eq!(name_of(axes[0].axis_name_id().to_u16()).as_deref(), Some("Weight"));

    // STAT: Regular elidable, one value per instance
    let stat = f.stat().unwrap();
    assert_eq!(stat.design_axis_count(), 1);
    assert_eq!(stat.axis_value_count(), 4);
    let values = stat.offset_to_axis_values().unwrap().unwrap();
    let mut elidable = Vec::new();
    for v in values.axis_values().iter() {
        let read_fonts::tables::stat::AxisValue::Format1(v) = v.unwrap() else { panic!("format") };
        if v.flags().contains(read_fonts::tables::stat::AxisValueTableFlags::ELIDABLE_AXIS_VALUE_NAME) {
            elidable.push(v.value().to_f64());
        }
    }
    assert_eq!(elidable, vec![400.0]);
    assert_eq!(name_of(stat.elided_fallback_name_id().unwrap().to_u16()).as_deref(), Some("Regular"));

    // static tables describe the default master
    assert_eq!(f.os2().unwrap().us_weight_class(), 400);
    assert_eq!(f.maxp().unwrap().num_glyphs() as usize, font.glyphs.len());
    // the static builder still ignores the variation data
    let stat_font = Font { variation: None, ..font.clone() };
    assert_eq!(build_ttf(&font).unwrap(), build_ttf(&stat_font).unwrap());
    assert_eq!(build_otf(&font).unwrap(), build_otf(&stat_font).unwrap());
    eprintln!(
        "3 masters, {} glyphs, {} kern pairs/master: {} bytes (static default {} bytes)",
        font.glyphs.len(),
        font.kerning.len(),
        data.len(),
        build_ttf(&font).unwrap().len()
    );
}

#[test]
fn two_masters_default_at_the_end() {
    let font = var_font(400.0, &[700.0], Kern::Few, &[("Regular", 400.0), ("Bold", 700.0)]);
    let data = build_variable_ttf(&font, 0.5).unwrap();
    check_font(&font, &data);
    // "V A" exists only in the bold master: absent (0) at the default, -25 at 700
    let f = FontRef::new(&data).unwrap();
    let g = |n: &str| font.glyph_by_name(n).unwrap().0;
    assert_eq!(kern_at(&f, g("V"), g("A"), &coords_at(&f, 400.0)), 0.0);
    assert_eq!(kern_at(&f, g("V"), g("A"), &coords_at(&f, 700.0)), -25.0);
}

#[test]
fn default_in_the_middle_with_light_and_bold() {
    let font = var_font(400.0, &[100.0, 700.0], Kern::Classes, &[("Thin", 100.0), ("Regular", 400.0), ("Bold", 700.0)]);
    let data = build_variable_ttf(&font, 0.5).unwrap();
    check_font(&font, &data);
}

#[test]
fn default_at_the_light_end_with_two_heavier_masters() {
    let font = var_font(100.0, &[500.0, 900.0], Kern::Few, &[("Thin", 100.0), ("Heavy", 900.0)]);
    let data = build_variable_ttf(&font, 0.5).unwrap();
    check_font(&font, &data);
    // The default (weight 100) is not "Regular": legacy names are typographic.
    let f = FontRef::new(&data).unwrap();
    assert_eq!(f.os2().unwrap().us_weight_class(), 100);
    assert!(problems(&data).is_empty());
}

/// `(format 1 subtables, format 2 subtables, extension)` of the `kern` lookup.
fn layout_of(data: &[u8]) -> (usize, usize, bool) {
    let f = FontRef::new(data).unwrap();
    let list = f.gpos().unwrap().lookup_list().unwrap();
    let mut subs: Vec<PairPos> = Vec::new();
    let ext = match list.lookups().get(0).unwrap() {
        PositionLookup::Pair(l) => {
            subs.extend(l.subtables().iter().map(Result::unwrap));
            false
        }
        PositionLookup::Extension(l) => {
            for s in l.subtables().iter() {
                if let ExtensionSubtable::Pair(e) = s.unwrap() {
                    subs.push(e.extension().unwrap());
                }
            }
            true
        }
        _ => panic!("unexpected lookup"),
    };
    let f1 = subs.iter().filter(|s| matches!(s, PairPos::Format1(_))).count();
    (f1, subs.len() - f1, ext)
}

#[test]
fn every_kerning_layout_works_with_variation() {
    // pure classes: one format 2 subtable; the matrix cells carry device tables
    let font = var_font(400.0, &[300.0, 900.0], Kern::Structured, &[("Regular", 400.0)]);
    let data = build_variable_ttf(&font, 0.5).unwrap();
    check_font(&font, &data);
    let (f1, f2, _) = layout_of(&data);
    assert_eq!((f1, f2), (0, 1), "pure classes");
    // hybrid: exceptions as format 1, the rest as classes
    let font = var_font(400.0, &[300.0, 900.0], Kern::Classes, &[("Regular", 400.0)]);
    let data = build_variable_ttf(&font, 0.5).unwrap();
    check_font(&font, &data);
    let (f1, f2, _) = layout_of(&data);
    assert!(f1 >= 1 && f2 == 1, "hybrid: {f1} format 1 + {f2} format 2");
    // exact pairs only
    let font = var_font(400.0, &[300.0, 900.0], Kern::Few, &[("Regular", 400.0)]);
    let data = build_variable_ttf(&font, 0.5).unwrap();
    check_font(&font, &data);
    let (f1, f2, _) = layout_of(&data);
    assert!(f1 >= 1 && f2 == 0, "pairs: {f1} + {f2}");
}

#[test]
fn identical_kerning_in_every_master_needs_no_gdef() {
    let mut font = var_font(400.0, &[700.0], Kern::None, &[("Regular", 400.0)]);
    let same = vec![pair("A", "V", -50), pair("T", "o", -30)];
    font.kerning = same.clone();
    font.variation.as_mut().unwrap().masters[0].kerning = same;
    let data = build_variable_ttf(&font, 0.5).unwrap();
    check_font(&font, &data);
    let f = FontRef::new(&data).unwrap();
    assert!(f.gdef().is_err(), "no varying kerning: no GDEF store");
    assert_eq!(layout_of(&data).0, 1);
}

#[test]
fn table_sizes_against_static_masters() {
    let font = three_master();
    let data = build_variable_ttf(&font, 0.5).unwrap();
    let f = FontRef::new(&data).unwrap();
    let size = |t: &[u8; 4]| f.table_data(read_fonts::types::Tag::new(t)).map_or(0, |d| d.as_bytes().len());
    let mut statics = 0usize;
    for w in master_weights(&font) {
        let mut s = base_font(w, Kern::Classes);
        s.variation = None;
        if (w - 400.0).abs() > 0.1 {
            s.kerning = master_kerning(&font, w).into_iter().map(|((l, r), v)| pair(&l, &r, v)).collect();
        }
        statics += build_ttf(&s).unwrap().len();
    }
    eprintln!(
        "SIZES variable {} B = glyf {} + gvar {} + GPOS {} + GDEF {} + HVAR {} + fvar {} + STAT {} + name {}; 3 static TTFs {} B",
        data.len(),
        size(b"glyf"),
        size(b"gvar"),
        size(b"GPOS"),
        size(b"GDEF"),
        size(b"HVAR"),
        size(b"fvar"),
        size(b"STAT"),
        size(b"name"),
        statics
    );
    assert!(data.len() < statics, "a variable font must be smaller than its static masters");
}

#[test]
fn kerning_free_font_has_no_gdef_and_two_masters_still_validate() {
    let font = var_font(400.0, &[700.0], Kern::None, &[("Regular", 400.0)]);
    let data = build_variable_ttf(&font, 0.5).unwrap();
    check_font(&font, &data);
    let f = FontRef::new(&data).unwrap();
    assert!(f.table_data(read_fonts::types::Tag::new(b"GPOS")).is_none());
    assert!(f.table_data(read_fonts::types::Tag::new(b"GDEF")).is_none());
}

#[test]
fn flat_glyphs_carry_no_variation_and_varying_advance_alone_uses_phantoms() {
    let font = three_master();
    let data = build_variable_ttf(&font, 0.5).unwrap();
    let f = FontRef::new(&data).unwrap();
    let gvar = f.gvar().unwrap();
    let g = |n: &str| font.glyph_by_name(n).unwrap().0 as u32;
    // .period: identical outline and advance in all masters -> no tuples
    assert!(gvar.glyph_variation_data(GlyphId::new(g("period"))).unwrap().is_none());
    // `i`: same outline, advance varies -> only phantom-point deltas
    assert!(gvar.glyph_variation_data(GlyphId::new(g("i"))).unwrap().is_some());
    // `space` has no contours but its advance varies
    assert!(gvar.glyph_variation_data(GlyphId::new(g("space"))).unwrap().is_some());
    assert_eq!(advance_at(&f, g("space"), 900.0), 268.0);
    assert_eq!(advance_at(&f, g("space"), 300.0), 256.0);
    // `.notdef` keeps its outline
    assert!(outline_at(&f, 0, 900.0).elements().len() > 4);
}

#[test]
fn point_counts_are_identical_in_every_master() {
    let font = three_master();
    let masters = compatible_master_points(&font, 0.5).unwrap();
    assert_eq!(masters.len(), 3);
    for (gid, g) in font.glyphs.iter().enumerate() {
        for m in &masters[1..] {
            assert_eq!(m[gid].len(), masters[0][gid].len(), "glyph {}", g.name);
            assert!(m[gid].iter().zip(&masters[0][gid]).all(|(a, b)| a.2 == b.2), "on/off pattern of {}", g.name);
        }
    }
    // and the default's count is what is in `glyf`
    let data = build_variable_ttf(&font, 0.5).unwrap();
    let f = FontRef::new(&data).unwrap();
    let glyf = f.glyf().unwrap();
    let loca = f.loca(f.head().unwrap().index_to_loc_format() == 1).unwrap();
    for (gid, g) in font.glyphs.iter().enumerate() {
        if let Some(read_fonts::tables::glyf::Glyph::Simple(s)) =
            loca.get_glyf(GlyphId::new(gid as u32), &glyf).unwrap()
        {
            assert_eq!(s.num_points(), masters[0][gid].len(), "{}", g.name);
        } else {
            assert!(masters[0][gid].is_empty(), "{}", g.name);
        }
    }
}

/// The points of every glyph record of a static TrueType font, `(x, y, on_curve)` per glyph.
fn glyf_points(data: &[u8]) -> Vec<Vec<(i32, i32, bool)>> {
    let f = FontRef::new(data).unwrap();
    let glyf = f.glyf().unwrap();
    let loca = f.loca(f.head().unwrap().index_to_loc_format() == 1).unwrap();
    (0..f.maxp().unwrap().num_glyphs() as u32)
        .map(|gid| match loca.get_glyf(GlyphId::new(gid), &glyf).unwrap() {
            Some(read_fonts::tables::glyf::Glyph::Simple(s)) => {
                s.points().map(|p| (i32::from(p.x), i32::from(p.y), p.on_curve)).collect()
            }
            _ => Vec::new(),
        })
        .collect()
}

#[test]
fn a_static_instance_is_the_variable_font_at_that_weight_point_for_point() {
    let font = three_master();
    let quads = QuadMasters::convert(&font, 0.5).unwrap();
    assert!(quads.first_error().is_none());
    let (vf, _) = build_variable_ttf_with_quads(&font, &quads).unwrap();
    assert_eq!(vf, build_variable_ttf(&font, 0.5).unwrap(), "both entry points write the same font");
    let vf_font = FontRef::new(&vf).unwrap();
    let points = compatible_master_points(&font, 0.5).unwrap();
    let mut inst = font.clone();
    inst.variation = None;
    // master order: default (400) = 0, then 300 = 1, 900 = 2.
    // At a master the static glyphs are that master's quads, exactly (not a re-conversion).
    for (m, bracket) in [(0usize, (0usize, 2usize, 0.0)), (1, (1, 0, 0.0)), (2, (0, 2, 1.0))] {
        let st = build_ttf_instance(&inst, 0.5, None, &quads, bracket).unwrap();
        let got = glyf_points(&st);
        for (gid, g) in font.glyphs.iter().enumerate() {
            assert_eq!(got[gid], points[m][gid], "master {m}, glyph {}", g.name);
        }
        assert!(problems(&st).is_empty(), "{:?}", problems(&st));
    }
    // Between masters: the variable font's own interpolation, within the rounding of whole units.
    for (w, bracket) in [(350.0f32, (1usize, 0usize, 0.5)), (650.0, (0, 2, 0.5)), (500.0, (0, 2, 0.2))] {
        let st = build_ttf_instance(&inst, 0.5, None, &quads, bracket).unwrap();
        let got = glyf_points(&st);
        let sf = FontRef::new(&st).unwrap();
        for (gid, g) in font.glyphs.iter().enumerate() {
            assert_eq!(got[gid].len(), points[0][gid].len(), "point count of {} at {w}", g.name);
            let (a, b) = (outline_at(&vf_font, gid as u32, w), outline_at(&sf, gid as u32, 400.0));
            let (ea, eb) = (a.elements(), b.elements());
            assert_eq!(ea.len(), eb.len(), "{} at {w}", g.name);
            let pts = |e: &PathEl| match *e {
                PathEl::MoveTo(p) | PathEl::LineTo(p) => vec![p],
                PathEl::QuadTo(c, p) => vec![c, p],
                PathEl::CurveTo(c, d, p) => vec![c, d, p],
                PathEl::ClosePath => vec![],
            };
            for (x, y) in ea.iter().zip(eb) {
                for (p, q) in pts(x).into_iter().zip(pts(y)) {
                    assert!((p - q).hypot() <= 0.71, "{} at {w}: {p:?} vs {q:?}", g.name);
                }
            }
        }
    }
}

#[test]
fn glyf_records_are_four_byte_aligned_and_overlap_flagged() {
    let font = three_master();
    let data = build_variable_ttf(&font, 0.5).unwrap();
    let f = FontRef::new(&data).unwrap();
    let loca = f.loca(f.head().unwrap().index_to_loc_format() == 1).unwrap();
    for gid in 0..=font.glyphs.len() {
        assert_eq!(loca.get_raw(gid).unwrap() % 4, 0, "glyph {gid}");
    }
    let glyf = f.glyf().unwrap();
    let h = font.glyph_by_name("H").unwrap().0;
    let Some(read_fonts::tables::glyf::Glyph::Simple(s)) = loca.get_glyf(GlyphId::new(h as u32), &glyf).unwrap() else {
        panic!("H is simple")
    };
    assert!(s.has_overlapping_contours(), "overlapping H keeps OVERLAP_SIMPLE");
    let i = font.glyph_by_name("I").unwrap().0;
    let Some(read_fonts::tables::glyf::Glyph::Simple(s)) = loca.get_glyf(GlyphId::new(i as u32), &glyf).unwrap() else {
        panic!("I is simple")
    };
    assert!(!s.has_overlapping_contours());
}

#[test]
fn head_bbox_and_maxp_describe_the_default_master() {
    let font = three_master();
    let data = build_variable_ttf(&font, 0.5).unwrap();
    let f = FontRef::new(&data).unwrap();
    // the default master as a *static* font has the same head box and a matching maxp envelope
    let mut stat = font.clone();
    stat.variation = None;
    let s = build_ttf(&stat).unwrap();
    let sf = FontRef::new(&s).unwrap();
    let (h, sh) = (f.head().unwrap(), sf.head().unwrap());
    // (curve points differ slightly between the two conversions, the box may differ by rounding)
    assert!((h.x_min() - sh.x_min()).abs() <= 1 && (h.x_max() - sh.x_max()).abs() <= 1);
    assert!((h.y_min() - sh.y_min()).abs() <= 1 && (h.y_max() - sh.y_max()).abs() <= 1);
    // heavier masters may be taller than the default: win metrics cover them
    let os2 = f.os2().unwrap();
    assert!(os2.us_win_ascent() as i32 >= 800);
}

#[test]
fn big_pair_set_uses_extension_and_stays_exact() {
    // ~3,000 glyphs, ~12 pseudo-random pairs each, different per master
    let n = 3000usize;
    let mut font = base_font(400.0, Kern::None);
    let sq = |w: f64| rect(40.0, 0.0, 400.0 + w * 0.01, 600.0, true);
    let make = |w: f64| -> Vec<(BezPath, u16)> { (0..n).map(|_| (sq(w), 500)).collect() };
    font.glyphs = (0..n)
        .map(|i| Glyph {
            name: if i == 0 { ".notdef".into() } else { format!("g{i}") },
            codepoints: if i == 0 { vec![] } else { vec![char::from_u32(0x4E00 + i as u32).unwrap()] },
            ligature: None,
            feature: None,
            alternate_of: None,
            outline: sq(400.0),
            advance: 500,
            kind: GlyphKind::Imported,
            source: None,
        })
        .collect();
    let weights = [400.0, 300.0, 800.0];
    let pairs_at = |w: f64| -> Vec<KernPair> {
        let mut x = 12345u32;
        let mut map: BTreeMap<(usize, usize), i16> = BTreeMap::new();
        for l in 1..n {
            for _ in 0..12 {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                let r = 1 + (x >> 8) as usize % (n - 1);
                let base = -(((x >> 20) % 200) as i16) - 1;
                // about a third of the pairs vary with the weight, some are missing in one master
                let v = match x % 3 {
                    0 => (f64::from(base) * (0.5 + w / 800.0)).round() as i16,
                    1 if w > 700.0 => 0,
                    _ => base,
                };
                map.insert((l, r), v);
            }
        }
        map.into_iter()
            .filter(|(_, v)| *v != 0)
            .map(|((l, r), v)| pair(&format!("g{l}"), &format!("g{r}"), v))
            .collect()
    };
    font.kerning = pairs_at(400.0);
    font.variation = Some(Variation {
        axes: vec![Axis { tag: "wght".into(), name: "Weight".into(), min: 300.0, default: 400.0, max: 800.0 }],
        masters: weights[1..]
            .iter()
            .map(|&w| Master {
                name: format!("W{w}"),
                location: w as f32,
                glyphs: make(w).into_iter().map(|(outline, advance)| MasterGlyph { outline, advance }).collect(),
                kerning: pairs_at(w),
                synthetic: false,
            })
            .collect(),
        instances: vec![Instance { name: "Regular".into(), weight: 400.0 }],
        stat_ital: false,
        tuning: Default::default(),
    });
    font.variation.as_mut().unwrap().masters.sort_by(|a, b| a.location.total_cmp(&b.location));
    let data = build_variable_ttf(&font, 0.5).unwrap();
    let f = FontRef::new(&data).unwrap();
    let gpos = f.gpos().unwrap();
    let list = gpos.lookup_list().unwrap();
    assert!(matches!(list.lookups().get(0).unwrap(), PositionLookup::Extension(_)), "expected an Extension lookup");
    assert!(f.gdef().unwrap().item_var_store().is_some());
    assert!(problems(&data).is_empty(), "{:?}", problems(&data));
    // spot-check 4,000 pairs at every master and halfway between 300 and 400
    let ids: BTreeMap<String, u16> = font.glyphs.iter().enumerate().map(|(i, g)| (g.name.clone(), i as u16)).collect();
    for &w in &weights {
        let want: BTreeMap<(String, String), i16> =
            pairs_at(w).into_iter().map(|p| ((p.left, p.right), p.value)).collect();
        let coords = coords_at(&f, w as f32);
        for (k, ((l, r), v)) in want.iter().enumerate() {
            if k % 9 != 0 {
                continue;
            }
            let got = kern_at(&f, ids[l], ids[r], &coords);
            assert!((got - f64::from(*v)).abs() < 0.01, "{l} {r} at {w}: {got} vs {v}");
        }
    }
    let (a, b) = (
        pairs_at(300.0).into_iter().map(|p| ((p.left, p.right), p.value)).collect::<BTreeMap<_, _>>(),
        pairs_at(400.0).into_iter().map(|p| ((p.left, p.right), p.value)).collect::<BTreeMap<_, _>>(),
    );
    let coords = coords_at(&f, 350.0);
    for (k, (key, va)) in a.iter().enumerate() {
        if k % 25 != 0 {
            continue;
        }
        let vb = b.get(key).copied().unwrap_or(0);
        let got = kern_at(&f, ids[&key.0], ids[&key.1], &coords);
        assert!((got - (f64::from(*va) + f64::from(vb)) / 2.0).abs() <= 0.51, "{key:?}: {got}");
    }
    eprintln!("{} glyphs, {} pairs/master: variable TTF is {} bytes", n, font.kerning.len(), data.len());
}

#[test]
fn bad_input_is_rejected_with_clear_errors() {
    let font = three_master();
    // no variation
    let stat = Font { variation: None, ..font.clone() };
    assert!(build_variable_ttf(&stat, 0.5).unwrap_err().to_string().contains("variation"));
    // master glyph list of the wrong length
    let mut bad = font.clone();
    bad.variation.as_mut().unwrap().masters[0].glyphs.pop();
    assert!(build_variable_ttf(&bad, 0.5).unwrap_err().to_string().contains("glyphs"));
    // incompatible contour structure
    let mut bad = font.clone();
    let gid = font.glyph_by_name("B").unwrap().0 as usize;
    bad.variation.as_mut().unwrap().masters[1].glyphs[gid].outline = rect(0.0, 0.0, 10.0, 10.0, true);
    let e = build_variable_ttf(&bad, 0.5).unwrap_err().to_string();
    assert!(e.contains("`B`") && e.contains("same contours"), "{e}");
    // duplicate master weights
    let mut bad = font.clone();
    bad.variation.as_mut().unwrap().masters[1].location = bad.variation.as_ref().unwrap().masters[0].location;
    assert!(build_variable_ttf(&bad, 0.5).is_err());
    // instance outside the masters
    let mut bad = font.clone();
    bad.variation.as_mut().unwrap().instances.push(Instance { name: "Hair".into(), weight: 100.0 });
    assert!(build_variable_ttf(&bad, 0.5).unwrap_err().to_string().contains("Hair"));
    // wrong axis
    let mut bad = font.clone();
    bad.variation.as_mut().unwrap().axes[0].tag = "wdth".into();
    assert!(build_variable_ttf(&bad, 0.5).unwrap_err().to_string().contains("wdth"));
    // no masters
    let mut bad = font;
    bad.variation.as_mut().unwrap().masters.clear();
    assert!(build_variable_ttf(&bad, 0.5).is_err());
}

#[test]
fn output_is_reproducible() {
    let font = three_master();
    assert_eq!(build_variable_ttf(&font, 0.5).unwrap(), build_variable_ttf(&font, 0.5).unwrap());
}

#[test]
fn validator_catches_broken_variable_tables() {
    use myfonty_sfnt::{Flavor, assemble};
    let font = three_master();
    let data = build_variable_ttf(&font, 0.5).unwrap();
    let f = FontRef::new(&data).unwrap();
    let tables: Vec<([u8; 4], Vec<u8>)> = f
        .table_directory
        .table_records()
        .iter()
        .map(|r| (r.tag().to_be_bytes(), f.table_data(r.tag()).unwrap().as_bytes().to_vec()))
        .collect();
    let mutate = |tag: &[u8; 4], edit: &dyn Fn(&mut Vec<u8>)| {
        let mut t = tables.clone();
        edit(&mut t.iter_mut().find(|x| &x.0 == tag).unwrap().1);
        assemble(t, Flavor::TrueType)
    };
    let codes = |d: &[u8]| -> Vec<String> { validate(d).into_iter().map(|x| x.code).collect() };

    // an instance coordinate outside the axis range: patch the first instance's wght to 5000.0
    let bad = mutate(b"fvar", &|d: &mut Vec<u8>| {
        let off = u16::from_be_bytes([d[4], d[5]]) as usize + 20; // after the one axis record
        let coord = off + 4;
        d[coord..coord + 4].copy_from_slice(&(5000i32 << 16).to_be_bytes());
    });
    assert!(codes(&bad).iter().any(|c| c == "MF111"), "{:?}", validate(&bad));
    // gvar glyph count wrong
    let bad = mutate(b"gvar", &|d: &mut Vec<u8>| d[12..14].copy_from_slice(&5u16.to_be_bytes()));
    assert!(codes(&bad).iter().any(|c| c == "MF114"), "{:?}", validate(&bad));
    // HVAR pointing at a missing delta-set row: truncate the store's item count in the first data
    let bad = mutate(b"HVAR", &|d: &mut Vec<u8>| {
        let ivs = u32::from_be_bytes([d[4], d[5], d[6], d[7]]) as usize;
        let data0 = ivs + u32::from_be_bytes([d[ivs + 8], d[ivs + 9], d[ivs + 10], d[ivs + 11]]) as usize;
        d[data0..data0 + 2].copy_from_slice(&1u16.to_be_bytes()); // itemCount = 1
    });
    assert!(codes(&bad).iter().any(|c| c == "MF116"), "{:?}", validate(&bad));
    // STAT value names a missing name ID
    let bad = mutate(b"STAT", &|d: &mut Vec<u8>| {
        let axis_values_off = u32::from_be_bytes([d[14], d[15], d[16], d[17]]) as usize;
        let first = axis_values_off + u16::from_be_bytes([d[axis_values_off], d[axis_values_off + 1]]) as usize;
        d[first + 6..first + 8].copy_from_slice(&999u16.to_be_bytes());
    });
    assert!(codes(&bad).iter().any(|c| c == "MF112"), "{:?}", validate(&bad));
    // GPOS device index pointing past the GDEF store
    let bad = mutate(b"GDEF", &|d: &mut Vec<u8>| {
        let ivs = u32::from_be_bytes([d[14], d[15], d[16], d[17]]) as usize;
        d[ivs + 6..ivs + 8].copy_from_slice(&0u16.to_be_bytes()); // zero ItemVariationData subtables
    });
    assert!(codes(&bad).iter().any(|c| c == "MF117" || c == "MF118"), "{:?}", validate(&bad));
}

// ---------------------------------------------------------------------------------------------
// Static instances keep correct RIBBI / typographic naming
// ---------------------------------------------------------------------------------------------

fn name_records(data: &[u8]) -> BTreeMap<u16, String> {
    let f = FontRef::new(data).unwrap();
    let n = f.name().unwrap();
    n.name_record()
        .iter()
        .filter(|r| r.platform_id() == 3)
        .map(|r| (r.name_id().to_u16(), r.string(n.string_data()).unwrap().to_string()))
        .collect()
}

#[test]
fn static_instance_names_follow_ribbi_rules() {
    let mut font = base_font(300.0, Kern::None);
    // an instance font as `instance_font` makes it: subfamily "Light", weight 300, family unchanged
    font.names.subfamily = "Light".into();
    font.style.weight = 300;
    let data = build_ttf(&font).unwrap();
    assert!(problems(&data).is_empty());
    let n = name_records(&data);
    assert_eq!(n[&1], "Var Test Light");
    assert_eq!(n[&2], "Regular");
    assert_eq!(n[&4], "Var Test Light");
    assert_eq!(n[&6], "VarTest-Light");
    assert_eq!(n[&16], "Var Test");
    assert_eq!(n[&17], "Light");
    let f = FontRef::new(&data).unwrap();
    let os2 = f.os2().unwrap();
    assert_eq!(os2.us_weight_class(), 300);
    let sel = os2.fs_selection();
    assert!(sel.contains(read_fonts::tables::os2::SelectionFlags::REGULAR));
    assert!(sel.contains(read_fonts::tables::os2::SelectionFlags::USE_TYPO_METRICS));
    assert!(!sel.contains(read_fonts::tables::os2::SelectionFlags::BOLD));
    assert!(!f.head().unwrap().mac_style().contains(read_fonts::tables::head::MacStyle::BOLD));

    // Bold: plain RIBBI, no typographic names, bold bits set
    font.names.subfamily = "Bold".into();
    font.style.weight = 700;
    let data = build_ttf(&font).unwrap();
    let n = name_records(&data);
    assert_eq!((n[&1].as_str(), n[&2].as_str()), ("Var Test", "Bold"));
    assert!(!n.contains_key(&16) && !n.contains_key(&17));
    let f = FontRef::new(&data).unwrap();
    assert!(f.os2().unwrap().fs_selection().contains(read_fonts::tables::os2::SelectionFlags::BOLD));
    assert!(f.head().unwrap().mac_style().contains(read_fonts::tables::head::MacStyle::BOLD));
    assert_eq!(f.os2().unwrap().us_weight_class(), 700);

    // Semibold (600) and Black (900) are NOT style-linked bold
    for (sub, w) in [("Semibold", 600u16), ("Black", 900), ("Extra Bold", 800)] {
        font.names.subfamily = sub.into();
        font.style.weight = w;
        let data = build_ttf(&font).unwrap();
        let n = name_records(&data);
        assert_eq!(n[&1], format!("Var Test {sub}"));
        assert_eq!(n[&2], "Regular");
        assert_eq!(n[&17], sub);
        assert_eq!(n[&6], format!("VarTest-{}", sub.replace(' ', "")));
        let f = FontRef::new(&data).unwrap();
        assert!(!f.head().unwrap().mac_style().contains(read_fonts::tables::head::MacStyle::BOLD), "{sub}");
        assert!(!f.os2().unwrap().fs_selection().contains(read_fonts::tables::os2::SelectionFlags::BOLD), "{sub}");
        assert_eq!(f.os2().unwrap().us_weight_class(), w);
        assert!(problems(&data).is_empty(), "{sub}");
    }

    // Light Italic: italic style link, typographic names keep the full style
    font.names.subfamily = "Light Italic".into();
    font.style.weight = 300;
    font.style.italic = true;
    let data = build_ttf(&font).unwrap();
    let n = name_records(&data);
    assert_eq!((n[&1].as_str(), n[&2].as_str()), ("Var Test Light", "Italic"));
    assert_eq!((n[&16].as_str(), n[&17].as_str()), ("Var Test", "Light Italic"));
    assert_eq!(n[&6], "VarTest-LightItalic");
    let f = FontRef::new(&data).unwrap();
    assert!(f.os2().unwrap().fs_selection().contains(read_fonts::tables::os2::SelectionFlags::ITALIC));
    assert!(f.head().unwrap().mac_style().contains(read_fonts::tables::head::MacStyle::ITALIC));
    // the OTF flavour resolves the same names
    let n = name_records(&build_otf(&font).unwrap());
    assert_eq!((n[&1].as_str(), n[&2].as_str(), n[&17].as_str()), ("Var Test Light", "Italic", "Light Italic"));
}

// ---------------------------------------------------------------------------------------------
// fontTools instancer + OTS + HarfBuzz (opt-in)
// ---------------------------------------------------------------------------------------------

fn python() -> Option<String> {
    let py = std::env::var("MYFONTY_PYTHON").ok().filter(|p| !p.is_empty());
    let Some(py) = py else {
        assert!(
            std::env::var("MYFONTY_REQUIRE_PYTHON").is_err(),
            "MYFONTY_REQUIRE_PYTHON is set but MYFONTY_PYTHON is not"
        );
        return None;
    };
    let ok = Command::new(&py).args(["-I", "-c", "import fontTools, ots"]).output().ok()?.status.success();
    if !ok && std::env::var("MYFONTY_REQUIRE_PYTHON").is_ok() {
        panic!("MYFONTY_PYTHON cannot import fontTools and ots");
    }
    ok.then_some(py)
}

fn json_points(pts: &[(i32, i32, bool)]) -> String {
    let v: Vec<String> = pts.iter().map(|(x, y, on)| format!("[{x},{y},{}]", *on as u8)).collect();
    format!("[{}]", v.join(","))
}

fn json_pairs(p: &BTreeMap<(String, String), i16>) -> String {
    let v: Vec<String> = p.iter().map(|((l, r), v)| format!("[\"{l}\",\"{r}\",{v}]")).collect();
    format!("[{}]", v.join(","))
}

/// Expected data for `check_variable.py`: per master the exact quad points, advances and kerning;
/// plus the interpolation of every neighbouring pair of masters at their midpoint.
fn expectation(font: &Font) -> String {
    let pts = compatible_master_points(font, 0.5).unwrap();
    let weights = master_weights(font);
    let adv = |w: f64, gid: usize| master_glyph(font, w, gid).1 as f64;
    let mut sorted: Vec<(usize, f64)> = weights.iter().copied().enumerate().collect();
    sorted.sort_by(|a, b| a.1.total_cmp(&b.1));
    let names: Vec<&str> = font.glyphs.iter().map(|g| g.name.as_str()).collect();
    let mut points_json = Vec::new();
    for (k, w) in &sorted {
        let glyphs: Vec<String> = (0..names.len())
            .map(|g| format!("\"{}\":{{\"advance\":{},\"points\":{}}}", names[g], adv(*w, g), json_points(&pts[*k][g])))
            .collect();
        points_json.push(format!("{{\"weight\":{w},\"kind\":\"master\",\"glyphs\":{{{}}}}}", glyphs.join(",")));
    }
    for pair in sorted.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let mid = (a.1 + b.1) / 2.0;
        let glyphs: Vec<String> = (0..names.len())
            .map(|g| {
                let p: Vec<(i32, i32, bool)> = pts[a.0][g]
                    .iter()
                    .zip(&pts[b.0][g])
                    .map(|(p, q)| {
                        (((p.0 + q.0) as f64 / 2.0).round() as i32, ((p.1 + q.1) as f64 / 2.0).round() as i32, p.2)
                    })
                    .collect();
                format!(
                    "\"{}\":{{\"advance\":{},\"points\":{}}}",
                    names[g],
                    (adv(a.1, g) + adv(b.1, g)) / 2.0,
                    json_points(&p)
                )
            })
            .collect();
        points_json.push(format!("{{\"weight\":{mid},\"kind\":\"mid\",\"glyphs\":{{{}}}}}", glyphs.join(",")));
    }
    // kerning at the masters and (interpolated) at the midpoints
    let mut kern_json = Vec::new();
    for (_, w) in &sorted {
        kern_json.push(format!("{{\"weight\":{w},\"pairs\":{}}}", json_pairs(&master_kerning(font, *w))));
    }
    for pair in sorted.windows(2) {
        let (ka, kb) = (master_kerning(font, pair[0].1), master_kerning(font, pair[1].1));
        let keys: std::collections::BTreeSet<_> = ka.keys().chain(kb.keys()).cloned().collect();
        let mid: BTreeMap<(String, String), i16> = keys
            .into_iter()
            .map(|k| {
                let v =
                    (f64::from(ka.get(&k).copied().unwrap_or(0)) + f64::from(kb.get(&k).copied().unwrap_or(0))) / 2.0;
                (k, v.round() as i16)
            })
            .collect();
        kern_json.push(format!("{{\"weight\":{},\"pairs\":{}}}", (pair[0].1 + pair[1].1) / 2.0, json_pairs(&mid)));
    }
    let cps: Vec<String> = font
        .glyphs
        .iter()
        .filter(|g| !g.codepoints.is_empty())
        .map(|g| format!("\"{}\":{}", g.name, g.codepoints[0] as u32))
        .collect();
    format!(
        "{{\"outlines\":[{}],\"kerning\":[{}],\"codepoints\":{{{}}},\"glyph_order\":[{}]}}",
        points_json.join(","),
        kern_json.join(","),
        cps.join(","),
        names.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(",")
    )
}

fn external_check(font: &Font, name: &str) {
    let Some(py) = python() else {
        eprintln!("skipping external variable-font check: set MYFONTY_PYTHON (fontTools, ots)");
        return;
    };
    let data = build_variable_ttf(font, 0.5).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(name);
    std::fs::write(&path, &data).unwrap();
    let exp = dir.path().join("expected.json");
    std::fs::write(&exp, expectation(font)).unwrap();
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/py/check_variable.py");
    let out = Command::new(&py).arg("-I").arg(script).arg(&path).arg(&exp).output().unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "check_variable.py failed for {name}:\n{text}");
    eprintln!("{}", text.trim());
}

#[test]
fn external_tools_accept_three_uneven_masters() {
    external_check(&three_master(), "three.ttf");
}

#[test]
fn external_tools_accept_two_masters_default_at_the_end() {
    external_check(&var_font(400.0, &[700.0], Kern::Few, &[("Regular", 400.0), ("Bold", 700.0)]), "two.ttf");
}

#[test]
fn external_tools_accept_default_in_the_middle_of_100_and_700() {
    external_check(
        &var_font(400.0, &[100.0, 700.0], Kern::Classes, &[("Thin", 100.0), ("Regular", 400.0), ("Bold", 700.0)]),
        "mid.ttf",
    );
}

#[test]
fn external_tools_accept_default_at_the_light_end() {
    external_check(&var_font(100.0, &[500.0, 900.0], Kern::Few, &[("Thin", 100.0), ("Heavy", 900.0)]), "light.ttf");
}

/// The italic companion of a variable family: the same fvar (no `ital` axis), instance names that
/// say Italic, `STAT` with an `ital` axis whose value is 1 ("Italic"); the upright one is "Roman" 0
/// linked to 1.
#[test]
fn italic_variable_font_names_its_instances_and_pairs_with_the_upright_in_stat() {
    use read_fonts::tables::stat::AxisValue;
    let name_of = |f: &FontRef, id: u16| -> String {
        let name = f.name().unwrap();
        name.name_record()
            .iter()
            .find(|r| r.platform_id() == 3 && r.name_id().to_u16() == id)
            .map(|r| r.string(name.string_data()).unwrap().to_string())
            .unwrap_or_default()
    };
    let ital_values = |f: &FontRef| -> Vec<(String, f64, Option<f64>)> {
        let stat = f.stat().unwrap();
        let axes = stat.design_axes().unwrap();
        let ital = axes.iter().position(|a| a.axis_tag() == read_fonts::types::Tag::new(b"ital")).expect("ital axis");
        let mut out = Vec::new();
        for v in stat.offset_to_axis_values().unwrap().unwrap().axis_values().iter().flatten() {
            match v {
                AxisValue::Format1(a) if a.axis_index() as usize == ital => {
                    out.push((name_of(f, a.value_name_id().to_u16()), a.value().to_f64(), None));
                }
                AxisValue::Format3(a) if a.axis_index() as usize == ital => {
                    out.push((
                        name_of(f, a.value_name_id().to_u16()),
                        a.value().to_f64(),
                        Some(a.linked_value().to_f64()),
                    ));
                }
                _ => {}
            }
        }
        out
    };

    let mut upright = three_master();
    upright.variation.as_mut().unwrap().stat_ital = true;
    let up = build_variable_ttf(&upright, 0.5).unwrap();
    let uf = FontRef::new(&up).unwrap();
    assert_eq!(ital_values(&uf), [("Roman".to_string(), 0.0, Some(1.0))]);

    let mut italic = three_master();
    italic.style.italic = true;
    italic.style.italic_angle = -12.0;
    italic.names.subfamily = "Italic".into();
    italic.variation.as_mut().unwrap().stat_ital = true;
    let it = build_variable_ttf(&italic, 0.5).unwrap();
    assert!(problems(&it).is_empty(), "{:?}", problems(&it));
    let f = FontRef::new(&it).unwrap();
    assert_eq!(ital_values(&f), [("Italic".to_string(), 1.0, None)]);
    let fvar = f.fvar().unwrap();
    assert_eq!(fvar.axes().unwrap().len(), 1, "the italic is a separate font, not an fvar axis");
    let instance_names: Vec<String> =
        fvar.instances().unwrap().iter().map(|i| name_of(&f, i.unwrap().subfamily_name_id.to_u16())).collect();
    assert!(!instance_names.is_empty() && instance_names.iter().all(|n| n.contains("Italic")), "{instance_names:?}");
    assert_eq!(f.post().unwrap().italic_angle().to_f64(), -12.0);
    assert!(f.os2().unwrap().fs_selection().contains(read_fonts::tables::os2::SelectionFlags::ITALIC));

    // without `stat_ital` there is no ital axis at all
    let plain = build_variable_ttf(&three_master(), 0.5).unwrap();
    let pf = FontRef::new(&plain).unwrap();
    assert!(
        !pf.stat().unwrap().design_axes().unwrap().iter().any(|a| a.axis_tag() == read_fonts::types::Tag::new(b"ital"))
    );
}

// ---------------------------------------------------------------------------------------------
// avar and MVAR (docs/VARIABLE.md, "Weight map and metrics")
// ---------------------------------------------------------------------------------------------

/// Three masters 300 / 400 / 900 with a weight map that bends the 500..800 range and an underline
/// that thickens 1.6x at 900 and thins to 0.8x at 300.
fn tuned() -> Font {
    use myfonty_model::WeightTuning;
    let mut font = three_master();
    font.variation.as_mut().unwrap().tuning = WeightTuning {
        weight_map: vec![
            (300.0, 300.0),
            (400.0, 400.0),
            (500.0, 520.0),
            (600.0, 650.0),
            (700.0, 760.0),
            (800.0, 850.0),
            (900.0, 900.0),
        ],
        line_scale: vec![(300.0, 0.8), (900.0, 1.6)],
    };
    font
}

#[test]
fn avar_bends_the_weights_between_the_masters() {
    let font = tuned();
    let data = build_variable_ttf(&font, 0.5).unwrap();
    assert!(problems(&data).is_empty(), "{:?}", problems(&data));
    let f = FontRef::new(&data).unwrap();
    let avar = f.avar().unwrap();
    let map = avar.axis_segment_maps().iter().next().unwrap().unwrap();
    let pts: Vec<(f64, f64)> =
        map.axis_value_maps().iter().map(|p| (p.from_coordinate().to_f64(), p.to_coordinate().to_f64())).collect();
    // normalised: 400 -> 0, 900 -> 1, 300 -> -1; 500 -> 0.2 maps to (520 - 400) / 500
    assert_eq!(pts.first(), Some(&(-1.0, -1.0)));
    assert_eq!(pts.last(), Some(&(1.0, 1.0)));
    assert!(pts.iter().any(|(a, b)| (a - 0.2).abs() < 1e-3 && (b - 0.24).abs() < 1e-3), "{pts:?}");
    // an outline at wght 500 is the interpolation at the design weight 520, not at 500
    let gid = 2u32; // "A" has stem-dependent geometry
    let (lo, hi) = (master_glyph(&font, 400.0, gid as usize).0, master_glyph(&font, 900.0, gid as usize).0);
    let want = lerp_path(&lo, &hi, 120.0 / 500.0);
    let got = outline_at(&f, gid, 500.0);
    assert!(max_distance(&got, &want) < 1.0, "{}", max_distance(&got, &want));
    let linear = lerp_path(&lo, &hi, 100.0 / 500.0);
    assert!(
        max_distance(&got, &linear) > 0.4,
        "the weight map must change the outline: {}",
        max_distance(&got, &linear)
    );
    // masters stay exact
    for w in [300.0f32, 400.0, 900.0] {
        let (m, _) = master_glyph(&font, f64::from(w), gid as usize);
        assert!(max_distance(&outline_at(&f, gid, w), &m) < 1.0, "{w}");
    }
}

#[test]
fn an_identity_weight_map_writes_no_avar() {
    let data = build_variable_ttf(&three_master(), 0.5).unwrap();
    let f = FontRef::new(&data).unwrap();
    assert!(f.avar().is_err() && f.mvar().is_err(), "no avar / MVAR without tuning");
}

#[test]
fn mvar_moves_the_underline_and_strikeout_with_the_weight() {
    use read_fonts::types::Tag;
    let font = tuned();
    let data = build_variable_ttf(&font, 0.5).unwrap();
    let f = FontRef::new(&data).unwrap();
    let mvar = f.mvar().unwrap();
    let tags: Vec<String> = mvar.value_records().iter().flatten().map(|r| r.value_tag().to_string()).collect();
    assert_eq!(tags, ["strs", "undo", "unds"], "records in binary tag order; nothing else varies");
    let at = |tag: &[u8; 4], w: f32| mvar.metric_delta(Tag::new(tag), &coords_at(&f, w)).unwrap().to_f64();
    // thickness 50: 0.8x at 300 -> 40 (-10); 1.6x at 900 -> 80 (+30); position moves by half the change
    assert_eq!(at(b"unds", 300.0), -10.0);
    assert_eq!(at(b"unds", 900.0), 30.0);
    assert_eq!(at(b"strs", 900.0), 30.0);
    assert_eq!(at(b"undo", 900.0), -15.0);
    assert_eq!(at(b"unds", 400.0), 0.0);
    // the default master keeps the font's own values, and nothing else varies
    assert_eq!(f.post().unwrap().underline_thickness().to_i16(), 50);
    assert_eq!(f.post().unwrap().underline_position().to_i16(), -100);
    for tag in [b"hasc", b"hdsc", b"hlgp", b"xhgt", b"cpht"] {
        assert!(mvar.metric_delta(Tag::new(tag), &coords_at(&f, 900.0)).unwrap_or_default().to_f64() == 0.0);
    }
    // hhea / OS/2 are the default master's, so every weight has the same line box
    assert_eq!(f.os2().unwrap().s_typo_ascender(), 800);
}

#[test]
fn the_validator_checks_mvar_tags_and_the_default_instance_name() {
    use myfonty_sfnt::{Flavor, assemble};
    let data = build_variable_ttf(&tuned(), 0.5).unwrap();
    assert!(problems(&data).is_empty(), "{:?}", problems(&data));
    let f = FontRef::new(&data).unwrap();
    let tables: Vec<([u8; 4], Vec<u8>)> = f
        .table_directory
        .table_records()
        .iter()
        .map(|r| (r.tag().to_be_bytes(), f.table_data(r.tag()).unwrap().as_bytes().to_vec()))
        .collect();
    let mutate = |tag: &[u8; 4], edit: &dyn Fn(&mut Vec<u8>)| {
        let mut t = tables.clone();
        edit(&mut t.iter_mut().find(|x| &x.0 == tag).unwrap().1);
        assemble(t, Flavor::TrueType)
    };
    let codes = |d: &[u8]| -> Vec<String> { validate(d).into_iter().map(|x| x.code).collect() };
    // header 12 bytes, then records of (tag, outer, inner): an unknown tag, then a repeated and unsorted one
    let bad = mutate(b"MVAR", &|d: &mut Vec<u8>| d[12..16].copy_from_slice(b"zzzz"));
    let c = codes(&bad);
    assert!(c.iter().any(|c| c == "MF160"), "{:?}", validate(&bad));
    let bad = mutate(b"MVAR", &|d: &mut Vec<u8>| {
        let first: Vec<u8> = d[12..20].to_vec();
        d[20..24].copy_from_slice(&first[..4]); // second record repeats the first tag
    });
    assert!(codes(&bad).iter().any(|c| c == "MF160"), "{:?}", validate(&bad));
    // the weight axis name of the default instance must agree with the font's style name: rename ID 17/2
    let bad = mutate(b"OS/2", &|d: &mut Vec<u8>| {
        let sel = u16::from_be_bytes([d[62], d[63]]) | 0x20; // BOLD bit while the style says Regular
        d[62..64].copy_from_slice(&sel.to_be_bytes());
    });
    assert!(codes(&bad).iter().any(|c| c == "MF162"), "{:?}", validate(&bad));
}

#[test]
fn the_variable_font_is_named_after_its_default_instance() {
    // a SemiBold (600) default is not "Bold": it needs the typographic pair and no bold bits
    let mut font =
        var_font(600.0, &[400.0, 900.0], Kern::Classes, &[("Regular", 400.0), ("SemiBold", 600.0), ("Black", 900.0)]);
    font.names.subfamily = String::new(); // what the importer leaves: `subfamily()` would say Bold for weight >= 600
    let data = build_variable_ttf(&font, 0.5).unwrap();
    assert!(problems(&data).is_empty(), "{:?}", problems(&data));
    let names = name_records(&data);
    assert_eq!(names[&2], "Regular");
    assert_eq!(names[&17], "SemiBold");
    assert_eq!(names[&16], "Var Test");
    let f = FontRef::new(&data).unwrap();
    assert!(!f.os2().unwrap().fs_selection().contains(read_fonts::tables::os2::SelectionFlags::BOLD));
    assert_eq!(f.head().unwrap().mac_style().bits() & 1, 0);
    assert_eq!(f.os2().unwrap().us_weight_class(), 600);
}

#[test]
fn win_extent_is_returned_for_the_static_instances() {
    use myfonty_sfnt::build_variable_ttf_with_extent;
    let font = three_master();
    let (data, (asc, desc)) = build_variable_ttf_with_extent(&font, 0.5).unwrap();
    let f = FontRef::new(&data).unwrap();
    let os2 = f.os2().unwrap();
    assert_eq!((i32::from(os2.us_win_ascent()), i32::from(os2.us_win_descent())), (asc, desc));
    assert!(asc >= 800 && desc >= 200);
}
