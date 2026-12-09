//! Optical spacing, kerning and size-sanity tests on synthetic glyph sets (docs/SPACING.md).

use std::path::Path;
use std::time::Instant;

use kurbo::BezPath;
use myfonty_import::spacing::{self, Profile, Side, SideMeasure};
use myfonty_import::{ImportResult, import};
use myfonty_model::{Config, GlyphOverride, KernOverride, KerningMode, NullSink, Severity, SpacingMode};

fn svg(dir: &Path, name: &str, w: f64, h: f64, d: &str) {
    let s = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}"><path d="{d}"/></svg>"#);
    std::fs::write(dir.join(name), s).unwrap();
}

fn ellipse(w: f64, h: f64) -> String {
    format!(
        "M{} 0 A{} {} 0 1 1 {} {h} A{} {} 0 1 1 {} 0z",
        w / 2.0,
        w / 2.0,
        h / 2.0,
        w / 2.0,
        w / 2.0,
        h / 2.0,
        w / 2.0
    )
}

/// Straight stems, round, diagonal and open shapes (cap height 100 svg units, x-height 70).
fn glyph_set(dir: &Path) {
    svg(dir, "U+0048.svg", 80.0, 100.0, "M0 0h20v40h40v-40h20v100h-20v-40h-40v40h-20z"); // H
    svg(dir, "U+0049.svg", 20.0, 100.0, "M0 0h20v100h-20z"); // I
    svg(dir, "U+0045.svg", 70.0, 100.0, "M0 0h70v20h-50v20h40v20h-40v20h50v20h-70z"); // E
    svg(dir, "U+004C.svg", 70.0, 100.0, "M0 0h20v80h50v20h-70z"); // L
    svg(dir, "U+005A.svg", 70.0, 100.0, "M0 0h70v20l-45 60h45v20h-70v-20l45-60h-45z"); // Z
    svg(dir, "U+0054.svg", 80.0, 100.0, "M0 0h80v20h-30v80h-20v-80h-30z"); // T
    svg(dir, "U+004F.svg", 90.0, 106.0, &ellipse(90.0, 106.0)); // O
    svg(dir, "U+0041.svg", 100.0, 100.0, "M0 100L40 0L60 0L100 100L80 100L70 75L30 75L20 100z"); // A
    svg(dir, "U+0056.svg", 100.0, 100.0, "M0 0L20 0L50 78L80 0L100 0L60 100L40 100z"); // V
    svg(dir, "U+006E.svg", 60.0, 70.0, "M0 0h60v70h-20v-50h-20v50h-20z"); // n
    svg(dir, "U+006F.svg", 70.0, 74.0, &ellipse(70.0, 74.0)); // o
}

fn cfg(dir: &Path) -> Config {
    let mut c = Config::default();
    c.input.dir = dir.to_path_buf();
    c.output.timestamp = Some(1_700_000_000);
    c
}

fn run(c: &Config) -> ImportResult {
    import(c, &NullSink).unwrap()
}

fn outline(r: &ImportResult, c: char) -> (&BezPath, f64) {
    let g = r.font.glyphs.iter().find(|g| g.codepoints.contains(&c)).unwrap();
    (&g.outline, f64::from(g.advance))
}

/// Optical gap between two neighbouring glyphs: mean over the cap zone of the facing distances,
/// each limited to `edge + depth` (the quantity the spacing stage equalises).
fn optical_gap(r: &ImportResult, a: char, b: char, depth: f64) -> f64 {
    let (oa, adv_a) = outline(r, a);
    let (ob, _) = outline(r, b);
    let step = 5.0;
    let (pa, pb) = (Profile::new(oa, step).unwrap(), Profile::new(ob, step).unwrap());
    let zone = (0.0, 700.0);
    let ra = SideMeasure::new(&pa, Side::Right, zone).unwrap();
    let lb = SideMeasure::new(&pb, Side::Left, zone).unwrap();
    let (ea, eb) = (adv_a - ra.edge, lb.edge);
    let n = ra.depth.len().min(lb.depth.len());
    let mut sum = 0.0;
    for i in 0..n {
        let da = if ra.depth[i].is_nan() { depth } else { ra.depth[i].min(depth) };
        let db = if lb.depth[i].is_nan() { depth } else { lb.depth[i].min(depth) };
        sum += ea + da + eb + db;
    }
    sum / n as f64
}

