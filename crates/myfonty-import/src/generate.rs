//! Glyph assembly: auto-generated glyphs, naming clean-up, ligature/alternate metadata,
//! PUA assignment and the build timestamp.
//!
//! Diagnostics: `MF040` (info) generated glyphs, `MF041` (info) PUA assignment, `MF042`
//! (warning) PUA range exhausted, `MF043` (info) alternate tag without GSUB feature,
//! `MF044` (warning) alternate whose base glyph is missing.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use kurbo::{BezPath, Point};
use myfonty_model::{Config, Diagnostic, FontMetrics, Glyph, GlyphKind};

use crate::Mapping;

/// An imported, placed glyph waiting to become a [`Glyph`].
#[derive(Debug, Clone)]
pub struct ImportedGlyph {
    pub name: String,
    pub mapping: Mapping,
    pub outline: BezPath,
    pub advance: u16,
    pub source: PathBuf,
}

/// Maximum PostScript glyph name length.
const MAX_NAME_LEN: usize = 63;
/// Private Use Area (BMP) used by `input.pua`.
const PUA_START: u32 = 0xE000;
const PUA_END: u32 = 0xF8FF;

/// Timestamp for `head.created/modified`: config, else `SOURCE_DATE_EPOCH`, else now.
pub fn resolve_timestamp(configured: Option<i64>, source_date_epoch: Option<&str>, now: i64) -> i64 {
    configured
        .or_else(|| source_date_epoch.and_then(|s| s.trim().parse::<i64>().ok()).filter(|t| *t >= 0))
        .unwrap_or(now)
}

/// [`resolve_timestamp`] using the process environment and the system clock.
pub fn timestamp_for(cfg: &Config) -> i64 {
    let env = std::env::var("SOURCE_DATE_EPOCH").ok();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    resolve_timestamp(cfg.output.timestamp, env.as_deref(), now)
}

/// Font-wide metrics from the configuration plus the measured heights.
pub fn font_metrics(cfg: &Config, cap_height: i16, x_height: i16) -> FontMetrics {
    let m = &cfg.metrics;
    let upem = i32::from(m.units_per_em);
    FontMetrics {
        units_per_em: m.units_per_em,
        ascent: m.ascent,
        descent: m.descent.saturating_abs(),
        line_gap: m.line_gap,
        cap_height,
        x_height,
        underline_position: (-upem / 10).clamp(i32::from(i16::MIN), 0) as i16,
        underline_thickness: (upem / 20).clamp(1, i32::from(i16::MAX)) as i16,
    }
}

/// Hollow `.notdef` box sized to the cap height. Outer contour clockwise, inner counter-clockwise
/// (y-up), so a non-zero fill leaves the inside empty.
pub fn notdef_glyph(metrics: &FontMetrics) -> Glyph {
    let cap =
        if metrics.cap_height > 0 { f64::from(metrics.cap_height) } else { f64::from(metrics.units_per_em) * 0.7 };
    let margin = (cap * 0.07).round().max(1.0);
    let width = (cap * 0.6).round().max(4.0);
    let t = (cap * 0.07).round().max(1.0).min(width / 3.0).min(cap / 3.0).max(0.5);
    let (x0, x1, y0, y1) = (margin, margin + width, 0.0, cap.round());

    let mut p = BezPath::new();
    let pts = |v: &[(f64, f64)], p: &mut BezPath| {
        p.move_to(Point::new(v[0].0, v[0].1));
        for q in &v[1..] {
            p.line_to(Point::new(q.0, q.1));
        }
        p.close_path();
    };
    pts(&[(x0, y0), (x0, y1), (x1, y1), (x1, y0)], &mut p);
    pts(&[(x0 + t, y0 + t), (x1 - t, y0 + t), (x1 - t, y1 - t), (x0 + t, y1 - t)], &mut p);
    Glyph {
        name: ".notdef".into(),
        codepoints: Vec::new(),
        ligature: None,
        feature: None,
        alternate_of: None,
        outline: p,
        advance: (width + 2.0 * margin).round() as u16,
        kind: GlyphKind::Generated,
        source: None,
    }
}

fn generated(name: &str, cp: Option<char>, advance: u16) -> Glyph {
    Glyph {
        name: name.into(),
        codepoints: cp.into_iter().collect(),
        ligature: None,
        feature: None,
        alternate_of: None,
        outline: BezPath::new(),
        advance,
        kind: GlyphKind::Generated,
        source: None,
    }
}

