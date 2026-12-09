//! Scaling, baseline placement and spacing (docs/PLACEMENT.md).
//!
//! Input: glyph drawings in SVG user units (y-down, viewBox origin at 0,0) as produced by
//! [`crate::svg`]. Output: outlines in font units (y-up, baseline at y = 0) and integer
//! advances.
//!
//! Diagnostics: `MF030` (info) modes/scale/reference metrics, `MF031` (info) reference
//! metrics that had to be defaulted, `MF032` (warning) unknown `align` override, `MF033`
//! (warning) advance clamped, `MF034` (warning) invalid scale configuration, `MF035` (info)
//! default metrics scaled to a non-1000 `units_per_em`.

use std::collections::HashMap;

use kurbo::{Affine, BezPath, Rect, Shape};
use myfonty_model::{Diagnostic, GlyphOverride, HorizontalMode, MetricsConfig, ScaleMode, VerticalMode};
use unicode_normalization::UnicodeNormalization;

use crate::Mapping;
use crate::orient;

/// Fraction of glyphs that must share one viewBox height to detect `frame` mode.
const FRAME_SHARE: f64 = 0.8;
/// Relative tolerance when comparing viewBox heights.
const HEIGHT_TOLERANCE: f64 = 0.005;
/// `viewBox width ~= ink width` tolerance for `ink` horizontal mode.
const INK_WIDTH_TOLERANCE: f64 = 0.02;
/// `viewBox height ~= ink height` tolerance: ink this close to the full height is "tight".
const INK_HEIGHT_TOLERANCE: f64 = 0.02;
/// Fraction of glyphs whose ink must leave room inside the viewBox height (padding) before a
/// shared viewBox height is accepted as a shared artboard (`frame` mode).
const PADDED_SHARE: f64 = 0.6;
/// Fraction of glyphs that must be ink-tight to detect `ink` horizontal mode.
const INK_SHARE: f64 = 0.5;
/// Maximum overshoot (fraction of the reference height) a `Round` glyph may have.
const MAX_OVERSHOOT: f64 = 0.12;
/// Output coordinate precision (font units).
const OUTPUT_STEP: f64 = 0.01;

/// Letters whose height defines the cap height (flat tops and bottoms).
const CAP_LETTERS: &str = "EFHILTZ";
/// Flat-topped lowercase letters defining the x-height.
const XHEIGHT_LETTERS: &str = "xzvwunrm";
/// Flat-topped ascenders.
const ASCENDER_LETTERS: &str = "lhk";
/// Letters with a descender (their height minus the x-height is the descender depth).
const DESCENDER_LETTERS: &str = "pqgy";

/// One glyph drawing to place.
#[derive(Debug, Clone)]
pub struct GlyphInput<'a> {
    pub name: &'a str,
    pub mapping: &'a Mapping,
    /// viewBox size (SVG user units).
    pub width: f64,
    pub height: f64,
    /// Outline in SVG user units, y-down.
    pub outline: &'a BezPath,
    /// Bounding box of `outline`.
    pub ink: Option<Rect>,
    pub over: Option<&'a GlyphOverride>,
}

/// A placed glyph: font units, y-up, baseline at 0.
#[derive(Debug, Clone)]
pub struct PlacedGlyph {
    pub outline: BezPath,
    pub advance: u16,
}

/// Reference heights in font units (docs/PLACEMENT.md section 3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RefMetrics {
    pub cap: f64,
    pub xh: f64,
    pub asc: f64,
    /// Descender depth (positive).
    pub desc: f64,
    pub overshoot: f64,
}

/// What the placement stage decided.
#[derive(Debug, Clone)]
pub struct Plan {
    /// Resolved mode: `Frame` or `Tight` (never `Auto`).
    pub vertical: VerticalMode,
    /// Resolved mode: `Ink` or `Frame` (never `Auto`).
    pub horizontal: HorizontalMode,
    /// Font units per SVG user unit.
    pub scale: f64,
    pub refs: RefMetrics,
    /// Names of reference metrics that could not be measured and use defaults.
    pub defaulted: Vec<&'static str>,
}

#[derive(Debug, Clone)]
pub struct Placement {
    /// One entry per input, same order.
    pub glyphs: Vec<PlacedGlyph>,
    pub plan: Plan,
    /// Measured from the placed glyphs (falls back to the reference / configured values).
    pub cap_height: i16,
    pub x_height: i16,
    pub diagnostics: Vec<Diagnostic>,
}

// ---------------------------------------------------------------------------------------------
// Placement classes (table driven)
// ---------------------------------------------------------------------------------------------

/// Which reference height a rule is relative to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefKind {
    Cap,
    XHeight,
    Ascender,
}

/// Vertical placement class (docs/PLACEMENT.md section 4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Class {
    /// Ink bottom on the baseline.
    Baseline,
    /// Round glyph overshooting `reference`: bottom = -(h - ref) / 2 (`both_ends`) or -(h - ref)
    /// when only the bottom is round. Only when `0 < h - ref <= 12 % ref`.
    Round { reference: RefKind, both_ends: bool },
    /// Top at the x-height.
    TopXHeight,
    /// Top aligned with the top of another glyph (`fallback` height when it is absent).
    TopSameAs { glyph: char, fallback: RefKind },
    /// Top at the cap height.
    TopCap,
    /// Dot sits on the baseline, tail hangs below: bottom = width - height.
    Comma,
    /// Centred on `fraction * reference`.
    Axis { reference: RefKind, fraction: f64 },
    /// Bottom at the descender depth.
    Underscore,
    /// Centred between descender and cap height.
    Span,
    /// Centred on half the cap height.
    CenterCap,
}

