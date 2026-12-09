//! Multi-weight families: configuration checks, project-file path handling and the folder scan of
//! the weight folders. See docs/WEIGHTS.md (design) and docs/CONFIG.md (`[[masters]]`).

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use myfonty_import::WeightPlan;
use myfonty_import::weightcal::{Confidence, MeasureMethod};
use myfonty_model::{Config, Diagnostic, Error, Format, InstanceConfig, MasterConfig, ProgressSink, Result};

use crate::suppress;
use serde::Serialize;

pub use myfonty_web::{WeightSummary, weight_range, weight_summaries};

/// Accepted `synthesis.strength` range.
pub const SYNTH_STRENGTH_RANGE: std::ops::RangeInclusive<f32> = 0.1..=4.0;
/// Accepted `synthesis.miter_limit` range.
pub const SYNTH_MITER_RANGE: std::ops::RangeInclusive<f32> = 1.0..=20.0;
/// Accepted weights (CSS / OS/2 `usWeightClass`).
pub const WEIGHT_RANGE: std::ops::RangeInclusive<u16> = 1..=1000;
/// Longest accepted master / instance name.
const MAX_NAME_LEN: usize = 64;

/// Style name as it appears in file names: whitespace dropped, anything but `[A-Za-z0-9._-]` becomes `_`.
fn file_part(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '_' })
        .collect()
}

fn check_style_name(what: &str, name: &str) -> Result<()> {
    let bad = name.contains(['/', '\\']) || name.contains("..") || name.chars().any(char::is_control);
    if name.trim().is_empty() {
        return Err(Error::Config(format!("{what}: `name` must not be empty")));
    }
    if bad {
        return Err(Error::Config(format!(
            "{what}: name `{}` must be a plain style name: no path separators, `..` or control characters",
            name.escape_debug()
        )));
    }
    if name.chars().count() > MAX_NAME_LEN {
        return Err(Error::Config(format!("{what}: name is longer than {MAX_NAME_LEN} characters")));
    }
    if !name.chars().any(|c| c.is_ascii_alphanumeric()) {
        return Err(Error::Config(format!("{what}: name `{name}` needs at least one letter or digit")));
    }
    Ok(())
}

fn check_weight(what: &str, w: u16) -> Result<()> {
    if WEIGHT_RANGE.contains(&w) {
        Ok(())
    } else {
        Err(Error::Config(format!("{what}: weight must be between 1 and 1000 (got {w})")))
    }
}