/// Make `name` a valid PostScript glyph name (`[A-Za-z0-9._]`, <= 63 chars, no leading digit).
pub fn sanitize_name(name: &str) -> String {
    let mut s: String =
        name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '_' { c } else { '_' }).collect();
    if s.is_empty() {
        s.push_str("glyph");
    }
    if s.starts_with(|c: char| c.is_ascii_digit()) {
        s.insert(0, '_');
    }
    s.truncate(MAX_NAME_LEN);
    s
}

/// `name` made unique against `used` by appending `.1`, `.2`, ...; records the result.
fn unique_name(name: &str, used: &mut HashSet<String>) -> String {
    let base = sanitize_name(name);
    if used.insert(base.clone()) {
        return base;
    }
    for n in 1u32.. {
        let suffix = format!(".{n}");
        let mut stem = base.clone();
        stem.truncate(MAX_NAME_LEN - suffix.len());
        let cand = format!("{stem}{suffix}");
        if used.insert(cand.clone()) {
            return cand;
        }
    }
    unreachable!("u32 range exhausted")
}

/// GSUB feature for an alternate suffix: `ssNN` and `salt`/`smcp` pass through, `alt` -> `salt`,
/// `sc` -> `smcp`. Anything else stays an unencoded, unreachable glyph.
pub fn feature_for_tag(tag: &str) -> Option<String> {
    let t = tag.trim().to_ascii_lowercase();
    match t.as_str() {
        "alt" | "salt" => Some("salt".into()),
        "sc" | "smcp" => Some("smcp".into()),
        _ => {
            let digits = t.strip_prefix("ss")?;
            let n: u32 = digits.parse().ok().filter(|_| digits.len() == 2)?;
            (1..=20).contains(&n).then_some(t)
        }
    }
}

/// Build the final glyph list: `.notdef`, generated glyphs, then the imported glyphs in order.
pub fn assemble(
    cfg: &Config,
    imported: Vec<ImportedGlyph>,
    metrics: &FontMetrics,
    diags: &mut Vec<Diagnostic>,
) -> Vec<Glyph> {
    let mut used: HashSet<String> = HashSet::new();

    // Imported glyphs first (they keep their names), `.notdef` hoisted to the front.
    let mut notdef: Option<Glyph> = None;
    let mut glyphs: Vec<Glyph> = Vec::with_capacity(imported.len() + 5);
    let mut mappings: Vec<Mapping> = Vec::new();
    for ig in imported {
        let is_notdef = matches!(ig.mapping, Mapping::NotDef);
        let name = if is_notdef { ".notdef".to_string() } else { unique_name(&ig.name, &mut used) };
        let g = Glyph {
            name,
            codepoints: match &ig.mapping {
                Mapping::Codepoint(c) => vec![*c],
                _ => Vec::new(),
            },
            ligature: match &ig.mapping {
                Mapping::Ligature(cs) if cfg.features.ligatures => Some(cs.clone()),
                _ => None,
            },
            feature: None,
            alternate_of: None,
            outline: ig.outline,
            advance: ig.advance,
            kind: GlyphKind::Imported,
            source: Some(ig.source),
        };
        if is_notdef && notdef.is_none() {
            used.insert(".notdef".into());
            notdef = Some(g);
        } else {
            glyphs.push(g);
            mappings.push(ig.mapping);
        }
    }
    used.insert(".notdef".into());

    // Alternates: resolve base glyph names now that names are final.
    if cfg.features.alternates {
        let by_cp: HashMap<char, String> = glyphs
            .iter()
            .zip(&mappings)
            .filter(|(_, m)| matches!(m, Mapping::Codepoint(_)))
            .map(|(g, _)| (g.codepoints[0], g.name.clone()))
            .collect();
        let by_lig: HashMap<Vec<char>, String> = glyphs
            .iter()
            .zip(&mappings)
            .filter_map(|(g, m)| if let Mapping::Ligature(l) = m { Some((l.clone(), g.name.clone())) } else { None })
            .collect();
        for (g, m) in glyphs.iter_mut().zip(&mappings) {
            let Mapping::Alternate { base, tag } = m else { continue };
            match feature_for_tag(tag) {
                Some(f) => g.feature = Some(f),
                None => diags.push(
                    Diagnostic::info(
                        "MF043",
                        format!("alternate tag `.{tag}` has no OpenType feature mapping; glyph kept unencoded"),
                    )
                    .with_glyph(&g.name),
                ),
            }
            let base_name = match &**base {
                Mapping::Codepoint(c) => by_cp.get(c).cloned(),
                Mapping::Ligature(l) => by_lig.get(l).cloned(),
                _ => None,
            };
            match base_name {
                Some(n) => g.alternate_of = Some(n),
                None => diags.push(
                    Diagnostic::warning(
                        "MF044",
                        format!("alternate `{}` has no base glyph in the set; it cannot be substituted", g.name),
                    )
                    .with_glyph(&g.name),
                ),
            }
            if g.alternate_of.is_none() {
                g.feature = None;
            }
        }
    }

    // Generated glyphs (names made unique against imported ones).
    let has_cp = |gs: &[Glyph], c: char| gs.iter().any(|g| g.codepoints.contains(&c));
    let mut front: Vec<Glyph> = Vec::new();
    let mut made: Vec<&str> = Vec::new();
    let notdef = match notdef {
        Some(g) => g,
        None => {
            made.push(".notdef");
            notdef_glyph(metrics)
        }
    };
    front.push(notdef);
    let mut push_generated = |mut g: Glyph, front: &mut Vec<Glyph>, made: &mut Vec<&str>, label: &'static str| {
        g.name = unique_name(&g.name, &mut used);
        made.push(label);
        front.push(g);
    };
    push_generated(generated(".null", None, 0), &mut front, &mut made, ".null");
    if !has_cp(&glyphs, '\r') {
        push_generated(generated("CR", Some('\r'), 0), &mut front, &mut made, "CR");
    }
    let space_advance = glyphs
        .iter()
        .find(|g| g.codepoints.contains(&' '))
        .map(|g| g.advance)
        .or_else(|| (!has_cp(&glyphs, ' ')).then(|| cfg.metrics.space_width.unwrap_or(cfg.metrics.units_per_em / 4)))
        .unwrap_or(cfg.metrics.units_per_em / 4);
    if !has_cp(&glyphs, ' ') {
        push_generated(generated("space", Some(' '), space_advance), &mut front, &mut made, "space");
    }
    if !has_cp(&glyphs, '\u{a0}') {
        push_generated(generated("nbspace", Some('\u{a0}'), space_advance), &mut front, &mut made, "nbspace");
    }
    diags.push(Diagnostic::info("MF040", format!("generated glyphs: {}", made.join(", "))));

    if cfg.input.pua {
        let unmapped: Vec<bool> = mappings.iter().map(|m| matches!(m, Mapping::Unmapped)).collect();
        assign_pua(&mut glyphs, &unmapped, diags);
    }
    front.extend(glyphs);
    front
}

