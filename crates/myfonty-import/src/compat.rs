//! Master compatibility repair (docs/WEIGHTS.md, "The repair ladder").
//!
//! Hand-drawn masters are rarely point-compatible with the base on the first try: contours come in
//! another order, start at another node, or have an extra node. A [`Family`] holds one glyph of the
//! base (the reference, `r`) plus every master accepted so far (`others`); they all share one
//! structure. [`Family::add_member`] fits a new master to that structure:
//!
//! 1. contour counts and winding must agree (orientation is normalised by `orient.rs`; a contour
//!    that is a hole in one drawing and solid in the other cannot be repaired);
//! 2. **contour matching**: min-cost assignment (Hungarian) on area-weighted centroid, bounding box,
//!    area and winding;
//! 3. **start point alignment**: the rotation of the master contour that minimises the total squared
//!    node distance after mapping its bounding box onto the base contour's;
//! 4. **segment-count equalisation**: a cyclic sequence alignment (dynamic programming) pairs nodes
//!    in order and leaves the surplus nodes of either side unmatched. Each surplus node is inserted
//!    into the other contour by exact subdivision (shape preserved) at the same arc-length fraction
//!    between its matched neighbours. Because the base may receive nodes, the same subdivisions are
//!    applied to every earlier member of the family (they stay compatible);
//! 5. **type unification**: where a line faces a curve, the line is promoted to a degenerate cubic
//!    in every member; then the final structure is verified.
//!
//! Nothing is mutated unless the whole glyph can be repaired.

use kurbo::Point;

use crate::geom::{self, Contour, box_map, fraction_at_param, param_at_fraction};

/// Counts of the repairs applied to one master glyph.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Repairs {
    /// Contours that were matched to a different base contour than their position.
    pub reordered: usize,
    /// Contours whose start point was moved.
    pub restarted: usize,
    /// Nodes added by exact subdivision (to the master or, shared by all members, to the base).
    pub split_nodes: usize,
    /// Lines promoted to degenerate cubics.
    pub promoted: usize,
}

impl Repairs {
    pub fn any(&self) -> bool {
        *self != Repairs::default()
    }

    pub fn add(&mut self, o: Repairs) {
        self.reordered += o.reordered;
        self.restarted += o.restarted;
        self.split_nodes += o.split_nodes;
        self.promoted += o.promoted;
    }

    /// `"2 contours reordered, 1 start point moved, ..."`.
    pub fn describe(&self) -> String {
        let mut v = Vec::new();
        if self.reordered > 0 {
            v.push(format!("{} contour(s) reordered", self.reordered));
        }
        if self.restarted > 0 {
            v.push(format!("{} start point(s) moved", self.restarted));
        }
        if self.split_nodes > 0 {
            v.push(format!("{} node(s) inserted", self.split_nodes));
        }
        if self.promoted > 0 {
            v.push(format!("{} line(s) promoted to curves", self.promoted));
        }
        v.join(", ")
    }
}

/// One glyph across the base and the masters accepted so far.
#[derive(Debug, Clone)]
pub struct Family {
    /// The reference (the default master's contours).
    pub r: Vec<Contour>,
    /// Earlier members, each with exactly `r`'s structure.
    pub others: Vec<Vec<Contour>>,
}

/// Distance (fraction of the em) under which the identity alignment is accepted without a search.
const IDENTITY_TOL: f64 = 0.06;
/// Mean node distance (fraction of the em, after box normalisation) above which two contours are
/// considered different shapes.
const MAX_MEAN_DISTANCE: f64 = 0.12;
/// DP gap cost in squared units of `0.03 em`.
const GAP_COST: f64 = 4.0;
/// Largest `na * nb * nb` the rotation search accepts.
const MAX_SEARCH: usize = 40_000_000;

impl Family {
    pub fn new(r: Vec<Contour>) -> Self {
        Self { r, others: Vec::new() }
    }

