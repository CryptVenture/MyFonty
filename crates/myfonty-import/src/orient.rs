//! Contour clean-up and orientation (docs/PLACEMENT.md section 6).
//!
//! SVG fills use either the non-zero or the even-odd rule; font rasterisers only
//! use non-zero. [`normalize`] rewrites a path so that filling it with the
//! non-zero rule produces exactly what the original rule produced:
//!
//! * every contour is classified as *solid* (outer) or *hole*;
//!   - even-odd: by nesting depth (even = solid, odd = hole);
//!   - non-zero: by comparing the winding number just inside and just outside
//!     the contour;
//! * solid contours get the requested outer orientation, holes the opposite;
//! * degenerate contours (fewer than three distinct points or zero area),
//!   zero-length segments and duplicated closing points are removed.
//!
//! "Orientation" is defined numerically through the shoelace area: a contour
//! with a positive [`signed_area`] runs counter-clockwise in a y-up coordinate
//! system (clockwise on screen in y-down SVG space). TrueType wants outer
//! contours **clockwise in y-up** font space, i.e. a negative area there; since
//! the SVG -> font y flip negates areas, outer contours must be *positive*
//! while still in SVG space ([`OuterSign::Positive`]).

use kurbo::{BezPath, PathEl, Point, Rect};

/// SVG `fill-rule`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillRule {
    NonZero,
    EvenOdd,
}

/// Sign of the shoelace area wanted for solid (outer) contours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OuterSign {
    Positive,
    Negative,
}

impl OuterSign {
    fn wants_positive(self, hole: bool) -> bool {
        (self == OuterSign::Positive) != hole
    }
}

/// Result of [`normalize`].
#[derive(Debug, Clone, Default)]
pub struct Normalized {
    pub path: BezPath,
    /// Contours dropped because they were empty or had no area.
    pub removed_degenerate: usize,
    /// Contours of this path cross each other in a way the nesting-based re-orientation cannot
    /// reproduce exactly: any crossing under even-odd, or crossing contours of opposite winding
    /// under non-zero. The output keeps the best-effort result (see [`has_crossing`]).
    pub crossing: bool,
}

/// Shoelace area of a polygon (positive = counter-clockwise in y-up space).
pub fn signed_area(poly: &[Point]) -> f64 {
    let n = poly.len();
    if n < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        sum += a.x * b.y - b.x * a.y;
    }
    sum * 0.5
}

/// Round every coordinate to a multiple of `step` (e.g. `0.001`).
pub fn quantize(path: &BezPath, step: f64) -> BezPath {
    if !(step.is_finite() && step > 0.0) {
        return path.clone();
    }
    let q = |p: Point| Point::new((p.x / step).round() * step, (p.y / step).round() * step);
    let els = path.elements().iter().map(|el| match *el {
        PathEl::MoveTo(p) => PathEl::MoveTo(q(p)),
        PathEl::LineTo(p) => PathEl::LineTo(q(p)),
        PathEl::QuadTo(a, b) => PathEl::QuadTo(q(a), q(b)),
        PathEl::CurveTo(a, b, c) => PathEl::CurveTo(q(a), q(b), q(c)),
        PathEl::ClosePath => PathEl::ClosePath,
    });
    BezPath::from_vec(els.collect())
}

/// Clean up and re-orient `path` as described in the module documentation.
/// Every output contour is explicitly closed.
pub fn normalize(path: &BezPath, rule: FillRule, outer: OuterSign) -> Normalized {
    let mut removed = 0usize;
    let mut contours: Vec<Contour> = Vec::new();
    for els in split_contours(path) {
        match Contour::new(els) {
            Some(c) => contours.push(c),
            None => removed += 1,
        }
    }

    let crossing = has_crossing(&contours, rule);
    let kinds: Vec<bool> = (0..contours.len()).map(|i| is_hole(i, &contours, rule)).collect();
    let mut out = BezPath::new();
    for (c, hole) in contours.iter().zip(kinds) {
        let want_positive = outer.wants_positive(hole);
        let contour = if (c.area > 0.0) == want_positive { c.path() } else { c.path().reverse_subpaths() };
        out.extend(contour.elements().iter().copied());
    }
    Normalized { path: out, removed_degenerate: removed, crossing }
}

