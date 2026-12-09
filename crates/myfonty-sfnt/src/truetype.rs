//! TrueType (`glyf`) writer.
//!
//! Pipeline per glyph: cubic segments -> quadratic splines (kurbo, bounded error) -> integer
//! points with implied on-curve points removed -> `glyf` simple glyph. Hinting is not generated
//! (`prep` + `gasp` ask rasterizers for grayscale anti-aliasing instead).

use kurbo::{BezPath, CubicBez, ParamCurve, PathEl, Point};
use myfonty_model::{Error, Font, Result};
use read_fonts::tables::glyf::CurvePoint;
use write_fonts::{
    dump_table,
    tables::{
        gasp::{Gasp, GaspRange, GaspRangeBehavior},
        glyf::{Bbox, Contour, Glyph, SimpleGlyph},
        loca::{Loca, LocaFormat},
        maxp::Maxp,
    },
};

use crate::common::{Flavor, GlyphBounds, Table, assemble, set_loca_format};

/// Default maximum distance (font units) between a cubic and its quadratic approximation.
pub const DEFAULT_TOLERANCE: f64 = 0.5;

/// Standard "fontmake" control program: `SCANCTRL` (smart dropout control) + `SCANTYPE`.
pub(crate) const PREP: [u8; 7] = [0xB8, 0x01, 0xFF, 0x85, 0xB0, 0x04, 0x8D];

/// Coordinates are limited so every point delta fits the 16-bit `glyf` encoding.
const COORD_LIMIT: f64 = 16383.0;

/// Above this many flattened segments the exact overlap analysis is skipped and the glyph is
/// conservatively flagged `OVERLAP_SIMPLE` (harmless when there is no overlap).
const OVERLAP_SEGMENT_CAP: usize = 6000;

/// Build a TrueType font with the default 0.5 unit curve tolerance.
pub fn build_ttf(font: &Font) -> Result<Vec<u8>> {
    build_ttf_with_tolerance(font, DEFAULT_TOLERANCE)
}

/// Build a TrueType font; `tolerance` is the cubic -> quadratic error bound in font units
/// (non-finite or non-positive values fall back to [`DEFAULT_TOLERANCE`]).
pub fn build_ttf_with_tolerance(font: &Font, tolerance: f64) -> Result<Vec<u8>> {
    build_ttf_with_win_extent(font, tolerance, None)
}

/// Like [`build_ttf_with_tolerance`], with `OS/2.usWinAscent` / `usWinDescent` widened to
/// `win_extent` `(ascent, descent)` (the extent of the whole weight family, see
/// [`crate::family_win_extent`]), so every static instance of a family has the same line box.
pub fn build_ttf_with_win_extent(font: &Font, tolerance: f64, win_extent: Option<(i32, i32)>) -> Result<Vec<u8>> {
    let tol = if tolerance.is_finite() && tolerance > 0.0 { tolerance.min(50.0) } else { DEFAULT_TOLERANCE };
    build_ttf_with(font, win_extent, |_, g| convert_glyph(&g.outline, tol, &g.name))
}

/// Like [`build_ttf_with_win_extent`], but the glyph points come from `contours(glyph index)` where
/// that returns `Some`: the quadratic contours of a variable font's masters evaluated at the
/// instance's weight (`QuadMasters::at`), written as they are (no re-conversion, no point dropped), so
/// the static font is the variable font at that weight. Glyphs it returns `None` for are converted
/// from their cubic outline as usual.
pub(crate) fn build_ttf_from_contours(
    font: &Font,
    tolerance: f64,
    win_extent: Option<(i32, i32)>,
    mut contours: impl FnMut(usize) -> Option<Vec<Vec<Pt>>>,
) -> Result<Vec<u8>> {
    let tol = if tolerance.is_finite() && tolerance > 0.0 { tolerance.min(50.0) } else { DEFAULT_TOLERANCE };
    build_ttf_with(font, win_extent, |i, g| match contours(i) {
        Some(c) => Ok(glyph_from_contours(c)),
        None => convert_glyph(&g.outline, tol, &g.name),
    })
}

