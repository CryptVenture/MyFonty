//! Multi-weight import: drawn masters, synthesized masters, instances (docs/WEIGHTS.md).
//!
//! Diagnostics owned here (`MF070`-`MF077`): see the table in docs/WEIGHTS.md.

use std::collections::{BTreeSet, HashMap};

use kurbo::{BezPath, Shape};
use myfonty_model::{
    Axis, Config, CornerStyle, Diagnostic, Error, Font, GlyphKind, Instance, KernPair, Master, MasterConfig,
    MasterGlyph, ProgressEvent, ProgressSink, Result, Severity, SpacingMode, Stage,
};
use rayon::prelude::*;

use crate::compat::{Family, Repairs};
use crate::geom::{self, Contour};
use crate::pipeline::{self, StageOut};
use crate::spacing::{self, SpaceInput};
use crate::synth::{self, GrowParams};

/// Share of the stem growth per side by which the side bearings follow it (heavier = tighter,
/// lighter = looser).
pub(crate) const WEIGHT_TRACKING: f64 = 0.25;

fn upem_of(font: &Font) -> f64 {
    f64::from(font.metrics.units_per_em.max(1))
}

/// Most detail lines per diagnostic family before a "... and N more" total.
const DETAIL_CAP: usize = 20;
/// Relative cap-height drift (versus the base) that earns a warning.
const HEIGHT_DRIFT: f64 = 0.04;

/// Standard name of a weight (`100` Thin ... `900` Black), rounded to the nearest hundred.
pub fn weight_name(weight: u16) -> &'static str {
    match weight {
        0..=149 => "Thin",
        150..=249 => "ExtraLight",
        250..=349 => "Light",
        350..=449 => "Regular",
        450..=549 => "Medium",
        550..=649 => "SemiBold",
        650..=749 => "Bold",
        750..=849 => "ExtraBold",
        850..=949 => "Black",
        _ => "ExtraBlack",
    }
}

struct Plan<'a> {
    cfg: &'a MasterConfig,
    name: String,
    weight: u16,
}

fn cfg_err(msg: impl Into<String>) -> Error {
    Error::Config(msg.into())
}

/// Validate `masters`, `instances` and `synthesis`; returns the resolved master plans.
fn validate<'a>(cfg: &'a Config, base_name: &str) -> Result<Vec<Plan<'a>>> {
    let bw = cfg.style.weight;
    if !(1..=1000).contains(&bw) {
        return Err(cfg_err(format!("style.weight must be within 1..=1000 (got {bw})")));
    }
    let s = &cfg.synthesis;
    if !(s.strength.is_finite() && s.strength >= 0.0) {
        return Err(cfg_err(format!("synthesis.strength must be a number >= 0 (got {})", s.strength)));
    }
    if !(s.miter_limit.is_finite() && s.miter_limit >= 1.0) {
        return Err(cfg_err(format!("synthesis.miter_limit must be >= 1 (got {})", s.miter_limit)));
    }
    if let Some(c) = s.contrast.filter(|c| !(c.is_finite() && (0.0..=1.0).contains(c))) {
        return Err(cfg_err(format!("synthesis.contrast must be within 0..=1 (got {c})")));
    }
    let mut names: HashMap<String, String> = HashMap::new();
    names.insert(base_name.to_lowercase(), "the base master".into());
    let mut weights: HashMap<u16, String> = HashMap::new();
    weights.insert(bw, "the base master".into());
    let mut plans = Vec::new();
    for (i, m) in cfg.masters.iter().enumerate() {
        let name = if m.name.trim().is_empty() { weight_name(m.weight).to_string() } else { m.name.trim().to_string() };
        let at = format!("masters[{i}] `{name}`");
        if !(1..=1000).contains(&m.weight) {
            return Err(cfg_err(format!("{at}: weight must be within 1..=1000 (got {})", m.weight)));
        }
        if let Some(prev) = weights.insert(m.weight, at.clone()) {
            return Err(cfg_err(format!("{at}: weight {} is already used by {prev}", m.weight)));
        }
        if let Some(prev) = names.insert(name.to_lowercase(), at.clone()) {
            return Err(cfg_err(format!("{at}: the name is already used by {prev}")));
        }
        if let Some(g) = m.grow {
            if !g.is_finite() {
                return Err(cfg_err(format!("{at}: grow must be a number")));
            }
            if m.dir.is_some() {
                return Err(cfg_err(format!(
                    "{at}: `grow` only applies to synthesized masters (remove `dir` or `grow`)"
                )));
            }
        }
        if let Some(d) = &m.dir {
            if !d.is_dir() {
                return Err(cfg_err(format!(
                    "{at}: master folder `{}` does not exist or is not a directory",
                    d.display()
                )));
            }
            if same_dir(d, &cfg.input.dir) {
                return Err(cfg_err(format!("{at}: master folder `{}` is the base folder", d.display())));
            }
        }
        plans.push(Plan { cfg: m, name, weight: m.weight });
    }
    // Two drawn masters must not share a folder either.
    for (i, a) in plans.iter().enumerate() {
        for b in &plans[i + 1..] {
            if let (Some(x), Some(y)) = (&a.cfg.dir, &b.cfg.dir)
                && same_dir(x, y)
            {
                return Err(cfg_err(format!("masters `{}` and `{}` use the same folder", a.name, b.name)));
            }
        }
    }
    let mut iweights: BTreeSet<u16> = BTreeSet::new();
    for (i, inst) in cfg.instances.iter().enumerate() {
        let name = inst.name.trim();
        let at = format!("instances[{i}] `{name}`");
        if name.is_empty() {
            return Err(cfg_err(format!("instances[{i}]: the name must not be empty")));
        }
        if !(1..=1000).contains(&inst.weight) {
            return Err(cfg_err(format!("{at}: weight must be within 1..=1000 (got {})", inst.weight)));
        }
        if let Some(prev) = weights.get(&inst.weight) {
            return Err(cfg_err(format!("{at}: weight {} is already the weight of {prev}", inst.weight)));
        }
        if !iweights.insert(inst.weight) {
            return Err(cfg_err(format!("{at}: weight {} is used by another instance", inst.weight)));
        }
        if let Some(prev) = names.insert(name.to_lowercase(), at.clone()) {
            return Err(cfg_err(format!("{at}: the name is already used by {prev}")));
        }
    }
    Ok(plans)
}

