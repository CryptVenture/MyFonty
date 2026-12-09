//! Optical pair kerning (docs/SPACING.md section 4).
//!
//! Side bearings (see [`crate::spacing`]) already equalise the white area beside each glyph up to
//! `depth`. Kerning supplies what that depth limit left out: for a pair, the extra white area the
//! facing profiles enclose when probing `KERN_DEPTH_MULT` times deeper, damped by `KERN_DAMP`, never
//! closing the nearest approach below a clearance. Glyphs whose facing profiles look alike share a
//! class, so the pair table is regular (and compresses to GPOS PairPos format 2).
//!
//! After the table of a master is final, a safety net ([`net`]) checks every letter pair of the font
//! at its real distance and loosens pairs whose ink would touch ([`master_kerning`] for synthesized
//! weights, [`build`] for the base).
//!
//! Diagnostics: `MF061` (warning) manual pair with an unknown glyph, `MF062` (info) pair count,
//! `MF150`-`MF152` the safety net (docs/SPACING.md).

mod net;

use std::collections::{BTreeMap, HashMap, HashSet};

use myfonty_model::{Config, Diagnostic, Font, Glyph, GlyphKind, KernPair, KerningMode};
use unicode_normalization::UnicodeNormalization;

use crate::spacing::{self, Category, Ctx, Profile, Side, SideMeasure, Zone};

/// Probe depth for kerning as a multiple of the spacing depth.
const KERN_DEPTH_MULT: f64 = 2.4;
/// Share of the extra white area that is kerned away.
const KERN_DAMP: f64 = 0.9;
/// Extra white area (share of the x-height) that is ignored: round-round corners never get kerned.
const DEAD_ZONE: f64 = 0.075;
/// Minimum remaining clearance between facing outlines (share of the x-height).
const MIN_CLEAR: f64 = 0.10;
/// Boost for pairs every type designer kerns.
const CLASSIC_BOOST: f64 = 1.15;
/// Non-classic pairs must be this much above `kern_threshold`.
const OTHER_THRESHOLD_MULT: f64 = 4.0;
/// Samples used for a profile signature.
const SIG_SAMPLES: usize = 6;
/// Punctuation that takes part in kerning.
const KERN_PUNCT: &str = ".,:;!?'\"-()/&\u{2018}\u{2019}\u{201c}\u{201d}\u{2013}\u{2014}";
/// Classic pairs (left+right), applied in both orders only where listed.
const CLASSIC: &[&str] = &[
    "AV",
    "AW",
    "AY",
    "AT",
    "AU",
    "AC",
    "AG",
    "AO",
    "AQ",
    "Av",
    "Aw",
    "Ay",
    "LT",
    "LV",
    "LW",
    "LY",
    "Ly",
    "PA",
    "P.",
    "P,",
    "RT",
    "RV",
    "RW",
    "RY",
    "TA",
    "TO",
    "TC",
    "TG",
    "Ty",
    "Te",
    "To",
    "Tr",
    "Ta",
    "Tu",
    "Tw",
    "Ty",
    "T.",
    "T,",
    "T-",
    "Tc",
    "Ts",
    "VA",
    "Va",
    "Ve",
    "Vo",
    "Vu",
    "V.",
    "V,",
    "WA",
    "We",
    "Wo",
    "Wa",
    "W.",
    "W,",
    "YA",
    "Yo",
    "Ya",
    "Ye",
    "Yu",
    "Y.",
    "Y,",
    "FA",
    "F.",
    "F,",
    "r.",
    "r,",
    "y.",
    "y,",
    "v.",
    "v,",
    "w.",
    "w,",
    "ov",
    "ow",
    "oy",
    "ve",
    "vo",
    "wo",
    "we",
    "yo",
    "ye",
    "ya",
    "va",
    "wa",
    "11",
    "1.",
    "7.",
    "7,",
    "AJ",
    "KO",
    "KC",
    "LO",
    "LC",
    "OA",
    "OV",
    "OW",
    "OY",
    "OX",
    "DA",
    "DV",
    "DY",
    "\u{201c}A",
    "'A",
];

/// One kernable base glyph.
struct Info {
    idx: usize,
    cp: char,
    cat: Category,
    zone: (f64, f64),
    prof: Profile,
    adv: f64,
    /// Distance from the advance edge to the outermost right ink / from 0 to the leftmost ink inside the zone.
    rref: f64,
    lref: f64,
    left_sig: Vec<i32>,
    right_sig: Vec<i32>,
}

