//! The independent weight-quality gate (`scripts/weight_quality.py`) over generated families of very
//! different font types: every fixture is built with `--auto-weights --detect-weight` and the output
//! folder is measured for height drift, stem calibration, spacing/collisions, counters, squash,
//! variable-font consistency and OTS acceptance (docs/TESTING.md lists every metric and limit).
//!
//! * `MYFONTY_PYTHON` (python3 with fontTools; `ots` and `hb-shape` on PATH make the checks complete).
//!   Without it the test is skipped; with `MYFONTY_REQUIRE_PYTHON=1` a missing interpreter is a failure.
//! * Strict is the DEFAULT: every FAIL of the professional-tier limits is a test failure. Set
//!   `MYFONTY_QUALITY_STRICT=0` to only print the findings table (the test then fails only if the
//!   harness itself crashes or sees no weights).
//! * `MYFONTY_QUALITY_STROKE=1` also asserts that stroke-built letters get a multi-weight family (a known
//!   planner gap, `MF079`; reported only until the planner handles it).
//! * `MYFONTY_QUALITY_KEEP=<dir>` keeps each fixture's SVGs, fonts and JSON report under `<dir>`.

use std::path::{Path, PathBuf};
use std::process::Command;

use myfonty_core::{Config, Format};
use myfonty_e2e::harness::*;
use myfonty_e2e::typefixtures::{self, FontType};

/// Checks that are known not to apply to a fixture (the drawing, not the pipeline, causes them) and
/// are therefore never counted as FAIL in strict mode.
fn exempt(fixture: &str, check: &str) -> bool {
    match fixture {
        // contours broken on purpose / no letters: stems and heights are not comparable
        "stencil" | "icons" | "digits" | "script" => {
            matches!(check, "stem_target" | "counter_floor" | "squash_wgrow" | "h_drift" | "bar_ratio")
        }
        // a drawing with 11 glyphs: no letter pairs worth measuring
        _ => false,
    }
}

fn strict_default() -> bool {
    match std::env::var("MYFONTY_QUALITY_STRICT") {
        Ok(v) => !(v == "0" || v.eq_ignore_ascii_case("false")),
        Err(_) => true,
    }
}

fn require_python() -> Option<PathBuf> {
    let p = python();
    if p.is_none() {
        assert!(
            std::env::var_os("MYFONTY_REQUIRE_PYTHON").is_none(),
            "MYFONTY_REQUIRE_PYTHON is set but MYFONTY_PYTHON is not"
        );
        eprintln!("SKIP: MYFONTY_PYTHON not set (weight quality gate)");
    }
    p
}

fn config(p: &Project, dir: &Path, family: &str) -> Config {
    let mut cfg = p.config("dist");
    cfg.input.dir = dir.to_path_buf();
    cfg.names.family = family.into();
    cfg.output.formats = [Format::Ttf, Format::Otf, Format::Woff, Format::Woff2].into();
    cfg.synthesis.auto_weights = true;
    cfg.synthesis.detect_weight = true;
    cfg
}

struct Outcome {
    fixture: String,
    json: serde_json::Value,
}

fn measure(python: &Path, fixture: &str, svg_dir: &Path) -> Outcome {
    let p = Project::empty();
    let cfg = config(&p, svg_dir, "QualityFix");
    let report = build(&cfg);
    let json_path = report.output_dir.parent().unwrap().join(format!("quality-{fixture}.json"));
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/weight_quality.py");
    let out = Command::new(python)
        .arg("-I")
        .arg(&script)
        .arg(&report.output_dir)
        .args(["--json"])
        .arg(&json_path)
        .args(["--quiet", "--label", fixture])
        .output()
        .unwrap_or_else(|e| panic!("cannot run {}: {e}", python.display()));
    assert!(
        out.status.success(),
        "weight_quality.py crashed on {fixture}:\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(&json_path).unwrap()).unwrap();
    if let Some(keep) = std::env::var_os("MYFONTY_QUALITY_KEEP").map(PathBuf::from) {
        let dest = keep.join(fixture);
        let _ = std::fs::remove_dir_all(&dest);
        std::fs::create_dir_all(&dest).unwrap();
        copy_dir(svg_dir, &dest.join("svg"));
        copy_dir(&report.output_dir, &dest.join("fonts"));
        std::fs::copy(&json_path, dest.join("quality.json")).unwrap();
    }
    Outcome { fixture: fixture.into(), json }
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if src.is_dir() {
            copy_dir(&src, &dst);
        } else {
            let _ = std::fs::copy(&src, &dst);
        }
    }
}

