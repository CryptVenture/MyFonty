//! sfnt writers. See docs/FORMATS.md.
use myfonty_model::*;

/// TrueType (glyf) font bytes.
pub fn build_ttf(_font: &Font) -> Result<Vec<u8>> { Err(Error::NotImplemented("sfnt::build_ttf")) }
/// OpenType/CFF font bytes.
pub fn build_otf(_font: &Font) -> Result<Vec<u8>> { Err(Error::NotImplemented("sfnt::build_otf")) }
/// Structural validation of an sfnt; returns findings (empty = clean).
pub fn validate(_sfnt: &[u8]) -> Vec<Diagnostic> { vec![Diagnostic::error("MF090", "validate not implemented")] }