/// Check `[[masters]]`, `[[instances]]`, `[variable]` and `[synthesis]`. A config without masters and
/// instances only has its (always valid by default) synthesis values checked.
///
/// Rules: weights are 1..=1000 and unique across the base (`style.weight`) and the masters; names are
/// non-empty, plain and unique (also as file names, ignoring case); instances lie inside the
/// weight range of the masters and never repeat a master weight (that style already exists); masters
/// need at least one of `variable.enabled` / `variable.static_instances`; a master has either a `dir`
/// or a synthesis `grow`, not both.
pub fn validate_weights(cfg: &Config) -> Result<()> {
    let s = &cfg.synthesis;
    if !(s.strength.is_finite() && SYNTH_STRENGTH_RANGE.contains(&s.strength)) {
        return Err(Error::Config(format!(
            "synthesis.strength must be between {} and {} (got {})",
            SYNTH_STRENGTH_RANGE.start(),
            SYNTH_STRENGTH_RANGE.end(),
            s.strength
        )));
    }
    if let Some(c) = s.contrast
        && !(c.is_finite() && (0.0..=1.0).contains(&c))
    {
        return Err(Error::Config(format!("synthesis.contrast must be between 0 and 1 (got {c})")));
    }
    if !(s.miter_limit.is_finite() && SYNTH_MITER_RANGE.contains(&s.miter_limit)) {
        return Err(Error::Config(format!(
            "synthesis.miter_limit must be between {} and {} (got {})",
            SYNTH_MITER_RANGE.start(),
            SYNTH_MITER_RANGE.end(),
            s.miter_limit
        )));
    }
    if cfg.masters.is_empty() {
        if let Some(i) = cfg.instances.first() {
            return Err(Error::Config(format!(
                "instances[0] `{}`: [[instances]] need at least one [[masters]] entry to interpolate between",
                i.name
            )));
        }
        return Ok(());
    }

    check_weight("style.weight (the base master)", cfg.style.weight)?;
    let mut weights: Vec<(u16, String)> = vec![(cfg.style.weight, "the base master".into())];
    let mut names: BTreeSet<String> = BTreeSet::from([file_part(&base_style_name(cfg)).to_lowercase()]);
    for (i, m) in cfg.masters.iter().enumerate() {
        let what = format!("masters[{i}]");
        check_style_name(&what, &m.name)?;
        check_weight(&what, m.weight)?;
        if let Some((_, other)) = weights.iter().find(|(w, _)| *w == m.weight) {
            return Err(Error::Config(format!(
                "{what} `{}`: weight {} is already used by {other}; every master needs its own weight",
                m.name, m.weight
            )));
        }
        weights.push((m.weight, format!("master `{}`", m.name)));
        if !names.insert(file_part(&m.name).to_lowercase()) {
            return Err(Error::Config(format!("{what}: another master or instance is already called `{}`", m.name)));
        }
        if m.dir.as_ref().is_some_and(|d| d.as_os_str().is_empty()) {
            return Err(Error::Config(format!("{what} `{}`: `dir` must not be empty (omit it to synthesize)", m.name)));
        }
        if let Some(g) = m.grow {
            if m.dir.is_some() {
                return Err(Error::Config(format!(
                    "{what} `{}`: `grow` only applies to synthesized masters (it has a `dir`)",
                    m.name
                )));
            }
            let limit = f32::from(cfg.metrics.units_per_em);
            if !(g.is_finite() && g.abs() <= limit) {
                return Err(Error::Config(format!("{what} `{}`: `grow` must be a number within +-{limit}", m.name)));
            }
        }
    }
    // The same folder twice (or the base folder reused) would make two weights identical.
    let mut dirs: Vec<(&Path, String)> = vec![(cfg.input.dir.as_path(), "input.dir".into())];
    for m in &cfg.masters {
        if let Some(d) = &m.dir {
            if let Some((_, other)) = dirs.iter().find(|(p, _)| same_folder(p, d)) {
                return Err(Error::Config(format!(
                    "master `{}`: folder `{}` is already used by {other}; each weight needs its own folder",
                    m.name,
                    d.display()
                )));
            }
            dirs.push((d, format!("master `{}`", m.name)));
        }
    }

    let lo = weights.iter().map(|w| w.0).min().unwrap_or(0);
    let hi = weights.iter().map(|w| w.0).max().unwrap_or(0);
    let mut inst_weights: BTreeSet<u16> = BTreeSet::new();
    for (i, inst) in cfg.instances.iter().enumerate() {
        let what = format!("instances[{i}]");
        check_style_name(&what, &inst.name)?;
        check_weight(&what, inst.weight)?;
        if let Some((_, other)) = weights.iter().find(|(w, _)| *w == inst.weight) {
            return Err(Error::Config(format!(
                "{what} `{}`: weight {} duplicates {other}, which already is a style of the family; remove this \
                 instance or pick another weight",
                inst.name, inst.weight
            )));
        }
        if !(lo..=hi).contains(&inst.weight) {
            return Err(Error::Config(format!(
                "{what} `{}`: weight {} lies outside the masters' range {lo}..{hi}; add a master there first",
                inst.name, inst.weight
            )));
        }
        if !inst_weights.insert(inst.weight) {
            return Err(Error::Config(format!(
                "{what} `{}`: another instance already has weight {}",
                inst.name, inst.weight
            )));
        }
        if !names.insert(file_part(&inst.name).to_lowercase()) {
            return Err(Error::Config(format!("{what}: another master or instance is already called `{}`", inst.name)));
        }
    }
    if !cfg.variable.enabled && !cfg.variable.static_instances {
        return Err(Error::Config(
            "variable.enabled and variable.static_instances are both off: nothing would be built for the masters. \
             Turn one on"
                .into(),
        ));
    }
    if cfg.variable.enabled && !cfg.variable.static_instances {
        let ttf_based = [Format::Ttf, Format::Woff, Format::Woff2].iter().any(|f| cfg.output.formats.contains(f));
        if !ttf_based {
            return Err(Error::Config(
                "the variable font is written as ttf, woff or woff2: select one of them in `output.formats`, or turn \
                 `variable.static_instances` on"
                    .into(),
            ));
        }
    }
    Ok(())
}

