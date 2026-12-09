//! The italic companion: configuration checks, the cheap folder scan and the lean detection the
//! front ends use. The synthesis itself lives in `myfonty-import` (`italic.rs`, `synth_italic.rs`).
//! See docs/ITALICS.md.

use std::collections::BTreeSet;
use std::path::PathBuf;

use myfonty_model::{Config, DEFAULT_ITALIC_ANGLE, Diagnostic, Error, NullSink, Result};
use serde::Serialize;

pub use myfonty_model::ITALIC_ANGLE_RANGE;

/// Check `[italic]`: the angle range, no clash with `style.italic`, a folder that exists and is not
/// one of the weight folders. A config without `italic.enabled` is always valid.
pub fn validate_italic(cfg: &Config) -> Result<()> {
    let ic = &cfg.italic;
    ic.check(cfg.style.italic)?;
    if !ic.enabled {
        return Ok(());
    }
    if let Some(dir) = &ic.dir {
        if !dir.is_dir() {
            return Err(Error::Config(format!("italic.dir `{}` does not exist or is not a folder", dir.display())));
        }
        let same = |a: &std::path::Path, b: &std::path::Path| match (a.canonicalize(), b.canonicalize()) {
            (Ok(x), Ok(y)) => x == y,
            _ => crate::tidy_path(a) == crate::tidy_path(b),
        };
        // Automatic weights are synthesized, so they never have a folder to clash with.
        if same(dir, &cfg.input.dir) || cfg.masters.iter().any(|m| m.dir.as_deref().is_some_and(|d| same(dir, d))) {
            return Err(Error::Config(format!(
                "italic.dir `{}` is already used for a weight; the italic glyphs need a folder of their own",
                dir.display()
            )));
        }
    }
    Ok(())
}

/// The rules a front end shows for the italic settings, decided once here.
#[derive(Debug, Clone, Serialize)]
pub struct ItalicDefaults {
    /// Angle a new italic starts with (degrees to the right).
    pub angle: f32,
    pub min_angle: f32,
    pub max_angle: f32,
}

pub fn italic_defaults() -> ItalicDefaults {
    ItalicDefaults {
        angle: DEFAULT_ITALIC_ANGLE,
        min_angle: *ITALIC_ANGLE_RANGE.start(),
        max_angle: *ITALIC_ANGLE_RANGE.end(),
    }
}

