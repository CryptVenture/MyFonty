//! SVG folder import. See docs/GLYPH-NAMING.md and docs/PLACEMENT.md.
pub mod agl;
pub mod compat;
pub mod generate;
pub mod geom;
pub mod instance;
pub mod kerning;
pub mod naming;
pub mod orient;
mod pipeline;
pub mod placement;
mod scan;
pub mod spacing;
pub mod svg;
pub mod synth;
mod weights;
pub use instance::instance_font;
use myfonty_model::*;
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
}

/// Cheap pass: list SVG files and resolve names. No geometry is parsed.
pub fn scan(cfg: &Config) -> Result<ScanResult> {
    scan::scan(cfg)
}

/// Full import: parse SVGs, scale/place, auto-generate glyphs, return a ready `Font`.
pub fn import(cfg: &Config, progress: &dyn ProgressSink) -> Result<ImportResult> {
    pipeline::run(cfg, progress)
}
