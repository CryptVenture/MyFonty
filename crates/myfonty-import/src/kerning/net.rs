//! Kerning safety net (docs/SPACING.md section 3b).
//!
//! After the pair table of one master is final, the ink of every letter x letter pair of the font is
//! compared at the pair's real distance (advance + kerning): the nearest approach per horizontal
//! slice must not fall below a minimum gap that is proportional to the stem of *that master*
//! (with an em-based floor). Pairs that come closer get their kerning raised just enough
//! (never a pair that is closer than the same pair in the base weight, so connected scripts and
//! intentional ligature-like pairs stay as drawn). One summary per master.
//!
//! The net looks at the final outlines and advances it is given, never at the base geometry.

use std::collections::{BTreeMap, HashMap, HashSet};

use myfonty_model::{Font, Glyph, GlyphKind};
use rayon::prelude::*;

use crate::spacing::{self, Ctx, Kind, Profile};

/// Smallest gap, share of the master's measured stem.
pub(crate) const MIN_GAP_STEM: f64 = 0.18;
/// ... and never below this share of the em.
pub(crate) const MIN_GAP_EM: f64 = 0.012;
/// ... nor above this share of the em (a very heavy stem must not demand an absurd gap).
pub(crate) const MAX_GAP_EM: f64 = 0.05;
/// The net never raises a pair beyond this share of the em.
const MAX_RAISE_EM: f64 = 0.20;
/// At most this many glyphs take part (letters and digits, by code point).
const MAX_GLYPHS: usize = 700;
/// A base design where more than this share of the lowercase pairs touch or overlap is a connected
/// (script-like) design: the net leaves it alone.
const CONNECTED_SHARE: f64 = 0.08;

/// Ink of one glyph as per-slice distances measured from the advance edges.
pub(crate) struct Ink {
    pub name: String,
    k0: i32,
    /// distance from the right advance edge to the ink (`adv - hi`), NaN = no ink in the slice
    right: Vec<f32>,
    /// distance from the origin to the ink (`lo`), NaN = no ink in the slice
    left: Vec<f32>,
    cp: Option<char>,
    letter: bool,
    lower: bool,
}

impl Ink {
    fn new(g: &Glyph, ctx: &Ctx) -> Option<Self> {
        if g.advance == 0 || g.outline.elements().is_empty() {
            return None;
        }
        let p = Profile::new(&g.outline, ctx.step)?;
        let adv = f64::from(g.advance);
        let cp = if g.codepoints.len() == 1 { Some(g.codepoints[0]) } else { None };
        let kind = spacing::categorize(cp).kind;
        let single = g.kind == GlyphKind::Imported && g.feature.is_none() && g.alternate_of.is_none();
        Some(Self {
            name: g.name.clone(),
            k0: p.k0,
            right: p.hi.iter().map(|&h| if h.is_nan() { f32::NAN } else { (adv - f64::from(h)) as f32 }).collect(),
            left: p.lo.clone(),
            cp,
            letter: single && cp.is_some() && matches!(kind, Kind::Lower | Kind::Upper | Kind::Digit),
            lower: matches!(kind, Kind::Lower),
        })
    }

    /// Nearest approach (font units) of `self` followed by `r` with no kerning; `None` when no
    /// slice holds ink on both sides.
    pub(crate) fn gap(&self, r: &Ink) -> Option<f64> {
        let a = self.k0.max(r.k0);
        let b = (self.k0 + self.right.len() as i32).min(r.k0 + r.left.len() as i32);
        let mut m = f32::INFINITY;
        for k in a..b {
            let x = self.right[(k - self.k0) as usize] + r.left[(k - r.k0) as usize];
            if x < m {
                m = x;
            }
        }
        m.is_finite().then_some(f64::from(m))
    }
}

/// Ink of the glyphs that matter for a font: letters / digits (capped) and every named glyph.
pub(crate) fn inks(font: &Font, ctx: &Ctx, extra: &HashSet<&str>) -> Vec<Ink> {
    let mut v: Vec<Ink> = font.glyphs.iter().filter_map(|g| Ink::new(g, ctx)).collect();
    v.retain(|i| i.letter || extra.contains(i.name.as_str()));
    // Keep the lowest code points when a font is huge (letters before everything else).
    if v.iter().filter(|i| i.letter).count() > MAX_GLYPHS {
        v.sort_by_key(|i| (!i.letter, i.cp));
        let mut seen = 0usize;
        v.retain(|i| {
            if !i.letter {
                return true;
            }
            seen += 1;
            seen <= MAX_GLYPHS
        });
    }
    v
}

/// What the net found for one master.
#[derive(Debug, Default, Clone)]
pub struct NetReport {
    /// Pairs examined.
    pub checked: usize,
    /// Pairs whose kerning was raised (loosened).
    pub loosened: usize,
    /// Of those, pairs that were not in the table before.
    pub added: usize,
    /// Pairs that still come closer than required (capped by the maximum raise).
    pub unfixed: usize,
    /// Largest raise and its pair.
    pub worst: Option<(String, String, i32)>,
    /// The required gap in font units and the measured stem.
    pub min_gap: f64,
    pub stem: f64,
    /// The base design is connected (script-like) and was left alone.
    pub connected: bool,
    /// Pairs that touch or overlap in the (reference) base design and are kept as designed.
    pub kept_touching: usize,
}

/// Minimum gap for a master with this stem.
pub(crate) fn min_gap(stem: f64, upem: f64) -> f64 {
    (MIN_GAP_STEM * stem).clamp(MIN_GAP_EM * upem, MAX_GAP_EM * upem)
}