/// Upper bound on segment-pair tests per path, so hostile input cannot make the check slow.
const CROSSING_BUDGET: u64 = 4_000_000;

/// Do two contours of one path properly cross (segments intersect at interior points, touching
/// and shared edges do not count)? Only pairs that could change the result are tested: every
/// pair under even-odd, pairs of opposite winding under non-zero (same-winding overlaps are a
/// plain union, which `normalize` reproduces exactly). When the work budget is exhausted the
/// answer is `false` ("not known to cross").
fn has_crossing(all: &[Contour], rule: FillRule) -> bool {
    let mut budget = CROSSING_BUDGET;
    for (i, a) in all.iter().enumerate() {
        for b in &all[i + 1..] {
            if rule == FillRule::NonZero && (a.area > 0.0) == (b.area > 0.0) {
                continue;
            }
            let shared = a.bbox.intersect(b.bbox);
            if shared.width() < 0.0 || shared.height() < 0.0 {
                continue;
            }
            let sa = a.segments_in(shared);
            let sb = b.segments_in(shared);
            // Check the cost BEFORE doing the work, so one huge pair cannot blow the budget.
            let cost = sa.len() as u64 * sb.len() as u64;
            if cost > budget {
                return false;
            }
            budget -= cost;
            if sa.iter().any(|(p, q)| sb.iter().any(|(r, t)| segments_cross(*p, *q, *r, *t))) {
                return true;
            }
        }
    }
    false
}

/// Proper intersection of segments `p-q` and `r-t` (strictly interior crossing).
fn segments_cross(p: Point, q: Point, r: Point, t: Point) -> bool {
    let side = |a: Point, b: Point, c: Point| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let (d1, d2) = (side(p, q, r), side(p, q, t));
    let (d3, d4) = (side(r, t, p), side(r, t, q));
    d1 * d2 < 0.0 && d3 * d4 < 0.0
}

/// One closed contour with its flattened polygon.
struct Contour {
    els: Vec<PathEl>,
    poly: Vec<Point>,
    area: f64,
    bbox: Rect,
}

impl Contour {
    /// `None` when the contour is degenerate.
    fn new(els: Vec<PathEl>) -> Option<Self> {
        let els = clean_elements(els)?;
        let bez = BezPath::from_vec(els.clone());
        let bbox = bez.control_box();
        let extent = bbox.width().max(bbox.height());
        if !(extent.is_finite() && extent > 0.0) {
            return None;
        }
        let mut poly: Vec<Point> = Vec::new();
        kurbo::flatten(bez.elements().iter().copied(), (extent * 1e-4).max(1e-9), |el| match el {
            PathEl::MoveTo(p) | PathEl::LineTo(p) => poly.push(p),
            _ => {}
        });
        poly.dedup_by(|a, b| (a.x - b.x).abs() < 1e-12 && (a.y - b.y).abs() < 1e-12);
        if poly.len() > 1 && poly.first() == poly.last() {
            poly.pop();
        }
        if poly.len() < 3 {
            return None;
        }
        let area = signed_area(&poly);
        if !area.is_finite() || area.abs() <= extent * extent * 1e-9 {
            return None;
        }
        Some(Self { els, poly, area, bbox })
    }

    fn path(&self) -> BezPath {
        BezPath::from_vec(self.els.clone())
    }

    /// Polygon edges whose bounding box touches `area`.
    fn segments_in(&self, area: Rect) -> Vec<(Point, Point)> {
        let n = self.poly.len();
        (0..n)
            .map(|i| (self.poly[i], self.poly[(i + 1) % n]))
            .filter(|(a, b)| {
                a.x.max(b.x) >= area.x0 && a.x.min(b.x) <= area.x1 && a.y.max(b.y) >= area.y0 && a.y.min(b.y) <= area.y1
            })
            .collect()
    }

