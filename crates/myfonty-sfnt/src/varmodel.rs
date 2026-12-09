//! One-axis variation model (the single-axis case of fontTools' `varLib.models.VariationModel`).
//!
//! Locations are *normalised* axis coordinates: the default is 0, the axis minimum -1 and the axis
//! maximum +1, with the usual piecewise-linear mapping in between (what a font without `avar`
//! does). Every coordinate is snapped to the `F2Dot14` grid the font stores, so the scalars the
//! model uses to compute deltas are the very scalars a rasterizer will use.
//!
//! Each non-default master gets a *region* `(start, peak, end)`: the peak sits at the master, the
//! region reaches back to the neighbouring master toward the default (or to the default itself)
//! and forward to the outermost master of its side. Deltas are what is left of a master once the
//! contribution of the regions processed before it is subtracted. Integer deltas are computed
//! sequentially from the already-rounded earlier deltas, so interpolating at any master location
//! reproduces that master to within the rounding of its own delta (<= 0.5 unit).

use myfonty_model::{Error, Result};

const F2DOT14: f64 = 16384.0;

/// Snap to the `F2Dot14` grid.
pub(crate) fn quantize(v: f64) -> f64 {
    (v * F2DOT14).round() / F2DOT14
}

/// `F2Dot14` raw bits of an already normalised coordinate.
pub(crate) fn f2dot14(v: f64) -> write_fonts::types::F2Dot14 {
    write_fonts::types::F2Dot14::from_bits((v.clamp(-2.0, 1.999_938) * F2DOT14).round() as i16)
}

/// `(start, peak, end)` of one region, in normalised coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Region {
    pub start: f64,
    pub peak: f64,
    pub end: f64,
}

impl Region {
    /// Scalar (0..=1) of the region at normalised coordinate `x`.
    pub fn scalar(&self, x: f64) -> f64 {
        if x == self.peak {
            return 1.0;
        }
        if x <= self.start || self.end <= x {
            return 0.0;
        }
        if x < self.peak {
            (x - self.start) / (self.peak - self.start)
        } else {
            (x - self.end) / (self.peak - self.end)
        }
    }
}

/// The axis as the font declares it (`fvar`): `min <= default <= max`, `min < max`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct AxisRange {
    pub min: f64,
    pub default: f64,
    pub max: f64,
}

impl AxisRange {
    /// Piecewise-linear normalisation to -1..=1 (default -> 0), snapped to the `F2Dot14` grid.
    pub fn normalize(&self, v: f64) -> f64 {
        let v = v.clamp(self.min, self.max);
        let n = if v < self.default {
            (v - self.default) / (self.default - self.min)
        } else if v > self.default {
            (v - self.default) / (self.max - self.default)
        } else {
            0.0
        };
        quantize(n)
    }
}

/// Regions and delta weights for the non-default masters of one axis.
#[derive(Debug, Clone)]
pub(crate) struct VariationModel {
    /// Region per master, in the caller's master order.
    pub regions: Vec<Region>,
    /// Processing order: indices into the caller's masters, outwards from the default.
    order: Vec<usize>,
    /// `weights[p][q]` (q < p): scalar of region `order[q]` at the location of master `order[p]`.
    weights: Vec<Vec<f64>>,
}

