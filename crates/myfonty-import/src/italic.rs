//! The italic companion of the family (docs/ITALICS.md).
//!
//! Called after the upright import (and the weight masters, when there are any). Per glyph the
//! italic is either **drawn** (the glyph exists in `italic.dir`) or **synthesized** (the upright
//! outline, optionally stem-compensated, sheared). Every weight of the upright family gets an
//! italic counterpart:
//!
//! * a synthesized glyph is sheared at every weight (`synth_italic::slant` is affine, so the masters
//!   stay point-compatible), then re-spaced and re-kerned by the optical engine on the slanted shapes;
//! * a drawn glyph is the italic at the base weight. It is first fitted to the upright masters by
//!   the repair ladder (`compat.rs`, on the de-slanted drawing so the comparison is fair); the other
//!   weights carry the *change the upright makes* (`master - base`, sheared) on top of the drawn
//!   glyph. A glyph that cannot be repaired falls back to the synthesized slant with `MF143`;
//! * every glyph is processed on its own and may fall back to the upright outline (`MF145`): the
//!   italic never fails a build.
//!
//! Diagnostics (`MF140`-`MF146`): see docs/ITALICS.md.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use kurbo::BezPath;
use myfonty_model::{
    Config, CornerStyle, Diagnostic, Error, Font, Glyph, GlyphKind, Master, MasterGlyph, ProgressEvent, ProgressSink,
    Result, Severity, SpacingMode, Stage, Variation, italic_style_name,
};
use rayon::prelude::*;

use crate::ItalicImport;
use crate::compat::Family;
use crate::geom::{self, Contour};
use crate::pipeline::{self, StageOut};
use crate::respace::{master_kerning, respace_glyphs};
use crate::synth::{self, GrowParams};
use crate::synth_italic as si;
use crate::weights::same_dir;

/// Most per-glyph detail lines per diagnostic family before a "... and N more" total.
const DETAIL_CAP: usize = 20;
/// Lean difference (degrees) between the drawn glyphs and `italic.angle` that earns a warning.
const ANGLE_TOLERANCE: f64 = 4.0;
/// Relative cap-height drift of the drawn folder (versus the upright) that earns a warning.
const HEIGHT_DRIFT: f64 = 0.04;
/// An upright font that already leans more than this (degrees) is reported before it is slanted again.
const ALREADY_LEANING: f64 = 4.0;

pub(crate) struct Built {
    pub import: ItalicImport,
    pub diags: Vec<Diagnostic>,
}

/// One glyph across all weights: outlines and advances per source (0 = base, then the masters).
struct GlyphOut {
    outlines: Vec<BezPath>,
    advances: Vec<u16>,
    drawn: bool,
    /// Why a drawn glyph was refused (the synthesized slant is used instead).
    refused: Option<String>,
    /// Why the slant itself was not possible: the upright outline is kept (a warning names it).
    kept: Option<String>,
}

fn cfg_err(msg: impl Into<String>) -> Error {
    Error::Config(msg.into())
}

/// Glyphs the optical engine may re-space after the slant: letters, digits, punctuation and symbols
/// of scripts whose glyphs stand on their own. Joined scripts (Arabic, Syriac, ...), Indic and
/// other connected or mark-based scripts, combining marks, zero-width glyphs and unmapped / private
/// use glyphs (icons) keep their advance: a uniform slant keeps joins and mark positions exact, a
/// per-glyph bearing change would not.
fn respaceable(m: &crate::Mapping, advance: u16) -> bool {
    use unicode_normalization::char::is_combining_mark;
    let Some(c) = crate::spacing::mapping_char(m) else { return false };
    if advance == 0 || is_combining_mark(c) {
        return false;
    }
    matches!(c as u32,
        0x20..=0x24F | 0x1E00..=0x1EFF | 0x2C60..=0x2C7F | 0xA720..=0xA7FF // Latin
        | 0x370..=0x3FF | 0x1F00..=0x1FFF // Greek
        | 0x400..=0x52F | 0x1C80..=0x1C8F | 0x2DE0..=0x2DFF | 0xA640..=0xA69F // Cyrillic
        | 0x2000..=0x2BFF // punctuation, currency, arrows, maths, box and geometric symbols
    )
}

