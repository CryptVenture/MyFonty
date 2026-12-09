//! Optical pair kerning (docs/SPACING.md section 4).
//!
//! Side bearings (see [`crate::spacing`]) already equalise the white area beside each glyph up to
//! `depth`. Kerning supplies what that depth limit left out: for a pair, the extra white area the
//! facing profiles enclose when probing `KERN_DEPTH_MULT` times deeper, damped by `KERN_DAMP`, never
//! closing the nearest approach below a clearance. Glyphs whose facing profiles look alike share a
//! class, so the pair table is regular (and compresses to GPOS PairPos format 2).
//!
//! Diagnostics: `MF061` (warning) manual pair with an unknown glyph, `MF062` (info) pair count.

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

fn is_base(c: char) -> bool {
    c.is_ascii_alphanumeric() || KERN_PUNCT.contains(c)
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

fn is_classic(l: char, r: char) -> bool {
    let key: String = [l, r].iter().collect();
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

/// Compute automatic kerning (when enabled), merge manual overrides, return sorted pairs.
pub fn build(font: &Font, cfg: &Config, ctx: &Ctx, diags: &mut Vec<Diagnostic>) -> Vec<KernPair> {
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
        let limit = f64::from(sp.kern_limit);
        let thr = f64::from(sp.kern_threshold);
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
                let v = (v / quant).round() * quant;
                if v == 0.0 {
                    continue;
                }
                for &a in &members(lm) {
                    for &b in &members(rm) {
                        table.insert((font.glyphs[a].name.clone(), font.glyphs[b].name.clone()), v as i16);
                    }
                }
            }
        }
        auto_count = table.len();
    }

    // Manual overrides.
    let mut manual = 0usize;
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    for k in &cfg.kerning {
        match (resolve(font, &k.left), resolve(font, &k.right)) {
            (Some(a), Some(b)) => {
                let key = (font.glyphs[a].name.clone(), font.glyphs[b].name.clone());
                seen.insert((a, b));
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
    let pairs: Vec<KernPair> =
        table.into_iter().map(|((left, right), value)| KernPair { left, right, value }).collect();
    diags.push(Diagnostic::info(
        "MF062",
        format!(
            "kerning: {} pair(s) ({} automatic before overrides, {} manual override(s) applied); mode={}",
            pairs.len(),
            auto_count,
            manual,
            if sp.kerning == KerningMode::Auto { "auto" } else { "off" }
        ),
    ));
    pairs
}

fn is_combining(c: char) -> bool {
    ('\u{300}'..='\u{36f}').contains(&c)
}