/// Letters of the other cased European scripts (Latin Extended, Greek, Cyrillic) are kerned too.
fn is_other_letter(c: char) -> bool {
    c.is_alphabetic() && ('\u{c0}'..='\u{52f}').contains(&c) && !c.is_ascii()
}

fn is_base(c: char) -> bool {
    c.is_ascii_alphanumeric() || KERN_PUNCT.contains(c) || is_other_letter(c)
}

/// The Latin letter a Cyrillic or Greek letter looks like (so the classic pair table applies).
fn latin_look(c: char) -> char {
    const MAP: &[(char, char)] = &[
        ('\u{410}', 'A'),
        ('\u{412}', 'B'),
        ('\u{415}', 'E'),
        ('\u{41a}', 'K'),
        ('\u{41c}', 'M'),
        ('\u{41d}', 'H'),
        ('\u{41e}', 'O'),
        ('\u{420}', 'P'),
        ('\u{421}', 'C'),
        ('\u{422}', 'T'),
        ('\u{423}', 'Y'),
        ('\u{425}', 'X'),
        ('\u{430}', 'a'),
        ('\u{435}', 'e'),
        ('\u{43e}', 'o'),
        ('\u{440}', 'p'),
        ('\u{441}', 'c'),
        ('\u{443}', 'y'),
        ('\u{445}', 'x'),
        ('\u{391}', 'A'),
        ('\u{392}', 'B'),
        ('\u{395}', 'E'),
        ('\u{396}', 'Z'),
        ('\u{397}', 'H'),
        ('\u{399}', 'I'),
        ('\u{39a}', 'K'),
        ('\u{39b}', 'A'),
        ('\u{39c}', 'M'),
        ('\u{39d}', 'N'),
        ('\u{39f}', 'O'),
        ('\u{3a1}', 'P'),
        ('\u{3a4}', 'T'),
        ('\u{3a5}', 'Y'),
        ('\u{3a7}', 'X'),
        ('\u{3bf}', 'o'),
        ('\u{3bd}', 'v'),
        ('\u{3b3}', 'y'),
        ('\u{3c7}', 'x'),
    ];
    MAP.iter().find(|(from, _)| *from == c).map_or(c, |(_, to)| *to)
}

fn signature(side: &SideMeasure, limit: f64, q: f64) -> Vec<i32> {
    let n = side.depth.len();
    if n == 0 {
        return vec![-1; SIG_SAMPLES];
    }
    (0..SIG_SAMPLES)
        .map(|i| {
            let d = side.depth[((2 * i + 1) * n / (2 * SIG_SAMPLES)).min(n - 1)];
            if d.is_nan() { -1 } else { (d.min(limit) / q).round() as i32 }
        })
        .collect()
}

fn build_info(g: &Glyph, idx: usize, ctx: &Ctx) -> Option<Info> {
    let cp = *g.codepoints.first()?;
    let prof = Profile::new(&g.outline, ctx.step)?;
    let cat = spacing::categorize(Some(cp));
    let zone = ctx.zone_range(cat.zone, (prof.y0, prof.y1));
    if zone.1 - zone.0 <= 0.0 {
        return None;
    }
    let l = SideMeasure::new(&prof, Side::Left, zone)?;
    let r = SideMeasure::new(&prof, Side::Right, zone)?;
    let adv = f64::from(g.advance);
    let lim = ctx.depth * KERN_DEPTH_MULT;
    let q = ctx.upem / 8.0;
    let zk = match cat.zone {
        Zone::XHeight => 0,
        Zone::Cap => 1,
        Zone::Ink => 2,
    };
    let mut right_sig = signature(&r, lim, q);
    right_sig.push(zk + 10 * i32::from(cat.wall));
    let mut left_sig = signature(&l, lim, q);
    left_sig.push(zk + 10 * i32::from(cat.wall));
    Some(Info { idx, cp, cat, zone, rref: adv - r.edge, lref: l.edge, adv, prof, left_sig, right_sig })
}

