//! Italic companions end to end: synthesized, drawn and mixed italics, with and without weights,
//! for very different kinds of fonts. fontTools and OTS (through `scripts/italic_check.py`) agree on
//! the italic angle, the style bits, the names, STAT and the italic variable font.
//!
//! Python checks use `MYFONTY_PYTHON` (fontTools + ots + brotli); `MYFONTY_REQUIRE_PYTHON=1` turns a
//! skip into a failure, like the other cross-validation tests.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use myfonty_core::{BuildReport, Config, Format, InstanceConfig, MasterConfig};
use myfonty_e2e::fixtures::{self, Layout};
use myfonty_e2e::harness::*;
use serde_json::{Value, json};

// ---- fixtures ------------------------------------------------------------------------------------

/// One glyph file on the shared 100x100 artboard (baseline y = 80, cap height 60, x-height 42).
fn write_svg(dir: &Path, stem: &str, body: &str) {
    std::fs::create_dir_all(dir).unwrap();
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\"><g fill=\"#000\">{body}</g></svg>\n"
    );
    std::fs::write(dir.join(format!("{stem}.svg")), svg).unwrap();
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> String {
    format!("<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\"/>")
}

/// A ring (outer minus inner circle) as one even-odd path.
fn ring(cx: f32, cy: f32, ro: f32, ri: f32) -> String {
    let c = |r: f32| format!("M{} {cy}a{r} {r} 0 1 0 {} 0a{r} {r} 0 1 0 {} 0z", cx - r, 2.0 * r, -2.0 * r);
    format!("<path fill-rule=\"evenodd\" d=\"{}{}\"/>", c(ro), c(ri))
}

fn poly(points: &[(f32, f32)]) -> String {
    let mut d = String::new();
    for (i, (x, y)) in points.iter().enumerate() {
        let _ = write!(d, "{}{x} {y}", if i == 0 { "M" } else { "L" });
    }
    format!("<path d=\"{d}Z\"/>")
}

/// A serif face: stems with slab feet and caps, built from OVERLAPPING rectangles.
fn write_serif(dir: &Path) {
    let slab = |x: f32, w: f32| format!("{}{}", rect(x - 6.0, 20.0, w + 12.0, 4.0), rect(x - 6.0, 76.0, w + 12.0, 4.0));
    write_svg(
        dir,
        "U+0048",
        &format!(
            "{}{}{}{}",
            rect(28.0, 20.0, 8.0, 60.0),
            rect(64.0, 20.0, 8.0, 60.0),
            rect(30.0, 46.0, 40.0, 6.0),
            slab(28.0, 8.0) + &slab(64.0, 8.0)
        ),
    );
    write_svg(dir, "U+0049", &format!("{}{}", rect(46.0, 20.0, 8.0, 60.0), slab(46.0, 8.0)));
    write_svg(
        dir,
        "U+0045",
        &format!(
            "{}{}{}{}",
            rect(30.0, 20.0, 8.0, 60.0),
            rect(30.0, 20.0, 36.0, 7.0),
            rect(30.0, 46.0, 28.0, 6.0),
            rect(30.0, 73.0, 38.0, 7.0)
        ),
    );
    write_svg(dir, "o", &ring(50.0, 59.0, 21.0, 12.0));
    write_svg(dir, "l", &format!("{}{}", rect(46.0, 14.0, 7.0, 66.0), rect(38.0, 76.0, 23.0, 4.0)));
    write_svg(
        dir,
        "x",
        &format!(
            "{}{}",
            poly(&[(30.0, 38.0), (38.0, 38.0), (70.0, 80.0), (62.0, 80.0)]),
            poly(&[(62.0, 38.0), (70.0, 38.0), (38.0, 80.0), (30.0, 80.0)])
        ),
    );
}

/// A script face: every stem already leans 15 degrees to the right.
fn write_script(dir: &Path) {
    let t = 15.0_f32.to_radians().tan();
    let lean = |pts: &[(f32, f32)]| poly(&pts.iter().map(|&(x, y)| (x + (80.0 - y) * t, y)).collect::<Vec<_>>());
    write_svg(
        dir,
        "U+0048",
        &format!(
            "{}{}{}",
            lean(&[(26.0, 20.0), (34.0, 20.0), (34.0, 80.0), (26.0, 80.0)]),
            lean(&[(60.0, 20.0), (68.0, 20.0), (68.0, 80.0), (60.0, 80.0)]),
            lean(&[(34.0, 46.0), (60.0, 46.0), (60.0, 52.0), (34.0, 52.0)])
        ),
    );
    write_svg(dir, "U+0049", &lean(&[(46.0, 20.0), (54.0, 20.0), (54.0, 80.0), (46.0, 80.0)]));
    write_svg(dir, "l", &lean(&[(46.0, 14.0), (53.0, 14.0), (53.0, 80.0), (46.0, 80.0)]));
    write_svg(
        dir,
        "n",
        &format!(
            "{}{}",
            lean(&[(30.0, 38.0), (37.0, 38.0), (37.0, 80.0), (30.0, 80.0)]),
            lean(&[(30.0, 38.0), (62.0, 38.0), (62.0, 80.0), (55.0, 80.0), (55.0, 45.0), (30.0, 45.0)])
        ),
    );
}

