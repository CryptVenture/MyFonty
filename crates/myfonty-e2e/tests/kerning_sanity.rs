//! Kerning sanity across font types and weights (docs/SPACING.md 3b): for every fixture of
//! `typefixtures` built with automatic weights, `scripts/kerning_check.py` measures the real ink of
//! every letter pair at every built weight (and in the variable font). No kerned pair may overlap,
//! values stay within sane bounds, AV / VA are kerned closer, and the variable font reproduces the
//! static kerning. Needs `MYFONTY_PYTHON` (fontTools); `MYFONTY_REQUIRE_PYTHON=1` makes a missing
//! interpreter a failure.

use std::path::{Path, PathBuf};
use std::process::Command;

use myfonty_core::{BuildReport, Config, Format, NullSink};
use myfonty_e2e::harness::*;
use myfonty_e2e::typefixtures::{self, FontType};

const PREFIX: &str = "KernFix";

fn config(p: &Project, ty: FontType) -> Config {
    let d = p.tmp.path().join(format!("svg-{}", ty.name()));
    typefixtures::write(&d, ty);
    let mut cfg = p.config("dist");
    cfg.input.dir = d;
    cfg.names.family = PREFIX.into();
    cfg.output.formats = [Format::Ttf].into();
    cfg.synthesis.auto_weights = true;
    cfg.synthesis.detect_weight = true;
    cfg
}

fn require_python() -> Option<PathBuf> {
    let p = python();
    if p.is_none() {
        assert!(
            std::env::var_os("MYFONTY_REQUIRE_PYTHON").is_none(),
            "MYFONTY_REQUIRE_PYTHON is set but MYFONTY_PYTHON is not"
        );
        eprintln!("SKIP: MYFONTY_PYTHON not set (kerning check)");
    }
    p
}

