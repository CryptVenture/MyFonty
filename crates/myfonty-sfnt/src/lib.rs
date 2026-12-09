//! sfnt writers. See docs/FORMATS.md.
use myfonty_model::*;

mod cff;
mod common;
mod gpos;
mod opentype;
mod os2_data;
mod truetype;
mod validate;
mod validate_var;
mod variable;
mod varmodel;

pub use common::{
    Flavor, GlyphBounds, ResolvedNames, Table, assemble, common_tables, common_tables_with_bounds, family_win_extent,
    maxp_cff, outline_bounds, post_glyph_names, resolve_names, set_loca_format, table_checksum,
};
pub use gpos::{KernLayout, KerningStats, LEGACY_KERN_MAX_PAIRS, kerning_stats};
pub use opentype::build_otf_with_win_extent;
pub use truetype::{DEFAULT_TOLERANCE, build_ttf_with_tolerance, build_ttf_with_win_extent};
pub use validate::{describe, validate};
pub use variable::{
    GlyphPoints, QuadMasters, build_ttf_instance, build_variable_ttf, build_variable_ttf_with_extent,
    build_variable_ttf_with_quads, compatible_master_points,
};

/// TrueType (glyf) font bytes (cubic -> quadratic tolerance 0.5 font unit).
pub fn build_ttf(font: &Font) -> Result<Vec<u8>> {
    truetype::build_ttf(font)
}
/// OpenType/CFF font bytes.
pub fn build_otf(font: &Font) -> Result<Vec<u8>> {
    opentype::build_otf(font)
}
