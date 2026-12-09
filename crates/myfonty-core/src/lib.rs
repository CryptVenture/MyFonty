//! MyFonty facade. The CLI and the desktop app call ONLY this crate.
//!
//! * [`load_config`] / [`save_config`] – project files (`myfonty.toml` / `.json`), see [`project`]
//! * [`metadata_advice`] – review of the name-table metadata; [`bump_version`] – version bump
//! * [`scan`]         – list files + resolved mappings (cheap; for the UI file table)
//! * [`preview`]      – parse geometry for on-screen glyph previews
//! * [`build`]        – produce every requested format on disk
//! * [`validate_file`]– structural check of an existing font

mod metadata;
mod output;
mod project;
mod version;

use std::path::{Path, PathBuf};

use rayon::prelude::*;
use serde::Serialize;

pub use myfonty_import::{Mapping, ScanEntry, ScanResult};
pub use myfonty_model::*;

pub use metadata::{MF050, MF051, MF052, MF053, MF054, MF055, MF056, MF057, MF058, MF059, metadata_advice};
pub use project::{
    DEFAULT_PROJECT_FILE, LoadedProject, MigrationOutcome, PROJECT_EXTENSIONS, ProjectFormat, config_for_project_file,
    convert_project, is_project_file, load_config, migrate, migrate_project, read_project, save_config,
    serialize_config, tidy_path, update_project_version, write_atomic,
};
pub use version::{apply_version_bump, bump_version, is_font_version, parse_font_version};

pub fn scan(cfg: &Config) -> Result<ScanResult> {
    myfonty_import::scan(cfg)
}

/// One glyph as the UI needs to draw it.
#[derive(Debug, Clone, Serialize)]
pub struct GlyphPreview {
    pub name: String,
    pub codepoints: Vec<u32>,
    pub generated: bool,
    pub advance: u16,
    /// SVG path data in font units, **y already flipped** (y-down) so it can be dropped into
    /// `<path d>` inside a `viewBox="0 -ascent advance em"` box.
    pub path_d: String,
    pub source: Option<PathBuf>,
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
    pub diagnostics: Vec<Diagnostic>,
}

