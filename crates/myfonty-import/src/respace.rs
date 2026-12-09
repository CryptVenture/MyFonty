//! Re-spacing and re-kerning of outlines that were moved after import (the italic companion) and the
//! weight-aware bearings of synthesized weights (docs/WEIGHTS.md section 4.3).
//! Same engine and settings as the synthesized weights in `weights.rs`.

use kurbo::{BezPath, Shape};
use myfonty_model::{Config, KernPair, SpacingMode};

use crate::pipeline::StageOut;
use crate::spacing::{self, Kind, Shape4, Side, SideMeasure, SpaceInput};
use crate::weights::restrict_kerning;

/// Re-space the glyphs flagged in `eligible` with the optical engine (docs/SPACING.md): their
/// `outlines` are shifted and their `advances` rewritten. Used for synthesized weights and italics.
pub(crate) fn respace_glyphs(
    cfg: &Config,
    base: &StageOut,
    eligible: &[bool],
    outlines: &mut [BezPath],
    advances: &mut [u16],
) {
    let spaced: Vec<usize> = (0..outlines.len()).filter(|&i| eligible[i]).collect();
    if spaced.is_empty() {
        return;
    }
    let font = &base.font;
    let inputs: Vec<SpaceInput<'_>> = spaced
        .iter()
        .map(|&i| {
            let m = base.meta[i].as_ref().expect("spaced glyphs have metadata");
            SpaceInput {
                name: &font.glyphs[i].name,
                mapping: &m.mapping,
                lsb_override: m.lsb,
                rsb_override: m.rsb,
                fixed_advance: m.fixed_advance,
                scale_set: m.scale_set,
            }
        })
        .collect();
    let mut outs: Vec<BezPath> = spaced.iter().map(|&i| std::mem::take(&mut outlines[i])).collect();
    let mut advs: Vec<u16> = spaced.iter().map(|&i| advances[i]).collect();
    let mut sink = Vec::new();
    spacing::apply(
        &cfg.spacing,
        &base.sctx,
        f64::from(base.metrics.side_bearing),
        &inputs,
        &mut outs,
        &mut advs,
        &mut sink,
    );
    for (k, &i) in spaced.iter().enumerate() {
        outlines[i] = std::mem::take(&mut outs[k]);
        advances[i] = advs[k];
    }
}

/// Kerning of one master from its geometry: the engine's pairs, restricted to `pairs`.
pub(crate) fn master_kerning(
    cfg: &Config,
    base: &StageOut,
    outlines: &[BezPath],
    advances: &[u16],
    pairs: &[(String, String)],
) -> Vec<KernPair> {
    let mut mfont = base.font.clone();
    mfont.variation = None;
    for (i, g) in mfont.glyphs.iter_mut().enumerate() {
        g.outline = outlines[i].clone();
        g.advance = advances[i];
    }
    let mut sink = Vec::new();
    let table = crate::kerning::build(&mfont, cfg, &base.sctx, &mut sink);
    restrict_kerning(&table, pairs)
}

// ---------------------------------------------------------------------------------------------
// Weight-aware bearings
// ---------------------------------------------------------------------------------------------
//
// The optical engine gives every glyph the same white *area* beside it whatever the stem weight, but
// real families do not: measured over 14 system families (Helvetica Neue, Avenir, Avenir Next, SF,
// SF Rounded, SF Compact, Futura, Optima, Gill Sans, Arial, Verdana for the sans, Georgia, Charter,
// Palatino, Baskerville, Rockwell, Times for the serifs; docs/WEIGHTS.md section 4.3) the bearing of a
// side changes linearly with the stem, at a rate that depends on what the side is: stems tighten
// most, rounds about half as much, diagonals and open sides hardly, dots and `! ?` twice as much as a
// stem, serif tips (the bounding box ends at the serif, not at the stem) almost not at all. The space
// glyph does not change at all. This module applies exactly that to a synthesized master, per side,
// classified from the actual outline.

/// Bearing change per unit of stem change, per side, for letters, digits and symbols: `(kind, shape)`
/// to slope. Negative = the bearing shrinks when the stem grows (and grows when the stem shrinks).
/// Medians of the measured families (docs/WEIGHTS.md section 4.3) times 0.8: deliberately on the
/// looser half of the real spread, because a heavy weight that is a little airy is a style and one that
/// is a little tight is a defect.
fn slope(kind: Kind, shape: Shape4, wall: bool) -> f64 {
    use Shape4::{Diagonal, Mixed, Round, Straight};
    match (kind, shape) {
        (Kind::Lower, Straight) => -0.10,
        (Kind::Lower, Mixed) => -0.07,
        (Kind::Lower, Round) => -0.04,
        (Kind::Lower, Diagonal) => -0.08,
        (Kind::Upper, Straight) => -0.07,
        (Kind::Upper, Mixed) => -0.055,
        (Kind::Upper, Round) => -0.03,
        (Kind::Upper, Diagonal) => -0.04,
        (Kind::Digit, Straight) => -0.08,
        (Kind::Digit, Mixed) => -0.04,
        (Kind::Digit, Round) => -0.05,
        (Kind::Digit, Diagonal) => -0.065,
        (Kind::Punct, _) => {
            if wall {
                -0.16
            } else {
                -0.12
            }
        }
        (Kind::Bracket, _) => -0.07,
        (Kind::Dash, _) | (Kind::Symbol, _) => -0.025,
        (Kind::Other, _) => -0.065,
    }
}

