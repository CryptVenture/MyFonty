//! Holding the heights of a grown glyph (`keep_heights`, docs/WEIGHTS.md "Heights").
//!
//! An offset moves every edge, so the flat tops and bottoms (and the round extremes) of a glyph
//! end up `g` above or below where the base drew them. Real families keep the baseline, x-height,
//! cap height, ascender and descender constant from weight to weight and make the strokes grow
//! *inwards* at those lines. This module does that after the offset, on the finished outline:
//!
//! 1. `extremes` finds every top and bottom of the outline, flat or round, at a node or in the
//!    middle of a curve.
//! 2. `Zones` (measured over the whole font, so any design gets its own alignment lines) say which
//!    of them are on a height line that has to stay put. Others (the top of a full stop, a hyphen)
//!    are free to grow around their centre.
//! 3. Each pinned extreme becomes a knot `(grown y, base y)`. Bar centre lines (the crossbar of
//!    `e`, `H`, `A`, `f`, `t`, hyphen, equals) that are not at a pinned edge become knots too, so
//!    a bar grows about its centre instead of drifting.
//! 4. A monotone vertical warp through the knots puts every pinned extreme back exactly on its
//!    base height. The warp spends its squeeze where the outline is steep (stems, the sides of a
//!    bowl) and moves horizontal strokes rigidly, so a bar keeps the thickness the offset gave it.
//!
//! The warp is a function of `y` only, so vertical edges stay vertical, a horizontal tangent stays
//! horizontal, and the contour structure is untouched. Everything is deterministic.

use kurbo::{CubicBez, ParamCurve, Point, Vec2};

use super::{Flat, Levels, flatten_all, left, node_dirs, zero_seg};
use crate::geom::{Contour, Seg};

/// Tilt (unit-tangent y) up to which an edge still counts as horizontal at an extreme (a node on
/// the shoulder of a curve is not one: the curve goes on beyond it).
const TILT: f64 = 0.03;
/// A zone is searched in a window of this width (share of the em) ...
const ZONE_WINDOW_EM: f64 = 0.026;
/// ... and padded by this much on each side.
const ZONE_PAD_EM: f64 = 0.004;
/// Most zones searched per direction.
const MAX_ZONES: usize = 16;
/// Fewest distinct glyphs that make a zone, and the share of all glyphs.
const ZONE_MIN_GLYPHS: usize = 3;
const ZONE_MIN_SHARE: f64 = 0.04;
/// A zone needs this many times the glyph count a uniform scatter would put in its window.
const ZONE_DENSITY: f64 = 2.5;
/// A flat edge shorter than this (em) is not a bar edge.
const BAR_MIN_EDGE_EM: f64 = 0.02;
/// Bars thicker than this (em) are slabs, not bars.
const BAR_MAX_EM: f64 = 0.25;
/// Weight of the "free" part of the warp, so even a rigid region squeezes a little.
const FLEX_FLOOR: f64 = 0.2;
/// The warp may not squeeze a bin below this share of its height.
const MIN_SLOPE: f64 = 0.3;
/// A knot pair whose slope leaves this range is a conflict, not a correction.
const KNOT_SLOPE: (f64, f64) = (0.45, 2.2);
/// A contour taller than this many stems keeps its ends.
const LONG_STROKE_STEMS: f64 = 2.5;
/// Leftover errors below this (units) are left alone, above this share of the em they are not trusted
/// to a local move.
const FINE_MIN: f64 = 0.15;
const FINE_MAX_EM: f64 = 0.07;
/// Height error assigned to an extreme the grown outline no longer has (units).
const HEIGHT_LOST: f64 = 50.0;
/// Rounds of knot finding and warping (the second removes what the first left of curve extremes).
const ROUNDS: usize = 2;

/// Height lines of a font where tops (`top`) or bottoms (`bottom`) accumulate, as `(low, high)`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Zones {
    pub top: Vec<(f64, f64)>,
    pub bottom: Vec<(f64, f64)>,
}

impl Zones {
    pub fn contains(&self, y: f64, top: bool) -> bool {
        let z = if top { &self.top } else { &self.bottom };
        z.iter().any(|&(lo, hi)| y >= lo && y <= hi)
    }
}

