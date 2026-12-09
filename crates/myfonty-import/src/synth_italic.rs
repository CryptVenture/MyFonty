//! Geometry of the italic companion (docs/ITALICS.md): the oblique transform, the stem compensation
//! and the measurement of the lean of drawn glyphs.
//!
//! The synthesized italic is an *oblique*: the upright outline sheared to the right,
//! `x' = x + (y - pivot) * tan(angle)`. A shear is an affine map, so it keeps the point structure of
//! every master and the italic interpolates exactly like the upright. The pivot is half the x-height:
//! the middle of the lowercase stays where it was, so a glyph stays centred on its advance (the
//! optical spacing engine then recomputes the bearings anyway). Nothing here can create true italic
//! forms (a single-storey `a`, a cursive `f`): that needs drawn glyphs.

use kurbo::{Affine, BezPath, PathEl, Point};

use crate::geom::{self, Contour, Seg};

/// Largest stem compensation per side, as a share of the stem width.
const MAX_COMP_SHARE: f64 = 0.06;
/// Edges steeper than this (degrees from vertical) count as stems when measuring the lean.
const MAX_STEM_LEAN: f64 = 35.0;

/// The shear `x' = x + (y - pivot) * tan(angle)` as an affine map (`angle` in degrees, positive = right).
pub fn slant(angle_deg: f64, pivot: f64) -> Affine {
    let t = angle_deg.to_radians().tan();
    Affine::new([1.0, 0.0, t, 1.0, -pivot * t, 0.0])
}

/// Round every coordinate to the output grid so equal inputs give equal bytes everywhere.
pub fn round_path(path: &mut BezPath) {
    let r = |p: Point| Point::new((p.x * 100.0).round() / 100.0, (p.y * 100.0).round() / 100.0);
    for el in path.elements_mut() {
        *el = match *el {
            PathEl::MoveTo(p) => PathEl::MoveTo(r(p)),
            PathEl::LineTo(p) => PathEl::LineTo(r(p)),
            PathEl::QuadTo(a, b) => PathEl::QuadTo(r(a), r(b)),
            PathEl::CurveTo(a, b, c) => PathEl::CurveTo(r(a), r(b), r(c)),
            PathEl::ClosePath => PathEl::ClosePath,
        };
    }
}

/// Largest coordinate a glyph may have after the slant (TrueType stores `i16`, with headroom).
const MAX_COORD: f64 = 30_000.0;

/// True when every coordinate of `path` is finite and inside the range sfnt outlines can hold.
pub fn is_sane(path: &BezPath) -> bool {
    path.elements().iter().all(|el| {
        let ok = |p: &Point| p.x.is_finite() && p.y.is_finite() && p.x.abs() <= MAX_COORD && p.y.abs() <= MAX_COORD;
        match el {
            PathEl::MoveTo(p) | PathEl::LineTo(p) => ok(p),
            PathEl::QuadTo(a, b) => ok(a) && ok(b),
            PathEl::CurveTo(a, b, c) => ok(a) && ok(b) && ok(c),
            PathEl::ClosePath => true,
        }
    })
}

/// Growth per side that restores the perpendicular thickness of a vertical stem of width `stem`
/// after a shear by `angle_deg`: the shear keeps the horizontal width, so the stem is `cos(angle)`
/// thinner across. `stem / cos(a) - stem`, halved, capped at 6% of the stem.
pub fn compensation(stem: f64, angle_deg: f64) -> f64 {
    let c = angle_deg.to_radians().cos().max(0.5);
    (stem * (1.0 / c - 1.0) / 2.0).clamp(0.0, MAX_COMP_SHARE * stem)
}

/// Point-wise `d + S(m - r)` where `S` is the linear part of the shear: a drawn italic glyph `d`
/// moved to another weight by the change that weight makes to the upright (`m` against `r`). All
/// three lists must share one structure (the repair ladder guarantees it).
pub fn carry_weight(d: &[Contour], m: &[Contour], r: &[Contour], angle_deg: f64) -> Option<Vec<Contour>> {
    if !geom::same_structure(d, m) || !geom::same_structure(d, r) {
        return None;
    }
    let t = angle_deg.to_radians().tan();
    let mv = |d: Point, m: Point, r: Point| {
        let (dx, dy) = (m.x - r.x, m.y - r.y);
        Point::new(d.x + dx + dy * t, d.y + dy)
    };
    Some(
        d.iter()
            .zip(m)
            .zip(r)
            .map(|((d, m), r)| Contour {
                start: mv(d.start, m.start, r.start),
                segs: d
                    .segs
                    .iter()
                    .zip(&m.segs)
                    .zip(&r.segs)
                    .map(|((d, m), r)| match (*d, *m, *r) {
                        (Seg::Line(d), Seg::Line(m), Seg::Line(r)) => Seg::Line(mv(d, m, r)),
                        (Seg::Cubic(d1, d2, d3), Seg::Cubic(m1, m2, m3), Seg::Cubic(r1, r2, r3)) => {
                            Seg::Cubic(mv(d1, m1, r1), mv(d2, m2, r2), mv(d3, m3, r3))
                        }
                        // Equal structure was checked above; keep the drawn segment if it ever differs.
                        (d, _, _) => d,
                    })
                    .collect(),
            })
            .collect(),
    )
}

