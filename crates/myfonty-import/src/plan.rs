//! The automatic weight family: measured base weight, achievable range, intermediate masters
//! (docs/WEIGHTS.md, "Automatic standard weights"). Diagnostics `MF078` (measurement) and `MF079`
//! (range, dropped weights, extra masters).

use myfonty_model::{
    Config, CornerStyle, Diagnostic, Font, GlyphKind, InstanceConfig, MasterConfig, ProgressSink, Result,
};
use rayon::prelude::*;

use crate::geom::{self, Contour};
use crate::pipeline;
use crate::synth::{self, GrowParams};
use crate::weightcal::{MeasureMethod, WeightMeasure, measure_weight};
use crate::weights::{stem_ratio, weight_name};

/// The weights the automatic family considers, lightest first.
pub const STANDARD_WEIGHTS: [u16; 7] = [300, 400, 500, 600, 700, 800, 900];
/// A declared weight this far (or further) from the measured one is "wrong" (docs/WEIGHTS.md).
pub const DETECT_THRESHOLD: f64 = 150.0;
/// Interpolating between two masters may miss a calibrated stem by this fraction before an extra
/// master is made.
const STEM_TOLERANCE: f64 = 0.02;
/// A weight is reachable while the letters and digits lose at most this share of the requested growth
/// on average ...
const MAX_LOSS_MEAN: f64 = 0.06;
/// ... and at most this share of them loses more than 30% of it.
const MAX_LOSS_GLYPHS: f64 = 0.12;
/// Marks, symbols and punctuation have hairlines (the registered sign, `@`, `~`, a comma) that cannot
/// be thinned like a stem, and nobody sets a page in them: they may lose this much on average ...
const MARK_LOSS_MEAN: f64 = 0.30;
/// ... and this share of them may lose more than `MARK_LOSS_GLYPH` of it (such a glyph keeps most of
/// its base weight in the lighter master; the build reports it).
const MARK_LOSS_GLYPHS: f64 = 0.25;
const MARK_LOSS_GLYPH: f64 = 0.6;
/// A set with fewer letters and digits than this is judged as one class (icon and symbol fonts).
const MIN_TEXT_GLYPHS: usize = 6;
/// Fewest glyph tables needed for the geometry to judge a range.
const MIN_RANGE_GLYPHS: usize = 3;
/// Thinnest stem a thinned weight may have (share of the em).
const STEM_FLOOR_EM: f64 = 0.018;

/// A standard weight the automatic family left out, and why.
#[derive(Debug, Clone, PartialEq)]
pub struct DroppedWeight {
    pub weight: u16,
    pub name: String,
    pub reason: String,
}

/// The largest growth per side (font units) of the weights that were made: how far thickening and
/// thinning were verified to stay clean.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReachLimits {
    pub max_thicken: f64,
    pub max_thin: f64,
}

/// Everything `synthesis.auto_weights` decides for one project.
#[derive(Debug, Clone)]
pub struct WeightPlan {
    pub measure: WeightMeasure,
    /// `style.weight` as configured.
    pub declared_weight: u16,
    /// The nearest standard weight the drawing looks like (letter-based measurements only).
    pub detected_weight: Option<u16>,
    /// The weight the base is built as: the detected one with `synthesis.detect_weight` when the
    /// declared one is off by 150 or more, else the declared one.
    pub base_weight: u16,
    pub masters: Vec<MasterConfig>,
    pub instances: Vec<InstanceConfig>,
    pub dropped: Vec<DroppedWeight>,
    pub reach: Option<ReachLimits>,
    pub diagnostics: Vec<Diagnostic>,
}

fn name_key(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase()
}

/// The base contours of every imported glyph with ink, by name, and whether it is a *text glyph*
/// (a letter or digit of any script) rather than a mark, symbol or punctuation.
type Probe = Vec<(String, Vec<Contour>, bool)>;

fn probe_glyphs(font: &Font) -> Probe {
    let mut probe: Probe = font
        .glyphs
        .iter()
        .filter(|g| g.kind == GlyphKind::Imported && !g.outline.elements().is_empty())
        .map(|g| {
            let text = g.codepoints.first().is_some_and(|c| c.is_alphanumeric());
            (g.name.clone(), geom::contours_of(&g.outline), text)
        })
        .filter(|(_, c, _)| !c.is_empty())
        .collect();
    // A set with hardly any letters (icons, symbols, dingbats) has nothing to weigh against: all
    // of it is judged as text.
    if probe.iter().filter(|p| p.2).count() < MIN_TEXT_GLYPHS {
        for p in &mut probe {
            p.2 = true;
        }
    }
    probe
}