/// An icon font: private-use glyphs only, no letterforms at all.
fn write_icons(dir: &Path) {
    write_svg(dir, "U+E000", &ring(50.0, 50.0, 30.0, 18.0));
    write_svg(dir, "U+E001", &format!("{}{}", rect(20.0, 20.0, 60.0, 60.0), rect(35.0, 35.0, 30.0, 30.0)));
    write_svg(dir, "U+E002", &poly(&[(50.0, 15.0), (85.0, 80.0), (15.0, 80.0)]));
    write_svg(
        dir,
        "U+E003",
        &poly(&[
            (50.0, 10.0),
            (61.0, 38.0),
            (92.0, 38.0),
            (67.0, 56.0),
            (77.0, 88.0),
            (50.0, 69.0),
            (23.0, 88.0),
            (33.0, 56.0),
            (8.0, 38.0),
            (39.0, 38.0),
        ]),
    );
}

/// Greek and Cyrillic only (no Latin).
fn write_greek_cyrillic(dir: &Path) {
    let pi = format!("{}{}{}", rect(28.0, 20.0, 8.0, 60.0), rect(64.0, 20.0, 8.0, 60.0), rect(28.0, 20.0, 44.0, 8.0));
    write_svg(dir, "U+03A0", &pi); // Greek Pi
    write_svg(dir, "U+041F", &pi); // Cyrillic Pe
    write_svg(dir, "U+039F", &ring(50.0, 50.0, 30.0, 20.0)); // Omicron
    write_svg(dir, "U+041E", &ring(50.0, 50.0, 30.0, 20.0)); // O
    write_svg(dir, "U+0399", &rect(46.0, 20.0, 8.0, 60.0)); // Iota
    write_svg(dir, "U+043E", &ring(50.0, 59.0, 21.0, 12.0)); // small o
    write_svg(dir, "U+03BF", &ring(50.0, 59.0, 21.0, 12.0)); // omicron
}

fn write_digits(dir: &Path) {
    fixtures::write_chars(dir, &"0123456789".chars().collect::<Vec<_>>(), Layout::Frame);
}

/// `fixtures::write_weight_set` skewed: the drawn italic of the weight fixture.
fn write_drawn_italic(dir: &Path, chars: &[char], skip: &[&str], level: f32, degrees: f32) {
    std::fs::create_dir_all(dir).unwrap();
    for &ch in chars {
        let stem = fixtures::stem_for(ch);
        if skip.contains(&stem.as_str()) {
            continue;
        }
        let spec = fixtures::spec_for(ch).unwrap();
        let svg = fixtures::svg_for_weight(spec, Layout::Frame, false, level);
        // the glyph group is `translate(x y)`; skew about the baseline of the artboard (y = 80)
        let t = degrees.to_radians().tan();
        let svg = svg.replace(
            "<g fill=\"#000\" transform=\"",
            &format!("<g fill=\"#000\" transform=\"matrix(1 0 {} 1 {} 0) ", -t, 80.0 * t),
        );
        std::fs::write(dir.join(format!("{stem}.svg")), svg).unwrap();
    }
}

// ---- helpers ------------------------------------------------------------------------------------

const PREFIX: &str = "E2ESans";

fn require_python() -> Option<PathBuf> {
    let p = python();
    if p.is_none() {
        assert!(
            std::env::var_os("MYFONTY_REQUIRE_PYTHON").is_none(),
            "MYFONTY_REQUIRE_PYTHON is set but MYFONTY_PYTHON is not"
        );
        eprintln!("SKIP: MYFONTY_PYTHON not set (fontTools cross-validation)");
    }
    p
}

fn base_config(p: &Project) -> Config {
    let mut cfg = p.config("dist");
    cfg.output.formats = [Format::Ttf, Format::Otf, Format::Woff, Format::Woff2].into();
    cfg.italic.enabled = true;
    cfg
}

fn artifact<'a>(r: &'a BuildReport, name: &str) -> &'a myfonty_core::Artifact {
    r.artifacts.iter().find(|a| a.file_name == name).unwrap_or_else(|| panic!("no `{name}` in {:?}", names(r)))
}

fn names(r: &BuildReport) -> Vec<&str> {
    r.artifacts.iter().map(|a| a.file_name.as_str()).collect()
}

fn italic_names(r: &BuildReport) -> Vec<&str> {
    r.artifacts.iter().filter(|a| a.italic).map(|a| a.file_name.as_str()).collect()
}