/// Outline and advance of glyph `gi` in source `s` (0 = base, `n` = the n-th master).
fn source(font: &Font, s: usize, gi: usize) -> (&BezPath, u16) {
    match (s, &font.variation) {
        (s, Some(v)) if s > 0 => {
            let g = &v.masters[s - 1].glyphs[gi];
            (&g.outline, g.advance)
        }
        _ => (&font.glyphs[gi].outline, font.glyphs[gi].advance),
    }
}

/// Dominant lean (degrees, positive = right) of the long near-vertical edges of every glyph of
/// `font`; `None` when there are none (icons, scripts of round strokes, brush faces).
pub(crate) fn font_lean(font: &Font) -> Option<f64> {
    let xh = f64::from(font.metrics.x_height);
    let min_len = if xh > 0.0 { 0.25 * xh } else { 0.12 * f64::from(font.metrics.units_per_em) };
    si::measure_lean(font.glyphs.iter().filter(|g| g.kind == GlyphKind::Imported).map(|g| &g.outline), min_len.max(1.0))
}

/// Lean of the glyphs in `dir` (the upright folder when `None`), read with `cfg`'s settings.
pub(crate) fn detect(cfg: &Config, dir: Option<&Path>, progress: &dyn ProgressSink) -> Result<Option<f64>> {
    let mut c = cfg.clone();
    c.masters.clear();
    c.instances.clear();
    c.synthesis.auto_weights = false;
    c.italic = myfonty_model::ItalicConfig::default();
    if let Some(d) = dir {
        c.input.dir = d.to_path_buf();
    }
    let st = pipeline::stage(&c, None, progress, "")?;
    Ok(font_lean(&st.font))
}