/// A top or bottom of an outline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Extreme {
    pub contour: usize,
    /// Segment index; the node is the segment's start when `t == 0`.
    pub seg: usize,
    pub t: f64,
    pub y: f64,
    pub top: bool,
}

fn quad_roots(a: f64, b: f64, c: f64) -> Vec<f64> {
    let mut out = Vec::new();
    if a.abs() < 1e-12 {
        if b.abs() > 1e-12 {
            out.push(-c / b);
        }
    } else {
        let d = b * b - 4.0 * a * c;
        if d >= 0.0 {
            let s = d.sqrt();
            out.push((-b + s) / (2.0 * a));
            out.push((-b - s) / (2.0 * a));
        }
    }
    out.retain(|t| *t > 1e-4 && *t < 1.0 - 1e-4);
    out
}

/// Parameters in `(0, 1)` where `dy/dt` of the cubic vanishes, with the sign of `y''` there.
fn y_stationary(c: &CubicBez) -> Vec<(f64, f64)> {
    let (u, v, w) = (c.p1.y - c.p0.y, c.p2.y - c.p1.y, c.p3.y - c.p2.y);
    let (a, b, cc) = (u - 2.0 * v + w, 2.0 * (v - u), u);
    quad_roots(a, b, cc).into_iter().map(|t| (t, 2.0 * a * t + b)).collect()
}

fn x_speed(c: &CubicBez, t: f64) -> f64 {
    let mt = 1.0 - t;
    mt * mt * (c.p1.x - c.p0.x) + 2.0 * mt * t * (c.p2.x - c.p1.x) + t * t * (c.p3.x - c.p2.x)
}

/// Every top and bottom of `cs`: nodes where the outline turns around vertically (a flat edge's
/// two ends included) and extremes inside a curve. A top has the ink below it (the contour runs
/// left to right over it), a bottom has the ink above. Holes therefore never report their own
/// "tops": those face the counter.
pub fn extremes(cs: &[Contour]) -> Vec<Extreme> {
    let mut out = Vec::new();
    for (ci, c) in cs.iter().enumerate() {
        let n = c.len();
        for i in 0..n {
            let (zero_out, zero_in) = (zero_seg(c, i), zero_seg(c, (i + n - 1) % n));
            if zero_out && zero_in {
                continue;
            }
            if let (Some(a), Some(b)) = node_dirs(c, i) {
                // A corner drawn as a zero-length pair (rounded / bevelled corners are opened later):
                // the extreme belongs to the node on the horizontal edge, which is the first of the
                // pair at a corner where the edge arrives and the second where it leaves.
                if (zero_out && a.y.abs() >= b.y.abs()) || (zero_in && b.y.abs() > a.y.abs()) {
                    continue;
                }
                let y = c.node(i).y;
                if a.y > -TILT && b.y < TILT && a.y >= b.y - 1e-6 && a.x + b.x > 0.3 {
                    out.push(Extreme { contour: ci, seg: i, t: 0.0, y, top: true });
                } else if a.y < TILT && b.y > -TILT && b.y >= a.y - 1e-6 && a.x + b.x < -0.3 {
                    out.push(Extreme { contour: ci, seg: i, t: 0.0, y, top: false });
                }
            }
            if let (Seg::Cubic(..), false) = (c.segs[i], zero_out) {
                let cb = c.cubic(i);
                for (t, ypp) in y_stationary(&cb) {
                    let sx = x_speed(&cb, t);
                    let y = cb.eval(t).y;
                    if ypp < 0.0 && sx > 0.0 {
                        out.push(Extreme { contour: ci, seg: i, t, y, top: true });
                    } else if ypp > 0.0 && sx < 0.0 {
                        out.push(Extreme { contour: ci, seg: i, t, y, top: false });
                    }
                }
            }
        }
    }
    out
}

/// The height of extreme `e` (found on one outline) in another outline of identical structure.
fn counterpart_y(e: &Extreme, other: &[Contour]) -> Option<f64> {
    let c = other.get(e.contour)?;
    if e.t == 0.0 {
        return Some(c.node(e.seg).y);
    }
    let cb = c.cubic(e.seg);
    let mut best: Option<(f64, f64)> = None;
    for (t, ypp) in y_stationary(&cb) {
        if (ypp < 0.0) != e.top {
            continue;
        }
        let d = (t - e.t).abs();
        if best.is_none_or(|b| d < b.0) {
            best = Some((d, cb.eval(t).y));
        }
    }
    best.filter(|b| b.0 < 0.35).map(|b| b.1)
}

