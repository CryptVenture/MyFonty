//! Weight synthesis: grow or thin the base outlines with the point structure preserved
//! (docs/WEIGHTS.md, "Synthesis").
//!
//! The base outline is offset point by point along its normals. On-curve nodes move along the
//! angle bisector by `g / cos(theta / 2)` (miter, clamped by `miter_limit`); the two handles of a
//! cubic move to the intersections of the offset control-polygon edges (Tiller-Hanson), which keeps
//! handle directions, so smooth joins stay smooth. Anisotropy (horizontals grow less than verticals)
//! is obtained by offsetting in a vertically stretched space, which is exact for every stroke
//! direction. Growth is limited per node by the local stroke thickness (thinning) and the local gap
//! (thickening), smoothed along the contour, and finally verified against new self-crossings.
//!
//! Everything here is a pure function of its inputs (deterministic, no I/O).

use kurbo::{Point, Vec2};
use myfonty_model::{CornerStyle, Font};

#[cfg(test)]
use crate::geom;
use crate::geom::{Contour, Seg};

/// Tolerances of the heuristics (documented in docs/WEIGHTS.md).
const THIN_FRACTION: f64 = 0.52;
/// Thinnest stroke a thinned weight may produce (em).
const MIN_STROKE_EM: f64 = 0.010;
const MIN_GAP_FRACTION: f64 = 0.22;
const MIN_GAP_EM: f64 = 0.025;
const SMOOTH_STEP: f64 = 0.5;
/// Largest tilt (tangent) a straight edge may gain from unequal growth at its ends, and the
/// smallest factor step allowed along a line.
const LINE_TILT: f64 = 0.009;
const MIN_LINE_STEP: f64 = 0.03;
const CORNER_MIN_TURN: f64 = 25.0_f64 * std::f64::consts::PI / 180.0;
const MAX_COLLISION_PASSES: usize = 6;
/// Rays start this far off the outline. The outline used for ray casting is flattened four times
/// finer than that (`RAY_FLATNESS`), otherwise the chord of a curved segment lies on the wrong side
/// of the start point and every node on a curve sees a phantom wall at distance zero.
const RAY_START: f64 = 0.2;
const RAY_FLATNESS: f64 = 0.04;
const MAX_COLLISION_EDGES: usize = 4000;

/// Reference heights of the font (font units).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Levels {
    pub upem: f64,
    pub cap: f64,
    pub xh: f64,
    pub asc: f64,
    pub desc: f64,
    pub overshoot: f64,
}

/// How one master is grown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GrowParams {
    /// Growth per side for vertical strokes (negative = thinner), font units.
    pub growth: f64,
    /// Contrast 0..1: horizontals grow `1 - contrast` times as much as verticals.
    pub contrast: f64,
    pub corners: CornerStyle,
    pub miter_limit: f64,
    pub keep_heights: bool,
}

/// Result for one glyph.
#[derive(Debug, Clone)]
pub struct Grown {
    pub contours: Vec<Contour>,
    /// Growth had to be reduced somewhere (counters / thin strokes / new crossings).
    pub clamped: bool,
    /// Length-weighted share of the requested growth that was applied (1 = all of it, 0 = the glyph
    /// had to be held at its base outline). The planner uses it to judge which weights a design can reach.
    pub coverage: f64,
    /// The grown outline failed the sanity check (non-finite, a flipped contour, an absurd size) and
    /// the base outline is returned unchanged instead.
    pub held: bool,
}

/// Is the grown glyph still the same glyph? Every point finite, every contour keeps its winding,
/// its area stays within sane bounds (a counter may shrink a lot, never vanish or flip) and the
/// ink box moved by no more than the miter reach of the growth.
fn plausible(base: &[Contour], out: &[Contour], growth: f64, miter_limit: f64) -> bool {
    if base.len() != out.len() {
        return false;
    }
    let finite = |c: &Contour| {
        c.start.x.is_finite() && c.start.y.is_finite() && c.nodes().iter().all(|p| p.x.is_finite() && p.y.is_finite())
    };
    if !out.iter().all(finite) {
        return false;
    }
    // A miter may reach `miter_limit` times the growth.
    let slack = (miter_limit.max(1.0) + 1.0) * growth.abs() + 2.0;
    for (b, o) in base.iter().zip(out) {
        let (ab, ao) = (b.area(), o.area());
        if ab.abs() > 1e-6 {
            if ab.signum() != ao.signum() {
                return false;
            }
            let r = ao / ab;
            if !(0.02..=16.0).contains(&r) {
                return false;
            }
        }
        let (bb, ob) = (b.bbox(), o.bbox());
        if ob.x0 < bb.x0 - slack || ob.y0 < bb.y0 - slack || ob.x1 > bb.x1 + slack || ob.y1 > bb.y1 + slack {
            return false;
        }
    }
    true
}

// ---------------------------------------------------------------------------------------------
// Calibration lives in `weightcal.rs`; the levels and growth rule stay here
// ---------------------------------------------------------------------------------------------

pub use crate::weightcal::{WeightMeasure, measure_weight, stem_multiplier, weight_for_multiplier};
use crate::weightcal::{bounds, glyph_polys_of};