/// One row of the class table: a class, its `align` name and the characters it applies to.
#[derive(Debug, Clone, Copy)]
pub struct ClassDef {
    pub name: &'static str,
    pub class: Class,
    pub chars: &'static str,
}

const fn round(reference: RefKind, both_ends: bool) -> Class {
    Class::Round { reference, both_ends }
}

/// The single source of truth for class selection. Characters not listed are `Baseline`.
pub const CLASS_TABLE: &[ClassDef] = &[
    ClassDef { name: "baseline", class: Class::Baseline, chars: "" },
    ClassDef { name: "round-cap", class: round(RefKind::Cap, true), chars: "OCGS03689" },
    ClassDef { name: "round-cap-bottom", class: round(RefKind::Cap, false), chars: "UJ" },
    ClassDef { name: "round-xheight", class: round(RefKind::XHeight, true), chars: "oceas" },
    ClassDef { name: "round-xheight-bottom", class: round(RefKind::XHeight, false), chars: "u" },
    ClassDef { name: "round-ascender-bottom", class: round(RefKind::Ascender, false), chars: "bd" },
    ClassDef { name: "top-xheight", class: Class::TopXHeight, chars: "gpqy" },
    ClassDef { name: "top-same-as-i", class: Class::TopSameAs { glyph: 'i', fallback: RefKind::Ascender }, chars: "j" },
    ClassDef { name: "semicolon", class: Class::TopSameAs { glyph: ':', fallback: RefKind::XHeight }, chars: ";" },
    ClassDef {
        name: "top-cap",
        class: Class::TopCap,
        chars: "Q'\"`^*\u{2122}\u{b0}\u{2018}\u{2019}\u{201c}\u{201d}\u{b9}\u{b2}\u{b3}\u{aa}\u{ba}",
    },
    ClassDef { name: "comma", class: Class::Comma, chars: ",\u{201a}\u{201e}" },
    ClassDef {
        name: "axis",
        class: Class::Axis { reference: RefKind::Cap, fraction: 0.5 },
        chars: "+=<>\u{d7}\u{f7}\u{b1}~\u{2212}",
    },
    ClassDef {
        name: "dash",
        class: Class::Axis { reference: RefKind::XHeight, fraction: 0.55 },
        chars: "-\u{2013}\u{2014}",
    },
    ClassDef { name: "underscore", class: Class::Underscore, chars: "_" },
    ClassDef { name: "span", class: Class::Span, chars: "()[]{}|/\\" },
    ClassDef { name: "center-cap", class: Class::CenterCap, chars: "@\u{a9}\u{ae}$\u{a7}" },
];

/// Class for a literal character (no accent handling).
fn class_of_char(c: char) -> Class {
    CLASS_TABLE.iter().find(|d| d.chars.contains(c)).map_or(Class::Baseline, |d| d.class)
}

/// Class for a character, inheriting from the NFD base letter for accented characters.
/// Round overshoot is disabled for accented characters (the accent changes the height).
pub fn class_for_char(c: char) -> Class {
    let mut decomposed = std::iter::once(c).nfd();
    let base = decomposed.next().unwrap_or(c);
    if base != c && decomposed.next().is_some() {
        return match class_of_char(base) {
            Class::Round { .. } => Class::Baseline,
            other => other,
        };
    }
    class_of_char(c)
}

/// Parse a per-glyph `align` override: any [`CLASS_TABLE`] name, or `top-same-as:<char>`.
pub fn parse_align(s: &str) -> Option<Class> {
    let s = s.trim().to_lowercase().replace('_', "-");
    if let Some(def) = CLASS_TABLE.iter().find(|d| d.name == s) {
        return Some(def.class);
    }
    let rest = s.strip_prefix("top-same-as:")?;
    let mut it = rest.chars();
    match (it.next(), it.next()) {
        (Some(glyph), None) => Some(Class::TopSameAs { glyph, fallback: RefKind::Ascender }),
        _ => None,
    }
}

/// Character a mapping stands for (alternates follow their base).
fn primary_char(m: &Mapping) -> Option<char> {
    match m {
        Mapping::Codepoint(c) => Some(*c),
        Mapping::Alternate { base, .. } => primary_char(base),
        _ => None,
    }
}

struct Env<'a> {
    refs: &'a RefMetrics,
    /// Global scale (font units per SVG unit).
    scale: f64,
    /// Ink heights of the set's glyphs by character (SVG units).
    heights: &'a HashMap<char, f64>,
}

