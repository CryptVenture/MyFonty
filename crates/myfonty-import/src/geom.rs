//! Canonical closed-contour representation shared by master compatibility repair, weight
//! synthesis and interpolation (docs/WEIGHTS.md).
//!
//! A [`Contour`] is a closed cycle of segments (lines and cubics; quadratics are promoted to
//! cubics exactly). The closing line (`ClosePath`) is an explicit segment, so "n segments" always
//! means "n nodes" and two contours are *compatible* when their segment kinds agree one by one.
//! [`to_path`] writes the contour back as `MoveTo, segments.., ClosePath`; a final line that
//! returns to the start is implied by `ClosePath` and is not written (so the element structure is a
//! pure function of the segment kinds).

use kurbo::{
    BezPath, CubicBez, Line, ParamCurve, ParamCurveArclen, ParamCurveExtrema, ParamCurveNearest, PathEl, PathSeg,
    Point, QuadBez, Rect,
};

/// One segment; it starts where the previous one ended.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Seg {
    Line(Point),
    /// `(control1, control2, end)`.
    Cubic(Point, Point, Point),
}

impl Seg {
    pub fn end(&self) -> Point {
        match *self {
            Seg::Line(p) | Seg::Cubic(_, _, p) => p,
        }
    }

    pub fn is_line(&self) -> bool {
        matches!(self, Seg::Line(_))
    }

    /// The segment as a cubic starting at `start` (a line becomes a degenerate cubic).
    pub fn to_cubic(&self, start: Point) -> CubicBez {
        match *self {
            Seg::Line(p) => CubicBez::new(start, start.lerp(p, 1.0 / 3.0), start.lerp(p, 2.0 / 3.0), p),
            Seg::Cubic(a, b, p) => CubicBez::new(start, a, b, p),
        }
    }

    fn map(&self, f: &mut impl FnMut(Point) -> Point) -> Seg {
        match *self {
            Seg::Line(p) => Seg::Line(f(p)),
            Seg::Cubic(a, b, p) => Seg::Cubic(f(a), f(b), f(p)),
        }
    }
}

/// A closed contour: `start`, then `segs`; the last segment ends at `start`.
#[derive(Debug, Clone, PartialEq)]
pub struct Contour {
    pub start: Point,
    pub segs: Vec<Seg>,
}

impl Contour {
    pub fn len(&self) -> usize {
        self.segs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.segs.is_empty()
    }

    /// Start point of segment `i` (node `i`).
    pub fn node(&self, i: usize) -> Point {
        if i == 0 { self.start } else { self.segs[(i - 1) % self.segs.len()].end() }
    }

    pub fn nodes(&self) -> Vec<Point> {
        (0..self.segs.len()).map(|i| self.node(i)).collect()
    }

    pub fn cubic(&self, i: usize) -> CubicBez {
        self.segs[i].to_cubic(self.node(i))
    }

    /// Segment `i` as a kurbo segment (lines stay lines).
    pub fn path_seg(&self, i: usize) -> PathSeg {
        let s = self.node(i);
        match self.segs[i] {
            Seg::Line(p) => PathSeg::Line(Line::new(s, p)),
            Seg::Cubic(a, b, p) => PathSeg::Cubic(CubicBez::new(s, a, b, p)),
        }
    }

    pub fn seg_len(&self, i: usize) -> f64 {
        self.path_seg(i).arclen(1e-3)
    }

    /// The segment kinds (`true` = line): the structure two compatible contours share.
    pub fn kinds(&self) -> Vec<bool> {
        self.segs.iter().map(Seg::is_line).collect()
    }

    /// Start the cycle at node `k`.
    pub fn rotated(&self, k: usize) -> Contour {
        let n = self.segs.len();
        if n == 0 || k.is_multiple_of(n) {
            return self.clone();
        }
        let k = k % n;
        let mut segs = Vec::with_capacity(n);
        segs.extend_from_slice(&self.segs[k..]);
        segs.extend_from_slice(&self.segs[..k]);
        Contour { start: self.node(k), segs }
    }