fn glyph_polys(font: &Font, c: char) -> Option<Vec<Vec<Point>>> {
    let g = font.glyphs.iter().find(|g| g.codepoints.contains(&c))?;
    let p = glyph_polys_of(g);
    (!p.is_empty()).then_some(p)
}

/// Measure the vertical reference levels of the base master.
pub fn measure_levels(font: &Font) -> Levels {
    let upem = f64::from(font.metrics.units_per_em);
    let cap = f64::from(font.metrics.cap_height).max(1.0);
    let xh = f64::from(font.metrics.x_height).max(1.0);
    let top = |c: char| glyph_polys(font, c).map(|p| bounds(&p));
    let asc = top('l').map_or(1.06 * cap, |b| b.y1).max(cap.max(xh));
    let desc = top('p').map_or(0.25 * cap, |b| (-b.y0).max(0.0));
    let overshoot = top('O').map_or(0.0, |b| ((b.y1 - cap).max(0.0)).max((-b.y0).max(0.0)));
    Levels { upem, cap, xh, asc, desc, overshoot }
}

/// Growth per side (font units) for target weight `w` given the base weight and measured stem.
/// `strength` scales it; `grow_override` replaces the whole computation.
pub fn growth_for(base_weight: f64, w: f64, stem: f64, strength: f64, grow_override: Option<f64>, upem: f64) -> f64 {
    if let Some(g) = grow_override {
        return g;
    }
    let ratio = stem_multiplier(w) / stem_multiplier(base_weight);
    let target = (stem * ratio).clamp(0.15 * stem, 4.0 * stem);
    (0.5 * (target - stem) * strength).clamp(-0.45 * stem, 0.2 * upem)
}

// ---------------------------------------------------------------------------------------------
// Corner nodes for Round / Bevel
// ---------------------------------------------------------------------------------------------

fn zero_seg(c: &Contour, i: usize) -> bool {
    let s = c.node(i);
    match c.segs[i] {
        Seg::Line(p) => s.distance(p) < 1e-9,
        Seg::Cubic(a, b, p) => s.distance(p) < 1e-9 && s.distance(a) < 1e-9 && s.distance(b) < 1e-9,
    }
}

fn seg_dirs(c: &Contour, i: usize) -> (Option<Vec2>, Option<Vec2>) {
    let s = c.node(i);
    let unit = |v: Vec2| (v.hypot() > 1e-9).then(|| v / v.hypot());
    match c.segs[i] {
        Seg::Line(p) => {
            let d = unit(p - s);
            (d, d)
        }
        Seg::Cubic(a, b, p) => {
            (unit(a - s).or(unit(b - s)).or(unit(p - s)), unit(p - b).or(unit(p - a)).or(unit(p - s)))
        }
    }
}

/// Direction arriving at node `i` (skipping zero-length segments) and leaving it.
fn node_dirs(c: &Contour, i: usize) -> (Option<Vec2>, Option<Vec2>) {
    let n = c.len();
    let mut din = None;
    for k in 1..=n {
        let s = (i + n - k) % n;
        if let (_, Some(d)) = seg_dirs(c, s) {
            din = Some(d);
            break;
        }
    }
    let mut dout = None;
    for k in 0..n {
        let s = (i + k) % n;
        if let (Some(d), _) = seg_dirs(c, s) {
            dout = Some(d);
            break;
        }
    }
    (din, dout)
}

/// Node indices of `c` that are convex (ink on the right) sharp corners without a zero-length
/// neighbour segment.
pub fn corner_nodes(c: &Contour) -> Vec<usize> {
    let n = c.len();
    let mut out = Vec::new();
    for i in 0..n {
        if zero_seg(c, i) || zero_seg(c, (i + n - 1) % n) {
            continue;
        }
        let (Some(din), Some(dout)) = node_dirs(c, i) else { continue };
        let cross = din.x * dout.y - din.y * dout.x;
        let turn = din.cross(dout).atan2(din.dot(dout)).abs();
        if cross < 0.0 && turn > CORNER_MIN_TURN {
            out.push(i);
        }
    }
    out
}

/// Insert a zero-length segment (`Line` for bevel, degenerate `Cubic` for round) at the given nodes
/// (indices of the *original* contour). The shape is unchanged.
pub fn insert_corner_segments(c: &mut Contour, nodes: &[usize], style: CornerStyle) {
    let mut segs = Vec::with_capacity(c.len() + nodes.len());
    for i in 0..c.len() {
        if nodes.contains(&i) {
            let p = c.node(i);
            segs.push(match style {
                CornerStyle::Round => Seg::Cubic(p, p, p),
                _ => Seg::Line(p),
            });
        }
        segs.push(c.segs[i]);
    }
    // Inserting before seg `i` keeps node `i` as the start of the new zero-length segment, so the
    // incoming segment is unchanged and `c.start` (node 0) stays valid.
    c.segs = segs;
}

// ---------------------------------------------------------------------------------------------
// Growth
// ---------------------------------------------------------------------------------------------

