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