    /// Winding number of this contour around `p` (counter-clockwise polygons count +1).
    fn winding(&self, p: Point) -> i32 {
        if p.x < self.bbox.x0 || p.x > self.bbox.x1 || p.y < self.bbox.y0 || p.y > self.bbox.y1 {
            return 0;
        }
        let n = self.poly.len();
        let mut w = 0;
        for i in 0..n {
            let (a, b) = (self.poly[i], self.poly[(i + 1) % n]);
            let side = (b.x - a.x) * (p.y - a.y) - (p.x - a.x) * (b.y - a.y);
            if a.y <= p.y {
                if b.y > p.y && side > 0.0 {
                    w += 1;
                }
            } else if b.y <= p.y && side < 0.0 {
                w -= 1;
            }
        }
        w
    }

    /// Points on the boundary used to probe the surrounding fill.
    fn samples(&self) -> Vec<Point> {
        const N: usize = 7;
        let n = self.poly.len();
        (0..N.min(n))
            .map(|k| {
                let i = k * n / N.min(n);
                let (a, b) = (self.poly[i], self.poly[(i + 1) % n]);
                // Edge mid-points (rather than vertices) so that neighbouring contours
                // sharing a corner are not probed exactly on that corner.
                Point::new(a.x + (b.x - a.x) * 0.5, a.y + (b.y - a.y) * 0.5)
            })
            .collect()
    }
}

/// Decide whether contour `i` is a hole (majority vote over several probe points).
fn is_hole(i: usize, all: &[Contour], rule: FillRule) -> bool {
    let c = &all[i];
    let own = if c.area > 0.0 { 1 } else { -1 };
    let mut holes = 0usize;
    let samples = c.samples();
    for p in &samples {
        let others = all.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, o)| o);
        let hole = match rule {
            FillRule::EvenOdd => others.filter(|o| o.winding(*p) != 0).count() % 2 == 1,
            FillRule::NonZero => {
                let outside: i32 = others.map(|o| o.winding(*p)).sum();
                // Filled just outside, empty just inside => hole.
                outside != 0 && outside + own == 0
            }
        };
        holes += usize::from(hole);
    }
    holes * 2 > samples.len()
}

/// Split into per-subpath element lists (each starting with `MoveTo`, without `ClosePath`).
fn split_contours(path: &BezPath) -> Vec<Vec<PathEl>> {
    let mut out: Vec<Vec<PathEl>> = Vec::new();
    let mut cur: Vec<PathEl> = Vec::new();
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                if cur.len() > 1 {
                    out.push(std::mem::take(&mut cur));
                }
                cur.clear();
                cur.push(PathEl::MoveTo(p));
            }
            PathEl::ClosePath => {
                if cur.len() > 1 {
                    out.push(std::mem::take(&mut cur));
                }
                cur.clear();
            }
            other => {
                if !cur.is_empty() {
                    cur.push(other);
                }
            }
        }
    }
    if cur.len() > 1 {
        out.push(cur);
    }
    out
}

fn same(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9
}