    /// The same contour traversed the other way round (same start point).
    pub fn reversed(&self) -> Contour {
        let n = self.segs.len();
        let mut segs = Vec::with_capacity(n);
        for i in (0..n).rev() {
            let from = self.node(i);
            segs.push(match self.segs[i] {
                Seg::Line(_) => Seg::Line(from),
                Seg::Cubic(a, b, _) => Seg::Cubic(b, a, from),
            });
        }
        Contour { start: self.start, segs }
    }

    /// Flattened polygon (for areas, centroids and hit tests).
    pub fn polygon(&self, tol: f64) -> Vec<Point> {
        let mut out = Vec::with_capacity(self.segs.len() * 4);
        out.push(self.start);
        for i in 0..self.segs.len() {
            match self.path_seg(i) {
                PathSeg::Line(l) => out.push(l.p1),
                PathSeg::Cubic(c) => {
                    let mut pts = Vec::new();
                    kurbo::flatten([PathEl::MoveTo(c.p0), PathEl::CurveTo(c.p1, c.p2, c.p3)], tol, |el| {
                        if let PathEl::LineTo(p) = el {
                            pts.push(p);
                        }
                    });
                    out.extend(pts);
                }
                PathSeg::Quad(_) => unreachable!("contours hold lines and cubics only"),
            }
        }
        if out.len() > 1 && out.first() == out.last() {
            out.pop();
        }
        out
    }

    /// Signed shoelace area (negative = clockwise in y-up space, i.e. an outer contour).
    pub fn area(&self) -> f64 {
        crate::orient::signed_area(&self.polygon(0.25))
    }

    /// Area-weighted centroid and signed area of the flattened polygon.
    pub fn centroid(&self) -> (Point, f64) {
        let poly = self.polygon(0.25);
        let n = poly.len();
        let (mut a2, mut cx, mut cy) = (0.0, 0.0, 0.0);
        for i in 0..n {
            let (p, q) = (poly[i], poly[(i + 1) % n]);
            let cr = p.x * q.y - q.x * p.y;
            a2 += cr;
            cx += (p.x + q.x) * cr;
            cy += (p.y + q.y) * cr;
        }
        if a2.abs() < 1e-9 {
            let bb = self.bbox();
            return (bb.center(), 0.0);
        }
        (Point::new(cx / (3.0 * a2), cy / (3.0 * a2)), a2 * 0.5)
    }

    pub fn bbox(&self) -> Rect {
        let mut r: Option<Rect> = None;
        for i in 0..self.segs.len() {
            let b = self.path_seg(i).bounding_box();
            r = Some(r.map_or(b, |a| a.union(b)));
        }
        r.unwrap_or(Rect::ZERO)
    }

    /// Apply `f` to every point.
    pub fn map_points(&self, mut f: impl FnMut(Point) -> Point) -> Contour {
        Contour { start: f(self.start), segs: self.segs.iter().map(|s| s.map(&mut f)).collect() }
    }

    /// Split segment `i` at parameter `t` into two, returning the new node's index (`i + 1`).
    pub fn split(&mut self, i: usize, t: f64) {
        let new = split_seg(self.node(i), self.segs[i], &[t]);
        self.segs.splice(i..=i, new);
    }

    /// Split several segments at once: `cuts[i]` lists ascending parameters for segment `i`.
    pub fn split_many(&mut self, cuts: &[Vec<f64>]) {
        let mut out = Vec::with_capacity(self.segs.len() + cuts.iter().map(Vec::len).sum::<usize>());
        for i in 0..self.segs.len() {
            let ts = cuts.get(i).map_or(&[][..], Vec::as_slice);
            out.extend(split_seg(self.node(i), self.segs[i], ts));
        }
        self.segs = out;
    }

