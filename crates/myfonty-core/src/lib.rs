//! MyFonty facade. The CLI and the desktop app call ONLY this crate.
//!
//! * [`load_config`] / [`save_config`] – project files (`myfonty.toml` / `.json`), see `project`
//! * [`metadata_advice`] – review of the name-table metadata; [`bump_version`] – version bump
//! * [`scan`]         – list files + resolved mappings (cheap; for the UI file table)
//! * [`preview`]      – parse geometry for on-screen glyph previews ([`preview_weight`]: at a given weight)
//! * [`scan_weights`] – compare the weight folders of a multi-weight project
//! * [`build`]        – produce every requested format on disk (variable font + instances with masters)
//! * [`validate_file`]– structural check of an existing font

mod encode;
mod install;
mod italic;
mod licenses;
mod metadata;
mod output;
mod package;
mod project;
mod version;
mod weights;
mod weights_api;
mod zipwriter;

use std::path::{Path, PathBuf};

use rayon::prelude::*;
use serde::Serialize;

pub use myfonty_import::{Mapping, ScanEntry, ScanResult};
pub use myfonty_model::*;

pub use install::{
    Candidate, Conflict, Dirs, Existing, Flavor, FontInfo, InstallOptions, InstallOutcome, InstallRecord,
    InstallReport, InstallSource, InstallStatus, InstalledFile, Platform, PlatformKind, RecordedFile, Registration,
    SystemPlatform, UninstallEntry, UninstallReport, install, install_status, source_families, uninstall,
};
pub use italic::{
    ITALIC_ANGLE_RANGE, ItalicDefaults, ItalicScan, LeanDetection, detect_italic_lean, italic_defaults, scan_italic,
    validate_italic,
};
pub use licenses::{LicenseOption, license_option, license_options, recognize_license};
pub use metadata::{MF050, MF051, MF052, MF053, MF054, MF055, MF056, MF057, MF058, MF059, metadata_advice};
pub use package::{
    MAX_EXTRA_BYTES, MAX_EXTRAS, MF120, MF121, MF122, MF123, MF124, MF125, Packaged, load_report, package,
    package_existing,
};
pub use project::{
    DEFAULT_PROJECT_FILE, LoadedProject, MigrationOutcome, PROJECT_EXTENSIONS, ProjectFormat, config_for_project_file,
    convert_project, is_project_file, load_config, migrate, migrate_project, read_project, save_config,
    serialize_config, tidy_path, update_project_version, write_atomic,
};
pub use version::{apply_version_bump, bump_version, is_font_version, parse_font_version};
pub use weights::{
    DroppedWeightReport, MasterScan, SYNTH_MITER_RANGE, SYNTH_STRENGTH_RANGE, WEIGHT_RANGE, WeightPlanReport,
    WeightSummary, plan_weights, scan_weights, standard_weight_family, validate_weights, weight_range,
    weight_summaries,
};

pub fn scan(cfg: &Config) -> Result<ScanResult> {
    validate_ignore(cfg)?;
    let mut r = myfonty_import::scan(cfg)?;
    r.diagnostics = suppress(cfg, std::mem::take(&mut r.diagnostics));
    Ok(r)
}

/// Drop the info and warning diagnostics whose code is in `cfg.ignore`. Errors are never silenced.
/// Every report that reaches a front end goes through this, so `ignore` means the same everywhere.
pub fn suppress(cfg: &Config, diags: Vec<Diagnostic>) -> Vec<Diagnostic> {
    if cfg.ignore.is_empty() {
        return diags;
    }
    diags
        .into_iter()
        .filter(|d| d.severity == Severity::Error || !cfg.ignore.iter().any(|c| c.eq_ignore_ascii_case(&d.code)))
        .collect()
}

/// `ignore` entries must look like diagnostic codes (`MF051`), so a typo is an error, not a no-op.
pub fn validate_ignore(cfg: &Config) -> Result<()> {
    for c in &cfg.ignore {
        // Bytes, not string slices: a multi-byte character at index 2 must not panic on untrusted input.
        let b = c.as_bytes();
        let ok = b.len() == 5 && b[..2].eq_ignore_ascii_case(b"MF") && b[2..].iter().all(u8::is_ascii_digit);
        if !ok {
            return Err(Error::Config(format!("ignore: `{c}` is not a diagnostic code (expected e.g. MF051)")));
        }
    }
    Ok(())
}

