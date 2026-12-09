//! The `import()` orchestration: scan -> parse (parallel) -> place -> generate.
//!
//! Diagnostics owned here: `MF024` (warning) glyph without drawable outline, `MF045` (error)
//! nothing importable.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use myfonty_model::{Config, Diagnostic, Error, Font, GlyphOverride, ProgressEvent, ProgressSink, Result, Stage};
use rayon::prelude::*;
use unicode_normalization::UnicodeNormalization;

use crate::generate::{self, ImportedGlyph};
use crate::placement::{self, GlyphInput};
use crate::spacing::{self, SpaceInput};
use crate::svg::{self, ParseOutput};
use crate::weights;
use crate::{ImportResult, Mapping, ScanEntry, kerning};

/// OpenType `unitsPerEm` limits.
const UPEM_RANGE: std::ops::RangeInclusive<u16> = 16..=16384;

fn validate(cfg: &Config) -> Result<()> {
    cfg.input.limits.check()?;
    if !UPEM_RANGE.contains(&cfg.metrics.units_per_em) {
        return Err(Error::Config(format!(
            "metrics.units_per_em must be between {} and {} (got {})",
            UPEM_RANGE.start(),
            UPEM_RANGE.end(),
            cfg.metrics.units_per_em
        )));
    }
    if !(0.0..=1.0).contains(&cfg.metrics.frame_baseline) {
        return Err(Error::Config(format!(
            "metrics.frame_baseline must be within 0..=1 (got {})",
            cfg.metrics.frame_baseline
        )));
    }
    Ok(())
}

/// Overrides keyed by NFC-normalised file stem (macOS stores file names decomposed).
fn override_index(cfg: &Config) -> HashMap<String, &GlyphOverride> {
    cfg.glyphs.iter().map(|(k, v)| (k.nfc().collect::<String>(), v)).collect()
}

fn is_whitespace_mapping(m: &Mapping) -> bool {
    matches!(m, Mapping::Codepoint(c) if c.is_whitespace())
}

/// Per-glyph facts that later stages (weight synthesis) need to re-space a glyph like the base was.
#[derive(Debug, Clone)]
pub(crate) struct GlyphMeta {
    pub mapping: Mapping,
    pub lsb: Option<f64>,
    pub rsb: Option<f64>,
    pub fixed_advance: bool,
    pub scale_set: bool,
}

/// Everything one folder import produces.
pub(crate) struct StageOut {
    pub font: Font,
    pub diags: Vec<Diagnostic>,
    pub spacing: spacing::SpacingReport,
    /// Aligned with `font.glyphs`; `None` for generated glyphs.
    pub meta: Vec<Option<GlyphMeta>>,
    pub scale: f64,
    pub plan: placement::Plan,
    pub sctx: spacing::Ctx,
    /// The metrics the import used (default values already scaled to the em).
    pub metrics: myfonty_model::MetricsConfig,
}

pub(crate) fn run(cfg: &Config, progress: &dyn ProgressSink) -> Result<ImportResult> {
    validate(cfg)?;
    let mut out = stage(cfg, None, progress, "")?;
    if !cfg.masters.is_empty() {
        weights::attach(cfg, &mut out, progress)?;
    }
    let italic = if cfg.italic.enabled {
        let it = crate::italic::build(cfg, &out, progress)?;
        out.diags.extend(it.diags);
        // The two halves of the pair describe each other in STAT.
        if let Some(v) = out.font.variation.as_mut() {
            v.stat_ital = true;
        }
        Some(it.import)
    } else {
        None
    };
    Ok(ImportResult { font: out.font, diagnostics: out.diags, spacing: out.spacing, italic })
}

/// Import the folder `dir` the way a weight master or the italic folder is imported: with the base's
/// scale, default metrics and placement modes, and none of the family settings (no masters, no
/// italic) so the folder is read as one plain set of glyphs.
pub(crate) fn stage_like_base(
    cfg: &Config,
    base: &StageOut,
    dir: &std::path::Path,
    progress: &dyn ProgressSink,
    label: &str,
) -> Result<StageOut> {
    let mut mcfg = cfg.clone();
    mcfg.masters.clear();
    mcfg.instances.clear();
    mcfg.italic = myfonty_model::ItalicConfig::default();
    mcfg.input.dir = dir.to_path_buf();
    mcfg.metrics = base.metrics.clone();
    mcfg.metrics.vertical = base.plan.vertical;
    mcfg.metrics.horizontal = base.plan.horizontal;
    stage(&mcfg, Some(base.scale), progress, label)
}