    /// Replace every line at the indices where `promote[i]` is set by a degenerate cubic.
    pub fn promote(&mut self, promote: &[bool]) -> usize {
        let mut n = 0;
        for i in 0..self.segs.len() {
            if promote.get(i).copied().unwrap_or(false) && self.segs[i].is_line() {
                let c = self.cubic(i);
                self.segs[i] = Seg::Cubic(c.p1, c.p2, c.p3);
                n += 1;
            }
        }
        n
    }
}

/// Split a segment at ascending parameters into consecutive pieces (lines stay lines).
pub fn split_seg(start: Point, seg: Seg, ts: &[f64]) -> Vec<Seg> {
    if ts.is_empty() {
        return vec![seg];
    }
    let mut out = Vec::with_capacity(ts.len() + 1);
    let mut t0 = 0.0;
    let mut bounds: Vec<f64> = ts.to_vec();
    bounds.push(1.0);
    match seg {
        Seg::Line(end) => {
            for t1 in bounds {
                out.push(Seg::Line(if t1 >= 1.0 { end } else { start.lerp(end, t1) }));
            }
        }
        Seg::Cubic(a, b, end) => {
            let c = CubicBez::new(start, a, b, end);
            for t1 in bounds {
                let sub = c.subsegment(t0..t1);
                out.push(Seg::Cubic(sub.p1, sub.p2, if t1 >= 1.0 { end } else { sub.p3 }));
                t0 = t1;
            }
        }
    }
    out
}

/// Parameter on `seg` (starting at `start`) whose arc length from the start is `frac` of the total.
pub fn param_at_fraction(start: Point, seg: Seg, frac: f64) -> f64 {
    let frac = frac.clamp(0.0, 1.0);
    match seg {
        Seg::Line(_) => frac,
        Seg::Cubic(a, b, e) => {
            let c = CubicBez::new(start, a, b, e);
            let len = c.arclen(1e-3);
            if len < 1e-9 { frac } else { c.inv_arclen(len * frac, 1e-4) }
        }
    }
}

/// Arc-length fraction (0..1) of parameter `t` on a segment.
pub fn fraction_at_param(start: Point, seg: Seg, t: f64) -> f64 {
    match seg {
        Seg::Line(_) => t,
        Seg::Cubic(a, b, e) => {
            let c = CubicBez::new(start, a, b, e);
            let len = c.arclen(1e-3);
            if len < 1e-9 { t } else { (c.subsegment(0.0..t).arclen(1e-3) / len).clamp(0.0, 1.0) }
        }
    }
}

/// Nearest parameter of `p` on segment `i` of the contour.
pub fn nearest_param(c: &Contour, i: usize, p: Point) -> (f64, f64) {
    let n = c.path_seg(i).nearest(p, 1e-3);
    (n.t, n.distance_sq.sqrt())
}

/// Split a path into canonical contours. Quadratics are promoted to cubics; an open contour is
/// closed with a line. Contours without any segment are dropped.
pub fn contours_of(path: &BezPath) -> Vec<Contour> {
    let mut out = Vec::new();
    let mut cur: Option<Contour> = None;
    let mut at = Point::ZERO;
    let finish = |cur: &mut Option<Contour>, out: &mut Vec<Contour>, at: Point| {
        if let Some(mut c) = cur.take().filter(|c| !c.segs.is_empty()) {
            if at != c.start {
                c.segs.push(Seg::Line(c.start));
            }
            out.push(c);
        }
    };
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                finish(&mut cur, &mut out, at);
                cur = Some(Contour { start: p, segs: Vec::new() });
                at = p;
            }
            PathEl::LineTo(p) => {
                if let Some(c) = cur.as_mut() {
                    c.segs.push(Seg::Line(p));
                    at = p;
                }
            }
            PathEl::QuadTo(a, b) => {
                if let Some(c) = cur.as_mut() {
                    let q = QuadBez::new(at, a, b).raise();
                    c.segs.push(Seg::Cubic(q.p1, q.p2, b));
                    at = b;
                }
            }
            PathEl::CurveTo(a, b, p) => {
                if let Some(c) = cur.as_mut() {
                    c.segs.push(Seg::Cubic(a, b, p));
                    at = p;
                }
            }
            PathEl::ClosePath => {
                finish(&mut cur, &mut out, at);
            }
        }
    }
    finish(&mut cur, &mut out, at);
    out
}

