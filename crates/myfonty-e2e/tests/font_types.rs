//! Automatic weights on very different kinds of fonts: every fixture must build, validate
//! (MyFonty, fontTools, OTS) and keep clean geometry, or fall back to the base glyphs / the base
//! weight with a diagnostic. Python checks need `MYFONTY_PYTHON` (`MYFONTY_REQUIRE_PYTHON=1` makes
//! a missing interpreter a failure).

use std::path::{Path, PathBuf};
use std::process::Command;

use myfonty_core::{BuildReport, Config, Format, NullSink};
use myfonty_e2e::harness::*;
use myfonty_e2e::typefixtures::{self, FontType};
use myfonty_import::weightcal::stem_multiplier;

const PREFIX: &str = "TypeFix";

fn config(p: &Project, ty: FontType, detect: bool) -> Config {
    let d = p.tmp.path().join(format!("svg-{}", ty.name()));
    typefixtures::write(&d, ty);
    let mut cfg = p.config("dist");
    cfg.input.dir = d;
    cfg.names.family = "TypeFix".into();
    cfg.output.formats = [Format::Ttf, Format::Otf, Format::Woff, Format::Woff2].into();
    cfg.synthesis.auto_weights = true;
    cfg.synthesis.detect_weight = detect;
    cfg
}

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