impl Env<'_> {
    fn reference(&self, r: RefKind) -> f64 {
        match r {
            RefKind::Cap => self.refs.cap,
            RefKind::XHeight => self.refs.xh,
            RefKind::Ascender => self.refs.asc,
        }
    }

    /// y of the ink bottom relative to the baseline (font units, up is positive).
    fn bottom(&self, class: Class, h: f64, w: f64) -> f64 {
        match class {
            Class::Baseline => 0.0,
            Class::Round { reference, both_ends } => {
                let r = self.reference(reference);
                let over = h - r;
                if over > 0.0 && over <= MAX_OVERSHOOT * r { if both_ends { -over / 2.0 } else { -over } } else { 0.0 }
            }
            Class::TopXHeight => self.refs.xh - h,
            Class::TopSameAs { glyph, fallback } => {
                let top = self.heights.get(&glyph).map_or_else(|| self.reference(fallback), |t| t * self.scale);
                top - h
            }
            Class::TopCap => self.refs.cap - h,
            Class::Comma => w - h,
            Class::Axis { reference, fraction } => self.reference(reference) * fraction - h / 2.0,
            Class::Underscore => -self.refs.desc,
            Class::Span => (self.refs.cap - self.refs.desc) / 2.0 - h / 2.0,
            Class::CenterCap => self.refs.cap / 2.0 - h / 2.0,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Measuring
// ---------------------------------------------------------------------------------------------

fn median(mut v: Vec<f64>) -> Option<f64> {
    v.retain(|x| x.is_finite());
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 })
}

fn median_height(heights: &HashMap<char, f64>, letters: &str) -> Option<f64> {
    median(letters.chars().filter_map(|c| heights.get(&c).copied()).collect())
}