impl VariationModel {
    /// `locs` are the normalised, non-zero, pairwise distinct locations of the non-default masters.
    pub fn new(locs: &[f64]) -> Result<Self> {
        if locs.iter().any(|l| !l.is_finite() || *l == 0.0 || l.abs() > 1.0) {
            return Err(Error::Build("variation model: master locations must be non-zero and inside -1..=1".into()));
        }
        for (i, a) in locs.iter().enumerate() {
            if locs[..i].contains(a) {
                return Err(Error::Build("variation model: two masters share a location".into()));
            }
        }
        let min_v = locs.iter().copied().fold(0.0f64, f64::min);
        let max_v = locs.iter().copied().fold(0.0f64, f64::max);
        // Negative side first, then positive; each side outwards from the default.
        let mut order: Vec<usize> = (0..locs.len()).collect();
        order.sort_by(|&a, &b| {
            (locs[a] > 0.0, locs[a].abs())
                .partial_cmp(&(locs[b] > 0.0, locs[b].abs()))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut regions = vec![Region { start: 0.0, peak: 0.0, end: 0.0 }; locs.len()];
        for (p, &i) in order.iter().enumerate() {
            let v = locs[i];
            let mut r = if v > 0.0 {
                Region { start: 0.0, peak: v, end: max_v }
            } else {
                Region { start: min_v, peak: v, end: 0.0 }
            };
            for &j in &order[..p] {
                let prev = locs[j];
                if prev == v || !(r.start < prev && prev < r.end) {
                    continue;
                }
                if prev < v {
                    r.start = prev;
                } else {
                    r.end = prev;
                }
            }
            regions[i] = r;
        }
        let weights = order
            .iter()
            .enumerate()
            .map(|(p, &i)| order[..p].iter().map(|&j| regions[j].scalar(locs[i])).collect())
            .collect();
        Ok(Self { regions, order, weights })
    }

    /// Integer deltas for every master. `diffs[m]` = master `m` minus the default (same length for
    /// all masters); the result has the same shape, in the caller's master order.
    pub fn deltas(&self, diffs: &[Vec<i32>]) -> Vec<Vec<i32>> {
        let mut out: Vec<Vec<i32>> = vec![Vec::new(); diffs.len()];
        for (p, &i) in self.order.iter().enumerate() {
            let mut d: Vec<i32> = Vec::with_capacity(diffs[i].len());
            for (k, &v) in diffs[i].iter().enumerate() {
                let mut acc = v as f64;
                for (q, &j) in self.order[..p].iter().enumerate() {
                    let w = self.weights[p][q];
                    if w != 0.0 {
                        acc -= w * out[j][k] as f64;
                    }
                }
                d.push(acc.round() as i32);
            }
            out[i] = d;
        }
        out
    }

    /// Value of one item at normalised coordinate `x` given its default and per-master deltas.
    #[cfg(test)]
    pub fn interpolate(&self, default: f64, deltas: &[f64], x: f64) -> f64 {
        default + self.regions.iter().zip(deltas).map(|(r, d)| r.scalar(x) * d).sum::<f64>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalisation_is_piecewise_linear() {
        let a = AxisRange { min: 300.0, default: 400.0, max: 900.0 };
        assert_eq!(a.normalize(300.0), -1.0);
        assert_eq!(a.normalize(400.0), 0.0);
        assert_eq!(a.normalize(900.0), 1.0);
        assert_eq!(a.normalize(650.0), 0.5);
        assert_eq!(a.normalize(350.0), -0.5);
        assert_eq!(a.normalize(5000.0), 1.0);
    }

    #[test]
    fn regions_follow_neighbouring_masters() {
        // default 0, masters at -1, 0.25, 0.75 and 1
        let m = VariationModel::new(&[1.0, -1.0, 0.25, 0.75]).unwrap();
        assert_eq!(m.regions[1], Region { start: -1.0, peak: -1.0, end: 0.0 });
        assert_eq!(m.regions[2], Region { start: 0.0, peak: 0.25, end: 1.0 });
        assert_eq!(m.regions[3], Region { start: 0.25, peak: 0.75, end: 1.0 });
        assert_eq!(m.regions[0], Region { start: 0.75, peak: 1.0, end: 1.0 });
    }

    #[test]
    fn model_interpolates_masters_piecewise_linearly() {
        let locs = [-0.5, 0.4, 1.0];
        let m = VariationModel::new(&locs).unwrap();
        let masters = [10.0f64, 70.0, -20.0];
        let diffs: Vec<Vec<i32>> = masters.iter().map(|v| vec![*v as i32]).collect();
        let d = m.deltas(&diffs);
        let deltas: Vec<f64> = d.iter().map(|v| v[0] as f64).collect();
        for (l, v) in locs.iter().zip(&masters) {
            assert!((m.interpolate(0.0, &deltas, *l) - v).abs() < 1e-6, "{l}");
        }
        // between 0.4 and 1.0 it is linear
        let mid = m.interpolate(0.0, &deltas, 0.7);
        assert!((mid - (70.0 + (-20.0 - 70.0) * 0.5)).abs() < 1e-6);
        // between default and 0.4 linear from 0
        assert!((m.interpolate(0.0, &deltas, 0.2) - 35.0).abs() < 1e-6);
        // beyond the outermost master it holds
        assert!((m.interpolate(0.0, &deltas, 1.0) - -20.0).abs() < 1e-6);
    }

    #[test]
    fn rounded_deltas_still_hit_every_master() {
        let locs = [0.3, 0.6, 1.0, -0.7];
        let m = VariationModel::new(&locs).unwrap();
        let masters = [[7, -3, 100], [13, 1, -41], [29, 5, 77], [-9, 8, 3]];
        let diffs: Vec<Vec<i32>> = masters.iter().map(|v| v.to_vec()).collect();
        let d = m.deltas(&diffs);
        for (mi, l) in locs.iter().enumerate() {
            for k in 0..3 {
                let deltas: Vec<f64> = d.iter().map(|v| v[k] as f64).collect();
                let got = m.interpolate(0.0, &deltas, *l);
                assert!((got - masters[mi][k] as f64).abs() <= 0.5 + 1e-9, "master {mi} point {k}: {got}");
            }
        }
    }

    #[test]
    fn bad_locations_are_rejected() {
        assert!(VariationModel::new(&[0.0]).is_err());
        assert!(VariationModel::new(&[0.5, 0.5]).is_err());
        assert!(VariationModel::new(&[1.5]).is_err());
        assert!(VariationModel::new(&[]).unwrap().regions.is_empty());
    }
}