/// Write contours back as a path (`MoveTo`, segments, `ClosePath`).
pub fn to_path(contours: &[Contour]) -> BezPath {
    let mut p = BezPath::new();
    for c in contours {
        if c.segs.is_empty() {
            continue;
        }
        p.move_to(c.start);
        let last = c.segs.len() - 1;
        for (i, s) in c.segs.iter().enumerate() {
            match *s {
                Seg::Line(q) => {
                    if i != last {
                        p.line_to(q);
                    }
                }
                Seg::Cubic(a, b, q) => p.curve_to(a, b, q),
            }
        }
        p.close_path();
    }
    p
}

/// `true` when both contour lists have the same number of contours and the same segment kinds.
pub fn same_structure(a: &[Contour], b: &[Contour]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.kinds() == y.kinds())
}

/// Map `p` from `from`'s bounding box into `to`'s (degenerate axes translate only).
pub fn box_map(from: Rect, to: Rect) -> impl Fn(Point) -> Point {
    let sx = if from.width() > 1e-9 { to.width() / from.width() } else { 1.0 };
    let sy = if from.height() > 1e-9 { to.height() / from.height() } else { 1.0 };
    move |p: Point| Point::new(to.x0 + (p.x - from.x0) * sx, to.y0 + (p.y - from.y0) * sy)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect_path() -> BezPath {
        let mut p = BezPath::new();
        p.move_to((0.0, 0.0));
        p.line_to((0.0, 10.0));
        p.line_to((20.0, 10.0));
        p.line_to((20.0, 0.0));
        p.close_path();
        p
    }

    #[test]
    fn roundtrip_keeps_the_path() {
        let c = contours_of(&rect_path());
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].len(), 4, "closing line is explicit");
        assert_eq!(to_path(&c), rect_path());
    }

    #[test]
    fn reverse_rotate_and_split_keep_the_shape() {
        let c = contours_of(&rect_path()).remove(0);
        assert!((c.area() + c.reversed().area()).abs() < 1e-9);
        let r = c.rotated(2);
        assert_eq!(r.start, Point::new(20.0, 10.0));
        assert!((r.area() - c.area()).abs() < 1e-9);
        let mut s = c.clone();
        s.split(1, 0.5);
        assert_eq!(s.len(), 5);
        assert!((s.area() - c.area()).abs() < 1e-9);
    }

    #[test]
    fn quads_become_cubics_exactly() {
        let mut p = BezPath::new();
        p.move_to((0.0, 0.0));
        p.quad_to((5.0, 10.0), (10.0, 0.0));
        p.close_path();
        let c = contours_of(&p);
        assert!(matches!(c[0].segs[0], Seg::Cubic(..)));
        let mid = c[0].cubic(0).eval(0.5);
        assert!((mid.x - 5.0).abs() < 1e-9 && (mid.y - 5.0).abs() < 1e-9);
    }

    #[test]
    fn fractions_roundtrip() {
        let c = Contour {
            start: Point::new(0.0, 0.0),
            segs: vec![
                Seg::Cubic(Point::new(0.0, 10.0), Point::new(10.0, 10.0), Point::new(10.0, 0.0)),
                Seg::Line(Point::new(0.0, 0.0)),
            ],
        };
        let t = param_at_fraction(c.node(0), c.segs[0], 0.3);
        let f = fraction_at_param(c.node(0), c.segs[0], t);
        assert!((f - 0.3).abs() < 1e-3);
    }
}