fn assign_pua(all: &mut [Glyph], unmapped: &[bool], diags: &mut Vec<Diagnostic>) {
    let mut used: HashSet<u32> = all.iter().flat_map(|g| g.codepoints.iter().map(|c| *c as u32)).collect();
    let mut next = PUA_START;
    let mut assigned = 0usize;
    let mut exhausted = 0usize;
    for (g, _) in all.iter_mut().zip(unmapped).filter(|(_, u)| **u) {
        while next <= PUA_END && used.contains(&next) {
            next += 1;
        }
        match char::from_u32(next).filter(|_| next <= PUA_END) {
            Some(c) => {
                used.insert(next);
                g.codepoints = vec![c];
                assigned += 1;
            }
            None => exhausted += 1,
        }
    }
    if assigned > 0 {
        diags.push(Diagnostic::info(
            "MF041",
            format!("assigned {assigned} unmapped glyph(s) to the Private Use Area from U+E000"),
        ));
    }
    if exhausted > 0 {
        diags.push(Diagnostic::warning(
            "MF042",
            format!("Private Use Area (U+E000..U+F8FF) exhausted; {exhausted} glyph(s) left unencoded"),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Shape;

    fn metrics() -> FontMetrics {
        font_metrics(&Config::default(), 700, 500)
    }

    fn imp(name: &str, mapping: Mapping) -> ImportedGlyph {
        let mut o = BezPath::new();
        o.move_to((0.0, 0.0));
        o.line_to((0.0, 100.0));
        o.line_to((100.0, 100.0));
        o.close_path();
        ImportedGlyph {
            name: name.into(),
            mapping,
            outline: o,
            advance: 500,
            source: PathBuf::from(format!("{name}.svg")),
        }
    }

    fn names(gs: &[Glyph]) -> Vec<&str> {
        gs.iter().map(|g| g.name.as_str()).collect()
    }

    #[test]
    fn timestamp_precedence() {
        assert_eq!(resolve_timestamp(Some(5), Some("9"), 1), 5);
        assert_eq!(resolve_timestamp(None, Some(" 9 "), 1), 9);
        assert_eq!(resolve_timestamp(None, Some("junk"), 1), 1);
        assert_eq!(resolve_timestamp(None, Some("-4"), 1), 1);
        assert_eq!(resolve_timestamp(None, None, 7), 7);
    }

    #[test]
    fn metrics_defaults() {
        let m = metrics();
        assert_eq!((m.units_per_em, m.ascent, m.descent, m.line_gap), (1000, 800, 200, 0));
        assert_eq!((m.cap_height, m.x_height), (700, 500));
        assert_eq!((m.underline_position, m.underline_thickness), (-100, 50));
    }

    #[test]
    fn notdef_is_a_hollow_box() {
        let g = notdef_glyph(&metrics());
        let b = g.bounds().unwrap();
        assert_eq!(b.y0, 0.0);
        assert_eq!(b.y1, 700.0);
        assert!(g.advance as f64 > b.x1);
        // Outer clockwise (negative area in y-up), inner counter-clockwise: net area < outer area.
        let areas: Vec<f64> = {
            let mut v = Vec::new();
            let mut cur = Vec::new();
            for el in g.outline.elements() {
                match el {
                    kurbo::PathEl::MoveTo(p) | kurbo::PathEl::LineTo(p) => cur.push(*p),
                    kurbo::PathEl::ClosePath => v.push(crate::orient::signed_area(&std::mem::take(&mut cur))),
                    _ => {}
                }
            }
            v
        };
        assert_eq!(areas.len(), 2);
        assert!(areas[0] < 0.0 && areas[1] > 0.0 && areas[0].abs() > areas[1], "{areas:?}");
        assert!(g.outline.area().abs() > 0.0);
    }

    #[test]
    fn generated_glyphs_and_order() {
        let cfg = Config::default();
        let mut d = Vec::new();
        let gs = assemble(&cfg, vec![imp("A", Mapping::Codepoint('A'))], &metrics(), &mut d);
        assert_eq!(names(&gs), [".notdef", ".null", "CR", "space", "nbspace", "A"]);
        assert!(gs[..5].iter().all(|g| g.kind == GlyphKind::Generated));
        assert_eq!(gs[5].kind, GlyphKind::Imported);
        assert_eq!(gs[3].codepoints, ['\u{20}']);
        assert_eq!(gs[3].advance, 250);
        assert_eq!(gs[4].codepoints, ['\u{a0}']);
        assert_eq!(gs[4].advance, 250);
        assert_eq!(gs[2].codepoints, ['\r']);
        assert!(gs[1].outline.elements().is_empty() && gs[1].advance == 0);
        assert!(d.iter().any(|x| x.code == "MF040"));
    }

    #[test]
    fn existing_space_and_notdef_are_kept() {
        let cfg = Config::default();
        let mut d = Vec::new();
        let mut sp = imp("space", Mapping::Codepoint(' '));
        sp.advance = 333;
        let gs =
            assemble(&cfg, vec![imp("a", Mapping::Codepoint('a')), sp, imp("x", Mapping::NotDef)], &metrics(), &mut d);
        assert_eq!(gs[0].name, ".notdef");
        assert_eq!(gs[0].kind, GlyphKind::Imported);
        assert_eq!(names(&gs).iter().filter(|n| **n == "space").count(), 1);
        let nb = gs.iter().find(|g| g.name == "nbspace").unwrap();
        assert_eq!(nb.advance, 333, "nbspace follows the existing space");
        assert!(gs.iter().filter(|g| g.kind == GlyphKind::Generated).all(|g| g.name != "space"));
    }

    #[test]
    fn configured_space_width() {
        let mut cfg = Config::default();
        cfg.metrics.space_width = Some(300);
        let gs = assemble(&cfg, vec![], &metrics(), &mut Vec::new());
        assert_eq!(gs.iter().find(|g| g.name == "space").unwrap().advance, 300);
    }

    #[test]
    fn names_are_unique_and_valid() {
        let cfg = Config::default();
        let gs = assemble(
            &cfg,
            vec![
                imp("a", Mapping::Codepoint('a')),
                imp("a", Mapping::Unmapped),
                imp("1bad name!", Mapping::Unmapped),
                imp("space", Mapping::Unmapped),
            ],
            &metrics(),
            &mut Vec::new(),
        );
        let n = names(&gs);
        let set: HashSet<_> = n.iter().collect();
        assert_eq!(set.len(), n.len(), "{n:?}");
        assert!(n.contains(&"a") && n.contains(&"a.1") && n.contains(&"_1bad_name_"), "{n:?}");
        // The imported "space" keeps its name, the generated space is renamed.
        assert!(gs.iter().any(|g| g.name == "space" && g.kind == GlyphKind::Imported));
        for g in &gs {
            assert!(g.name.len() <= 63 && g.name.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_'));
        }
        assert_eq!(sanitize_name(&"x".repeat(100)).len(), 63);
        assert_eq!(sanitize_name(""), "glyph");
    }

    #[test]
    fn ligatures_and_alternates() {
        let cfg = Config::default();
        let mut d = Vec::new();
        let alt = |tag: &str, base: Mapping| Mapping::Alternate { base: Box::new(base), tag: tag.into() };
        let gs = assemble(
            &cfg,
            vec![
                imp("f", Mapping::Codepoint('f')),
                imp("i", Mapping::Codepoint('i')),
                imp("f_i", Mapping::Ligature(vec!['f', 'i'])),
                imp("a.alt", alt("alt", Mapping::Codepoint('a'))),
                imp("f.ss01", alt("ss01", Mapping::Codepoint('f'))),
                imp("f_i.ss02", alt("ss02", Mapping::Ligature(vec!['f', 'i']))),
                imp("f.swash", alt("swash", Mapping::Codepoint('f'))),
            ],
            &metrics(),
            &mut d,
        );
        let g = |n: &str| gs.iter().find(|g| g.name == n).unwrap_or_else(|| panic!("{n}"));
        assert_eq!(g("f_i").ligature.as_deref(), Some(&['f', 'i'][..]));
        assert!(g("f_i").codepoints.is_empty());
        assert_eq!(g("f.ss01").feature.as_deref(), Some("ss01"));
        assert_eq!(g("f.ss01").alternate_of.as_deref(), Some("f"));
        assert_eq!(g("f_i.ss02").alternate_of.as_deref(), Some("f_i"));
        // base `a` is missing: warning, no feature
        assert_eq!(g("a.alt").alternate_of, None);
        assert_eq!(g("a.alt").feature, None);
        assert!(d.iter().any(|x| x.code == "MF044"));
        // unknown tag: info, no feature
        assert_eq!(g("f.swash").feature, None);
        assert!(d.iter().any(|x| x.code == "MF043"));
    }

    #[test]
    fn features_can_be_disabled() {
        let mut cfg = Config::default();
        cfg.features.ligatures = false;
        cfg.features.alternates = false;
        let gs = assemble(
            &cfg,
            vec![
                imp("f", Mapping::Codepoint('f')),
                imp("f_i", Mapping::Ligature(vec!['f', 'i'])),
                imp("f.ss01", Mapping::Alternate { base: Box::new(Mapping::Codepoint('f')), tag: "ss01".into() }),
            ],
            &metrics(),
            &mut Vec::new(),
        );
        assert!(gs.iter().all(|g| g.ligature.is_none() && g.feature.is_none() && g.alternate_of.is_none()));
    }

    #[test]
    fn feature_tags() {
        assert_eq!(feature_for_tag("ss01").as_deref(), Some("ss01"));
        assert_eq!(feature_for_tag("SS20").as_deref(), Some("ss20"));
        assert_eq!(feature_for_tag("ss21"), None);
        assert_eq!(feature_for_tag("ss1"), None);
        assert_eq!(feature_for_tag("alt").as_deref(), Some("salt"));
        assert_eq!(feature_for_tag("sc").as_deref(), Some("smcp"));
        assert_eq!(feature_for_tag("x"), None);
    }

    #[test]
    fn pua_assignment_skips_used_codepoints() {
        let mut cfg = Config::default();
        cfg.input.pua = true;
        let mut d = Vec::new();
        let gs = assemble(
            &cfg,
            vec![
                imp("logo", Mapping::Unmapped),
                imp("e000", Mapping::Codepoint('\u{e000}')),
                imp("badge", Mapping::Unmapped),
                imp("A", Mapping::Codepoint('A')),
            ],
            &metrics(),
            &mut d,
        );
        let cp = |n: &str| gs.iter().find(|g| g.name == n).unwrap().codepoints.clone();
        assert_eq!(cp("logo"), ['\u{e001}']);
        assert_eq!(cp("badge"), ['\u{e002}']);
        assert_eq!(cp("A"), ['A']);
        assert!(d.iter().any(|x| x.code == "MF041"));
        // without the flag nothing is assigned
        cfg.input.pua = false;
        let gs = assemble(&cfg, vec![imp("logo", Mapping::Unmapped)], &metrics(), &mut Vec::new());
        assert!(gs.iter().find(|g| g.name == "logo").unwrap().codepoints.is_empty());
    }
}
