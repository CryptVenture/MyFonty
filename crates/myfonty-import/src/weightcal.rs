//! Weight calibration: how heavy is a drawing, and how thick should a stem of weight `w` be
//! (docs/WEIGHTS.md, "Calibration" and "Measuring the base").
//!
//! Three pieces, all pure functions of their inputs:
//!
//! * the **stem curve**, relative stem thickness by weight, fitted to real families (see
//!   [`STEM_CURVE`]);
//! * [`measure_weight`], which measures the stem of a drawing with a fallback chain that works for
//!   any script or glyph set: Latin / Greek / Cyrillic / digit probe letters, then stroke
//!   thickness sampled over every glyph, then "unknown" (no guess);
//! * [`WeightMeasure::detected_weight`], the weight class a text face with that stem-to-cap-height
//!   ratio would have (only offered when the probes are letters, never for the generic fallback).

use kurbo::Point;
use myfonty_model::Font;

use crate::geom;

/// Stem multiplier relative to Regular (400) by weight. Fitted to the stems measured on SF (a
/// variable face, 100..900 in steps of 100), Helvetica Neue, Avenir (Next), Source Code Pro, Arial,
/// Georgia, Verdana, Trebuchet and Futura (stem of `H` / `I` / `l` at 20-30% of the cap height
/// divided by the cap height, then normalised to the Regular of the same family; the mean of the
/// families that have the weight). The numbers are a documented judgement between those families,
/// not a standard.
pub const STEM_CURVE: &[(f64, f64)] = &[
    (100.0, 0.30),
    (200.0, 0.50),
    (300.0, 0.72),
    (400.0, 1.00),
    (500.0, 1.22),
    (600.0, 1.44),
    (700.0, 1.65),
    (800.0, 1.88),
    (900.0, 2.12),
    (1000.0, 2.38),
];

/// Typical stem / cap-height ratio of a Regular (400) text face: SF 0.125, Source Code Pro 0.128,
/// Arial 0.132, Helvetica Neue 0.133, Verdana 0.133, Trebuchet 0.137, Avenir Roman 0.119 (a light
/// geometric Regular), Georgia 0.150 (serif); the median of the sans faces is 0.130.
pub const TYPICAL_REGULAR_STEM_CAP: f64 = 0.130;

/// Typical vertical stem of weight `w` relative to the stem of Regular (400).
pub fn stem_multiplier(w: f64) -> f64 {
    let c = STEM_CURVE;
    if w <= c[0].0 {
        // Below Thin: fall towards a hairline without ever reaching zero.
        return c[0].1 * (0.6 + 0.4 * (w.max(1.0) / c[0].0));
    }
    let last = c[c.len() - 1];
    if w >= last.0 {
        let prev = c[c.len() - 2];
        return last.1 + (w - last.0) * (last.1 - prev.1) / (last.0 - prev.0);
    }
    for pair in c.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if w <= b.0 {
            return a.1 + (w - a.0) / (b.0 - a.0) * (b.1 - a.1);
        }
    }
    1.0
}