pub fn preview(cfg: &Config) -> Result<Preview> {
    let r = myfonty_import::import(cfg, &NullSink)?;
    let f = &r.font;
    let flip = kurbo::Affine::FLIP_Y;
    let glyphs = f
        .glyphs
        .iter()
        .map(|g| GlyphPreview {
            name: g.name.clone(),
            codepoints: g.codepoints.iter().map(|c| *c as u32).collect(),
            generated: g.kind == GlyphKind::Generated,
            advance: g.advance,
            path_d: (flip * &g.outline).to_svg(),
            source: g.source.clone(),
        })
        .collect();
    Ok(Preview {
        family: f.names.family.clone(),
        units_per_em: f.metrics.units_per_em,
        ascent: f.metrics.ascent,
        descent: f.metrics.descent,
        cap_height: f.metrics.cap_height,
        x_height: f.metrics.x_height,
        glyphs,
        diagnostics: r.diagnostics,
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
    pub output_dir: PathBuf,
    pub artifacts: Vec<Artifact>,
    pub diagnostics: Vec<Diagnostic>,
}

fn fail_on_errors(cfg: &Config, diags: &[Diagnostic]) -> Result<()> {
    let bad: Vec<_> = diags
        .iter()
        .filter(|d| d.severity == Severity::Error || (cfg.strict && d.severity == Severity::Warning))
        .cloned()
        .collect();
    if bad.is_empty() { Ok(()) } else { Err(Error::Diagnostics(bad)) }
}

fn need_sfnt(o: Option<&[u8]>) -> Result<&[u8]> {
    o.ok_or_else(|| Error::Build("required sfnt was not built".into()))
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

/// Full pipeline: import -> sfnt -> web formats -> write files.
pub fn build(cfg: &Config, sink: &dyn ProgressSink) -> Result<BuildReport> {
    output::validate_basename(cfg.output.basename.as_deref())?;
    validate_tolerance(cfg.metrics.tolerance)?;
    progress(sink, Stage::Import, 0, 1, "Importing SVG glyphs");
    let imported = myfonty_import::import(cfg, sink)?;
    let mut diagnostics = imported.diagnostics;
    // Metadata advice is Info/Warning only: it fails a build solely under `strict`.
    diagnostics.extend(metadata_advice(cfg));
    fail_on_errors(cfg, &diagnostics)?;
    let font = imported.font;
    let base = font.file_basename(cfg.output.basename.as_deref());

    let wants = |f: Format| cfg.output.formats.contains(&f);
    let need_ttf = wants(Format::Ttf) || wants(Format::Woff) || wants(Format::Woff2) || wants(Format::Eot);
    let need_otf = wants(Format::Otf);

    // Encode sfnt flavours in parallel (DRY: one table-driven list of encoders).
    progress(sink, Stage::Build, 0, 2, "Building font tables");
    let (ttf, otf) = rayon::join(
        || {
            need_ttf
                .then(|| myfonty_sfnt::build_ttf_with_tolerance(&font, f64::from(cfg.metrics.tolerance)))
                .transpose()
        },
        || need_otf.then(|| myfonty_sfnt::build_otf(&font)).transpose(),
    );
    let (ttf, otf) = (ttf?, otf?);

    progress(sink, Stage::Validate, 0, 1, "Validating");
    for bytes in ttf.iter().chain(otf.iter()) {
        diagnostics.extend(myfonty_sfnt::validate(bytes));
    }
    fail_on_errors(cfg, &diagnostics)?;

    // Every requested format as (format, encoder). New formats are one more line here.
    let ttf_ref = ttf.as_deref();
    let otf_ref = otf.as_deref();
    let jobs: Vec<Format> = cfg.output.formats.iter().copied().collect();
    progress(sink, Stage::Encode, 0, jobs.len(), "Encoding formats");
    let encoded: Vec<Result<(Format, Vec<u8>)>> = jobs
        .par_iter()
        .map(|&fmt| {
            let bytes = match fmt {
                Format::Ttf => need_sfnt(ttf_ref)?.to_vec(),
                Format::Otf => need_sfnt(otf_ref)?.to_vec(),
                Format::Woff => myfonty_web::woff(need_sfnt(ttf_ref)?)?,
                Format::Woff2 => myfonty_web::woff2(need_sfnt(ttf_ref)?)?,
                Format::Eot => myfonty_web::eot(need_sfnt(ttf_ref)?)?,
                Format::Svg => myfonty_web::svg_font(&font)?.into_bytes(),
            };
            Ok((fmt, bytes))
        })
        .collect();

    // Everything is produced in memory first; nothing touches the disk until it all succeeded.
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut artifacts = Vec::new();
    for r in encoded {
        let (fmt, bytes) = r?;
        let file_name = format!("{base}.{}", fmt.extension());
        artifacts.push(Artifact {
            file_name: file_name.clone(),
            format: Some(fmt),
            size: bytes.len() as u64,
            sha256: Some(myfonty_web::sha256_hex(&bytes)),
        });
        files.push((file_name, bytes));
    }
    artifacts.sort_by_key(|a| a.format);

    let fonts_only = artifacts.clone();
    let mut companions: Vec<(String, String)> = Vec::new();
    if cfg.web.css {
        companions.push((format!("{base}.css"), myfonty_web::css(&font, cfg, &fonts_only)?));
    }
    if cfg.web.specimen {
        companions.push((format!("{base}-specimen.html"), myfonty_web::specimen(&font, cfg, &fonts_only)?));
    }
    for (name, text) in companions {
        artifacts.push(Artifact {
            file_name: name.clone(),
            format: None,
            size: text.len() as u64,
            sha256: Some(myfonty_web::sha256_hex(text.as_bytes())),
        });
        files.push((name, text.into_bytes()));
    }
    let manifest = myfonty_web::manifest(&font, &artifacts)?;
    // The manifest cannot contain its own hash.
    artifacts.push(Artifact {
        file_name: MANIFEST_NAME.into(),
        format: None,
        size: manifest.len() as u64,
        sha256: None,
    });
    files.push((MANIFEST_NAME.into(), manifest.into_bytes()));

    let names: Vec<String> = files.iter().map(|(n, _)| n.clone()).collect();
    output::check_no_input_overwrite(cfg, &names)?;
    progress(sink, Stage::Write, 0, files.len(), "Writing files");
    let out = &cfg.output.dir;
    output::write_all(out, &files)?;

    progress(sink, Stage::Done, 1, 1, "Done");
    Ok(BuildReport {
        family: font.names.family.clone(),
        subfamily: font.subfamily(),
        version: cfg.names.version.clone(),
        new_version: None,
        glyph_count: font.glyphs.len(),
        output_dir: out.clone(),
        artifacts,
        diagnostics,
    })
}

/// Validate an existing font file (any sfnt: ttf/otf).
pub fn validate_file(path: &Path) -> Result<Vec<Diagnostic>> {
    let bytes = std::fs::read(path).map_err(|e| Error::io(path, e))?;
    Ok(myfonty_sfnt::validate(&bytes))
}