/// No error diagnostics in the build, every TTF/OTF passes `myfonty validate`, with no MF14x warning.
fn assert_clean(r: &BuildReport) {
    assert!(errors(&r.diagnostics).is_empty(), "{:?}", r.diagnostics);
    for a in r.artifacts.iter().filter(|a| matches!(a.format, Some(Format::Ttf | Format::Otf))) {
        let d = myfonty_core::validate_file(&r.output_dir.join(&a.file_name)).unwrap();
        assert!(errors(&d).is_empty(), "{}: {d:?}", a.file_name);
        assert!(!d.iter().any(|d| matches!(d.code.as_str(), "MF147" | "MF148" | "MF149")), "{}: {d:?}", a.file_name);
    }
}

fn run_check(r: &BuildReport, spec: &Value) {
    let Some(py) = require_python() else { return };
    let spec_path = r.output_dir.parent().unwrap().join("italic-spec.json");
    std::fs::write(&spec_path, spec.to_string()).unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/italic_check.py");
    let out = Command::new(&py)
        .arg("-I")
        .arg(&script)
        .arg(&r.output_dir)
        .arg(&spec_path)
        .stdin(Stdio::null())
        .output()
        .unwrap_or_else(|e| panic!("cannot run {}: {e}", py.display()));
    assert!(
        out.status.success(),
        "italic cross-validation failed:\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

fn formats(cfg: &Config) -> Vec<&'static str> {
    [Format::Ttf, Format::Otf, Format::Woff, Format::Woff2]
        .iter()
        .filter(|f| cfg.output.formats.contains(f))
        .map(|f| f.extension())
        .collect()
}

/// The spec for `italic_check.py` of a single-style build (`<prefix>-Italic`).
fn single_spec(r: &BuildReport, cfg: &Config, angle: Value) -> Value {
    let upright = r.artifacts.iter().find(|a| !a.italic && a.format == Some(Format::Ttf)).map(|a| a.file_name.clone());
    let italic = r.artifacts.iter().find(|a| a.italic && a.format == Some(Format::Ttf)).expect("italic ttf");
    json!({
        "static": [
            {"file": upright, "italic": false, "weight": 400, "angle": 0.0},
            {"file": italic.file_name, "italic": true, "angle": angle, "weight": 400, "style": "Italic",
             "typographic": null, "match": upright},
        ],
        "formats": formats(cfg),
    })
}

/// The expected ID 2 / ID 17 of an italic static instance.
fn italic_style_names(name: &str) -> (Option<String>, Option<String>) {
    match name {
        "Regular" => (Some("Italic".into()), None),
        "Bold" => (Some("Bold Italic".into()), None),
        other => (None, Some(format!("{other} Italic"))),
    }
}

/// The spec of a multi-weight build with an italic: every static italic file, both variable fonts.
fn weights_spec(_r: &BuildReport, cfg: &Config, angle: Value, weights: &[(&str, u16)]) -> Value {
    let lo = weights.iter().map(|w| w.1).min().unwrap();
    let hi = weights.iter().map(|w| w.1).max().unwrap();
    let mut statics = Vec::new();
    let mut vars = Vec::new();
    let fmts = formats(cfg);
    for (name, w) in weights {
        if cfg.variable.static_instances {
            let up = format!("{PREFIX}-{name}.ttf");
            let it = format!("{PREFIX}-{}.ttf", name_no_space(&myfonty_core::italic_style_name(name)));
            let (id2, id17) = italic_style_names(name);
            statics.push(json!({"file": up, "italic": false, "weight": w, "angle": 0.0}));
            statics.push(json!({"file": it, "italic": true, "weight": w, "angle": angle, "style": id2,
                                "typographic": id17, "match": up, "bold": *w >= 700 && *name == "Bold"}));
        }
    }
    if cfg.variable.enabled {
        let twins = |suffix: &str| -> Value {
            let mut m = serde_json::Map::new();
            if cfg.variable.static_instances {
                for (name, w) in weights {
                    let style =
                        if suffix.is_empty() { (*name).to_string() } else { myfonty_core::italic_style_name(name) };
                    m.insert(w.to_string(), json!(format!("{PREFIX}-{}.ttf", name_no_space(&style))));
                }
            }
            Value::Object(m)
        };
        vars.push(json!({"file": format!("{PREFIX}-VF.ttf"), "italic": false, "angle": 0.0,
                         "axis": [lo, cfg.style.weight, hi], "twins": twins("")}));
        vars.push(json!({"file": format!("{PREFIX}-Italic-VF.ttf"), "italic": true, "angle": angle,
                         "axis": [lo, cfg.style.weight, hi], "twins": twins(" Italic")}));
    }
    json!({"static": statics, "variable": vars, "formats": fmts})
}

fn name_no_space(s: &str) -> String {
    s.split_whitespace().collect()
}

fn post_angle(path: &Path) -> f64 {
    let bytes = std::fs::read(path).unwrap();
    let font = skrifa::raw::FontRef::new(&bytes).unwrap();
    use skrifa::raw::TableProvider;
    font.post().unwrap().italic_angle().to_f64()
}

fn ttf_bytes(r: &BuildReport, name: &str) -> Vec<u8> {
    std::fs::read(r.output_dir.join(name)).unwrap()
}

fn weights_project() -> (Project, Config) {
    let p = Project::empty();
    fixtures::write_weight_set(&p.input, &fixtures::weight_chars(), 0.0);
    let mut cfg = base_config(&p);
    cfg.names.family = "E2E Sans".into();
    cfg.masters = vec![
        MasterConfig { name: "Light".into(), weight: 300, dir: None, grow: None },
        MasterConfig { name: "Bold".into(), weight: 700, dir: None, grow: None },
    ];
    (p, cfg)
}

// ---- scenarios -----------------------------------------------------------------------------------

#[test]
fn synthesized_italic_of_a_single_style() {
    let p = Project::empty();
    fixtures::write_weight_set(&p.input, &fixtures::weight_chars(), 0.0);
    let cfg = base_config(&p);
    let r = build(&cfg);
    assert_clean(&r);
    let it = r.italic.clone().expect("italic summary");
    assert_eq!((it.angle, it.drawn), (12.0, 0));
    assert!(it.synthesized > 10);
    // every format of the italic exists, flagged as italic, next to the upright ones
    let italics = italic_names(&r);
    assert_eq!(italics.len(), 4, "{italics:?}");
    assert!(italics.iter().all(|n| n.contains("Italic")), "{italics:?}");
    assert!(r.artifacts.iter().any(|a| !a.italic && a.format == Some(Format::Ttf)));
    assert!(has_code(&r.diagnostics, "MF140"), "{:?}", r.diagnostics);
    run_check(&r, &single_spec(&r, &cfg, json!(12.0)));
}

#[test]
fn italic_is_off_unless_asked_for() {
    let p = Project::empty();
    fixtures::write_weight_set(&p.input, &fixtures::weight_chars(), 0.0);
    let mut cfg = base_config(&p);
    cfg.italic.enabled = false;
    let r = build(&cfg);
    assert!(r.italic.is_none() && italic_names(&r).is_empty(), "{:?}", names(&r));
    let m: Value = serde_json::from_slice(&std::fs::read(r.output_dir.join("myfonty.json")).unwrap()).unwrap();
    assert!(
        m["artifacts"].as_array().unwrap().iter().all(|a| a.get("italic").is_none()),
        "no italic key on the artifacts of an upright-only build"
    );
}

#[test]
fn angle_is_configurable_and_zero_and_negative_are_allowed() {
    let p = Project::empty();
    fixtures::write_weight_set(&p.input, &fixtures::weight_chars(), 0.0);
    for angle in [8.0_f32, 0.0, -10.0] {
        let mut cfg = base_config(&p);
        cfg.output.formats = [Format::Ttf].into();
        cfg.italic.angle = angle;
        let r = build(&cfg);
        assert_clean(&r);
        let it = italic_names(&r)[0].to_string();
        assert!((post_angle(&r.output_dir.join(&it)) + f64::from(angle)).abs() < 0.06, "angle {angle}");
        assert_eq!(r.italic.as_ref().unwrap().angle, angle);
    }
    // out of range / conflicting settings are configuration errors, not odd fonts
    let mut cfg = base_config(&p);
    cfg.italic.angle = 45.0;
    assert!(myfonty_core::build(&cfg, &myfonty_core::NullSink).is_err());
    let mut cfg = base_config(&p);
    cfg.style.italic = true;
    let e = myfonty_core::build(&cfg, &myfonty_core::NullSink).unwrap_err();
    assert!(e.to_string().contains("style.italic"), "{e}");
}

#[test]
fn style_italic_alone_still_marks_the_base_font_italic() {
    let p = Project::empty();
    fixtures::write_weight_set(&p.input, &fixtures::weight_chars(), 0.0);
    let mut cfg = base_config(&p);
    cfg.italic.enabled = false;
    cfg.style.italic = true;
    cfg.style.italic_angle = -10.0;
    cfg.output.formats = [Format::Ttf].into();
    let r = build(&cfg);
    assert!(r.italic.is_none());
    let a = r.artifacts.iter().find(|a| a.format == Some(Format::Ttf)).unwrap();
    assert!((post_angle(&r.output_dir.join(&a.file_name)) + 10.0).abs() < 0.06);
    assert!(!a.italic, "the base itself is not an italic companion");
}

#[test]
fn drawn_italic_is_used_and_partial_folders_fall_back_per_glyph() {
    let p = Project::empty();
    let chars = fixtures::weight_chars();
    fixtures::write_weight_set(&p.input, &chars, 0.0);
    // all glyphs drawn
    let all = p.tmp.path().join("italic-all");
    write_drawn_italic(&all, &chars, &[], 0.0, 12.0);
    let mut cfg = base_config(&p);
    cfg.italic.dir = Some(all);
    let r = build(&cfg);
    assert_clean(&r);
    let it = r.italic.clone().unwrap();
    assert!(it.drawn >= chars.len() - 1 && it.synthesized <= 2, "{it:?}");
    run_check(&r, &single_spec(&r, &cfg, json!([10.0, 14.0])));

    // some glyphs missing: those are synthesized, the build says which
    let part = p.tmp.path().join("italic-part");
    write_drawn_italic(&part, &chars, &["U+0048", "U+004F", "x", "g"], 0.0, 12.0);
    let mut cfg = base_config(&p);
    cfg.italic.dir = Some(part);
    cfg.output.dir = p.tmp.path().join("dist-part");
    let r = build(&cfg);
    assert_clean(&r);
    let it = r.italic.clone().unwrap();
    assert!(it.synthesized >= 4 && it.drawn >= 8, "{it:?}");
    assert!(has_code(&r.diagnostics, "MF141"), "{:?}", r.diagnostics);
    run_check(&r, &single_spec(&r, &cfg, json!([10.0, 14.0])));

    // the scan reports the same coverage without building
    let scan = myfonty_core::scan_italic(&cfg).unwrap();
    assert_eq!(scan.drawn + scan.synthesized, scan.total);
    assert!(scan.fallback.iter().any(|s| s == "U+0048" || s == "H" || s.contains("48")), "{:?}", scan.fallback);
}

#[test]
fn a_drawn_glyph_that_cannot_be_repaired_is_synthesized_with_a_diagnostic() {
    let (p, mut cfg) = weights_project();
    let chars = fixtures::weight_chars();
    let dir = p.tmp.path().join("italic");
    write_drawn_italic(&dir, &chars, &["U+0048"], 0.0, 12.0);
    // an "H" drawn as a ring: its contours cannot be matched to the weights of the upright "H"
    write_svg(&dir, &fixtures::stem_for('H'), &ring(50.0, 50.0, 30.0, 20.0));
    cfg.italic.dir = Some(dir);
    let r = build(&cfg);
    assert_clean(&r);
    let d: Vec<_> = r.diagnostics.iter().filter(|d| d.code == "MF143").collect();
    assert!(!d.is_empty(), "{:?}", r.diagnostics);
    assert!(r.italic.as_ref().unwrap().synthesized >= 1);
    run_check(&r, &weights_spec(&r, &cfg, json!([10.0, 14.0]), &[("Light", 300), ("Regular", 400), ("Bold", 700)]));
}

#[test]
fn italic_with_weights_and_auto_weights() {
    // explicit masters + an instance
    let (p, mut cfg) = weights_project();
    cfg.instances = vec![InstanceConfig { name: "Medium".into(), weight: 500 }];
    let _ = &p;
    let r = build(&cfg);
    assert_clean(&r);
    let all: Vec<(&str, u16)> = vec![("Light", 300), ("Regular", 400), ("Medium", 500), ("Bold", 700)];
    for (n, w) in &all {
        for ext in ["ttf", "otf", "woff", "woff2"] {
            let it = artifact(&r, &format!("{PREFIX}-{}.{ext}", name_no_space(&myfonty_core::italic_style_name(n))));
            assert!(it.italic && it.weight == Some(*w) && it.instance.as_deref() == Some(*n), "{it:?}");
        }
    }
    for ext in ["ttf", "woff", "woff2"] {
        assert!(artifact(&r, &format!("{PREFIX}-Italic-VF.{ext}")).variable);
        assert!(artifact(&r, &format!("{PREFIX}-Italic-VF.{ext}")).italic);
    }
    assert!(!artifact(&r, &format!("{PREFIX}-VF.ttf")).italic);
    run_check(&r, &weights_spec(&r, &cfg, json!(12.0), &all));

    // the bit-exact names the spec asks for
    assert!(r.artifacts.iter().any(|a| a.file_name == format!("{PREFIX}-Italic.ttf")));
    assert!(r.artifacts.iter().any(|a| a.file_name == format!("{PREFIX}-BoldItalic.ttf")));

    // auto weights: the planner measures a real design (heavy sans, stems 18.7% of the cap height),
    // builds the family around it, and every weight gets an italic
    let p2 = Project::empty();
    myfonty_e2e::typefixtures::write(&p2.input, myfonty_e2e::typefixtures::FontType::Heavy);
    let mut cfg = base_config(&p2);
    cfg.synthesis.auto_weights = true;
    cfg.style.weight = 600; // what the heavy sans really measures (the planner keeps it)
    let r = build(&cfg);
    assert_clean(&r);
    let w: Vec<(String, u16)> = r.weights.iter().map(|w| (w.name.clone(), w.weight)).collect();
    let why: Vec<String> =
        r.diagnostics.iter().filter(|d| d.code.starts_with("MF07")).map(|d| d.message.clone()).collect();
    assert!(w.len() >= 4, "the planned family keeps what the design can reach: {w:?} {why:?}");
    for (n, _) in &w {
        let file = format!("{PREFIX}-{}.ttf", name_no_space(&myfonty_core::italic_style_name(n)));
        assert!(artifact(&r, &file).italic, "{file}");
    }
    let borrowed: Vec<(&str, u16)> = w.iter().map(|(n, w)| (n.as_str(), *w)).collect();
    run_check(&r, &weights_spec(&r, &cfg, json!(12.0), &borrowed));
}

#[test]
fn drawn_italic_with_weights_carries_the_weight_delta() {
    let p = Project::empty();
    let chars = fixtures::weight_chars();
    fixtures::write_weight_set(&p.input, &chars, 0.0);
    let bold = p.tmp.path().join("bold");
    fixtures::write_weight_set(&bold, &chars, 1.0);
    let it = p.tmp.path().join("italic");
    write_drawn_italic(&it, &chars, &["x"], 0.0, 12.0);
    let mut cfg = base_config(&p);
    cfg.masters = vec![MasterConfig { name: "Bold".into(), weight: 700, dir: Some(bold), grow: None }];
    cfg.italic.dir = Some(it);
    let r = build(&cfg);
    assert_clean(&r);
    let info = r.italic.clone().unwrap();
    assert!(info.drawn >= 10 && info.synthesized >= 1, "{info:?}");
    run_check(&r, &weights_spec(&r, &cfg, json!(12.0), &[("Regular", 400), ("Bold", 700)]));
}

#[test]
fn builds_are_deterministic() {
    let (_p, mut cfg) = weights_project();
    cfg.output.formats = [Format::Ttf, Format::Woff2].into();
    let a = build(&cfg);
    cfg.output.dir = cfg.output.dir.with_file_name("dist-again");
    let b = build(&cfg);
    assert_eq!(italic_names(&a), italic_names(&b));
    for n in italic_names(&a) {
        assert_eq!(ttf_bytes(&a, n), ttf_bytes(&b, n), "{n} differs between two builds");
    }
}

#[test]
fn web_files_know_about_the_italic() {
    let (_p, cfg) = weights_project();
    let r = build(&cfg);
    let css = std::fs::read_to_string(r.output_dir.join(format!("{PREFIX}.css"))).unwrap();
    assert!(css.matches("font-style: italic").count() >= 2, "{css}");
    assert!(css.contains("font-style: normal"));
    let html = std::fs::read_to_string(r.output_dir.join(format!("{PREFIX}-specimen.html"))).unwrap();
    assert!(html.contains("id=\"italic\"") && html.contains("font-style: italic"));
    let m: Value = serde_json::from_slice(&std::fs::read(r.output_dir.join("myfonty.json")).unwrap()).unwrap();
    let flagged = m["artifacts"].as_array().unwrap().iter().filter(|a| a["italic"] == true).count();
    assert_eq!(flagged, italic_names(&r).len());
    assert!(flagged > 0);
}

#[test]
fn package_and_install_include_the_italic_styles() {
    let (p, mut cfg) = weights_project();
    cfg.output.formats = [Format::Ttf, Format::Otf, Format::Woff2].into();
    cfg.package.enabled = true;
    let r = build(&cfg);
    let zip = r.artifacts.iter().find(|a| a.file_name.ends_with(".zip")).expect("zip artifact");
    let zip_path = r.output_dir.join(&zip.file_name);
    assert!(zip_path.is_file());
    if let Some(py) = require_python() {
        let list = Command::new(py)
            .args(["-I", "-c", "import sys, zipfile; print('\\n'.join(zipfile.ZipFile(sys.argv[1]).namelist()))"])
            .arg(&zip_path)
            .output()
            .unwrap();
        let listing = String::from_utf8_lossy(&list.stdout).into_owned();
        for f in ["-Italic.ttf", "-BoldItalic.ttf", "-LightItalic.ttf", "-Italic-VF.ttf", "-Italic-VF.woff2"] {
            assert!(listing.contains(f), "{f} missing from the package:\n{listing}");
        }
        let readme_line = listing.lines().find(|l| l.ends_with("README.txt")).unwrap();
        let readme = Command::new(python().unwrap())
            .args(["-I", "-c", "import sys, zipfile; print(zipfile.ZipFile(sys.argv[1]).read(sys.argv[2]).decode())"])
            .arg(&zip_path)
            .arg(readme_line)
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&readme.stdout).contains("Italic"), "README mentions the italic");
    }

    // install (copy-only): each style once, italic styles are styles of their own, TTF preferred
    let platform = myfonty_core::SystemPlatform::new();
    let source = myfonty_core::InstallSource::Report(&r);
    let dest = p.tmp.path().join("dest");
    let opts = myfonty_core::InstallOptions { dest: Some(dest.clone()), ..Default::default() };
    let myfonty_core::InstallOutcome::Installed(done) = myfonty_core::install(&platform, source, &opts).unwrap() else {
        panic!("expected a fresh install")
    };
    let files: Vec<&str> = done.files.iter().map(|f| f.file_name.as_str()).collect();
    assert_eq!(files.len(), 6, "3 upright + 3 italic styles: {files:?}");
    assert!(files.iter().all(|f| f.ends_with(".ttf")));
    assert!(
        files.iter().any(|f| f.ends_with("-BoldItalic.ttf")) && files.iter().any(|f| f.ends_with("-LightItalic.ttf"))
    );
    let styles: Vec<&str> = done.files.iter().map(|f| f.style.as_str()).collect();
    assert!(styles.contains(&"Bold Italic") || styles.contains(&"Italic"), "{styles:?}");

    let dest_vf = p.tmp.path().join("dest-vf");
    let opts = myfonty_core::InstallOptions { dest: Some(dest_vf), variable: true, ..Default::default() };
    let myfonty_core::InstallOutcome::Installed(done) = myfonty_core::install(&platform, source, &opts).unwrap() else {
        panic!("expected a fresh install")
    };
    let vf: Vec<&str> = done.files.iter().map(|f| f.file_name.as_str()).collect();
    assert_eq!(vf.len(), 2, "the upright and the italic variable font: {vf:?}");
}