/// Same real folder (symlinks and case-insensitive disks included when both exist), else same path text.
fn same_folder(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => crate::tidy_path(a) == crate::tidy_path(b),
    }
}

/// Every folder a build reads glyphs from: `input.dir` and each master folder.
pub(crate) fn glyph_dirs(cfg: &Config) -> Vec<&Path> {
    std::iter::once(cfg.input.dir.as_path()).chain(cfg.masters.iter().filter_map(|m| m.dir.as_deref())).collect()
}

/// The weight folders of the project, as the file table of a front end wants them.
#[derive(Debug, Clone, Serialize)]
pub struct MasterScan {
    pub name: String,
    pub weight: u16,
    /// True for the base master (`input.dir`).
    pub base: bool,
    /// `None` for synthesized weights.
    pub dir: Option<PathBuf>,
    pub synthetic: bool,
    /// Number of SVG files found in the folder.
    pub files: usize,
    /// File stems the base folder has and this folder lacks (the glyph is held flat / repaired from
    /// the base when building). Empty for the base and for synthesized weights.
    pub missing: Vec<String>,
    /// File stems this folder has that the base lacks (ignored when building).
    pub extra: Vec<String>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Name of the base master: `names.subfamily`, else the standard name of `style.weight` (the same
/// rule the importer uses, so validation and building agree).
fn base_style_name(cfg: &Config) -> String {
    let given = cfg.names.subfamily.trim();
    if given.is_empty() { myfonty_import::weight_name(cfg.style.weight).to_string() } else { given.to_string() }
}

/// The configuration a build, preview or scan works from.
pub(crate) struct Resolved<'a> {
    pub cfg: Cow<'a, Config>,
    /// Diagnostics of the automatic family (`MF078`, `MF079`); empty without `auto_weights`.
    pub diagnostics: Vec<Diagnostic>,
}

/// With `synthesis.auto_weights` and no `[[masters]]`, plan the family (measure the base, keep the
/// weights the design can reach, see [`plan_weights`]) and fill it in; explicit weights are never
/// replaced. Otherwise the configuration is returned unchanged.
pub(crate) fn resolve_auto_weights<'a>(cfg: &'a Config, sink: &dyn ProgressSink) -> Result<Resolved<'a>> {
    if !cfg.synthesis.auto_weights || !cfg.masters.is_empty() {
        return Ok(Resolved { cfg: Cow::Borrowed(cfg), diagnostics: Vec::new() });
    }
    let plan = myfonty_import::plan_weights(cfg, sink)?;
    let c = apply_plan(cfg, &plan);
    Ok(Resolved { cfg: Cow::Owned(c), diagnostics: plan.diagnostics })
}

/// The configuration with the plan's base weight, masters and instances filled in.
pub(crate) fn apply_plan(cfg: &Config, plan: &WeightPlan) -> Config {
    let mut c = cfg.clone();
    if plan.base_weight != c.style.weight {
        // A style name derived from the declared weight must follow the base to its real weight.
        if c.names.subfamily.trim().eq_ignore_ascii_case(myfonty_import::weight_name(c.style.weight)) {
            c.names.subfamily.clear();
        }
        c.style.weight = plan.base_weight;
    }
    c.masters = plan.masters.clone();
    if c.instances.is_empty() {
        c.instances = plan.instances.clone();
    }
    c
}