fn left(d: Vec2) -> Vec2 {
    Vec2::new(-d.y, d.x)
}

/// Offset vector of a node with arriving / leaving unit directions for growth `g` (miter with limit).
fn miter(din: Vec2, dout: Vec2, g: f64, limit: f64) -> Vec2 {
    let (n0, n1) = (left(din), left(dout));
    let b = n0 + n1;
    let bl = b.hypot();
    if bl < 1e-6 {
        return n0 * g;
    }
    let bh = b / bl;
    let cos_half = n0.dot(bh).max(1e-6);
    bh * (g * (1.0 / cos_half).min(limit.max(1.0)))
}

/// Edge list (flattened outline) used for ray casting and crossing tests.
struct Flat {
    edges: Vec<(Point, Point)>,
    /// `(contour, segment)` that produced each edge.
    owner: Vec<(usize, usize)>,
    /// Index of the previous / next edge of the same contour (cyclic), for adjacency tests.
    contour_of_edge: Vec<usize>,
    first: Vec<usize>,
    count: Vec<usize>,
}

fn flatten_all(cs: &[Contour], tol: f64) -> Flat {
    let mut edges = Vec::new();
    let mut owner = Vec::new();
    let mut contour_of_edge = Vec::new();
    let mut first = Vec::new();
    let mut count = Vec::new();
    for (ci, c) in cs.iter().enumerate() {
        first.push(edges.len());
        let before = edges.len();
        for i in 0..c.len() {
            let mut pts: Vec<Point> = vec![c.node(i)];
            match c.path_seg(i) {
                kurbo::PathSeg::Line(l) => pts.push(l.p1),
                kurbo::PathSeg::Cubic(cb) => {
                    kurbo::flatten(
                        [kurbo::PathEl::MoveTo(cb.p0), kurbo::PathEl::CurveTo(cb.p1, cb.p2, cb.p3)],
                        tol,
                        |el| {
                            if let kurbo::PathEl::LineTo(p) = el {
                                pts.push(p);
                            }
                        },
                    );
                }
                kurbo::PathSeg::Quad(_) => {}
            }
            for w in pts.windows(2) {
                if w[0].distance(w[1]) > 1e-9 {
                    edges.push((w[0], w[1]));
                    owner.push((ci, i));
                    contour_of_edge.push(ci);
                }
            }
        }
        count.push(edges.len() - before);
    }
    Flat { edges, owner, contour_of_edge, first, count }
}

fn ray_hit(origin: Point, dir: Vec2, edges: &[(Point, Point)], max_t: f64) -> Option<f64> {
    let mut best: Option<f64> = None;
    for &(a, b) in edges {
        let e = b - a;
        let den = dir.cross(e);
        if den.abs() < 1e-12 {
            continue;
        }
        let ao = a - origin;
        let t = ao.cross(e) / den;
        let u = ao.cross(dir) / den;
        if t > 1e-3 && t <= max_t && (-1e-9..=1.0 + 1e-9).contains(&u) && best.is_none_or(|bt| t < bt) {
            best = Some(t);
        }
    }
    best
}

fn proper_cross(p: Point, q: Point, r: Point, s: Point) -> bool {
    let side = |a: Point, b: Point, c: Point| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let (d1, d2) = (side(p, q, r), side(p, q, s));
    let (d3, d4) = (side(r, s, p), side(r, s, q));
    d1 * d2 < -1e-9 && d3 * d4 < -1e-9
}

/// Pairs of segments `((c1, s1), (c2, s2))` (ordered) whose flattened edges properly cross.
fn crossings(flat: &Flat) -> Vec<((usize, usize), (usize, usize))> {
    let n = flat.edges.len();
    let mut out: Vec<((usize, usize), (usize, usize))> = Vec::new();
    if n > MAX_COLLISION_EDGES {
        return out;
    }
    let bbs: Vec<(f64, f64, f64, f64)> =
        flat.edges.iter().map(|(a, b)| (a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y))).collect();
    for i in 0..n {
        for j in (i + 1)..n {
            let (a, b) = (bbs[i], bbs[j]);
            if a.2 < b.0 || b.2 < a.0 || a.3 < b.1 || b.3 < a.1 {
                continue;
            }
            // Consecutive edges of one contour only touch at their shared vertex.
            if flat.contour_of_edge[i] == flat.contour_of_edge[j] {
                let c = flat.contour_of_edge[i];
                let (li, lj) = (i - flat.first[c], j - flat.first[c]);
                let m = flat.count[c];
                if lj - li == 1 || (li == 0 && lj == m - 1) {
                    continue;
                }
            }
            if proper_cross(flat.edges[i].0, flat.edges[i].1, flat.edges[j].0, flat.edges[j].1) {
                let (oi, oj) = (flat.owner[i], flat.owner[j]);
                let key = if oi <= oj { (oi, oj) } else { (oj, oi) };
                if !out.contains(&key) {
                    out.push(key);
                }
            }
        }
    }
    out
}

/// One contour in the stretched working space with its per-node data.
struct Work<'a> {
    c: &'a Contour,
    /// Arriving / leaving unit directions per node.
    din: Vec<Vec2>,
    dout: Vec<Vec2>,
}

