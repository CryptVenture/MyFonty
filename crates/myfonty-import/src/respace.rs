//! Re-spacing and re-kerning of outlines that were moved after import (the italic companion).
//! Same engine and settings as the synthesized weights in `weights.rs`.

use kurbo::BezPath;
use myfonty_model::{Config, KernPair};

use crate::pipeline::StageOut;
use crate::spacing::{self, SpaceInput};
use crate::weights::restrict_kerning;

/// Re-space the glyphs flagged in `eligible` with the optical engine (docs/SPACING.md): their
/// `outlines` are shifted and their `advances` rewritten. Used for synthesized weights and italics.
pub(crate) fn respace_glyphs(
    cfg: &Config,
    base: &StageOut,
    eligible: &[bool],
    outlines: &mut [BezPath],
    advances: &mut [u16],
) {
    let spaced: Vec<usize> = (0..outlines.len()).filter(|&i| eligible[i]).collect();
    if spaced.is_empty() {
        return;
    }
    let font = &base.font;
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
    for (k, &i) in spaced.iter().enumerate() {
        outlines[i] = std::mem::take(&mut outs[k]);
        advances[i] = advs[k];
    }
}

/// Kerning of one master from its geometry: the engine's pairs, restricted to `pairs`.
pub(crate) fn master_kerning(
    cfg: &Config,
    base: &StageOut,
    outlines: &[BezPath],
    advances: &[u16],
    pairs: &[(String, String)],
) -> Vec<KernPair> {
    let mut mfont = base.font.clone();
    mfont.variation = None;
    for (i, g) in mfont.glyphs.iter_mut().enumerate() {
        g.outline = outlines[i].clone();
        g.advance = advances[i];
    }
    let mut sink = Vec::new();
    let table = crate::kerning::build(&mfont, cfg, &base.sctx, &mut sink);
    restrict_kerning(&table, pairs)
}