/// Height lines of a font: windows where at least `ZONE_MIN_GLYPHS` distinct glyphs (and
/// `ZONE_MIN_SHARE` of all) have a top (or bottom) at nearly one height, much denser than a uniform
/// scatter would be.
pub fn find_zones(glyphs: &[Vec<Contour>], upem: f64, stem: f64) -> Zones {
    let mut tops: Vec<(f64, usize)> = Vec::new();
    let mut bottoms: Vec<(f64, usize)> = Vec::new();
    let mut counted = 0usize;
    for (gi, cs) in glyphs.iter().enumerate() {
        if cs.is_empty() {
            continue;
        }
        counted += 1;
        // Only contours that are long compared with a stem draw height lines: the dots and small
        // marks of punctuation would make lines of their own and then be held at one size.
        let all = extremes(cs);
        let mut span = vec![(f64::MAX, f64::MIN); cs.len()];
        for e in &all {
            let s = &mut span[e.contour];
            s.0 = s.0.min(e.y);
            s.1 = s.1.max(e.y);
        }
        // The glyph's own highest and lowest points count even when they are pointed tips (the
        // apex of `<`, `>`): they are no flat extreme but they end on the same line as their
        // neighbours. Only the glyph-wide extremes qualify (a counter never is one).
        let boxes: Vec<_> = cs.iter().map(|c| c.bbox()).collect();
        let (gtop, gbot) = boxes.iter().fold((f64::MIN, f64::MAX), |a, b| (a.0.max(b.y1), a.1.min(b.y0)));
        for (ci, b) in boxes.iter().enumerate() {
            if b.y1 - b.y0 < LONG_STROKE_STEMS * stem {
                continue;
            }
            if (b.y1 - gtop).abs() < 0.5 && !all.iter().any(|e| e.contour == ci && e.top && (e.y - b.y1).abs() < 0.5) {
                tops.push((b.y1, gi));
            }
            if (b.y0 - gbot).abs() < 0.5 && !all.iter().any(|e| e.contour == ci && !e.top && (e.y - b.y0).abs() < 0.5) {
                bottoms.push((b.y0, gi));
            }
        }
        for e in all {
            let s = span[e.contour];
            if s.1 - s.0 < LONG_STROKE_STEMS * stem {
                continue;
            }
            // Evidence of a height line is the highest top and the lowest bottom of a contour.
            if e.top && (e.y - s.1).abs() < 0.5 {
                tops.push((e.y, gi));
            } else if !e.top && (e.y - s.0).abs() < 0.5 {
                bottoms.push((e.y, gi));
            }
        }
    }
    Zones { top: zones_of(tops, counted, upem), bottom: zones_of(bottoms, counted, upem) }
}

fn zones_of(mut pts: Vec<(f64, usize)>, glyphs: usize, upem: f64) -> Vec<(f64, f64)> {
    let win = ZONE_WINDOW_EM * upem;
    let pad = ZONE_PAD_EM * upem;
    let mut zones = Vec::new();
    for _ in 0..MAX_ZONES {
        if pts.len() < ZONE_MIN_GLYPHS {
            break;
        }
        pts.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let range = (pts[pts.len() - 1].0 - pts[0].0).max(win) + win;
        let expected = glyphs as f64 * win / range;
        let need = (ZONE_MIN_GLYPHS as f64).max(ZONE_MIN_SHARE * glyphs as f64).max(ZONE_DENSITY * expected);
        // Sliding window with the count of distinct glyphs inside.
        let mut best: Option<(usize, usize, usize)> = None; // (distinct, lo, hi)
        let mut counts: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
        let mut lo = 0usize;
        for hi in 0..pts.len() {
            *counts.entry(pts[hi].1).or_insert(0) += 1;
            while pts[hi].0 - pts[lo].0 > win {
                let e = counts.get_mut(&pts[lo].1).expect("counted");
                *e -= 1;
                if *e == 0 {
                    counts.remove(&pts[lo].1);
                }
                lo += 1;
            }
            let d = counts.len();
            if best.is_none_or(|b| d > b.0) {
                best = Some((d, lo, hi));
            }
        }
        let Some((d, lo, hi)) = best else { break };
        if (d as f64) < need {
            break;
        }
        let (zl, zh) = (pts[lo].0 - pad, pts[hi].0 + pad);
        zones.push((zl, zh));
        pts.retain(|p| p.0 < zl || p.0 > zh);
    }
    zones.sort_by(|a, b| a.0.total_cmp(&b.0));
    zones
}