fn run_check(python: &Path, report: &BuildReport, base_weight: u16, extra: serde_json::Value) {
    let mut weights: Vec<(String, u16)> = report.weights.iter().map(|w| (w.name.clone(), w.weight)).collect();
    if weights.is_empty() {
        // a single-style build: one static file named after the subfamily
        weights.push((report.subfamily.clone(), base_weight));
    }
    weights.sort_by_key(|w| w.1);
    let variable = report.artifacts.iter().any(|a| a.variable && a.file_name.ends_with(".ttf"));
    let mut spec = serde_json::json!({
        "weights": weights.iter().map(|(n, w)| serde_json::json!({"name": n, "weight": w})).collect::<Vec<_>>(),
        "default_weight": base_weight,
        "variable": variable && weights.len() > 1,
        "report": true,
    });
    for (k, v) in extra.as_object().into_iter().flatten() {
        spec[k] = v.clone();
    }
    let spec_path = report.output_dir.parent().unwrap().join("kerning_check.json");
    std::fs::write(&spec_path, spec.to_string()).unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/kerning_check.py");
    let out = Command::new(python)
        .arg("-I")
        .arg(&script)
        .arg(&report.output_dir)
        .arg(PREFIX)
        .arg(&spec_path)
        .output()
        .unwrap();
    eprint!("{}", String::from_utf8_lossy(&out.stderr));
    assert!(
        out.status.success(),
        "kerning_check.py failed:\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

fn check(ty: FontType, extra: serde_json::Value) {
    let Some(py) = require_python() else { return };
    let p = Project::empty();
    let cfg = config(&p, ty);
    let plan = myfonty_core::plan_weights(&cfg, &NullSink).unwrap();
    let report = build(&cfg);
    eprintln!("{}: base {} weights {}", ty.name(), plan.base_weight, report.weights.len());
    run_check(&py, &report, plan.base_weight, extra);
}

#[test]
fn heavy_sans_like_a_semibold_base_has_clean_kerning_at_every_weight() {
    // The WebVentures case: a heavy geometric sans declared Regular, detected ~SemiBold.
    check(FontType::Heavy, serde_json::json!({"check_av": true}));
}

#[test]
fn light_sans_has_clean_kerning_at_every_weight() {
    check(FontType::Light, serde_json::json!({"check_av": true}));
}

#[test]
fn didone_has_clean_kerning_at_every_weight() {
    check(FontType::Didone, serde_json::json!({"check_av": true}));
}

#[test]
fn script_stencil_icons_cyrillic_and_digits_have_clean_kerning() {
    for ty in [FontType::Script, FontType::Stencil, FontType::Icons, FontType::CyrGreek, FontType::Digits] {
        check(ty, serde_json::json!({"check_av": true}));
    }
}

// ---- a sans with diagonals (A V Y T H O n o l), the kind of design the kerning has to get right ----------------

fn poly(pts: &[(f32, f32)]) -> String {
    let mut d = String::new();
    for (i, (x, y)) in pts.iter().enumerate() {
        d.push_str(&format!("{}{x:.2} {y:.2}", if i == 0 { "M" } else { "L" }));
    }
    d.push('Z');
    d
}

fn ring(cx: f32, cy: f32, rx: f32, ry: f32, s: f32) -> String {
    let e = |rx: f32, ry: f32| {
        format!(
            "M{:.2} {cy:.2}A{rx:.2} {ry:.2} 0 1 1 {:.2} {cy:.2}A{rx:.2} {ry:.2} 0 1 1 {:.2} {cy:.2}Z",
            cx - rx,
            cx + rx,
            cx - rx
        )
    };
    e(rx, ry) + &e(rx - s, ry - s)
}

/// Artboard 100x100: baseline y=80, cap 60 (top 20), x-height 42, ascender 64; stem `s`.
fn write_diagonal_sans(dir: &Path, s: f32) {
    std::fs::create_dir_all(dir).unwrap();
    let t = s * 1.15;
    let h = s * 0.6;
    let k = (24.0 - h) / 60.0; // outer diagonal: x shift per unit of y
    // every glyph's viewBox is as wide as its ink, like glyphs exported tight from a drawing program, so
    // the importer spaces them with the optical engine (horizontal = ink)
    let write = |c: char, d: String| {
        let (x0, x1) = match c {
            'A' | 'V' | 'Y' | 'O' => (26.0f32, 74.0f32),
            'T' | 'H' => (30.0, 70.0),
            'o' => (30.0, 70.0),
            'n' => (34.0, 66.0),
            _ => (50.0 - s / 2.0, 50.0 + s / 2.0),
        };
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{x0} 0 {} 100\"><g fill=\"#000\" fill-rule=\"evenodd\"><path d=\"{d}\"/></g></svg>\n",
            x1 - x0
        );
        std::fs::write(dir.join(format!("U+{:04X}.svg", c as u32)), svg).unwrap();
    };
    // A: legs, crossbar, counter
    let right_out = |y: f32| 50.0 + h + (y - 20.0) * k;
    let ir = |y: f32| right_out(y) - t;
    let il = |y: f32| 100.0 - ir(y);
    let y_apex = 20.0 + (t - h) / k;
    let a = poly(&[
        (26.0, 80.0),
        (50.0 - h, 20.0),
        (50.0 + h, 20.0),
        (74.0, 80.0),
        (ir(80.0), 80.0),
        (ir(71.0), 71.0),
        (il(71.0), 71.0),
        (il(80.0), 80.0),
    ]) + &poly(&[(il(62.0), 62.0), (ir(62.0), 62.0), (50.0, y_apex + 4.0)]);
    write('A', a);
    // V
    let k2 = (24.0 - h) / 60.0;
    let y_v = 20.0 + 60.0 * (24.0 - t) / (24.0 - h);
    let _ = k2;
    write(
        'V',
        poly(&[
            (26.0, 20.0),
            (26.0 + t, 20.0),
            (50.0, y_v),
            (74.0 - t, 20.0),
            (74.0, 20.0),
            (50.0 + h, 80.0),
            (50.0 - h, 80.0),
        ]),
    );
    // Y
    write(
        'Y',
        poly(&[
            (26.0, 20.0),
            (26.0 + t, 20.0),
            (50.0, 46.0),
            (74.0 - t, 20.0),
            (74.0, 20.0),
            (50.0 + s / 2.0, 52.0),
            (50.0 + s / 2.0, 80.0),
            (50.0 - s / 2.0, 80.0),
            (50.0 - s / 2.0, 52.0),
        ]),
    );
    // T
    let tb = s * 0.85;
    write(
        'T',
        poly(&[
            (30.0, 20.0),
            (70.0, 20.0),
            (70.0, 20.0 + tb),
            (50.0 + s / 2.0, 20.0 + tb),
            (50.0 + s / 2.0, 80.0),
            (50.0 - s / 2.0, 80.0),
            (50.0 - s / 2.0, 20.0 + tb),
            (30.0, 20.0 + tb),
        ]),
    );
    // H
    write(
        'H',
        poly(&[
            (30.0, 20.0),
            (30.0 + s, 20.0),
            (30.0 + s, 46.0 - tb / 2.0),
            (70.0 - s, 46.0 - tb / 2.0),
            (70.0 - s, 20.0),
            (70.0, 20.0),
            (70.0, 80.0),
            (70.0 - s, 80.0),
            (70.0 - s, 54.0 + tb / 2.0 - 8.0),
            (30.0 + s, 54.0 + tb / 2.0 - 8.0),
            (30.0 + s, 80.0),
            (30.0, 80.0),
        ]),
    );
    write('O', ring(50.0, 50.0, 24.0, 31.0, s));
    write('o', ring(50.0, 59.0, 20.0, 21.5, s * 0.95));
    write(
        'n',
        poly(&[
            (34.0, 38.0),
            (66.0, 38.0),
            (66.0, 80.0),
            (66.0 - s, 80.0),
            (66.0 - s, 38.0 + s),
            (34.0 + s, 38.0 + s),
            (34.0 + s, 80.0),
            (34.0, 80.0),
        ]),
    );
    write('l', poly(&[(50.0 - s / 2.0, 16.0), (50.0 + s / 2.0, 16.0), (50.0 + s / 2.0, 80.0), (50.0 - s / 2.0, 80.0)]));
}

fn diagonal_config(p: &Project, s: f32) -> Config {
    let d = p.tmp.path().join("svg-diag");
    write_diagonal_sans(&d, s);
    let mut cfg = p.config("dist");
    cfg.input.dir = d;
    cfg.names.family = PREFIX.into();
    cfg.output.formats = [Format::Ttf].into();
    cfg.synthesis.auto_weights = true;
    cfg.synthesis.detect_weight = true;
    cfg
}

#[test]
fn a_sans_with_diagonals_has_av_va_at_and_ty_kerned_and_no_collisions_in_any_weight() {
    let Some(py) = require_python() else { return };
    for s in [7.0f32, 11.0] {
        let p = Project::empty();
        let cfg = diagonal_config(&p, s);
        let plan = myfonty_core::plan_weights(&cfg, &NullSink).unwrap();
        let report = build(&cfg);
        eprintln!("diagonal sans s={s}: base {} weights {}", plan.base_weight, report.weights.len());
        assert!(report.weights.len() >= 3, "{:?}", report.weights);
        run_check(&py, &report, plan.base_weight, serde_json::json!({"check_av": true}));
    }
}

#[test]
fn a_manual_pair_is_kept_in_the_base_and_loosened_where_a_heavier_weight_would_touch() {
    use myfonty_core::KernOverride;
    // Some manual value brings A and V close in the base and closer than allowed in the heavier
    // weights; the base keeps it, the heavier weights loosen it and say so once per weight.
    let mut seen = false;
    for v in (-320i16..=-20).rev().step_by(15) {
        let p = Project::empty();
        let mut cfg = diagonal_config(&p, 11.0);
        cfg.kerning = vec![KernOverride { left: "A".into(), right: "V".into(), value: v }];
        let report = build(&cfg);
        let net: Vec<_> = report.diagnostics.iter().filter(|d| d.code == "MF150").collect();
        // one summary per weight, never one line per pair
        assert!(net.len() <= report.weights.len(), "{net:?}");
        assert!(report.diagnostics.iter().all(|d| !d.code.starts_with("MF15") || d.message.len() < 700));
        seen |= net.iter().any(|d| d.message.contains("manual [[kerning]]"));
    }
    assert!(seen, "no manual value was loosened by the safety net in any weight");
}