/// Repair `table` (glyph-name pairs -> kerning) for the master whose final geometry is `font`.
/// `reference` is the base master (its geometry and final kerning): pairs that are already tight
/// there are not required to be looser here. `protected` pairs are never touched (manual pairs of the
/// base).
pub(crate) fn run(
    font: &Font,
    ctx: &Ctx,
    table: &mut BTreeMap<(String, String), i16>,
    reference: Option<&Font>,
    protected: &HashSet<(String, String)>,
    stem: f64,
) -> NetReport {
    let upem = ctx.upem;
    let gap_req = min_gap(stem, upem);
    let mut rep = NetReport { min_gap: gap_req, stem, ..NetReport::default() };
    let extra: HashSet<&str> = table.keys().flat_map(|(l, r)| [l.as_str(), r.as_str()]).collect();
    let me = inks(font, ctx, &extra);
    let ref_inks = reference.map(|f| inks(f, ctx, &extra));
    let ref_by_name: HashMap<&str, &Ink> = ref_inks.iter().flatten().map(|i| (i.name.as_str(), i)).collect();
    let ref_kern: HashMap<(&str, &str), i16> = reference
        .map(|f| f.kerning.iter().map(|k| ((k.left.as_str(), k.right.as_str()), k.value)).collect())
        .unwrap_or_default();

    // All pairs: letters x letters plus every pair the table mentions.
    let letters: Vec<usize> = (0..me.len()).filter(|&i| me[i].letter).collect();
    let by_name: HashMap<&str, usize> = me.iter().enumerate().map(|(i, g)| (g.name.as_str(), i)).collect();
    let mut todo: Vec<(usize, usize)> = Vec::with_capacity(letters.len() * letters.len());
    for &a in &letters {
        for &b in &letters {
            todo.push((a, b));
        }
    }
    for (l, r) in table.keys() {
        if let (Some(&a), Some(&b)) = (by_name.get(l.as_str()), by_name.get(r.as_str())) {
            if !(me[a].letter && me[b].letter) {
                todo.push((a, b));
            }
        }
    }

    if reference.is_none() {
        // Connected designs (scripts that join letters): leave them as drawn.
        let low: Vec<usize> = letters.iter().copied().filter(|&i| me[i].lower).collect();
        let touching = |a: usize, b: usize| -> bool {
            let g = me[a].gap(&me[b]);
            let k = table.get(&(me[a].name.clone(), me[b].name.clone())).map_or(0.0, |v| f64::from(*v));
            g.is_some_and(|g| g + k <= 0.0)
        };
        let (mut total, mut touch) = (0usize, 0usize);
        for &a in &low {
            for &b in &low {
                total += 1;
                if touching(a, b) {
                    touch += 1;
                }
            }
        }
        if total >= 16 && touch as f64 / total as f64 > CONNECTED_SHARE {
            rep.connected = true;
            rep.kept_touching = touch;
            return rep;
        }
    }

    // Evaluate in parallel, apply sequentially (deterministic order: `todo` is ordered).
    let raise_cap = (MAX_RAISE_EM * upem).round() as i32;
    struct Fix {
        l: usize,
        r: usize,
        kern: i32,
        unfixed: bool,
        kept: bool,
    }
    let cur = |a: usize, b: usize| -> i32 {
        i32::from(table.get(&(me[a].name.clone(), me[b].name.clone())).copied().unwrap_or(0))
    };
    let fixes: Vec<Option<(Fix, i32)>> = todo
        .par_iter()
        .map(|&(a, b)| {
            let (l, r) = (&me[a], &me[b]);
            let g0 = l.gap(r)?;
            let k = cur(a, b);
            let mut req = gap_req;
            let mut kept = false;
            if let (Some(rl), Some(rr)) = (ref_by_name.get(l.name.as_str()), ref_by_name.get(r.name.as_str())) {
                if let Some(rg) = rl.gap(rr) {
                    let rk = f64::from(ref_kern.get(&(l.name.as_str(), r.name.as_str())).copied().unwrap_or(0));
                    let rgap = rg + rk;
                    if rgap <= 0.0 {
                        // touches or overlaps in the base design: intended
                        kept = true;
                        req = f64::NEG_INFINITY;
                    } else {
                        req = req.min(rgap);
                    }
                }
            }
            if kept {
                return Some((Fix { l: a, r: b, kern: k, unfixed: false, kept }, k));
            }
            if g0 + f64::from(k) >= req - 0.5 {
                return None;
            }
            let want = (req - g0).ceil() as i32;
            let new = want.min(raise_cap.max(k));
            let unfixed = g0 + f64::from(new) < req - 0.5;
            (new > k).then_some((Fix { l: a, r: b, kern: new, unfixed, kept }, k))
        })
        .collect();
    rep.checked = todo.len();
    for f in fixes.into_iter().flatten() {
        let (fix, old) = f;
        let key = (me[fix.l].name.clone(), me[fix.r].name.clone());
        if fix.kept {
            rep.kept_touching += 1;
            continue;
        }
        if protected.contains(&key) {
            continue;
        }
        if fix.unfixed {
            rep.unfixed += 1;
        }
        if fix.kern == 0 {
            table.remove(&key);
        } else {
            table.insert(key.clone(), fix.kern.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16);
        }
        rep.loosened += 1;
        if old == 0 {
            rep.added += 1;
        }
        let d = fix.kern - old;
        if rep.worst.as_ref().is_none_or(|w| d > w.2) {
            rep.worst = Some((key.0, key.1, d));
        }
    }
    rep
}