/// Remove zero-length segments and a final line back to the start, then close the contour.
fn clean_elements(els: Vec<PathEl>) -> Option<Vec<PathEl>> {
    let start = match els.first() {
        Some(PathEl::MoveTo(p)) => *p,
        _ => return None,
    };
    let mut out = vec![PathEl::MoveTo(start)];
    let mut cur = start;
    for el in &els[1..] {
        match *el {
            PathEl::LineTo(p) => {
                if !same(p, cur) {
                    out.push(PathEl::LineTo(p));
                    cur = p;
                }
            }
            PathEl::QuadTo(a, b) => {
                if !(same(a, cur) && same(b, cur)) {
                    out.push(PathEl::QuadTo(a, b));
                    cur = b;
                }
            }
            PathEl::CurveTo(a, b, c) => {
                if !(same(a, cur) && same(b, cur) && same(c, cur)) {
                    out.push(PathEl::CurveTo(a, b, c));
                    cur = c;
                }
            }
            PathEl::MoveTo(_) | PathEl::ClosePath => {}
        }
    }
    // A closing line that returns to the start duplicates what `ClosePath` does.
    if matches!(out.last(), Some(PathEl::LineTo(p)) if same(*p, start)) {
        out.pop();
    }
    if out.len() < 3 && !out.iter().any(|e| matches!(e, PathEl::QuadTo(..) | PathEl::CurveTo(..))) {
        return None;
    }
    if out.len() < 2 {
        return None;
    }
    out.push(PathEl::ClosePath);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Shape;

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64, ccw: bool) -> BezPath {
        let mut p = BezPath::new();
        p.move_to((x0, y0));
        if ccw {
            p.line_to((x1, y0));
            p.line_to((x1, y1));
            p.line_to((x0, y1));
        } else {
            p.line_to((x0, y1));
            p.line_to((x1, y1));
            p.line_to((x1, y0));
        }
        p.close_path();
        p
    }

    #[test]
    fn crossing_contours_are_detected() {
        let cross = concat(&[rect(0.0, 0.0, 10.0, 10.0, true), rect(5.0, 5.0, 15.0, 15.0, true)]);
        assert!(normalize(&cross, FillRule::EvenOdd, OuterSign::Positive).crossing);
        // same winding under non-zero is a plain union
        assert!(!normalize(&cross, FillRule::NonZero, OuterSign::Positive).crossing);
        let opposite = concat(&[rect(0.0, 0.0, 10.0, 10.0, true), rect(5.0, 5.0, 15.0, 15.0, false)]);
        assert!(normalize(&opposite, FillRule::NonZero, OuterSign::Positive).crossing);
        // nested, disjoint and edge-sharing contours do not cross
        let fine = concat(&[
            rect(0.0, 0.0, 20.0, 20.0, true),
            rect(5.0, 5.0, 15.0, 15.0, true),
            rect(30.0, 0.0, 40.0, 10.0, true),
            rect(20.0, 0.0, 25.0, 5.0, true),
        ]);
        assert!(!normalize(&fine, FillRule::EvenOdd, OuterSign::Positive).crossing);
    }

    fn areas(path: &BezPath) -> Vec<f64> {
        split_contours(path).into_iter().filter_map(Contour::new).map(|c| c.area).collect()
    }

    fn concat(parts: &[BezPath]) -> BezPath {
        let mut out = BezPath::new();
        for p in parts {
            out.extend(p.elements().iter().copied());
        }
        out
    }

    #[test]
    fn evenodd_donut_same_direction_gets_hole() {
        // Both rings drawn the same way: only even-odd makes the inner one a hole.
        let path = concat(&[rect(0.0, 0.0, 10.0, 10.0, true), rect(2.0, 2.0, 8.0, 8.0, true)]);
        let n = normalize(&path, FillRule::EvenOdd, OuterSign::Positive);
        let a = areas(&n.path);
        assert_eq!(a.len(), 2);
        assert!((a[0] - 100.0).abs() < 1e-9, "outer positive: {a:?}");
        assert!((a[1] + 36.0).abs() < 1e-9, "hole negative: {a:?}");
    }

    #[test]
    fn nonzero_donut_keeps_explicit_hole_and_fixes_outer() {
        // Outer drawn clockwise (negative), hole counter-clockwise: positive-outer wants the flip.
        let path = concat(&[rect(0.0, 0.0, 10.0, 10.0, false), rect(2.0, 2.0, 8.0, 8.0, true)]);
        let n = normalize(&path, FillRule::NonZero, OuterSign::Positive);
        let a = areas(&n.path);
        assert!(a[0] > 0.0 && a[1] < 0.0, "{a:?}");
        let n = normalize(&path, FillRule::NonZero, OuterSign::Negative);
        let a = areas(&n.path);
        assert!(a[0] < 0.0 && a[1] > 0.0, "{a:?}");
    }

    #[test]
    fn nonzero_same_direction_nested_is_not_a_hole() {
        // Non-zero: an inner contour with the same direction stays filled.
        let path = concat(&[rect(0.0, 0.0, 10.0, 10.0, true), rect(2.0, 2.0, 8.0, 8.0, true)]);
        let n = normalize(&path, FillRule::NonZero, OuterSign::Positive);
        assert!(areas(&n.path).iter().all(|a| *a > 0.0));
    }

    #[test]
    fn overlapping_siblings_stay_solid() {
        let path = concat(&[rect(0.0, 0.0, 6.0, 6.0, false), rect(4.0, 4.0, 10.0, 10.0, true)]);
        let n = normalize(&path, FillRule::NonZero, OuterSign::Positive);
        assert!(areas(&n.path).iter().all(|a| *a > 0.0));
    }

    #[test]
    fn island_inside_hole_is_solid_again() {
        let path = concat(&[
            rect(0.0, 0.0, 20.0, 20.0, true),
            rect(2.0, 2.0, 18.0, 18.0, false),
            rect(6.0, 6.0, 14.0, 14.0, true),
        ]);
        let n = normalize(&path, FillRule::NonZero, OuterSign::Positive);
        let a = areas(&n.path);
        assert!(a[0] > 0.0 && a[1] < 0.0 && a[2] > 0.0, "{a:?}");
        let n = normalize(&path, FillRule::EvenOdd, OuterSign::Positive);
        let a = areas(&n.path);
        assert!(a[0] > 0.0 && a[1] < 0.0 && a[2] > 0.0, "{a:?}");
    }

    #[test]
    fn degenerate_contours_are_removed() {
        let mut path = rect(0.0, 0.0, 4.0, 4.0, true);
        // Zero-area sliver (collinear), a lone move and a two-point line.
        path.move_to((0.0, 0.0));
        path.line_to((5.0, 5.0));
        path.line_to((10.0, 10.0));
        path.close_path();
        path.move_to((1.0, 1.0));
        path.move_to((2.0, 2.0));
        path.line_to((3.0, 2.0));
        path.close_path();
        let n = normalize(&path, FillRule::NonZero, OuterSign::Positive);
        assert_eq!(areas(&n.path).len(), 1);
        assert_eq!(n.removed_degenerate, 2);
    }

    #[test]
    fn duplicate_closing_point_is_removed() {
        let mut p = BezPath::new();
        p.move_to((0.0, 0.0));
        p.line_to((4.0, 0.0));
        p.line_to((4.0, 4.0));
        p.line_to((4.0, 4.0)); // zero-length
        p.line_to((0.0, 4.0));
        p.line_to((0.0, 0.0)); // explicit return to start
        p.close_path();
        let n = normalize(&p, FillRule::NonZero, OuterSign::Positive);
        let lines = n.path.elements().iter().filter(|e| matches!(e, PathEl::LineTo(_))).count();
        assert_eq!(lines, 3);
        assert!(matches!(n.path.elements().last(), Some(PathEl::ClosePath)));
    }

    #[test]
    fn quantize_rounds_coordinates() {
        let mut p = BezPath::new();
        p.move_to((0.1234, 0.9876));
        p.line_to((1.00004, 2.0));
        let q = quantize(&p, 0.01);
        assert_eq!(q.elements()[0], PathEl::MoveTo(Point::new(0.12, 0.99)));
        assert_eq!(q.elements()[1], PathEl::LineTo(Point::new(1.0, 2.0)));
    }

    #[test]
    fn curves_keep_their_shape() {
        let c = kurbo::Circle::new((5.0, 5.0), 4.0).to_path(0.01);
        let n = normalize(&c, FillRule::NonZero, OuterSign::Negative);
        let a = areas(&n.path);
        assert_eq!(a.len(), 1);
        assert!(a[0] < 0.0);
        assert!((a[0].abs() - std::f64::consts::PI * 16.0).abs() < 0.1);
        assert!(n.path.elements().iter().any(|e| matches!(e, PathEl::CurveTo(..))));
    }
}