/// Raw kern value (<= 0) for one ordered pair, plus the clearance-limited floor.
fn pair_value(l: &Info, r: &Info, ctx: &Ctx) -> Option<f64> {
    let band = match (l.cat.wall, r.cat.wall) {
        (true, true) => return None,
        (true, false) => r.zone,
        (false, true) => l.zone,
        _ => (l.zone.0.max(r.zone.0), l.zone.1.min(r.zone.1)),
    };
    let h = band.1 - band.0;
    let min_h = (l.zone.1 - l.zone.0).min(r.zone.1 - r.zone.0);
    if h <= 0.0 || h < 0.3 * min_h {
        return None;
    }
    let (ka, kb) = l.prof.k_range(band.0, band.1);
    let (d, dk) = (ctx.depth, ctx.depth * KERN_DEPTH_MULT);
    let (mut extra, mut n, mut min_gap) = (0.0, 0usize, f64::INFINITY);
    for k in ka..kb {
        let dl = if l.cat.wall { Some(l.rref) } else { l.prof.right(k).map(|x| l.adv - x) };
        let dr = if r.cat.wall { Some(r.lref) } else { r.prof.left(k) };
        let (Some(dl), Some(dr)) = (dl, dr) else { continue };
        let e = |dist: f64, rf: f64, lim: f64| dist.min(rf + lim);
        extra += e(dl, l.rref, dk) + e(dr, r.lref, dk) - e(dl, l.rref, d) - e(dr, r.lref, d);
        min_gap = min_gap.min(dl + dr);
        n += 1;
    }
    if n < 3 {
        return None;
    }
    let raw = -KERN_DAMP * (extra / n as f64 - DEAD_ZONE * ctx.xh).max(0.0);
    let floor = -(min_gap - MIN_CLEAR * ctx.xh).max(0.0);
    Some(raw.max(floor))
}

/// Nearest approach of `l` followed by `r` over every shared slice (no kerning), font units.
fn ink_gap(l: &Info, r: &Info) -> Option<f64> {
    let k0 = l.prof.k0.max(r.prof.k0);
    let k1 = (l.prof.k0 + l.prof.hi.len() as i32).min(r.prof.k0 + r.prof.lo.len() as i32);
    let mut best: Option<f64> = None;
    for k in k0..k1 {
        if let (Some(a), Some(b)) = (l.prof.right(k), r.prof.left(k)) {
            let g = l.adv - a + b;
            best = Some(best.map_or(g, |m| m.min(g)));
        }
    }
    best
}

fn is_classic(l: char, r: char) -> bool {
    let key: String = [latin_look(l), latin_look(r)].iter().collect();
    CLASSIC.contains(&key.as_str())
}

fn resolve(font: &Font, s: &str) -> Option<usize> {
    let spec = spacing_mapping(s);
    if let Some(i) = spec.and_then(|c| font.glyphs.iter().position(|g| g.codepoints.contains(&c))) {
        return Some(i);
    }
    font.glyphs.iter().position(|g| g.name == s)
}

fn spacing_mapping(s: &str) -> Option<char> {
    match crate::naming::parse_mapping_spec(s) {
        crate::Mapping::Codepoint(c) => Some(c),
        _ => None,
    }
}

/// Result of [`engine_table`]: the table, the number of automatic pairs, the manual pairs applied (by
/// name) and their count.
type EngineTable = (BTreeMap<(String, String), i16>, usize, HashSet<(String, String)>, usize);