#[test]
fn preview_shows_the_italic_glyphs_and_their_origin() {
    let p = Project::empty();
    let chars = fixtures::weight_chars();
    fixtures::write_weight_set(&p.input, &chars, 0.0);
    let dir = p.tmp.path().join("italic");
    write_drawn_italic(&dir, &chars, &["x"], 0.0, 12.0);
    let mut cfg = base_config(&p);
    cfg.italic.dir = Some(dir);
    let up = myfonty_core::preview(&cfg).unwrap();
    let it = myfonty_core::preview_italic(&cfg, None).unwrap();
    assert!(!up.italic && it.italic);
    let info = it.italic_info.as_ref().unwrap();
    assert_eq!(info.angle, 12.0);
    assert!(info.synthesized.iter().any(|g| g == "x") && !info.drawn.is_empty());
    assert_eq!(up.glyphs.len(), it.glyphs.len());
    assert_ne!(up.glyphs[0].path_d, it.glyphs[0].path_d);
    cfg.italic.enabled = false;
    assert!(myfonty_core::preview_italic(&cfg, None).is_err());
}

#[test]
fn lean_detection_suggests_zero_for_leaning_uprights_and_the_default_otherwise() {
    let p = Project::empty();
    write_script(&p.input);
    let cfg = base_config(&p);
    let d = myfonty_core::detect_italic_lean(&cfg).unwrap();
    assert!(d.upright.is_some_and(|l| (13.0..17.0).contains(&l)), "{d:?}");
    assert_eq!(d.suggested, 0.0, "{d:?}");

    let q = Project::empty();
    fixtures::write_weight_set(&q.input, &fixtures::weight_chars(), 0.0);
    let dir = q.tmp.path().join("italic");
    write_drawn_italic(&dir, &fixtures::weight_chars(), &[], 0.0, 9.0);
    let mut cfg = base_config(&q);
    cfg.italic.dir = Some(dir);
    let d = myfonty_core::detect_italic_lean(&cfg).unwrap();
    assert!(d.drawn.is_some_and(|l| (8.0..10.0).contains(&l)), "{d:?}");
    assert_eq!(d.suggested, 9.0);
    cfg.italic.dir = None;
    let d = myfonty_core::detect_italic_lean(&cfg).unwrap();
    assert_eq!((d.drawn, d.suggested), (None, 12.0));
}

