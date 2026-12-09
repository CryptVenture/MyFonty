//! The variable font and the static weights agree everywhere (docs/VARIABLE.md): `avar` puts every
//! weight on the calibrated stem, `MVAR` moves the underline with the weight, the pinned variable
//! font and the static instance are the same font at every named weight, and the italic variable
//! font is paired with the upright one. Python checks need `MYFONTY_PYTHON` (fontTools + ots);
//! `MYFONTY_REQUIRE_PYTHON=1` turns a skip into a failure. `MYFONTY_E2E_KEEP=<dir>` keeps the output.

use std::path::{Path, PathBuf};
use std::process::Command;

use myfonty_core::{BuildReport, Config, Format, InstanceConfig, MasterConfig, NullSink};
use myfonty_e2e::fixtures;
use myfonty_e2e::harness::*;
use myfonty_e2e::typefixtures::{self, FontType};

const PREFIX: &str = "VfFix";

fn python_or_skip() -> Option<PathBuf> {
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

/// `forced`: listed weights (Light 300, Bold 700, Black 900 synthesized, Medium / SemiBold instances)
/// instead of the automatic family, so every font type ends up with a variable font to check.
fn config(p: &Project, ty: Option<FontType>, italic: bool, forced: bool) -> Config {
    let mut cfg = p.config("dist");
    match ty {
        Some(ty) => {
            let d = p.tmp.path().join(format!("svg-{}", ty.name()));
            typefixtures::write(&d, ty);
            cfg.input.dir = d;
        }
        // the WebVentures-like case: a plain geometric sans with a full weight-fixture alphabet
        None => {
            fixtures::write_weight_set(&p.input, &fixtures::weight_chars(), 0.0);
            // listed weights, not the automatic family: Light and Black masters, drawn Bold, and
            // instances at 500 / 600 / 800 that the calibration curve (not the masters) places
            let bold = p.tmp.path().join("svg-bold");
            fixtures::write_weight_set(&bold, &fixtures::weight_chars(), 1.0);
            for (name, weight, dir) in
                [("Light", 300, None), ("Bold", 700, Some(bold)), ("Black", 900, None)]
            {
                cfg.masters.push(MasterConfig { name: name.into(), weight, dir, grow: None });
            }
            for (name, weight) in [("Medium", 500), ("SemiBold", 600), ("ExtraBold", 800)] {
                cfg.instances.push(InstanceConfig { name: name.into(), weight });
            }
            cfg.synthesis.auto_weights = false;
        }
    }
    cfg.names.family = PREFIX.into();
    cfg.output.formats = [Format::Ttf].into();
    cfg.synthesis.auto_weights = ty.is_some() && !forced;
    cfg.synthesis.detect_weight = !forced;
    if forced && ty.is_some() {
        for (name, weight) in [("Light", 300), ("Bold", 700), ("Black", 900)] {
            cfg.masters.push(MasterConfig { name: name.into(), weight, dir: None, grow: None });
        }
        for (name, weight) in [("Medium", 500), ("SemiBold", 600)] {
            cfg.instances.push(InstanceConfig { name: name.into(), weight });
        }
    }
    cfg.italic.enabled = italic;
    cfg
}

/// Build, then run `vf_check.py` over the output. Returns the report (None when no variable font).
fn check(ty: Option<FontType>, italic: bool, forced: bool) -> Option<BuildReport> {
    let py = python_or_skip();
    let p = Project::empty();
    let cfg = config(&p, ty, italic, forced);
    let base_weight = if forced { cfg.style.weight } else { myfonty_core::plan_weights(&cfg, &NullSink).unwrap().base_weight };
    let report = build(&cfg);
    for a in report.artifacts.iter().filter(|a| matches!(a.format, Some(Format::Ttf))) {
        let d = myfonty_core::validate_file(&report.output_dir.join(&a.file_name)).unwrap();
        assert!(errors(&d).is_empty(), "{}: {d:?}", a.file_name);
    }
    let label = format!("{}{}", ty.map_or("sans", |t| t.name()), if forced { "-forced" } else { "" });
    if report.weights.len() < 2 {
        eprintln!("{label}: a single weight, nothing variable to check");
        return None;
    }
    let weights: Vec<serde_json::Value> =
        report.weights.iter().map(|w| serde_json::json!({"name": w.name, "weight": w.weight})).collect();
    let spec = serde_json::json!({
        "instances": weights,
        "base_weight": base_weight,
        "italic": italic,
        "stem_tolerance": 0.02,
        "stems": !matches!(ty, Some(FontType::Icons | FontType::Digits | FontType::Stencil | FontType::Script)) && !forced,
        "glyph_limit": 40,
    });
    if let Some(keep) = std::env::var_os("MYFONTY_E2E_KEEP") {
        let dest = Path::new(&keep).join(format!("{label}{}", if italic { "-italic" } else { "" }));
        let _ = std::fs::remove_dir_all(&dest);
        std::fs::create_dir_all(&dest).unwrap();
        for e in std::fs::read_dir(&report.output_dir).unwrap().flatten() {
            let _ = std::fs::copy(e.path(), dest.join(e.file_name()));
        }
        std::fs::write(dest.join("spec.json"), spec.to_string()).unwrap();
    }
    if let Some(py) = py {
        let spec_path = report.output_dir.parent().unwrap().join("vf-spec.json");
        std::fs::write(&spec_path, spec.to_string()).unwrap();
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/vf_check.py");
        let out = Command::new(&py)
            .arg("-I")
            .arg(&script)
            .arg(&report.output_dir)
            .arg(PREFIX)
            .arg(&spec_path)
            .arg("--report")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{label}: vf_check.py failed:\n{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    Some(report)
}

#[test]
fn a_geometric_sans_variable_font_matches_its_static_weights() {
    let r = check(None, false, false).expect("the sans has weights");
    assert!(r.artifacts.iter().any(|a| a.variable));
}

#[test]
fn every_font_type_has_a_consistent_variable_font() {
    for ty in FontType::ALL {
        check(Some(ty), false, false);
    }
}

#[test]
fn forced_weights_on_every_font_type_keep_the_variable_font_consistent() {
    for ty in FontType::ALL {
        check(Some(ty), false, true);
    }
}

#[test]
fn italic_variable_fonts_pair_with_the_upright_one() {
    for ty in [Some(FontType::Heavy), Some(FontType::Light), None] {
        if let Some(r) = check(ty, true, false) {
            assert!(r.artifacts.iter().any(|a| a.variable && a.italic), "no italic VF");
        }
    }
}