pub(crate) fn build(cfg: &Config, base: &StageOut, progress: &dyn ProgressSink) -> Result<Built> {
    let ic = &cfg.italic;
    ic.check(cfg.style.italic)?;
    let angle = f64::from(ic.angle);
    let font = &base.font;
    let n = font.glyphs.len();
    let masters = font.variation.as_ref().map_or(0, |v| v.masters.len());
    let n_src = 1 + masters;
    let upem = f64::from(font.metrics.units_per_em);
    let xh = f64::from(font.metrics.x_height);
    let pivot = if xh > 0.0 { xh / 2.0 } else { upem * 0.25 };
    let mut diags: Vec<Diagnostic> = Vec::new();
    let emit = |message: String| {
        progress.emit(ProgressEvent { stage: Stage::Import, current: 0, total: n, message });
    };

    // ---- the drawn folder -----------------------------------------------------------------------
    let drawn = match &ic.dir {
        None => None,
        Some(dir) => {
            if !dir.is_dir() {
                return Err(cfg_err(format!("italic.dir `{}` does not exist or is not a folder", dir.display())));
            }
            if same_dir(dir, &cfg.input.dir)
                || cfg.masters.iter().any(|m| m.dir.as_deref().is_some_and(|d| same_dir(dir, d)))
            {
                return Err(cfg_err(format!(
                    "italic.dir `{}` is already used for a weight; the italic glyphs need a folder of their own",
                    dir.display()
                )));
            }
            match pipeline::stage_like_base(cfg, base, dir, progress, "[italic] ") {
                Ok(st) => {
                    for d in &st.diags {
                        if d.severity != Severity::Info {
                            let mut d = d.clone();
                            d.message = format!("italic folder: {}", d.message);
                            diags.push(d);
                        }
                    }
                    Some(st)
                }
                // An unusable folder never fails the build: the whole italic is synthesized.
                Err(Error::Diagnostics(found)) => {
                    for mut d in found {
                        d.severity = d.severity.min(Severity::Warning);
                        d.message = format!("italic folder: {}", d.message);
                        diags.push(d);
                    }
                    diags.push(Diagnostic::warning(
                        "MF141",
                        format!(
                            "no importable glyphs in the italic folder `{}`; every glyph is synthesized from the upright",
                            dir.display()
                        ),
                    ));
                    None
                }
                Err(e) => return Err(e),
            }
        }
    };
    let by_name: HashMap<&str, usize> = drawn
        .as_ref()
        .map(|d| {
            d.font
                .glyphs
                .iter()
                .enumerate()
                .filter(|(_, g)| g.kind == GlyphKind::Imported && !g.outline.elements().is_empty())
                .map(|(i, g)| (g.name.as_str(), i))
                .collect()
        })
        .unwrap_or_default();

    // ---- stem compensation per source ---------------------------------------------------------------
    let source_font = |s: usize| -> Font {
        let mut f = font.clone();
        f.variation = None;
        for (gi, g) in f.glyphs.iter_mut().enumerate() {
            g.outline = source(font, s, gi).0.clone();
        }
        f
    };
    let comps: Vec<f64> = (0..n_src)
        .into_par_iter()
        .map(|s| {
            if !ic.compensate {
                return 0.0;
            }
            // Fonts without straight-stemmed letters (icons, symbols) have no stem to compensate.
            let m = crate::weightcal::measure_weight(&source_font(s), false);
            if m.method == crate::weightcal::MeasureMethod::Unknown { 0.0 } else { si::compensation(m.stem, angle) }
        })
        .collect();
    let levels = synth::measure_levels(font);
    let shear = si::slant(angle, pivot);
    let unslant = si::slant(-angle, pivot);
    let miter_limit = f64::from(cfg.synthesis.miter_limit);

    let slanted = |path: &BezPath, comp: f64| -> Option<BezPath> {
        if path.elements().is_empty() {
            return Some(path.clone());
        }
        let mut p = if comp > 1e-6 {
            let params = GrowParams {
                growth: comp,
                // Only the vertical strokes grow: the horizontals already keep their thickness.
                contrast: 0.95,
                corners: CornerStyle::Miter,
                miter_limit,
                keep_heights: true,
            };
            let grown = geom::to_path(&synth::grow_glyph(&geom::contours_of(path), &params, &levels).contours);
            if si::is_sane(&grown) { grown } else { path.clone() }
        } else {
            path.clone()
        };
        p.apply_affine(shear);
        si::round_path(&mut p);
        si::is_sane(&p).then_some(p)
    };

    // ---- drawn glyph carried to every weight ------------------------------------------------------------
    let draw = |gi: usize, dg: &Glyph| -> std::result::Result<(Vec<BezPath>, Vec<u16>), String> {
        let Some(var) = &font.variation else {
            return Ok((vec![dg.outline.clone()], vec![dg.advance]));
        };
        let r = geom::contours_of(&font.glyphs[gi].outline);
        let others: Vec<Vec<Contour>> = var.masters.iter().map(|m| geom::contours_of(&m.glyphs[gi].outline)).collect();
        if !others.iter().all(|o| geom::same_structure(&r, o)) {
            return Err("the weights of this glyph do not share one structure".into());
        }
        let mut fam = Family { r, others };
        // Compare like with like: the drawing without its slant against the upright masters.
        let (aligned, _) = fam.add_member(geom::contours_of(&(unslant * &dg.outline)), upem)?;
        let d: Vec<Contour> = aligned.iter().map(|c| c.map_points(|p| shear * p)).collect();
        let mut outs = Vec::with_capacity(n_src);
        let mut advs = Vec::with_capacity(n_src);
        let mut push = |cs: &[Contour], adv: u16| {
            let mut p = geom::to_path(cs);
            si::round_path(&mut p);
            outs.push(p);
            advs.push(adv);
        };
        push(&d, dg.advance);
        for (k, m) in var.masters.iter().enumerate() {
            let cs = si::carry_weight(&d, &fam.others[k], &fam.r, angle)
                .ok_or_else(|| "the drawn glyph could not be carried to the weight masters".to_string())?;
            let adv = i32::from(dg.advance) + i32::from(m.glyphs[gi].advance) - i32::from(font.glyphs[gi].advance);
            push(&cs, adv.clamp(0, i32::from(u16::MAX)) as u16);
        }
        Ok((outs, advs))
    };

    let keep_upright = |gi: usize, refused: Option<String>, why: &str| GlyphOut {
        outlines: (0..n_src).map(|s| source(font, s, gi).0.clone()).collect(),
        advances: (0..n_src).map(|s| source(font, s, gi).1).collect(),
        drawn: false,
        refused,
        kept: Some(why.to_string()),
    };
    // Every glyph is processed on its own and can always fall back to the upright outline.
    let process = |gi: usize| -> GlyphOut {
        let bg = &font.glyphs[gi];
        let counted = bg.kind == GlyphKind::Imported && !bg.outline.elements().is_empty();
        let mut refused = None;
        if counted && let Some(&dj) = by_name.get(bg.name.as_str()) {
            let dg = &drawn.as_ref().expect("by_name needs a drawn import").font.glyphs[dj];
            match draw(gi, dg) {
                Ok((outlines, advances)) if outlines.iter().all(si::is_sane) => {
                    return GlyphOut { outlines, advances, drawn: true, refused: None, kept: None };
                }
                Ok(_) => refused = Some("its coordinates are out of range".to_string()),
                Err(why) => refused = Some(why),
            }
        }
        let slants: Option<Vec<BezPath>> = (0..n_src).map(|s| slanted(source(font, s, gi).0, comps[s])).collect();
        match slants {
            Some(outlines) => {
                let advances = (0..n_src).map(|s| source(font, s, gi).1).collect();
                GlyphOut { outlines, advances, drawn: false, refused, kept: None }
            }
            None => keep_upright(gi, refused, "the slanted outline has non-finite or out-of-range coordinates"),
        }
    };
    emit(format!("[italic] slanting {n} glyph(s) at {n_src} weight(s)"));
    let results: Vec<GlyphOut> = (0..n)
        .into_par_iter()
        .map(|gi| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| process(gi)))
                .unwrap_or_else(|_| keep_upright(gi, None, "the slant failed unexpectedly"))
        })
        .collect();

    // ---- bearings and kerning of the synthesized glyphs ---------------------------------------------------
    let respace = cfg.synthesis.respace
        && base.plan.horizontal == myfonty_model::HorizontalMode::Ink
        && cfg.spacing.mode != SpacingMode::Keep;
    let eligible: Vec<bool> = (0..n)
        .map(|i| {
            respace
                && !results[i].drawn
                && results[i].kept.is_none()
                && !results[i].outlines[0].elements().is_empty()
                && base.meta[i].as_ref().is_some_and(|m| respaceable(&m.mapping, font.glyphs[i].advance))
        })
        .collect();
    let mut per_src: Vec<(Vec<BezPath>, Vec<u16>)> = (0..n_src)
        .map(|s| {
            (results.iter().map(|r| r.outlines[s].clone()).collect(), results.iter().map(|r| r.advances[s]).collect())
        })
        .collect();
    per_src.par_iter_mut().for_each(|(outs, advs)| respace_glyphs(cfg, base, &eligible, outs, advs));

    let mut it = font.clone();
    it.variation = None;
    for (gi, g) in it.glyphs.iter_mut().enumerate() {
        g.outline = per_src[0].0[gi].clone();
        g.advance = per_src[0].1[gi];
        if results[gi].drawn
            && let Some(&dj) = by_name.get(font.glyphs[gi].name.as_str())
        {
            g.source = drawn.as_ref().and_then(|d| d.font.glyphs[dj].source.clone());
        }
    }
    let mut sink = Vec::new();
    it.kerning = crate::kerning::build(&it, cfg, &base.sctx, &mut sink);
    let pairs: Vec<(String, String)> = it.kerning.iter().map(|k| (k.left.clone(), k.right.clone())).collect();
    let master_kerns: Vec<Vec<myfonty_model::KernPair>> =
        per_src[1..].par_iter().map(|(outs, advs)| master_kerning(cfg, base, outs, advs, &pairs)).collect();

    // ---- coverage and the font's own italic angle ------------------------------------------------------------
    let counted: Vec<usize> = (0..n)
        .filter(|&i| font.glyphs[i].kind == GlyphKind::Imported && !font.glyphs[i].outline.elements().is_empty())
        .collect();
    let drawn_names: Vec<String> =
        counted.iter().filter(|&&i| results[i].drawn).map(|&i| font.glyphs[i].name.clone()).collect();
    let synth_names: Vec<String> =
        counted.iter().filter(|&&i| !results[i].drawn).map(|&i| font.glyphs[i].name.clone()).collect();
    // A font that already leans (a script, a brush face) keeps its lean: the angle is what is ADDED.
    let upright_lean = font_lean(font).filter(|l| l.abs() >= 2.0);
    let total = if drawn_names.is_empty() { angle + upright_lean.unwrap_or(0.0) } else { angle };
    let total = (total * 10.0).round() / 10.0;

    it.style.italic = true;
    it.style.italic_angle = (-total) as f32;
    it.names.subfamily = italic_style_name(&font.subfamily());
    // The upright's explicit full / PostScript names would repeat on the italic.
    it.names.full_name = None;
    it.names.postscript_name = None;
    it.variation = font.variation.as_ref().map(|v| Variation {
        axes: v.axes.clone(),
        masters: v
            .masters
            .iter()
            .zip(per_src.into_iter().skip(1))
            .zip(master_kerns)
            .map(|((m, (outs, advs)), kerning)| Master {
                name: m.name.clone(),
                location: m.location,
                glyphs: outs.into_iter().zip(advs).map(|(outline, advance)| MasterGlyph { outline, advance }).collect(),
                kerning,
                synthetic: true,
            })
            .collect(),
        instances: v.instances.clone(),
        stat_ital: true,
        tuning: v.tuning.clone(),
    });

    // ---- diagnostics ------------------------------------------------------------------------------------------------
    let weights = if masters == 0 { "one weight".to_string() } else { format!("{n_src} weights, interpolating") };
    diags.insert(
        0,
        Diagnostic::info(
            "MF140",
            format!(
                "italic: {total}\u{b0} lean, {} glyph(s) drawn{}, {} synthesized (slanted by {angle}\u{b0}); {weights}",
                drawn_names.len(),
                ic.dir.as_ref().map(|d| format!(" in {}", d.display())).unwrap_or_default(),
                synth_names.len(),
            ),
        ),
    );
    if let Some(l) = upright_lean
        && angle != 0.0
        && l.abs() > ALREADY_LEANING
        && drawn_names.is_empty()
    {
        diags.push(Diagnostic::warning(
            "MF144",
            format!(
                "the upright glyphs already lean about {l:.1}\u{b0}; italic.angle ({angle}\u{b0}) is slanted on top of that. Set italic.angle to 0 to keep the lean as it is (the font is still marked italic)"
            ),
        ));
    }
    if let Some(st) = &drawn {
        let missing: Vec<&str> = counted
            .iter()
            .filter(|&&i| !results[i].drawn && results[i].refused.is_none())
            .map(|&i| font.glyphs[i].name.as_str())
            .collect();
        if !missing.is_empty() {
            diags.push(Diagnostic::info(
                "MF141",
                format!(
                    "{} glyph(s) are not in the italic folder and are synthesized from the upright: {}",
                    missing.len(),
                    list(&missing)
                ),
            ));
        }
        let upright: BTreeSet<&str> = font.glyphs.iter().map(|g| g.name.as_str()).collect();
        let extra: Vec<&str> = st
            .font
            .glyphs
            .iter()
            .filter(|g| g.kind == GlyphKind::Imported && !upright.contains(g.name.as_str()))
            .map(|g| g.name.as_str())
            .collect();
        if !extra.is_empty() {
            diags.push(Diagnostic::info(
                "MF142",
                format!("{} glyph(s) exist only in the italic folder and are ignored: {}", extra.len(), list(&extra)),
            ));
        }
        let refused: Vec<(usize, &String)> =
            counted.iter().filter_map(|&i| results[i].refused.as_ref().map(|w| (i, w))).collect();
        for (k, (i, why)) in refused.iter().enumerate() {
            if k == DETAIL_CAP {
                diags.push(Diagnostic::warning(
                    "MF143",
                    format!(
                        "{} more drawn italic glyph(s) could not be repaired (synthesized instead)",
                        refused.len() - DETAIL_CAP
                    ),
                ));
                break;
            }
            diags.push(
                Diagnostic::warning(
                    "MF143",
                    format!(
                        "drawn italic glyph cannot be made compatible with the upright weights ({why}); the synthesized slant is used for it"
                    ),
                )
                .with_glyph(&font.glyphs[*i].name),
            );
        }
        // Lean of the drawing versus the configured angle.
        if let Some(lean) = font_lean(&st.font)
            && (lean - angle).abs() > ANGLE_TOLERANCE
        {
            diags.push(Diagnostic::warning(
                "MF144",
                format!(
                    "the drawn italic leans about {lean:.1}\u{b0} but italic.angle is {angle}\u{b0}; set italic.angle to {:.0} so the font's italic angle, the caret and the synthesized glyphs match the drawing",
                    lean.round()
                ),
            ));
        }
        let (cap_u, cap_d) = (f64::from(font.metrics.cap_height), f64::from(st.font.metrics.cap_height));
        if cap_u > 0.0 && (cap_d - cap_u).abs() > HEIGHT_DRIFT * cap_u {
            diags.push(Diagnostic::warning(
                "MF146",
                format!(
                    "the drawn italic's cap-height {cap_d:.0} differs from the upright's {cap_u:.0} by more than {:.0}% with the same scale; check that the italic artboards match the upright ones",
                    HEIGHT_DRIFT * 100.0
                ),
            ));
        }
    }
    let kept: Vec<(usize, &String)> = (0..n).filter_map(|i| results[i].kept.as_ref().map(|w| (i, w))).collect();
    for (k, (i, why)) in kept.iter().enumerate() {
        if k == DETAIL_CAP {
            diags.push(Diagnostic::warning(
                "MF145",
                format!("{} more glyph(s) keep their upright outline in the italic", kept.len() - DETAIL_CAP),
            ));
            break;
        }
        diags.push(
            Diagnostic::warning("MF145", format!("{why}; this glyph keeps its upright outline in the italic"))
                .with_glyph(&font.glyphs[*i].name),
        );
    }
    if !synth_names.is_empty() {
        let fixed = (0..n)
            .filter(|&i| !eligible[i] && !results[i].drawn && !font.glyphs[i].outline.elements().is_empty())
            .count();
        diags.push(Diagnostic::info(
            "MF145",
            format!(
                "synthesized italic: shear {angle}\u{b0} about half the x-height, stem compensation {:.1} unit(s) per side at the base weight{}; {}{}",
                comps[0],
                if ic.compensate { "" } else { " (off)" },
                if respace {
                    "bearings and kerning recomputed on the slanted shapes"
                } else {
                    "bearings kept (respace is off or the artwork is frame-spaced)"
                },
                if respace && fixed > 0 {
                    format!("; {fixed} glyph(s) (marks, joined or Indic scripts, icons) keep their advance")
                } else {
                    String::new()
                }
            ),
        ));
    }

    Ok(Built {
        import: ItalicImport { font: it, angle: total as f32, drawn: drawn_names, synthesized: synth_names },
        diags,
    })
}