fn prepare(c: &Contour) -> Work<'_> {
    let n = c.len();
    let mut din = Vec::with_capacity(n);
    let mut dout = Vec::with_capacity(n);
    for i in 0..n {
        let (a, b) = node_dirs(c, i);
        let (a, b) = match (a, b) {
            (Some(a), Some(b)) => (a, b),
            (Some(a), None) | (None, Some(a)) => (a, a),
            _ => (Vec2::new(1.0, 0.0), Vec2::new(1.0, 0.0)),
        };
        // A zero-length neighbour segment makes the node one end of a corner pair: it only has the
        // direction of its real neighbour.
        let (a, b) = if zero_seg(c, i) {
            (a, a)
        } else if zero_seg(c, (i + n - 1) % n) {
            (b, b)
        } else {
            (a, b)
        };
        din.push(a);
        dout.push(b);
    }
    Work { c, din, dout }
}

/// Build the grown contour for per-node growth values `g`.
fn offset_contour(w: &Work<'_>, g: &[f64], p: &GrowParams) -> Contour {
    let c = w.c;
    let n = c.len();
    let mut np: Vec<Point> = (0..n).map(|i| c.node(i)).collect();
    let mut done = vec![false; n];
    // Zero-length corner pairs first.
    let mut pair_seg: Vec<Option<Seg>> = vec![None; n];
    for i in 0..n {
        if !zero_seg(c, i) {
            continue;
        }
        let j = (i + 1) % n;
        let pt = c.node(i);
        // Both nodes of a corner pair share one growth value (equalised by the caller).
        let gi = if g[i].abs() <= g[j].abs() { g[i] } else { g[j] };
        let (ta, tb) = (w.din[i], w.dout[j]);
        let cross = ta.x * tb.y - ta.y * tb.x;
        let turn = ta.cross(tb).atan2(ta.dot(tb)).abs();
        let open = gi > 1e-9 && cross < 0.0 && turn > 1e-3 && p.corners != CornerStyle::Miter;
        if open {
            let a = pt + left(ta) * gi;
            let b = pt + left(tb) * gi;
            np[i] = a;
            np[j] = b;
            pair_seg[i] = Some(match p.corners {
                CornerStyle::Round => {
                    let h = 4.0 / 3.0 * (turn / 4.0).tan() * gi;
                    Seg::Cubic(a + ta * h, b - tb * h, b)
                }
                _ => Seg::Line(b),
            });
        } else {
            let m = pt + miter(ta, tb, gi, p.miter_limit);
            np[i] = m;
            np[j] = m;
            pair_seg[i] = Some(match c.segs[i] {
                Seg::Cubic(..) => Seg::Cubic(m, m, m),
                Seg::Line(_) => Seg::Line(m),
            });
        }
        done[i] = true;
        done[j] = true;
    }
    for i in 0..n {
        if !done[i] {
            np[i] = c.node(i) + miter(w.din[i], w.dout[i], g[i], p.miter_limit);
        }
    }
    let mut segs = Vec::with_capacity(n);
    for i in 0..n {
        let j = (i + 1) % n;
        if let Some(s) = pair_seg[i] {
            segs.push(match s {
                Seg::Line(_) => Seg::Line(np[j]),
                Seg::Cubic(a, b, _) => Seg::Cubic(a, b, np[j]),
            });
            continue;
        }
        segs.push(match c.segs[i] {
            Seg::Line(_) => Seg::Line(np[j]),
            Seg::Cubic(c1, c2, p3) => {
                let p0 = c.node(i);
                let (h1, h2) = offset_handles(p0, c1, c2, p3, np[i], np[j], g[i], g[j]);
                Seg::Cubic(h1, h2, np[j])
            }
        });
    }
    // Node 0 is the contour start; the last segment ends there.
    Contour { start: np[0], segs }
}

/// New handles for a cubic whose end points moved to `q0` / `q3` (Tiller-Hanson).
#[allow(clippy::too_many_arguments)]
fn offset_handles(
    p0: Point,
    c1: Point,
    c2: Point,
    p3: Point,
    q0: Point,
    q3: Point,
    g0: f64,
    g3: f64,
) -> (Point, Point) {
    let (e0, e1, e2) = (c1 - p0, c2 - c1, p3 - c2);
    let tiny = 1e-6;
    let chord = p3 - p0;
    let fallback_scale = {
        let l = chord.hypot();
        if l > 1e-9 { ((q3 - q0).hypot() / l).clamp(0.3, 3.0) } else { 1.0 }
    };
    let unit = |v: Vec2| (v.hypot() > tiny).then(|| v / v.hypot());
    let gm = 0.5 * (g0 + g3);
    let n1 = unit(e1).or(unit(e0)).or(unit(e2)).map(left);
    let h1 = if e0.hypot() <= tiny {
        q0
    } else {
        let mut res = None;
        if let (Some(d1), Some(n1)) = (unit(e1), n1) {
            let q = c1 + n1 * gm;
            let den = e0.cross(d1);
            if den.abs() > 1e-6 * e0.hypot() {
                let u = (q - q0).cross(d1) / den;
                let cand = q0 + e0 * u;
                let hv = cand - q0;
                if hv.dot(e0) > 0.05 * hv.hypot() * e0.hypot() && hv.hypot() < 4.0 * e0.hypot() + 4.0 * g0.abs() {
                    res = Some(cand);
                }
            }
        }
        res.unwrap_or_else(|| q0 + e0 * fallback_scale)
    };
    let h2 = if e2.hypot() <= tiny {
        q3
    } else {
        let mut res = None;
        if let (Some(d1), Some(n1)) = (unit(e1), n1) {
            let q = c1 + n1 * gm;
            let den = e2.cross(d1);
            if den.abs() > 1e-6 * e2.hypot() {
                let w = (q - q3).cross(d1) / den;
                let cand = q3 + e2 * w;
                let hv = q3 - cand;
                if hv.dot(e2) > 0.05 * hv.hypot() * e2.hypot() && hv.hypot() < 4.0 * e2.hypot() + 4.0 * g3.abs() {
                    res = Some(cand);
                }
            }
        }
        res.unwrap_or_else(|| q3 - e2 * fallback_scale)
    };
    (h1, h2)
}

