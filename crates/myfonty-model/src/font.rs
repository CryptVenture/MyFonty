//! The in-memory font that every writer consumes.
//! Coordinates: font units, y-up, baseline at y = 0. Glyph 0 is always `.notdef`.

use std::path::PathBuf;

use kurbo::{BezPath, Rect, Shape};

use crate::{FontNames, StyleConfig};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlyphKind {
    /// Loaded from an SVG file.
    Imported,
    /// Synthesised by MyFonty (`.notdef`, `.null`, `CR`, `space`, `nbspace`).
    Generated,
}

#[derive(Debug, Clone)]
pub struct Glyph {
    /// PostScript glyph name: unique, <= 63 chars, `[A-Za-z0-9._]`, no leading digit.
    pub name: String,
    /// Unicode mappings (usually 0 or 1; aliases allowed). Sorted, deduplicated.
    pub codepoints: Vec<char>,
    /// `Some(components)` for a ligature glyph (`f_i`), used for GSUB `liga`.
    pub ligature: Option<Vec<char>>,
    /// Stylistic feature tag for alternates: `"ss01"`, `"salt"`, `"smcp"`...
    pub feature: Option<String>,
    /// For alternates: the base glyph name being substituted.
    pub alternate_of: Option<String>,
    /// Lines, quadratics and cubics are all allowed; sfnt writers convert as needed.
    pub outline: BezPath,
    /// Horizontal advance in font units.
    pub advance: u16,
    pub kind: GlyphKind,
    pub source: Option<PathBuf>,
}

impl Glyph {
    /// Control-box bounds of the outline (`None` for empty glyphs such as space).
    pub fn bounds(&self) -> Option<Rect> {
        if self.outline.elements().is_empty() { None } else { Some(self.outline.bounding_box()) }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FontMetrics {
    pub units_per_em: u16,
    pub ascent: i16,
    pub descent: i16,
    pub line_gap: i16,
    pub cap_height: i16,
    pub x_height: i16,
    pub underline_position: i16,
    pub underline_thickness: i16,
}

#[derive(Debug, Clone)]
pub struct Font {
    pub names: FontNames,
    pub style: StyleConfig,
    pub metrics: FontMetrics,
    /// Glyph order = glyph ids. Index 0 is `.notdef`.
    pub glyphs: Vec<Glyph>,
    /// Unix seconds, already resolved (never "now" inside writers => reproducible).
    pub timestamp: i64,
    /// Horizontal pair kerning, by glyph name, already merged with manual overrides. Writers turn
    /// this into GPOS `kern` (class-compressed) / SVG `<hkern>`; empty = no kerning.
    pub kerning: Vec<KernPair>,
    /// `Some` for a multi-master family: `glyphs` / `kerning` above are the default master and
    /// `variation` carries the others. `None` = an ordinary static font.
    pub variation: Option<Variation>,
}

/// Variable-font data. Every master's glyph list is index-aligned with `Font::glyphs`, and every
/// master glyph has the same contours, segments and point counts as the default master's glyph
/// (the importer guarantees this or refuses the master), so masters interpolate point by point.
#[derive(Debug, Clone, PartialEq)]
pub struct Variation {
    /// Axes; currently exactly one: `wght`.
    pub axes: Vec<Axis>,
    /// Non-default masters, sorted by `location`. The default master is `Font::glyphs`.
    pub masters: Vec<Master>,
    /// Named instances (every master incl. the default, plus `[[instances]]`), sorted by weight.
    pub instances: Vec<Instance>,
    /// The font is one half of an upright / italic pair: the STAT table gets an `ital` axis (value 0
    /// "Roman" linked to 1 in the upright font, value 1 "Italic" in the italic one).
    pub stat_ital: bool,
    /// How the axis position maps to the master positions and which font-level metrics vary with
    /// the weight (`avar`, `MVAR`). Empty = linear interpolation, constant metrics.
    pub tuning: WeightTuning,
}

/// Weight-dependent behaviour of a multi-master font beyond the masters themselves. The importer
/// fills it once; the variable-font writer (`avar`, `MVAR`) and the static instances
/// (`instance_font`) both read it, so a variable font at weight `w` and the static instance at `w`
/// agree.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WeightTuning {
    /// `(user weight, design weight)` pairs, both ascending: the user weight `u` is interpolated
    /// as if it were the weight `d` between the masters (a piecewise-linear `avar` segment map).
    /// Every master location maps to itself. Empty = identity (linear in the user weight).
    pub weight_map: Vec<(f32, f32)>,
    /// `(master location, factor)`: the thickness of the underline and strikeout relative to the
    /// default master's (1.0 = the same). The default master's entry is implicit (1.0). Empty = the
    /// same thickness in every weight.
    pub line_scale: Vec<(f32, f32)>,
}

impl WeightTuning {
    /// The design weight a user weight is interpolated at (identity beyond the mapped range).
    pub fn design_weight(&self, user: f32) -> f32 {
        let m = &self.weight_map;
        if m.len() < 2 || !user.is_finite() {
            return user;
        }
        if user <= m[0].0 {
            return m[0].1 + (user - m[0].0);
        }
        for w in m.windows(2) {
            let ((u0, d0), (u1, d1)) = (w[0], w[1]);
            if user <= u1 {
                return if u1 > u0 { d0 + (d1 - d0) * (user - u0) / (u1 - u0) } else { d1 };
            }
        }
        let (u, d) = m[m.len() - 1];
        d + (user - u)
    }