fn auto_cfg(dir: &Path) -> Config {
    let mut c = cfg(dir);
    c.spacing.kerning = KerningMode::Off;
    c
}

#[test]
fn auto_spacing_is_optically_even_and_differs_from_uniform() {
    let d = tempfile::tempdir().unwrap();
    glyph_set(d.path());
    let auto = run(&auto_cfg(d.path()));
    let mut u = auto_cfg(d.path());
    u.spacing.mode = SpacingMode::Uniform;
    let uni = run(&u);
    let depth = 0.15 * 520.0;
    let hh = optical_gap(&auto, 'H', 'H', depth);
    for (a, b, tol) in
        [('H', 'O', 0.3), ('O', 'O', 0.3), ('A', 'V', 0.4), ('T', 'A', 0.4), ('H', 'T', 0.3), ('V', 'A', 0.4)]
    {
        let g = optical_gap(&auto, a, b, depth);
        assert!((g / hh - 1.0).abs() < tol, "{a}{b}: gap {g:.1} vs HH {hh:.1}");
    }
    // Uniform spacing leaves diagonals far looser than stems.
    let (uh, uav) = (optical_gap(&uni, 'H', 'H', depth), optical_gap(&uni, 'A', 'V', depth));
    assert!(uav / uh > 1.0, "uniform AV {uav:.1} vs HH {uh:.1}");
    let (ah, aav) = (hh, optical_gap(&auto, 'A', 'V', depth));
    assert!((aav / ah - 1.0).abs() < (uav / uh - 1.0).abs(), "auto must be evener than uniform");
    // Bearings differ per glyph and the report exposes them.
    assert!(auto.spacing.glyphs.iter().any(|g| g.source == "auto"));
    let sp = |c: char| {
        let (_, adv) = outline(&auto, c);
        adv
    };
    assert!(sp('H') != sp('A'));
    let lsb = |n: &str| auto.spacing.glyphs.iter().find(|g| g.name == n).unwrap().lsb;
    assert!(
        lsb("H") > lsb("O") && lsb("O") > lsb("V"),
        "stem > round > diagonal: {} {} {}",
        lsb("H"),
        lsb("O"),
        lsb("V")
    );
    assert!(auto.diagnostics.iter().any(|d| d.code == "MF060"));
}

#[test]
fn deterministic_and_overrides_win() {
    let d = tempfile::tempdir().unwrap();
    glyph_set(d.path());
    let mut c = cfg(d.path());
    c.glyphs.insert("U+0048".into(), GlyphOverride { lsb: Some(30.0), rsb: Some(70.0), ..Default::default() });
    let (a, b) = (run(&c), run(&c));
    assert_eq!(a.font.kerning, b.font.kerning);
    let adv = |r: &ImportResult| r.font.glyphs.iter().map(|g| g.advance).collect::<Vec<_>>();
    assert_eq!(adv(&a), adv(&b));
    use kurbo::Shape;
    let (h, advh) = outline(&a, 'H');
    let bb = h.bounding_box();
    assert!((bb.x0 - 30.0).abs() < 0.02, "lsb {}", bb.x0);
    assert!((advh - (30.0 + bb.width() + 70.0)).abs() <= 0.5);
    let rec = a.spacing.glyphs.iter().find(|g| g.name == "H").unwrap();
    assert_eq!(rec.source, "override");
}

#[test]
fn looseness_and_tracking_scale_bearings() {
    let d = tempfile::tempdir().unwrap();
    glyph_set(d.path());
    let base = run(&auto_cfg(d.path()));
    let mut c = auto_cfg(d.path());
    c.spacing.looseness = 1.3;
    let loose = run(&c);
    assert!(loose.spacing.median_lsb > base.spacing.median_lsb);
    let mut c = auto_cfg(d.path());
    c.spacing.tracking = 10;
    let tracked = run(&c);
    assert!((tracked.spacing.median_lsb - base.spacing.median_lsb - 10.0).abs() <= 1.0);
}