    /// Fit `m` to the family. On success the aligned master is appended to `others` and returned
    /// (together with the repairs); on failure nothing changes and the reason is returned.
    pub fn add_member(&mut self, m: Vec<Contour>, upem: f64) -> Result<(Vec<Contour>, Repairs), String> {
        if self.r.len() != m.len() {
            return Err(format!("contour count differs: base has {}, master has {}", self.r.len(), m.len()));
        }
        let mut repairs = Repairs::default();
        let assign = assignment(&self.r, &m, upem);
        let mut plans = Vec::with_capacity(self.r.len());
        for (i, rc) in self.r.iter().enumerate() {
            let mc = &m[assign[i]];
            if assign[i] != i {
                repairs.reordered += 1;
            }
            let plan = align_contour(rc, mc, upem).map_err(|e| format!("contour {}: {e}", i + 1))?;
            plans.push(plan);
        }

        // Apply (all contours succeeded).
        let mut new_r = self.r.clone();
        let mut new_others = self.others.clone();
        let mut new_m: Vec<Contour> = Vec::with_capacity(plans.len());
        for (ci, plan) in plans.into_iter().enumerate() {
            if plan.restarted {
                repairs.restarted += 1;
            }
            repairs.split_nodes += plan.r_cuts.iter().map(Vec::len).sum::<usize>() + plan.m_inserted;
            if plan.r_cuts.iter().any(|c| !c.is_empty()) {
                let old = &self.r[ci];
                for (oi, other) in new_others.iter_mut().enumerate() {
                    let src = &self.others[oi][ci];
                    let cuts: Vec<Vec<f64>> = plan
                        .r_cuts
                        .iter()
                        .enumerate()
                        .map(|(s, ts)| {
                            ts.iter()
                                .map(|&t| {
                                    let f = fraction_at_param(old.node(s), old.segs[s], t);
                                    param_at_fraction(src.node(s), src.segs[s], f)
                                })
                                .collect()
                        })
                        .collect();
                    other[ci].split_many(&cuts);
                }
                new_r[ci].split_many(&plan.r_cuts);
            }
            new_m.push(plan.m);
        }

        // Unify segment kinds where a line faces a curve.
        for ci in 0..new_r.len() {
            let n = new_r[ci].len();
            let mut promote = vec![false; n];
            for (s, p) in promote.iter_mut().enumerate() {
                let kinds = std::iter::once(new_r[ci].segs[s].is_line())
                    .chain(new_others.iter().map(|o| o[ci].segs[s].is_line()))
                    .chain(std::iter::once(new_m[ci].segs[s].is_line()));
                let (mut lines, mut all) = (0, 0);
                for k in kinds {
                    all += 1;
                    lines += usize::from(k);
                }
                *p = lines > 0 && lines < all;
            }
            if promote.iter().any(|p| *p) {
                repairs.promoted += new_r[ci].promote(&promote);
                for o in &mut new_others {
                    o[ci].promote(&promote);
                }
                new_m[ci].promote(&promote);
            }
        }

        if !geom::same_structure(&new_r, &new_m) || !new_others.iter().all(|o| geom::same_structure(&new_r, o)) {
            return Err("final structure check failed after repair".into());
        }
        self.r = new_r;
        self.others = new_others;
        self.others.push(new_m.clone());
        Ok((new_m, repairs))
    }

    /// Add a master identical to the reference (a "flat" master).
    pub fn add_flat(&mut self) {
        self.others.push(self.r.clone());
    }

