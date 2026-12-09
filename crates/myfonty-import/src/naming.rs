//! Filename-stem -> Unicode mapping rules (docs/GLYPH-NAMING.md). Owned by the naming agent.
use crate::Mapping;
use myfonty_model::GlyphOverride;

#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub mapping: Mapping,
    /// PostScript glyph name (valid, not yet de-duplicated).
    pub glyph_name: String,
}

/// Resolve one file stem (already NFC-normalised by the caller or here) to a mapping + glyph name.
pub fn resolve_stem(stem: &str, _over: Option<&GlyphOverride>) -> Resolved {
    Resolved { mapping: Mapping::Unmapped, glyph_name: stem.to_string() }
}