/// Is height `y` on a line to hold? The measured zones plus the bands around the font's own
/// metrics (baseline, x-height, cap height, ascender, descender with their overshoot).
pub fn pinned(lv: &Levels, y: f64, top: bool) -> bool {
    if lv.zones.contains(y, top) {
        return true;
    }
    let tol = 0.008 * lv.upem + 1.0;
    if top {
        [lv.xh, lv.cap, lv.asc].iter().any(|l| y >= l - tol && y <= l + lv.overshoot + tol)
    } else {
        (y >= -lv.overshoot - tol && y <= tol)
            || (lv.desc > 1.0 && y >= -lv.desc - lv.overshoot - tol && y <= -lv.desc + tol)
    }
}

// ---------------------------------------------------------------------------------------------
// Bars
// ---------------------------------------------------------------------------------------------

/// Height of segment `i` when it is a flat edge long enough to be a bar edge, and which way the
/// ink is (`true`: the ink is below, a top edge).
fn flat_edge(c: &Contour, i: usize, min_len: f64) -> Option<(f64, bool)> {
    let a = c.node(i);
    let b = c.segs[i].end();
    let d = b - a;
    if d.x.abs() < min_len || d.y.abs() > 0.04 * d.x.abs() {
        return None;
    }
    if let Seg::Cubic(p, q, _) = c.segs[i] {
        let tol = 0.04 * d.x.abs();
        if (p.y - a.y).abs() > tol || (q.y - a.y).abs() > tol {
            return None;
        }
    }
    // Ink on the right of the travel direction: the outward normal is `left`.
    Some((0.5 * (a.y + b.y), left(d / d.hypot()).y > 0.0))
}

/// `(base centre, grown bottom edge, grown top edge)` of the horizontal bars of the outline that are
/// not at a pinned edge.
fn bar_centres(base: &[Contour], grown: &[Contour], pins: &[f64], upem: f64) -> Vec<(f64, f64, f64)> {
    let flat = flatten_all(base, 0.1);
    let min_len = BAR_MIN_EDGE_EM * upem;
    let seg_y = |cs: &[Contour], ci: usize, si: usize| 0.5 * (cs[ci].node(si).y + cs[ci].segs[si].end().y);
    let mut out: Vec<(f64, f64, f64)> = Vec::new();
    for (ci, c) in base.iter().enumerate() {
        for i in 0..c.len() {
            let Some((ytop, true)) = flat_edge(c, i, min_len) else { continue };
            let a = c.node(i);
            let b = c.segs[i].end();
            let mid = Point::new(0.5 * (a.x + b.x), ytop);
            // The edge below the bar: the first thing a ray into the ink meets.
            let probe = mid + Vec2::new(0.0, -0.2);
            let Some((t, ei)) = first_hit(probe, Vec2::new(0.0, -1.0), &flat, BAR_MAX_EM * upem) else { continue };
            let (cj, sj) = flat.owner[ei];
            let Some((ybot, false)) = flat_edge(&base[cj], sj, min_len) else { continue };
            if (probe.y - t - ybot).abs() > 1.0 || ytop - ybot < 1.0 {
                continue;
            }
            if pins.iter().any(|p| (p - ytop).abs() < 1.5 || (p - ybot).abs() < 1.5) {
                continue;
            }
            let (gt, gb) = (seg_y(grown, ci, i), seg_y(grown, cj, sj));
            let c0 = 0.5 * (ytop + ybot);
            if gt > gb && !out.iter().any(|k| (k.0 - c0).abs() < 1.0) {
                out.push((c0, gb, gt));
            }
        }
    }
    out
}

