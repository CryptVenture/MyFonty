//! Static instances of a multi-master [`Font`] (docs/WEIGHTS.md, "Instances").
//!
//! [`instance_font`] is the one place that interpolates: static-instance outputs and the desktop
//! preview of a weight both call it. Interpolation is piecewise linear across the default master and
//! the other masters ordered by weight; outlines are interpolated point by point (the importer
//! guarantees compatible structures), advances and kerning are interpolated and rounded.

use std::collections::BTreeMap;

use kurbo::{BezPath, PathEl, Point};
use myfonty_model::{Error, Font, KernPair, Result, WeightTuning};

use crate::weightcal::stem_multiplier;

/// Interpolate two compatible paths: `a * (1 - t) + b * t` (exact at `t = 0` and `t = 1`).
/// Paths of different structure cannot be interpolated; the nearer one is returned unchanged.
pub fn lerp_path(a: &BezPath, b: &BezPath, t: f64) -> BezPath {
    let (ea, eb) = (a.elements(), b.elements());
    let same =
        ea.len() == eb.len() && ea.iter().zip(eb).all(|(x, y)| std::mem::discriminant(x) == std::mem::discriminant(y));
    if !same {
        return if t < 0.5 { a.clone() } else { b.clone() };
    }
    let l = |p: Point, q: Point| Point::new(p.x * (1.0 - t) + q.x * t, p.y * (1.0 - t) + q.y * t);
    let els = ea.iter().zip(eb).map(|(x, y)| match (*x, *y) {
        (PathEl::MoveTo(p), PathEl::MoveTo(q)) => PathEl::MoveTo(l(p, q)),
        (PathEl::LineTo(p), PathEl::LineTo(q)) => PathEl::LineTo(l(p, q)),
        (PathEl::QuadTo(p1, p2), PathEl::QuadTo(q1, q2)) => PathEl::QuadTo(l(p1, q1), l(p2, q2)),
        (PathEl::CurveTo(p1, p2, p3), PathEl::CurveTo(q1, q2, q3)) => PathEl::CurveTo(l(p1, q1), l(p2, q2), l(p3, q3)),
        (PathEl::ClosePath, PathEl::ClosePath) => PathEl::ClosePath,
        _ => unreachable!("discriminants compared above"),
    });
    BezPath::from_vec(els.collect())
}

/// One sample of the weight axis.
#[derive(Clone, Copy)]
struct Source<'a> {
    weight: f32,
    /// 0 = the default master, `i + 1` = `variation.masters[i]` (the order the variable font converts them in).
    index: usize,
    master: Option<&'a myfonty_model::Master>,
}

/// Where a weight falls between the masters: the two bracketing masters (0 = the default master,
/// `i + 1` = `variation.masters[i]`) and the share `t` of the way from `a` to `b`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bracket {
    pub a: usize,
    pub b: usize,
    pub t: f64,
}

fn bracket_of<'a>(font: &'a Font, weight: f32) -> Result<(Source<'a>, Source<'a>, f64, f32)> {
    let var =
        font.variation.as_ref().ok_or_else(|| Error::Config("font has no weight masters to interpolate".into()))?;
    if !weight.is_finite() {
        return Err(Error::Config(format!("instance weight {weight} is not a number")));
    }
    let axis = var.axes.iter().find(|a| a.tag == "wght");
    let default = axis.map_or(font.style.weight as f32, |a| a.default);
    let mut sources: Vec<Source<'_>> = vec![Source { weight: default, index: 0, master: None }];
    sources.extend(var.masters.iter().enumerate().map(|(i, m)| Source {
        weight: m.location,
        index: i + 1,
        master: Some(m),
    }));
    sources.sort_by(|a, b| a.weight.total_cmp(&b.weight));
    let (lo, hi) = (sources[0].weight, sources[sources.len() - 1].weight);
    let w = weight.clamp(lo, hi);

    // Bracketing pair.
    let mut k = 0;
    while k + 1 < sources.len() - 1 && sources[k + 1].weight <= w {
        k += 1;
    }
    let (ia, ib) = if sources.len() == 1 { (0, 0) } else { (k, k + 1) };
    let (a, b) = (&sources[ia], &sources[ib]);
    // The share of the way from `a` to `b` is where an engine puts the variable font at this weight:
    // F2Dot14-snapped coordinate through `avar` (`WeightTuning::design_t`).
    let t = if b.weight > a.weight { var.tuning.design_t(w, a.weight, b.weight, lo, default, hi) } else { 0.0 };
    Ok((*a, *b, t, default))
}