/// What growing every glyph by `g` per side would cost, per class of glyph.
struct Score {
    /// Text glyphs: mean share of the requested growth held back, share that lose more than 30%
    /// of it (or are held flat).
    text: (f64, f64),
    /// The same for marks and symbols, with the share that loses more than `MARK_LOSS_GLYPH`.
    marks: (f64, f64),
    /// The glyphs that suffer most.
    worst: Vec<String>,
}

impl Score {
    /// Is the weight clean enough? Letters and digits are held to the strict limits; the rare
    /// symbols (the registered mark, `@`, a tilde) have hairlines that cannot get thinner, so they
    /// may stay somewhat heavier than the family without blocking it: `limit_loss` is what a glyph
    /// may keep of the weight difference and still be a sensible member of the family.
    fn blocks(&self) -> bool {
        self.text.0 > MAX_LOSS_MEAN
            || self.text.1 > MAX_LOSS_GLYPHS
            || self.marks.0 > MARK_LOSS_MEAN
            || self.marks.1 > MARK_LOSS_GLYPHS
    }

    /// The figure to quote in a message.
    fn headline(&self) -> f64 {
        [self.text.0, self.text.1, self.marks.0, self.marks.1].into_iter().fold(0.0, f64::max)
    }
}

/// Run the real synthesis at growth `g` on every probe glyph. This is what a build does, so what it
/// reports is what a build gets.
fn score(probe: &Probe, g: f64, params: &GrowParams, lv: &synth::Levels) -> Score {
    let p = GrowParams { growth: g, ..*params };
    let mut loss: Vec<(f64, &str, bool)> =
        probe.par_iter().map(|(n, cs, t)| (1.0 - synth::grow_glyph(cs, &p, lv).coverage, n.as_str(), *t)).collect();
    let stat = |text: bool, bad_at: f64| {
        let v: Vec<f64> = loss.iter().filter(|l| l.2 == text).map(|l| l.0).collect();
        let n = v.len().max(1) as f64;
        (v.iter().sum::<f64>() / n, v.iter().filter(|x| **x > bad_at).count() as f64 / n)
    };
    let (text, marks) = (stat(true, 0.3), stat(false, MARK_LOSS_GLYPH));
    // Name the offenders of whichever class fails.
    loss.sort_by(|a, b| b.0.total_cmp(&a.0));
    let text_fails = text.0 > MAX_LOSS_MEAN || text.1 > MAX_LOSS_GLYPHS;
    let worst = loss
        .iter()
        .filter(|l| if text_fails { l.2 && l.0 > 0.3 } else { !l.2 && l.0 > MARK_LOSS_GLYPH })
        .take(4)
        .map(|l| l.1.to_string())
        .collect();
    Score { text, marks, worst }
}

/// Decide the automatic family for `cfg` (which has no `[[masters]]`): measure the base, choose the
/// base weight, keep the standard weights the geometry can reach, and pick the masters so that every
/// instance lands on its calibrated stem. Imports the base folder once.
pub fn plan_weights(cfg: &Config, progress: &dyn ProgressSink) -> Result<WeightPlan> {
    let mut c = cfg.clone();
    c.masters.clear();
    c.instances.clear();
    c.synthesis.auto_weights = false;
    let st = pipeline::stage(&c, None, progress, "")?;
    plan_from_font(cfg, &st.font, !st.plan.defaulted.contains(&"cap"))
}

fn base_name_of(cfg: &Config, weight: u16) -> String {
    let given = cfg.names.subfamily.trim();
    if given.is_empty() { weight_name(weight).to_string() } else { given.to_string() }
}