#[test]
fn kerning_auto_classic_pairs_and_merge() {
    let d = tempfile::tempdir().unwrap();
    glyph_set(d.path());
    let r = run(&cfg(d.path()));
    let get = |r: &ImportResult, a: &str, b: &str| {
        r.font.kerning.iter().find(|k| k.left == a && k.right == b).map(|k| k.value)
    };
    let av = get(&r, "A", "V").expect("AV is kerned");
    assert!((-300..0).contains(&av));
    assert!(get(&r, "T", "A").is_some_and(|v| v < 0));
    assert!(get(&r, "H", "H").is_none(), "stems need no kerning");
    assert_eq!(r.font.kerning, {
        let mut s = r.font.kerning.clone();
        s.sort_by(|a, b| (&a.left, &a.right).cmp(&(&b.left, &b.right)));
        s
    });
    assert!(r.diagnostics.iter().any(|d| d.code == "MF062"));
    // Manual pairs: replace, remove (0), unknown glyph.
    let mut c = cfg(d.path());
    c.kerning = vec![
        KernOverride { left: "A".into(), right: "V".into(), value: -111 },
        KernOverride { left: "U+0054".into(), right: "A".into(), value: 0 },
        KernOverride { left: "Q".into(), right: "A".into(), value: -20 },
        KernOverride { left: "H".into(), right: "I".into(), value: 12 },
    ];
    let m = run(&c);
    assert_eq!(get(&m, "A", "V"), Some(-111));
    assert_eq!(get(&m, "T", "A"), None);
    assert_eq!(get(&m, "H", "I"), Some(12));
    assert!(m.diagnostics.iter().any(|d| d.code == "MF061" && d.severity == Severity::Warning));
    // kerning = off still writes manual pairs only.
    c.spacing.kerning = KerningMode::Off;
    let o = run(&c);
    assert_eq!(o.font.kerning.len(), 2);
}

#[test]
fn mislabeled_sizes_warn_but_normal_sets_do_not() {
    let d = tempfile::tempdir().unwrap();
    glyph_set(d.path());
    let clean = run(&cfg(d.path()));
    assert!(!clean.diagnostics.iter().any(|d| d.code == "MF063"), "{:?}", clean.diagnostics);
    // A ")" as wide as it is tall.
    svg(d.path(), "U+0029.svg", 100.0, 100.0, "M0 0h100v100h-100z");
    let r = run(&cfg(d.path()));
    assert!(r.diagnostics.iter().any(|d| d.code == "MF063" && d.glyph.as_deref() == Some("parenright")));
}

#[test]
fn a_semicolon_with_a_descending_tail_is_not_flagged_but_a_runaway_one_is() {
    let d = tempfile::tempdir().unwrap();
    glyph_set(d.path());
    // Dot at x-height plus a tail below the baseline: about as tall as a capital.
    svg(d.path(), "U+003B.svg", 20.0, 95.0, "M0 0h20v20h-20zM0 60h20v35h-20z");
    let ok = run(&cfg(d.path()));
    assert!(
        !ok.diagnostics.iter().any(|g| g.code == "MF063" && g.glyph.as_deref() == Some("semicolon")),
        "{:?}",
        ok.diagnostics
    );
    // Twice a capital is clearly the wrong artwork.
    svg(d.path(), "U+003B.svg", 20.0, 220.0, "M0 0h20v20h-20zM0 180h20v40h-20z");
    let bad = run(&cfg(d.path()));
    assert!(bad.diagnostics.iter().any(|g| g.code == "MF063" && g.glyph.as_deref() == Some("semicolon")));
}

#[test]
fn performance_500_glyphs() {
    let mut path = BezPath::new();
    path.move_to((0.0, 0.0));
    path.curve_to((60.0, 0.0), (60.0, 520.0), (0.0, 520.0));
    path.line_to((120.0, 700.0));
    path.line_to((200.0, 0.0));
    path.close_path();
    let cfg = myfonty_model::SpacingConfig::default();
    let ctx = spacing::Ctx::new(&cfg, 1000.0, 520.0, 700.0);
    let t = Instant::now();
    let cat = spacing::categorize(Some('n'));
    for _ in 0..500 {
        let p = Profile::new(&path, ctx.step).unwrap();
        assert!(spacing::measure(&p, cat, &ctx).is_some());
    }
    assert!(t.elapsed().as_secs_f64() < 3.0, "{:?}", t.elapsed());
}