/// Which glyphs of the upright folder the italic folder covers (a folder scan, no geometry).
#[derive(Debug, Clone, Serialize)]
pub struct ItalicScan {
    pub enabled: bool,
    pub angle: f32,
    pub dir: Option<PathBuf>,
    /// SVG files in the italic folder (0 without one).
    pub files: usize,
    /// Upright glyphs the italic folder draws.
    pub drawn: usize,
    /// Upright glyphs that will be synthesized (`total - drawn`).
    pub synthesized: usize,
    /// Upright glyphs in total.
    pub total: usize,
    /// File stems of the upright glyphs the italic folder lacks (synthesized).
    pub fallback: Vec<String>,
    /// File stems only the italic folder has (ignored).
    pub extra: Vec<String>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Compare the upright folder with `italic.dir` by resolved glyph name, the way the importer matches
/// them. Cheap; works before `italic.enabled` is ticked so a front end can show coverage while the
/// folder is being chosen. Without a folder every glyph is synthesized.
pub fn scan_italic(cfg: &Config) -> Result<ScanItalicResult> {
    crate::validate_ignore(cfg)?;
    let base = myfonty_import::scan(cfg)?;
    let total = base.entries.len();
    let mut out = ItalicScan {
        enabled: cfg.italic.enabled,
        angle: cfg.italic.angle,
        dir: cfg.italic.dir.clone(),
        files: 0,
        drawn: 0,
        synthesized: total,
        total,
        fallback: Vec::new(),
        extra: Vec::new(),
        diagnostics: Vec::new(),
    };
    if let Some(dir) = &cfg.italic.dir {
        let mut c = cfg.clone();
        c.input.dir = dir.clone();
        let it = myfonty_import::scan(&c)?;
        let names: BTreeSet<&str> = it.entries.iter().map(|e| e.glyph_name.as_str()).collect();
        let base_names: BTreeSet<&str> = base.entries.iter().map(|e| e.glyph_name.as_str()).collect();
        out.files = it.entries.len();
        out.fallback =
            base.entries.iter().filter(|e| !names.contains(e.glyph_name.as_str())).map(|e| e.stem.clone()).collect();
        out.extra =
            it.entries.iter().filter(|e| !base_names.contains(e.glyph_name.as_str())).map(|e| e.stem.clone()).collect();
        out.drawn = total - out.fallback.len();
        out.synthesized = out.fallback.len();
        out.diagnostics = crate::suppress(
            cfg,
            it.diagnostics
                .into_iter()
                .map(|mut d| {
                    d.message = format!("italic folder: {}", d.message);
                    d
                })
                .collect(),
        );
    }
    Ok(out)
}

/// Return type of [`scan_italic`] (an alias so the doc comment above stays readable).
pub type ScanItalicResult = ItalicScan;

/// What the glyphs say about the lean, and the angle MyFonty would suggest.
#[derive(Debug, Clone, Serialize)]
pub struct LeanDetection {
    /// Lean of the upright glyphs (degrees, positive = right); `None` when there is nothing to
    /// measure (icons, brush faces).
    pub upright: Option<f32>,
    /// Lean of the drawn italic glyphs; `None` without a folder or without measurable stems.
    pub drawn: Option<f32>,
    /// The `italic.angle` to use: the drawn lean when there is one, 0 for an upright that already
    /// leans (do not slant twice), otherwise the default.
    pub suggested: f32,
    /// One sentence the front end can show.
    pub note: String,
}

/// Measure the lean of the upright glyphs and of the drawn italic folder and suggest `italic.angle`.
pub fn detect_italic_lean(cfg: &Config) -> Result<LeanDetection> {
    crate::validate_ignore(cfg)?;
    let upright = myfonty_import::detect_lean(cfg, None, &NullSink)?;
    let drawn = match &cfg.italic.dir {
        Some(dir) if dir.is_dir() => myfonty_import::detect_lean(cfg, Some(dir), &NullSink)?,
        _ => None,
    };
    let leaning = upright.filter(|l| l.abs() >= 4.0);
    let (suggested, note) = match (drawn, leaning) {
        (Some(d), _) => (d.round(), format!("the drawn italic glyphs lean about {d:.1} degrees")),
        (None, Some(u)) => (
            0.0,
            format!("the upright glyphs already lean about {u:.1} degrees; 0 keeps the lean instead of slanting twice"),
        ),
        (None, None) => (
            DEFAULT_ITALIC_ANGLE,
            format!("no lean found to measure; {DEFAULT_ITALIC_ANGLE} degrees is the usual slant"),
        ),
    };
    Ok(LeanDetection { upright, drawn, suggested, note })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svg(dir: &std::path::Path, stem: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(
            dir.join(format!("{stem}.svg")),
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\"><rect x=\"20\" y=\"20\" width=\"60\" height=\"60\"/></svg>",
        )
        .unwrap();
    }

    fn cfg(root: &std::path::Path) -> Config {
        let mut c = Config::default();
        c.input.dir = root.join("up");
        c
    }

    #[test]
    fn defaults_come_from_the_core() {
        let d = italic_defaults();
        assert_eq!((d.angle, d.min_angle, d.max_angle), (DEFAULT_ITALIC_ANGLE, -30.0, 30.0));
        assert!(ITALIC_ANGLE_RANGE.contains(&d.angle));
    }

    #[test]
    fn validation_covers_angle_conflicts_and_folders() {
        let t = tempfile::tempdir().unwrap();
        let mut c = cfg(t.path());
        assert!(validate_italic(&c).is_ok(), "off is always valid");
        c.italic.enabled = true;
        assert!(validate_italic(&c).is_ok());
        c.italic.angle = 40.0;
        assert!(validate_italic(&c).is_err());
        c.italic.angle = 12.0;
        c.style.italic = true;
        assert!(validate_italic(&c).unwrap_err().to_string().contains("style.italic"));
        c.style.italic = false;
        c.italic.dir = Some(t.path().join("missing"));
        assert!(validate_italic(&c).unwrap_err().to_string().contains("does not exist"));
        std::fs::create_dir_all(t.path().join("up")).unwrap();
        c.italic.dir = Some(t.path().join("up"));
        assert!(validate_italic(&c).unwrap_err().to_string().contains("already used for a weight"));
        c.italic.dir = Some(t.path().join("it"));
        std::fs::create_dir_all(t.path().join("it")).unwrap();
        assert!(validate_italic(&c).is_ok());
        c.masters = vec![myfonty_model::MasterConfig {
            name: "Bold".into(),
            weight: 700,
            dir: Some(t.path().join("it")),
            grow: None,
        }];
        assert!(validate_italic(&c).is_err(), "a weight folder cannot double as the italic folder");
    }

    #[test]
    fn scan_reports_drawn_synthesized_and_ignored_glyphs() {
        let t = tempfile::tempdir().unwrap();
        for s in ["A", "B", "C"] {
            svg(&t.path().join("up"), s);
        }
        for s in ["A", "Z"] {
            svg(&t.path().join("it"), s);
        }
        let mut c = cfg(t.path());
        let none = scan_italic(&c).unwrap();
        assert_eq!((none.total, none.drawn, none.synthesized, none.files), (3, 0, 3, 0));
        c.italic.enabled = true;
        c.italic.dir = Some(t.path().join("it"));
        let s = scan_italic(&c).unwrap();
        assert_eq!((s.total, s.drawn, s.synthesized, s.files), (3, 1, 2, 2));
        assert_eq!(s.fallback, ["B", "C"]);
        assert_eq!(s.extra, ["Z"]);
    }

    #[test]
    fn lean_detection_without_stems_suggests_the_default() {
        let t = tempfile::tempdir().unwrap();
        svg(&t.path().join("up"), "A");
        let d = detect_italic_lean(&cfg(t.path())).unwrap();
        assert!(d.drawn.is_none());
        assert!(d.suggested == 0.0 || d.suggested == DEFAULT_ITALIC_ANGLE);
        assert!(d.upright.is_none_or(|l| l.abs() < 1.0), "a square leans nowhere: {d:?}");
        assert_eq!(d.suggested, DEFAULT_ITALIC_ANGLE);
    }
}
