//! Cross-validation with fontTools / OTS. Runs only when `MYFONTY_PYTHON` points at a Python that
//! has `fonttools` and `brotli` installed (CI does this). Set `MYFONTY_REQUIRE_PYTHON=1` to turn the
//! skip into a failure.

use std::process::Command;

use myfonty_core::Format;
use myfonty_e2e::fixtures::Layout;
use myfonty_e2e::harness::*;

fn run_crossval(layout: Layout) {
    let Some(python) = python() else {
        assert!(
            std::env::var_os("MYFONTY_REQUIRE_PYTHON").is_none(),
            "MYFONTY_REQUIRE_PYTHON is set but MYFONTY_PYTHON is not"
        );
        eprintln!("SKIP: MYFONTY_PYTHON not set (fontTools cross-validation)");
        return;
    };
    let (project, _) = Project::alphabet(layout);
    let report = build(&project.config("dist"));
    let ttf = artifact_path(&report, Format::Ttf);
    let base = ttf.file_stem().unwrap().to_string_lossy().into_owned();
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/crossval.py");
    let out = Command::new(&python)
        .arg("-I") // isolated mode: ignore PYTHON* env and the current directory
        .arg(&script)
        .arg(&report.output_dir)
        .arg(&base)
        .output()
        .unwrap_or_else(|e| panic!("cannot run {}: {e}", python.display()));
    assert!(
        out.status.success(),
        "fontTools cross-validation failed:\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn fonttools_agrees_tight() {
    run_crossval(Layout::Tight);
}

#[test]
fn fonttools_agrees_frame() {
    run_crossval(Layout::Frame);
}