/// Slope of a side whose outermost ink is a serif tip (or slab): the bounding box ends at the serif,
/// which grows with the stem, so the white beside it hardly changes (measured about -0.02).
const SERIF_SLOPE: f64 = -0.015;
/// Share of the stem change by which a hyphen-sized dash grows in length (measured median 0.39).
const BAR_GROWTH: f64 = 0.4;
/// A bearing this small (share of the em) is a deliberate join, not a gap: it is never opened or closed.
const JOINED_EM: f64 = 0.003;
/// Largest bearing change per side, share of the em, in either direction.
const MAX_SHIFT_EM: f64 = 0.03;

/// One measured side of a glyph.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SideClass {
    pub slope: f64,
}

/// A side whose outermost ink is a serif: a plateau of constant depth (the stem, set back from the tip)
/// with some slices at the very edge (the serifs). Sans stems have depth 0 everywhere, rounds vary.
fn is_serifed(m: &SideMeasure, h: f64) -> bool {
    let v: Vec<f64> = m.depth.iter().copied().filter(|d| !d.is_nan()).collect();
    if v.len() < 8 || h <= 0.0 {
        return false;
    }
    let n = v.len() as f64;
    let mut sorted = v.clone();
    sorted.sort_by(f64::total_cmp);
    let median = sorted[sorted.len() / 2];
    if median < 0.025 * h {
        return false;
    }
    let near_edge = v.iter().filter(|d| **d < 0.012 * h).count() as f64 / n;
    let plateau = v.iter().filter(|d| (**d - median).abs() < 0.012 * h).count() as f64 / n;
    near_edge >= 0.04 && plateau >= 0.4
}

/// The glyph's category kind (the side classification measures the same zone).
fn kind_of(ch: Option<char>) -> Kind {
    spacing::categorize(ch).kind
}

/// Real families do not lengthen a dash with the stem (a hyphen gains about 0.4 of the stem change,
/// en / em dashes, minus and the underscore nothing), while an offset lengthens every bar by the whole
/// stem change. Take the surplus out of the middle of a bar glyph (one contour, much wider than tall,
/// category dash): the end caps are moved as they are, the straight middle is compressed. `target`
/// is the ink width wanted; nothing else about the outline changes.
fn hold_bar_length(outline: &mut BezPath, target: f64) {
    let bb = outline.bounding_box();
    let (w, h) = (bb.width(), bb.height());
    let moves = outline.elements().iter().filter(|e| matches!(e, kurbo::PathEl::MoveTo(_))).count();
    if moves != 1 || !(w.is_finite() && h > 0.0) || w < 2.2 * h || target < 2.0 * h {
        return;
    }
    let r = w - target;
    if r.abs() < 0.05 {
        return;
    }
    // caps stay whole: wide enough for a round end, never more than a third of the bar
    let c = (0.6 * h).min(w / 3.0);
    let (x0, x1) = (bb.x0, bb.x1);
    let map = |x: f64| -> f64 {
        if x <= x0 + c {
            x + r / 2.0
        } else if x >= x1 - c {
            x - r / 2.0
        } else {
            let t = (x - (x0 + c)) / (w - 2.0 * c);
            x0 + c + r / 2.0 + t * (w - 2.0 * c - r)
        }
    };
    for el in outline.elements_mut() {
        match el {
            kurbo::PathEl::MoveTo(p) | kurbo::PathEl::LineTo(p) => p.x = map(p.x),
            kurbo::PathEl::QuadTo(a, b) => {
                a.x = map(a.x);
                b.x = map(b.x);
            }
            kurbo::PathEl::CurveTo(a, b, c) => {
                a.x = map(a.x);
                b.x = map(b.x);
                c.x = map(c.x);
            }
            kurbo::PathEl::ClosePath => {}
        }
    }
}

