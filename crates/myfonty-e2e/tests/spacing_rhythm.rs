//! Spacing rhythm of synthesized weights (docs/WEIGHTS.md section 4.3).
//!
//! A heavier weight must not squash its glyphs together and a lighter one must not fall apart, for
//! *every kind of font*. For each fixture of `typefixtures` (high-contrast serif, monoline script, stencil,
//! icons, Cyrillic/Greek, digits, heavy and light sans) the whole standard family is forced (no range
//! limit) and every synthesized master is compared with the base, glyph by glyph and side by side:
//!
//! * **floor**: a side bearing never loses more than half of the base's (glyphs never touch), nor does a
//!   glyph with ink end up with a negative bearing it did not have;
//! * **ceiling**: a bearing never grows by more than 3% of the em or 60%;
//! * **rhythm**: the *gap shrink* (base gap minus master gap, the two facing bearings of a glyph next to
//!   itself) divided by the stem change is what real families show: between a little loosening and
//!   0.40 per unit of stem (measured medians 0.1 to 0.25 over 14 system families, docs/WEIGHTS.md);
//! * **advance = ink + bearings** for every glyph, and the `space` advance never changes.
//!
//! No external tool is needed: the import result is inspected directly.

use myfonty_core::{Config, NullSink};
use myfonty_e2e::harness::*;
use myfonty_e2e::typefixtures::{self, FontType};
use myfonty_model::Font;

fn config(p: &Project, ty: FontType) -> Config {
    let d = p.tmp.path().join(format!("svg-{}", ty.name()));
    typefixtures::write(&d, ty);
    let mut cfg = p.config("dist");
    cfg.input.dir = d;
    cfg.names.family = "Rhythm".into();
    cfg.synthesis.auto_weights = true;
    cfg.synthesis.detect_weight = true;
    // force every standard weight so the extremes are exercised, whatever the design can take cleanly
    cfg.synthesis.limit_range = false;
    cfg
}

/// `(lsb, rsb, ink width)` of glyph `i` of a master (or the default master when `m` is `None`).
fn sides(font: &Font, m: Option<usize>, i: usize) -> Option<(f64, f64, f64)> {
    let (outline, advance) = match m {
        None => (&font.glyphs[i].outline, font.glyphs[i].advance),
        Some(k) => {
            let g = &font.variation.as_ref()?.masters[k].glyphs[i];
            (&g.outline, g.advance)
        }
    };
    use myfonty_model::kurbo::Shape;
    if outline.elements().is_empty() {
        return None;
    }
    let b = outline.bounding_box();
    Some((b.x0, f64::from(advance) - b.x1, b.width()))
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    if v.is_empty() { 0.0 } else { v[v.len() / 2] }
}

/// What the checks found for one master.
struct Rhythm {
    stem_change: f64,
    median_shrink: f64,
    glyphs: usize,
}

fn check_master(font: &Font, k: usize, label: &str) -> Rhythm {
    let upem = f64::from(font.metrics.units_per_em);
    let var = font.variation.as_ref().unwrap();
    let mut dink = Vec::new();
    let mut rows = Vec::new();
    for i in 0..font.glyphs.len() {
        let (Some(b), Some(m)) = (sides(font, None, i), sides(font, Some(k), i)) else { continue };
        let name = &font.glyphs[i].name;
        // advance = ink + bearings, by construction
        let adv = f64::from(var.masters[k].glyphs[i].advance);
        assert!((adv - (m.0 + m.2 + m.1)).abs() < 0.51, "{label} {name}: advance {adv} != {:?}", m);
        dink.push(m.2 - b.2);
        rows.push((name.as_str(), b, m));
    }
    let stem_change = median(dink);
    let mut shrink = Vec::new();
    for (name, b, m) in &rows {
        for (sb_b, sb_m, side) in [(b.0, m.0, "left"), (b.1, m.1, "right")] {
            // floor: never lose more than half of a positive bearing (a little rounding slack)
            if sb_b > 0.0 {
                let floor = (0.5 * sb_b).max(0.008 * upem).min(sb_b);
                assert!(
                    sb_m >= floor - 1.01,
                    "{label} `{name}` {side}: bearing {sb_b:.1} -> {sb_m:.1} (floor {floor:.1})"
                );
            }
            // ceiling: a Light stays within a bounded loosening
            let ceiling = sb_b + (0.03 * upem).min(0.6 * sb_b.max(0.02 * upem));
            assert!(
                sb_m <= ceiling + 1.01,
                "{label} `{name}` {side}: bearing {sb_b:.1} -> {sb_m:.1} (ceiling {ceiling:.1})"
            );
        }
        // only glyphs that really moved say anything about the rhythm
        if (m.2 - b.2).abs() > 0.5 * stem_change.abs() && stem_change.abs() > 0.02 * upem {
            shrink.push(((b.0 + b.1) - (m.0 + m.1)) / (m.2 - b.2));
        }
    }
    Rhythm { stem_change, median_shrink: median(shrink), glyphs: rows.len() }
}

#[test]
fn every_synthesized_weight_keeps_a_sane_rhythm_on_every_font_type() {
    let mut checked = 0;
    for ty in FontType::ALL {
        let p = Project::empty();
        let mut cfg = config(&p, ty);
        // what `build` does with `auto_weights`: plan the family, then import it
        let plan = myfonty_import::plan_weights(&cfg, &NullSink).unwrap();
        cfg.style.weight = plan.base_weight;
        cfg.masters = plan.masters.clone();
        cfg.instances = plan.instances.clone();
        let result = myfonty_import::import(&cfg, &NullSink).unwrap_or_else(|e| panic!("{}: {e}", ty.name()));
        let font = result.font;
        let Some(var) = font.variation.as_ref() else {
            eprintln!("{}: no other weight could be made, nothing to check", ty.name());
            continue;
        };
        // the space never changes with the weight
        if let Some(si) = font.glyphs.iter().position(|g| g.codepoints.contains(&' ')) {
            for m in &var.masters {
                assert_eq!(m.glyphs[si].advance, font.glyphs[si].advance, "{}: space advance", ty.name());
            }
        }
        for (k, m) in var.masters.iter().enumerate() {
            if !m.synthetic {
                continue;
            }
            let label = format!("{} {} ({})", ty.name(), m.name, m.location);
            let r = check_master(&font, k, &label);
            eprintln!(
                "{label}: stem change {:+.1}, gap shrink per unit of stem {:+.3}, {} glyphs",
                r.stem_change, r.median_shrink, r.glyphs
            );
            if r.stem_change.abs() > 0.02 * f64::from(font.metrics.units_per_em) && r.glyphs >= 6 {
                // heavier: the gap shrinks, but at most 0.40 per unit of stem; lighter: the mirror image
                assert!(
                    (-0.08..=0.40).contains(&r.median_shrink),
                    "{label}: gap shrink {:.3} per unit of stem is outside what real families do",
                    r.median_shrink
                );
                checked += 1;
            }
        }
    }
    assert!(checked >= 8, "only {checked} masters were substantial enough to judge");
}
