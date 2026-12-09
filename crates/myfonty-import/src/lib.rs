//! SVG folder import. See docs/GLYPH-NAMING.md and docs/PLACEMENT.md.
pub mod agl;
pub mod compat;
pub mod generate;
pub mod geom;
pub mod instance;
mod italic;
pub mod kerning;
pub mod naming;
pub mod orient;
mod pipeline;
pub mod placement;
mod plan;
mod respace;
mod scan;
pub mod spacing;
pub mod svg;
pub mod synth;
pub mod synth_italic;
pub mod weightcal;
mod weights;
pub use instance::{Bracket, instance_bracket, instance_font};
use myfonty_model::*;
pub use plan::{DETECT_THRESHOLD, DroppedWeight, ReachLimits, STANDARD_WEIGHTS, WeightPlan, plan_weights};
pub use weights::weight_name;

/// How a file stem maps to Unicode (output of the naming rules).
#[derive(Debug, Clone, PartialEq)]
pub enum Mapping {
    NotDef,
    Codepoint(char),
    Ligature(Vec<char>),
    /// `base.tag` alternate: base mapping + feature tag.
    Alternate {
        base: Box<Mapping>,
        tag: String,
    },
    Unmapped,
}

#[derive(Debug, Clone)]
pub struct ScanEntry {
    pub file: std::path::PathBuf,
    pub stem: String,
    pub mapping: Mapping,
    pub glyph_name: String,
}

#[derive(Debug, Clone, Default)]
pub struct ScanResult {
    pub entries: Vec<ScanEntry>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone)]
pub struct ImportResult {
    pub font: Font,
    pub diagnostics: Vec<Diagnostic>,
    /// Per-glyph side bearings after spacing (by glyph name before uniquing; imported glyphs only).
    pub spacing: spacing::SpacingReport,
    /// The italic companion when `italic.enabled` (docs/ITALICS.md). `font` is the upright family.
    pub italic: Option<ItalicImport>,
}

/// The italic companion of an imported family.
#[derive(Debug, Clone)]
pub struct ItalicImport {
    /// Same glyph order as the upright font. A multi-weight family carries `variation` too (same
    /// axis, masters and instances as the upright; instance names are the upright style names).
    pub font: Font,
    /// Lean in degrees (positive = to the right) the font was made with.
    pub angle: f32,
    /// Glyphs taken from `italic.dir`, by glyph name (imported, non-empty glyphs only).
    pub drawn: Vec<String>,
    /// Imported glyphs that were synthesized from the upright, by glyph name.
    pub synthesized: Vec<String>,
}

/// Cheap pass: list SVG files and resolve names. No geometry is parsed.
pub fn scan(cfg: &Config) -> Result<ScanResult> {
    scan::scan(cfg)
}

/// Full import: parse SVGs, scale/place, auto-generate glyphs, return a ready `Font`.
pub fn import(cfg: &Config, progress: &dyn ProgressSink) -> Result<ImportResult> {
    pipeline::run(cfg, progress)
}

/// Dominant lean in degrees (positive = to the right) of the glyphs in `dir`, or of `cfg.input.dir`
/// when `dir` is `None`. `None` when the glyphs have no long straight stems to measure (icons,
/// brush faces). Used to suggest `italic.angle` from a drawn italic folder and to spot an upright
/// font that already leans.
pub fn detect_lean(cfg: &Config, dir: Option<&std::path::Path>, progress: &dyn ProgressSink) -> Result<Option<f32>> {
    Ok(italic::detect(cfg, dir, progress)?.map(|l| ((l * 10.0).round() / 10.0) as f32))
}