/// The masters `weight` falls between and the share of the way (what [`instance_font`] interpolates
/// by), for building the static instance from the variable font's own converted masters.
pub fn instance_bracket(font: &Font, weight: f32) -> Result<Bracket> {
    let (a, b, t, _) = bracket_of(font, weight)?;
    Ok(Bracket { a: a.index, b: b.index, t })
}

/// A static font at `weight` (clamped to the axis range), named `name`.
///
/// `names.subfamily = name`, `style.weight = weight.round()`; every other field (metrics, glyph
/// metadata, codepoints, names, timestamp) comes from the default master. Errors only for a font
/// without `variation` or a non-finite weight.
pub fn instance_font(font: &Font, name: &str, weight: f32) -> Result<Font> {
    let (a, b, t, default) = bracket_of(font, weight)?;
    let (a, b) = (&a, &b);
    let var = font.variation.as_ref().ok_or_else(|| Error::Config("font has no weight masters".into()))?;

    let mut out = font.clone();
    out.variation = None;
    for (i, g) in out.glyphs.iter_mut().enumerate() {
        let (oa, aa) = match a.master {
            None => (&font.glyphs[i].outline, font.glyphs[i].advance),
            Some(m) => (&m.glyphs[i].outline, m.glyphs[i].advance),
        };
        let (ob, ab) = match b.master {
            None => (&font.glyphs[i].outline, font.glyphs[i].advance),
            Some(m) => (&m.glyphs[i].outline, m.glyphs[i].advance),
        };
        if t == 0.0 {
            g.outline = oa.clone();
            g.advance = aa;
        } else if t == 1.0 {
            g.outline = ob.clone();
            g.advance = ab;
        } else {
            g.outline = lerp_path(oa, ob, t);
            let adv = f64::from(aa) * (1.0 - t) + f64::from(ab) * t;
            g.advance = adv.round().clamp(0.0, f64::from(u16::MAX)) as u16;
        }
    }
    let ka = kerning_of(font, a);
    let kb = kerning_of(font, b);
    out.kerning = lerp_kerning(ka, kb, t);
    // Underline / strikeout thickness follow the weight like `MVAR` does: the masters' values
    // (integers) interpolated linearly at the design weight.
    let m = &font.metrics;
    let at = |s: &Source<'_>| var.tuning.underline_at(s.weight, default, m.underline_position, m.underline_thickness);
    let ((pa, ta), (pb, tb)) = (at(a), at(b));
    let mix = |x: i16, y: i16| (f64::from(x) * (1.0 - t) + f64::from(y) * t).round() as i16;
    out.metrics.underline_position = mix(pa, pb);
    out.metrics.underline_thickness = mix(ta, tb);
    out.names.subfamily = name.to_string();
    out.style.weight = weight.round().clamp(1.0, 1000.0) as u16;
    Ok(out)
}