/// The engine's table for the geometry in `font`: automatic pairs (when enabled) with the manual
/// overrides merged. Returns the table, the number of automatic pairs and the manual pairs applied.
fn engine_table(font: &Font, cfg: &Config, ctx: &Ctx, diags: &mut Vec<Diagnostic>) -> EngineTable {
    let sp = &cfg.spacing;
    let mut table: BTreeMap<(String, String), i16> = BTreeMap::new();
    let mut auto_count = 0usize;

    if sp.kerning == KerningMode::Auto {
        // Base glyphs and diacritic variants.
        let mut infos: Vec<Info> = Vec::new();
        let mut variants: HashMap<char, Vec<usize>> = HashMap::new();
        for (i, g) in font.glyphs.iter().enumerate() {
            if g.kind != GlyphKind::Imported
                || g.feature.is_some()
                || g.alternate_of.is_some()
                || g.codepoints.len() != 1
            {
                continue;
            }
            let c = g.codepoints[0];
            if is_base(c) {
                if let Some(info) = build_info(g, i, ctx) {
                    infos.push(info);
                }
            } else if let Some(b) = c.to_string().nfd().next().filter(|b| {
                b.is_ascii_alphabetic() && *b != c && c.to_string().nfd().all(|x| x == *b || is_combining(x))
            }) {
                variants.entry(b).or_default().push(i);
            }
        }
        infos.sort_by_key(|i| i.cp);
        // Classes by facing-profile signature.
        let mut lclass: BTreeMap<&Vec<i32>, Vec<usize>> = BTreeMap::new();
        let mut rclass: BTreeMap<&Vec<i32>, Vec<usize>> = BTreeMap::new();
        for (n, inf) in infos.iter().enumerate() {
            lclass.entry(&inf.right_sig).or_default().push(n);
            rclass.entry(&inf.left_sig).or_default().push(n);
        }
        let quant = (4.0 * ctx.upem / 1000.0).round().max(2.0);
        // `kern_limit` and `kern_threshold` are given for a 1000-unit em and follow the real em.
        let em = ctx.upem / 1000.0;
        let limit = f64::from(sp.kern_limit) * em;
        let thr = f64::from(sp.kern_threshold) * em;
        let members = |ns: &[usize]| -> Vec<usize> {
            let mut v = Vec::new();
            for &n in ns {
                v.push(infos[n].idx);
                if let Some(vs) = variants.get(&infos[n].cp) {
                    v.extend(vs);
                }
            }
            v
        };
        for lm in lclass.values() {
            for rm in rclass.values() {
                // Prefer a classic pair as the class representative so classic boosts apply.
                let rep = lm
                    .iter()
                    .flat_map(|&a| rm.iter().map(move |&b| (a, b)))
                    .find(|&(a, b)| is_classic(infos[a].cp, infos[b].cp))
                    .unwrap_or((lm[0], rm[0]));
                let (l, r) = (&infos[rep.0], &infos[rep.1]);
                let Some(raw) = pair_value(l, r, ctx) else { continue };
                let classic = is_classic(l.cp, r.cp);
                let mut v = raw * if classic { CLASSIC_BOOST } else { 1.0 };
                let need = if classic { thr } else { thr * OTHER_THRESHOLD_MULT };
                if v.abs() < need {
                    continue;
                }
                if limit > 0.0 {
                    v = v.clamp(-limit, limit);
                }
                // The class value comes from one representative; every member pair keeps at least the
                // engine's clearance at its own nearest approach (AA must not inherit AV).
                for &na in lm {
                    for &nb in rm {
                        let mut vm = v;
                        if let Some(g0) = ink_gap(&infos[na], &infos[nb]) {
                            vm = vm.max(-(g0 - MIN_CLEAR * ctx.xh).max(0.0));
                        }
                        let vm = (vm / quant).round() * quant;
                        if vm == 0.0 || vm.abs() < need {
                            continue;
                        }
                        for &a in &members(&[na]) {
                            for &b in &members(&[nb]) {
                                table.insert((font.glyphs[a].name.clone(), font.glyphs[b].name.clone()), vm as i16);
                            }
                        }
                    }
                }
            }
        }
        auto_count = table.len();
    }

    // Manual overrides.
    let mut manual = 0usize;
    let mut manual_keys: HashSet<(String, String)> = HashSet::new();
    for k in &cfg.kerning {
        match (resolve(font, &k.left), resolve(font, &k.right)) {
            (Some(a), Some(b)) => {
                let key = (font.glyphs[a].name.clone(), font.glyphs[b].name.clone());
                manual_keys.insert(key.clone());
                if k.value == 0 {
                    table.remove(&key);
                } else {
                    table.insert(key, k.value);
                }
                manual += 1;
            }
            _ => diags.push(Diagnostic::warning(
                "MF061",
                format!("kerning pair `{}` + `{}`: glyph not found in the font; pair ignored", k.left, k.right),
            )),
        }
    }
    (table, auto_count, manual_keys, manual)
}

fn pairs_of(table: BTreeMap<(String, String), i16>) -> Vec<KernPair> {
    table.into_iter().map(|((left, right), value)| KernPair { left, right, value }).collect()
}

fn summary(pairs: usize, auto_count: usize, manual: usize, mode: KerningMode) -> Diagnostic {
    Diagnostic::info(
        "MF062",
        format!(
            "kerning: {pairs} pair(s) ({auto_count} automatic before overrides, {manual} manual override(s) applied); mode={}",
            if mode == KerningMode::Auto { "auto" } else { "off" }
        ),
    )
}