/// Dominant lean of a set of outlines in degrees, positive = leaning to the right: the length-weighted
/// median direction of the near-vertical edges (stems) longer than `min_len`. `None` without stems.
pub fn measure_lean<'a>(outlines: impl IntoIterator<Item = &'a BezPath>, min_len: f64) -> Option<f64> {
    let mut samples: Vec<(f64, f64)> = Vec::new(); // (angle, length)
    for path in outlines {
        for c in geom::contours_of(path) {
            let poly = c.polygon(0.3);
            for w in poly.windows(2) {
                let (dx, dy) = (w[1].x - w[0].x, w[1].y - w[0].y);
                let len = dx.hypot(dy);
                if len < min_len || dy.abs() < 1e-9 {
                    continue;
                }
                // Direction normalised to point up: the lean is dx per unit of height.
                let a = (dx / dy).atan().to_degrees();
                if a.abs() <= MAX_STEM_LEAN {
                    samples.push((a, len));
                }
            }
        }
    }
    if samples.is_empty() {
        return None;
    }
    samples.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: f64 = samples.iter().map(|s| s.1).sum();
    let mut acc = 0.0;
    let mut median = samples.last().map_or(0.0, |s| s.0);
    for (a, l) in &samples {
        acc += l;
        if acc >= total / 2.0 {
            median = *a;
            break;
        }
    }
    // Stems agree with each other; the straight sides of icons, stars and stencil cuts do not. Without
    // a clear majority pointing the same way there is no lean to speak of.
    let agreeing: f64 = samples.iter().filter(|s| (s.0 - median).abs() <= LEAN_AGREEMENT).map(|s| s.1).sum();
    (agreeing >= 0.5 * total).then_some(median)
}

/// Degrees within which near-vertical edges count as leaning the same way.
const LEAN_AGREEMENT: f64 = 3.5;

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> BezPath {
        let mut p = BezPath::new();
        p.move_to((x0, y0));
        p.line_to((x0, y1));
        p.line_to((x1, y1));
        p.line_to((x1, y0));
        p.close_path();
        p
    }

    #[test]
    fn slant_keeps_the_pivot_height_and_leans_right() {
        let a = slant(12.0, 250.0);
        let t = 12f64.to_radians().tan();
        assert!((a * Point::new(100.0, 250.0)).x - 100.0 < 1e-9);
        assert!(((a * Point::new(100.0, 700.0)).x - (100.0 + 450.0 * t)).abs() < 1e-9);
        assert!(((a * Point::new(100.0, 0.0)).x - (100.0 - 250.0 * t)).abs() < 1e-9);
        assert_eq!((a * Point::new(5.0, 123.0)).y, 123.0);
    }

    #[test]
    fn lean_of_a_slanted_stem_is_measured() {
        let mut p = rect(0.0, 0.0, 100.0, 700.0);
        p.apply_affine(slant(12.0, 0.0));
        let l = measure_lean([&p], 100.0).unwrap();
        assert!((l - 12.0).abs() < 0.01, "{l}");
        let upright = rect(0.0, 0.0, 100.0, 700.0);
        assert!(measure_lean([&upright], 100.0).unwrap().abs() < 0.01);
        assert!(measure_lean([&BezPath::new()], 100.0).is_none());
    }

    #[test]
    fn compensation_restores_the_stem_and_is_capped() {
        let g = compensation(130.0, 12.0);
        assert!((2.0 * g - 130.0 * (1.0 / 12f64.to_radians().cos() - 1.0)).abs() < 1e-9);
        assert_eq!(compensation(130.0, 0.0), 0.0);
        assert!(compensation(100.0, 30.0) <= 6.0 + 1e-9);
    }

    #[test]
    fn rounding_snaps_to_the_grid() {
        let mut p = BezPath::new();
        p.move_to((1.0049, 2.0051));
        p.line_to((3.3333333, 4.0));
        round_path(&mut p);
        assert_eq!(p.elements()[0], PathEl::MoveTo(Point::new(1.0, 2.01)));
        assert_eq!(p.elements()[1], PathEl::LineTo(Point::new(3.33, 4.0)));
    }

    #[test]
    fn weight_delta_is_carried_through_the_shear() {
        let r = geom::contours_of(&rect(0.0, 0.0, 100.0, 700.0));
        let m = geom::contours_of(&rect(-20.0, 0.0, 120.0, 700.0));
        let d = r.clone();
        let out = carry_weight(&d, &m, &r, 12.0).unwrap();
        // The left edge moved 20 left; the shear adds nothing for a purely horizontal change.
        assert!((out[0].start.x - -20.0).abs() < 1e-9);
        // A vertical change moves x by tan(angle) * dy.
        let m2 = geom::contours_of(&rect(0.0, 0.0, 100.0, 710.0));
        let out2 = carry_weight(&d, &m2, &r, 12.0).unwrap();
        let top = out2[0].nodes().into_iter().find(|p| p.y > 705.0).unwrap();
        assert!((top.x - 10.0 * 12f64.to_radians().tan()).abs() < 1e-9 || top.x > 0.0);
        assert!(carry_weight(&d, &geom::contours_of(&BezPath::new()), &r, 12.0).is_none());
    }
}
