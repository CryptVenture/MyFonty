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
/// A weight heavier than the base keeps at least this share of the base's gap of every pair. Real
/// families keep the absolute white between letters almost constant while the stems grow (measured on
/// Arial / Arial Bold / Arial Black, Verdana, Tahoma, Trebuchet: 0.85 to 1.05 of the regular gap for
/// most pairs), so ink growth must not eat it.
const KEEP_BASE_GAP: f64 = 0.85;
/// Largest correction for the base's rhythm per pair, and the smallest one worth making (shares of the em).
const RHYTHM_MAX_EM: f64 = 0.03;
const RHYTHM_MIN_EM: f64 = 0.004;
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
    /// Manual `[[kerning]]` pairs of the base the net had to change in this weight.
    pub manual: usize,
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
    ref_stem: f64,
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
        if let (Some(&a), Some(&b)) = (by_name.get(l.as_str()), by_name.get(r.as_str()))
            && !(me[a].letter && me[b].letter)
        {
            todo.push((a, b));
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
    // A weight heavier than the base must keep `keep` of the base's gap per pair (1.0x .. 1.2x the stem ramps
    // from no demand to `KEEP_BASE_GAP`).
    let heavier = ref_stem > 0.0 && stem > ref_stem;
    let keep =
        if heavier { 1.0 - (1.0 - KEEP_BASE_GAP) * ((stem / ref_stem - 1.0) / 0.2).clamp(0.0, 1.0) } else { 1.0 };
    let raise_cap = (MAX_RAISE_EM * upem).round() as i32;
    let rhythm_cap = (RHYTHM_MAX_EM * upem).round() as i32;
    let rhythm_min = (RHYTHM_MIN_EM * upem).round().max(1.0) as i32;
    enum Out {
        Touching,
        Raise { l: usize, r: usize, old: i32, new: i32, unfixed: bool },
    }
    let by_index: HashMap<(usize, usize), i16> = table
        .iter()
        .filter_map(|((l, r), v)| Some(((*by_name.get(l.as_str())?, *by_name.get(r.as_str())?), *v)))
        .collect();
    let cur = |a: usize, b: usize| -> i32 { i32::from(by_index.get(&(a, b)).copied().unwrap_or(0)) };
    let fixes: Vec<Out> = todo
        .par_iter()
        .filter_map(|&(a, b)| {
            let (l, r) = (&me[a], &me[b]);
            let g0 = l.gap(r)?;
            let k = cur(a, b);
            let (mut floor_req, mut rhythm_req) = (gap_req, f64::NEG_INFINITY);
            if let (Some(rl), Some(rr)) = (ref_by_name.get(l.name.as_str()), ref_by_name.get(r.name.as_str()))
                && let Some(rg) = rl.gap(rr)
            {
                let rk = f64::from(ref_kern.get(&(l.name.as_str(), r.name.as_str())).copied().unwrap_or(0));
                let rgap = rg + rk;
                if rgap <= 0.0 {
                    // touches or overlaps in the base design: intended
                    return Some(Out::Touching);
                }
                floor_req = floor_req.min(rgap);
                if heavier {
                    rhythm_req = keep * rgap;
                }
            }
            let mut new = k;
            if g0 + f64::from(k) < floor_req - 0.5 {
                new = ((floor_req - g0).ceil() as i32).min(raise_cap.max(k));
            }
            let unfixed = g0 + f64::from(new) < floor_req - 0.5;
            // Keep the base's rhythm, within a small correction (a bigger gap change is the shape's doing).
            let lack = (rhythm_req - (g0 + f64::from(new))).ceil();
            if lack >= f64::from(rhythm_min) {
                new += (lack as i32).min(rhythm_cap);
            }
            (new > k).then_some(Out::Raise { l: a, r: b, old: k, new, unfixed })
        })
        .collect();
    rep.checked = todo.len();
    for f in fixes {
        let Out::Raise { l, r, old, new, unfixed } = f else {
            rep.kept_touching += 1;
            continue;
        };
        let key = (me[l].name.clone(), me[r].name.clone());
        if protected.contains(&key) {
            continue;
        }
        if unfixed {
            rep.unfixed += 1;
        }
        if new == 0 {
            table.remove(&key);
        } else {
            table.insert(key.clone(), new.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16);
        }
        rep.loosened += 1;
        if old == 0 {
            rep.added += 1;
        }
        if rep.worst.as_ref().is_none_or(|w| new - old > w.2) {
            rep.worst = Some((key.0, key.1, new - old));
        }
    }
    rep
}

#[cfg(test)]
mod tests {
    use kurbo::BezPath;
    use myfonty_model::{FontMetrics, FontNames, SpacingConfig, StyleConfig};

    use super::*;

    fn glyph(c: char, x0: f64, x1: f64, adv: u16) -> Glyph {
        let mut p = BezPath::new();
        p.move_to((x0, 0.0));
        p.line_to((x1, 0.0));
        p.line_to((x1, 500.0));
        p.line_to((x0, 500.0));
        p.close_path();
        Glyph {
            name: c.to_string(),
            codepoints: vec![c],
            ligature: None,
            feature: None,
            alternate_of: None,
            outline: p,
            advance: adv,
            kind: GlyphKind::Imported,
            source: None,
        }
    }

