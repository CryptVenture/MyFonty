//! Multi-weight helpers shared by the CSS, specimen and manifest generators (and re-exported by
//! `myfonty-core` for build reports). Everything reads `Font::variation` and the artifact metadata
//! (`Artifact::instance` / `variable` / `weight`); a font without `variation` has no weights.

use myfonty_model::*;
use serde::Serialize;

/// One named weight of a multi-weight family.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WeightSummary {
    pub name: String,
    /// Position on the `wght` axis (rounded to a whole number).
    pub weight: u16,
    /// True when synthesized outlines contribute: a master made from the base instead of drawn, or
    /// an interpolated instance that sits next to such a master. The base and drawn masters are
    /// never synthetic.
    pub synthetic: bool,
}

fn round_weight(w: f32) -> u16 {
    w.round().clamp(0.0, f32::from(u16::MAX)) as u16
}

/// The weights of `font` sorted by weight (empty for a single-style font): every master, the base
/// and every `[[instances]]` entry.
pub fn weight_summaries(font: &Font) -> Vec<WeightSummary> {
    let Some(v) = &font.variation else { return Vec::new() };
    // (location, synthetic) of the drawn-or-synthesized masters including the default master.
    let default = v.axes.first().map_or(f32::from(font.style.weight), |a| a.default);
    let mut points: Vec<(f32, bool)> = v.masters.iter().map(|m| (m.location, m.synthetic)).collect();
    points.push((default, false));
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    let synthetic_at = |w: f32| -> bool {
        if let Some(p) = points.iter().find(|p| (p.0 - w).abs() < 0.5) {
            return p.1;
        }
        let lower = points.iter().rfind(|p| p.0 < w);
        let upper = points.iter().find(|p| p.0 > w);
        lower.is_some_and(|p| p.1) || upper.is_some_and(|p| p.1)
    };
    let mut out: Vec<WeightSummary> = v
        .instances
        .iter()
        .map(|i| WeightSummary {
            name: i.name.clone(),
            weight: round_weight(i.weight),
            synthetic: synthetic_at(i.weight),
        })
        .collect();
    out.sort_by_key(|w| w.weight);
    out
}

/// `(min, max)` of the weight axis, when the font has one.
pub fn weight_range(font: &Font) -> Option<(f32, f32)> {
    font.variation.as_ref()?.axes.iter().find(|a| a.tag == "wght").map(|a| (a.min, a.max))
}

/// A whole number prints without a fraction (`400`), anything else keeps it (`350.5`).
pub(crate) fn fmt_weight(w: f32) -> String {
    if (w - w.round()).abs() < 1e-4 { format!("{}", w.round() as i64) } else { format!("{w}") }
}

/// Artifacts of a multi-weight build, grouped for the generators.
pub(crate) struct Groups<'a> {
    /// Font files of the variable font (any format).
    pub variable: Vec<&'a Artifact>,
    /// Static instances in weight order: `(name, weight, files)`.
    pub instances: Vec<(&'a str, u16, Vec<&'a Artifact>)>,
}

impl<'a> Groups<'a> {
    pub fn of(artifacts: &'a [Artifact]) -> Self {
        let variable: Vec<&Artifact> = artifacts.iter().filter(|a| a.variable && a.format.is_some()).collect();
        let mut instances: Vec<(&str, u16, Vec<&Artifact>)> = Vec::new();
        for a in artifacts.iter().filter(|a| a.format.is_some() && !a.variable) {
            let Some(name) = a.instance.as_deref() else { continue };
            let weight = a.weight.unwrap_or(400);
            match instances.iter_mut().find(|(n, w, _)| *n == name && *w == weight) {
                Some(g) => g.2.push(a),
                None => instances.push((name, weight, vec![a])),
            }
        }
        instances.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(b.0)));
        Groups { variable, instances }
    }

    /// True for an ordinary single-style build.
    pub fn is_plain(&self) -> bool {
        self.variable.is_empty() && self.instances.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testfont::{self, weighted_font};

    #[test]
    fn summaries_sorted_with_synthetic_flags() {
        let w = weight_summaries(&weighted_font());
        let v: Vec<_> = w.iter().map(|w| (w.name.as_str(), w.weight, w.synthetic)).collect();
        // Medium sits between the base (drawn) and Bold (drawn): not synthetic.
        assert_eq!(v, [("Light", 300, true), ("Regular", 400, false), ("Medium", 500, false), ("Bold", 700, false)]);
        assert!(weight_summaries(&testfont::font()).is_empty());
        assert_eq!(weight_range(&weighted_font()), Some((300.0, 700.0)));
    }

    #[test]
    fn interpolated_instance_next_to_a_synthetic_master_is_synthetic() {
        let mut f = weighted_font();
        f.variation.as_mut().unwrap().instances.push(Instance { name: "SemiLight".into(), weight: 350.0 });
        let w = weight_summaries(&f);
        assert!(w.iter().find(|w| w.name == "SemiLight").unwrap().synthetic);
    }

    #[test]
    fn weight_formatting() {
        assert_eq!(fmt_weight(400.0), "400");
        assert_eq!(fmt_weight(350.5), "350.5");
    }

    #[test]
    fn groups_collect_instances_by_weight() {
        let mk = |n: &str, w: u16, f: Format| Artifact {
            file_name: format!("{n}.{}", f.extension()),
            format: Some(f),
            instance: Some(n.into()),
            weight: Some(w),
            ..Default::default()
        };
        let arts = [
            mk("Bold", 700, Format::Ttf),
            mk("Light", 300, Format::Ttf),
            mk("Light", 300, Format::Woff2),
            Artifact {
                file_name: "VF.woff2".into(),
                format: Some(Format::Woff2),
                variable: true,
                ..Default::default()
            },
            Artifact { file_name: "a.css".into(), ..Default::default() },
        ];
        let g = Groups::of(&arts);
        assert_eq!(g.variable.len(), 1);
        assert_eq!(
            g.instances.iter().map(|i| (i.0, i.1, i.2.len())).collect::<Vec<_>>(),
            [("Light", 300, 2), ("Bold", 700, 1)]
        );
        assert!(!g.is_plain() && Groups::of(&arts[4..]).is_plain());
    }
}
