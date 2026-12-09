//! Table-driven encoding of one static font into the requested formats. The base font and every
//! weight instance go through the same functions.

use std::collections::BTreeSet;

use myfonty_model::{Config, Diagnostic, Error, Font, Format, Result};
use rayon::prelude::*;

/// The sfnt flavours a set of formats is derived from.
pub(crate) struct Sfnts {
    pub ttf: Option<Vec<u8>>,
    pub otf: Option<Vec<u8>>,
}

pub(crate) fn needs_ttf(formats: &BTreeSet<Format>) -> bool {
    [Format::Ttf, Format::Woff, Format::Woff2, Format::Eot].iter().any(|f| formats.contains(f))
}

/// Build the TrueType and/or CFF sfnt the formats need (in parallel when both are wanted).
pub(crate) fn build_sfnts(font: &Font, cfg: &Config) -> Result<Sfnts> {
    build_sfnts_with_extent(font, cfg, None, None)
}

/// The variable font's converted masters and where a static instance sits between two of them
/// (`(a, b, t)`, see `myfonty_import::instance_bracket`).
pub(crate) type FromMasters<'a> = (&'a myfonty_sfnt::QuadMasters, (usize, usize, f64));

/// Like [`build_sfnts`] with the family-wide `usWinAscent` / `usWinDescent` extent of a weight family.
/// With `masters` the TrueType glyph points are the variable font's masters evaluated at the instance
/// (the static font is the variable font at that weight, point for point); without, each glyph is
/// converted from its own outline.
pub(crate) fn build_sfnts_with_extent(
    font: &Font,
    cfg: &Config,
    win: Option<(i32, i32)>,
    masters: Option<FromMasters<'_>>,
) -> Result<Sfnts> {
    let formats = &cfg.output.formats;
    let need_ttf = needs_ttf(formats);
    let need_otf = formats.contains(&Format::Otf);
    let (ttf, otf) = rayon::join(
        || {
            let tol = f64::from(cfg.metrics.tolerance);
            need_ttf
                .then(|| match masters {
                    Some((q, at)) => myfonty_sfnt::build_ttf_instance(font, tol, win, q, at),
                    None => myfonty_sfnt::build_ttf_with_win_extent(font, tol, win),
                })
                .transpose()
        },
        || need_otf.then(|| myfonty_sfnt::build_otf_with_win_extent(font, win)).transpose(),
    );
    Ok(Sfnts { ttf: ttf?, otf: otf? })
}

/// Structural validation of the sfnts; `file` (when given) is attached to each finding.
pub(crate) fn validate_sfnts(sfnts: &Sfnts, file: Option<&str>) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for (bytes, ext) in sfnts.ttf.iter().map(|b| (b, "ttf")).chain(sfnts.otf.iter().map(|b| (b, "otf"))) {
        out.extend(validate_bytes(bytes, file.map(|f| format!("{f}.{ext}")).as_deref()));
    }
    out
}

/// Validate one font file; findings without a location get `file`.
pub(crate) fn validate_bytes(bytes: &[u8], file: Option<&str>) -> Vec<Diagnostic> {
    let mut d = myfonty_sfnt::validate(bytes);
    if let Some(f) = file {
        for x in d.iter_mut().filter(|x| x.file.is_none()) {
            x.file = Some(f.into());
        }
    }
    d
}

fn need_sfnt(o: Option<&[u8]>) -> Result<&[u8]> {
    o.ok_or_else(|| Error::Build("required sfnt was not built".into()))
}

/// Every requested format as `(format, bytes)`, in `formats` order. New formats are one more arm here.
pub(crate) fn encode_formats(font: &Font, formats: &BTreeSet<Format>, sfnts: &Sfnts) -> Result<Vec<(Format, Vec<u8>)>> {
    let (ttf, otf) = (sfnts.ttf.as_deref(), sfnts.otf.as_deref());
    let jobs: Vec<Format> = formats.iter().copied().collect();
    jobs.par_iter()
        .map(|&fmt| {
            let bytes = match fmt {
                Format::Ttf => need_sfnt(ttf)?.to_vec(),
                Format::Otf => need_sfnt(otf)?.to_vec(),
                Format::Woff => myfonty_web::woff(need_sfnt(ttf)?)?,
                Format::Woff2 => myfonty_web::woff2(need_sfnt(ttf)?)?,
                Format::Eot => myfonty_web::eot(need_sfnt(ttf)?)?,
                Format::Svg => myfonty_web::svg_font(font)?.into_bytes(),
            };
            Ok((fmt, bytes))
        })
        .collect()
}

/// The formats a variable font can be delivered in: TrueType and its WOFF / WOFF2 wrappers.
pub(crate) fn variable_formats(formats: &BTreeSet<Format>) -> Vec<Format> {
    [Format::Ttf, Format::Woff, Format::Woff2].into_iter().filter(|f| formats.contains(f)).collect()
}

/// WOFF / WOFF2 / TTF files derived from the variable TrueType `ttf`.
pub(crate) fn encode_variable(ttf: &[u8], formats: &BTreeSet<Format>) -> Result<Vec<(Format, Vec<u8>)>> {
    variable_formats(formats)
        .into_iter()
        .map(|f| {
            let bytes = match f {
                Format::Woff => myfonty_web::woff(ttf)?,
                Format::Woff2 => myfonty_web::woff2(ttf)?,
                _ => ttf.to_vec(),
            };
            Ok((f, bytes))
        })
        .collect()
}