fn findings(o: &Outcome) -> Vec<&serde_json::Value> {
    o.json["checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| matches!(c["status"].as_str(), Some("WARN" | "FAIL")))
        .collect()
}

fn table(outcomes: &[Outcome]) -> String {
    let mut s =
        String::from("\nweight quality findings (fixture | weight | check | subject | value | limit | owner)\n");
    for o in outcomes {
        let sm = &o.json["summary"];
        s += &format!(
            "== {}: {} (pass {}, warn {}, fail {})\n",
            o.fixture, sm["verdict"], sm["pass"], sm["WARN"], sm["FAIL"]
        );
        for c in findings(o) {
            s += &format!(
                "  {:4} w={:<4} {:14} {:28} {:>9} (warn {}, fail {}) [{}]\n",
                c["status"].as_str().unwrap(),
                c["weight"],
                c["id"].as_str().unwrap(),
                c["subject"].as_str().unwrap_or("").chars().take(28).collect::<String>(),
                c["value"],
                c["warn"],
                c["fail"],
                c["owner"].as_str().unwrap_or("?")
            );
        }
    }
    s
}

fn run_all(fixtures: &[(&str, PathBuf)]) {
    let Some(py) = require_python() else { return };
    let mut outcomes = Vec::new();
    for (name, dir) in fixtures {
        outcomes.push(measure(&py, name, dir));
    }
    let strict = strict_default();
    eprintln!("{}", table(&outcomes));
    for o in &outcomes {
        let weights = o.json["series"]["upright"]["weights"].as_array().map_or(0, Vec::len);
        assert!(weights >= 1, "{}: the harness saw no static weights", o.fixture);
    }
    if strict {
        let mut fails = Vec::new();
        for o in &outcomes {
            for c in findings(o) {
                if c["status"] == "FAIL" && !exempt(&o.fixture, c["id"].as_str().unwrap_or("")) {
                    fails
                        .push(format!("{} w={} {} {} = {}", o.fixture, c["weight"], c["id"], c["subject"], c["value"]));
                }
            }
        }
        assert!(
            fails.is_empty(),
            "weight quality FAILs (set MYFONTY_QUALITY_STRICT=0 to only print them):\n{}",
            fails.join("\n")
        );
    }
}

/// The eight font types of `typefixtures` (few glyphs each: the type-specific checks and OTS) plus the
/// blocky sans with 30 letters (the heights, pair spacing and counter checks need real letters).
#[test]
fn generated_weights_pass_the_independent_quality_gate() {
    if python().is_none() {
        let _ = require_python();
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let mut fixtures: Vec<(&str, PathBuf)> = Vec::new();
    for ty in FontType::ALL {
        let d = tmp.path().join(format!("svg-{}", ty.name()));
        typefixtures::write(&d, ty);
        fixtures.push((ty.name(), d));
    }
    let sans = tmp.path().join("svg-sans");
    typefixtures::write_regular_sans(&sans);
    fixtures.push(("sans", sans));
    run_all(&fixtures);
}

/// The full-alphabet sans alone, with strict limits (default; `MYFONTY_QUALITY_STRICT=0` only prints).
#[test]
fn procedural_sans_family_is_measured_on_every_letter() {
    let Some(py) = require_python() else { return };
    let tmp = tempfile::tempdir().unwrap();
    let sans = tmp.path().join("svg-sans");
    let n = typefixtures::write_regular_sans(&sans);
    assert!(n >= 28, "{n}");
    let o = measure(&py, "sans", &sans);
    let up = &o.json["series"]["upright"];
    assert!(up["weights"].as_array().unwrap().len() >= 3, "{up}");
    // the Latin checks ran (heights, stems and pairs), not only the generic fallback
    let ids: Vec<&str> = o.json["checks"].as_array().unwrap().iter().filter_map(|c| c["id"].as_str()).collect();
    for want in ["stem_target", "h_dev", "h_spread", "pair_collide", "selfx_new", "ots"] {
        assert!(ids.contains(&want), "missing check {want}; got {ids:?}");
    }
    eprintln!("{}", table(std::slice::from_ref(&o)));
    if strict_default() {
        let fails: Vec<String> = findings(&o)
            .into_iter()
            .filter(|c| c["status"] == "FAIL")
            .map(|c| format!("w={} {} {} = {}", c["weight"], c["id"], c["subject"], c["value"]))
            .collect();
        assert!(fails.is_empty(), "sans FAILs:\n{}", fails.join("\n"));
    }
}

/// Letters drawn as overlapping strokes (how stroke-based artwork arrives) must still get a family: at
/// the moment the planner refuses every weight for this design (`MF079`, "a h n r ... lose counters or
/// strokes"). `MYFONTY_QUALITY_STROKE=1` turns that into a failure; otherwise it is only reported.
#[test]
fn stroke_built_letters_get_a_family() {
    let Some(py) = require_python() else { return };
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("svg-stroke-sans");
    typefixtures::write_stroke_sans(&dir);
    let o = measure(&py, "stroke-sans", &dir);
    let weights = o.json["series"]["upright"]["weights"].as_array().unwrap().len();
    eprintln!("{}\nstroke-sans: {weights} weight(s) built", table(std::slice::from_ref(&o)));
    if std::env::var("MYFONTY_QUALITY_STROKE").is_ok_and(|v| v == "1") {
        assert!(weights >= 3, "a design drawn with overlapping strokes got only {weights} weight(s)");
    }
}
