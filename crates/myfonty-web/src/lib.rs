//! Web/legacy formats and companion files. See docs/FORMATS.md.
use myfonty_model::*;

/// `sfnt` must be a TrueType-flavoured (or CFF) sfnt.
pub fn woff(_sfnt: &[u8]) -> Result<Vec<u8>> { Err(Error::NotImplemented("web::woff")) }
pub fn woff2(_sfnt: &[u8]) -> Result<Vec<u8>> { Err(Error::NotImplemented("web::woff2")) }
pub fn eot(_ttf: &[u8]) -> Result<Vec<u8>> { Err(Error::NotImplemented("web::eot")) }
pub fn svg_font(_font: &Font) -> Result<String> { Err(Error::NotImplemented("web::svg_font")) }
/// `artifacts` = the font files already produced (used for `src:` ordering).
pub fn css(_font: &Font, _cfg: &Config, _artifacts: &[Artifact]) -> Result<String> { Err(Error::NotImplemented("web::css")) }
pub fn specimen(_font: &Font, _cfg: &Config, _artifacts: &[Artifact]) -> Result<String> { Err(Error::NotImplemented("web::specimen")) }
/// Machine-readable build manifest (`myfonty.json` contents).
pub fn manifest(_font: &Font, _artifacts: &[Artifact]) -> Result<String> { Err(Error::NotImplemented("web::manifest")) }
