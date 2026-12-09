//! Optical side bearings (docs/SPACING.md).
//!
//! Area-based spacing in the spirit of HT Letterspacer: for every glyph a LEFT and a RIGHT profile
//! (distance from the outermost ink in a vertical zone to the outline, per horizontal slice) is
//! measured; the bearing is whatever makes the *white area* beside the glyph match a target that
//! depends on the glyph category. Open shapes (`C E T V A`) are limited by `depth`.
//!
//! Diagnostics: `MF060` (info) summary.

use kurbo::{BezPath, PathEl, Shape};
use myfonty_model::{Diagnostic, SpacingConfig};
use unicode_normalization::UnicodeNormalization;

use crate::Mapping;

/// Slices per em for profile sampling.
const SLICES_PER_EM: f64 = 200.0;
/// Flattening tolerance (font units).
const FLATTEN_TOL: f64 = 0.25;
/// Share of the probed (clamped) white area that is subtracted from the target (see SPACING.md).
const PROBE_WEIGHT: f64 = 1.0;
/// A bearing never drops below this share of the category target (open shapes must not touch).
const MIN_SHARE: f64 = 0.15;

/// Vertical zone a glyph is measured in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    /// baseline .. x-height
    XHeight,
    /// baseline .. cap height
    Cap,
    /// the glyph's own ink extent (punctuation and symbols)
    Ink,
}

/// Glyph kind (selects the target white area).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Lower,
    Upper,
    Digit,
    Punct,
    Bracket,
    Symbol,
    Dash,
    Other,
}

/// Measured shape of one side of a glyph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Shape4 {
    Straight,
    Mixed,
    Round,
    Diagonal,
}

/// Static description of a glyph category.
#[derive(Debug, Clone, Copy)]
pub struct Category {
    pub zone: Zone,
    pub kind: Kind,
    /// Small marks behave like a wall over the whole band when kerned (`. , : ; ' "`).
    pub wall: bool,
}

/// Kind -> (reference: true = x-height, false = cap height, mean white depth per side as a share of it).
const KIND_TARGET: &[(Kind, bool, f64)] = &[
    (Kind::Lower, true, 0.135),
    (Kind::Upper, false, 0.118),
    (Kind::Digit, false, 0.105),
    (Kind::Punct, false, 0.095),
    (Kind::Bracket, false, 0.075),
    (Kind::Symbol, false, 0.080),
    (Kind::Dash, false, 0.060),
    (Kind::Other, false, 0.090),
];

/// Shape -> factor on the target area.
const SHAPE_FACTOR: &[(Shape4, f64)] =
    &[(Shape4::Straight, 1.0), (Shape4::Mixed, 1.05), (Shape4::Round, 1.12), (Shape4::Diagonal, 1.0)];

/// Explicit character rules (first match wins); everything else is classified by Unicode class.
const CHAR_RULES: &[(&str, Zone, Kind, bool)] = &[
    (".,:;", Zone::Ink, Kind::Punct, true),
    ("'\"`\u{2018}\u{2019}\u{201a}\u{201b}\u{201c}\u{201d}\u{201e}", Zone::Ink, Kind::Punct, true),
    ("!?\u{a1}\u{bf}", Zone::Ink, Kind::Punct, false),
    ("()[]{}", Zone::Cap, Kind::Bracket, false),
    ("/\\|", Zone::Cap, Kind::Bracket, false),
    ("-\u{2010}\u{2011}\u{2012}\u{2013}\u{2014}_", Zone::Ink, Kind::Dash, false),
    ("+=<>~\u{d7}\u{f7}\u{b1}\u{2212}", Zone::Ink, Kind::Symbol, false),
];