    /// The `avar` segment map in `F2Dot14` raw bits for the axis `lo / default / hi`:
    /// `(normalised user coordinate, normalised design coordinate)`, strictly ascending in the first and
    /// not decreasing in the second, always containing -1, 0 and 1. Empty when the map is the identity.
    /// The variable-font writer stores exactly these points and [`WeightTuning::design_t`] reads them
    /// back, so a static instance lands where an engine puts the variable font.
    pub fn avar_points(&self, lo: f32, default: f32, hi: f32) -> Vec<(i16, i16)> {
        if self.weight_map.len() < 2 {
            return Vec::new();
        }
        let mut pairs: Vec<(i16, i16)> = vec![(-16384, -16384), (0, 0), (16384, 16384)];
        for &(u, d) in &self.weight_map {
            let (from, to) = (f2dot14_bits(normalize(u, lo, default, hi)), f2dot14_bits(normalize(d, lo, default, hi)));
            if !(-16384..=16384).contains(&from) || !(-16384..=16384).contains(&to) {
                continue;
            }
            if !pairs.iter().any(|p| p.0 == from) {
                pairs.push((from, to));
            }
        }
        pairs.sort_unstable();
        // The map must not run backwards; a point that would is dropped.
        let mut kept: Vec<(i16, i16)> = Vec::with_capacity(pairs.len());
        for p in pairs {
            match kept.last() {
                Some(last) if p.1 < last.1 => {}
                _ => kept.push(p),
            }
        }
        if kept.iter().all(|(f, t)| f == t) { Vec::new() } else { kept }
    }

    /// Where between the masters at `a` and `b` (both ordered and on the axis `lo / default / hi`) an
    /// engine puts the variable font at the user weight `user`: the normalised coordinate snapped to
    /// the `F2Dot14` grid, run through `avar`, snapped again, as a share of the way from `a` to `b`.
    /// Static instances use this so their outlines, advances and kerning are what the variable font
    /// gives at that weight (a plain linear share when there is no weight map).
    pub fn design_t(&self, user: f32, a: f32, b: f32, lo: f32, default: f32, hi: f32) -> f64 {
        let q = |v: f64| f64::from(f2dot14_bits(v)) / 16384.0;
        let x0 = q(normalize(user, lo, default, hi));
        let pts = self.avar_points(lo, default, hi);
        let x = if pts.len() < 2 {
            x0
        } else {
            let p: Vec<(f64, f64)> =
                pts.iter().map(|(f, t)| (f64::from(*f) / 16384.0, f64::from(*t) / 16384.0)).collect();
            let seg = p.windows(2).find(|w| x0 <= w[1].0).unwrap_or(&p[p.len() - 2..]);
            let (f0, t0, f1, t1) = (seg[0].0, seg[0].1, seg[1].0, seg[1].1);
            q(if f1 > f0 { t0 + (t1 - t0) * (x0 - f0) / (f1 - f0) } else { t1 })
        };
        let (na, nb) = (q(normalize(a, lo, default, hi)), q(normalize(b, lo, default, hi)));
        if nb > na { ((x - na) / (nb - na)).clamp(0.0, 1.0) } else { 0.0 }
    }