/// Stem of the master (font units) for the safety net: measured, else a fraction of the em.
fn net_stem(font: &Font) -> f64 {
    let upem = f64::from(font.metrics.units_per_em.max(1));
    let m = crate::weightcal::measure_weight(font, true);
    let s = if m.usable() { m.stem } else { 0.09 * upem };
    if s.is_finite() { s.clamp(0.01 * upem, 0.4 * upem) } else { 0.09 * upem }
}

/// Compute automatic kerning (when enabled), merge manual overrides, run the safety net, return
/// sorted pairs. Used for the base master (and drawn masters); synthesized weights use
/// [`master_kerning`].
pub fn build(font: &Font, cfg: &Config, ctx: &Ctx, diags: &mut Vec<Diagnostic>) -> Vec<KernPair> {
    let (mut table, auto_count, manual_keys, manual) = engine_table(font, cfg, ctx, diags);
    if cfg.spacing.kerning == KerningMode::Auto {
        let rep = net::run(font, ctx, &mut table, None, &manual_keys, net_stem(font), 0.0);
        let label = format!("base weight {}", font.style.weight);
        diags.extend(net_diagnostics(&label, &rep));
    }
    let pairs = pairs_of(table);
    diags.push(summary(pairs.len(), auto_count, manual, cfg.spacing.kerning));
    pairs
}

/// Kerning of one synthesized master from its own final outlines and advances (`geometry`: the
/// base font with this master's outlines and advances in place), restricted to the pairs of the
/// base, then checked by the safety net against the base master `base` (its geometry and kerning).
///
/// Manual `[[kerning]]` values are base-weight values and are applied unchanged to every weight; the
/// net loosens them where the heavier ink would touch.
pub fn master_kerning(
    geometry: &Font,
    cfg: &Config,
    ctx: &Ctx,
    base: &Font,
    label: &str,
    diags: &mut Vec<Diagnostic>,
) -> Vec<KernPair> {
    let mut sink = Vec::new();
    let (engine, _, manual_keys, _) = engine_table(geometry, cfg, ctx, &mut sink);
    let manual_before: Vec<((String, String), i16)> =
        manual_keys.iter().filter_map(|k| engine.get(k).map(|v| (k.clone(), *v))).collect();
    let base_pairs: Vec<(String, String)> = base.kerning.iter().map(|k| (k.left.clone(), k.right.clone())).collect();
    let engine_pairs = pairs_of(engine);
    let mut table: BTreeMap<(String, String), i16> = crate::weights::restrict_kerning(&engine_pairs, &base_pairs)
        .into_iter()
        .map(|k| ((k.left, k.right), k.value))
        .collect();
    let mut rep = net::run(geometry, ctx, &mut table, Some(base), &HashSet::new(), net_stem(geometry), net_stem(base));
    rep.manual = manual_before.iter().filter(|(k, v)| table.get(k).copied().unwrap_or(0) != *v).count();
    diags.extend(net_diagnostics(label, &rep));
    pairs_of(table)
}