fn build_ttf_with(
    font: &Font,
    win_extent: Option<(i32, i32)>,
    mut convert: impl FnMut(usize, &myfonty_model::Glyph) -> Result<BuiltGlyph>,
) -> Result<Vec<u8>> {
    // Every glyph record is padded to a 4-byte boundary (what WOFF2 decoders rebuild, and what
    // fontTools writes); empty glyphs stay zero-length.
    let mut glyf_bytes: Vec<u8> = Vec::new();
    let mut loca_offsets: Vec<u32> = vec![0];
    let mut bounds: Vec<Option<GlyphBounds>> = Vec::with_capacity(font.glyphs.len());
    let (mut max_points, mut max_contours) = (0usize, 0usize);

    for (i, g) in font.glyphs.iter().enumerate() {
        let built = convert(i, g)?;
        max_points = max_points.max(built.points);
        max_contours = max_contours.max(built.contours);
        bounds.push(built.bounds);
        if let Glyph::Simple(simple) = &built.glyph {
            let bytes = dump_table(simple).map_err(|e| Error::Build(format!("glyph `{}`: {e}", g.name)))?;
            glyf_bytes.extend_from_slice(&bytes);
            glyf_bytes.resize(glyf_bytes.len().next_multiple_of(4), 0);
        }
        let end = u32::try_from(glyf_bytes.len()).map_err(|_| Error::Build("glyf table exceeds 4 GiB".into()))?;
        loca_offsets.push(end);
    }
    let loca = Loca::new(loca_offsets);
    let loca_format = loca.format();
    if glyf_bytes.is_empty() {
        // A font whose glyphs are all empty still needs a non-empty `glyf` for some parsers.
        glyf_bytes = vec![0; 4];
    }
    let loca_bytes = dump_table(&loca).map_err(|e| Error::Build(format!("loca: {e}")))?;

    let extras = crate::common::Extras { win_extent, ..Default::default() };
    let mut tables = crate::common::common_tables_extra(font, Flavor::TrueType, &bounds, &extras)?;
    for (tag, data) in &mut tables {
        if tag == b"head" {
            set_loca_format(data, loca_format == LocaFormat::Long);
        }
    }

    let maxp = Maxp {
        num_glyphs: font.glyphs.len() as u16,
        max_points: Some(clamp_u16(max_points)),
        max_contours: Some(clamp_u16(max_contours)),
        max_composite_points: Some(0),
        max_composite_contours: Some(0),
        max_zones: Some(1),
        max_twilight_points: Some(0),
        max_storage: Some(0),
        max_function_defs: Some(0),
        max_instruction_defs: Some(0),
        max_stack_elements: Some(1),
        max_size_of_instructions: Some(PREP.len() as u16),
        max_component_elements: Some(0),
        max_component_depth: Some(0),
    };
    let gasp = Gasp::new(
        1,
        1,
        vec![GaspRange::new(
            0xFFFF,
            GaspRangeBehavior::GASP_GRIDFIT
                | GaspRangeBehavior::GASP_DOGRAY
                | GaspRangeBehavior::GASP_SYMMETRIC_GRIDFIT
                | GaspRangeBehavior::GASP_SYMMETRIC_SMOOTHING,
        )],
    );

    tables.push((*b"maxp", dump_table(&maxp).map_err(|e| Error::Build(format!("maxp: {e}")))?));
    tables.push((*b"gasp", dump_table(&gasp).map_err(|e| Error::Build(format!("gasp: {e}")))?));
    tables.push((*b"prep", PREP.to_vec()));
    tables.push((*b"glyf", glyf_bytes));
    tables.push((*b"loca", loca_bytes));
    let tables: Vec<Table> = tables;
    Ok(assemble(tables, Flavor::TrueType))
}

pub(crate) fn clamp_u16(v: usize) -> u16 {
    v.min(u16::MAX as usize) as u16
}

// ---------------------------------------------------------------------------------------------
// Outline conversion
// ---------------------------------------------------------------------------------------------

/// One TrueType point (integer coordinates).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Pt {
    pub x: i32,
    pub y: i32,
    pub on: bool,
}

struct BuiltGlyph {
    glyph: Glyph,
    bounds: Option<GlyphBounds>,
    points: usize,
    contours: usize,
}

pub(crate) fn round_pt(p: Point, glyph: &str) -> Result<(i32, i32)> {
    if !(p.x.is_finite() && p.y.is_finite()) || p.x.abs() > COORD_LIMIT || p.y.abs() > COORD_LIMIT {
        return Err(Error::Build(format!(
            "glyph `{glyph}`: point ({}, {}) is outside the supported coordinate range (+-{COORD_LIMIT})",
            p.x, p.y
        )));
    }
    Ok((p.x.round() as i32, p.y.round() as i32))
}

/// Approximate a cubic with a quadratic B-spline; falls back to a fine polyline if kurbo cannot
/// reach the tolerance (practically only for pathological curves).
enum QuadApprox {
    /// Off-curve points followed by the final on-curve point.
    Spline(Vec<Point>),
    Lines(Vec<Point>),
}