/// Calibrated stem-to-weight shape between the masters (`avar`) and the thickness of the underline
/// and strikeout per master.
///
/// * **Weight map.** The calibration curve ([`stem_multiplier`]) is not linear in the weight, while
///   the masters interpolate linearly. Between two masters `a < b` the weight `u` is therefore
///   interpolated at `a + (b - a) * (m(u) - m(a)) / (m(b) - m(a))`, which puts the stem of `u` on
///   the calibrated curve whatever the masters' own stems are. Masters map to themselves. The curve is
///   piecewise linear with knots at the hundreds, so sampling the masters and the hundreds is exact.
/// * **Line thickness.** Measured on system families, `post.underlineThickness` grows about 0.45
///   units per unit of stem growth (Verdana, Tahoma, Times New Roman, Arial, Futura Condensed:
///   0.4 to 0.7; Georgia 0.16; Apple's families keep it constant), so a master's thickness is the
///   default's plus 0.45 times its stem change, within 0.55x and 2.5x of the default's and never
///   below 1.2% of the em. `stem` is the default master's measured stem.
///   `master_stems` (parallel to `master_weights`, when measured) replace the nominal stem of a master,
///   so the underline follows the stroke the master really has (a master whose growth was held back
///   keeps a thinner line than the curve promised).
pub fn weight_tuning(
    default_weight: f32,
    master_weights: &[f32],
    stem: f64,
    master_stems: &[Option<f64>],
    upem: f64,
    thickness: i16,
) -> WeightTuning {
    let mut locs: Vec<f32> = master_weights.iter().copied().filter(|w| w.is_finite()).collect();
    locs.push(default_weight);
    locs.sort_by(f32::total_cmp);
    locs.dedup();
    let mut tuning = WeightTuning::default();
    if locs.len() < 2 {
        return tuning;
    }
    let (lo, hi) = (locs[0], locs[locs.len() - 1]);
    let m = |w: f32| stem_multiplier(f64::from(w));
    let mut knots: Vec<f32> = locs.clone();
    let mut h = (f64::from(lo) / 100.0).floor() * 100.0 + 100.0;
    while h < f64::from(hi) {
        knots.push(h as f32);
        h += 100.0;
    }
    knots.sort_by(f32::total_cmp);
    knots.dedup();
    let mut map: Vec<(f32, f32)> = Vec::new();
    for u in knots {
        let d = match locs.iter().position(|l| *l == u) {
            Some(_) => u,
            None => {
                let k = locs.iter().rposition(|l| *l < u).unwrap_or(0);
                let (a, b) = (locs[k], locs[(k + 1).min(locs.len() - 1)]);
                let span = m(b) - m(a);
                if span > 1e-9 { (f64::from(a) + (m(u) - m(a)) / span * f64::from(b - a)) as f32 } else { u }
            }
        };
        map.push((u, d));
    }
    if map.iter().any(|(u, d)| (u - d).abs() > 0.05) {
        tuning.weight_map = map;
    }
    if thickness > 0 && stem > 0.0 && upem > 0.0 {
        let t0 = f64::from(thickness);
        let base = m(default_weight);
        let floor = (0.55 * t0).max(0.012 * upem).min(t0);
        for &w in &locs {
            if w == default_weight {
                continue;
            }
            let measured = master_weights
                .iter()
                .position(|x| *x == w)
                .and_then(|i| master_stems.get(i).copied().flatten())
                .filter(|s| s.is_finite() && *s > 0.0);
            let dstem = measured.map_or_else(|| stem * (m(w) / base - 1.0), |s| s - stem);
            let t = (t0 + 0.45 * dstem).clamp(floor, 2.5 * t0.max(floor));
            tuning.line_scale.push((w, (t / t0) as f32));
        }
    }
    tuning
}

fn kerning_of<'a>(font: &'a Font, s: &Source<'a>) -> &'a [KernPair] {
    match s.master {
        None => &font.kerning,
        Some(m) => &m.kerning,
    }
}