/// Keep the weights *between* the masters clear too.
///
/// Static instances and the variable font interpolate outlines and kerning between two masters, and the
/// nearest approach of a pair is not linear in the interpolation (a hook moves past a diagonal on the way):
/// a pair that is clear in both masters can touch in between. For every instance weight that is not a
/// master the interpolated font ([`crate::instance_font`], the very font the static output and the preview
/// use) is run through the safety net; a pair that needs a raise gets the raise (plus one unit) on both
/// neighbouring masters, so the interpolation of the kerning is raised by at least that much anywhere
/// between them. Only loosens; one summary (`MF153`).
pub(crate) fn interpolation_pass(font: &mut Font, ctx: &Ctx, diags: &mut Vec<Diagnostic>) {
    let Some(var) = font.variation.as_ref() else { return };
    let locs: Vec<f32> = {
        let mut v: Vec<f32> = var.masters.iter().map(|m| m.location).collect();
        v.push(var.axes.first().map_or(f32::from(font.style.weight), |a| a.default));
        v.sort_by(f32::total_cmp);
        v.dedup();
        v
    };
    let default = var.axes.first().map_or(f32::from(font.style.weight), |a| a.default);
    let mut weights: Vec<f32> = var.instances.iter().map(|i| i.weight).filter(|w| !locs.contains(w)).collect();
    weights.sort_by(f32::total_cmp);
    weights.dedup();
    // raise[(left, right)][source index] where source index = position in `locs`
    let mut raise: BTreeMap<(String, String), Vec<i32>> = BTreeMap::new();
    let mut touched: Vec<f32> = Vec::new();
    for &w in &weights {
        let Ok(inst) = crate::instance_font(font, "", w) else { continue };
        let mut table: BTreeMap<(String, String), i16> =
            inst.kerning.iter().map(|k| ((k.left.clone(), k.right.clone()), k.value)).collect();
        let before = table.clone();
        let stem = net_stem(&inst);
        // (no base-rhythm demand here: that is a property of the masters, only contact is repaired)
        let rep = net::run(&inst, ctx, &mut table, Some(font), &HashSet::new(), stem, 0.0);
        if rep.loosened == 0 {
            continue;
        }
        let Some(hi) = locs.iter().position(|l| *l > w) else { continue };
        if hi == 0 {
            continue;
        }
        for (k, v) in &table {
            let was = before.get(k).copied().unwrap_or(0);
            if *v > was {
                let d = i32::from(*v) - i32::from(was) + 1;
                let e = raise.entry(k.clone()).or_insert_with(|| vec![0; locs.len()]);
                e[hi - 1] = e[hi - 1].max(d);
                e[hi] = e[hi].max(d);
            }
        }
        touched.push(w);
    }
    if raise.is_empty() {
        return;
    }
    let mut changed = 0usize;
    let mut apply = |pairs: &mut Vec<KernPair>, idx: usize| {
        for ((l, r), d) in &raise {
            let d = d[idx];
            if d == 0 {
                continue;
            }
            match pairs.iter_mut().find(|k| k.left == *l && k.right == *r) {
                Some(k) => k.value = (i32::from(k.value) + d).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
                None => {
                    pairs.push(KernPair { left: l.clone(), right: r.clone(), value: d.min(i32::from(i16::MAX)) as i16 })
                }
            }
            changed += 1;
        }
        pairs.retain(|k| k.value != 0);
        pairs.sort_by(|a, b| (&a.left, &a.right).cmp(&(&b.left, &b.right)));
    };
    for (idx, &loc) in locs.iter().enumerate() {
        if loc == default {
            apply(&mut font.kerning, idx);
        } else if let Some(m) = font.variation.as_mut().and_then(|v| v.masters.iter_mut().find(|m| m.location == loc)) {
            apply(&mut m.kerning, idx);
        }
    }
    diags.push(Diagnostic::info(
        "MF153",
        format!(
            "kerning safety net, weights between masters: interpolating the masters would bring {} pair(s) too close at weight(s) {}; those pairs were loosened by the missing amount in the neighbouring masters ({changed} value(s) changed)",
            raise.len(),
            touched.iter().map(|w| format!("{w:.0}")).collect::<Vec<_>>().join(", ")
        ),
    ));
}

/// The summary lines of one net run (nothing when nothing had to be done).
fn net_diagnostics(label: &str, rep: &net::NetReport) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    if rep.connected {
        out.push(Diagnostic::info(
            "MF151",
            format!(
                "kerning safety net, {label}: {} lowercase pair(s) touch by design (a connected or script-like design); spacing and kerning of this weight are left as drawn",
                rep.kept_touching
            ),
        ));
        return out;
    }
    if rep.loosened > 0 {
        let manual = if rep.manual > 0 {
            format!(
                "; {} manual [[kerning]] pair(s) (base-weight values, applied unchanged) were loosened for this weight",
                rep.manual
            )
        } else {
            String::new()
        };
        let worst =
            rep.worst.as_ref().map_or(String::new(), |(l, r, d)| format!("; largest change {d:+} on `{l}` + `{r}`"));
        out.push(Diagnostic::info(
            "MF150",
            format!(
                "kerning safety net, {label}: {} of {} pair(s) came closer than allowed (at least {:.0} units = {:.0}% of the stem {:.0}, and a weight heavier than the base keeps at least 85% of the base's gap per pair) and were loosened ({} not in the table before){manual}{worst}",
                rep.loosened,
                rep.checked,
                rep.min_gap,
                100.0 * rep.min_gap / rep.stem.max(1.0),
                rep.stem,
                rep.added
            ),
        ));
    }
    if rep.unfixed > 0 {
        out.push(Diagnostic::warning(
            "MF152",
            format!(
                "kerning safety net, {label}: {} pair(s) still come closer than {:.0} units after the largest allowed correction; the side bearings of this weight are too tight for them",
                rep.unfixed, rep.min_gap
            ),
        ));
    }
    out
}

