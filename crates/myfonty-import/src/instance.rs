//! Static instances of a multi-master [`Font`] (docs/WEIGHTS.md, "Instances").
//!
//! [`instance_font`] is the one place that interpolates: static-instance outputs and the desktop
//! preview of a weight both call it. Interpolation is piecewise linear across the default master and
//! the other masters ordered by weight; outlines are interpolated point by point (the importer
//! guarantees compatible structures), advances and kerning are interpolated and rounded.

use std::collections::BTreeMap;

use kurbo::{BezPath, PathEl, Point};
use myfonty_model::{Error, Font, KernPair, Result};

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
struct Source<'a> {
    weight: f32,
    master: Option<&'a myfonty_model::Master>,
}

/// A static font at `weight` (clamped to the axis range), named `name`.
///
/// `names.subfamily = name`, `style.weight = weight.round()`; every other field (metrics, glyph
/// metadata, codepoints, names, timestamp) comes from the default master. Errors only for a font
/// without `variation` or a non-finite weight.
pub fn instance_font(font: &Font, name: &str, weight: f32) -> Result<Font> {
    let var =
        font.variation.as_ref().ok_or_else(|| Error::Config("font has no weight masters to interpolate".into()))?;
    if !weight.is_finite() {
        return Err(Error::Config(format!("instance weight {weight} is not a number")));
    }
    let axis = var.axes.iter().find(|a| a.tag == "wght");
    let default = axis.map_or(font.style.weight as f32, |a| a.default);
    let mut sources: Vec<Source<'_>> = vec![Source { weight: default, master: None }];
    sources.extend(var.masters.iter().map(|m| Source { weight: m.location, master: Some(m) }));
    sources.sort_by(|a, b| a.weight.total_cmp(&b.weight));
    let (lo, hi) = (sources[0].weight, sources[sources.len() - 1].weight);
    let w = weight.clamp(lo, hi);

    // Bracketing pair.
    let mut k = 0;
    while k + 1 < sources.len() - 1 && sources[k + 1].weight <= w {
        k += 1;
    }
    let (a, b) = if sources.len() == 1 { (&sources[0], &sources[0]) } else { (&sources[k], &sources[k + 1]) };
    let span = f64::from(b.weight - a.weight);
    let t = if span > 0.0 { (f64::from(w - a.weight) / span).clamp(0.0, 1.0) } else { 0.0 };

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
    out.names.subfamily = name.to_string();
    out.style.weight = weight.round().clamp(1.0, 1000.0) as u16;
    Ok(out)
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