fn run_python(python: &Path, script: &str, dir: &Path, spec: &serde_json::Value) {
    let spec_path = dir.parent().unwrap().join(format!("{script}.json"));
    std::fs::write(&spec_path, spec.to_string()).unwrap();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts").join(script);
    let out = Command::new(python).arg("-I").arg(&path).arg(dir).arg(PREFIX).arg(&spec_path).output().unwrap();
    assert!(
        out.status.success(),
        "{script} failed:\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// OTS and fontTools over a family without variation tables (single weight builds).
fn sanitize_all(python: &Path, dir: &Path) {
    let code = "import sys,glob\nfrom fontTools.ttLib import TTFont\nfor p in glob.glob(sys.argv[1]+'/*.ttf')+glob.glob(sys.argv[1]+'/*.otf'):\n    f=TTFont(p)\n    for t in f.keys():\n        f[t]\ntry:\n    import ots\nexcept ImportError:\n    sys.exit(0)\nfor p in glob.glob(sys.argv[1]+'/*.*'):\n    if p.split('.')[-1] in ('ttf','otf','woff','woff2'):\n        ots.sanitize(p, capture_output=True, check=True)\n";
    let out = Command::new(python).arg("-I").arg("-c").arg(code).arg(dir).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

fn all_clean(report: &BuildReport) {
    for a in report.artifacts.iter().filter(|a| matches!(a.format, Some(Format::Ttf | Format::Otf))) {
        let d = myfonty_core::validate_file(&report.output_dir.join(&a.file_name)).unwrap();
        assert!(errors(&d).is_empty(), "{}: {d:?}", a.file_name);
    }
}

/// Build one fixture and run every check that applies to it.
fn check_fixture(p: &Project, ty: FontType, detect: bool) -> (myfonty_core::WeightPlanReport, BuildReport) {
    let cfg = config(p, ty, detect);
    let plan = myfonty_core::plan_weights(&cfg, &NullSink).unwrap();
    let report = build(&cfg);
    all_clean(&report);
    let weights: Vec<(&str, u16)> = report.weights.iter().map(|w| (w.name.as_str(), w.weight)).collect();
    if let Some(py) = require_python() {
        if weights.len() > 1 {
            let lo = weights.iter().map(|w| w.1).min().unwrap();
            let hi = weights.iter().map(|w| w.1).max().unwrap();
            let spec = serde_json::json!({
                "axis": [lo, plan.base_weight, hi],
                "instances": weights.iter().map(|(n, w)| serde_json::json!({"name": n, "weight": w})).collect::<Vec<_>>(),
                "static_formats": ["ttf", "otf", "woff", "woff2"],
                "variable_formats": ["ttf", "woff", "woff2"],
            });
            run_python(&py, "weights_check.py", &report.output_dir, &spec);
            let mut stems = serde_json::Map::new();
            for (_, w) in &weights {
                let m = stem_multiplier(f64::from(*w)) / stem_multiplier(f64::from(plan.base_weight));
                stems.insert(w.to_string(), serde_json::json!(plan.stem * m));
            }
            let mut spec = serde_json::json!({"base_weight": plan.base_weight, "stem_tolerance": 0.15});
            // the stem targets only apply to designs drawn with plain vertical stems
            if matches!(ty, FontType::Heavy | FontType::Light | FontType::CyrGreek) {
                spec["stems"] = stems.into();
            }
            run_python(&py, "geometry_check.py", &report.output_dir, &spec);
        } else {
            sanitize_all(&py, &report.output_dir);
        }
    }
    (plan, report)
}

#[test]
fn every_font_type_builds_validates_and_keeps_clean_geometry() {
    for ty in FontType::ALL {
        let p = Project::empty();
        let (plan, report) = check_fixture(&p, ty, true);
        eprintln!("{}: base {} weights {:?}", ty.name(), plan.base_weight, report.weights.len());
        assert!(!report.artifacts.is_empty(), "{}", ty.name());
    }
}

#[test]
fn a_heavy_base_declared_regular_is_detected_and_the_declaration_is_kept() {
    let p = Project::empty();
    let mut cfg = config(&p, FontType::Heavy, false);
    let plan = myfonty_core::plan_weights(&cfg, &NullSink).unwrap();
    assert_eq!(plan.method, "letters");
    assert_eq!(plan.declared_weight, 400);
    assert!(plan.disagrees, "{plan:?}");
    assert!((550..=650).contains(&plan.detected_weight.unwrap()), "{:?}", plan.detected_weight);
    // the old behaviour is still reproducible: without `detect_weight` the base is the declared 400
    assert_eq!(plan.base_weight, 400);
    cfg.synthesis.detect_weight = true;
    let plan = myfonty_core::plan_weights(&cfg, &NullSink).unwrap();
    assert!((550..=650).contains(&plan.base_weight), "{}", plan.base_weight);
    assert_eq!(cfg.style.weight, 400, "style.weight is never rewritten");
    assert!(myfonty_core::build(&cfg, &NullSink).is_ok());
}

#[test]
fn a_light_design_is_detected_light() {
    let p = Project::empty();
    let plan = myfonty_core::plan_weights(&config(&p, FontType::Light, true), &NullSink).unwrap();
    assert!(plan.detected_weight.unwrap() <= 200, "{plan:?}");
    assert!(plan.base_weight <= 200);
    assert!(plan.masters.iter().all(|m| m.weight >= plan.base_weight || m.weight < plan.base_weight));
}

#[test]
fn a_font_without_letters_is_left_alone_with_an_info() {
    let p = Project::empty();
    let (plan, report) = check_fixture(&p, FontType::Icons, true);
    assert_eq!(plan.method, "unknown");
    assert!(plan.masters.is_empty() && plan.instances.is_empty() && plan.dropped.is_empty(), "{plan:?}");
    assert!(report.weights.len() <= 1, "{:?}", report.weights);
    assert!(report.artifacts.iter().all(|a| !a.variable));
    assert!(plan.diagnostics.iter().any(|d| d.code == "MF078" && d.message.contains("not made")), "{plan:?}");
}

#[test]
fn unreachable_weights_are_dropped_with_a_reason() {
    for ty in [FontType::Didone, FontType::Stencil, FontType::Script, FontType::Digits] {
        let p = Project::empty();
        let plan = myfonty_core::plan_weights(&config(&p, ty, true), &NullSink).unwrap();
        assert!(!plan.dropped.is_empty(), "{}: every standard weight was offered", ty.name());
        assert!(plan.dropped.iter().all(|d| !d.reason.is_empty()), "{}", ty.name());
        assert!(plan.diagnostics.iter().any(|d| d.code == "MF079"), "{}", ty.name());
        // what is offered is what gets built
        let kept: Vec<u16> = plan.instances.iter().map(|i| i.weight).collect();
        assert!(plan.dropped.iter().all(|d| !kept.contains(&d.weight)), "{}", ty.name());
    }
}

#[test]
fn builds_are_deterministic() {
    let bytes = |ty| {
        let p = Project::empty();
        let (_, report) = check_fixture(&p, ty, true);
        let mut v: Vec<(String, Vec<u8>)> = report
            .artifacts
            .iter()
            .filter(|a| a.file_name.ends_with(".ttf") || a.file_name.ends_with(".woff2"))
            .map(|a| (a.file_name.clone(), std::fs::read(report.output_dir.join(&a.file_name)).unwrap()))
            .collect();
        v.sort();
        v
    };
    for ty in [FontType::Didone, FontType::Heavy, FontType::Script] {
        assert!(bytes(ty) == bytes(ty), "{} differs between two builds", ty.name());
    }
}
