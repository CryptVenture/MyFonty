//! Web/legacy formats and companion files. See docs/FORMATS.md and docs/WEB-USAGE.md.
//!
//! Every function is a pure transformation (`fn(&[u8]) -> Vec<u8>` or `fn(&Font) -> String`),
//! except [`specimen`], which reads the already-written font file from `cfg.output.dir` to embed it.

mod css;
mod eot;
mod escape;
mod manifest;
mod sfnt_reader;
mod specimen;
mod svgfont;
mod weights;
mod woff;
mod woff2;
mod woff2_glyf;

#[cfg(test)]
mod testfont;

pub use css::css;
pub use eot::eot;
pub use manifest::{manifest, sha256_hex};
pub use specimen::{specimen, specimen_embedded, specimen_with_font};
pub use svgfont::svg_font;
pub use weights::{WeightSummary, weight_range, weight_summaries};
pub use woff::woff;
pub use woff2::woff2;