/// Inverse of [`stem_multiplier`] (bisection over 1..=1500).
pub fn weight_for_multiplier(m: f64) -> f64 {
    let (mut lo, mut hi) = (1.0, 1500.0);
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        if stem_multiplier(mid) < m {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// How the stem of the base was measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeasureMethod {
    /// Probe letters (`H I l ...`, Greek, Cyrillic, digits): the stem is a real letter stem and the
    /// weight class can be estimated.
    Letters,
    /// Stroke thickness sampled over every glyph (no probe letters exist: symbols, other scripts,
    /// few glyphs). Good enough to scale a weight, not to name one.
    Strokes,
    /// Nothing measurable (solid blobs, empty glyphs): a default stem is assumed.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Confidence {
    None,
    Low,
    Medium,
    High,
}

/// What was measured on the base master.
#[derive(Debug, Clone, PartialEq)]
pub struct WeightMeasure {
    pub method: MeasureMethod,
    pub confidence: Confidence,
    /// Vertical stem width (font units).
    pub stem: f64,
    /// Horizontal bar thickness, when measured.
    pub bar: Option<f64>,
    /// `1 - bar / stem` clamped to `0..=MAX_CONTRAST` (0 when no bar was measured).
    pub contrast: f64,
    /// The height the stem is compared with: the cap height, else the height of the probe letters.
    pub reference: f64,
    /// True when `reference` is the cap height (measured from capital letters).
    pub reference_is_cap: bool,
    /// `stem / reference`.
    pub ratio: f64,
    /// The weight class a text face with this ratio would have (`Letters` only).
    pub implied_weight: Option<f64>,
    /// Which glyphs the stem came from (`"H I l"`), `"strokes of N glyphs"` or `"default"`.
    pub source: String,
    /// Number of measurements behind the stem.
    pub samples: usize,
}

/// Largest contrast the measurement reports (a Didone hairline is ~15% of its stem).
pub const MAX_CONTRAST: f64 = 0.9;
/// Strokes thicker than this (em) are blobs, not strokes.
const STROKE_MAX_EM: f64 = 0.30;
/// Fewest stroke samples that count as a measurement.
const MIN_STROKE_SAMPLES: usize = 12;

/// Probe letters per script. Any of them found contributes to the median.
const PROBES: &[&str] = &[
    "HIlhEFLTnui",                                // Latin
    "\u{397}\u{399}\u{395}\u{3A4}\u{3A0}\u{39D}", // Greek capitals
    "\u{41D}\u{406}\u{415}\u{422}\u{41F}\u{418}", // Cyrillic capitals
    "14",                                         // digits (stem of 1, stem of 4)
];

/// Crossings of the filled area with a horizontal line `y`: `(x0, x1)` runs with non-zero winding.
/// `swap` measures along a vertical line instead.
pub(crate) fn runs_at(polys: &[Vec<Point>], y: f64, swap: bool) -> Vec<(f64, f64)> {
    let mut xs: Vec<(f64, i32)> = Vec::new();
    for poly in polys {
        let n = poly.len();
        for i in 0..n {
            let (mut a, mut b) = (poly[i], poly[(i + 1) % n]);
            if swap {
                a = Point::new(a.y, a.x);
                b = Point::new(b.y, b.x);
            }
            if (a.y <= y) != (b.y <= y) {
                let t = (y - a.y) / (b.y - a.y);
                xs.push((a.x + t * (b.x - a.x), if b.y > a.y { 1 } else { -1 }));
            }
        }
    }
    xs.sort_by(|p, q| p.0.total_cmp(&q.0));
    let (mut out, mut wind, mut start) = (Vec::new(), 0, 0.0);
    for (x, d) in xs {
        let was = wind;
        wind += d;
        if was == 0 && wind != 0 {
            start = x;
        } else if was != 0 && wind == 0 {
            out.push((start, x));
        }
    }
    out
}

pub(crate) fn glyph_polys_of(g: &myfonty_model::Glyph) -> Vec<Vec<Point>> {
    geom::contours_of(&g.outline).iter().map(|c| c.polygon(0.2)).collect()
}

fn glyph_polys(font: &Font, c: char) -> Option<Vec<Vec<Point>>> {
    let g = font.glyphs.iter().find(|g| g.codepoints.contains(&c))?;
    let p = glyph_polys_of(g);
    (!p.is_empty()).then_some(p)
}

pub(crate) fn bounds(polys: &[Vec<Point>]) -> kurbo::Rect {
    let mut r = kurbo::Rect::new(f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in polys.iter().flatten() {
        r.x0 = r.x0.min(p.x);
        r.y0 = r.y0.min(p.y);
        r.x1 = r.x1.max(p.x);
        r.y1 = r.y1.max(p.y);
    }
    r
}

pub(crate) fn median(mut v: Vec<f64>) -> Option<f64> {
    v.retain(|x| x.is_finite());
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let m = v.len() / 2;
    Some(if v.len() % 2 == 1 { v[m] } else { (v[m - 1] + v[m]) / 2.0 })
}

fn percentile(v: &mut [f64], p: f64) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let i = ((v.len() - 1) as f64 * p).round() as usize;
    Some(v[i.min(v.len() - 1)])
}

/// Stem and bar of the probe letters.
fn probe_letters(font: &Font, cap: f64) -> (Vec<f64>, Vec<f64>, String, Vec<f64>) {
    let (mut stems, mut heights, mut used) = (Vec::new(), Vec::new(), String::new());
    for c in PROBES.iter().flat_map(|s| s.chars()) {
        let Some(polys) = glyph_polys(font, c) else { continue };
        let bb = bounds(&polys);
        let (h, w) = (bb.height(), bb.width());
        if !(h > 1.0 && w > 0.0) {
            continue;
        }
        let mut widths = Vec::new();
        for f in [0.27, 0.33, 0.62] {
            // E / F / L / T arms sit at the extremes; the lower third and 62% avoid them. T: any level.
            let y = bb.y0 + f * h;
            for (x0, x1) in runs_at(&polys, y, false) {
                let rw = x1 - x0;
                if rw > 0.0 && rw < 0.3 * cap.max(h) && (rw < 0.45 * w.max(1.0) + 1.0 || rw > 0.9 * w) {
                    widths.push(rw);
                }
            }
        }
        if let Some(m) = median(widths) {
            stems.push(m);
            heights.push(h);
            used.push(c);
            used.push(' ');
        }
    }
    // Bars: the `H` crossbar at the centre, the `T` bar beside its stem, the top arm of `E` and the
    // foot of `L` away from both their stem and their serif (serifs and terminals would inflate it).
    let mut bars = Vec::new();
    for (c, fx, kind) in [('H', 0.5, 'c'), ('T', 0.22, 't'), ('E', 0.6, 't'), ('L', 0.6, 'b')] {
        let Some(polys) = glyph_polys(font, c) else { continue };
        let bb = bounds(&polys);
        let runs = runs_at(&polys, bb.x0 + fx * bb.width(), true);
        let pick = match kind {
            'c' => runs.iter().min_by(|a, b| {
                ((a.0 + a.1) / 2.0 - bb.center().y).abs().total_cmp(&((b.0 + b.1) / 2.0 - bb.center().y).abs())
            }),
            't' => runs.last(),
            _ => runs.first(),
        };
        if let Some(r) = pick {
            bars.push(r.1 - r.0);
        }
    }
    (stems, bars, used.trim_end().to_string(), heights)
}

/// Stroke thickness sampled over every glyph: `(vertical-stroke widths, horizontal-stroke heights)`
/// from nine scanlines per direction; runs that are not strokes (solid areas wider than
/// [`STROKE_MAX_EM`]) are ignored. Works for any script, symbol set or icon font.
fn stroke_samples(font: &Font, upem: f64) -> (Vec<f64>, Vec<f64>, usize) {
    let max = STROKE_MAX_EM * upem;
    let (mut across, mut along, mut glyphs) = (Vec::new(), Vec::new(), 0usize);
    for g in font.glyphs.iter().filter(|g| g.kind == myfonty_model::GlyphKind::Imported) {
        let polys = glyph_polys_of(g);
        if polys.is_empty() {
            continue;
        }
        let bb = bounds(&polys);
        if !(bb.width() > 0.5 && bb.height() > 0.5) {
            continue;
        }
        let (mut a, mut b) = (Vec::new(), Vec::new());
        for k in 0..9 {
            let f = (f64::from(k) + 0.5) / 9.0;
            for (x0, x1) in runs_at(&polys, bb.y0 + f * bb.height(), false) {
                if x1 - x0 < max && x1 - x0 > 0.0 {
                    a.push(x1 - x0);
                }
            }
            for (y0, y1) in runs_at(&polys, bb.x0 + f * bb.width(), true) {
                if y1 - y0 < max && y1 - y0 > 0.0 {
                    b.push(y1 - y0);
                }
            }
        }
        if a.len() + b.len() >= 3 {
            glyphs += 1;
            // The glyph's own stroke: the typical thin run (a quarter of the way up the sorted runs
            // keeps serifs / hairlines from dominating and bowls from inflating it).
            let mut all: Vec<f64> = a.iter().chain(&b).copied().collect();
            if let Some(t) = percentile(&mut all, 0.4) {
                across.push(t);
            }
            if let Some(t) = percentile(&mut a, 0.4)
                && let Some(u) = percentile(&mut b, 0.4)
            {
                along.push(u / t.max(1e-6));
            }
        }
    }
    (across, along, glyphs)
}

/// Measure the stem of the base master with the fallback chain (docs/WEIGHTS.md):
/// 1. probe letters of Latin, Greek, Cyrillic and the digits `1 4` (`Letters`);
/// 2. stroke thickness over all glyphs (`Strokes`);
/// 3. a default (`Unknown`).
///
/// `cap_reliable` says that `font.metrics.cap_height` was measured from capital letters (not the
/// configured default); otherwise the height of the probe letters is the reference.
pub fn measure_weight(font: &Font, cap_reliable: bool) -> WeightMeasure {
    let upem = f64::from(font.metrics.units_per_em.max(1));
    let cap_metric = f64::from(font.metrics.cap_height.max(1));
    let (stems, bars, used, heights) = probe_letters(font, if cap_reliable { cap_metric } else { 0.7 * upem });
    if stems.len() >= 2 || (stems.len() == 1 && !used.is_empty() && font.glyphs.len() < 8) {
        let reference = if cap_reliable { cap_metric } else { median(heights).unwrap_or(cap_metric) };
        let stem = median(stems.clone()).unwrap_or(0.12 * reference);
        let bar = median(bars.into_iter().filter(|b| *b > 0.0 && *b < 0.4 * reference).collect());
        let contrast = bar.map_or(0.0, |b| (1.0 - b / stem).clamp(0.0, MAX_CONTRAST));
        let ratio = stem / reference.max(1.0);
        let confidence = if stems.len() >= 4 && cap_reliable { Confidence::High } else { Confidence::Medium };
        return WeightMeasure {
            method: MeasureMethod::Letters,
            confidence,
            stem,
            bar,
            contrast,
            reference,
            reference_is_cap: cap_reliable,
            ratio,
            implied_weight: Some(weight_for_multiplier(ratio / TYPICAL_REGULAR_STEM_CAP)),
            source: used,
            samples: stems.len(),
        };
    }
    let (across, along, glyphs) = stroke_samples(font, upem);
    if across.len() >= MIN_STROKE_SAMPLES.min(font.glyphs.len().max(3)) && glyphs >= 3 {
        let mut a = across.clone();
        let stem = percentile(&mut a, 0.5).unwrap_or(0.12 * upem);
        // Contrast: how much thinner horizontal strokes are than vertical ones, typical over glyphs
        // (vertical-direction run / horizontal-direction run).
        let mut r = along;
        let ratio_hv = percentile(&mut r, 0.5).unwrap_or(1.0);
        let contrast = (1.0 - ratio_hv).clamp(0.0, 0.6);
        return WeightMeasure {
            method: MeasureMethod::Strokes,
            confidence: Confidence::Low,
            stem,
            bar: None,
            contrast,
            reference: upem,
            reference_is_cap: false,
            ratio: stem / upem,
            implied_weight: None,
            source: format!("strokes of {glyphs} glyphs"),
            samples: across.len(),
        };
    }
    WeightMeasure {
        method: MeasureMethod::Unknown,
        confidence: Confidence::None,
        stem: 0.12 * cap_metric,
        bar: None,
        contrast: 0.0,
        reference: cap_metric,
        reference_is_cap: false,
        ratio: 0.12,
        implied_weight: None,
        source: "default".into(),
        samples: 0,
    }
}

impl WeightMeasure {
    /// True when the stem is a measurement (not the default) and weights can be scaled from it.
    pub fn usable(&self) -> bool {
        self.method != MeasureMethod::Unknown
    }

    /// The nearest standard weight (100..900) when the measure is letter-based, else `None`.
    pub fn detected_weight(&self) -> Option<u16> {
        let w = self.implied_weight?;
        Some(((w / 100.0).round() * 100.0).clamp(100.0, 900.0) as u16)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stem_curve_is_monotone_and_anchored() {
        assert!((stem_multiplier(400.0) - 1.0).abs() < 1e-12);
        let mut last = 0.0;
        for w in (1..=1000).step_by(7) {
            let m = stem_multiplier(f64::from(w));
            assert!(m > last, "w={w}");
            last = m;
        }
        assert!(stem_multiplier(700.0) > 1.4 && stem_multiplier(700.0) < 1.9);
        assert!(stem_multiplier(300.0) > 0.6 && stem_multiplier(300.0) < 0.85);
    }

    #[test]
    fn inverse_round_trips() {
        for w in [100.0, 250.0, 400.0, 625.0, 900.0, 1100.0] {
            assert!((weight_for_multiplier(stem_multiplier(w)) - w).abs() < 0.01, "{w}");
        }
    }

    #[test]
    fn typical_regular_reads_as_regular() {
        let w = weight_for_multiplier(TYPICAL_REGULAR_STEM_CAP / TYPICAL_REGULAR_STEM_CAP);
        assert!((w - 400.0).abs() < 1.0);
    }
}