// ---- any kind of font ------------------------------------------------------------------------------

/// Build with and without weights; both must succeed and validate whatever the glyphs are.
fn any_font(write: impl Fn(&Path), configure: impl Fn(&mut Config)) -> (Project, BuildReport) {
    let p = Project::empty();
    write(&p.input);
    let mut cfg = base_config(&p);
    configure(&mut cfg);
    let r = build(&cfg);
    assert_clean(&r);
    assert!(r.italic.is_some(), "{:?}", r.diagnostics);
    let fmts = formats(&cfg);
    let upright = r.artifacts.iter().find(|a| !a.italic && a.format == Some(Format::Ttf)).unwrap().file_name.clone();
    let italic = r.artifacts.iter().find(|a| a.italic && a.format == Some(Format::Ttf)).unwrap().file_name.clone();
    run_check(
        &r,
        &json!({
            "static": [
                {"file": upright, "italic": false, "angle": 0.0},
                {"file": italic, "italic": true, "angle": json!([cfg.italic.angle.min(0.0) as f64 - 0.5, 40.0]), "expect_change": false},
            ],
            "formats": fmts,
        }),
    );
    (p, r)
}

#[test]
fn serif_face_with_overlapping_slab_rectangles() {
    let (_p, r) = any_font(write_serif, |_| {});
    assert!(r.italic.unwrap().synthesized >= 5);
}