    /// Apply `f` to the reference and to every member in lock step (same structure).
    pub fn for_each_member(&mut self, mut f: impl FnMut(&mut Vec<Contour>)) {
        f(&mut self.r);
        for o in &mut self.others {
            f(o);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Contour matching
// ---------------------------------------------------------------------------------------------

struct Desc {
    c: Point,
    bb: kurbo::Rect,
    area: f64,
}

fn describe(c: &Contour) -> Desc {
    let (centre, area) = c.centroid();
    Desc { c: centre, bb: c.bbox(), area }
}

fn match_cost(a: &Desc, b: &Desc, upem: f64) -> f64 {
    let d = a.c.distance(b.c) / upem;
    let bb =
        ((a.bb.x0 - b.bb.x0).abs() + (a.bb.y0 - b.bb.y0).abs() + (a.bb.x1 - b.bb.x1).abs() + (a.bb.y1 - b.bb.y1).abs())
            / upem;
    let ratio = if a.area.abs() > 1e-9 && b.area.abs() > 1e-9 { (b.area.abs() / a.area.abs()).ln() } else { 0.0 };
    let winding = if a.area * b.area < 0.0 { 20.0 } else { 0.0 };
    100.0 * d * d + 25.0 * bb * bb + 0.5 * ratio * ratio + winding
}

/// `assign[i]` = index of the master contour matched with base contour `i`.
fn assignment(r: &[Contour], m: &[Contour], upem: f64) -> Vec<usize> {
    let n = r.len();
    if n <= 1 {
        return (0..n).collect();
    }
    let rd: Vec<Desc> = r.iter().map(describe).collect();
    let md: Vec<Desc> = m.iter().map(describe).collect();
    let cost: Vec<Vec<f64>> = rd.iter().map(|a| md.iter().map(|b| match_cost(a, b, upem)).collect()).collect();
    // Prefer the identity when it is (nearly) as cheap as the optimum: stable for symmetric glyphs.
    let identity: f64 = (0..n).map(|i| cost[i][i]).sum();
    let best = if n <= 96 { hungarian(&cost) } else { greedy(&cost) };
    let total: f64 = best.iter().enumerate().map(|(i, &j)| cost[i][j]).sum();
    if identity <= total + 1e-9 + 0.02 * total.abs() { (0..n).collect() } else { best }
}

fn greedy(cost: &[Vec<f64>]) -> Vec<usize> {
    let n = cost.len();
    let mut taken = vec![false; n];
    let mut out = vec![0; n];
    for i in 0..n {
        let j =
            (0..n).filter(|j| !taken[*j]).min_by(|a, b| cost[i][*a].total_cmp(&cost[i][*b])).expect("square matrix");
        taken[j] = true;
        out[i] = j;
    }
    out
}

/// Minimum-cost assignment on a square matrix (Jonker-style potentials, O(n^3)).
fn hungarian(cost: &[Vec<f64>]) -> Vec<usize> {
    let n = cost.len();
    let (mut u, mut v) = (vec![0.0; n + 1], vec![0.0; n + 1]);
    let (mut p, mut way) = (vec![0usize; n + 1], vec![0usize; n + 1]);
    for i in 1..=n {
        p[0] = i;
        let mut j0 = 0;
        let mut minv = vec![f64::INFINITY; n + 1];
        let mut used = vec![false; n + 1];
        loop {
            used[j0] = true;
            let (i0, mut delta, mut j1) = (p[j0], f64::INFINITY, 0);
            for j in 1..=n {
                if !used[j] {
                    let cur = cost[i0 - 1][j - 1] - u[i0] - v[j];
                    if cur < minv[j] {
                        minv[j] = cur;
                        way[j] = j0;
                    }
                    if minv[j] < delta {
                        delta = minv[j];
                        j1 = j;
                    }
                }
            }
            for j in 0..=n {
                if used[j] {
                    u[p[j]] += delta;
                    v[j] -= delta;
                } else {
                    minv[j] -= delta;
                }
            }
            j0 = j1;
            if p[j0] == 0 {
                break;
            }
        }
        loop {
            let j1 = way[j0];
            p[j0] = p[j1];
            j0 = j1;
            if j0 == 0 {
                break;
            }
        }
    }
    let mut out = vec![0; n];
    for j in 1..=n {
        if p[j] > 0 {
            out[p[j] - 1] = j - 1;
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Node alignment of one contour pair
// ---------------------------------------------------------------------------------------------

struct Plan {
    /// Cuts to insert into the base contour (ascending parameters per segment).
    r_cuts: Vec<Vec<f64>>,
    /// The master contour with nodes inserted and the start moved: node `k` pairs with the
    /// (cut) base contour's node `k`.
    m: Contour,
    m_inserted: usize,
    restarted: bool,
}

#[derive(Clone, Copy)]
enum Op {
    Match(usize, usize),
    GapA,
    GapB,
}

fn dp_cost(a: &[Point], b: &[Point], rot: usize, u0: f64) -> f64 {
    let (na, nb) = (a.len(), b.len());
    let mut prev: Vec<f64> = (0..=nb).map(|j| j as f64 * GAP_COST).collect();
    let mut cur = vec![0.0; nb + 1];
    for i in 1..=na {
        cur[0] = i as f64 * GAP_COST;
        for j in 1..=nb {
            let d = a[i - 1].distance(b[(j - 1 + rot) % nb]) / u0;
            let diag = prev[j - 1] + d * d;
            let up = prev[j] + GAP_COST;
            let left = cur[j - 1] + GAP_COST;
            cur[j] = diag.min(up).min(left);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[nb]
}

fn dp_ops(a: &[Point], b: &[Point], rot: usize, u0: f64) -> Vec<Op> {
    let (na, nb) = (a.len(), b.len());
    let w = nb + 1;
    let mut dp = vec![0.0f64; (na + 1) * w];
    for (j, cell) in dp.iter_mut().enumerate().take(nb + 1) {
        *cell = j as f64 * GAP_COST;
    }
    for i in 1..=na {
        dp[i * w] = i as f64 * GAP_COST;
        for j in 1..=nb {
            let d = a[i - 1].distance(b[(j - 1 + rot) % nb]) / u0;
            let diag = dp[(i - 1) * w + j - 1] + d * d;
            let up = dp[(i - 1) * w + j] + GAP_COST;
            let left = dp[i * w + j - 1] + GAP_COST;
            dp[i * w + j] = diag.min(up).min(left);
        }
    }
    let (mut i, mut j) = (na, nb);
    let mut ops = Vec::new();
    while i > 0 || j > 0 {
        if i > 0 && j > 0 {
            let d = a[i - 1].distance(b[(j - 1 + rot) % nb]) / u0;
            if (dp[i * w + j] - (dp[(i - 1) * w + j - 1] + d * d)).abs() < 1e-9 {
                ops.push(Op::Match(i - 1, j - 1));
                i -= 1;
                j -= 1;
                continue;
            }
        }
        if i > 0 && (dp[i * w + j] - (dp[(i - 1) * w + j] + GAP_COST)).abs() < 1e-9 {
            ops.push(Op::GapA);
            i -= 1;
        } else {
            ops.push(Op::GapB);
            j -= 1;
        }
    }
    ops.reverse();
    ops
}

/// Where fraction `f` (of the piece's total length) falls: `(segment index, parameter)`.
fn locate(lens: &[f64], f: f64, segs: impl Fn(usize) -> (Point, geom::Seg)) -> (usize, f64) {
    let total: f64 = lens.iter().sum();
    let target = f * total;
    let mut acc = 0.0;
    for (k, &l) in lens.iter().enumerate() {
        if target <= acc + l || k + 1 == lens.len() {
            let local = if l > 1e-12 { ((target - acc) / l).clamp(0.0, 1.0) } else { 0.5 };
            let (s, seg) = segs(k);
            return (k, param_at_fraction(s, seg, local));
        }
        acc += l;
    }
    (0, 0.5)
}

fn align_contour(r: &Contour, m: &Contour, upem: f64) -> Result<Plan, String> {
    if r.area() * m.area() <= 0.0 {
        return Err("winding differs (a hole in one drawing is solid in the other)".into());
    }
    let (na, nb) = (r.len(), m.len());
    let map = box_map(m.bbox(), r.bbox());
    let a = r.nodes();
    let b: Vec<Point> = m.nodes().into_iter().map(&map).collect();

    // Identity shortcut.
    if na == nb && a.iter().zip(&b).all(|(p, q)| p.distance(*q) <= IDENTITY_TOL * upem) {
        return Ok(Plan { r_cuts: vec![Vec::new(); na], m: m.clone(), m_inserted: 0, restarted: false });
    }
    if na.saturating_mul(nb).saturating_mul(nb) > MAX_SEARCH {
        return Err(format!("{na} and {nb} nodes are too many to align automatically"));
    }
    let u0 = 0.03 * upem;
    let mut best = (f64::INFINITY, 0usize);
    for rot in 0..nb {
        let c = dp_cost(&a, &b, rot, u0);
        if c < best.0 - 1e-9 {
            best = (c, rot);
        }
    }
    let rot = best.1;
    let ops = dp_ops(&a, &b, rot, u0);
    let matches: Vec<(usize, usize)> =
        ops.iter().filter_map(|o| if let Op::Match(i, j) = *o { Some((i, j)) } else { None }).collect();
    if matches.is_empty() {
        return Err("no corresponding points found between the base and the master".into());
    }
    let mean = matches.iter().map(|&(i, j)| a[i].distance(b[(j + rot) % nb])).sum::<f64>() / matches.len() as f64;
    if mean > MAX_MEAN_DISTANCE * upem {
        return Err(format!(
            "outlines differ too much to pair their points (mean node distance {mean:.0} units after scaling to the base box)"
        ));
    }
    let gaps_a = na - matches.len();
    let gaps_b = nb - matches.len();
    if gaps_a + gaps_b > 8.max(na.max(nb) / 2) {
        return Err(format!("segment counts differ too much ({na} vs {nb}) to equalise safely"));
    }

    // Master contour rotated so that index 0 of `b` is `rot`.
    let mrot = m.rotated(rot);
    let mut r_cuts: Vec<Vec<f64>> = vec![Vec::new(); na];
    // For the master: per segment, `(t, tag = base node index)` cuts.
    let mut m_cuts: Vec<Vec<(f64, usize)>> = vec![Vec::new(); nb];
    let mut tags: Vec<Option<usize>> = vec![None; nb];
    for &(i, j) in &matches {
        tags[j] = Some(i);
    }
    let k = matches.len();
    for q in 0..k {
        let (ia, ja) = matches[q];
        let (ib, jb) = if q + 1 < k { matches[q + 1] } else { (matches[0].0 + na, matches[0].1 + nb) };
        if ib - ia == 1 && jb - ja == 1 {
            continue;
        }
        let r_idx: Vec<usize> = (ia..ib).map(|s| s % na).collect();
        let m_idx: Vec<usize> = (ja..jb).map(|s| s % nb).collect();
        let r_lens: Vec<f64> = r_idx.iter().map(|&s| r.seg_len(s)).collect();
        let m_lens: Vec<f64> = m_idx.iter().map(|&s| mrot.seg_len(s)).collect();
        let (lr, lm): (f64, f64) = (r_lens.iter().sum(), m_lens.iter().sum());
        // Fractions of the surplus nodes within their own piece.
        let fa: Vec<f64> = (1..(ib - ia))
            .map(|x| if lr > 1e-12 { r_lens[..x].iter().sum::<f64>() / lr } else { x as f64 / (ib - ia) as f64 })
            .collect();
        let fb: Vec<f64> = (1..(jb - ja))
            .map(|x| if lm > 1e-12 { m_lens[..x].iter().sum::<f64>() / lm } else { x as f64 / (jb - ja) as f64 })
            .collect();
        // Surplus nodes of the master are cut into the base ...
        for &f in &fb {
            let (kk, t) = locate(&r_lens, f, |kk| (r.node(r_idx[kk]), r.segs[r_idx[kk]]));
            r_cuts[r_idx[kk]].push(t);
        }
        // ... and surplus base nodes into the master.
        for (x, &f) in fa.iter().enumerate() {
            let (kk, t) = locate(&m_lens, f, |kk| (mrot.node(m_idx[kk]), mrot.segs[m_idx[kk]]));
            m_cuts[m_idx[kk]].push((t, (ia + 1 + x) % na));
        }
    }
    // Ascending, separated cuts.
    let tidy = |ts: &mut Vec<f64>| {
        ts.sort_by(f64::total_cmp);
        let mut last = 0.0;
        for t in ts.iter_mut() {
            *t = t.clamp(1e-3, 1.0 - 1e-3).max(last + 1e-3).min(1.0 - 1e-3);
            last = *t;
        }
    };
    r_cuts.iter_mut().for_each(tidy);
    let mut m_pairs: Vec<Vec<f64>> = vec![Vec::new(); nb];
    let mut m_tags_after: Vec<Option<usize>> = Vec::new();
    for s in 0..nb {
        m_cuts[s].sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut ts: Vec<f64> = m_cuts[s].iter().map(|c| c.0).collect();
        tidy(&mut ts);
        m_pairs[s] = ts;
        m_tags_after.push(tags[s]);
        m_tags_after.extend(m_cuts[s].iter().map(|c| Some(c.1)));
    }
    let m_inserted = m_pairs.iter().map(Vec::len).sum::<usize>();
    let mut mnew = mrot.clone();
    mnew.split_many(&m_pairs);
    debug_assert_eq!(mnew.len(), m_tags_after.len());
    let k0 = m_tags_after
        .iter()
        .position(|t| *t == Some(0))
        .ok_or_else(|| "internal error: start node lost during alignment".to_string())?;
    let mnew = mnew.rotated(k0);
    let r_total = na + r_cuts.iter().map(Vec::len).sum::<usize>();
    if r_total != mnew.len() {
        return Err("internal error: node counts differ after alignment".into());
    }
    Ok(Plan { r_cuts, m: mnew, m_inserted, restarted: rot != 0 || k0 != 0 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::{Seg, contours_of};
    use kurbo::BezPath;

    fn poly(pts: &[(f64, f64)]) -> BezPath {
        let mut p = BezPath::new();
        p.move_to(pts[0]);
        for q in &pts[1..] {
            p.line_to(*q);
        }
        p.close_path();
        p
    }

    /// Clockwise (y-up) rectangle starting at `(x0, y0)` going up first.
    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Contour> {
        contours_of(&poly(&[(x0, y0), (x0, y1), (x1, y1), (x1, y0)]))
    }

    fn rot_rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Contour> {
        contours_of(&poly(&[(x1, y1), (x1, y0), (x0, y0), (x0, y1)]))
    }

    #[test]
    fn hungarian_finds_the_optimum() {
        let cost = vec![vec![4.0, 1.0, 3.0], vec![2.0, 0.0, 5.0], vec![3.0, 2.0, 2.0]];
        let a = hungarian(&cost);
        let total: f64 = a.iter().enumerate().map(|(i, &j)| cost[i][j]).sum();
        assert_eq!(total, 5.0, "{a:?}");
    }

    #[test]
    fn different_start_point_is_repaired() {
        let mut fam = Family::new(rect(100.0, 0.0, 200.0, 700.0));
        let (m, rep) = fam.add_member(rot_rect(80.0, -10.0, 230.0, 710.0), 1000.0).unwrap();
        assert!(rep.restarted == 1 && rep.split_nodes == 0, "{rep:?}");
        assert!((m[0].start.x - 80.0).abs() < 1e-9 && (m[0].start.y + 10.0).abs() < 1e-9, "{:?}", m[0].start);
        assert!(geom::same_structure(&fam.r, &m));
    }

    #[test]
    fn contour_order_is_repaired() {
        // base: outer + hole; master: hole listed first.
        let outer = rect(0.0, 0.0, 400.0, 700.0);
        let mut hole = contours_of(&poly(&[(100.0, 100.0), (300.0, 100.0), (300.0, 600.0), (100.0, 600.0)]));
        let base: Vec<Contour> = outer.iter().cloned().chain(hole.clone()).collect();
        let big = rect(-20.0, -10.0, 430.0, 710.0);
        hole = contours_of(&poly(&[(130.0, 130.0), (270.0, 130.0), (270.0, 570.0), (130.0, 570.0)]));
        let master: Vec<Contour> = hole.into_iter().chain(big).collect();
        let mut fam = Family::new(base);
        let (m, rep) = fam.add_member(master, 1000.0).unwrap();
        assert_eq!(rep.reordered, 2);
        assert!(m[0].area() < 0.0 && m[1].area() > 0.0);
    }

    #[test]
    fn extra_node_is_inserted_into_the_base() {
        let mut fam = Family::new(rect(0.0, 0.0, 400.0, 700.0));
        // master rectangle with an extra node on its left edge
        let master =
            contours_of(&poly(&[(-10.0, -10.0), (-10.0, 350.0), (-10.0, 710.0), (410.0, 710.0), (410.0, -10.0)]));
        let area_before = fam.r[0].area();
        let (m, rep) = fam.add_member(master, 1000.0).unwrap();
        assert_eq!(rep.split_nodes, 1);
        assert_eq!(fam.r[0].len(), 5);
        assert_eq!(m[0].len(), 5);
        assert!((fam.r[0].area() - area_before).abs() < 1e-6, "shape preserved");
        assert!(fam.r[0].segs.iter().all(Seg::is_line));
    }

    #[test]
    fn earlier_members_follow_base_subdivision() {
        let mut fam = Family::new(rect(0.0, 0.0, 400.0, 700.0));
        fam.add_member(rect(-5.0, -5.0, 410.0, 705.0), 1000.0).unwrap();
        let master =
            contours_of(&poly(&[(-10.0, -10.0), (-10.0, 350.0), (-10.0, 710.0), (410.0, 710.0), (410.0, -10.0)]));
        fam.add_member(master, 1000.0).unwrap();
        assert!(fam.others.iter().all(|o| geom::same_structure(&fam.r, o)));
        assert_eq!(fam.others[0][0].len(), 5);
    }

    #[test]
    fn line_facing_curve_is_promoted() {
        let base = rect(0.0, 0.0, 400.0, 700.0);
        // master: same rectangle but the left edge is a (straight) cubic
        let mut p = BezPath::new();
        p.move_to((0.0, 0.0));
        p.curve_to((0.0, 233.0), (0.0, 466.0), (0.0, 700.0));
        p.line_to((400.0, 700.0));
        p.line_to((400.0, 0.0));
        p.close_path();
        let mut fam = Family::new(base);
        let (m, rep) = fam.add_member(contours_of(&p), 1000.0).unwrap();
        assert_eq!(rep.promoted, 1);
        assert!(!m[0].segs[0].is_line() && !fam.r[0].segs[0].is_line());
    }

    #[test]
    fn contour_count_and_winding_mismatches_fail_cleanly() {
        let mut fam = Family::new(rect(0.0, 0.0, 400.0, 700.0));
        let two: Vec<Contour> = rect(0.0, 0.0, 400.0, 700.0).into_iter().chain(rect(10.0, 10.0, 20.0, 20.0)).collect();
        assert!(fam.add_member(two, 1000.0).unwrap_err().contains("contour count"));
        let rev = vec![rect(0.0, 0.0, 400.0, 700.0)[0].reversed()];
        assert!(fam.add_member(rev, 1000.0).unwrap_err().contains("winding"));
        assert!(fam.others.is_empty(), "failure leaves the family untouched");
    }

    #[test]
    fn unrelated_shapes_are_refused() {
        let mut fam = Family::new(rect(0.0, 0.0, 400.0, 700.0));
        let tri = contours_of(&poly(&[(900.0, 0.0), (1400.0, 900.0), (1900.0, 0.0)]));
        let tri = vec![tri[0].reversed()];
        assert!(fam.add_member(tri, 1000.0).is_err());
    }
}
