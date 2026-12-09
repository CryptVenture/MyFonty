//! Multi-weight import: drawn masters (with deliberately incompatible drawings), synthesized
//! masters, instances. Fixtures are generated SVG folders (tight viewBoxes; cap height 70 units).

use std::path::Path;

use kurbo::{BezPath, PathEl, Shape};
use myfonty_import::{geom, import, instance_font, weight_name};
use myfonty_model::{
    Config, CornerStyle, Error, Font, InstanceConfig, KerningMode, MasterConfig, NullSink, Severity, SpacingMode,
};

const CAP: f64 = 70.0;
const XH: f64 = 50.0;

fn write(dir: &Path, name: &str, w: f64, h: f64, body: &str) {
    let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}">{body}</svg>"#);
    std::fs::write(dir.join(name), svg).unwrap();
}

fn poly(pts: &[(f64, f64)]) -> String {
    let mut d = String::new();
    for (i, (x, y)) in pts.iter().enumerate() {
        d.push_str(&format!("{}{x},{y} ", if i == 0 { "M" } else { "L" }));
    }
    format!(r#"<path d="{d}Z"/>"#)
}

/// How a master's drawing differs from the plain one.
#[derive(Clone, Copy, Default)]
struct Quirks {
    /// Rotate the `H` outline so it starts at another vertex.
    h_start: usize,
    /// Add a redundant node in the middle of `I`'s left edge.
    i_extra_node: bool,
    /// Draw the ring `o` inner contour first and start the arcs at the top.
    o_reversed_order: bool,
    /// Leave out the `T`.
    no_t: bool,
    /// Add a glyph the base does not have.
    extra_glyph: bool,
    /// Draw `E` with an unrelated contour structure (two contours).
    e_broken: bool,
}

/// Write a letter set with vertical stem `s` and bar thickness `b` (SVG units; 1 unit = 10 font units).
fn fixture(dir: &Path, s: f64, b: f64, q: Quirks) {
    std::fs::create_dir_all(dir).unwrap();
    let h = CAP;
    // H
    let w = 40.0 + 2.0 * s;
    let mut hp = vec![
        (0.0, 0.0),
        (s, 0.0),
        (s, h / 2.0 - b / 2.0),
        (w - s, h / 2.0 - b / 2.0),
        (w - s, 0.0),
        (w, 0.0),
        (w, h),
        (w - s, h),
        (w - s, h / 2.0 + b / 2.0),
        (s, h / 2.0 + b / 2.0),
        (s, h),
        (0.0, h),
    ];
    hp.rotate_left(q.h_start);
    write(dir, "H.svg", w, h, &poly(&hp));
    // I
    let ip = if q.i_extra_node {
        vec![(0.0, 0.0), (s, 0.0), (s, h), (0.0, h), (0.0, h / 2.0)]
    } else {
        vec![(0.0, 0.0), (s, 0.0), (s, h), (0.0, h)]
    };
    write(dir, "I.svg", s, h, &poly(&ip));
    // l (ascender: slightly taller)
    write(dir, "l.svg", s, 74.0, &poly(&[(0.0, 0.0), (s, 0.0), (s, 74.0), (0.0, 74.0)]));
    // T
    if !q.no_t {
        let w = 36.0 + s;
        let c = w / 2.0;
        write(
            dir,
            "T.svg",
            w,
            h,
            &poly(&[
                (0.0, 0.0),
                (w, 0.0),
                (w, b),
                (c + s / 2.0, b),
                (c + s / 2.0, h),
                (c - s / 2.0, h),
                (c - s / 2.0, b),
                (0.0, b),
            ]),
        );
    }
    // E (flat caps give the cap-height reference together with H, I, T)
    if q.e_broken {
        let w = 30.0 + s;
        write(
            dir,
            "E.svg",
            w,
            h,
            &format!(
                "{}{}",
                poly(&[(0.0, 0.0), (s, 0.0), (s, h), (0.0, h)]),
                poly(&[(s + 4.0, 0.0), (w, 0.0), (w, b), (s + 4.0, b)])
            ),
        );
    } else {
        let w = 30.0 + s;
        write(
            dir,
            "E.svg",
            w,
            h,
            &poly(&[
                (0.0, 0.0),
                (w, 0.0),
                (w, b),
                (s, b),
                (s, h / 2.0 - b / 2.0),
                (w - 6.0, h / 2.0 - b / 2.0),
                (w - 6.0, h / 2.0 + b / 2.0),
                (s, h / 2.0 + b / 2.0),
                (s, h - b),
                (w, h - b),
                (w, h),
                (0.0, h),
            ]),
        );
    }
    // x (flat x-height rectangle shape with a notch so it has 4 contour nodes more than a box)
    write(dir, "x.svg", 30.0 + s, XH, &poly(&[(0.0, 0.0), (30.0 + s, 0.0), (30.0 + s, XH), (0.0, XH)]));
    // o: a ring (outer + inner ellipse, even-odd)
    let (ow, oh) = (34.0 + 2.0 * s, XH);
    let (rx, ry) = (ow / 2.0, oh / 2.0);
    let (ix, iy) = (rx - s, ry - b);
    let outer = format!("M0,{ry} A{rx},{ry} 0 1 0 {ow},{ry} A{rx},{ry} 0 1 0 0,{ry} Z");
    let outer_top = format!("M{rx},0 A{rx},{ry} 0 1 0 {rx},{oh} A{rx},{ry} 0 1 0 {rx},0 Z");
    let inner = format!("M{s},{ry} A{ix},{iy} 0 1 0 {},{ry} A{ix},{iy} 0 1 0 {s},{ry} Z", ow - s);
    let inner_top = format!("M{rx},{b} A{ix},{iy} 0 1 0 {rx},{} A{ix},{iy} 0 1 0 {rx},{b} Z", oh - b);
    let d = if q.o_reversed_order { format!("{inner_top} {outer_top}") } else { format!("{outer} {inner}") };
    write(dir, "o.svg", ow, oh, &format!(r#"<path fill-rule="evenodd" d="{d}"/>"#));
    if q.extra_glyph {
        write(dir, "z.svg", 30.0, XH, &poly(&[(0.0, 0.0), (30.0, 0.0), (30.0, XH), (0.0, XH)]));
    }
}

struct Fx {
    _tmp: tempfile::TempDir,
    base: std::path::PathBuf,
    light: std::path::PathBuf,
    bold: std::path::PathBuf,
}

fn drawn_fixture(light: Quirks, bold: Quirks) -> Fx {
    let tmp = tempfile::tempdir().unwrap();
    let (base, l, b) = (tmp.path().join("regular"), tmp.path().join("light"), tmp.path().join("bold"));
    fixture(&base, 9.0, 8.0, Quirks::default());
    fixture(&l, 6.0, 5.5, light);
    fixture(&b, 14.0, 12.0, bold);
    Fx { _tmp: tmp, base, light: l, bold: b }
}

fn base_cfg(dir: &Path) -> Config {
    let mut c = Config::default();
    c.input.dir = dir.to_path_buf();
    c.output.timestamp = Some(1_700_000_000);
    c.spacing.kerning = KerningMode::Off;
    c
}

fn drawn_cfg(fx: &Fx) -> Config {
    let mut c = base_cfg(&fx.base);
    c.masters = vec![
        MasterConfig { name: "Light".into(), weight: 300, dir: Some(fx.light.clone()), grow: None },
        MasterConfig { name: "Bold".into(), weight: 700, dir: Some(fx.bold.clone()), grow: None },
    ];
    c
}

fn glyph(f: &Font, c: char) -> (usize, &myfonty_model::Glyph) {
    let i = f.glyphs.iter().position(|g| g.codepoints.contains(&c)).unwrap_or_else(|| panic!("no glyph {c:?}"));
    (i, &f.glyphs[i])
}

fn codes(r: &myfonty_import::ImportResult, code: &str) -> Vec<String> {
    r.diagnostics.iter().filter(|d| d.code == code).map(|d| d.message.clone()).collect()
}

fn structure(p: &BezPath) -> Vec<u8> {
    p.elements()
        .iter()
        .map(|e| match e {
            PathEl::MoveTo(_) => 0,
            PathEl::LineTo(_) => 1,
            PathEl::QuadTo(..) => 2,
            PathEl::CurveTo(..) => 3,
            PathEl::ClosePath => 4,
        })
        .collect()
}

fn assert_compatible(f: &Font) {
    let v = f.variation.as_ref().expect("variation");
    for m in &v.masters {
        assert_eq!(m.glyphs.len(), f.glyphs.len());
        for (g, mg) in f.glyphs.iter().zip(&m.glyphs) {
            assert_eq!(structure(&g.outline), structure(&mg.outline), "glyph {} in master {}", g.name, m.name);
        }
    }
}

/// Width of the ink at height `y` (font units), first run.
fn run_width(p: &BezPath, y: f64) -> f64 {
    let cs = geom::contours_of(p);
    let mut xs = Vec::new();
    for c in &cs {
        let poly = c.polygon(0.1);
        for i in 0..poly.len() {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            if (a.y <= y) != (b.y <= y) {
                xs.push(a.x + (y - a.y) / (b.y - a.y) * (b.x - a.x));
            }
        }
    }
    xs.sort_by(f64::total_cmp);
    xs[1] - xs[0]
}

// ---------------------------------------------------------------------------------------------
// drawn masters
// ---------------------------------------------------------------------------------------------

#[test]
fn drawn_masters_are_repaired_and_compatible() {
    let light = Quirks { h_start: 5, i_extra_node: true, ..Quirks::default() };
    let bold = Quirks { h_start: 3, o_reversed_order: true, ..Quirks::default() };
    let fx = drawn_fixture(light, bold);
    let r = import(&drawn_cfg(&fx), &NullSink).unwrap();
    let f = &r.font;
    let v = f.variation.as_ref().unwrap();
    assert_eq!(v.axes.len(), 1);
    assert_eq!(
        (v.axes[0].tag.as_str(), v.axes[0].min, v.axes[0].default, v.axes[0].max),
        ("wght", 300.0, 400.0, 700.0)
    );
    assert_eq!(v.masters.iter().map(|m| m.location).collect::<Vec<_>>(), [300.0, 700.0]);
    assert!(v.masters.iter().all(|m| !m.synthetic));
    assert_compatible(f);
    assert!(codes(&r, "MF072").is_empty(), "no glyph should be held flat: {:?}", codes(&r, "MF072"));
    assert!(codes(&r, "MF073").iter().any(|m| m.contains("repaired")), "repairs are summarised");
    // Stems follow the drawings: I is 6 / 9 / 14 units wide at scale 10.
    let (gi, _) = glyph(f, 'I');
    let w = |p: &BezPath| p.bounding_box().width();
    assert!((w(&v.masters[0].glyphs[gi].outline) - 60.0).abs() < 0.2);
    assert!((w(&f.glyphs[gi].outline) - 90.0).abs() < 0.2);
    assert!((w(&v.masters[1].glyphs[gi].outline) - 140.0).abs() < 0.2);
    // The heavier H interpolates from the repaired outline: the stem at mid height.
    let (hi, _) = glyph(f, 'H');
    let stem = |p: &BezPath| run_width(p, 100.0);
    assert!((stem(&v.masters[1].glyphs[hi].outline) - 140.0).abs() < 0.5);
    assert!((stem(&v.masters[0].glyphs[hi].outline) - 60.0).abs() < 0.5);
    let mid = instance_font(f, "Mid", 550.0).unwrap();
    assert!((stem(&mid.glyphs[hi].outline) - 115.0).abs() < 0.6, "{}", stem(&mid.glyphs[hi].outline));
    // The ring keeps its counter: three weights, same two contours.
    let (oi, _) = glyph(f, 'o');
    for p in [&f.glyphs[oi].outline, &v.masters[0].glyphs[oi].outline, &v.masters[1].glyphs[oi].outline] {
        assert_eq!(geom::contours_of(p).len(), 2);
    }
}

#[test]
fn instance_at_a_master_weight_reproduces_the_master() {
    let fx = drawn_fixture(Quirks::default(), Quirks::default());
    let r = import(&drawn_cfg(&fx), &NullSink).unwrap();
    let v = r.font.variation.as_ref().unwrap();
    for m in &v.masters {
        let s = instance_font(&r.font, &m.name, m.location).unwrap();
        for (g, mg) in s.glyphs.iter().zip(&m.glyphs) {
            assert_eq!(g.outline, mg.outline);
            assert_eq!(g.advance, mg.advance);
        }
        assert_eq!(s.kerning, m.kerning);
        assert_eq!(s.names.subfamily, m.name);
        assert_eq!(s.style.weight, m.location as u16);
        assert!(s.variation.is_none());
    }
    let reg = instance_font(&r.font, "Regular", 400.0).unwrap();
    for (a, b) in reg.glyphs.iter().zip(&r.font.glyphs) {
        assert_eq!(a.outline, b.outline);
        assert_eq!(a.advance, b.advance);
    }
    // clamping
    let below = instance_font(&r.font, "X", 1.0).unwrap();
    assert_eq!(below.glyphs[3].outline, v.masters[0].glyphs[3].outline);
    let above = instance_font(&r.font, "X", 1000.0).unwrap();
    assert_eq!(above.glyphs[3].advance, v.masters[1].glyphs[3].advance);
    // midpoints interpolate advances too, at the calibrated position (`avar`), not the arithmetic middle
    let (hi, _) = glyph(&r.font, 'H');
    let mid = instance_font(&r.font, "m", 550.0).unwrap();
    let (a, b) = (v.axes[0].default, v.masters[1].location);
    let t = f64::from((v.tuning.design_weight(550.0) - a) / (b - a));
    assert!((0.45..0.56).contains(&t) && t != 0.5, "{t}");
    let expect = f64::from(r.font.glyphs[hi].advance) * (1.0 - t) + f64::from(v.masters[1].glyphs[hi].advance) * t;
    assert!((f64::from(mid.glyphs[hi].advance) - expect).abs() <= 0.5);
}

#[test]
fn glyphs_missing_incompatible_or_extra_are_reported_and_held_flat() {
    let bold = Quirks { no_t: true, extra_glyph: true, e_broken: true, ..Quirks::default() };
    let fx = drawn_fixture(Quirks::default(), bold);
    let r = import(&drawn_cfg(&fx), &NullSink).unwrap();
    let f = &r.font;
    let v = f.variation.as_ref().unwrap();
    assert_compatible(f);
    let bold_m = v.masters.iter().find(|m| m.name == "Bold").unwrap();
    let diag =
        |code: &str, glyph: &str| r.diagnostics.iter().find(|d| d.code == code && d.glyph.as_deref() == Some(glyph));
    let (ti, tg) = glyph(f, 'T');
    assert!(diag("MF071", &tg.name).is_some(), "missing T: MF071");
    assert_eq!(bold_m.glyphs[ti].outline, tg.outline, "held at the base outline");
    assert_eq!(bold_m.glyphs[ti].advance, tg.advance);
    let (ei, eg) = glyph(f, 'E');
    let d = diag("MF072", &eg.name).expect("broken E: MF072");
    assert_eq!(d.severity, Severity::Warning);
    assert!(d.message.contains("contour count"), "{}", d.message);
    assert_eq!(bold_m.glyphs[ei].outline, eg.outline);
    assert!(codes(&r, "MF074").iter().any(|m| m.contains('z')), "extra glyph z is reported");
    assert!(f.glyphs.iter().all(|g| g.codepoints != vec!['z']), "extra glyph is not added");
    // Light is untouched by Bold's problems.
    let (hi, _) = glyph(f, 'H');
    assert_ne!(v.masters[0].glyphs[hi].outline, f.glyphs[hi].outline);
}

#[test]
fn repair_messages_are_capped() {
    // 40 copies of a glyph each needing a start-point repair would flood without a cap.
    let tmp = tempfile::tempdir().unwrap();
    let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    for i in 0..40u32 {
        let name = format!("U+{:04X}.svg", 0x4E00 + i);
        write(&a, &name, 20.0, 70.0, &poly(&[(0.0, 0.0), (20.0, 0.0), (20.0, 70.0), (0.0, 70.0)]));
        write(&b, &name, 24.0, 70.0, &poly(&[(24.0, 70.0), (0.0, 70.0), (0.0, 0.0), (24.0, 0.0)]));
    }
    write(&a, "H.svg", 20.0, 70.0, &poly(&[(0.0, 0.0), (20.0, 0.0), (20.0, 70.0), (0.0, 70.0)]));
    write(&b, "H.svg", 24.0, 70.0, &poly(&[(0.0, 0.0), (24.0, 0.0), (24.0, 70.0), (0.0, 70.0)]));
    let mut c = base_cfg(&a);
    c.masters = vec![MasterConfig { name: "Bold".into(), weight: 700, dir: Some(b), grow: None }];
    let r = import(&c, &NullSink).unwrap();
    let n = codes(&r, "MF073").len();
    assert!((2..=25).contains(&n), "summary + at most ~20 details + total, got {n}");
}

// ---------------------------------------------------------------------------------------------
// configuration
// ---------------------------------------------------------------------------------------------

fn base_only() -> (tempfile::TempDir, Config) {
    let tmp = tempfile::tempdir().unwrap();
    fixture(tmp.path(), 9.0, 8.0, Quirks::default());
    let c = base_cfg(tmp.path());
    (tmp, c)
}

fn cfg_error(c: &Config) -> String {
    match import(c, &NullSink) {
        Err(Error::Config(m)) => m,
        Err(e) => panic!("expected a config error, got {e}"),
        Ok(_) => panic!("expected a config error"),
    }
}

#[test]
fn bad_master_and_instance_configs_are_config_errors() {
    let (_t, base) = base_only();
    let m = |name: &str, w: u16| MasterConfig { name: name.into(), weight: w, dir: None, grow: None };
    let with = |ms: Vec<MasterConfig>| Config { masters: ms, ..base.clone() };
    assert!(cfg_error(&with(vec![m("A", 0)])).contains("1..=1000"));
    assert!(cfg_error(&with(vec![m("A", 1001)])).contains("1..=1000"));
    assert!(cfg_error(&with(vec![m("A", 400)])).contains("already used"), "same weight as the base");
    assert!(cfg_error(&with(vec![m("A", 300), m("B", 300)])).contains("weight 300"));
    assert!(cfg_error(&with(vec![m("Bold", 700), m("bold", 800)])).contains("name"));
    assert!(cfg_error(&with(vec![m("Regular", 700)])).contains("name"), "the base is called Regular");
    let mut missing = m("Bold", 700);
    missing.dir = Some("/definitely/not/here".into());
    assert!(cfg_error(&with(vec![missing])).contains("does not exist"));
    let mut grow_dir = m("Bold", 700);
    grow_dir.dir = Some(base.input.dir.clone());
    assert!(cfg_error(&with(vec![grow_dir])).contains("base folder"));
    let mut grow = m("Bold", 700);
    grow.grow = Some(f32::NAN);
    assert!(cfg_error(&with(vec![grow])).contains("grow"));
    let mut c = with(vec![m("Bold", 700)]);
    c.instances = vec![InstanceConfig { name: "Heavy".into(), weight: 700 }];
    assert!(cfg_error(&c).contains("already the weight"));
    c.instances =
        vec![InstanceConfig { name: "A".into(), weight: 500 }, InstanceConfig { name: "B".into(), weight: 500 }];
    assert!(cfg_error(&c).contains("another instance"));
    c.instances = vec![InstanceConfig { name: "Bold".into(), weight: 500 }];
    assert!(cfg_error(&c).contains("name"));
    c.instances.clear();
    c.synthesis.miter_limit = 0.5;
    assert!(cfg_error(&c).contains("miter_limit"));
    c.synthesis.miter_limit = 4.0;
    c.synthesis.contrast = Some(1.5);
    assert!(cfg_error(&c).contains("contrast"));
}

#[test]
fn out_of_range_instances_are_dropped_with_mf077() {
    let (_t, mut c) = base_only();
    c.masters = vec![MasterConfig { name: "Bold".into(), weight: 700, dir: None, grow: None }];
    c.instances = vec![
        InstanceConfig { name: "Medium".into(), weight: 500 },
        InstanceConfig { name: "Thin".into(), weight: 100 },
        InstanceConfig { name: "Black".into(), weight: 900 },
    ];
    let r = import(&c, &NullSink).unwrap();
    let v = r.font.variation.as_ref().unwrap();
    let names: Vec<_> = v.instances.iter().map(|i| (i.name.as_str(), i.weight)).collect();
    assert_eq!(names, [("Regular", 400.0), ("Medium", 500.0), ("Bold", 700.0)]);
    assert_eq!(codes(&r, "MF077").len(), 2);
    assert!(r.diagnostics.iter().filter(|d| d.code == "MF077").all(|d| d.severity == Severity::Warning));
}

#[test]
fn no_masters_means_no_variation_and_unchanged_outlines() {
    let (_t, c) = base_only();
    let plain = import(&c, &NullSink).unwrap();
    assert!(plain.font.variation.is_none());
    let mut with = c.clone();
    with.masters = vec![MasterConfig { name: "Bold".into(), weight: 700, dir: None, grow: None }];
    let multi = import(&with, &NullSink).unwrap();
    for (a, b) in plain.font.glyphs.iter().zip(&multi.font.glyphs) {
        assert_eq!(a.advance, b.advance);
        let (aa, ba) = (a.outline.area(), b.outline.area());
        assert!((aa - ba).abs() < 1e-6, "{}: default master shape unchanged", a.name);
    }
    assert_eq!(plain.font.kerning, multi.font.kerning);
}

#[test]
fn standard_weight_names() {
    assert_eq!(weight_name(400), "Regular");
    assert_eq!(weight_name(700), "Bold");
    assert_eq!(weight_name(100), "Thin");
    assert_eq!(weight_name(900), "Black");
    assert_eq!(weight_name(1000), "ExtraBlack");
}

// ---------------------------------------------------------------------------------------------
// synthesis
// ---------------------------------------------------------------------------------------------

fn synth_cfg(dir: &Path, weights: &[(&str, u16)]) -> Config {
    let mut c = base_cfg(dir);
    c.masters =
        weights.iter().map(|(n, w)| MasterConfig { name: (*n).into(), weight: *w, dir: None, grow: None }).collect();
    c
}

fn bbox(g: &myfonty_model::Glyph) -> kurbo::Rect {
    g.outline.bounding_box()
}

#[test]
fn synthesized_stem_matches_the_calibration_target() {
    let (t, _) = base_only();
    let c = synth_cfg(t.path(), &[("Light", 300), ("Bold", 700), ("Black", 900)]);
    let r = import(&c, &NullSink).unwrap();
    let f = &r.font;
    let v = f.variation.as_ref().unwrap();
    assert_compatible(f);
    assert!(v.masters.iter().all(|m| m.synthetic));
    let (ii, ig) = glyph(f, 'I');
    let base_stem = bbox(ig).width();
    assert!((base_stem - 90.0).abs() < 0.2);
    for m in &v.masters {
        let ratio =
            myfonty_import::synth::stem_multiplier(m.location as f64) / myfonty_import::synth::stem_multiplier(400.0);
        let target = base_stem * ratio;
        let got = m.glyphs[ii].outline.bounding_box().width();
        assert!((got - target).abs() < 0.03 * target, "{}: stem {got:.1} vs target {target:.1}", m.name);
    }
    // monotone in weight
    let ws: Vec<f64> = v.masters.iter().map(|m| m.glyphs[ii].outline.bounding_box().width()).collect();
    assert!(ws[0] < base_stem && base_stem < ws[1] && ws[1] < ws[2], "{ws:?}");
    assert!(codes(&r, "MF075").iter().any(|m| m.contains("Bold")));
}

#[test]
fn grow_overrides_the_calibration() {
    let (t, _) = base_only();
    let mut c = synth_cfg(t.path(), &[("Bold", 700)]);
    c.masters[0].grow = Some(10.0);
    let r = import(&c, &NullSink).unwrap();
    let (ii, ig) = glyph(&r.font, 'I');
    let got = r.font.variation.as_ref().unwrap().masters[0].glyphs[ii].outline.bounding_box().width();
    assert!((got - (bbox(ig).width() + 20.0)).abs() < 0.2);
}

#[test]
fn synthesized_heights_stay_put_with_keep_heights() {
    let (t, _) = base_only();
    let c = synth_cfg(t.path(), &[("Light", 300), ("Bold", 700), ("Black", 900)]);
    let r = import(&c, &NullSink).unwrap();
    let f = &r.font;
    for m in &f.variation.as_ref().unwrap().masters {
        for ch in ['H', 'I', 'l', 'x', 'o', 'E', 'T'] {
            let (i, g) = glyph(f, ch);
            let (a, b) = (bbox(g), m.glyphs[i].outline.bounding_box());
            assert!((a.y0 - b.y0).abs() <= 1.0 && (a.y1 - b.y1).abs() <= 1.0, "{ch} in {}: {a:?} vs {b:?}", m.name);
        }
    }
    // Without keep_heights flat glyphs grow taller.
    let mut c2 = c.clone();
    c2.synthesis.keep_heights = false;
    let r2 = import(&c2, &NullSink).unwrap();
    let (i, g) = glyph(&r2.font, 'H');
    let b = r2.font.variation.as_ref().unwrap().masters[1].glyphs[i].outline.bounding_box();
    assert!(b.y1 > bbox(g).y1 + 3.0);
}

#[test]
fn counters_never_close_even_when_pushed() {
    let (t, _) = base_only();
    let mut c = synth_cfg(t.path(), &[("Black", 1000)]);
    c.synthesis.strength = 4.0;
    let r = import(&c, &NullSink).unwrap();
    let f = &r.font;
    let m = &f.variation.as_ref().unwrap().masters[0];
    let (oi, og) = glyph(f, 'o');
    let base_counter =
        geom::contours_of(&og.outline).iter().map(|c| c.bbox()).min_by(|a, b| a.area().total_cmp(&b.area())).unwrap();
    let cs = geom::contours_of(&m.glyphs[oi].outline);
    let counter = cs.iter().map(|c| c.bbox()).min_by(|a, b| a.area().total_cmp(&b.area())).unwrap();
    assert!(counter.width() >= 24.0, "counter width {} (base {})", counter.width(), base_counter.width());
    assert!(counter.height() >= 24.0 || counter.height() >= 0.2 * base_counter.height(), "height {}", counter.height());
    assert!(codes(&r, "MF076").iter().any(|m| m.contains("Black")), "clamping is reported");
    // No outline inversion: every contour keeps its winding.
    for (a, b) in geom::contours_of(&og.outline).iter().zip(&cs) {
        assert!(a.area() * b.area() > 0.0);
    }
}

#[test]
fn thin_strokes_never_invert() {
    let (t, _) = base_only();
    let mut c = synth_cfg(t.path(), &[("Thin", 1)]);
    c.synthesis.strength = 4.0;
    let r = import(&c, &NullSink).unwrap();
    let f = &r.font;
    let m = &f.variation.as_ref().unwrap().masters[0];
    for g in f.glyphs.iter().filter(|g| !g.outline.elements().is_empty()) {
        let (i, _) = f.glyph_by_name(&g.name).map(|(i, g)| (i as usize, g)).unwrap();
        let (a, b) = (geom::contours_of(&g.outline), geom::contours_of(&m.glyphs[i].outline));
        for (x, y) in a.iter().zip(&b) {
            assert!(x.area() * y.area() > 0.0, "{}: contour inverted", g.name);
            assert!(y.area().abs() > 0.1 * x.area().abs() || x.area().abs() < 1.0, "{}: stroke vanished", g.name);
        }
    }
}

#[test]
fn respace_false_widens_the_advance_by_the_growth() {
    let (t, _) = base_only();
    let mut c = synth_cfg(t.path(), &[("Bold", 700)]);
    c.masters[0].grow = Some(12.0);
    c.synthesis.respace = false;
    let r = import(&c, &NullSink).unwrap();
    let f = &r.font;
    let (i, g) = glyph(f, 'I');
    let m = &f.variation.as_ref().unwrap().masters[0];
    assert_eq!(m.glyphs[i].advance, g.advance + 24);
    // bearings are kept: the ink starts at the same x
    assert!((m.glyphs[i].outline.bounding_box().x0 - bbox(g).x0).abs() < 0.02);
}

#[test]
fn respace_true_runs_the_spacing_engine() {
    let (t, _) = base_only();
    let mut c = synth_cfg(t.path(), &[("Bold", 700)]);
    c.spacing.mode = SpacingMode::Auto;
    let r = import(&c, &NullSink).unwrap();
    let f = &r.font;
    let m = &f.variation.as_ref().unwrap().masters[0];
    let (i, g) = glyph(f, 'H');
    let (b0, b1) = (bbox(g), m.glyphs[i].outline.bounding_box());
    let (adv0, adv1) = (f64::from(g.advance), f64::from(m.glyphs[i].advance));
    let (lsb0, lsb1) = (b0.x0, b1.x0);
    // the heavier H is wider, so is its advance; bearings stay sane (not collapsing, not exploding)
    assert!(adv1 > adv0);
    assert!(lsb1 > 0.4 * lsb0 && lsb1 < 1.6 * lsb0, "lsb {lsb0} -> {lsb1}");
    assert!((adv1 - b1.x1 - lsb1).abs() > 0.0 && adv1 - b1.x1 > 0.0);
}

#[test]
fn round_and_bevel_corners_keep_the_default_master() {
    let (t, c) = base_only();
    let plain = import(&c, &NullSink).unwrap();
    for style in [CornerStyle::Round, CornerStyle::Bevel] {
        let mut c = synth_cfg(t.path(), &[("Bold", 700)]);
        c.synthesis.corners = style;
        let r = import(&c, &NullSink).unwrap();
        assert_compatible(&r.font);
        for (a, b) in plain.font.glyphs.iter().zip(&r.font.glyphs) {
            assert!((a.outline.area() - b.outline.area()).abs() < 1e-6, "{}: default shape unchanged", a.name);
        }
        let (i, g) = glyph(&r.font, 'I');
        let m = &r.font.variation.as_ref().unwrap().masters[0];
        // the grown I is not a plain rectangle any more: corners are cut / rounded
        let (miter_area, area) = (m.glyphs[i].outline.bounding_box().area(), m.glyphs[i].outline.area().abs());
        assert!(area < miter_area - 1.0, "{style:?}: area {area} < bbox {miter_area}");
        assert!(geom::contours_of(&m.glyphs[i].outline)[0].len() > geom::contours_of(&g.outline)[0].len() - 1);
    }
}

#[test]
fn drawn_and_synthesized_masters_can_be_mixed() {
    let fx = drawn_fixture(Quirks::default(), Quirks::default());
    let mut c = base_cfg(&fx.base);
    c.masters = vec![
        MasterConfig { name: "Light".into(), weight: 300, dir: Some(fx.light.clone()), grow: None },
        MasterConfig { name: "Black".into(), weight: 900, dir: None, grow: None },
    ];
    let r = import(&c, &NullSink).unwrap();
    let v = r.font.variation.as_ref().unwrap();
    assert_compatible(&r.font);
    assert_eq!(
        v.masters.iter().map(|m| (m.name.as_str(), m.synthetic)).collect::<Vec<_>>(),
        [("Light", false), ("Black", true)]
    );
    assert_eq!(v.instances.iter().map(|i| i.weight).collect::<Vec<_>>(), [300.0, 400.0, 900.0]);
}

#[test]
fn kerning_pairs_follow_the_base_pair_list_plus_loosening_repairs() {
    let tmp = tempfile::tempdir().unwrap();
    for (n, w, h) in [("A", 40.0, 70.0), ("V", 40.0, 70.0), ("T", 36.0, 70.0), ("o", 34.0, 50.0), ("H", 40.0, 70.0)] {
        write(tmp.path(), &format!("{n}.svg"), w, h, &poly(&[(0.0, 0.0), (w, 0.0), (w / 2.0, h)]));
    }
    // diagonal shapes (A, V as triangles) kern; make them real: A = triangle pointing up, V down
    write(tmp.path(), "V.svg", 40.0, 70.0, &poly(&[(0.0, 0.0), (40.0, 0.0), (20.0, 70.0)]));
    let mut c = base_cfg(tmp.path());
    c.spacing.kerning = KerningMode::Auto;
    c.masters = vec![MasterConfig { name: "Bold".into(), weight: 700, dir: None, grow: None }];
    let r = import(&c, &NullSink).unwrap();
    let f = &r.font;
    let m = &f.variation.as_ref().unwrap().masters[0];
    let base: std::collections::BTreeSet<_> = f.kerning.iter().map(|k| (k.left.clone(), k.right.clone())).collect();
    // Automatic values follow the base's pair list; the only pairs beyond it come from the collision
    // safety net (docs/SPACING.md 3b) and loosen (positive).
    assert!(
        m.kerning.iter().all(|k| base.contains(&(k.left.clone(), k.right.clone())) || k.value > 0),
        "union is the base list plus safety-net repairs"
    );
    assert!(m.kerning.windows(2).all(|w| (&w[0].left, &w[0].right) < (&w[1].left, &w[1].right)), "sorted");
}

// ---------------------------------------------------------------------------------------------
// determinism, performance
// ---------------------------------------------------------------------------------------------

#[test]
fn import_is_deterministic() {
    let fx = drawn_fixture(Quirks { h_start: 2, i_extra_node: true, ..Quirks::default() }, Quirks::default());
    let mut c = drawn_cfg(&fx);
    c.masters.push(MasterConfig { name: "Black".into(), weight: 900, dir: None, grow: None });
    let a = import(&c, &NullSink).unwrap();
    let b = import(&c, &NullSink).unwrap();
    let (va, vb) = (a.font.variation.unwrap(), b.font.variation.unwrap());
    assert_eq!(va, vb);
    for (x, y) in a.font.glyphs.iter().zip(&b.font.glyphs) {
        assert_eq!(x.outline, y.outline);
    }
    assert_eq!(a.diagnostics, b.diagnostics);
}

#[test]
fn a_hundred_glyph_font_synthesizes_quickly() {
    let tmp = tempfile::tempdir().unwrap();
    fixture(tmp.path(), 9.0, 8.0, Quirks::default());
    // 100 glyphs: copies of the ring and the H under private-use names
    let ring = std::fs::read_to_string(tmp.path().join("o.svg")).unwrap();
    let h = std::fs::read_to_string(tmp.path().join("H.svg")).unwrap();
    for i in 0..48u32 {
        std::fs::write(tmp.path().join(format!("U+{:04X}.svg", 0x4E00 + i)), &ring).unwrap();
        std::fs::write(tmp.path().join(format!("U+{:04X}.svg", 0x5E00 + i)), &h).unwrap();
    }
    let c = synth_cfg(tmp.path(), &[("Light", 300), ("Bold", 700)]);
    let t0 = std::time::Instant::now();
    let r = import(&c, &NullSink).unwrap();
    let dt = t0.elapsed().as_secs_f64();
    assert!(r.font.glyphs.len() >= 100);
    let limit = if cfg!(debug_assertions) { 20.0 } else { 2.0 };
    assert!(dt < limit, "synthesizing 2 masters of {} glyphs took {dt:.2}s", r.font.glyphs.len());
    // instance interpolation is fast too
    let t1 = std::time::Instant::now();
    for w in (300..=700).step_by(20) {
        let _ = instance_font(&r.font, "x", w as f32).unwrap();
    }
    assert!(t1.elapsed().as_secs_f64() < if cfg!(debug_assertions) { 10.0 } else { 1.0 });
}