pub(crate) fn plan_from_font(cfg: &Config, font: &Font, cap_reliable: bool) -> Result<WeightPlan> {
    let sc = &cfg.synthesis;
    let declared = cfg.style.weight;
    let measure = measure_weight(font, cap_reliable);
    let detected = measure.detected_weight();
    let mut diagnostics = Vec::new();
    let pct = 100.0 * measure.ratio;

    // ---- which weight is the base? ------------------------------------------------------------------
    let implied = measure.implied_weight;
    let disagrees = implied.is_some_and(|w| (w - f64::from(declared)).abs() >= DETECT_THRESHOLD);
    let mut base_weight = declared;
    match (measure.method, implied, detected) {
        (MeasureMethod::Letters, Some(w), Some(d)) => {
            let msg = format!(
                "measured the base: stem {:.1} = {:.1}% of the {} {:.0} (from {}), typical of weight ~{:.0} ({}); style.weight is {declared} ({})",
                measure.stem,
                pct,
                if cap_reliable { "cap height" } else { "letter height" },
                measure.reference,
                measure.source,
                w,
                weight_name(d),
                weight_name(declared)
            );
            if disagrees && sc.detect_weight {
                base_weight = d;
                diagnostics.push(Diagnostic::info(
                    "MF078",
                    format!(
                        "{msg}; `synthesis.detect_weight` is on, so the family is built around {d} ({})",
                        weight_name(d)
                    ),
                ));
            } else if disagrees {
                diagnostics.push(Diagnostic::warning(
                    "MF078",
                    format!(
                        "{msg}; the family is built around the declared weight, which gives extreme weights on one side. Set style.weight to {d} or turn on `synthesis.detect_weight`"
                    ),
                ));
            } else {
                diagnostics.push(Diagnostic::info("MF078", msg));
            }
        }
        (MeasureMethod::Strokes, ..) => diagnostics.push(Diagnostic::info(
            "MF078",
            format!(
                "the base has no probe letters (H, I, l, Greek or Cyrillic capitals, digits 1 4); stroke thickness {:.1} measured over its glyphs ({}). That is enough to scale weights but not to tell which weight the drawing is, so style.weight ({declared}) is used as declared",
                measure.stem, measure.source
            ),
        )),
        _ => diagnostics.push(Diagnostic::info(
            "MF078",
            "no stroke could be measured on the base (solid shapes or no outlines): automatic weights are not made",
        )),
    }

    let mut plan = WeightPlan {
        measure: measure.clone(),
        declared_weight: declared,
        detected_weight: detected,
        base_weight,
        masters: Vec::new(),
        instances: Vec::new(),
        dropped: Vec::new(),
        reach: None,
        diagnostics,
    };
    if !measure.usable() {
        return Ok(plan);
    }

    // ---- which standard weights survive -----------------------------------------------------------------------
    let upem = f64::from(font.metrics.units_per_em.max(1));
    let contrast = sc.contrast.map_or(measure.contrast, f64::from).clamp(0.0, 1.0);
    let levels = synth::measure_levels(font);
    let probe = if sc.limit_range { probe_glyphs(font) } else { Vec::new() };
    let judge = sc.limit_range && probe.len() >= MIN_RANGE_GLYPHS;
    if sc.limit_range && !judge {
        plan.diagnostics.push(Diagnostic::info(
            "MF079",
            format!(
                "only {} glyph(s) can be measured for the reachable weight range; every standard weight is offered",
                probe.len()
            ),
        ));
    }
    let params = GrowParams {
        growth: 0.0,
        contrast,
        corners: CornerStyle::Miter,
        miter_limit: f64::from(sc.miter_limit),
        keep_heights: sc.keep_heights,
    };
    let stem_floor = STEM_FLOOR_EM * upem;
    let base_key = name_key(&base_name_of(cfg, base_weight));
    let growth = |w: u16| {
        synth::growth_for(f64::from(base_weight), f64::from(w), measure.stem, f64::from(sc.strength), None, upem)
    };
    let mut keep: Vec<u16> = Vec::new();
    let (mut max_up, mut max_down) = (0.0f64, 0.0f64);
    for dir in [-1i32, 1] {
        let mut side: Vec<u16> = STANDARD_WEIGHTS
            .iter()
            .copied()
            .filter(|w| *w != base_weight && (i32::from(*w) - i32::from(base_weight)).signum() == dir)
            .collect();
        if dir < 0 {
            side.reverse(); // nearest the base first
        }
        let mut blocked: Option<String> = None;
        for w in side {
            let name = weight_name(w).to_string();
            if name_key(&name) == base_key {
                continue;
            }
            let g = growth(w);
            let reason = match &blocked {
                Some(b) => Some(b.clone()),
                None => {
                    let target = measure.stem + 2.0 * g;
                    if g < 0.0 && target < stem_floor {
                        Some(format!(
                            "its stem would be {target:.1} units, thinner than the {stem_floor:.0} units ({:.1}% of the em) that still render",
                            100.0 * STEM_FLOOR_EM
                        ))
                    } else if judge {
                        let sc = score(&probe, g, &params, &levels);
                        if sc.blocks() {
                            Some(format!(
                                "it needs {g:+.1} units per side and {:.0}% of the glyphs would lose counters or strokes to it ({}{})",
                                100.0 * sc.headline(),
                                if sc.worst.is_empty() {
                                    "spread over many glyphs".to_string()
                                } else {
                                    sc.worst.join(" ")
                                },
                                if sc.worst.is_empty() { "" } else { ", ..." }
                            ))
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                }
            };
            match reason {
                None => {
                    keep.push(w);
                    if g > 0.0 {
                        max_up = max_up.max(g);
                    } else {
                        max_down = max_down.max(-g);
                    }
                }
                Some(r) => {
                    let first = blocked.is_none();
                    if first {
                        blocked = Some(format!("beyond {w} ({name}), which cannot be made"));
                    }
                    plan.dropped.push(DroppedWeight {
                        weight: w,
                        name,
                        reason: if first { r } else { blocked.clone().unwrap_or(r) },
                    });
                }
            }
        }
    }
    if judge {
        plan.reach = Some(ReachLimits { max_thicken: max_up, max_thin: max_down });
    }
    keep.sort_unstable();
    plan.dropped.sort_by_key(|d| d.weight);

    // ---- masters: the ends, then any weight whose interpolated stem misses its calibrated one ---------------------
    let mut all: Vec<u16> = keep;
    all.push(base_weight);
    all.sort_unstable();
    let (lo, hi) = (all[0], all[all.len() - 1]);
    let mut masters: Vec<u16> = vec![lo, hi, base_weight];
    masters.sort_unstable();
    masters.dedup();
    let m_at = |w: u16| stem_ratio(base_weight, w);
    loop {
        let tuning = crate::instance::weight_tuning(
            f32::from(base_weight),
            &masters.iter().map(|m| f32::from(*m)).collect::<Vec<_>>(),
            0.0,
            &[],
            upem,
            0,
        );
        let mut worst: Option<(f64, u16)> = None;
        for &w in &all {
            if masters.contains(&w) {
                continue;
            }
            let a = masters.iter().rev().find(|m| **m < w).copied().unwrap_or(lo);
            let b = masters.iter().find(|m| **m > w).copied().unwrap_or(hi);
            // The variable font and the static instances interpolate at the calibrated position
            // (`avar`, `instance::weight_tuning`), not linearly in the weight.
            let design = f64::from(tuning.design_weight(f32::from(w)));
            let t = (design - f64::from(a)) / f64::from((b - a).max(1));
            let interp = m_at(a) + (m_at(b) - m_at(a)) * t;
            let err = (interp - m_at(w)).abs() / m_at(w).max(1e-6);
            if err > STEM_TOLERANCE && worst.is_none_or(|x| err > x.0) {
                worst = Some((err, w));
            }
        }
        match worst {
            Some((_, w)) => {
                masters.push(w);
                masters.sort_unstable();
            }
            None => break,
        }
    }
    for &w in &all {
        if w == base_weight {
            continue;
        }
        let name = weight_name(w).to_string();
        if masters.contains(&w) {
            plan.masters.push(MasterConfig { name, weight: w, dir: None, grow: None });
        } else {
            plan.instances.push(InstanceConfig { name, weight: w });
        }
    }
    let extra: Vec<String> =
        plan.masters.iter().filter(|m| m.weight != lo && m.weight != hi).map(|m| m.weight.to_string()).collect();
    if !extra.is_empty() {
        plan.diagnostics.push(Diagnostic::info(
            "MF079",
            format!(
                "extra master(s) at {} so that every standard weight hits its calibrated stem within {:.0}%",
                extra.join(", "),
                100.0 * STEM_TOLERANCE
            ),
        ));
    }
    for d in &plan.dropped {
        plan.diagnostics
            .push(Diagnostic::info("MF079", format!("weight {} ({}) is not made: {}", d.weight, d.name, d.reason)));
    }
    if plan.masters.is_empty() && !plan.dropped.is_empty() {
        plan.diagnostics.push(Diagnostic::info(
            "MF079",
            "no other weight can be made faithfully from this design; only the base is built",
        ));
    }
    Ok(plan)
}