fn ink_heights(inputs: &[GlyphInput<'_>]) -> HashMap<char, f64> {
    let mut m = HashMap::new();
    for g in inputs {
        if let (Mapping::Codepoint(c), Some(ink)) = (g.mapping, g.ink)
            && ink.height() > 0.0
        {
            m.entry(*c).or_insert(ink.height());
        }
    }
    m
}

/// Largest cluster of (almost) equal viewBox heights: `(share, representative height)`.
fn modal_height(inputs: &[GlyphInput<'_>]) -> (f64, f64) {
    let hs: Vec<f64> = inputs.iter().map(|g| g.height).filter(|h| *h > 0.0 && h.is_finite()).collect();
    if hs.is_empty() {
        return (0.0, 0.0);
    }
    let mut best = (0usize, 0.0f64);
    for &h in &hs {
        let n = hs.iter().filter(|o| (**o - h).abs() <= HEIGHT_TOLERANCE * h).count();
        if n > best.0 || (n == best.0 && h < best.1) {
            best = (n, h);
        }
    }
    (best.0 as f64 / hs.len() as f64, best.1)
}

/// Fraction of glyphs (with ink) whose ink does NOT fill the viewBox height: evidence that the
/// viewBox is a shared artboard with padding rather than a crop around each glyph.
fn padded_share(inputs: &[GlyphInput<'_>]) -> f64 {
    let cands: Vec<_> = inputs.iter().filter(|g| g.ink.is_some() && g.height > 0.0).collect();
    if cands.is_empty() {
        return 0.0;
    }
    let padded =
        cands.iter().filter(|g| g.ink.is_some_and(|i| i.height() < g.height * (1.0 - INK_HEIGHT_TOLERANCE))).count();
    padded as f64 / cands.len() as f64
}

fn ink_share(inputs: &[GlyphInput<'_>]) -> f64 {
    let cands: Vec<_> = inputs.iter().filter(|g| g.ink.is_some() && g.width > 0.0).collect();
    if cands.is_empty() {
        return 0.0;
    }
    let tight = cands
        .iter()
        .filter(|g| g.ink.is_some_and(|i| (g.width - i.width()).abs() <= INK_WIDTH_TOLERANCE * g.width))
        .count();
    tight as f64 / cands.len() as f64
}

// ---------------------------------------------------------------------------------------------
// Placement
// ---------------------------------------------------------------------------------------------

/// Metrics whose built-in defaults are absolute font units for a 1000-unit em.
/// Returns the effective metrics plus an `MF035` info diagnostic when anything was scaled.
///
/// When `units_per_em != 1000`, `ascent`, `descent`, `cap_height` and `side_bearing` that still
/// equal their 1000-upem default are scaled by `units_per_em / 1000` (so a 2048 em is filled the
/// same way as a 1000 em). Values that differ from the default are used as-is.
pub fn scale_default_metrics(cfg: &MetricsConfig) -> (MetricsConfig, Option<Diagnostic>) {
    if cfg.units_per_em == 1000 || cfg.units_per_em == 0 {
        return (cfg.clone(), None);
    }
    let def = MetricsConfig::default();
    let factor = f64::from(cfg.units_per_em) / f64::from(def.units_per_em);
    let mut out = cfg.clone();
    let mut notes = Vec::new();
    let mut scale = |name: &str, value: &mut i16, default: i16| {
        if *value == default {
            let scaled = (f64::from(default) * factor).round().clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
            *value = scaled;
            notes.push(format!("{name} {default} -> {scaled}"));
        }
    };
    scale("ascent", &mut out.ascent, def.ascent);
    scale("descent", &mut out.descent, def.descent);
    scale("cap_height", &mut out.cap_height, def.cap_height);
    scale("side_bearing", &mut out.side_bearing, def.side_bearing);
    let diag = (!notes.is_empty()).then(|| {
        Diagnostic::info(
            "MF035",
            format!(
                "units_per_em is {}: metrics still at their 1000-unit defaults were scaled by {factor:.3} ({}); \
                 set them explicitly to use other values (docs/PLACEMENT.md)",
                cfg.units_per_em,
                notes.join(", ")
            ),
        )
    });
    (out, diag)
}

/// Place all glyphs. Never fails: problems become diagnostics and sensible fallbacks.
pub fn place(cfg: &MetricsConfig, inputs: &[GlyphInput<'_>]) -> Placement {
    place_with_scale(cfg, inputs, None)
}

/// [`place`] with an optional scale decided elsewhere (a weight master is placed with the scale of
/// the base master so heavier and lighter weights line up, docs/WEIGHTS.md).
pub fn place_with_scale(cfg: &MetricsConfig, inputs: &[GlyphInput<'_>], forced_scale: Option<f64>) -> Placement {
    let mut diagnostics = Vec::new();
    let heights = ink_heights(inputs);

    // --- modes -------------------------------------------------------------------------------
    let (share, modal_h) = modal_height(inputs);
    let padded = padded_share(inputs);
    let (vertical, v_why) = match cfg.vertical {
        VerticalMode::Frame => (VerticalMode::Frame, "configured".to_string()),
        VerticalMode::Tight => (VerticalMode::Tight, "configured".to_string()),
        VerticalMode::Auto if !inputs.is_empty() && share >= FRAME_SHARE && padded >= PADDED_SHARE => (
            VerticalMode::Frame,
            format!(
                "auto: {:.0}% of viewBoxes share one height and {:.0}% of the ink leaves room inside it (shared artboard)",
                share * 100.0,
                padded * 100.0
            ),
        ),
        VerticalMode::Auto if !inputs.is_empty() && share >= FRAME_SHARE => (
            VerticalMode::Tight,
            format!(
                "auto: {:.0}% of viewBoxes share one height, but only {:.0}% of the ink leaves room inside it \
                 (tight crops of equal height, so the baseline is inferred per glyph)",
                share * 100.0,
                padded * 100.0
            ),
        ),
        VerticalMode::Auto => {
            (VerticalMode::Tight, format!("auto: only {:.0}% of viewBoxes share one height", share * 100.0))
        }
    };
    let ink_frac = ink_share(inputs);
    let (horizontal, h_why) = match cfg.horizontal {
        HorizontalMode::Ink => (HorizontalMode::Ink, "configured".to_string()),
        HorizontalMode::Frame => (HorizontalMode::Frame, "configured".to_string()),
        HorizontalMode::Auto if ink_frac > INK_SHARE || inputs.is_empty() => {
            (HorizontalMode::Ink, format!("auto: {:.0}% of viewBox widths match the ink width", ink_frac * 100.0))
        }
        HorizontalMode::Auto => (
            HorizontalMode::Frame,
            format!("auto: only {:.0}% of viewBox widths match the ink width", ink_frac * 100.0),
        ),
    };

    // --- scale -------------------------------------------------------------------------------
    let cap_svg = median_height(&heights, CAP_LETTERS);
    let tallest = inputs.iter().filter_map(|g| g.ink).map(|i| i.height()).fold(0.0f64, f64::max);
    let target_cap = f64::from(cfg.cap_height.max(1));
    let (scale, scale_why) = match cfg.scale {
        _ if forced_scale.is_some_and(|s| s.is_finite() && s > 0.0) => {
            (forced_scale.unwrap_or(1.0), "taken from the base master".to_string())
        }
        ScaleMode::Fixed(s) if s.is_finite() && s > 0.0 => (f64::from(s), "fixed".to_string()),
        other => {
            if let ScaleMode::Fixed(s) = other {
                diagnostics.push(Diagnostic::warning("MF034", format!("invalid fixed scale {s}; using auto")));
            }
            if vertical == VerticalMode::Frame && modal_h > 0.0 {
                let em = f64::from(cfg.ascent) + f64::from(cfg.descent.abs());
                (em / modal_h, format!("auto: viewBox height {modal_h:.2} -> ascent+descent {em}"))
            } else if let Some(c) = cap_svg.filter(|c| *c > 0.0) {
                (target_cap / c, format!("auto: cap height {target_cap} / flat-capital height {c:.3}"))
            } else if tallest > 0.0 {
                let t = 0.9 * f64::from(cfg.ascent);
                (t / tallest, format!("auto: no flat capitals; tallest glyph {tallest:.3} -> 90% of ascent ({t})"))
            } else {
                (1.0, "no ink found; scale 1".to_string())
            }
        }
    };

    // --- reference metrics (font units) --------------------------------------------------------
    let mut defaulted = Vec::new();
    let cap = match cap_svg {
        Some(c) => c * scale,
        None => {
            defaulted.push("cap");
            target_cap
        }
    };
    let measured_xh = median_height(&heights, XHEIGHT_LETTERS);
    let xh = measured_xh.map_or_else(
        || {
            defaulted.push("xh");
            0.74 * cap
        },
        |v| v * scale,
    );
    let asc = median_height(&heights, ASCENDER_LETTERS).map_or_else(
        || {
            defaulted.push("asc");
            1.06 * cap
        },
        |v| v * scale,
    );
    let desc =
        median(DESCENDER_LETTERS.chars().filter_map(|c| heights.get(&c)).map(|h| (h * scale - xh).max(0.0)).collect())
            .unwrap_or_else(|| {
                defaulted.push("desc");
                0.3 * cap
            });
    let overshoot = heights.get(&'O').map_or(0.0, |h| ((h * scale - cap) / 2.0).max(0.0));
    let refs = RefMetrics { cap, xh, asc, desc, overshoot };
    let plan = Plan { vertical, horizontal, scale, refs, defaulted };

    diagnostics.push(Diagnostic::info(
        "MF030",
        format!(
            "placement: vertical={} ({v_why}), horizontal={} ({h_why}), scale={:.4} font units per SVG unit ({scale_why}); \
             reference metrics (font units): cap={:.1} xh={:.1} asc={:.1} desc={:.1} overshoot={:.1}",
            if vertical == VerticalMode::Frame { "frame" } else { "tight" },
            if horizontal == HorizontalMode::Frame { "frame" } else { "ink" },
            scale,
            refs.cap,
            refs.xh,
            refs.asc,
            refs.desc,
            refs.overshoot,
        ),
    ));
    if !plan.defaulted.is_empty() {
        diagnostics.push(Diagnostic::info(
            "MF031",
            format!(
                "reference letters missing from the set; defaults used for: {} (docs/PLACEMENT.md section 3)",
                plan.defaulted.join(", ")
            ),
        ));
    }

    // --- per glyph -----------------------------------------------------------------------------
    let env = Env { refs: &plan.refs, scale, heights: &heights };
    let glyphs: Vec<PlacedGlyph> = inputs.iter().map(|g| place_one(cfg, &plan, &env, g, &mut diagnostics)).collect();

    // --- metrics measured from the result --------------------------------------------------------
    let measure = |letters: &str, fallback: f64| -> i16 {
        let tops: Vec<f64> = inputs
            .iter()
            .zip(&glyphs)
            .filter(|(g, _)| matches!(g.mapping, Mapping::Codepoint(c) if letters.contains(*c)))
            .filter_map(|(_, p)| p.outline.elements().first().map(|_| p.outline.bounding_box().y1))
            .collect();
        to_i16(median(tops).unwrap_or(fallback))
    };
    let cap_height = measure(CAP_LETTERS, if cap_svg.is_some() { cap } else { target_cap });
    let x_height = measure(XHEIGHT_LETTERS, xh);

    Placement { glyphs, plan, cap_height, x_height, diagnostics }
}

fn to_i16(v: f64) -> i16 {
    v.round().clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16
}

fn place_one(
    cfg: &MetricsConfig,
    plan: &Plan,
    env: &Env<'_>,
    g: &GlyphInput<'_>,
    diags: &mut Vec<Diagnostic>,
) -> PlacedGlyph {
    let over = g.over;
    let mult = over.and_then(|o| o.scale).filter(|m| m.is_finite() && *m > 0.0).map_or(1.0, f64::from);
    let sg = plan.scale * mult;

    // `align` override.
    let align = over.and_then(|o| o.align.as_deref()).and_then(|a| {
        let parsed = parse_align(a);
        if parsed.is_none() {
            diags.push(
                Diagnostic::warning(
                    "MF032",
                    format!("unknown align `{a}`; valid: {}, top-same-as:<char>", class_names()),
                )
                .with_glyph(g.name),
            );
        }
        parsed
    });
    let bottom_override = over.and_then(|o| o.bottom).filter(|b| b.is_finite()).map(|b| f64::from(b) * sg);
    let forced_tight = align.is_some() || bottom_override.is_some();

    let natural_advance;
    let mut outline = BezPath::new();

    match g.ink {
        Some(ink) if !g.outline.elements().is_empty() => {
            let (w, h) = (ink.width() * sg, ink.height() * sg);
            // Vertical: font_y = -sg * y + cy
            let cy = if plan.vertical == VerticalMode::Frame && !forced_tight && g.height > 0.0 {
                f64::from(cfg.frame_baseline) * g.height * sg
            } else {
                let class = align.unwrap_or_else(|| primary_char(g.mapping).map_or(Class::Baseline, class_for_char));
                let bottom = bottom_override.unwrap_or_else(|| env.bottom(class, h, w));
                ink.y1 * sg + bottom
            };
            // Horizontal: font_x = sg * x + cx
            let sb = f64::from(cfg.side_bearing);
            let (cx, adv) = match plan.horizontal {
                HorizontalMode::Frame => (0.0, g.width * sg),
                _ => (sb - ink.x0 * sg, w + 2.0 * sb),
            };
            natural_advance = adv;
            let advance_override = over.and_then(|o| o.advance).map(f64::from);
            // An explicit advance centres the ink in `ink` mode; `frame` mode keeps the designer's bearings.
            let cx = match advance_override {
                Some(a) if plan.horizontal != HorizontalMode::Frame => (a - w) / 2.0 - ink.x0 * sg,
                _ => cx,
            };
            let mut p = g.outline.clone();
            p.apply_affine(Affine::new([sg, 0.0, 0.0, -sg, cx, cy]));
            outline = orient::quantize(&p, OUTPUT_STEP);
        }
        _ => natural_advance = g.width.max(0.0) * sg,
    }

    let wanted = over.and_then(|o| o.advance).map_or(natural_advance, f64::from);
    let rounded = wanted.round();
    let advance = if (0.0..=f64::from(u16::MAX)).contains(&rounded) {
        rounded as u16
    } else {
        diags.push(
            Diagnostic::warning("MF033", format!("advance {rounded} is outside 0..=65535; clamped")).with_glyph(g.name),
        );
        rounded.clamp(0.0, f64::from(u16::MAX)) as u16
    };
    PlacedGlyph { outline, advance }
}

fn class_names() -> String {
    CLASS_TABLE.iter().map(|d| d.name).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use myfonty_model::Severity;

    /// A rectangular glyph occupying the whole viewBox (`w` x `h`), i.e. a tight artboard.
    struct Tight {
        mapping: Mapping,
        w: f64,
        h: f64,
        outline: BezPath,
        over: Option<GlyphOverride>,
    }

    fn tight(c: char, w: f64, h: f64) -> Tight {
        let r = Rect::new(0.0, 0.0, w, h);
        Tight { mapping: Mapping::Codepoint(c), w, h, outline: r.to_path(0.1), over: None }
    }

    fn inputs(set: &[Tight]) -> Vec<GlyphInput<'_>> {
        set.iter()
            .map(|t| GlyphInput {
                name: "t",
                mapping: &t.mapping,
                width: t.w,
                height: t.h,
                outline: &t.outline,
                ink: Some(t.outline.bounding_box()),
                over: t.over.as_ref(),
            })
            .collect()
    }

    /// Mini set with numbers chosen so everything is exact: cap 20 -> scale 35 (cap 700),
    /// x 14.8 -> xh 518, o 15.6 -> 14 units overshoot per side, g/p 21 -> descender 217,
    /// comma 3 x 7, hyphen 6 x 2, underscore 20 x 1.5, parenthesis 6 x 30.
    fn mini_set() -> Vec<Tight> {
        vec![
            tight('E', 12.0, 20.0),
            tight('H', 14.0, 20.0),
            tight('x', 11.0, 14.8),
            tight('o', 12.0, 15.6), // xh 14.8 -> overshoot 0.8 total (0.4 each side), within 12 %
            tight('g', 12.0, 21.0),
            tight('p', 12.0, 21.0),
            tight(',', 3.0, 7.0),
            tight('-', 6.0, 2.0),
            tight('_', 20.0, 1.5),
            tight('(', 6.0, 30.0),
        ]
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.011
    }

    fn bounds(p: &PlacedGlyph) -> Rect {
        p.outline.bounding_box()
    }

    #[test]
    fn mini_tight_set_exact_numbers() {
        let set = mini_set();
        let cfg = MetricsConfig::default();
        let out = place(&cfg, &inputs(&set));
        let plan = &out.plan;
        assert_eq!(plan.vertical, VerticalMode::Tight);
        assert_eq!(plan.horizontal, HorizontalMode::Ink);
        assert!(near(plan.scale, 35.0), "{}", plan.scale);
        assert!(near(plan.refs.cap, 700.0));
        assert!(near(plan.refs.xh, 518.0));
        assert_eq!(out.cap_height, 700);
        assert_eq!(out.x_height, 518);
        // defaulted: asc (no l/h/k)... h is lowercase here only as 'H'; so asc defaults.
        assert!(plan.defaulted.contains(&"asc"));
        assert!(!plan.defaulted.contains(&"desc"));
        // desc = h(p),h(g) - xh = (21.0 * 35) - 518 = 217
        assert!(near(plan.refs.desc, 217.0), "{}", plan.refs.desc);

        let g = |i: usize| bounds(&out.glyphs[i]);
        // E: baseline, height 700, sb 50 left
        let e = g(0);
        assert!(near(e.y0, 0.0) && near(e.y1, 700.0) && near(e.x0, 50.0) && near(e.x1, 50.0 + 420.0), "{e:?}");
        assert_eq!(out.glyphs[0].advance, 420 + 100);
        // x: flat, on the baseline at 518
        let x = g(2);
        assert!(near(x.y0, 0.0) && near(x.y1, 518.0), "{x:?}");
        // o: overshoot 0.4 * 35 = 14 each side
        let o = g(3);
        assert!(near(o.y0, -14.0) && near(o.y1, 532.0), "{o:?}");
        // g and p: top at x-height 518, descender below
        for i in [4usize, 5] {
            let b = g(i);
            assert!(near(b.y1, 518.0) && near(b.y0, 518.0 - 735.0), "{b:?}");
        }
        // comma: dot (width 3 = 105) on the baseline, tail hangs below to 105 - 245 = -140
        let c = g(6);
        assert!(near(c.y0, 105.0 - 245.0) && near(c.y1, 105.0), "{c:?}");
        // hyphen: centred on 0.55 * xh = 284.9, height 70
        let h = g(7);
        assert!(near((h.y0 + h.y1) / 2.0, 0.55 * 518.0), "{h:?}");
        // underscore: bottom at -desc
        let u = g(8);
        assert!(near(u.y0, -217.0), "{u:?}");
        // parens: centred on (cap - desc) / 2 = 241.5, height 1050
        let p = g(9);
        assert!(near((p.y0 + p.y1) / 2.0, (700.0 - 217.0) / 2.0), "{p:?}");
        // MF030 is emitted and describes the decision
        let info = out.diagnostics.iter().find(|d| d.code == "MF030").expect("MF030");
        assert_eq!(info.severity, Severity::Info);
        assert!(info.message.contains("vertical=tight") && info.message.contains("horizontal=ink"), "{}", info.message);
    }

    #[test]
    fn frame_mode_detected_and_uses_frame_baseline() {
        // All glyphs share a 100 x 100 viewBox, baseline at 80 %.
        let mut set = Vec::new();
        for (c, ink) in [('E', Rect::new(10.0, 10.0, 60.0, 80.0)), ('g', Rect::new(10.0, 40.0, 60.0, 95.0))] {
            set.push(Tight {
                mapping: Mapping::Codepoint(c),
                w: 100.0,
                h: 100.0,
                outline: ink.to_path(0.1),
                over: None,
            });
        }
        let out = place(&MetricsConfig::default(), &inputs(&set));
        assert_eq!(out.plan.vertical, VerticalMode::Frame);
        assert_eq!(out.plan.horizontal, HorizontalMode::Frame);
        // scale: (800 + 200) / 100
        assert!(near(out.plan.scale, 10.0));
        let e = bounds(&out.glyphs[0]);
        assert!(near(e.y0, 0.0) && near(e.y1, 700.0) && near(e.x0, 100.0), "{e:?}");
        let g = bounds(&out.glyphs[1]);
        assert!(near(g.y0, -150.0), "{g:?}");
        assert_eq!(out.glyphs[0].advance, 1000);
        assert_eq!(out.cap_height, 700);
    }

    /// A glyph whose ink is `ink` inside a `w` x `h` viewBox (shared artboard when `ink` is smaller).
    fn framed(c: char, w: f64, h: f64, ink: Rect) -> Tight {
        Tight { mapping: Mapping::Codepoint(c), w, h, outline: ink.to_path(0.1), over: None }
    }

    #[test]
    fn equal_height_tight_crops_are_not_mistaken_for_a_frame() {
        // H, E, L each cropped to a 40 x 20 viewBox that the ink fills completely.
        let set = vec![tight('H', 40.0, 20.0), tight('E', 40.0, 20.0), tight('L', 40.0, 20.0)];
        let out = place(&MetricsConfig::default(), &inputs(&set));
        assert_eq!(out.plan.vertical, VerticalMode::Tight);
        assert!(near(out.plan.scale, 35.0), "cap 700 / 20: {}", out.plan.scale);
        for p in &out.glyphs {
            let b = bounds(p);
            assert!(near(b.y0, 0.0) && near(b.y1, 700.0), "{b:?}");
        }
        assert_eq!(out.cap_height, 700);
        let info = out.diagnostics.iter().find(|d| d.code == "MF030").unwrap();
        assert!(info.message.contains("tight crops"), "{}", info.message);
    }

    #[test]
    fn single_tight_glyph_sits_on_the_baseline() {
        let out = place(&MetricsConfig::default(), &inputs(&[tight('H', 40.0, 20.0)]));
        assert_eq!(out.plan.vertical, VerticalMode::Tight);
        let b = bounds(&out.glyphs[0]);
        assert!(near(b.y0, 0.0) && near(b.y1, 700.0), "{b:?}");
    }

    #[test]
    fn shared_artboard_with_padding_is_a_frame() {
        // 100-high artboards, ink of different heights with margins: baseline at 80 %.
        let set = vec![
            framed('H', 60.0, 100.0, Rect::new(10.0, 10.0, 50.0, 80.0)),
            framed('x', 60.0, 100.0, Rect::new(10.0, 38.0, 50.0, 80.0)),
            framed('p', 60.0, 100.0, Rect::new(10.0, 38.0, 50.0, 95.0)),
        ];
        let out = place(&MetricsConfig::default(), &inputs(&set));
        assert_eq!(out.plan.vertical, VerticalMode::Frame);
        let info = out.diagnostics.iter().find(|d| d.code == "MF030").unwrap();
        assert!(info.message.contains("shared artboard"), "{}", info.message);
        // frame placement keeps the designer's relative heights: x is shorter than H
        assert!(bounds(&out.glyphs[1]).y1 < bounds(&out.glyphs[0]).y1);
    }

    #[test]
    fn mixed_sets_need_a_clear_majority_of_padded_ink() {
        let full = |c| framed(c, 60.0, 100.0, Rect::new(0.0, 0.0, 60.0, 100.0));
        let padded = |c| framed(c, 60.0, 100.0, Rect::new(10.0, 20.0, 50.0, 80.0));
        let tight_half = vec![full('E'), full('H'), padded('x'), padded('o')];
        assert_eq!(place(&MetricsConfig::default(), &inputs(&tight_half)).plan.vertical, VerticalMode::Tight);
        let framed_most = vec![full('E'), padded('H'), padded('x'), padded('o'), padded('n')];
        assert_eq!(place(&MetricsConfig::default(), &inputs(&framed_most)).plan.vertical, VerticalMode::Frame);
    }

    #[test]
    fn configured_vertical_mode_is_never_overridden() {
        let set = vec![tight('H', 40.0, 20.0), tight('E', 40.0, 20.0)];
        let cfg = MetricsConfig { vertical: VerticalMode::Frame, ..Default::default() };
        assert_eq!(place(&cfg, &inputs(&set)).plan.vertical, VerticalMode::Frame);
    }

    #[test]
    fn per_glyph_overrides() {
        let mut set = mini_set();
        set[4].over = Some(GlyphOverride { bottom: Some(-10.0), ..Default::default() }); // g
        set[2].over = Some(GlyphOverride { align: Some("top-cap".into()), advance: Some(600), ..Default::default() }); // x
        set[0].over = Some(GlyphOverride { scale: Some(0.5), ..Default::default() }); // E
        set[1].over = Some(GlyphOverride { align: Some("bogus".into()), ..Default::default() }); // H
        let out = place(&MetricsConfig::default(), &inputs(&set));
        let g = bounds(&out.glyphs[4]);
        assert!(near(g.y0, -350.0), "bottom override in SVG units times scale: {g:?}");
        let x = bounds(&out.glyphs[2]);
        assert!(near(x.y1, 700.0), "{x:?}");
        assert_eq!(out.glyphs[2].advance, 600);
        // centred in its advance: (600 - 385) / 2
        assert!(near(x.x0, (600.0 - 11.0 * 35.0) / 2.0), "{x:?}");
        let e = bounds(&out.glyphs[0]);
        assert!(near(e.y1 - e.y0, 350.0), "{e:?}");
        let warn = out.diagnostics.iter().find(|d| d.code == "MF032").expect("MF032");
        assert_eq!(warn.severity, Severity::Warning);
        // The scale override does not change the reference metrics.
        assert!(near(out.plan.scale, 35.0));
    }

    #[test]
    fn fixed_scale_and_missing_capitals() {
        let set = vec![tight('a', 10.0, 10.0), tight('b', 10.0, 14.0)];
        let cfg = MetricsConfig { scale: ScaleMode::Fixed(20.0), ..Default::default() };
        let out = place(&cfg, &inputs(&set));
        assert!(near(out.plan.scale, 20.0));
        assert!(out.plan.defaulted.contains(&"cap"));
        assert_eq!(out.cap_height, 700); // configured fallback
        // no capitals, auto: tallest glyph (14) -> 90 % of ascent
        let out = place(&MetricsConfig::default(), &inputs(&set));
        assert!(near(out.plan.scale, 0.9 * 800.0 / 14.0), "{}", out.plan.scale);
        assert!(out.diagnostics.iter().any(|d| d.code == "MF031"));
    }

    #[test]
    fn accented_letters_inherit_class_without_round() {
        assert_eq!(class_for_char('\u{e9}'), Class::Baseline); // e acute: base e is Round -> disabled
        assert_eq!(class_for_char('e'), round(RefKind::XHeight, true));
        assert_eq!(class_for_char('\u{fd}'), Class::TopXHeight); // y acute
        assert_eq!(class_for_char('\u{f1}'), Class::Baseline); // n tilde
        assert_eq!(class_for_char('\u{c7}'), Class::Baseline); // C cedilla (Round disabled)
        assert_eq!(class_for_char('\u{3b1}'), Class::Baseline);
    }

    #[test]
    fn class_table_is_consistent() {
        // Every character belongs to at most one class and every name parses.
        let mut seen = std::collections::HashSet::new();
        for d in CLASS_TABLE {
            assert_eq!(parse_align(d.name), Some(d.class), "{}", d.name);
            for c in d.chars.chars() {
                assert!(seen.insert(c), "{c:?} listed twice");
                assert_eq!(class_of_char(c), d.class);
            }
        }
        assert_eq!(parse_align("Top_Same_As:l"), Some(Class::TopSameAs { glyph: 'l', fallback: RefKind::Ascender }));
        assert_eq!(parse_align("top-same-as:ll"), None);
        assert_eq!(parse_align("nope"), None);
    }

    #[test]
    fn semicolon_and_j_follow_colon_and_i() {
        let set = vec![
            tight('E', 10.0, 20.0),
            tight(':', 3.0, 10.0),
            tight(';', 3.0, 13.0),
            tight('i', 3.0, 15.0),
            tight('j', 3.0, 19.0),
        ];
        let out = place(&MetricsConfig::default(), &inputs(&set));
        let s = bounds(&out.glyphs[2]);
        let colon = bounds(&out.glyphs[1]);
        assert!(near(s.y1, colon.y1), "semicolon top == colon top: {s:?} {colon:?}");
        let j = bounds(&out.glyphs[4]);
        let i = bounds(&out.glyphs[3]);
        assert!(near(j.y1, i.y1), "{j:?} {i:?}");
    }

    #[test]
    fn empty_input_and_empty_glyphs_do_not_panic() {
        let out = place(&MetricsConfig::default(), &[]);
        assert!(out.glyphs.is_empty());
        let empty = BezPath::new();
        let m = Mapping::Codepoint(' ');
        let gi =
            GlyphInput { name: "space", mapping: &m, width: 10.0, height: 5.0, outline: &empty, ink: None, over: None };
        let out = place(&MetricsConfig::default(), &[gi]);
        assert_eq!(out.glyphs.len(), 1);
        assert!(out.glyphs[0].outline.elements().is_empty());
    }

    #[test]
    fn huge_advance_is_clamped_with_warning() {
        let mut set = vec![tight('E', 10.0, 10.0)];
        set[0].over = Some(GlyphOverride { advance: Some(65535), ..Default::default() });
        let out = place(&MetricsConfig::default(), &inputs(&set));
        assert_eq!(out.glyphs[0].advance, 65535);
        let set = vec![tight('E', 1.0e6, 10.0)];
        let out = place(&MetricsConfig::default(), &inputs(&set));
        assert_eq!(out.glyphs[0].advance, u16::MAX);
        assert!(out.diagnostics.iter().any(|d| d.code == "MF033"));
    }
}