/// Piecewise-linear y map through `knots = [(grown_y, base_y)]` (sorted, monotone).
fn y_map(knots: &[(f64, f64)], y: f64) -> f64 {
    let Some(&(g0, b0)) = knots.first() else { return y };
    if y <= g0 {
        return y + (b0 - g0);
    }
    for w in knots.windows(2) {
        let ((ga, ba), (gb, bb)) = (w[0], w[1]);
        if y <= gb {
            return if gb - ga > 1e-9 { ba + (y - ga) / (gb - ga) * (bb - ba) } else { ba };
        }
    }
    let (gl, bl) = knots[knots.len() - 1];
    y + (bl - gl)
}

/// Largest growth the geometry allows at every node of every contour (stretched space):
/// `(thickening, thinning)` as positive magnitudes, `INFINITY` when nothing limits it. Thickening
/// is limited by the gap in front of the node (a counter must stay open), thinning by the stroke
/// thickness behind it. Mid-segment samples limit both end nodes; the two nodes of a corner pair
/// share one value.
fn node_limits(work: &[Work<'_>], flat: &Flat, lv: &Levels, s: f64) -> Vec<Vec<(f64, f64)>> {
    let min_gap_abs = MIN_GAP_EM * lv.upem;
    // The stretched space is `1/s` times taller than the glyph: look that much further.
    let reach = 2.0 * lv.upem / s.max(0.05);
    let limit_at = |pt: Point, dir_out: Vec2| -> (f64, f64) {
        // dir_out: outward unit direction (towards empty space).
        let real = Vec2::new(dir_out.x, dir_out.y * s).hypot().max(1e-3);
        let pos = match ray_hit(pt + dir_out * RAY_START, dir_out, &flat.edges, reach) {
            Some(gap) => {
                let gap = gap + RAY_START;
                // The smallest opening is measured in real (unstretched) units.
                let keep = (MIN_GAP_FRACTION * gap).max(min_gap_abs / real);
                ((gap - keep) * 0.5).max(0.0)
            }
            None => f64::INFINITY,
        };
        let neg = match ray_hit(pt - dir_out * RAY_START, -dir_out, &flat.edges, reach) {
            Some(t) => {
                // Keep at least THIN_FRACTION of the local thickness's complement, and never thin
                // a stroke below the hairline floor.
                let t = t + RAY_START;
                (THIN_FRACTION * t * 0.5).min(((t - MIN_STROKE_EM * lv.upem) * 0.5).max(0.0))
            }
            None => f64::INFINITY,
        };
        (pos, neg)
    };
    let min2 = |a: (f64, f64), b: (f64, f64)| (a.0.min(b.0), a.1.min(b.1));
    work.iter()
        .map(|w| {
            let c = w.c;
            let n = c.len();
            let mut f = vec![(f64::INFINITY, f64::INFINITY); n];
            for (i, fi) in f.iter_mut().enumerate() {
                let b = left(w.din[i]) + left(w.dout[i]);
                let dir = if b.hypot() > 1e-6 { b / b.hypot() } else { left(w.dout[i]) };
                *fi = min2(*fi, limit_at(c.node(i), dir));
            }
            for i in 0..n {
                if zero_seg(c, i) {
                    continue;
                }
                let seg = c.path_seg(i);
                let mid = kurbo::ParamCurve::eval(&seg, 0.5);
                let a = kurbo::ParamCurve::eval(&seg, 0.49);
                let b = kurbo::ParamCurve::eval(&seg, 0.51);
                let d = b - a;
                if d.hypot() < 1e-9 {
                    continue;
                }
                let m = limit_at(mid, left(d / d.hypot()));
                let j = (i + 1) % n;
                f[i] = min2(f[i], m);
                f[j] = min2(f[j], m);
            }
            for i in 0..n {
                if zero_seg(c, i) {
                    let j = (i + 1) % n;
                    let m = min2(f[i], f[j]);
                    f[i] = m;
                    f[j] = m;
                }
            }
            f
        })
        .collect()
}

/// The most one glyph can be thickened and thinned (growth per side for vertical strokes, font
/// units) before a counter closes or a stroke breaks, as `grow_glyph` would clamp it. Used to find
/// the weights a design can reach (docs/WEIGHTS.md, "Achievable range").
pub fn glyph_limits(base: &[Contour], contrast: f64, lv: &Levels) -> (f64, f64) {
    let lims = node_limit_table(base, contrast, lv);
    lims.iter().flatten().fold((f64::INFINITY, f64::INFINITY), |a, &(p, n)| (a.0.min(p), a.1.min(n)))
}

/// Per node `(max thickening, max thinning)` of every contour (see `glyph_limits`).
pub fn node_limit_table(base: &[Contour], contrast: f64, lv: &Levels) -> Vec<Vec<(f64, f64)>> {
    if base.is_empty() {
        return Vec::new();
    }
    let s = (1.0 - contrast).clamp(0.0, 1.0).max(0.02);
    let tc: Vec<Contour> = base.iter().map(|c| c.map_points(|pt| Point::new(pt.x, pt.y / s))).collect();
    let work: Vec<Work<'_>> = tc.iter().map(prepare).collect();
    let flat = flatten_all(&tc, RAY_FLATNESS);
    node_limits(&work, &flat, lv, s)
}

/// Grow (or thin) all contours of one glyph. The result has exactly the structure of the input.
pub fn grow_glyph(base: &[Contour], p: &GrowParams, lv: &Levels) -> Grown {
    if base.is_empty() || p.growth.abs() < 1e-9 {
        return Grown { contours: base.to_vec(), clamped: false, coverage: 1.0, held: false };
    }
    // Stretched space: y / s, so that an isotropic offset becomes anisotropic when mapped back.
    let kh = (1.0 - p.contrast).clamp(0.0, 1.0);
    let s = kh.max(0.02);
    let to_t = |pt: Point| Point::new(pt.x, pt.y / s);
    let from_t = |pt: Point| Point::new(pt.x, pt.y * s);
    let tc: Vec<Contour> = base.iter().map(|c| c.map_points(to_t)).collect();
    let work: Vec<Work<'_>> = tc.iter().map(prepare).collect();
    let flat = flatten_all(&tc, 0.4);
    let fine = flatten_all(&tc, RAY_FLATNESS);

    // Growth factors per node in 0..=1 (1 = full growth).
    let mut clamped = false;
    let g_full = p.growth;
    let lims = node_limits(&work, &fine, lv, s);
    let mut factor: Vec<Vec<f64>> = lims
        .iter()
        .map(|l| {
            l.iter()
                .map(|&(pos, neg)| {
                    let lim = if g_full < 0.0 { neg } else { pos };
                    (lim / g_full.abs()).min(1.0)
                })
                .collect()
        })
        .collect();
    // How fast the factor may change from one node to the next. Along a straight edge the two ends
    // must stay nearly equal or the edge would turn (a leg of `R` or `k` tilting); curves may blend
    // quickly.
    let steps: Vec<Vec<f64>> = tc
        .iter()
        .map(|c| {
            (0..c.len())
                .map(|i| match c.segs[i] {
                    Seg::Line(_) => (LINE_TILT * c.seg_len(i) / g_full.abs()).clamp(MIN_LINE_STEP, SMOOTH_STEP),
                    Seg::Cubic(..) => SMOOTH_STEP,
                })
                .collect()
        })
        .collect();
    let smooth_all = |factor: &mut Vec<Vec<f64>>| {
        for (f, st) in factor.iter_mut().zip(&steps) {
            let n = f.len();
            for _ in 0..3 {
                for i in 0..2 * n {
                    let (a, b) = (i % n, (i + 1) % n);
                    let step = st[a];
                    if f[a] > f[b] + step {
                        f[a] = f[b] + step;
                    }
                    if f[b] > f[a] + step {
                        f[b] = f[a] + step;
                    }
                }
            }
        }
    };
    smooth_all(&mut factor);
    clamped |= factor.iter().flatten().any(|f| *f < 0.999);

    let build = |factor: &[Vec<f64>]| -> Vec<Contour> {
        work.iter()
            .zip(factor)
            .map(|(w, f)| {
                let g: Vec<f64> = f.iter().map(|k| k * g_full).collect();
                offset_contour(w, &g, p)
            })
            .collect()
    };
    let base_cross = crossings(&flat);
    let mut grown = build(&factor);
    for pass in 0..MAX_COLLISION_PASSES {
        let gflat = flatten_all(&grown, 0.4);
        let new: Vec<_> = crossings(&gflat).into_iter().filter(|k| !base_cross.contains(k)).collect();
        if new.is_empty() {
            break;
        }
        clamped = true;
        for ((c1, s1), (c2, s2)) in new {
            for (ci, si) in [(c1, s1), (c2, s2)] {
                let n = tc[ci].len();
                for node in [(si + n - 1) % n, si, (si + 1) % n] {
                    factor[ci][node] *= if pass + 1 == MAX_COLLISION_PASSES { 0.0 } else { 0.5 };
                }
            }
        }
        smooth_all(&mut factor);
        grown = build(&factor);
    }

    let mut out: Vec<Contour> = grown.iter().map(|c| c.map_points(from_t)).collect();

    if p.keep_heights {
        let tol = 0.008 * lv.upem + 1.0;
        let top_levels = [lv.xh, lv.cap, lv.asc];
        let in_top = |y: f64| top_levels.iter().any(|l| y >= l - tol && y <= l + lv.overshoot + tol);
        let in_bottom = |y: f64| {
            (y >= -lv.overshoot - tol && y <= tol)
                || (lv.desc > 1.0 && y >= -lv.desc - lv.overshoot - tol && y <= -lv.desc + tol)
        };
        let mut knots: Vec<(f64, f64)> = Vec::new();
        for (bc, gc) in base.iter().zip(&out) {
            let n = bc.len();
            for i in 0..n {
                let (Some(din), Some(dout)) = node_dirs(bc, i) else { continue };
                // Corner pairs: each node only sits on its own edge.
                let dirs: Vec<Vec2> = if zero_seg(bc, i) {
                    vec![din]
                } else if zero_seg(bc, (i + n - 1) % n) {
                    vec![dout]
                } else {
                    vec![din, dout]
                };
                let by = bc.node(i).y;
                // An extreme of the outline: an edge at the node is horizontal and faces up (a top)
                // or down (a bottom).
                let facing = |d: Vec2| (d.y.abs() < 0.2).then(|| left(d).y);
                let is_anchor = dirs
                    .into_iter()
                    .filter_map(facing)
                    .any(|ny| (ny > 0.7 && in_top(by)) || (ny < -0.7 && in_bottom(by)));
                if is_anchor {
                    knots.push((gc.node(i).y, by));
                }
            }
        }
        if !knots.is_empty() {
            knots.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
            // Keep the map monotone: drop knots whose base y goes backwards.
            let mut mono: Vec<(f64, f64)> = Vec::with_capacity(knots.len());
            for k in knots {
                match mono.last() {
                    Some(l) if k.1 < l.1 => {}
                    Some(l) if (k.0 - l.0).abs() < 1e-9 => {}
                    _ => mono.push(k),
                }
            }
            out = out.iter().map(|c| c.map_points(|pt| Point::new(pt.x, y_map(&mono, pt.y)))).collect();
        }
    }
    // Output grid: 0.01 units, like placement.
    let q = |v: f64| (v * 100.0).round() / 100.0;
    let out: Vec<Contour> = out.iter().map(|c| c.map_points(|pt| Point::new(q(pt.x), q(pt.y)))).collect();
    if !plausible(base, &out, p.growth, p.miter_limit) {
        return Grown { contours: base.to_vec(), clamped: true, coverage: 0.0, held: true };
    }
    let coverage = {
        let (mut num, mut den) = (0.0, 0.0);
        for (c, f) in tc.iter().zip(&factor) {
            let n = c.len();
            for (i, fi) in f.iter().enumerate() {
                let w = 0.5 * (c.seg_len(i) + c.seg_len((i + n - 1) % n));
                num += w * fi;
                den += w;
            }
        }
        if den > 1e-9 { (num / den).clamp(0.0, 1.0) } else { 1.0 }
    };
    Grown { contours: out, clamped, coverage, held: false }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::BezPath;

    fn lv() -> Levels {
        Levels { upem: 1000.0, cap: 700.0, xh: 500.0, asc: 740.0, desc: 200.0, overshoot: 10.0 }
    }

    fn params(g: f64) -> GrowParams {
        GrowParams { growth: g, contrast: 0.0, corners: CornerStyle::Miter, miter_limit: 4.0, keep_heights: false }
    }

    /// Clockwise rectangle (outer) in y-up space.
    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Contour {
        let mut p = BezPath::new();
        p.move_to((x0, y0));
        p.line_to((x0, y1));
        p.line_to((x1, y1));
        p.line_to((x1, y0));
        p.close_path();
        geom::contours_of(&p).remove(0)
    }

    fn bb(cs: &[Contour]) -> kurbo::Rect {
        cs.iter().map(Contour::bbox).reduce(|a, b| a.union(b)).unwrap()
    }

    #[test]
    fn stem_curve_is_monotone_and_anchored() {
        assert!((stem_multiplier(400.0) - 1.0).abs() < 1e-12);
        let mut last = 0.0;
        for w in (1..=1000).step_by(7) {
            let m = stem_multiplier(w as f64);
            assert!(m > last, "w={w}");
            last = m;
        }
        assert!(stem_multiplier(700.0) > 1.4 && stem_multiplier(700.0) < 1.9);
        assert!(stem_multiplier(300.0) > 0.6 && stem_multiplier(300.0) < 0.85);
    }

    #[test]
    fn growth_for_follows_weights() {
        let g700 = growth_for(400.0, 700.0, 80.0, 1.0, None, 1000.0);
        // STEM_CURVE: 700 is 1.65x the Regular stem (was 1.62x before the recalibration).
        assert!((g700 - 0.5 * 80.0 * 0.65).abs() < 1e-9);
        let g300 = growth_for(400.0, 300.0, 80.0, 1.0, None, 1000.0);
        assert!((g300 + 0.5 * 80.0 * 0.28).abs() < 1e-9);
        assert_eq!(growth_for(400.0, 700.0, 80.0, 1.0, Some(7.0), 1000.0), 7.0);
        assert_eq!(growth_for(400.0, 400.0, 80.0, 1.0, None, 1000.0), 0.0);
    }

    #[test]
    fn rectangle_grows_by_g_on_every_side() {
        let g = grow_glyph(&[rect(100.0, 0.0, 180.0, 700.0)], &params(10.0), &lv());
        let b = bb(&g.contours);
        assert!((b.x0 - 90.0).abs() < 0.02 && (b.x1 - 190.0).abs() < 0.02, "{b:?}");
        assert!((b.y0 + 10.0).abs() < 0.02 && (b.y1 - 710.0).abs() < 0.02, "{b:?}");
        assert_eq!(g.contours[0].len(), 4);
        assert!(!g.clamped);
    }

    #[test]
    fn contrast_keeps_horizontals() {
        let mut p = params(10.0);
        p.contrast = 1.0;
        let g = grow_glyph(&[rect(100.0, 0.0, 180.0, 700.0)], &p, &lv());
        let b = bb(&g.contours);
        assert!((b.x1 - b.x0 - 100.0).abs() < 0.05, "verticals grow: {b:?}");
        assert!((b.y1 - b.y0 - 700.0).abs() < 0.5, "horizontals stay: {b:?}");
    }

    #[test]
    fn thinning_is_limited_by_the_stroke() {
        // a 20 unit hairline asked to lose 30 per side
        let g = grow_glyph(&[rect(100.0, 0.0, 120.0, 700.0)], &params(-30.0), &lv());
        let b = bb(&g.contours);
        assert!(b.width() >= 20.0 * (1.0 - 2.0 * THIN_FRACTION) - 0.1, "{b:?}");
        assert!(b.width() < 20.0 && g.clamped);
    }

    #[test]
    fn counters_stay_open() {
        // ring: outer 0..300 x 0..300 (clockwise), hole 100..200 (counter-clockwise)
        let outer = rect(0.0, 0.0, 300.0, 300.0);
        let hole = rect(100.0, 100.0, 200.0, 200.0).reversed();
        let g = grow_glyph(&[outer, hole], &params(60.0), &lv());
        let h = g.contours[1].bbox();
        assert!(h.width() >= MIN_GAP_EM * 1000.0 - 0.5, "counter {h:?} must keep a minimum width");
        assert!(g.clamped);
    }

    #[test]
    fn keep_heights_pins_flat_tops_and_bottoms() {
        let mut p = params(12.0);
        p.keep_heights = true;
        let g = grow_glyph(&[rect(100.0, 0.0, 180.0, 700.0)], &p, &lv());
        let b = bb(&g.contours);
        assert!(b.y0.abs() < 0.02 && (b.y1 - 700.0).abs() < 0.02, "{b:?}");
        assert!((b.x1 - b.x0 - 104.0).abs() < 0.05);
    }

    #[test]
    fn round_corners_keep_the_default_shape_and_add_geometry() {
        let mut c = rect(0.0, 0.0, 100.0, 100.0);
        let nodes = corner_nodes(&c);
        assert_eq!(nodes.len(), 4);
        let area0 = c.area();
        insert_corner_segments(&mut c, &nodes, CornerStyle::Round);
        assert_eq!(c.len(), 8);
        assert!((c.area() - area0).abs() < 1e-9);
        let mut p = params(10.0);
        p.corners = CornerStyle::Round;
        let g = grow_glyph(&[c], &p, &lv());
        let a = g.contours[0].area().abs();
        // rounded: area < mitered square (120^2) and > the plain offset without the corner fill
        assert!(a < 120.0 * 120.0 - 1.0 && a > 100.0 * 100.0 + 4.0 * 10.0 * 100.0, "{a}");
        assert_eq!(g.contours[0].len(), 8);
    }

    #[test]
    fn curves_keep_structure_and_stay_smooth() {
        // a circle from four cubics, hole-less; grown it must stay a circle-like shape
        let c = kurbo::Circle::new((250.0, 250.0), 200.0);
        use kurbo::Shape;
        let mut path = c.to_path(0.01);
        // make it clockwise (outer in y-up)
        if geom::contours_of(&path)[0].area() > 0.0 {
            path = BezPath::from_vec(
                geom::contours_of(&path)
                    .iter()
                    .map(Contour::reversed)
                    .flat_map(|c| geom::to_path(&[c]).elements().to_vec())
                    .collect(),
            );
        }
        let cs = geom::contours_of(&path);
        let g = grow_glyph(&cs, &params(20.0), &lv());
        assert!(geom::same_structure(&cs, &g.contours));
        let b = g.contours[0].bbox();
        assert!((b.width() - 440.0).abs() < 1.5 && (b.height() - 440.0).abs() < 1.5, "{b:?}");
    }
}