/// Category of a character (`None` = unmapped / ligature without a character).
pub fn categorize(c: Option<char>) -> Category {
    let other = Category { zone: Zone::Ink, kind: Kind::Other, wall: false };
    let Some(c) = c else { return other };
    if let Some((_, zone, kind, wall)) = CHAR_RULES.iter().find(|(set, ..)| set.contains(c)) {
        return Category { zone: *zone, kind: *kind, wall: *wall };
    }
    let base = c.to_string().nfd().next().unwrap_or(c);
    if base.is_alphabetic() && base.is_lowercase() {
        Category { zone: Zone::XHeight, kind: Kind::Lower, wall: false }
    } else if base.is_alphabetic() && base.is_uppercase() {
        Category { zone: Zone::Cap, kind: Kind::Upper, wall: false }
    } else if base.is_numeric() {
        Category { zone: Zone::Cap, kind: Kind::Digit, wall: false }
    } else {
        other
    }
}

/// The character a mapping stands for (alternates follow their base, ligatures their first char).
pub fn mapping_char(m: &Mapping) -> Option<char> {
    match m {
        Mapping::Codepoint(c) => Some(*c),
        Mapping::Alternate { base, .. } => mapping_char(base),
        Mapping::Ligature(l) => l.first().copied(),
        _ => None,
    }
}

/// Font-wide numbers spacing needs (font units).
#[derive(Debug, Clone, Copy)]
pub struct Ctx {
    pub upem: f64,
    pub xh: f64,
    pub cap: f64,
    pub depth: f64,
    pub looseness: f64,
    pub tracking: f64,
    pub step: f64,
}

impl Ctx {
    pub fn new(cfg: &SpacingConfig, upem: f64, xh: f64, cap: f64) -> Self {
        let looseness = if cfg.looseness.is_finite() && cfg.looseness > 0.0 { f64::from(cfg.looseness) } else { 1.0 };
        let depth_pct = if cfg.depth.is_finite() && cfg.depth > 0.0 { f64::from(cfg.depth) } else { 15.0 };
        Self {
            upem,
            xh,
            cap,
            depth: xh * depth_pct / 100.0,
            looseness,
            tracking: f64::from(cfg.tracking),
            step: upem / SLICES_PER_EM,
        }
    }

    /// Vertical zone `(y0, y1)` of a category for a glyph whose ink spans `ink_y`.
    pub fn zone_range(&self, z: Zone, ink_y: (f64, f64)) -> (f64, f64) {
        match z {
            Zone::XHeight => (0.0, self.xh),
            Zone::Cap => (0.0, self.cap),
            Zone::Ink => ink_y,
        }
    }
}

/// Horizontal outline extent per slice. Slice `k` samples `y = (k + 0.5) * step`.
#[derive(Debug, Clone)]
pub struct Profile {
    pub k0: i32,
    pub lo: Vec<f32>,
    pub hi: Vec<f32>,
    pub step: f64,
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
}