/// One glyph as the UI needs to draw it.
#[derive(Debug, Clone, Serialize)]
pub struct GlyphPreview {
    pub name: String,
    pub codepoints: Vec<u32>,
    pub generated: bool,
    pub advance: u16,
    /// Left side bearing in font units (ink `xMin`; 0 for glyphs without ink).
    pub lsb: i32,
    /// Right side bearing in font units (`advance - xMax`; 0 for glyphs without ink).
    pub rsb: i32,
    /// SVG path data in font units, **y already flipped** (y-down) so it can be dropped into
    /// `<path d>` inside a `viewBox="0 -ascent advance em"` box.
    pub path_d: String,
    pub source: Option<PathBuf>,
}

/// One kerning pair of the previewed font; `left` / `right` are glyph names (`GlyphPreview::name`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KernPairPreview {
    pub left: String,
    pub right: String,
    /// Font units added to the left glyph's advance (negative = tighter).
    pub value: i16,
}

#[derive(Debug, Clone, Serialize)]
pub struct Preview {
    pub family: String,
    pub units_per_em: u16,
    pub ascent: i16,
    pub descent: i16,
    pub cap_height: i16,
    pub x_height: i16,
    pub glyphs: Vec<GlyphPreview>,
    /// Every kerning pair the build would write (automatic ones merged with `[[kerning]]`).
    pub kerning: Vec<KernPairPreview>,
    /// `kerning.len()`, so front ends can show the count without walking the list.
    pub kerning_count: usize,
    pub diagnostics: Vec<Diagnostic>,
    /// Multi-weight projects: every named weight (base, masters, instances), sorted by weight.
    /// Empty for a single-style project.
    pub weights: Vec<WeightSummary>,
    /// Multi-weight projects: the weight the glyphs are drawn at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<f32>,
    /// Multi-weight projects: `[min, max]` of the weight axis.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight_range: Option<[f32; 2]>,
    /// The glyphs shown are the italic companion's (see [`preview_italic`]).
    pub italic: bool,
    /// Present when the project makes an italic companion: its angle and which glyphs are drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic_info: Option<ItalicPreviewInfo>,
}

/// The italic companion of a previewed project.
#[derive(Debug, Clone, Serialize)]
pub struct ItalicPreviewInfo {
    /// The font's italic angle (lean in degrees, positive = to the right).
    pub angle: f32,
    /// Glyph names taken from the drawn italic folder.
    pub drawn: Vec<String>,
    /// Glyph names synthesized from the upright.
    pub synthesized: Vec<String>,
}

/// `(lsb, rsb)` of a glyph in font units, derived from its outline bounds and advance.
fn side_bearings(g: &Glyph) -> (i32, i32) {
    match g.bounds() {
        Some(b) => ((b.x0).round() as i32, (f64::from(g.advance) - b.x1).round() as i32),
        None => (0, 0),
    }
}

/// Glyph outlines of the default master (see [`preview_weight`]).
pub fn preview(cfg: &Config) -> Result<Preview> {
    preview_weight(cfg, None)
}

/// Like [`preview`], at `weight` on the weight axis when the project has masters: the outlines are
/// interpolated (or synthesized) exactly as a build would make them, so a front end can scrub the
/// weight before building. `None` (or a project without masters) shows the base master. Nothing is
/// cached: every call imports again.
pub fn preview_weight(cfg: &Config, weight: Option<f32>) -> Result<Preview> {
    preview_style(cfg, weight, false)
}

/// [`preview_weight`] for the italic companion: the glyphs exactly as a build makes them (drawn where
/// the italic folder has them, slanted elsewhere), at `weight`. An error when `italic.enabled` is off.
pub fn preview_italic(cfg: &Config, weight: Option<f32>) -> Result<Preview> {
    preview_style(cfg, weight, true)
}