/// Index and distance of the nearest edge hit by a ray (like `ray_hit`, with the edge).
fn first_hit(origin: Point, dir: Vec2, flat: &Flat, max_t: f64) -> Option<(f64, usize)> {
    let mut best: Option<(f64, usize)> = None;
    for (k, &(a, b)) in flat.edges.iter().enumerate() {
        let e = b - a;
        let den = dir.cross(e);
        if den.abs() < 1e-12 {
            continue;
        }
        let ao = a - origin;
        let t = ao.cross(e) / den;
        let u = ao.cross(dir) / den;
        if t > 1e-3 && t <= max_t && (-1e-9..=1.0 + 1e-9).contains(&u) && best.is_none_or(|bt| t < bt.0) {
            best = Some((t, k));
        }
    }
    best
}

// ---------------------------------------------------------------------------------------------
// Knots and the warp
// ---------------------------------------------------------------------------------------------

/// Knots `(grown y, base y)`, strictly increasing in both, and the largest error among the pinned
/// extremes (`grown - base`).
fn knots(base: &[Contour], grown: &[Contour], lv: &Levels) -> (Vec<(f64, f64)>, f64) {
    let mut ex: Vec<(f64, f64)> = Vec::new();
    let mut max_err: f64 = 0.0;
    for e in held_extremes(base, lv) {
        if let Some(g) = counterpart_y(&e, grown) {
            ex.push((g, e.y));
            max_err = max_err.max((g - e.y).abs());
        }
    }
    let pin_ys: Vec<f64> = ex.iter().map(|k| k.1).collect();
    // Merge extremes at (almost) one base height: their grown heights are averaged.
    ex.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.total_cmp(&b.0)));
    let mut merged: Vec<(f64, f64, f64)> = Vec::new(); // (sum grown, sum base, count)
    for (g, b) in ex {
        match merged.last_mut() {
            Some(m) if (m.1 / m.2 - b).abs() < 0.75 => {
                m.0 += g;
                m.1 += b;
                m.2 += 1.0;
            }
            _ => merged.push((g, b, 1.0)),
        }
    }
    let mut ks: Vec<(f64, f64)> = merged.into_iter().map(|m| (m.0 / m.2, m.1 / m.2)).collect();
    ks = monotone(ks);
    // Bar centres, where they fit between the pinned lines.
    let upem = lv.upem;
    for (c0, gb, gt) in bar_centres(base, grown, &pin_ys, upem) {
        // Both edges, so that the bar moves rigidly onto its old centre line.
        let half = 0.5 * (gt - gb);
        let mut cand = ks.clone();
        cand.push((gb, c0 - half));
        cand.push((gt, c0 + half));
        cand.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.total_cmp(&b.0)));
        let cleaned = monotone(cand.clone());
        if cleaned.len() == cand.len() {
            ks = cleaned;
        }
    }
    (ks, max_err)
}

/// Keep a prefix-greedy subset that is strictly increasing in both coordinates with sane slopes.
fn monotone(sorted_by_base: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::with_capacity(sorted_by_base.len());
    for k in sorted_by_base {
        match out.last() {
            Some(l) => {
                let (dg, db) = (k.0 - l.0, k.1 - l.1);
                if db < 0.5 || dg < 0.5 {
                    continue;
                }
                let s = db / dg;
                if s < KNOT_SLOPE.0 || s > KNOT_SLOPE.1 {
                    continue;
                }
                out.push(k);
            }
            None => out.push(k),
        }
    }
    out
}

/// Per-bin flexibility of the vertical warp over `[y0, y0 + bin * n)`: low where horizontal edges
/// (strokes) sit, high where only steep edges cross.
struct Flex {
    y0: f64,
    bin: f64,
    cum: Vec<f64>,
    w: Vec<f64>,
}