impl Profile {
    /// Measure an outline (any curve types; flattened).
    pub fn new(outline: &BezPath, step: f64) -> Option<Self> {
        if outline.elements().is_empty() {
            return None;
        }
        let bb = outline.bounding_box();
        if !(bb.width().is_finite() && bb.height().is_finite()) {
            return None;
        }
        let mut segs: Vec<[f64; 4]> = Vec::new();
        let mut start = None;
        let mut cur = None;
        kurbo::flatten(outline.elements().iter().copied(), FLATTEN_TOL, |el| match el {
            PathEl::MoveTo(p) => {
                if let (Some(s), Some(c)) = (start, cur) {
                    push_seg(&mut segs, c, s);
                }
                start = Some(p);
                cur = Some(p);
            }
            PathEl::LineTo(p) => {
                if let Some(c) = cur {
                    push_seg(&mut segs, c, p);
                }
                cur = Some(p);
            }
            PathEl::ClosePath => {
                if let (Some(s), Some(c)) = (start, cur) {
                    push_seg(&mut segs, c, s);
                }
                cur = start;
            }
            _ => {}
        });
        if let (Some(s), Some(c)) = (start, cur) {
            push_seg(&mut segs, c, s);
        }
        let k0 = ((bb.y0 / step) - 0.5).floor() as i32;
        let k1 = ((bb.y1 / step) - 0.5).ceil() as i32;
        let n = (k1 - k0 + 1).max(1) as usize;
        let mut lo = vec![f32::NAN; n];
        let mut hi = vec![f32::NAN; n];
        for s in &segs {
            let (xa, ya, xb, yb) = (s[0], s[1], s[2], s[3]);
            let (ylo, yhi, xl) = if ya < yb { (ya, yb, xa) } else { (yb, ya, xb) };
            let slope = (xb - xa) / (yb - ya);
            let ka = ((ylo / step) - 0.5).ceil() as i32;
            let kb = ((yhi / step) - 0.5).ceil() as i32; // exclusive
            for k in ka..kb {
                let i = (k - k0) as usize;
                if i >= n {
                    continue;
                }
                let y = (f64::from(k) + 0.5) * step;
                let x = (xl + (y - ylo) * slope) as f32;
                if lo[i].is_nan() || x < lo[i] {
                    lo[i] = x;
                }
                if hi[i].is_nan() || x > hi[i] {
                    hi[i] = x;
                }
            }
        }
        Some(Self { k0, lo, hi, step, x0: bb.x0, x1: bb.x1, y0: bb.y0, y1: bb.y1 })
    }

    /// Slice index range `[ka, kb)` covering the vertical range `(y0, y1)`.
    pub fn k_range(&self, y0: f64, y1: f64) -> (i32, i32) {
        (((y0 / self.step) - 0.5).ceil() as i32, ((y1 / self.step) - 0.5).ceil() as i32)
    }

    pub fn left(&self, k: i32) -> Option<f64> {
        let v = *self.lo.get(usize::try_from(k - self.k0).ok()?)?;
        (!v.is_nan()).then_some(f64::from(v))
    }

    pub fn right(&self, k: i32) -> Option<f64> {
        let v = *self.hi.get(usize::try_from(k - self.k0).ok()?)?;
        (!v.is_nan()).then_some(f64::from(v))
    }
}

fn push_seg(segs: &mut Vec<[f64; 4]>, a: kurbo::Point, b: kurbo::Point) {
    if (a.y - b.y).abs() > 1e-9 {
        segs.push([a.x, a.y, b.x, b.y]);
    }
}

/// Which side of the glyph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// One measured side inside a zone.
#[derive(Debug, Clone)]
pub struct SideMeasure {
    /// Outermost x inside the zone (`min` for left, `max` for right).
    pub edge: f64,
    /// Depth per slice (`NaN` = no ink in the slice), slice index starting at `ka`.
    pub depth: Vec<f64>,
    pub ka: i32,
}

impl SideMeasure {
    pub fn new(p: &Profile, side: Side, range: (f64, f64)) -> Option<Self> {
        let (ka, kb) = p.k_range(range.0, range.1);
        let get = |k: i32| if side == Side::Left { p.left(k) } else { p.right(k) };
        let mut edge: Option<f64> = None;
        for k in ka..kb {
            if let Some(x) = get(k) {
                edge = Some(match (edge, side) {
                    (None, _) => x,
                    (Some(e), Side::Left) => e.min(x),
                    (Some(e), Side::Right) => e.max(x),
                });
            }
        }
        let edge = edge?;
        let depth = (ka..kb).map(|k| get(k).map_or(f64::NAN, |x| (x - edge).abs())).collect();
        Some(Self { edge, depth, ka })
    }

    /// Mean depth over the zone with each slice clamped to `limit`; slices without ink count as `limit`.
    pub fn mean_clamped(&self, limit: f64) -> f64 {
        if self.depth.is_empty() {
            return limit;
        }
        self.depth.iter().map(|d| if d.is_nan() { limit } else { d.min(limit) }).sum::<f64>() / self.depth.len() as f64
    }