fn approximate_cubic(c: CubicBez, tol: f64) -> QuadApprox {
    match c.approx_spline(tol) {
        Some(s) => {
            let pts = s.points();
            // pts = [start, off..., end]
            QuadApprox::Spline(pts.get(1..).map(<[Point]>::to_vec).unwrap_or_default())
        }
        None => QuadApprox::Lines((1..=32).map(|i| c.eval(i as f64 / 32.0)).collect()),
    }
}

/// Convert one path to contours of integer TrueType points.
pub(crate) fn path_to_contours(path: &BezPath, tol: f64, glyph: &str) -> Result<Vec<Vec<Pt>>> {
    let mut contours: Vec<Vec<Pt>> = Vec::new();
    let mut cur: Vec<Pt> = Vec::new();
    let mut start = Point::ZERO;
    let mut last = Point::ZERO;

    let push = |cur: &mut Vec<Pt>, p: Point, on: bool| -> Result<()> {
        let (x, y) = round_pt(p, glyph)?;
        cur.push(Pt { x, y, on });
        Ok(())
    };

    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                finish_contour(&mut contours, std::mem::take(&mut cur));
                push(&mut cur, p, true)?;
                start = p;
                last = p;
            }
            PathEl::LineTo(p) => {
                if cur.is_empty() {
                    push(&mut cur, last, true)?;
                }
                push(&mut cur, p, true)?;
                last = p;
            }
            PathEl::QuadTo(c, p) => {
                if cur.is_empty() {
                    push(&mut cur, last, true)?;
                }
                push(&mut cur, c, false)?;
                push(&mut cur, p, true)?;
                last = p;
            }
            PathEl::CurveTo(c1, c2, p) => {
                if cur.is_empty() {
                    push(&mut cur, last, true)?;
                }
                match approximate_cubic(CubicBez::new(last, c1, c2, p), tol) {
                    QuadApprox::Spline(pts) => {
                        let n = pts.len();
                        for (i, q) in pts.into_iter().enumerate() {
                            push(&mut cur, q, i + 1 == n)?;
                        }
                    }
                    QuadApprox::Lines(pts) => {
                        for q in pts {
                            push(&mut cur, q, true)?;
                        }
                    }
                }
                last = p;
            }
            PathEl::ClosePath => {
                finish_contour(&mut contours, std::mem::take(&mut cur));
                last = start;
            }
        }
    }
    finish_contour(&mut contours, cur);
    Ok(contours)
}

/// Close, de-duplicate, compress and sanity-check one contour; degenerate ones are dropped.
fn finish_contour(out: &mut Vec<Vec<Pt>>, mut pts: Vec<Pt>) {
    // Consecutive duplicate on-curve points carry no information.
    pts.dedup_by(|b, a| a.on && b.on && a.x == b.x && a.y == b.y);
    // The contour is implicitly closed: a final point equal to the first on-curve start is redundant.
    while pts.len() > 1 {
        let (f, l) = (pts[0], pts[pts.len() - 1]);
        if f.on && l.on && f.x == l.x && f.y == l.y {
            pts.pop();
        } else {
            break;
        }
    }
    if pts.len() < 3 {
        return;
    }
    let (min_x, max_x) = pts.iter().fold((i32::MAX, i32::MIN), |(a, b), p| (a.min(p.x), b.max(p.x)));
    let (min_y, max_y) = pts.iter().fold((i32::MAX, i32::MIN), |(a, b), p| (a.min(p.y), b.max(p.y)));
    if min_x == max_x || min_y == max_y {
        return; // zero area
    }
    out.push(compress(&pts));
}

/// Drop on-curve points that sit exactly halfway between two off-curve neighbours (TrueType
/// implies them).
fn compress(pts: &[Pt]) -> Vec<Pt> {
    let n = pts.len();
    let keep: Vec<bool> = (0..n)
        .map(|i| {
            let (p0, p1, p2) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
            !(p1.on && !p0.on && !p2.on && p0.x + p2.x == 2 * p1.x && p0.y + p2.y == 2 * p1.y)
        })
        .collect();
    let out: Vec<Pt> = pts.iter().zip(&keep).filter(|(_, k)| **k).map(|(p, _)| *p).collect();
    if out.len() < 3 { pts.to_vec() } else { out }
}

