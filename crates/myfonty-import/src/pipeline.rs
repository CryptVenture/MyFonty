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
use crate::svg::{self, ParseOutput};
use crate::{ImportResult, Mapping, ScanEntry};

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

pub(crate) fn run(cfg: &Config, progress: &dyn ProgressSink) -> Result<ImportResult> {
    validate(cfg)?;

    progress.emit(ProgressEvent {
        stage: Stage::Scan,
        current: 0,
        total: 1,
        message: format!("scanning {}", cfg.input.dir.display()),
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
        message: format!("{} SVG file(s)", entries.len()),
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
                message: e.file.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(),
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
    let (effective_metrics, scaled_note) = placement::scale_default_metrics(&cfg.metrics);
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
    let placement = placement::place(&cfg.metrics, &inputs);
    diags.extend(placement.diagnostics);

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
    let font = Font {
        names: cfg.names.clone(),
        style: cfg.style.clone(),
        metrics,
        glyphs,
        timestamp: generate::timestamp_for(cfg),
    };

    progress.emit(ProgressEvent {
        stage: Stage::Import,
        current: total,
        total,
        message: format!("{} glyphs", font.glyphs.len()),
    });
    Ok(ImportResult { font, diagnostics: diags })
}
