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

/// Where `weight` sits between the masters of `font`: `(a, b, t)` for [`myfonty_sfnt::build_ttf_instance`].
pub(crate) fn instance_bracket(font: &Font, weight: f32) -> Result<(usize, usize, f64)> {
    let b = myfonty_import::instance_bracket(font, weight)?;
    Ok((b.a, b.b, b.t))
}

/// Every glyph of every master as quadratic contours with one point structure: the variable font
/// writes them, the static instances evaluate them.
pub(crate) fn quad_masters(font: &Font, tolerance: f64) -> Result<myfonty_sfnt::QuadMasters> {
    myfonty_sfnt::QuadMasters::convert(font, tolerance)
}

/// The variable TrueType font (fvar/gvar/avar/STAT/HVAR/MVAR) of a multi-master `font`, from its
/// converted masters. Also returns the `(usWinAscent, usWinDescent)` the font carries, which the
/// static instances share.
pub(crate) fn build_variable_ttf(font: &Font, quads: &myfonty_sfnt::QuadMasters) -> Result<(Vec<u8>, (i32, i32))> {
    myfonty_sfnt::build_variable_ttf_with_quads(font, quads)
}