    /// Underline `(position, thickness)` of the master at `location`, given the default master's
    /// values: the thickness scales by the master's factor, the position moves by half the change so
    /// the top edge stays. Unset values (zero, the writer substitutes its own) stay as they are;
    /// the thickness is never below 1 unit.
    pub fn underline_at(
        &self,
        location: f32,
        default_loc: f32,
        default_position: i16,
        default_thickness: i16,
    ) -> (i16, i16) {
        if default_thickness <= 0 {
            return (default_position, default_thickness);
        }
        let f = if location == default_loc {
            1.0
        } else {
            self.line_scale.iter().find(|(l, _)| *l == location).map_or(1.0, |(_, f)| *f)
        };
        let t0 = f32::from(default_thickness);
        let t = (t0 * f).round().clamp(1.0, f32::from(i16::MAX));
        if default_position == 0 {
            return (0, t as i16);
        }
        let pos = f32::from(default_position) - ((t - t0) / 2.0).round();
        (pos.clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16, t as i16)
    }
}

/// Axis coordinate -> -1..=1 (default 0, minimum -1, maximum 1), as `fvar` normalises.
fn normalize(v: f32, lo: f32, default: f32, hi: f32) -> f64 {
    let (v, lo, d, hi) = (f64::from(v), f64::from(lo), f64::from(default), f64::from(hi));
    if v < d {
        if d > lo { ((v - d) / (d - lo)).max(-1.0) } else { 0.0 }
    } else if v > d {
        if hi > d { ((v - d) / (hi - d)).min(1.0) } else { 0.0 }
    } else {
        0.0
    }
}

fn f2dot14_bits(v: f64) -> i16 {
    (v.clamp(-2.0, 1.999_938) * 16384.0).round() as i16
}

#[derive(Debug, Clone, PartialEq)]
pub struct Axis {
    /// Four-character tag: `"wght"`.
    pub tag: String,
    pub name: String,
    pub min: f32,
    pub default: f32,
    pub max: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Master {
    pub name: String,
    /// Axis value (the weight).
    pub location: f32,
    /// Index-aligned with `Font::glyphs`.
    pub glyphs: Vec<MasterGlyph>,
    /// Kerning of this master (same glyph-name pairs as `Font::kerning`; pairs missing here are 0).
    pub kerning: Vec<KernPair>,
    /// True when synthesized from the base rather than drawn.
    pub synthetic: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MasterGlyph {
    pub outline: BezPath,
    pub advance: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Instance {
    pub name: String,
    pub weight: f32,
}

/// One kerning pair: `value` font units added to the left glyph's advance (negative = tighter).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KernPair {
    pub left: String,
    pub right: String,
    pub value: i16,
}

/// Style name of the italic companion of `style`: `Regular` -> `Italic`, `Bold` -> `Bold Italic`,
/// `Light` -> `Light Italic`. A name that already says italic or oblique is kept.
pub fn italic_style_name(style: &str) -> String {
    let style = style.trim();
    let lower = style.to_ascii_lowercase();
    if lower.split_whitespace().any(|t| t == "italic" || t == "oblique") {
        return style.to_string();
    }
    if style.is_empty() || ["regular", "normal", "roman", "book"].contains(&lower.as_str()) {
        "Italic".to_string()
    } else {
        format!("{style} Italic")
    }
}

impl Font {
    pub fn glyph_by_name(&self, name: &str) -> Option<(u16, &Glyph)> {
        self.glyphs.iter().enumerate().find(|(_, g)| g.name == name).map(|(i, g)| (i as u16, g))
    }

    /// All `(codepoint, glyph id)` pairs sorted by codepoint.
    pub fn cmap(&self) -> Vec<(char, u16)> {
        let mut v: Vec<_> = self
            .glyphs
            .iter()
            .enumerate()
            .flat_map(|(i, g)| g.codepoints.iter().map(move |c| (*c, i as u16)))
            .collect();
        v.sort();
        v.dedup_by_key(|(c, _)| *c);
        v
    }

    /// Resolved style name, e.g. "Regular", "Bold Italic".
    pub fn subfamily(&self) -> String {
        if !self.names.subfamily.is_empty() {
            return self.names.subfamily.clone();
        }
        match (self.style.weight >= 600, self.style.italic) {
            (false, false) => "Regular",
            (true, false) => "Bold",
            (false, true) => "Italic",
            (true, true) => "Bold Italic",
        }
        .to_string()
    }

    /// Output file basename (sanitised `<family>-<subfamily>`), overridden by `OutputConfig::basename`.
    pub fn file_basename(&self, override_name: Option<&str>) -> String {
        let raw = match override_name {
            Some(n) if !n.is_empty() => n.to_string(),
            _ => format!("{}-{}", self.names.family, self.subfamily()),
        };
        raw.chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '_' })
            .collect()
    }
}

#[cfg(test)]
mod italic_name_tests {
    use super::italic_style_name;

    #[test]
    fn italic_styles_are_named_like_every_family_does() {
        for (style, want) in [
            ("Regular", "Italic"),
            ("", "Italic"),
            ("Normal", "Italic"),
            ("Roman", "Italic"),
            ("Book", "Italic"),
            ("Bold", "Bold Italic"),
            ("Light", "Light Italic"),
            ("Extra Bold", "Extra Bold Italic"),
            ("  Medium ", "Medium Italic"),
            ("Italic", "Italic"),
            ("Bold Italic", "Bold Italic"),
            ("Light Oblique", "Light Oblique"),
        ] {
            assert_eq!(italic_style_name(style), want, "{style:?}");
        }
    }
}