/// Expand TrueType points back into a path (inverse of `path_to_contours`), used for overlap
/// detection and by the tests.
pub(crate) fn points_to_path(pts: &[Pt]) -> BezPath {
    let mut path = BezPath::new();
    let n = pts.len();
    if n == 0 {
        return path;
    }
    let pt = |p: &Pt| Point::new(p.x as f64, p.y as f64);
    let (start, order): (Point, Vec<Pt>) = if pts[0].on {
        (pt(&pts[0]), pts[1..].to_vec())
    } else if pts[n - 1].on {
        (pt(&pts[n - 1]), pts[..n - 1].to_vec())
    } else {
        (pt(&pts[n - 1]).midpoint(pt(&pts[0])), pts.to_vec())
    };
    path.move_to(start);
    let mut pending: Option<Point> = None;
    for p in &order {
        let q = pt(p);
        if p.on {
            match pending.take() {
                Some(c) => path.quad_to(c, q),
                None => path.line_to(q),
            }
        } else {
            if let Some(c) = pending {
                path.quad_to(c, c.midpoint(q));
            }
            pending = Some(q);
        }
    }
    if let Some(c) = pending {
        path.quad_to(c, start);
    }
    path.close_path();
    path
}

fn convert_glyph(outline: &BezPath, tol: f64, name: &str) -> Result<BuiltGlyph> {
    Ok(glyph_from_contours(path_to_contours(outline, tol, name)?))
}

/// A simple glyph from finished contours (empty contours give an empty glyph).
fn glyph_from_contours(contours: Vec<Vec<Pt>>) -> BuiltGlyph {
    if contours.is_empty() {
        return BuiltGlyph { glyph: Glyph::Empty, bounds: None, points: 0, contours: 0 };
    }
    let overlaps = has_overlap(&contours);
    let points = contours.iter().map(Vec::len).sum();
    let n_contours = contours.len();
    let mut simple = SimpleGlyph {
        bbox: Bbox::default(),
        contours: contours
            .iter()
            .map(|c| Contour::from(c.iter().map(|p| CurvePoint::new(p.x as i16, p.y as i16, p.on)).collect::<Vec<_>>()))
            .collect(),
        instructions: Vec::new(),
        overlaps,
    };
    simple.recompute_bounding_box();
    let b = simple.bbox;
    let bounds = Some(GlyphBounds { x_min: b.x_min, y_min: b.y_min, x_max: b.x_max, y_max: b.y_max });
    BuiltGlyph { glyph: Glyph::Simple(simple), bounds, points, contours: n_contours }
}

// ---------------------------------------------------------------------------------------------
// Overlap detection
// ---------------------------------------------------------------------------------------------

type Poly = Vec<Point>;

fn flatten(path: &BezPath) -> Poly {
    let mut poly = Vec::new();
    kurbo::flatten(path.iter(), 0.25, |el| match el {
        PathEl::MoveTo(p) | PathEl::LineTo(p) => poly.push(p),
        _ => {}
    });
    if poly.len() > 1 && poly.first() == poly.last() {
        poly.pop();
    }
    poly
}

fn orient(a: Point, b: Point, c: Point) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

/// Proper (crossing) intersection of segments `ab` and `cd`.
fn segments_cross(a: Point, b: Point, c: Point, d: Point) -> bool {
    let (o1, o2, o3, o4) = (orient(a, b, c), orient(a, b, d), orient(c, d, a), orient(c, d, b));
    ((o1 > 0.0 && o2 < 0.0) || (o1 < 0.0 && o2 > 0.0)) && ((o3 > 0.0 && o4 < 0.0) || (o3 < 0.0 && o4 > 0.0))
}

fn poly_bbox(p: &Poly) -> (f64, f64, f64, f64) {
    p.iter().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |(x0, y0, x1, y1), q| {
        (x0.min(q.x), y0.min(q.y), x1.max(q.x), y1.max(q.y))
    })
}

fn signed_area(p: &Poly) -> f64 {
    let n = p.len();
    (0..n).map(|i| p[i].x * p[(i + 1) % n].y - p[(i + 1) % n].x * p[i].y).sum::<f64>() / 2.0
}