impl Flex {
    fn of(out: &[Contour]) -> Flex {
        let flat = flatten_all(out, 0.4);
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for (a, b) in &flat.edges {
            lo = lo.min(a.y.min(b.y));
            hi = hi.max(a.y.max(b.y));
        }
        if hi.partial_cmp(&lo) != Some(std::cmp::Ordering::Greater) {
            return Flex { y0: 0.0, bin: 1.0, cum: vec![0.0], w: Vec::new() };
        }
        let bin = ((hi - lo) / 4000.0).max(1.0);
        let n = ((hi - lo) / bin).ceil() as usize + 1;
        let mut rigid = vec![0.0f64; n];
        for &(a, b) in &flat.edges {
            let d = b - a;
            let len = d.hypot();
            if len < 1e-6 {
                continue;
            }
            let hz = d.x.abs() / len;
            let (ya, yb) = (a.y.min(b.y), a.y.max(b.y));
            let (ia, ib) = (((ya - lo) / bin).floor() as usize, ((yb - lo) / bin).floor() as usize);
            for r in rigid.iter_mut().take(ib.min(n - 1) + 1).skip(ia) {
                *r = r.max(hz);
            }
        }
        let w: Vec<f64> = rigid.iter().map(|r| FLEX_FLOOR + (1.0 - r)).collect();
        let mut cum = Vec::with_capacity(n + 1);
        cum.push(0.0);
        for x in &w {
            cum.push(cum[cum.len() - 1] + x * bin);
        }
        Flex { y0: lo, bin, cum, w }
    }

    /// Cumulative weight up to `y` (clamped to the covered range).
    fn at(&self, y: f64) -> f64 {
        if self.w.is_empty() {
            return y;
        }
        let f = ((y - self.y0) / self.bin).clamp(0.0, self.w.len() as f64);
        let i = (f.floor() as usize).min(self.w.len() - 1);
        self.cum[i] + (f - i as f64) * self.w[i] * self.bin
    }

    fn weight(&self, y: f64) -> f64 {
        if self.w.is_empty() {
            return 1.0;
        }
        let i = (((y - self.y0) / self.bin).floor().max(0.0) as usize).min(self.w.len() - 1);
        self.w[i]
    }
}

/// One span between two knots, with its warp precomputed.
struct Span {
    ga: f64,
    gb: f64,
    ba: f64,
    d: f64,
    wa: f64,
    wtot: f64,
    uniform: bool,
}

fn warp_fn<'a>(ks: &'a [(f64, f64)], flex: &'a Flex) -> impl Fn(f64) -> f64 + 'a {
    let spans: Vec<Span> = ks
        .windows(2)
        .map(|w| {
            let ((ga, ba), (gb, bb)) = (w[0], w[1]);
            let d = (bb - ba) - (gb - ga);
            let (wa, wb) = (flex.at(ga), flex.at(gb));
            let wtot = wb - wa;
            let mut uniform = wtot < 1e-6;
            if !uniform && d < 0.0 {
                // The squeeze per bin must leave MIN_SLOPE of it.
                let steps = 64;
                for s in 0..steps {
                    let y = ga + (gb - ga) * (f64::from(s) + 0.5) / f64::from(steps);
                    if 1.0 + d * flex.weight(y) / wtot < MIN_SLOPE {
                        uniform = true;
                        break;
                    }
                }
            }
            Span { ga, gb, ba, d, wa, wtot, uniform }
        })
        .collect();
    let first = ks[0];
    let last = ks[ks.len() - 1];
    move |y: f64| {
        if y <= first.0 {
            return y + (first.1 - first.0);
        }
        if y >= last.0 {
            return y + (last.1 - last.0);
        }
        let k = spans.partition_point(|s| s.gb < y).min(spans.len() - 1);
        let s = &spans[k];
        if s.uniform {
            s.ba + (y - s.ga) * (1.0 + s.d / (s.gb - s.ga))
        } else {
            s.ba + (y - s.ga) + s.d * (flex.at(y) - s.wa) / s.wtot
        }
    }
}