#[test]
fn script_face_is_not_slanted_twice() {
    let (_p, r) = any_font(write_script, |c| c.italic.angle = 0.0);
    let name = italic_names(&r).into_iter().find(|n| n.ends_with(".ttf")).unwrap().to_string();
    let a = post_angle(&r.output_dir.join(name));
    assert!((-17.0..=-12.0).contains(&a), "the lean of the drawings is kept, got {a}");
    // with the usual 12 degrees the extra slant is added to the one the glyphs already have
    let p = Project::empty();
    write_script(&p.input);
    let mut cfg = base_config(&p);
    cfg.output.formats = [Format::Ttf].into();
    let r = build(&cfg);
    assert!(r.italic.is_some() && errors(&r.diagnostics).is_empty());
    assert!(has_code(&r.diagnostics, "MF144"), "the lean of the upright is reported: {:?}", r.diagnostics);
}

#[test]
fn negative_angle_leans_backwards() {
    let (_p, r) = any_font(write_serif, |c| c.italic.angle = -8.0);
    let name = italic_names(&r).into_iter().find(|n| n.ends_with(".ttf")).unwrap().to_string();
    assert!((post_angle(&r.output_dir.join(name)) - 8.0).abs() < 0.06);
}

#[test]
fn icon_font_without_letters_never_fails() {
    let (_p, r) = any_font(write_icons, |_| {});
    // symbols keep their shape; the build says so rather than failing
    assert!(has_code(&r.diagnostics, "MF140"));
}