/// `a, b, c, ...` for at most ten names.
fn list(names: &[&str]) -> String {
    let shown: Vec<&str> = names.iter().take(10).copied().collect();
    format!("{}{}", shown.join(", "), if names.len() > shown.len() { ", ..." } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Mapping;

    fn cp(c: char) -> Mapping {
        Mapping::Codepoint(c)
    }

    #[test]
    fn only_standalone_scripts_are_respaced() {
        for c in ['A', 'z', '7', '.', '\u{e9}', '\u{3a0}', '\u{3c0}', '\u{416}', '\u{44f}', '\u{20ac}', '\u{2192}'] {
            assert!(respaceable(&cp(c), 500), "{c:?} is a standalone letter, digit or symbol");
        }
        // marks follow their base, joined / syllabic / ideographic scripts keep their advance, icons too
        for c in [
            '\u{301}',   // combining acute
            '\u{627}',   // Arabic alef (joins)
            '\u{5d0}',   // Hebrew alef
            '\u{915}',   // Devanagari ka
            '\u{e01}',   // Thai ko kai
            '\u{4e00}',  // CJK ideograph
            '\u{3042}',  // Hiragana
            '\u{ac00}',  // Hangul
            '\u{e000}',  // private use (icons)
            '\u{1f600}', // emoji
        ] {
            assert!(!respaceable(&cp(c), 500), "{c:?} must keep its advance");
        }
        assert!(!respaceable(&cp('A'), 0), "empty advance: nothing to space");
        assert!(!respaceable(&Mapping::NotDef, 500));
        assert!(respaceable(&Mapping::Alternate { base: Box::new(cp('a')), tag: "ss01".into() }, 500));
    }

    #[test]
    fn lists_are_short() {
        let many: Vec<String> = (0..30).map(|i| format!("g{i}")).collect();
        let refs: Vec<&str> = many.iter().map(String::as_str).collect();
        assert!(list(&refs).ends_with(", ..."));
        assert_eq!(list(&["a", "b"]), "a, b");
    }
}