fn lerp_kerning(a: &[KernPair], b: &[KernPair], t: f64) -> Vec<KernPair> {
    let mut table: BTreeMap<(&str, &str), (f64, f64)> = BTreeMap::new();
    for p in a {
        table.entry((&p.left, &p.right)).or_insert((0.0, 0.0)).0 = f64::from(p.value);
    }
    for p in b {
        table.entry((&p.left, &p.right)).or_insert((0.0, 0.0)).1 = f64::from(p.value);
    }
    table
        .into_iter()
        .filter_map(|((l, r), (x, y))| {
            let v = (x * (1.0 - t) + y * t).round().clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
            (v != 0).then(|| KernPair { left: l.to_string(), right: r.to_string(), value: v })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use myfonty_model::*;

    fn glyph(name: &str, x: f64, adv: u16) -> Glyph {
        let mut p = BezPath::new();
        p.move_to((0.0, 0.0));
        p.line_to((x, 0.0));
        p.curve_to((x, 10.0), (x, 20.0), (0.0, 30.0));
        p.close_path();
        Glyph {
            name: name.into(),
            codepoints: vec![],
            ligature: None,
            feature: None,
            alternate_of: None,
            outline: p,
            advance: adv,
            kind: GlyphKind::Imported,
            source: None,
        }
    }

    fn font() -> Font {
        let metrics = FontMetrics {
            units_per_em: 1000,
            ascent: 800,
            descent: 200,
            line_gap: 0,
            cap_height: 700,
            x_height: 500,
            underline_position: -100,
            underline_thickness: 50,
        };
        let master = |name: &str, w: f32, x: f64, adv: u16, kern: i16| Master {
            name: name.into(),
            location: w,
            glyphs: vec![MasterGlyph { outline: glyph("a", x, adv).outline, advance: adv }],
            kerning: vec![KernPair { left: "a".into(), right: "a".into(), value: kern }],
            synthetic: false,
        };
        Font {
            names: FontNames::default(),
            style: StyleConfig::default(),
            metrics,
            glyphs: vec![glyph("a", 100.0, 200)],
            timestamp: 0,
            kerning: vec![KernPair { left: "a".into(), right: "a".into(), value: -20 }],
            variation: Some(Variation {
                axes: vec![Axis { tag: "wght".into(), name: "Weight".into(), min: 300.0, default: 400.0, max: 700.0 }],
                masters: vec![master("Light", 300.0, 80.0, 180, -10), master("Bold", 700.0, 160.0, 280, -60)],
                instances: vec![],
                stat_ital: false,
                tuning: Default::default(),
            }),
        }
    }

    #[test]
    fn exact_at_masters() {
        let f = font();
        let v = f.variation.as_ref().unwrap();
        let reg = instance_font(&f, "Regular", 400.0).unwrap();
        assert_eq!(reg.glyphs[0].outline, f.glyphs[0].outline);
        assert_eq!(reg.glyphs[0].advance, 200);
        assert_eq!(reg.kerning, f.kerning);
        assert!(reg.variation.is_none());
        assert_eq!(reg.names.subfamily, "Regular");
        let bold = instance_font(&f, "Bold", 700.0).unwrap();
        assert_eq!(bold.glyphs[0].outline, v.masters[1].glyphs[0].outline);
        assert_eq!((bold.glyphs[0].advance, bold.kerning[0].value, bold.style.weight), (280, -60, 700));
        let light = instance_font(&f, "Light", 300.0).unwrap();
        assert_eq!(light.glyphs[0].outline, v.masters[0].glyphs[0].outline);
    }

    #[test]
    fn midpoint_and_clamping() {
        let f = font();
        let mid = instance_font(&f, "Mid", 550.0).unwrap();
        assert_eq!(mid.glyphs[0].advance, 240);
        assert_eq!(mid.kerning[0].value, -40);
        let PathEl::LineTo(p) = mid.glyphs[0].outline.elements()[1] else { panic!() };
        assert!((p.x - 130.0).abs() < 1e-9);
        let lo = instance_font(&f, "X", 10.0).unwrap();
        assert_eq!(lo.glyphs[0].outline, f.variation.as_ref().unwrap().masters[0].glyphs[0].outline);
        let hi = instance_font(&f, "X", 2000.0).unwrap();
        assert_eq!(hi.glyphs[0].advance, 280);
        assert!(instance_font(&f, "X", f32::NAN).is_err());
        let mut plain = f.clone();
        plain.variation = None;
        assert!(instance_font(&plain, "X", 400.0).is_err());
    }
}
