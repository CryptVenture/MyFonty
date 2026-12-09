//! Build helpers shared by the scenarios.

use std::path::{Path, PathBuf};

use myfonty_core::{BuildReport, Config, Diagnostic, Format, NullSink, Severity};
use tempfile::TempDir;

use crate::fixtures::{self, FixtureGlyph, Layout};

/// Fixed `head.created/modified` so builds are reproducible.
pub const TIMESTAMP: i64 = 1_700_000_000;
pub const FAMILY: &str = "E2E Sans";

/// A temporary project: an `svg/` input folder and any number of output folders.
pub struct Project {
    pub tmp: TempDir,
    pub input: PathBuf,
}

impl Project {
    pub fn empty() -> Self {
        let tmp = tempfile::tempdir().expect("tempdir");
        let input = tmp.path().join("svg");
        std::fs::create_dir_all(&input).unwrap();
        Self { tmp, input }
    }

    /// Full synthetic alphabet plus ligature, alternate and an unmappable file.
    pub fn alphabet(layout: Layout) -> (Self, Vec<FixtureGlyph>) {
        let p = Self::empty();
        let glyphs = fixtures::write_alphabet(&p.input, layout);
        fixtures::write_extras(&p.input, layout);
        (p, glyphs)
    }

    /// Config with every format enabled, fixed timestamp and `out_name` below the temp dir.
    pub fn config(&self, out_name: &str) -> Config {
        let mut cfg = Config::default();
        cfg.input.dir = self.input.clone();
        cfg.output.dir = self.tmp.path().join(out_name);
        cfg.output.formats = Format::ALL.into_iter().collect();
        cfg.output.timestamp = Some(TIMESTAMP);
        cfg.names.family = FAMILY.into();
        cfg
    }
}

pub fn build(cfg: &Config) -> BuildReport {
    myfonty_core::build(cfg, &NullSink).unwrap_or_else(|e| panic!("build failed: {e}\n{}", describe_error(&e)))
}

pub fn describe_error(e: &myfonty_core::Error) -> String {
    match e {
        myfonty_core::Error::Diagnostics(d) => {
            d.iter().map(|d| format!("  {}: {}", d.code, d.message)).collect::<Vec<_>>().join("\n")
        }
        _ => String::new(),
    }
}

pub fn artifact_path(report: &BuildReport, format: Format) -> PathBuf {
    let a = report
        .artifacts
        .iter()
        .find(|a| a.format == Some(format))
        .unwrap_or_else(|| panic!("no {format:?} artifact in report: {:?}", report.artifacts));
    report.output_dir.join(&a.file_name)
}

pub fn read_artifact(report: &BuildReport, format: Format) -> Vec<u8> {
    let p = artifact_path(report, format);
    std::fs::read(&p).unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()))
}

pub fn has_code(diags: &[Diagnostic], code: &str) -> bool {
    diags.iter().any(|d| d.code == code)
}

pub fn errors(diags: &[Diagnostic]) -> Vec<&Diagnostic> {
    diags.iter().filter(|d| d.severity == Severity::Error).collect()
}

/// Interpreter configured for the fontTools cross-validation (`MYFONTY_PYTHON`), if any.
pub fn python() -> Option<PathBuf> {
    std::env::var_os("MYFONTY_PYTHON").map(PathBuf::from).filter(|p| !p.as_os_str().is_empty())
}

/// Directory holding the committed fixtures (`tests/fixtures`).
pub fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

/// True when the temp filesystem distinguishes `a` from `A`.
pub fn fs_is_case_sensitive(dir: &Path) -> bool {
    let probe = dir.join("CaSeProbe");
    std::fs::write(&probe, b"x").unwrap();
    let sensitive = !dir.join("caseprobe").exists();
    let _ = std::fs::remove_file(probe);
    sensitive
}