/// [`preview_weight`] / [`preview_italic`] in one: `italic` picks the half of the family.
pub fn preview_style(cfg: &Config, weight: Option<f32>, italic: bool) -> Result<Preview> {
    let resolved = weights::resolve_auto_weights(cfg, &NullSink)?;
    let cfg = &*resolved.cfg;
    validate_spacing(cfg)?;
    validate_ignore(cfg)?;
    validate_weights(cfg)?;
    validate_italic(cfg)?;
    let r = myfonty_import::import(cfg, &NullSink)?;
    let mut diagnostics = resolved.diagnostics.clone();
    diagnostics.extend(r.diagnostics);
    let italic_info = r.italic.as_ref().map(|i| ItalicPreviewInfo {
        angle: -i.font.style.italic_angle,
        drawn: i.drawn.clone(),
        synthesized: i.synthesized.clone(),
    });
    // Everything below works on the half of the family being shown.
    let shown_font = if italic {
        r.italic.ok_or_else(|| Error::Config("italic.enabled is off: there is no italic to preview".into()))?.font
    } else {
        r.font
    };
    let weights = weights::weight_summaries(&shown_font);
    let range = weights::weight_range(&shown_font).map(|(lo, hi)| [lo, hi]);
    let default = shown_font.variation.as_ref().and_then(|v| v.axes.first().map(|a| a.default));
    let mut shown = None;
    let at = match (weight, &shown_font.variation) {
        (Some(w), Some(v)) => {
            let (lo, hi) = range.map_or((w, w), |r| (r[0], r[1]));
            if !(w.is_finite() && (lo..=hi).contains(&w)) {
                return Err(Error::Config(format!("weight {w} is outside the weight range {lo}..{hi}")));
            }
            if default.is_some_and(|d| (d - w).abs() < f32::EPSILON) {
                None
            } else {
                shown = Some(w);
                let name = v
                    .instances
                    .iter()
                    .find(|i| (i.weight - w).abs() < f32::EPSILON)
                    .map_or("Preview", |i| i.name.as_str());
                Some(weights_api::instance_font(&shown_font, name, w)?)
            }
        }
        _ => None,
    };
    let f = at.as_ref().unwrap_or(&shown_font);
    let flip = kurbo::Affine::FLIP_Y;
    let glyphs = f
        .glyphs
        .iter()
        .map(|g| {
            let (lsb, rsb) = side_bearings(g);
            GlyphPreview {
                name: g.name.clone(),
                codepoints: g.codepoints.iter().map(|c| *c as u32).collect(),
                generated: g.kind == GlyphKind::Generated,
                advance: g.advance,
                lsb,
                rsb,
                path_d: (flip * &g.outline).to_svg(),
                source: g.source.clone(),
            }
        })
        .collect();
    let kerning: Vec<KernPairPreview> = f
        .kerning
        .iter()
        .map(|k| KernPairPreview { left: k.left.clone(), right: k.right.clone(), value: k.value })
        .collect();
    Ok(Preview {
        family: f.names.family.clone(),
        units_per_em: f.metrics.units_per_em,
        ascent: f.metrics.ascent,
        descent: f.metrics.descent,
        cap_height: f.metrics.cap_height,
        x_height: f.metrics.x_height,
        glyphs,
        kerning_count: kerning.len(),
        kerning,
        diagnostics: suppress(cfg, std::mem::take(&mut diagnostics)),
        weights,
        weight: shown.or(default),
        weight_range: range,
        italic,
        italic_info,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct BuildReport {
    pub family: String,
    pub subfamily: String,
    /// `names.version` this build was made with.
    pub version: String,
    /// Set by the front end after a successful build when `output.bump_version` asked for it
    /// (see [`apply_version_bump`]); `build()` itself never changes it.
    pub new_version: Option<String>,
    pub glyph_count: usize,
    /// Number of kerning pairs written to the font (automatic + manual; 0 = no `kern` feature).
    pub kerning_pairs: usize,
    pub output_dir: PathBuf,
    pub artifacts: Vec<Artifact>,
    pub diagnostics: Vec<Diagnostic>,
    /// Multi-weight projects: every named weight that was built (variable font axis stops and static
    /// instances), sorted by weight. Empty for a single-style project.
    pub weights: Vec<WeightSummary>,
    /// Set when an italic companion was built (its files carry `Artifact::italic`).
    pub italic: Option<ItalicBuild>,
}

/// What the italic companion of a build is made of.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ItalicBuild {
    /// The font's italic angle: lean in degrees, positive = to the right.
    pub angle: f32,
    /// Glyphs taken from the drawn italic folder.
    pub drawn: usize,
    /// Glyphs synthesized from the upright.
    pub synthesized: usize,
}

fn fail_on_errors(cfg: &Config, diags: &[Diagnostic]) -> Result<()> {
    let bad: Vec<_> = diags
        .iter()
        .filter(|d| d.severity == Severity::Error || (cfg.strict && d.severity == Severity::Warning))
        .cloned()
        .collect();
    if bad.is_empty() { Ok(()) } else { Err(Error::Diagnostics(bad)) }
}

fn progress(sink: &dyn ProgressSink, stage: Stage, current: usize, total: usize, message: impl Into<String>) {
    sink.emit(ProgressEvent { stage, current, total, message: message.into() });
}

const MANIFEST_NAME: &str = "myfonty.json";

/// `metrics.tolerance` (cubic -> quadratic error in font units) must be in `(0, 10]`.
fn validate_tolerance(t: f32) -> Result<()> {
    if t.is_finite() && t > 0.0 && t <= MAX_TOLERANCE {
        Ok(())
    } else {
        Err(Error::Config(format!("metrics.tolerance must be greater than 0 and at most {MAX_TOLERANCE} (got {t})")))
    }
}

const MAX_TOLERANCE: f32 = 10.0;

/// Accepted `spacing.looseness` range.
pub const LOOSENESS_RANGE: std::ops::RangeInclusive<f32> = 0.3..=3.0;
/// Accepted `spacing.depth` range (percent of the x-height).
pub const DEPTH_RANGE: std::ops::RangeInclusive<f32> = 0.0..=60.0;

/// Range-check the spacing settings and the manual kerning pairs. Every front end (CLI, desktop,
/// `build()` itself) shares this so a bad value is a configuration error, never an odd-looking font.
pub fn validate_spacing(cfg: &Config) -> Result<()> {
    let s = &cfg.spacing;
    if !(s.looseness.is_finite() && LOOSENESS_RANGE.contains(&s.looseness)) {
        return Err(Error::Config(format!(
            "spacing.looseness must be between {} and {} (got {})",
            LOOSENESS_RANGE.start(),
            LOOSENESS_RANGE.end(),
            s.looseness
        )));
    }
    if !(s.depth.is_finite() && DEPTH_RANGE.contains(&s.depth)) {
        return Err(Error::Config(format!(
            "spacing.depth must be between {} and {} (got {})",
            DEPTH_RANGE.start(),
            DEPTH_RANGE.end(),
            s.depth
        )));
    }
    for (i, k) in cfg.kerning.iter().enumerate() {
        if k.left.trim().is_empty() || k.right.trim().is_empty() {
            return Err(Error::Config(format!("kerning[{i}]: `left` and `right` must not be empty")));
        }
    }
    for (stem, g) in &cfg.glyphs {
        for (name, v) in [("lsb", g.lsb), ("rsb", g.rsb)] {
            if v.is_some_and(|v| !v.is_finite()) {
                return Err(Error::Config(format!("glyphs.{stem}.{name} must be a finite number")));
            }
        }
    }
    Ok(())
}

/// True when a TrueType flavour is requested and the legacy `kern` table has to be skipped.
fn need_ttf_kern_note(cfg: &Config, font: &myfonty_model::Font) -> bool {
    let ttf_based =
        [Format::Ttf, Format::Woff, Format::Woff2, Format::Eot].iter().any(|f| cfg.output.formats.contains(f));
    ttf_based
        && font.kerning.len() > myfonty_sfnt::LEGACY_KERN_MAX_PAIRS
        && myfonty_sfnt::kerning_stats(font, myfonty_sfnt::Flavor::TrueType).is_ok_and(|s| s.legacy_kern_skipped)
}

/// A font file produced by a build, with the metadata front ends group by.
struct FontFile {
    name: String,
    format: Format,
    bytes: Vec<u8>,
    instance: Option<String>,
    variable: bool,
    weight: Option<u16>,
    italic: bool,
}

impl FontFile {
    fn plain(name: String, format: Format, bytes: Vec<u8>) -> Self {
        Self { name, format, bytes, instance: None, variable: false, weight: None, italic: false }
    }
}

/// Full pipeline: import -> sfnt -> web formats -> write files.
///
/// Without `[[masters]]` this writes the single font `<family>-<style>.*`. With masters it writes the
/// variable font `<family>-VF.ttf` (+ `.woff` / `.woff2`) and/or one static font per instance
/// `<family>-<Instance>.*` in every selected format, see [`validate_weights`] and docs/WEIGHTS.md.
pub fn build(cfg: &Config, sink: &dyn ProgressSink) -> Result<BuildReport> {
    let resolved = weights::resolve_auto_weights(cfg, sink)?;
    let cfg = &*resolved.cfg;
    output::validate_basename(cfg.output.basename.as_deref())?;
    validate_tolerance(cfg.metrics.tolerance)?;
    validate_spacing(cfg)?;
    validate_ignore(cfg)?;
    validate_weights(cfg)?;
    validate_italic(cfg)?;
    progress(sink, Stage::Import, 0, 1, "Importing SVG glyphs");
    let imported = myfonty_import::import(cfg, sink)?;
    let mut diagnostics = suppress(cfg, resolved.diagnostics.iter().cloned().chain(imported.diagnostics).collect());
    // Metadata advice is Info/Warning only: it fails a build solely under `strict`.
    diagnostics.extend(metadata_advice(cfg));
    let packaging = if cfg.package.enabled {
        let (prep, found) = package::prepare(cfg)?;
        diagnostics.extend(found);
        Some(prep)
    } else {
        None
    };
    fail_on_errors(cfg, &diagnostics)?;
    let font = imported.font;
    let italic = imported.italic;
    if !cfg.masters.is_empty() && font.variation.is_none() {
        return Err(Error::Build("the importer produced no weight data although [[masters]] are configured".into()));
    }
    if need_ttf_kern_note(cfg, &font) {
        diagnostics.push(Diagnostic::info(
            "MF064",
            format!(
                "{} kerning pairs exceed the {} that the legacy `kern` table can hold; the TrueType font keeps \
                 its GPOS `kern` feature only (modern browsers and OS text engines use GPOS)",
                font.kerning.len(),
                myfonty_sfnt::LEGACY_KERN_MAX_PAIRS
            ),
        ));
    }

    let multi = font.variation.is_some();
    let (mut fonts, base) = if multi {
        build_weights(cfg, &font, false, sink, &mut diagnostics)?
    } else {
        build_single(cfg, &font, false, sink, &mut diagnostics)?
    };
    let italic_build = match &italic {
        Some(it) => {
            if multi {
                fonts.extend(build_weights(cfg, &it.font, true, sink, &mut diagnostics)?.0);
            } else {
                fonts.extend(build_single(cfg, &it.font, true, sink, &mut diagnostics)?.0);
            }
            Some(ItalicBuild {
                angle: -it.font.style.italic_angle,
                drawn: it.drawn.len(),
                synthesized: it.synthesized.len(),
            })
        }
        None => None,
    };

    // Everything is produced in memory first; nothing touches the disk until it all succeeded.
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut artifacts = Vec::new();
    for f in &fonts {
        artifacts.push(Artifact {
            file_name: f.name.clone(),
            format: Some(f.format),
            size: f.bytes.len() as u64,
            sha256: Some(myfonty_web::sha256_hex(&f.bytes)),
            instance: f.instance.clone(),
            variable: f.variable,
            weight: f.weight,
            italic: f.italic,
        });
    }
    if !multi {
        artifacts.sort_by_key(|a| (a.italic, a.format));
    }
    let fonts_only = artifacts.clone();
    let mut companions: Vec<(String, String)> = Vec::new();
    if cfg.web.css {
        companions.push((format!("{base}.css"), myfonty_web::css(&font, cfg, &fonts_only)?));
    }
    if cfg.web.specimen {
        let page = if multi {
            let refs: Vec<(&str, &[u8])> = fonts.iter().map(|f| (f.name.as_str(), f.bytes.as_slice())).collect();
            myfonty_web::specimen_embedded(&font, cfg, &fonts_only, &refs)?
        } else {
            myfonty_web::specimen(&font, cfg, &fonts_only)?
        };
        companions.push((format!("{base}-specimen.html"), page));
    }
    for f in fonts {
        files.push((f.name, f.bytes));
    }
    for (name, text) in companions {
        artifacts.push(Artifact {
            file_name: name.clone(),
            size: text.len() as u64,
            sha256: Some(myfonty_web::sha256_hex(text.as_bytes())),
            ..Default::default()
        });
        files.push((name, text.into_bytes()));
    }
    let manifest = myfonty_web::manifest(&font, &artifacts)?;
    // The manifest cannot contain its own hash.
    artifacts.push(Artifact { file_name: MANIFEST_NAME.into(), size: manifest.len() as u64, ..Default::default() });
    files.push((MANIFEST_NAME.into(), manifest.into_bytes()));

    let names: Vec<String> = files.iter().map(|(n, _)| n.clone()).collect();
    check_unique_names(&names)?;
    output::check_no_input_overwrite(cfg, &names)?;
    progress(sink, Stage::Write, 0, files.len(), "Writing files");
    let out = &cfg.output.dir;
    output::write_all(out, &files)?;

    progress(sink, Stage::Done, 1, 1, "Done");
    let mut report = BuildReport {
        family: font.names.family.clone(),
        subfamily: font.subfamily(),
        version: cfg.names.version.clone(),
        new_version: None,
        glyph_count: font.glyphs.len(),
        kerning_pairs: font.kerning.len(),
        output_dir: out.clone(),
        artifacts,
        diagnostics,
        weights: weights::weight_summaries(&font),
        italic: italic_build,
    };
    if let Some(prep) = &packaging {
        let done = package::write(cfg, &report, prep)?;
        report.artifacts.push(done.artifact);
        report.diagnostics.extend(done.diagnostics);
    }
    Ok(report)
}

/// Two output files with the same name (compared ignoring case: macOS and Windows disks) would
/// silently replace each other.
fn check_unique_names(names: &[String]) -> Result<()> {
    let mut seen = std::collections::BTreeSet::new();
    for n in names {
        if !seen.insert(n.to_lowercase()) {
            return Err(Error::Config(format!(
                "two output files would both be called `{n}`; give the masters / instances different names or set `output.basename`"
            )));
        }
    }
    Ok(())
}

/// A single-style font: sfnt -> validate -> every selected format, written as `<base>.<ext>`.
fn build_single(
    cfg: &Config,
    font: &Font,
    italic: bool,
    sink: &dyn ProgressSink,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<(Vec<FontFile>, String)> {
    // The italic's name: `<family>-Italic` by default, `<basename>-Italic` when `output.basename` is set.
    let given = cfg.output.basename.as_deref().filter(|n| !n.is_empty());
    let base = match (italic, given) {
        (true, Some(b)) => font.file_basename(Some(&format!("{b}-{}", italic_style_name(&font.subfamily())))),
        _ => font.file_basename(cfg.output.basename.as_deref()),
    };
    progress(sink, Stage::Build, 0, 2, "Building font tables");
    let sfnts = encode::build_sfnts(font, cfg)?;

    progress(sink, Stage::Validate, 0, 1, "Validating");
    diagnostics.extend(encode::validate_sfnts(&sfnts, None));
    *diagnostics = suppress(cfg, std::mem::take(diagnostics));
    fail_on_errors(cfg, diagnostics)?;

    progress(sink, Stage::Encode, 0, cfg.output.formats.len(), "Encoding formats");
    let files = encode::encode_formats(font, &cfg.output.formats, &sfnts)?
        .into_iter()
        .map(|(fmt, bytes)| FontFile { italic, ..FontFile::plain(format!("{base}.{}", fmt.extension()), fmt, bytes) })
        .collect();
    Ok((files, base))
}

/// File name prefix of a multi-weight family: `output.basename`, else the family name (sanitised).
fn weights_prefix(cfg: &Config, font: &Font) -> String {
    let raw = cfg.output.basename.as_deref().filter(|n| !n.is_empty()).unwrap_or(&font.names.family);
    let p = font.file_basename(Some(raw));
    if p.is_empty() { "MyFont".into() } else { p }
}

/// A multi-weight family: the variable font and/or one static font per instance.
fn build_weights(
    cfg: &Config,
    font: &Font,
    italic: bool,
    sink: &dyn ProgressSink,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<(Vec<FontFile>, String)> {
    let var = font.variation.as_ref().ok_or_else(|| Error::Build("font has no variation data".into()))?;
    let prefix = weights_prefix(cfg, font);
    let formats = &cfg.output.formats;
    let tolerance = f64::from(cfg.metrics.tolerance);
    let instances: Vec<(String, f32)> = var.instances.iter().map(|i| (i.name.clone(), i.weight)).collect();
    let steps = usize::from(cfg.variable.enabled) + if cfg.variable.static_instances { instances.len() } else { 0 };
    let mut files: Vec<FontFile> = Vec::new();
    // One line box for the whole family: the variable font's extent when it is built, else the
    // control boxes of every master.
    let mut win: Option<(i32, i32)> = None;
    // The masters as quadratic contours with one point structure per glyph. The variable font is
    // made of them and every static TrueType instance is evaluated from them, so a static weight is
    // the variable font at that weight, point for point. Glyphs whose masters cannot be paired are an
    // error for the variable font; the static instances convert those from their own outline.
    let quads = (cfg.variable.enabled || (cfg.variable.static_instances && encode::needs_ttf(formats)))
        .then(|| weights_api::quad_masters(font, tolerance))
        .transpose()?;

    if let (true, Some(quads)) = (cfg.variable.enabled, quads.as_ref()) {
        progress(sink, Stage::Build, 0, steps.max(1), "Building the variable font");
        let (vf, vf_win) = weights_api::build_variable_ttf(font, quads)?;
        win = Some(vf_win);
        let vf_stem = if italic { format!("{prefix}-Italic-VF") } else { format!("{prefix}-VF") };
        diagnostics.extend(encode::validate_bytes(&vf, Some(&format!("{vf_stem}.ttf"))));
        *diagnostics = suppress(cfg, std::mem::take(diagnostics));
        fail_on_errors(cfg, diagnostics)?;
        for (fmt, bytes) in encode::encode_variable(&vf, formats)? {
            let name = format!("{vf_stem}.{}", fmt.extension());
            files.push(FontFile { variable: true, italic, ..FontFile::plain(name, fmt, bytes) });
        }
        for (fmt, code, why) in [
            (Format::Eot, "MF080", "EOT cannot hold a variable font (the format predates variable fonts)"),
            (Format::Otf, "MF081", "OpenType/CFF output is static instances only (there is no variable CFF2 writer)"),
            (Format::Svg, "MF082", "SVG fonts cannot be variable"),
        ] {
            if formats.contains(&fmt) {
                let extra = if cfg.variable.static_instances {
                    format!("; the static instances are still written as .{}", fmt.extension())
                } else {
                    String::new()
                };
                diagnostics
                    .push(Diagnostic::info(code, format!("no variable .{} file: {why}{extra}", fmt.extension())));
            }
        }
    }

    let win =
        win.or_else(|| quads.as_ref().map(|q| q.win_extent(font))).or_else(|| myfonty_sfnt::family_win_extent(font));
    if cfg.variable.static_instances {
        let done = std::sync::atomic::AtomicUsize::new(usize::from(cfg.variable.enabled));
        let built: Vec<Result<(Vec<FontFile>, Vec<Diagnostic>)>> = instances
            .par_iter()
            .map(|(name, weight)| {
                // The italic of "Bold" is "Bold Italic" (file `<prefix>-BoldItalic`); the artifact keeps the
                // upright name so front ends can pair the two.
                let style = if italic { italic_style_name(name) } else { name.clone() };
                let inst = weights_api::instance_font(font, &style, *weight)?;
                let stem = font.file_basename(Some(&format!("{prefix}-{style}")));
                let from = match quads.as_ref() {
                    Some(q) => Some((q, weights_api::instance_bracket(font, *weight)?)),
                    None => None,
                };
                let sfnts = encode::build_sfnts_with_extent(&inst, cfg, win, from)?;
                let diags = encode::validate_sfnts(&sfnts, Some(&stem));
                let w = weight.round().clamp(0.0, f32::from(u16::MAX)) as u16;
                let out = encode::encode_formats(&inst, formats, &sfnts)?
                    .into_iter()
                    .map(|(fmt, bytes)| FontFile {
                        instance: Some(name.clone()),
                        weight: Some(w),
                        italic,
                        ..FontFile::plain(format!("{stem}.{}", fmt.extension()), fmt, bytes)
                    })
                    .collect();
                let n = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                progress(sink, Stage::Encode, n, steps.max(1), format!("Built {name} ({w})"));
                Ok((out, diags))
            })
            .collect();
        for r in built {
            let (out, diags) = r?;
            files.extend(out);
            diagnostics.extend(diags);
        }
        *diagnostics = suppress(cfg, std::mem::take(diagnostics));
        fail_on_errors(cfg, diagnostics)?;
    }
    Ok((files, prefix))
}

/// Validate an existing font file (any sfnt: ttf/otf).
pub fn validate_file(path: &Path) -> Result<Vec<Diagnostic>> {
    let bytes = std::fs::read(path).map_err(|e| Error::io(path, e))?;
    Ok(myfonty_sfnt::validate(&bytes))
}