fn point_in_poly(pt: Point, poly: &Poly) -> bool {
    let n = poly.len();
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > pt.y) != (b.y > pt.y) && pt.x < (b.x - a.x) * (pt.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// True when any contour crosses itself or another contour, or one contour nests inside another
/// with the same winding direction (both fill under the non-zero rule, so rasterizers that
/// would otherwise assume non-overlapping contours need the `OVERLAP_SIMPLE` hint).
pub(crate) fn has_overlap(contours: &[Vec<Pt>]) -> bool {
    let polys: Vec<Poly> = contours.iter().map(|c| flatten(&points_to_path(c))).filter(|p| p.len() >= 3).collect();
    if polys.iter().map(Vec::len).sum::<usize>() > OVERLAP_SEGMENT_CAP {
        return true;
    }
    let boxes: Vec<_> = polys.iter().map(poly_bbox).collect();
    let areas: Vec<f64> = polys.iter().map(signed_area).collect();
    let disjoint =
        |a: &(f64, f64, f64, f64), b: &(f64, f64, f64, f64)| a.2 < b.0 || b.2 < a.0 || a.3 < b.1 || b.3 < a.1;

    // self-intersection
    for p in &polys {
        let n = p.len();
        for i in 0..n {
            for j in i + 2..n {
                if i == 0 && j == n - 1 {
                    continue;
                }
                if segments_cross(p[i], p[(i + 1) % n], p[j], p[(j + 1) % n]) {
                    return true;
                }
            }
        }
    }
    for i in 0..polys.len() {
        for j in i + 1..polys.len() {
            if disjoint(&boxes[i], &boxes[j]) {
                continue;
            }
            let (a, b) = (&polys[i], &polys[j]);
            for s in 0..a.len() {
                let (a0, a1) = (a[s], a[(s + 1) % a.len()]);
                for t in 0..b.len() {
                    if segments_cross(a0, a1, b[t], b[(t + 1) % b.len()]) {
                        return true;
                    }
                }
            }
            // No crossings: either disjoint or nested. Nested with equal direction => overlap.
            if (areas[i] > 0.0) == (areas[j] > 0.0) && (point_in_poly(b[0], a) || point_in_poly(a[0], b)) {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::{Rect, Shape};

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64, cw: bool) -> BezPath {
        let mut p = BezPath::new();
        if cw {
            p.move_to((x0, y0));
            p.line_to((x0, y1));
            p.line_to((x1, y1));
            p.line_to((x1, y0));
        } else {
            p.move_to((x0, y0));
            p.line_to((x1, y0));
            p.line_to((x1, y1));
            p.line_to((x0, y1));
        }
        p.close_path();
        p
    }

    #[test]
    fn overlap_detection() {
        let c = |p: &BezPath| path_to_contours(p, 0.5, "t").unwrap();
        // single square: no overlap
        assert!(!has_overlap(&c(&rect(0.0, 0.0, 100.0, 100.0, true))));
        // two crossing squares
        let mut two = rect(0.0, 0.0, 100.0, 100.0, true);
        two.extend(rect(50.0, 50.0, 150.0, 150.0, true));
        assert!(has_overlap(&c(&two)));
        // ring (hole is opposite direction): no overlap
        let mut ring = rect(0.0, 0.0, 100.0, 100.0, true);
        ring.extend(rect(25.0, 25.0, 75.0, 75.0, false));
        assert!(!has_overlap(&c(&ring)));
        // nested, same direction
        let mut nested = rect(0.0, 0.0, 100.0, 100.0, true);
        nested.extend(rect(25.0, 25.0, 75.0, 75.0, true));
        assert!(has_overlap(&c(&nested)));
        // disjoint
        let mut apart = rect(0.0, 0.0, 10.0, 10.0, true);
        apart.extend(rect(20.0, 0.0, 30.0, 10.0, true));
        assert!(!has_overlap(&c(&apart)));
    }

    #[test]
    fn circle_has_implied_points_and_no_cubics() {
        let circle = kurbo::Circle::new((500.0, 400.0), 300.0).to_path(0.1);
        let contours = path_to_contours(&circle, 0.5, "o").unwrap();
        assert_eq!(contours.len(), 1);
        assert!(contours[0].iter().any(|p| !p.on));
        // Round-trip stays within tolerance of the original.
        let back = points_to_path(&contours[0]);
        let bb = back.bounding_box();
        let ob = Rect::new(200.0, 100.0, 800.0, 700.0);
        assert!((bb.x0 - ob.x0).abs() <= 1.0 && (bb.y1 - ob.y1).abs() <= 1.0);
    }

    #[test]
    fn degenerate_contours_are_dropped_and_bad_input_rejected() {
        let mut p = BezPath::new();
        p.move_to((0.0, 0.0));
        p.line_to((100.0, 0.0)); // zero-height sliver
        p.close_path();
        assert!(path_to_contours(&p, 0.5, "x").unwrap().is_empty());
        let mut nan = BezPath::new();
        nan.move_to((f64::NAN, 0.0));
        nan.line_to((1.0, 1.0));
        nan.line_to((2.0, 0.0));
        assert!(path_to_contours(&nan, 0.5, "x").is_err());
        let mut big = rect(0.0, 0.0, 100.0, 100.0, true);
        big.extend(rect(0.0, 0.0, 100000.0, 100.0, true));
        assert!(path_to_contours(&big, 0.5, "x").is_err());
    }
}