/// The highest top and lowest bottom of a base contour are held lines; a grown contour never passes
/// them. A concave notch (the crotch between the stem and the arch of `m`, `n`, `h`) that the offset
/// pushes up with its mitre would otherwise stand above the x-height as a spike: the notch is filled
/// instead, up to the line. Returns the outline and the largest correction made.
fn clamp_to_base_extents(base: &[Contour], mut out: Vec<Contour>, lv: &Levels) -> (Vec<Contour>, f64) {
    let mut moved: f64 = 0.0;
    let held = held_extremes(base, lv);
    // A counter is wound against the biggest contour; its top and bottom face the ink and are no
    // height line, however well they happen to line up with one.
    let lead = base.iter().map(Contour::area).fold(0.0f64, |a, x| if x.abs() > a.abs() { x } else { a });
    for (ci, (bc, gc)) in base.iter().zip(out.iter_mut()).enumerate() {
        let bb = bc.bbox();
        let outer = bc.area() * lead >= 0.0;
        // A pointed tip (the apex of `<`, a spike of a star) is no flat extreme, but when it ends
        // on a height line of the font, the mitre must not carry it past that line either.
        let tall = bb.y1 - bb.y0 >= LONG_STROKE_STEMS * lv.stem;
        let top = held.iter().any(|e| e.contour == ci && e.top && (e.y - bb.y1).abs() < 0.6)
            || (tall && outer && lv.zones.contains(bb.y1, true));
        let bottom = held.iter().any(|e| e.contour == ci && !e.top && (e.y - bb.y0).abs() < 0.6)
            || (tall && outer && lv.zones.contains(bb.y0, false));
        if !top && !bottom {
            continue;
        }
        let (y_top, y_bot) = (if top { bb.y1 } else { f64::INFINITY }, if bottom { bb.y0 } else { f64::NEG_INFINITY });
        let n = gc.len();
        // Nodes first, their handles move with them.
        let mut dy = vec![0.0f64; n];
        for (i, d) in dy.iter_mut().enumerate() {
            let y = gc.node(i).y;
            if y > y_top + 0.05 {
                *d = y_top - y;
            } else if y < y_bot - 0.05 {
                *d = y_bot - y;
            }
            moved = moved.max(d.abs());
        }
        if dy.iter().any(|d| *d != 0.0) {
            let old = gc.clone();
            for i in 0..n {
                let j = (i + 1) % n;
                gc.segs[i] = match old.segs[i] {
                    Seg::Line(p) => Seg::Line(Point::new(p.x, p.y + dy[j])),
                    Seg::Cubic(a, b, p) => Seg::Cubic(
                        Point::new(a.x, a.y + dy[i]),
                        Point::new(b.x, b.y + dy[j]),
                        Point::new(p.x, p.y + dy[j]),
                    ),
                };
            }
            gc.start = Point::new(old.start.x, old.start.y + dy[0]);
        }
        // Curves that still bulge past a line between their nodes: pull the handles in.
        for i in 0..n {
            let Seg::Cubic(a, b, p) = gc.segs[i] else { continue };
            let cb = gc.cubic(i);
            let (mut lo, mut hi) = (cb.p0.y.min(cb.p3.y), cb.p0.y.max(cb.p3.y));
            for (t, _) in y_stationary(&cb) {
                let y = cb.eval(t).y;
                lo = lo.min(y);
                hi = hi.max(y);
            }
            let over = (hi - y_top).max(0.0) + (y_bot - lo).max(0.0);
            if over > 0.05 {
                moved = moved.max(over);
                let k = 4.0 / 3.0 * over;
                let shift = |q: Point| Point::new(q.x, if hi > y_top { q.y - k } else { q.y + k });
                gc.segs[i] = Seg::Cubic(shift(a), shift(b), p);
            }
        }
    }
    (out, moved)
}

/// Which extremes are held: the ones on a height line, plus the ends of long strokes.
fn held_extremes(base: &[Contour], lv: &Levels) -> Vec<Extreme> {
    let all = extremes(base);
    let long = LONG_STROKE_STEMS * lv.stem;
    let mut hi = vec![f64::MIN; base.len()];
    let mut lo = vec![f64::MAX; base.len()];
    for e in &all {
        if e.top {
            hi[e.contour] = hi[e.contour].max(e.y);
        } else {
            lo[e.contour] = lo[e.contour].min(e.y);
        }
    }
    all.into_iter()
        .filter(|e| {
            let end = if e.top { (e.y - hi[e.contour]).abs() < 0.5 } else { (e.y - lo[e.contour]).abs() < 0.5 };
            let tall = hi[e.contour] - lo[e.contour] >= long;
            pinned(lv, e.y, e.top) || (end && tall)
        })
        .collect()
}

