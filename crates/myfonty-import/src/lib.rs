//! SVG folder import. See docs/GLYPH-NAMING.md and docs/PLACEMENT.md.
pub mod naming;
use myfonty_model::*;

/// How a file stem maps to Unicode (output of the naming rules).
#[derive(Debug, Clone, PartialEq)]
pub enum Mapping {
    NotDef,
    Codepoint(char),
    Ligature(Vec<char>),
    /// `base.tag` alternate: base mapping + feature tag.
    Alternate { base: Box<Mapping>, tag: String },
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
}

/// Cheap pass: list SVG files and resolve names. No geometry is parsed.
pub fn scan(_cfg: &Config) -> Result<ScanResult> { Err(Error::NotImplemented("import::scan")) }

/// Full import: parse SVGs, scale/place, auto-generate glyphs, return a ready `Font`.
pub fn import(_cfg: &Config, _progress: &dyn ProgressSink) -> Result<ImportResult> { Err(Error::NotImplemented("import::import")) }