/// Slope of both sides of a glyph from its (base) outline; `None` when it cannot be measured.
pub(crate) fn classify_sides(outline: &BezPath, ch: Option<char>, ctx: &spacing::Ctx) -> Option<[SideClass; 2]> {
    let profile = spacing::Profile::new(outline, ctx.step)?;
    let cat = spacing::categorize(ch);
    let zone = ctx.zone_range(cat.zone, (profile.y0, profile.y1));
    let h = zone.1 - zone.0;
    if !(h.is_finite() && h > 0.0) {
        return None;
    }
    let side = |s: Side| -> Option<SideClass> {
        let m = SideMeasure::new(&profile, s, zone)?;
        let shape = m.shape(h);
        let serifed = matches!(shape, Shape4::Straight | Shape4::Mixed | Shape4::Round)
            && matches!(cat.kind, Kind::Lower | Kind::Upper | Kind::Digit | Kind::Other)
            && is_serifed(&m, h);
        let slope = if serifed { SERIF_SLOPE } else { slope(cat.kind, shape, cat.wall) };
        Some(SideClass { slope })
    };
    Some([side(Side::Left)?, side(Side::Right)?])
}

/// Bearings and advances of a synthesized master. `outlines[i]` is the grown outline of glyph `i` (in
/// the base's coordinates), `advances` starts as the base advances; `growth` is the stem growth per
/// side in font units (negative = thinner).
///
/// The master inherits the base's own spacing (whatever made it: the optical engine, the artboard
/// frame, overrides) and moves it with the stem like real families do: per side from the outline's
/// class, scaled by how much the glyph really grew (a glyph held at its base outline does not move),
/// within a safe floor (a bearing never loses more than half, so glyphs never touch) and a ceiling (a
/// Light never gets loose). Advance = new ink width + new bearings. The optical engine is *not* run
/// again on the grown outlines: its response to a thicker stroke (open sides `E F T r` gaining 15
/// units, `i` losing 24) is noise next to the measured trend.
///
/// Glyphs with `fixed_advance` keep advance and position; a bearing override protects its side. A
/// side that cannot be classified keeps its base bearing. With `respace = false` or
/// `spacing.mode = keep` (and for generated glyphs) the left bearing stays and the advance changes by
/// the change of the ink width.
pub(crate) fn synth_bearings(
    cfg: &Config,
    base: &StageOut,
    outlines: &mut [BezPath],
    advances: &mut [u16],
    growth: f64,
) {
    let track = cfg.synthesis.respace && cfg.spacing.mode != SpacingMode::Keep;
    let upem = f64::from(base.font.metrics.units_per_em.max(1));
    let d_stem = 2.0 * growth;
    for i in 0..outlines.len() {
        if outlines[i].elements().is_empty() {
            continue;
        }
        let old = base.font.glyphs[i].outline.bounding_box();
        let new = outlines[i].bounding_box();
        let old_adv = f64::from(base.font.glyphs[i].advance);
        let meta = base.meta[i].as_ref();
        let moved = |outline: &mut BezPath, dx: f64| {
            let dx = (dx * 100.0).round() / 100.0;
            if dx != 0.0 {
                outline.apply_affine(kurbo::Affine::translate((dx, 0.0)));
            }
        };
        let tracked = track && meta.is_some() && old.width() > 0.0 && growth.is_finite();
        if tracked && meta.is_some_and(|m| m.fixed_advance) {
            continue; // advance and position as placed
        }
        let Some(m) = meta.filter(|_| tracked) else {
            // keep the left bearing, widen the advance by the change of the ink width
            moved(&mut outlines[i], old.x0 - new.x0);
            advances[i] = (old_adv + new.width() - old.width()).round().clamp(0.0, f64::from(u16::MAX)) as u16;
            continue;
        };
        let (lsb, rsb) = (old.x0, old_adv - old.x1);
        // How much of the requested growth the glyph really got (0 = held, 1 = all of it).
        let rho = if d_stem.abs() > 0.1 { ((new.width() - old.width()) / d_stem).clamp(0.0, 1.0) } else { 0.0 };
        let ch = spacing::mapping_char(&m.mapping);
        if rho > 0.0 && kind_of(ch) == Kind::Dash {
            // a dash gains 0.4 of the stem change when it is hyphen-sized, nothing when it is longer
            let share = if old.width() <= 0.45 * upem { BAR_GROWTH } else { 0.0 };
            hold_bar_length(&mut outlines[i], old.width() + share * d_stem * rho);
        }
        let new = outlines[i].bounding_box();
        let sides = classify_sides(&base.font.glyphs[i].outline, ch, &base.sctx);
        let change = |sb: f64, s: Option<SideClass>, own: bool| -> f64 {
            let Some(s) = s.filter(|_| !own) else { return 0.0 };
            // glyphs that touch or overlap their neighbours on purpose (connected scripts) stay joined
            if sb.abs() < JOINED_EM * upem {
                return 0.0;
            }
            let want = s.slope * d_stem * rho;
            // floor: never lose more than half of the bearing (and never push a bearing below zero)
            let min_new = if sb > 0.0 { (0.5 * sb).max(0.008 * upem).min(sb) } else { sb };
            // ceiling: a Light stays within a bounded loosening
            let max_new = (sb + (MAX_SHIFT_EM * upem).min(0.6 * sb.max(0.02 * upem))).max(min_new);
            (sb + want).clamp(min_new, max_new) - sb
        };
        let dl = change(lsb, sides.map(|s| s[0]), m.lsb.is_some());
        let dr = change(rsb, sides.map(|s| s[1]), m.rsb.is_some());
        // keep integer bearings integer (the engine's grid), a frame's fractional ones as they are
        let new_lsb = if (lsb - lsb.round()).abs() < 0.011 { (lsb + dl).round() } else { lsb + dl };
        moved(&mut outlines[i], new_lsb - new.x0);
        advances[i] = (new_lsb + new.width() + rsb + dr).round().clamp(0.0, f64::from(u16::MAX)) as u16;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slopes_follow_the_measured_ordering() {
        // straight stems tighten most of the letters, rounds about half as much, dots most
        let s = |k, sh| slope(k, sh, false);
        assert!(s(Kind::Lower, Shape4::Straight) < s(Kind::Lower, Shape4::Round));
        assert!(s(Kind::Upper, Shape4::Straight) < s(Kind::Upper, Shape4::Round));
        assert!(slope(Kind::Punct, Shape4::Round, true) < s(Kind::Lower, Shape4::Straight));
        assert!(SERIF_SLOPE.abs() < s(Kind::Lower, Shape4::Round).abs());
        for k in
            [Kind::Lower, Kind::Upper, Kind::Digit, Kind::Punct, Kind::Bracket, Kind::Symbol, Kind::Dash, Kind::Other]
        {
            for sh in [Shape4::Straight, Shape4::Mixed, Shape4::Round, Shape4::Diagonal] {
                let v = slope(k, sh, false);
                assert!((-0.25..=0.0).contains(&v), "{k:?} {sh:?} {v}");
            }
        }
    }

    use kurbo::{Ellipse, Rect};
    use myfonty_model::SpacingConfig;

    fn ctx() -> spacing::Ctx {
        spacing::Ctx::new(&SpacingConfig::default(), 1000.0, 500.0, 700.0)
    }

    fn rects(parts: &[(f64, f64, f64, f64)]) -> BezPath {
        let mut p = BezPath::new();
        for &(x0, y0, x1, y1) in parts {
            p.extend(Rect::new(x0, y0, x1, y1).path_elements(0.1));
        }
        p
    }

    fn slopes_of(path: &BezPath, ch: char) -> [f64; 2] {
        let s = classify_sides(path, Some(ch), &ctx()).expect("measurable");
        [s[0].slope, s[1].slope]
    }

    #[test]
    fn a_plain_stem_a_round_a_serifed_stem_and_a_dot_get_their_own_slopes() {
        // l: a bare stem, both sides straight
        let l = rects(&[(0.0, 0.0, 100.0, 700.0)]);
        assert_eq!(slopes_of(&l, 'l'), [slope(Kind::Lower, Shape4::Straight, false); 2]);
        // o: a round
        let o = Ellipse::new((250.0, 250.0), (250.0, 260.0), 0.0).to_path(0.1);
        let round = slopes_of(&o, 'o');
        assert_eq!(round[0], round[1]);
        assert!(round[0].abs() < slope(Kind::Lower, Shape4::Straight, false).abs(), "{round:?}");
        // l with slab serifs: the bounding box ends at the serif, the stem is set back
        let slab = rects(&[(-60.0, 0.0, 160.0, 50.0), (0.0, 0.0, 100.0, 700.0), (-60.0, 650.0, 160.0, 700.0)]);
        let serifed = slopes_of(&slab, 'l');
        assert_eq!(serifed, [SERIF_SLOPE; 2]);
        assert!(serifed[0].abs() < slope(Kind::Lower, Shape4::Straight, false).abs());
        // a dot: punctuation tightens most
        let dot = Ellipse::new((60.0, 60.0), (60.0, 60.0), 0.0).to_path(0.1);
        assert_eq!(slopes_of(&dot, '.'), [slope(Kind::Punct, Shape4::Round, true); 2]);
        // no ink, nothing to classify
        assert!(classify_sides(&BezPath::new(), Some('x'), &ctx()).is_none());
    }

    #[test]
    fn every_class_is_the_same_for_letters_of_other_scripts() {
        // a Cyrillic small letter and a Greek capital use the same Unicode classes as Latin
        let stem = rects(&[(0.0, 0.0, 100.0, 700.0)]);
        assert_eq!(slopes_of(&stem, '\u{43d}'), slopes_of(&rects(&[(0.0, 0.0, 100.0, 700.0)]), 'n'));
        assert_eq!(slopes_of(&stem, '\u{397}'), slopes_of(&stem, 'H'));
    }
}