/// Import one folder (`cfg.input.dir`). `forced_scale` is set for weight masters: they use the
/// base master's scale and already-scaled default metrics. `label` prefixes progress messages.
pub(crate) fn stage(
    cfg: &Config,
    forced_scale: Option<f64>,
    progress: &dyn ProgressSink,
    label: &str,
) -> Result<StageOut> {
    progress.emit(ProgressEvent {
        stage: Stage::Scan,
        current: 0,
        total: 1,
        message: format!("{label}scanning {}", cfg.input.dir.display()),
    });
    let scan = crate::scan(cfg)?;
    let mut diags = scan.diagnostics;
    let overrides = override_index(cfg);
    let entries: Vec<&ScanEntry> = scan
        .entries
        .iter()
        .filter(|e| !overrides.get(&e.stem.nfc().collect::<String>()).is_some_and(|o| o.ignore))
        .collect();
    progress.emit(ProgressEvent {
        stage: Stage::Scan,
        current: 1,
        total: 1,
        message: format!("{label}{} SVG file(s)", entries.len()),
    });

    if entries.is_empty() {
        diags.push(Diagnostic::error("MF045", format!("no SVG glyphs to import in {}", cfg.input.dir.display())));
        return Err(Error::Diagnostics(diags));
    }

    // Parse in parallel; `collect` on an indexed iterator keeps the input order.
    let total = entries.len();
    let done = AtomicUsize::new(0);
    let parsed: Vec<ParseOutput> = entries
        .par_iter()
        .map(|e| {
            let out = svg::parse_file_with(&e.file, &cfg.input.limits);
            let n = done.fetch_add(1, Ordering::Relaxed) + 1;
            progress.emit(ProgressEvent {
                stage: Stage::Import,
                current: n,
                total,
                message: format!(
                    "{label}{}",
                    e.file.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()
                ),
            });
            out
        })
        .collect();

    // Keep the files that parsed; carry their diagnostics in entry order.
    let mut ok: Vec<(&ScanEntry, svg::ParsedSvg)> = Vec::new();
    for (entry, out) in entries.iter().zip(parsed) {
        diags.extend(out.diagnostics.into_iter().map(|d| d.with_glyph(&entry.glyph_name)));
        if let Some(s) = out.svg {
            if s.ink.is_none() && !is_whitespace_mapping(&entry.mapping) {
                diags.push(
                    Diagnostic::warning("MF024", "SVG contains no drawable outline (empty glyph)")
                        .with_file(&entry.file)
                        .with_glyph(&entry.glyph_name),
                );
            }
            ok.push((entry, s));
        }
    }
    if ok.is_empty() {
        diags.push(Diagnostic::error("MF045", "none of the SVG files could be imported"));
        return Err(Error::Diagnostics(diags));
    }

    // Defaults are 1000-unit values: scale them to the configured em (explicit values are kept).
    let (effective_metrics, scaled_note) = if forced_scale.is_some() {
        (cfg.metrics.clone(), None)
    } else {
        placement::scale_default_metrics(&cfg.metrics)
    };
    diags.extend(scaled_note);
    let effective_cfg = Config { metrics: effective_metrics, ..cfg.clone() };
    let cfg = &effective_cfg;

    // Place.
    let inputs: Vec<GlyphInput<'_>> = ok
        .iter()
        .map(|(e, s)| GlyphInput {
            name: &e.glyph_name,
            mapping: &e.mapping,
            width: s.width,
            height: s.height,
            outline: &s.outline,
            ink: s.ink,
            over: overrides.get(&e.stem.nfc().collect::<String>()).copied(),
        })
        .collect();
    let mut placement = placement::place_with_scale(&cfg.metrics, &inputs, forced_scale);
    diags.extend(std::mem::take(&mut placement.diagnostics));

    // Spacing: optical side bearings (only where the placement stage chose `ink` bearings).
    let sctx = spacing::Ctx::new(
        &cfg.spacing,
        f64::from(cfg.metrics.units_per_em),
        f64::from(placement.x_height),
        f64::from(placement.cap_height),
    );
    let space_inputs: Vec<SpaceInput<'_>> = inputs
        .iter()
        .map(|g| SpaceInput {
            name: g.name,
            mapping: g.mapping,
            lsb_override: g.over.and_then(|o| o.lsb).filter(|v| v.is_finite()).map(f64::from),
            rsb_override: g.over.and_then(|o| o.rsb).filter(|v| v.is_finite()).map(f64::from),
            fixed_advance: g.over.is_some_and(|o| o.advance.is_some()),
            scale_set: g.over.is_some_and(|o| o.scale.is_some()),
        })
        .collect();
    let mut outlines: Vec<_> = placement.glyphs.iter_mut().map(|p| std::mem::take(&mut p.outline)).collect();
    let mut advances: Vec<u16> = placement.glyphs.iter().map(|p| p.advance).collect();
    spacing::check_sizes(&placement.plan.refs, &space_inputs, &outlines, &mut diags);
    let spacing_report = if placement.plan.horizontal == myfonty_model::HorizontalMode::Frame {
        diags.push(Diagnostic::info(
            "MF060",
            "spacing: horizontal=frame, the artboard bearings are kept (automatic spacing needs ink-cropped glyphs)",
        ));
        spacing::SpacingReport::default()
    } else {
        spacing::apply(
            &cfg.spacing,
            &sctx,
            f64::from(cfg.metrics.side_bearing),
            &space_inputs,
            &mut outlines,
            &mut advances,
            &mut diags,
        )
    };
    for ((p, o), a) in placement.glyphs.iter_mut().zip(outlines).zip(advances) {
        p.outline = o;
        p.advance = a;
    }

    // Assemble.
    let imported: Vec<ImportedGlyph> = ok
        .iter()
        .zip(placement.glyphs)
        .map(|((e, _), p)| ImportedGlyph {
            name: e.glyph_name.clone(),
            mapping: e.mapping.clone(),
            outline: p.outline,
            advance: p.advance,
            source: e.file.clone(),
        })
        .collect();
    let metrics = generate::font_metrics(cfg, placement.cap_height, placement.x_height);
    let glyphs = generate::assemble(cfg, imported, &metrics, &mut diags);
    let mut font = Font {
        kerning: Vec::new(),
        variation: None,
        names: cfg.names.clone(),
        style: cfg.style.clone(),
        metrics,
        glyphs,
        timestamp: generate::timestamp_for(cfg),
    };

    font.kerning = kerning::build(&font, cfg, &sctx, &mut diags);

    progress.emit(ProgressEvent {
        stage: Stage::Import,
        current: total,
        total,
        message: format!("{label}{} glyphs", font.glyphs.len()),
    });

    // Per-glyph facts for later re-spacing, aligned with the final glyph order: the first `.notdef`
    // file becomes glyph 0, every other imported glyph follows its file order.
    let meta_of = |e: &ScanEntry| {
        let o = overrides.get(&e.stem.nfc().collect::<String>()).copied();
        GlyphMeta {
            mapping: e.mapping.clone(),
            lsb: o.and_then(|o| o.lsb).filter(|v| v.is_finite()).map(f64::from),
            rsb: o.and_then(|o| o.rsb).filter(|v| v.is_finite()).map(f64::from),
            fixed_advance: o.is_some_and(|o| o.advance.is_some()),
            scale_set: o.is_some_and(|o| o.scale.is_some()),
        }
    };
    let first_notdef = ok.iter().position(|(e, _)| matches!(e.mapping, Mapping::NotDef));
    let mut rest = ok.iter().enumerate().filter(|(i, _)| Some(*i) != first_notdef).map(|(_, (e, _))| meta_of(e));
    let meta: Vec<Option<GlyphMeta>> = font
        .glyphs
        .iter()
        .enumerate()
        .map(|(gi, g)| {
            if g.kind != myfonty_model::GlyphKind::Imported {
                None
            } else if gi == 0 {
                first_notdef.map(|i| meta_of(ok[i].0))
            } else {
                rest.next()
            }
        })
        .collect();
    Ok(StageOut {
        font,
        diags,
        spacing: spacing_report,
        meta,
        scale: placement.plan.scale,
        plan: placement.plan,
        sctx,
        metrics: cfg.metrics.clone(),
    })
}