    fn font(glyphs: Vec<Glyph>) -> Font {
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
            glyphs,
            timestamp: 0,
            kerning: Vec::new(),
            variation: None,
        }
    }

    fn ctx() -> Ctx {
        Ctx::new(&SpacingConfig::default(), 1000.0, 500.0, 700.0)
    }

    fn table(pairs: &[(&str, &str, i16)]) -> BTreeMap<(String, String), i16> {
        pairs.iter().map(|(l, r, v)| ((l.to_string(), r.to_string()), *v)).collect()
    }

    /// Four lowercase boxes `a b c d` with `gap` units between neighbours (before kerning).
    fn boxes(gap: f64) -> Font {
        font("abcd".chars().map(|c| glyph(c, 0.0, 300.0, (300.0 + gap) as u16)).collect())
    }

    #[test]
    fn a_kerned_pair_that_would_overlap_is_loosened_to_the_minimum_gap() {
        let f = boxes(60.0);
        let mut t = table(&[("a", "b", -90)]);
        let rep = run(&f, &ctx(), &mut t, None, &HashSet::new(), 100.0, 0.0);
        let min = min_gap(100.0, 1000.0);
        assert_eq!(rep.loosened, 1, "{rep:?}");
        let k = f64::from(t[&("a".to_string(), "b".to_string())]);
        assert!((60.0 + k - min).abs() <= 1.0, "gap {} wanted {min}", 60.0 + k);
    }

    #[test]
    fn a_pair_that_only_touches_because_of_the_spacing_is_added_with_a_positive_value() {
        let f = boxes(5.0);
        let mut t = BTreeMap::new();
        let rep = run(&f, &ctx(), &mut t, None, &HashSet::new(), 100.0, 0.0);
        assert!(rep.added > 0 && t.values().all(|v| *v > 0), "{rep:?} {t:?}");
        for ((l, r), v) in &t {
            assert!(l != r || *v > 0);
            assert!(5.0 + f64::from(*v) >= rep.min_gap - 1.0);
        }
    }

    #[test]
    fn open_pairs_and_manual_pairs_of_the_base_are_left_alone() {
        let f = boxes(120.0);
        let mut t = table(&[("a", "b", -50), ("c", "d", -118)]);
        let before = t.clone();
        let mut protect = HashSet::new();
        protect.insert(("c".to_string(), "d".to_string()));
        let rep = run(&f, &ctx(), &mut t, None, &protect, 100.0, 0.0);
        assert_eq!(t, before, "{rep:?}");
        assert_eq!(rep.loosened, 0);
    }

    #[test]
    fn a_connected_design_is_left_as_drawn() {
        // every lowercase pair overlaps: a script
        let f = boxes(-30.0);
        let mut t = table(&[("a", "b", -10)]);
        let before = t.clone();
        let rep = run(&f, &ctx(), &mut t, None, &HashSet::new(), 100.0, 0.0);
        assert!(rep.connected, "{rep:?}");
        assert_eq!(t, before);
    }

    #[test]
    fn contact_that_exists_in_the_base_weight_is_kept() {
        let base = boxes(0.0); // touches by design
        let mut t = BTreeMap::new();
        let heavy = boxes(-20.0);
        let rep = run(&heavy, &ctx(), &mut t, Some(&base), &HashSet::new(), 150.0, 100.0);
        assert!(t.is_empty() && rep.loosened == 0, "{rep:?} {t:?}");
        assert!(rep.kept_touching > 0);
    }

    #[test]
    fn a_heavier_weight_keeps_most_of_the_base_gap_of_every_pair() {
        let base = boxes(100.0);
        let heavy = boxes(60.0); // ink grew into the white
        let mut t = BTreeMap::new();
        let rep = run(&heavy, &ctx(), &mut t, Some(&base), &HashSet::new(), 150.0, 100.0);
        assert!(rep.loosened > 0, "{rep:?}");
        for v in t.values() {
            let gap = 60.0 + f64::from(*v);
            assert!((gap - 85.0).abs() <= 1.5, "gap {gap}");
        }
        // a lighter weight is never asked to keep the base's white
        let mut t2 = BTreeMap::new();
        let rep = run(&heavy, &ctx(), &mut t2, Some(&base), &HashSet::new(), 80.0, 100.0);
        assert_eq!(rep.loosened, 0, "{rep:?}");
    }

    #[test]
    fn the_same_result_every_time() {
        let f = boxes(5.0);
        let (mut a, mut b) = (BTreeMap::new(), BTreeMap::new());
        run(&f, &ctx(), &mut a, None, &HashSet::new(), 100.0, 0.0);
        run(&f, &ctx(), &mut b, None, &HashSet::new(), 100.0, 0.0);
        assert_eq!(a, b);
    }
}