fn is_combining(c: char) -> bool {
    ('\u{300}'..='\u{36f}').contains(&c)
}

#[cfg(test)]
mod tests {
    use kurbo::BezPath;
    use myfonty_model::{
        Axis, FontMetrics, FontNames, Instance, Master, MasterGlyph, SpacingConfig, StyleConfig, Variation,
    };

    use super::*;

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> BezPath {
        let mut p = BezPath::new();
        p.move_to((x0, y0));
        p.line_to((x1, y0));
        p.line_to((x1, y1));
        p.line_to((x0, y1));
        p.close_path();
        p
    }

    fn glyph(c: char, outline: BezPath, advance: u16) -> Glyph {
        Glyph {
            name: c.to_string(),
            codepoints: vec![c],
            ligature: None,
            feature: None,
            alternate_of: None,
            outline,
            advance,
            kind: GlyphKind::Imported,
            source: None,
        }
    }

    /// `a` is a box; `b` is a bar that sits above `a` in the light master and beside it in the bold one,
    /// so halfway it is beside `a` with the interpolated (negative) kerning: contact between the masters.
    fn font() -> Font {
        let a = rect(0.0, 0.0, 300.0, 500.0);
        let b_light = rect(0.0, 600.0, 200.0, 700.0);
        let b_bold = rect(0.0, 0.0, 200.0, 100.0);
        let kern = |v| vec![KernPair { left: "a".into(), right: "b".into(), value: v }];
        let master = |w: f32, b: &BezPath, k: i16| Master {
            name: format!("M{w}"),
            location: w,
            glyphs: vec![
                MasterGlyph { outline: a.clone(), advance: 310 },
                MasterGlyph { outline: b.clone(), advance: 300 },
            ],
            kerning: kern(k),
            synthetic: false,
        };
        Font {
            names: FontNames::default(),
            style: StyleConfig::default(),
            metrics: FontMetrics {
                units_per_em: 1000,
                ascent: 800,
                descent: 200,
                line_gap: 0,
                cap_height: 700,
                x_height: 500,
                underline_position: -100,
                underline_thickness: 50,
            },
            glyphs: vec![glyph('a', a.clone(), 310), glyph('b', b_light, 300)],
            timestamp: 0,
            kerning: kern(-100),
            variation: Some(Variation {
                axes: vec![Axis { tag: "wght".into(), name: "Weight".into(), min: 400.0, default: 400.0, max: 800.0 }],
                masters: vec![master(800.0, &b_bold, 0)],
                instances: vec![Instance { name: "Mid".into(), weight: 600.0 }],
                stat_ital: false,
                tuning: Default::default(),
            }),
        }
    }

    #[test]
    fn a_pair_that_touches_only_between_two_masters_is_loosened_in_both() {
        let mut f = font();
        let ctx = Ctx::new(&SpacingConfig::default(), 1000.0, 500.0, 700.0);
        let mut diags = Vec::new();
        interpolation_pass(&mut f, &ctx, &mut diags);
        assert!(diags.iter().any(|d| d.code == "MF153"), "{diags:?}");
        let mid = crate::instance_font(&f, "Mid", 600.0).unwrap();
        let (inks, _) = (net::inks(&mid, &ctx, &HashSet::new()), ());
        let (a, b) = (&inks[0], &inks[1]);
        let k = f64::from(mid.kerning.iter().find(|k| k.left == "a").map_or(0, |k| k.value));
        let gap = a.gap(b).unwrap() + k;
        assert!(gap >= net::min_gap(0.09 * 1000.0, 1000.0) - 1.5, "gap {gap}");
        // both masters were raised, only upwards
        assert!(f.kerning[0].value > -100);
        assert!(f.variation.as_ref().unwrap().masters[0].kerning[0].value > 0);
        // the masters themselves are unchanged otherwise: running again finds nothing
        let mut again = Vec::new();
        interpolation_pass(&mut f, &ctx, &mut again);
        assert!(again.is_empty(), "{again:?}");
    }
}