/// What the desktop app and the CLI show about the automatic family: the measurement of the base,
/// the weight it looks like, the weights that will be made and the ones that cannot be (with the
/// reason). Computed by the importer, so a front end never re-implements the rules.
#[derive(Debug, Clone, Serialize)]
pub struct WeightPlanReport {
    /// `"letters"`, `"strokes"` or `"unknown"`: how the stem was measured.
    pub method: String,
    /// `"high"`, `"medium"`, `"low"` or `"none"`.
    pub confidence: String,
    /// Vertical stem in font units.
    pub stem: f64,
    /// Stem as a percentage of the reference height (cap height for letter probes).
    pub stem_percent: f64,
    /// `"cap height"`, `"letter height"` or `"em"`.
    pub reference: String,
    pub reference_height: f64,
    /// The weight a text face with this stem would have (continuous), letter probes only.
    pub implied_weight: Option<f64>,
    /// The nearest standard weight (100..900) and its name.
    pub detected_weight: Option<u16>,
    pub detected_name: Option<String>,
    pub declared_weight: u16,
    pub declared_name: String,
    /// True when the declared weight is 150 or more away from the measured one.
    pub disagrees: bool,
    /// The weight the base is built as (the detected one with `synthesis.detect_weight` when it disagrees).
    pub base_weight: u16,
    pub base_name: String,
    pub masters: Vec<MasterConfig>,
    pub instances: Vec<InstanceConfig>,
    pub dropped: Vec<DroppedWeightReport>,
    /// Growth per side (font units) the design takes before counters close / strokes break.
    pub reach_thicken: Option<f64>,
    pub reach_thin: Option<f64>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DroppedWeightReport {
    pub weight: u16,
    pub name: String,
    pub reason: String,
}

/// Plan the automatic weights of a project without building it (imports the base folder once).
/// The desktop app calls this for the Weights section; `auto_weights` need not be on.
pub fn plan_weights(cfg: &Config, sink: &dyn ProgressSink) -> Result<WeightPlanReport> {
    crate::validate_ignore(cfg)?;
    let mut c = cfg.clone();
    c.masters.clear();
    let plan = myfonty_import::plan_weights(&c, sink)?;
    let m = &plan.measure;
    let method = match m.method {
        MeasureMethod::Letters => "letters",
        MeasureMethod::Strokes => "strokes",
        MeasureMethod::Unknown => "unknown",
    };
    let confidence = match m.confidence {
        Confidence::High => "high",
        Confidence::Medium => "medium",
        Confidence::Low => "low",
        Confidence::None => "none",
    };
    let disagrees = m
        .implied_weight
        .is_some_and(|w| (w - f64::from(plan.declared_weight)).abs() >= myfonty_import::DETECT_THRESHOLD);
    let reference = match m.method {
        MeasureMethod::Strokes => "em",
        _ if m.reference_is_cap => "cap height",
        _ => "letter height",
    };
    Ok(WeightPlanReport {
        method: method.into(),
        confidence: confidence.into(),
        stem: m.stem,
        stem_percent: 100.0 * m.ratio,
        reference: reference.into(),
        reference_height: m.reference,
        implied_weight: m.implied_weight,
        detected_weight: plan.detected_weight,
        detected_name: plan.detected_weight.map(|w| myfonty_import::weight_name(w).to_string()),
        declared_weight: plan.declared_weight,
        declared_name: myfonty_import::weight_name(plan.declared_weight).to_string(),
        disagrees,
        base_weight: plan.base_weight,
        base_name: myfonty_import::weight_name(plan.base_weight).to_string(),
        masters: plan.masters,
        instances: plan.instances,
        dropped: plan
            .dropped
            .into_iter()
            .map(|d| DroppedWeightReport { weight: d.weight, name: d.name, reason: d.reason })
            .collect(),
        reach_thicken: plan.reach.map(|r| r.max_thicken),
        reach_thin: plan.reach.map(|r| r.max_thin),
        diagnostics: suppress(cfg, plan.diagnostics),
    })
}

/// The weights `standard_weight_family` offers: Light to Black.
const STANDARD_WEIGHTS: [u16; 7] = [300, 400, 500, 600, 700, 800, 900];

/// A ready-made family around the base weight: every standard weight from Light (300) to Black (900)
/// except the base itself. The lightest and heaviest of the family (base included) become synthesized
/// masters, the weights between them become instances, so the variable font covers the whole range.
/// Weights whose standard name is already the base's name are left out (a name must be unique).
/// The result is meant to replace `masters` / `instances`; the caller keeps `style.weight` as it is.
pub fn standard_weight_family(cfg: &Config) -> (Vec<MasterConfig>, Vec<InstanceConfig>) {
    let base = cfg.style.weight;
    let base_name = file_part(&base_style_name(cfg)).to_lowercase();
    let weights: Vec<u16> = STANDARD_WEIGHTS.iter().copied().filter(|w| *w != base).collect();
    let (lo, hi) = (
        weights.iter().copied().min().unwrap_or(base).min(base),
        weights.iter().copied().max().unwrap_or(base).max(base),
    );
    let (mut masters, mut instances) = (Vec::new(), Vec::new());
    for w in weights {
        let name = myfonty_import::weight_name(w).to_string();
        if file_part(&name).to_lowercase() == base_name {
            continue;
        }
        if w == lo || w == hi {
            masters.push(MasterConfig { name, weight: w, dir: None, grow: None });
        } else {
            instances.push(InstanceConfig { name, weight: w });
        }
    }
    (masters, instances)
}

/// Scan the base folder and every master folder and compare their file stems. Cheap (no geometry);
/// empty when the project has no masters. Folder problems are reported per master as diagnostics.
pub fn scan_weights(cfg: &Config) -> Result<Vec<MasterScan>> {
    let resolved = resolve_auto_weights(cfg, &myfonty_model::NullSink)?;
    let cfg = &*resolved.cfg;
    crate::validate_ignore(cfg)?;
    if cfg.masters.is_empty() {
        return Ok(Vec::new());
    }
    let stems_of = |dir: &Path| -> Result<(Vec<String>, Vec<Diagnostic>)> {
        let mut c = cfg.clone();
        c.input.dir = dir.to_path_buf();
        let r = myfonty_import::scan(&c)?;
        let stems = r.entries.iter().map(|e| e.stem.clone()).collect();
        Ok((stems, r.diagnostics))
    };
    let (base_stems, base_diags) = stems_of(&cfg.input.dir)?;
    let base_set: BTreeSet<&String> = base_stems.iter().collect();
    let mut out = vec![MasterScan {
        name: base_style_name(cfg),
        weight: cfg.style.weight,
        base: true,
        dir: Some(cfg.input.dir.clone()),
        synthetic: false,
        files: base_stems.len(),
        missing: Vec::new(),
        extra: Vec::new(),
        diagnostics: crate::suppress(cfg, base_diags),
    }];
    for m in &cfg.masters {
        let mut scan = MasterScan {
            name: m.name.clone(),
            weight: m.weight,
            base: false,
            dir: m.dir.clone(),
            synthetic: m.dir.is_none(),
            files: 0,
            missing: Vec::new(),
            extra: Vec::new(),
            diagnostics: Vec::new(),
        };
        if let Some(dir) = &m.dir {
            let (stems, diags) = stems_of(dir)?;
            let set: BTreeSet<&String> = stems.iter().collect();
            scan.files = stems.len();
            scan.missing = base_set.difference(&set).map(|s| (*s).clone()).collect();
            scan.extra = set.difference(&base_set).map(|s| (*s).clone()).collect();
            scan.diagnostics = crate::suppress(
                cfg,
                diags
                    .into_iter()
                    .map(|mut d| {
                        d.message = format!("master `{}`: {}", m.name, d.message);
                        d
                    })
                    .collect(),
            );
        }
        out.push(scan);
    }
    out.sort_by_key(|s| s.weight);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use myfonty_model::{InstanceConfig, MasterConfig};

    fn master(name: &str, weight: u16, dir: Option<&str>) -> MasterConfig {
        MasterConfig { name: name.into(), weight, dir: dir.map(PathBuf::from), grow: None }
    }

    fn cfg() -> Config {
        let mut c = Config::default();
        c.input.dir = "regular".into();
        c.masters = vec![master("Light", 300, None), master("Bold", 700, Some("bold"))];
        c
    }

    fn err(c: &Config) -> String {
        match validate_weights(c) {
            Err(Error::Config(m)) => m,
            other => panic!("expected a config error, got {other:?}"),
        }
    }

    #[test]
    fn valid_and_empty_configs_pass() {
        assert!(validate_weights(&Config::default()).is_ok());
        let mut c = cfg();
        c.instances = vec![InstanceConfig { name: "Medium".into(), weight: 500 }];
        assert!(validate_weights(&c).is_ok());
    }

    #[test]
    fn weights_must_be_in_range_and_unique() {
        let mut c = cfg();
        c.masters[0].weight = 0;
        assert!(err(&c).contains("between 1 and 1000"));
        c.masters[0].weight = 1001;
        assert!(err(&c).contains("between 1 and 1000"));
        c.masters[0].weight = 400; // the base
        assert!(err(&c).contains("already used by the base master"));
        c.masters[0].weight = 700;
        assert!(err(&c).contains("already used by master `Bold`") || err(&c).contains("`Light`"));
    }

    #[test]
    fn names_must_be_plain_and_unique() {
        for bad in ["", "  ", "../x", "a/b", "a\\b", "x\0y", "!!!"] {
            let mut c = cfg();
            c.masters[0].name = bad.into();
            assert!(matches!(validate_weights(&c), Err(Error::Config(_))), "{bad:?}");
        }
        let mut c = cfg();
        c.masters[0].name = "bold".into(); // same as Bold ignoring case
        assert!(err(&c).contains("already called"));
        let mut c = cfg();
        c.masters[0].name = "Semi Bold".into();
        c.instances = vec![InstanceConfig { name: "SemiBold".into(), weight: 500 }];
        assert!(err(&c).contains("already called"), "file names would collide");
    }

    #[test]
    #[allow(clippy::field_reassign_with_default)]
    fn instances_stay_inside_the_masters_and_do_not_repeat_a_weight() {
        let mut c = cfg();
        c.instances = vec![InstanceConfig { name: "Heavy".into(), weight: 900 }];
        assert!(err(&c).contains("outside the masters' range 300..700"));
        c.instances = vec![InstanceConfig { name: "Reg".into(), weight: 400 }];
        assert!(err(&c).contains("duplicates the base master"));
        c.instances = vec![InstanceConfig { name: "Bold2".into(), weight: 700 }];
        assert!(err(&c).contains("duplicates master `Bold`"));
        c.instances =
            vec![InstanceConfig { name: "A".into(), weight: 500 }, InstanceConfig { name: "B".into(), weight: 500 }];
        assert!(err(&c).contains("another instance already has weight 500"));
        let mut c = Config::default();
        c.instances = vec![InstanceConfig { name: "A".into(), weight: 500 }];
        assert!(err(&c).contains("need at least one [[masters]]"));
    }

    #[test]
    fn variable_and_static_off_is_an_error_and_variable_needs_a_ttf_flavour() {
        let mut c = cfg();
        c.variable.enabled = false;
        c.variable.static_instances = false;
        assert!(err(&c).contains("both off"));
        let mut c = cfg();
        c.variable.static_instances = false;
        c.output.formats = [Format::Otf, Format::Eot].into();
        assert!(err(&c).contains("ttf, woff or woff2"));
        c.variable.static_instances = true;
        assert!(validate_weights(&c).is_ok());
        // no masters: the switches do not matter
        let mut c = Config::default();
        c.variable.enabled = false;
        c.variable.static_instances = false;
        assert!(validate_weights(&c).is_ok());
    }

    #[test]
    fn synthesis_values_are_range_checked() {
        for f in [
            (|c: &mut Config| c.synthesis.strength = 0.0) as fn(&mut Config),
            |c| c.synthesis.strength = 9.0,
            |c| c.synthesis.strength = f32::NAN,
            |c| c.synthesis.contrast = Some(1.5),
            |c| c.synthesis.contrast = Some(-0.1),
            |c| c.synthesis.miter_limit = 0.5,
            |c| c.synthesis.miter_limit = 50.0,
        ] {
            let mut c = Config::default();
            f(&mut c);
            assert!(matches!(validate_weights(&c), Err(Error::Config(_))));
        }
    }

    #[test]
    fn grow_needs_a_synthesized_master_and_folders_must_differ() {
        let mut c = cfg();
        c.masters[1].grow = Some(5.0);
        assert!(err(&c).contains("only applies to synthesized"));
        c.masters[1].grow = None;
        c.masters[0].grow = Some(-12.0);
        assert!(validate_weights(&c).is_ok());
        c.masters[0].grow = Some(f32::INFINITY);
        assert!(err(&c).contains("`grow`"));
        let mut c = cfg();
        c.masters[1].dir = Some("regular".into());
        assert!(err(&c).contains("already used by input.dir"));
        let mut c = cfg();
        c.masters[0].dir = Some("bold".into());
        assert!(err(&c).contains("already used by master `Light`"));
    }

    #[test]
    fn scan_compares_stems_with_the_base() {
        let t = tempfile::tempdir().unwrap();
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="5" height="5"/></svg>"#;
        let mk = |dir: &str, names: &[&str]| {
            let d = t.path().join(dir);
            std::fs::create_dir_all(&d).unwrap();
            for n in names {
                std::fs::write(d.join(n), svg).unwrap();
            }
            d
        };
        let base = mk("regular", &["A.svg", "B.svg", "C.svg"]);
        let bold = mk("bold", &["A.svg", "C.svg", "D.svg"]);
        let mut c = Config::default();
        c.input.dir = base;
        c.masters = vec![master("Bold", 700, Some(bold.to_str().unwrap())), master("Light", 300, None)];
        let s = scan_weights(&c).unwrap();
        let v: Vec<_> = s.iter().map(|m| (m.name.as_str(), m.weight, m.base, m.files)).collect();
        assert_eq!(v, [("Light", 300, false, 0), ("Regular", 400, true, 3), ("Bold", 700, false, 3)]);
        let bold = s.iter().find(|m| m.name == "Bold").unwrap();
        assert_eq!((bold.missing.as_slice(), bold.extra.as_slice()), (&["B".to_string()][..], &["D".to_string()][..]));
        assert!(s.iter().find(|m| m.name == "Light").unwrap().synthetic);
        assert!(scan_weights(&Config::default()).unwrap().is_empty());
        // an unreadable folder is a diagnostic on that master, not an error
        c.masters[0].dir = Some(t.path().join("nope"));
        let s = scan_weights(&c).unwrap();
        let bold = s.iter().find(|m| m.name == "Bold").unwrap();
        assert!(bold.diagnostics.iter().any(|d| d.message.contains("master `Bold`")), "{:?}", bold.diagnostics);
    }

    #[test]
    fn standard_family_spans_light_to_black_around_the_base() {
        let mut c = Config::default();
        c.style.weight = 600;
        let (m, i) = standard_weight_family(&c);
        let ms: Vec<_> = m.iter().map(|x| (x.name.as_str(), x.weight)).collect();
        let is: Vec<_> = i.iter().map(|x| (x.name.as_str(), x.weight)).collect();
        assert_eq!(ms, [("Light", 300), ("Black", 900)]);
        assert_eq!(is, [("Regular", 400), ("Medium", 500), ("Bold", 700), ("ExtraBold", 800)]);
        c.masters = m;
        c.instances = i;
        assert!(validate_weights(&c).is_ok(), "the family must validate against its own base");
        // a base below the range: the base is the lightest, so only the top is a master
        c.masters.clear();
        c.instances.clear();
        c.style.weight = 200;
        let (m, i) = standard_weight_family(&c);
        assert_eq!(m.iter().map(|x| x.weight).collect::<Vec<_>>(), [900]);
        assert_eq!(i.len(), 6);
    }

    #[test]
    fn a_plan_fills_in_the_family_and_the_base_weight() {
        let mut c = Config::default();
        c.synthesis.auto_weights = true;
        let plan = WeightPlan {
            measure: myfonty_import::weightcal::WeightMeasure {
                method: MeasureMethod::Letters,
                confidence: Confidence::High,
                stem: 130.0,
                bar: None,
                contrast: 0.1,
                reference: 700.0,
                reference_is_cap: true,
                ratio: 0.187,
                implied_weight: Some(600.0),
                source: "H".into(),
                samples: 5,
            },
            declared_weight: 400,
            detected_weight: Some(600),
            base_weight: 600,
            masters: vec![master("Regular", 400, None), master("Black", 900, None)],
            instances: vec![InstanceConfig { name: "Bold".into(), weight: 700 }],
            dropped: Vec::new(),
            reach: None,
            diagnostics: Vec::new(),
        };
        c.names.subfamily = "Regular".into();
        let out = apply_plan(&c, &plan);
        assert_eq!(out.style.weight, 600);
        assert!(out.names.subfamily.is_empty(), "a name derived from the old weight follows the new one");
        assert_eq!(out.masters.len(), 2);
        assert_eq!(out.instances.len(), 1);
        assert!(validate_weights(&out).is_ok());
        c.instances = vec![InstanceConfig { name: "Mine".into(), weight: 500 }];
        assert_eq!(apply_plan(&c, &plan).instances, c.instances, "listed instances win");
    }
}
