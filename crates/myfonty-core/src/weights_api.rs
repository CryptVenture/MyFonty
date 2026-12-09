//! The two entry points owned by the weights pipeline of the sibling crates. Everything in core
//! reaches them through here so the integration is one place.
//!
//! * `myfonty_import::instance_font(font, name, weight)`: a static font at `weight`, interpolated from
//!   the masters (names.subfamily = `name`, style.weight = `weight`).
//! * `myfonty_sfnt::build_variable_ttf(font, tolerance)`: the variable TrueType font.

use myfonty_model::{Font, Result};

/// A static font at `weight` made from the masters of `font`.
pub(crate) fn instance_font(font: &Font, name: &str, weight: f32) -> Result<Font> {
    myfonty_import::instance_font(font, name, weight)
}

/// The variable TrueType font (fvar/gvar/avar/STAT/HVAR/MVAR) of a multi-master `font`.
/// Also returns the `(usWinAscent, usWinDescent)` the font carries, which the static instances share.
pub(crate) fn build_variable_ttf(font: &Font, tolerance: f64) -> Result<(Vec<u8>, (i32, i32))> {
    myfonty_sfnt::build_variable_ttf_with_extent(font, tolerance)
}