    /// Classify the shape from the depth profile (relative to the zone height `h`).
    pub fn shape(&self, h: f64) -> Shape4 {
        let v: Vec<(f64, f64)> =
            self.depth.iter().enumerate().filter(|(_, d)| !d.is_nan()).map(|(i, d)| (i as f64, *d)).collect();
        if v.len() < 4 || h <= 0.0 {
            return Shape4::Straight;
        }
        let n = v.len() as f64;
        let flat = v.iter().filter(|(_, d)| *d < 0.035 * h).count() as f64 / n;
        if flat >= 0.6 {
            return Shape4::Straight;
        }
        let (mx, my) = (v.iter().map(|p| p.0).sum::<f64>() / n, v.iter().map(|p| p.1).sum::<f64>() / n);
        let sxx: f64 = v.iter().map(|p| (p.0 - mx).powi(2)).sum();
        let syy: f64 = v.iter().map(|p| (p.1 - my).powi(2)).sum();
        let sxy: f64 = v.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
        let r2 = if sxx > 0.0 && syy > 0.0 { sxy * sxy / (sxx * syy) } else { 0.0 };
        let range = v.iter().map(|p| p.1).fold(0.0, f64::max);
        if r2 >= 0.85 && range > 0.1 * h {
            Shape4::Diagonal
        } else if flat >= 0.3 {
            Shape4::Mixed
        } else {
            Shape4::Round
        }
    }
}

fn kind_target(kind: Kind, ctx: &Ctx) -> f64 {
    let (is_xh, share) = KIND_TARGET.iter().find(|(k, ..)| *k == kind).map_or((false, 0.09), |(_, x, s)| (*x, *s));
    share * if is_xh { ctx.xh } else { ctx.cap } * ctx.looseness
}

fn shape_factor(s: Shape4) -> f64 {
    SHAPE_FACTOR.iter().find(|(k, _)| *k == s).map_or(1.0, |(_, f)| *f)
}

/// Result of measuring one glyph.
#[derive(Debug, Clone)]
pub struct Measured {
    pub category: Category,
    pub zone: (f64, f64),
    pub lsb: f64,
    pub rsb: f64,
    pub left_shape: Shape4,
    pub right_shape: Shape4,
}

/// Optical (unrounded, before tracking) bearings of one glyph relative to its bbox.
pub fn measure(profile: &Profile, cat: Category, ctx: &Ctx) -> Option<Measured> {
    let zone = ctx.zone_range(cat.zone, (profile.y0, profile.y1));
    let h = zone.1 - zone.0;
    if h <= 0.0 {
        return None;
    }
    let l = SideMeasure::new(profile, Side::Left, zone);
    let r = SideMeasure::new(profile, Side::Right, zone);
    let (l, r) = (l?, r?);
    let target = kind_target(cat.kind, ctx);
    let side = |m: &SideMeasure, bbox_edge: f64, left: bool| -> (f64, Shape4) {
        let shape = m.shape(h);
        let t = target * shape_factor(shape);
        let sb_zone = (t - PROBE_WEIGHT * m.mean_clamped(ctx.depth)).max(MIN_SHARE * t);
        // The zone edge may be inside the bbox (parts beyond the zone, e.g. an f hook): subtract the protrusion.
        let protrusion = if left { m.edge - bbox_edge } else { bbox_edge - m.edge };
        ((sb_zone - protrusion).max(0.0), shape)
    };
    let (lsb, ls) = side(&l, profile.x0, true);
    let (rsb, rs) = side(&r, profile.x1, false);
    Some(Measured { category: cat, zone, lsb, rsb, left_shape: ls, right_shape: rs })
}

/// Final bearing record of one glyph, exposed to the UI (font units).
#[derive(Debug, Clone, PartialEq)]
pub struct GlyphSpacing {
    pub name: String,
    pub lsb: f64,
    pub rsb: f64,
    pub advance: u16,
    /// `auto` (optical), `uniform`, `keep` or `override`.
    pub source: &'static str,
}