pub(crate) fn same_dir(a: &std::path::Path, b: &std::path::Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// What happened to one master glyph.
enum Outcome {
    Missing,
    Flat(String),
    Aligned(Repairs),
}

struct DrawnImport {
    stage: StageOut,
    by_name: HashMap<String, usize>,
}

/// Turn the imported base into a multi-master font (`font.variation = Some(..)`).
pub(crate) fn attach(cfg: &Config, base: &mut StageOut, progress: &dyn ProgressSink) -> Result<()> {
    let base_name = if cfg.names.subfamily.trim().is_empty() {
        weight_name(cfg.style.weight).to_string()
    } else {
        cfg.names.subfamily.trim().to_string()
    };
    let plans = validate(cfg, &base_name)?;
    let upem = f64::from(base.font.metrics.units_per_em);
    let base_weight = cfg.style.weight;
    let mut diags: Vec<Diagnostic> = Vec::new();

    // ---- drawn masters ---------------------------------------------------------------------
    let drawn: Vec<&Plan<'_>> = plans.iter().filter(|p| p.cfg.dir.is_some()).collect();
    let synthesized: Vec<&Plan<'_>> = plans.iter().filter(|p| p.cfg.dir.is_none()).collect();
    let mut imports: Vec<DrawnImport> = Vec::new();
    for p in &drawn {
        let dir = p.cfg.dir.clone().unwrap_or_default();
        let mut mcfg = cfg.clone();
        mcfg.masters.clear();
        mcfg.instances.clear();
        mcfg.input.dir = dir.clone();
        mcfg.metrics = base.metrics.clone();
        mcfg.metrics.vertical = base.plan.vertical;
        mcfg.metrics.horizontal = base.plan.horizontal;
        let label = format!("[{}] ", p.name);
        let st = match pipeline::stage(&mcfg, Some(base.scale), progress, &label) {
            Ok(s) => s,
            Err(Error::Diagnostics(mut d)) => {
                d.push(Diagnostic::error(
                    "MF070",
                    format!("master `{}` ({}): no importable glyphs in `{}`", p.name, p.weight, dir.display()),
                ));
                return Err(Error::Diagnostics(d));
            }
            Err(e) => return Err(e),
        };
        for d in &st.diags {
            if d.severity != Severity::Info {
                let mut d = d.clone();
                d.message = format!("master `{}`: {}", p.name, d.message);
                diags.push(d);
            }
        }
        let by_name = st.font.glyphs.iter().enumerate().map(|(i, g)| (g.name.clone(), i)).collect();
        imports.push(DrawnImport { stage: st, by_name });
    }

    // ---- compatibility families -----------------------------------------------------------------
    let n_glyphs = base.font.glyphs.len();
    let base_cs: Vec<Vec<Contour>> = base.font.glyphs.iter().map(|g| geom::contours_of(&g.outline)).collect();
    let results: Vec<(Family, Vec<Outcome>)> = (0..n_glyphs)
        .into_par_iter()
        .map(|gi| {
            let mut fam = Family::new(base_cs[gi].clone());
            let mut outs = Vec::with_capacity(imports.len());
            for imp in &imports {
                let Some(&mj) = imp.by_name.get(&base.font.glyphs[gi].name) else {
                    fam.add_flat();
                    outs.push(Outcome::Missing);
                    continue;
                };
                let mc = geom::contours_of(&imp.stage.font.glyphs[mj].outline);
                match fam.add_member(mc, upem) {
                    Ok((_, rep)) => outs.push(Outcome::Aligned(rep)),
                    Err(why) => {
                        fam.add_flat();
                        outs.push(Outcome::Flat(why));
                    }
                }
            }
            (fam, outs)
        })
        .collect();
    let (mut fams, outcomes): (Vec<Family>, Vec<Vec<Outcome>>) = results.into_iter().unzip();

    for (k, (p, imp)) in drawn.iter().zip(&imports).enumerate() {
        report_drawn(p, imp, k, &base.font, &outcomes, base, &mut diags);
    }

    // ---- corner nodes for Round / Bevel synthesis -----------------------------------------------
    if !synthesized.is_empty() && cfg.synthesis.corners != CornerStyle::Miter {
        let style = cfg.synthesis.corners;
        let mut corners = 0usize;
        for fam in &mut fams {
            for ci in 0..fam.r.len() {
                let nodes = synth::corner_nodes(&fam.r[ci]);
                if nodes.is_empty() {
                    continue;
                }
                corners += nodes.len();
                fam.for_each_member(|m| synth::insert_corner_segments(&mut m[ci], &nodes, style));
            }
        }
        diags.push(Diagnostic::info(
            "MF075",
            format!(
                "synthesis corners={:?}: {corners} zero-length corner segment(s) added to every master (shape unchanged) so rounded/bevelled corners can open when weights grow",
                style
            ),
        ));
    }

    // The default master now carries the unified structure.
    for (g, fam) in base.font.glyphs.iter_mut().zip(&fams) {
        g.outline = geom::to_path(&fam.r);
    }

    // ---- build masters -----------------------------------------------------------------------------
    let mut masters: Vec<Master> = Vec::new();
    let base_pairs: Vec<(String, String)> =
        base.font.kerning.iter().map(|k| (k.left.clone(), k.right.clone())).collect();
    for (k, (p, imp)) in drawn.iter().zip(&imports).enumerate() {
        let glyphs: Vec<MasterGlyph> = (0..n_glyphs)
            .map(|gi| {
                let outline = geom::to_path(&fams[gi].others[k]);
                let advance = match outcomes[gi][k] {
                    Outcome::Aligned(_) => imp
                        .by_name
                        .get(&base.font.glyphs[gi].name)
                        .map_or(base.font.glyphs[gi].advance, |&mj| imp.stage.font.glyphs[mj].advance),
                    _ => base.font.glyphs[gi].advance,
                };
                MasterGlyph { outline, advance }
            })
            .collect();
        let kerning = restrict_kerning(&imp.stage.font.kerning, &base_pairs);
        masters.push(Master { name: p.name.clone(), location: f32::from(p.weight), glyphs, kerning, synthetic: false });
    }

    // ---- synthesized masters --------------------------------------------------------------------------
    if !synthesized.is_empty() {
        let calib = crate::weightcal::measure_weight(&base.font, !base.plan.defaulted.contains(&"cap"));
        if !calib.usable() && !cfg.synthesis.auto_weights {
            diags.push(Diagnostic::info(
                "MF078",
                "no stroke could be measured on the base (solid shapes or no outlines); synthesized weights assume a stem of 12% of the cap height. Give `grow` per master for a reliable result".to_string(),
            ));
        }
        let levels = synth::measure_levels(&base.font);
        let sc = &cfg.synthesis;
        let contrast = sc.contrast.map_or(calib.contrast, f64::from).clamp(0.0, 1.0);
        for p in &synthesized {
            progress.emit(ProgressEvent {
                stage: Stage::Import,
                current: 0,
                total: n_glyphs,
                message: format!("[{}] synthesizing weight {}", p.name, p.weight),
            });
            let growth = synth::growth_for(
                f64::from(base_weight),
                f64::from(p.weight),
                calib.stem,
                f64::from(sc.strength),
                p.cfg.grow.map(f64::from),
                upem,
            );
            let params = GrowParams {
                growth,
                contrast,
                corners: sc.corners,
                miter_limit: f64::from(sc.miter_limit),
                keep_heights: sc.keep_heights,
            };
            let grown: Vec<synth::Grown> = fams.par_iter().map(|f| synth::grow_glyph(&f.r, &params, &levels)).collect();
            let clamped = grown.iter().filter(|g| g.clamped && !g.held).count();
            let held: Vec<&str> = grown
                .iter()
                .zip(&base.font.glyphs)
                .filter(|(g, _)| g.held)
                .map(|(_, glyph)| glyph.name.as_str())
                .collect();
            if !held.is_empty() {
                diags.push(Diagnostic::info(
                    "MF079",
                    format!(
                        "synthesized `{}`: {} glyph(s) would have been distorted by the growth and keep their base outline at this weight: {}{}",
                        p.name,
                        held.len(),
                        held.iter().take(10).copied().collect::<Vec<_>>().join(", "),
                        if held.len() > 10 { ", ..." } else { "" }
                    ),
                ));
            }
            let m = synthesize_master(cfg, base, p, &grown, growth, &mut diags);
            let target = calib.stem + 2.0 * growth * 1.0;
            diags.push(Diagnostic::info(
                "MF075",
                format!(
                    "synthesized `{}` ({}): base stem {:.1} (from {}) -> about {:.1} ({:.2}x the {} stem); growth {:+.1}/side{}, contrast {:.2}{}, keep_heights={}, corners={:?}, respace={}",
                    p.name,
                    p.weight,
                    calib.stem,
                    calib.source,
                    target,
                    stem_ratio(base_weight, p.weight),
                    base_name,
                    growth,
                    if p.cfg.grow.is_some() { " (grow override)" } else { "" },
                    contrast,
                    if sc.contrast.is_some() { " (configured)" } else { " (measured)" },
                    sc.keep_heights,
                    sc.corners,
                    sc.respace
                ),
            ));
            if let Some(implied) = calib.implied_weight
                && (implied - f64::from(base_weight)).abs() > 150.0
                && !cfg.synthesis.auto_weights // the plan already said it
                && std::ptr::eq(*p, synthesized[0])
            {
                diags.push(Diagnostic::warning(
                    "MF078",
                    format!(
                        "the base stem is {:.1}% of the cap height, typical of weight ~{:.0} rather than the declared {base_weight}; synthesized weights scale from the drawing as it is, but the names and the usWeightClass of the base will not match its look (set `style.weight` near {:.0}, or `synthesis.detect_weight = true` with `auto_weights`)",
                        100.0 * calib.ratio,
                        implied,
                        implied
                    ),
                ));
            }
            if clamped > 0 {
                diags.push(Diagnostic::info(
                    "MF076",
                    format!(
                        "synthesized `{}`: growth was reduced for {clamped} glyph(s) to keep counters open and thin strokes intact",
                        p.name
                    ),
                ));
            }
            masters.push(m);
        }
    }

    // ---- axis, instances -----------------------------------------------------------------------------------
    masters.sort_by(|a, b| a.location.total_cmp(&b.location));
    let (mut lo, mut hi) = (base_weight, base_weight);
    for m in &masters {
        lo = lo.min(m.location as u16);
        hi = hi.max(m.location as u16);
    }
    let mut instances: Vec<Instance> =
        masters.iter().map(|m| Instance { name: m.name.clone(), weight: m.location }).collect();
    instances.push(Instance { name: base_name.clone(), weight: f32::from(base_weight) });
    for inst in &cfg.instances {
        if inst.weight < lo || inst.weight > hi {
            diags.push(Diagnostic::warning(
                "MF077",
                format!(
                    "instance `{}` (weight {}) lies outside the axis range {lo}..{hi} (the masters); it is dropped. Add a master beyond it to extend the axis",
                    inst.name.trim(),
                    inst.weight
                ),
            ));
            continue;
        }
        instances.push(Instance { name: inst.name.trim().to_string(), weight: f32::from(inst.weight) });
    }
    instances.sort_by(|a, b| a.weight.total_cmp(&b.weight).then_with(|| a.name.cmp(&b.name)));
    let summary = masters
        .iter()
        .map(|m| format!("{} {} ({})", m.name, m.location, if m.synthetic { "synthesized" } else { "drawn" }))
        .collect::<Vec<_>>()
        .join(", ");
    diags.insert(
        0,
        Diagnostic::info(
            "MF070",
            format!(
                "weights: wght {lo}..{hi}, default {base_weight} (`{base_name}`, folder {}); other masters: {summary}; {} instance(s)",
                cfg.input.dir.display(),
                instances.len()
            ),
        ),
    );
    let tuning = {
        let cap_ok = !base.plan.defaulted.contains(&"cap");
        let measure = crate::weightcal::measure_weight(&base.font, cap_ok);
        let locs: Vec<f32> = masters.iter().map(|m| m.location).collect();
        // The stem each master really has (same probes as the base), for the underline thickness.
        let stems: Vec<Option<f64>> = masters
            .iter()
            .map(|m| {
                let mut f = base.font.clone();
                f.variation = None;
                for (g, mg) in f.glyphs.iter_mut().zip(&m.glyphs) {
                    g.outline = mg.outline.clone();
                }
                let t = crate::weightcal::measure_weight(&f, cap_ok);
                (t.method == measure.method && t.usable()).then_some(t.stem)
            })
            .collect();
        crate::instance::weight_tuning(
            f32::from(base_weight),
            &locs,
            stem,
            upem,
            base.font.metrics.underline_thickness,
        )
    };
    base.font.variation = Some(myfonty_model::Variation {
        axes: vec![Axis {
            tag: "wght".into(),
            name: "Weight".into(),
            min: f32::from(lo),
            default: f32::from(base_weight),
            max: f32::from(hi),
        }],
        masters,
        instances,
        stat_ital: false,
        tuning,
    });
    base.diags.extend(diags);
    Ok(())
}

pub(crate) fn stem_ratio(base: u16, w: u16) -> f64 {
    synth::stem_multiplier(f64::from(w)) / synth::stem_multiplier(f64::from(base))
}

/// Keep the base's pair list; values come from the master (missing = 0 = dropped). Positive pairs
/// beyond the base's list are collision repairs of the kerning safety net (docs/SPACING.md 3b) and
/// stay.
pub(crate) fn restrict_kerning(master: &[KernPair], base_pairs: &[(String, String)]) -> Vec<KernPair> {
    let base: std::collections::HashSet<(&str, &str)> =
        base_pairs.iter().map(|(l, r)| (l.as_str(), r.as_str())).collect();
    master
        .iter()
        .filter(|k| k.value != 0 && (k.value > 0 || base.contains(&(k.left.as_str(), k.right.as_str()))))
        .cloned()
        .collect()
}

/// MF070 (metrics), MF071, MF072, MF073, MF074 for one drawn master.
fn report_drawn(
    p: &Plan<'_>,
    imp: &DrawnImport,
    k: usize,
    font: &Font,
    outcomes: &[Vec<Outcome>],
    base: &StageOut,
    diags: &mut Vec<Diagnostic>,
) {
    let mf = &imp.stage.font;
    let (cap_b, cap_m) = (f64::from(font.metrics.cap_height), f64::from(mf.metrics.cap_height));
    let (xh_b, xh_m) = (f64::from(font.metrics.x_height), f64::from(mf.metrics.x_height));
    let n_matched = outcomes.iter().filter(|o| !matches!(o[k], Outcome::Missing)).count();
    diags.push(Diagnostic::info(
        "MF070",
        format!(
            "master `{}` ({}) drawn from `{}`: {} glyph(s) in the folder, {n_matched} matched to the base; scale {:.4} taken from the base, cap-height {cap_m:.0} (base {cap_b:.0}), x-height {xh_m:.0} (base {xh_b:.0})",
            p.name,
            p.weight,
            p.cfg.dir.as_deref().map(|d| d.display().to_string()).unwrap_or_default(),
            mf.glyphs.iter().filter(|g| g.kind == GlyphKind::Imported).count(),
            base.scale
        ),
    ));
    if cap_b > 0.0 && (cap_m - cap_b).abs() > HEIGHT_DRIFT * cap_b {
        diags.push(Diagnostic::warning(
            "MF070",
            format!(
                "master `{}`: cap-height {cap_m:.0} differs from the base's {cap_b:.0} by more than {:.0}% with the same scale; check the artboards (frame) or that the master really keeps the cap-height",
                p.name,
                HEIGHT_DRIFT * 100.0
            ),
        ));
    }
    // Missing / flat / repaired glyphs (ordered by glyph, capped).
    let (mut missing, mut flat, mut repaired) = (Vec::new(), Vec::new(), Vec::new());
    let mut total = Repairs::default();
    for (gi, g) in font.glyphs.iter().enumerate() {
        match &outcomes[gi][k] {
            Outcome::Missing => {
                if g.kind == GlyphKind::Imported && !g.outline.elements().is_empty() {
                    missing.push(g.name.clone());
                }
            }
            Outcome::Flat(why) => flat.push((g.name.clone(), why.clone())),
            Outcome::Aligned(r) => {
                if r.any() {
                    total.add(*r);
                    repaired.push((g.name.clone(), r.describe()));
                }
            }
        }
    }
    for (i, n) in missing.iter().enumerate() {
        if i == DETAIL_CAP {
            diags.push(Diagnostic::warning(
                "MF071",
                format!(
                    "master `{}`: {} more glyph(s) missing from the master folder (held at the base outline)",
                    p.name,
                    missing.len() - DETAIL_CAP
                ),
            ));
            break;
        }
        diags.push(
            Diagnostic::warning(
                "MF071",
                format!(
                    "master `{}`: no drawing for this glyph; it keeps the base outline at this weight (no variation)",
                    p.name
                ),
            )
            .with_glyph(n),
        );
    }
    for (i, (n, why)) in flat.iter().enumerate() {
        if i == DETAIL_CAP {
            diags.push(Diagnostic::warning(
                "MF072",
                format!(
                    "master `{}`: {} more glyph(s) could not be made compatible (held at the base outline)",
                    p.name,
                    flat.len() - DETAIL_CAP
                ),
            ));
            break;
        }
        diags.push(
            Diagnostic::warning(
                "MF072",
                format!("master `{}`: cannot be made compatible with the base ({why}); it keeps the base outline at this weight (no variation)", p.name),
            )
            .with_glyph(n),
        );
    }
    if !repaired.is_empty() || !flat.is_empty() {
        diags.push(Diagnostic::info(
            "MF073",
            format!(
                "master `{}`: repaired {} glyph(s) automatically ({}); {} glyph(s) held flat",
                p.name,
                repaired.len(),
                total.describe(),
                flat.len()
            ),
        ));
        for (i, (n, what)) in repaired.iter().enumerate() {
            if i == DETAIL_CAP {
                diags.push(Diagnostic::info(
                    "MF073",
                    format!("master `{}`: ... and {} more repaired glyph(s)", p.name, repaired.len() - DETAIL_CAP),
                ));
                break;
            }
            diags.push(Diagnostic::info("MF073", format!("master `{}`: repaired {what}", p.name)).with_glyph(n));
        }
    }
    // Glyphs in the master that the base lacks.
    let base_names: BTreeSet<&str> = font.glyphs.iter().map(|g| g.name.as_str()).collect();
    let extra: Vec<&str> = mf
        .glyphs
        .iter()
        .filter(|g| g.kind == GlyphKind::Imported && !base_names.contains(g.name.as_str()))
        .map(|g| g.name.as_str())
        .collect();
    if !extra.is_empty() {
        let shown: Vec<&str> = extra.iter().take(10).copied().collect();
        diags.push(Diagnostic::info(
            "MF074",
            format!(
                "master `{}`: {} glyph(s) exist only in the master folder and are ignored: {}{}",
                p.name,
                extra.len(),
                shown.join(", "),
                if extra.len() > shown.len() { ", ..." } else { "" }
            ),
        ));
    }
}

/// Outlines, advances and kerning of one synthesized master from its grown glyphs.
fn synthesize_master(
    cfg: &Config,
    base: &StageOut,
    p: &Plan<'_>,
    grown: &[synth::Grown],
    growth: f64,
    diags: &mut Vec<Diagnostic>,
) -> Master {
    let font = &base.font;
    let n = font.glyphs.len();
    let mut outlines: Vec<BezPath> = grown.iter().map(|g| geom::to_path(&g.contours)).collect();
    let mut advances: Vec<u16> = font.glyphs.iter().map(|g| g.advance).collect();
    let respace = cfg.synthesis.respace
        && base.plan.horizontal == myfonty_model::HorizontalMode::Ink
        && cfg.spacing.mode != SpacingMode::Keep;

    // Glyphs spaced by the optical engine (imported ones), others keep their bearings.
    let mut spaced: Vec<usize> = Vec::new();
    if respace {
        spaced = (0..n).filter(|&i| base.meta[i].is_some() && !outlines[i].elements().is_empty()).collect();
    }
    let is_spaced: Vec<bool> = {
        let mut v = vec![false; n];
        for &i in &spaced {
            v[i] = true;
        }
        v
    };
    for i in 0..n {
        if is_spaced[i] || outlines[i].elements().is_empty() {
            continue;
        }
        // Keep both bearings: shift the outline so the left bearing stays, widen the advance by the
        // change of the ink width.
        let (old, new) = (font.glyphs[i].outline.bounding_box(), outlines[i].bounding_box());
        let dx = ((old.x0 - new.x0) * 100.0).round() / 100.0;
        if dx != 0.0 {
            outlines[i].apply_affine(kurbo::Affine::translate((dx, 0.0)));
        }
        let adv = f64::from(font.glyphs[i].advance) + (new.width() - old.width());
        advances[i] = adv.round().clamp(0.0, f64::from(u16::MAX)) as u16;
    }
    if !spaced.is_empty() {
        let inputs: Vec<SpaceInput<'_>> = spaced
            .iter()
            .map(|&i| {
                let m = base.meta[i].as_ref().expect("spaced glyphs have metadata");
                SpaceInput {
                    name: &font.glyphs[i].name,
                    mapping: &m.mapping,
                    lsb_override: m.lsb,
                    rsb_override: m.rsb,
                    fixed_advance: m.fixed_advance,
                    scale_set: m.scale_set,
                }
            })
            .collect();
        let mut outs: Vec<BezPath> = spaced.iter().map(|&i| std::mem::take(&mut outlines[i])).collect();
        let mut advs: Vec<u16> = spaced.iter().map(|&i| advances[i]).collect();
        let mut sink = Vec::new();
        spacing::apply(
            &cfg.spacing,
            &base.sctx,
            f64::from(base.metrics.side_bearing),
            &inputs,
            &mut outs,
            &mut advs,
            &mut sink,
        );
        let lim = 0.04 * upem_of(font);
        let delta = (-WEIGHT_TRACKING * growth).clamp(-lim, lim);
        for (k, &i) in spaced.iter().enumerate() {
            outlines[i] = std::mem::take(&mut outs[k]);
            advances[i] = advs[k];
            let m = base.meta[i].as_ref().expect("spaced glyphs have metadata");
            let own = m.lsb.is_some() || m.rsb.is_some() || m.fixed_advance;
            if own || delta.abs() < 0.05 || outlines[i].elements().is_empty() {
                continue;
            }
            let ink = outlines[i].bounding_box().width();
            let adv = (f64::from(advances[i]) + 2.0 * delta).max(ink + 2.0).round();
            let shift = ((adv - f64::from(advances[i])) / 2.0 * 100.0).round() / 100.0;
            outlines[i].apply_affine(kurbo::Affine::translate((shift, 0.0)));
            advances[i] = adv.clamp(0.0, f64::from(u16::MAX)) as u16;
        }
    }

    // Kerning: the engine on this master's final geometry, restricted to the base's pairs, then the
    // collision safety net (MF150-MF152).
    let mut mfont = font.clone();
    mfont.variation = None;
    for (i, g) in mfont.glyphs.iter_mut().enumerate() {
        g.outline = outlines[i].clone();
        g.advance = advances[i];
    }
    let label = format!("`{}` ({})", p.name, p.weight);
    let kerning = crate::kerning::master_kerning(&mfont, cfg, &base.sctx, font, &label, diags);
    Master {
        name: p.name.clone(),
        location: f32::from(p.weight),
        glyphs: outlines.into_iter().zip(advances).map(|(outline, advance)| MasterGlyph { outline, advance }).collect(),
        kerning,
        synthetic: true,
    }
}