/// What a smooth warp cannot do: two extremes a few units apart at different places (the stem and
/// the arm of `K`) that the offset moved by different amounts. Each leftover error is removed by
/// moving the nodes of the segment concerned straight up or down, handles with them.
fn fine_tune(base: &[Contour], mut out: Vec<Contour>, lv: &Levels) -> Vec<Contour> {
    let mut shift: Vec<Vec<(f64, f64)>> = out.iter().map(|c| vec![(0.0, 0.0); c.len()]).collect();
    for e in held_extremes(base, lv) {
        let Some(y) = counterpart_y(&e, &out) else { continue };
        let d = e.y - y;
        if d.abs() < FINE_MIN || d.abs() > FINE_MAX_EM * lv.upem {
            continue;
        }
        let n = out[e.contour].len();
        let nodes = if e.t == 0.0 { vec![e.seg] } else { vec![e.seg, (e.seg + 1) % n] };
        for i in nodes {
            let s = &mut shift[e.contour][i];
            s.0 += d;
            s.1 += 1.0;
        }
    }
    for (c, sh) in out.iter_mut().zip(&shift) {
        let n = c.len();
        let dy: Vec<f64> = sh.iter().map(|s| if s.1 > 0.0 { s.0 / s.1 } else { 0.0 }).collect();
        if dy.iter().all(|d| *d == 0.0) {
            continue;
        }
        let old = c.clone();
        for i in 0..n {
            let j = (i + 1) % n;
            let seg = match old.segs[i] {
                Seg::Line(p) => Seg::Line(Point::new(p.x, p.y + dy[j])),
                Seg::Cubic(a, b, p) => {
                    Seg::Cubic(Point::new(a.x, a.y + dy[i]), Point::new(b.x, b.y + dy[j]), Point::new(p.x, p.y + dy[j]))
                }
            };
            c.segs[i] = seg;
        }
        c.start = Point::new(old.start.x, old.start.y + dy[0]);
    }
    out
}

/// A curve that rises or falls steadily in the base must not grow a bump: the offset of a handle
/// next to a sharp turn can swing it past its end node and make the segment overshoot (the shoulder
/// of an `n` next to its flag serif). Such handles are pulled back between the end nodes' heights.
pub fn remove_bumps(base: &[Contour], out: &mut [Contour]) {
    for (bc, gc) in base.iter().zip(out.iter_mut()) {
        for i in 0..gc.len() {
            let (Seg::Cubic(..), Seg::Cubic(a, b, p)) = (bc.segs[i], gc.segs[i]) else { continue };
            if !y_stationary(&bc.cubic(i)).is_empty() || y_stationary(&gc.cubic(i)).is_empty() {
                continue;
            }
            let y0 = gc.node(i).y;
            let (lo, hi) = (y0.min(p.y), y0.max(p.y));
            gc.segs[i] = Seg::Cubic(Point::new(a.x, a.y.clamp(lo, hi)), Point::new(b.x, b.y.clamp(lo, hi)), p);
        }
    }
}

/// Put the pinned extremes of `grown` back on their base heights (see the module comment).
pub fn hold_heights(base: &[Contour], grown: Vec<Contour>, lv: &Levels) -> (Vec<Contour>, f64) {
    let mut out = grown;
    remove_bumps(base, &mut out);
    for round in 0..ROUNDS {
        let (ks, err) = knots(base, &out, lv);
        if ks.is_empty() || (round > 0 && err < 0.2) {
            break;
        }
        let flex = Flex::of(&out);
        let f = warp_fn(&ks, &flex);
        out = out.iter().map(|c| c.map_points(|p| Point::new(p.x, f(p.y)))).collect();
    }
    let out = fine_tune(base, out, lv);
    let err = height_error(base, &out, lv);
    let (out, moved) = clamp_to_base_extents(base, out, lv);
    (out, err.max(moved))
}

/// The largest distance between a held extreme of `base` and its counterpart in `out`.
pub fn height_error(base: &[Contour], out: &[Contour], lv: &Levels) -> f64 {
    let mut worst: f64 = 0.0;
    for e in held_extremes(base, lv) {
        match counterpart_y(&e, out) {
            Some(y) => worst = worst.max((y - e.y).abs()),
            None => worst = worst.max(HEIGHT_LOST),
        }
    }
    worst
}