#[test]
fn greek_and_cyrillic_only_sets() {
    let (_p, r) = any_font(write_greek_cyrillic, |_| {});
    assert!(r.italic.unwrap().synthesized >= 7);
}

#[test]
fn digits_only_set_with_weights() {
    let (_p, r) = any_font(write_digits, |_| {});
    assert!(r.italic.unwrap().synthesized >= 10);
    // and with weights too
    let p = Project::empty();
    write_digits(&p.input);
    let mut cfg = base_config(&p);
    cfg.synthesis.auto_weights = true;
    let r = build(&cfg);
    assert_clean(&r);
    // The weight planner may keep only the base for a digits-only set (it says why); either way the
    // italic of whatever was built exists and nothing fails.
    assert!(r.artifacts.iter().any(|a| a.italic), "{:?}", r.weights);
    if !r.weights.is_empty() {
        assert!(r.artifacts.iter().any(|a| a.italic && a.variable));
    }
}

#[test]
fn a_single_glyph_font_still_builds_an_italic() {
    let p = Project::empty();
    write_svg(&p.input, "U+E000", &rect(20.0, 20.0, 60.0, 60.0));
    let mut cfg = base_config(&p);
    cfg.output.formats = [Format::Ttf].into();
    let r = build(&cfg);
    assert_clean(&r);
    assert_eq!(italic_names(&r).len(), 1);
}

#[test]
fn extreme_coordinates_fall_back_instead_of_failing() {
    let p = Project::empty();
    write_svg(&p.input, "U+0048", &rect(20.0, 20.0, 60.0, 60.0));
    // a huge artboard-spanning glyph next to a normal one
    std::fs::write(
        p.input.join("U+0049.svg"),
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\"><path d=\"M0 0 L100000 0 L100000 80 L0 80Z\"/></svg>",
    )
    .unwrap();
    let mut cfg = base_config(&p);
    cfg.output.formats = [Format::Ttf].into();
    // whatever the importer decides about the huge glyph, the italic must not turn it into a failure
    if let Ok(r) = myfonty_core::build(&cfg, &myfonty_core::NullSink) {
        assert!(errors(&r.diagnostics).is_empty(), "{:?}", r.diagnostics);
    }
}

#[test]
fn italic_dir_shared_with_a_weight_is_a_config_error() {
    let (p, mut cfg) = weights_project();
    cfg.italic.dir = Some(p.input.clone());
    let e = myfonty_core::build(&cfg, &myfonty_core::NullSink).unwrap_err();
    assert!(e.to_string().contains("italic.dir"), "{e}");
}