/// Result of applying spacing to the placed glyph set.
#[derive(Debug, Clone, Default)]
pub struct SpacingReport {
    pub glyphs: Vec<GlyphSpacing>,
    pub median_lsb: f64,
    pub median_rsb: f64,
}

/// Input of [`apply`] per glyph.
pub struct SpaceInput<'a> {
    pub name: &'a str,
    pub mapping: &'a Mapping,
    pub lsb_override: Option<f64>,
    pub rsb_override: Option<f64>,
    /// The glyph has an explicit advance override: left alone.
    pub fixed_advance: bool,
    /// A `scale` override is set: the size check is skipped.
    pub scale_set: bool,
}

fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    let m = v.len() / 2;
    if v.len() % 2 == 1 { v[m] } else { (v[m - 1] + v[m]) / 2.0 }
}

/// Re-space placed glyphs in `ink` mode: `outlines[i]` / `advances[i]` are rewritten.
/// `uniform_sb` is the old fixed bearing (used by `uniform` mode and for fall-backs).
pub fn apply(
    cfg: &SpacingConfig,
    ctx: &Ctx,
    uniform_sb: f64,
    inputs: &[SpaceInput<'_>],
    outlines: &mut [BezPath],
    advances: &mut [u16],
    diags: &mut Vec<Diagnostic>,
) -> SpacingReport {
    use myfonty_model::SpacingMode;
    let auto = cfg.mode == SpacingMode::Auto;
    let mut report = SpacingReport::default();
    let (mut ls, mut rs) = (Vec::new(), Vec::new());
    for (i, inp) in inputs.iter().enumerate() {
        let outline = &mut outlines[i];
        let Some(profile) = Profile::new(outline, ctx.step) else { continue };
        let (x0, x1) = (profile.x0, profile.x1);
        let w = x1 - x0;
        let (mut lsb, mut rsb, mut source) = (uniform_sb, uniform_sb, "uniform");
        if cfg.mode == SpacingMode::Keep {
            lsb = x0;
            rsb = f64::from(advances[i]) - x1;
            source = "keep";
        } else if auto && !inp.fixed_advance {
            let cat = categorize(mapping_char(inp.mapping));
            if let Some(m) = measure(&profile, cat, ctx) {
                (lsb, rsb, source) = (m.lsb + ctx.tracking, m.rsb + ctx.tracking, "auto");
            }
        } else if cfg.mode == SpacingMode::Uniform {
            lsb += ctx.tracking;
            rsb += ctx.tracking;
        }
        if inp.fixed_advance && cfg.mode != SpacingMode::Keep {
            lsb = x0;
            rsb = f64::from(advances[i]) - x1;
        }
        if let Some(v) = inp.lsb_override {
            lsb = v;
            source = "override";
        }
        if let Some(v) = inp.rsb_override {
            rsb = v;
            source = "override";
        }
        let lsb = lsb.round();
        let adv_f = (lsb + w + rsb).round();
        let adv = adv_f.clamp(0.0, f64::from(u16::MAX));
        // Translate in 0.01 steps so the output grid is preserved.
        let dx = ((lsb - x0) * 100.0).round() / 100.0;
        if dx != 0.0 {
            outline.apply_affine(kurbo::Affine::translate((dx, 0.0)));
        }
        advances[i] = adv as u16;
        let real_rsb = adv - (x1 + dx);
        report.glyphs.push(GlyphSpacing {
            name: inp.name.to_string(),
            lsb,
            rsb: real_rsb,
            advance: adv as u16,
            source,
        });
        ls.push(lsb);
        rs.push(real_rsb);
    }
    report.median_lsb = median(ls);
    report.median_rsb = median(rs);
    let mode = match cfg.mode {
        myfonty_model::SpacingMode::Auto => "auto",
        myfonty_model::SpacingMode::Uniform => "uniform",
        myfonty_model::SpacingMode::Keep => "keep",
    };
    diags.push(Diagnostic::info(
        "MF060",
        format!(
            "spacing: mode={mode}, looseness={:.2}, depth={:.0}% of x-height ({:.0} units), tracking={}, median lsb={:.0} rsb={:.0} over {} glyph(s)",
            ctx.looseness,
            ctx.depth / ctx.xh.max(1.0) * 100.0,
            ctx.depth,
            cfg.tracking,
            report.median_lsb,
            report.median_rsb,
            report.glyphs.len()
        ),
    ));
    report
}

// ---------------------------------------------------------------------------------------------
// Sizing sanity (MF063)
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum Reference {
    Cap,
    XHeight,
    Ascender,
    XHeightDescender,
}

/// `(characters, reference, min height, max height (relative to reference), max width / height)`.
const SIZE_RULES: &[(&str, Reference, f64, f64, f64)] = &[
    ("ABCDEFGHIJKLMNOPQRSTUVWXYZ", Reference::Cap, 0.82, 1.22, 1.9),
    ("acemnorsuvwxz", Reference::XHeight, 0.78, 1.28, 2.6),
    ("bdhkl", Reference::Ascender, 0.82, 1.18, 1.3),
    ("gpqy", Reference::XHeightDescender, 0.78, 1.22, 1.5),
    ("0123456789", Reference::Cap, 0.82, 1.22, 1.3),
    ("()[]{}", Reference::Cap, 0.8, 1.7, 0.7),
    (".,", Reference::Cap, 0.0, 0.55, 1.6),
    (":", Reference::Cap, 0.0, 0.9, 1.0),
    // A semicolon is an x-height dot plus a tail that hangs below the baseline, so it is
    // normally about as tall as a capital and often taller.
    (";", Reference::Cap, 0.0, 1.45, 1.0),
    ("'\"\u{2018}\u{2019}\u{201c}\u{201d}", Reference::Cap, 0.0, 0.5, 2.0),
    ("-", Reference::Cap, 0.0, 0.3, 12.0),
];

/// Warn about glyphs whose measured ink box is implausible for what they are labelled (`MF063`).
/// Heights are compared with tolerant class ranges, so normal designs never trigger it.
pub fn check_sizes(
    refs: &crate::placement::RefMetrics,
    inputs: &[SpaceInput<'_>],
    outlines: &[BezPath],
    diags: &mut Vec<Diagnostic>,
) {
    for (inp, outline) in inputs.iter().zip(outlines) {
        let Mapping::Codepoint(c) = inp.mapping else { continue };
        if inp.scale_set || outline.elements().is_empty() {
            continue;
        }
        let Some((_, reference, lo, hi, aspect)) = SIZE_RULES.iter().find(|(set, ..)| set.contains(*c)) else {
            continue;
        };
        let bb = outline.bounding_box();
        let (w, h) = (bb.width(), bb.height());
        let r = match reference {
            Reference::Cap => refs.cap,
            Reference::XHeight => refs.xh,
            Reference::Ascender => refs.asc,
            Reference::XHeightDescender => refs.xh + refs.desc,
        };
        if r <= 0.0 || h <= 0.0 {
            continue;
        }
        let bad_height = h < lo * r || h > hi * r;
        let bad_aspect = w > aspect * h;
        if bad_height || bad_aspect {
            let expected = if *lo > 0.0 { (lo + hi) / 2.0 * r } else { hi * r / 2.0 };
            diags.push(
                Diagnostic::warning(
                    "MF063",
                    format!(
                        "glyph `{}` looks mis-sized or mislabeled: expected ~{expected:.0} tall, found {w:.0} wide x {h:.0} tall - \
                         check the file name or set glyphs.<stem>.scale/align",
                        inp.name
                    ),
                )
                .with_glyph(inp.name),
            );
        }
    }
}
