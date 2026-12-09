//! MyFonty facade. The CLI and the desktop app call ONLY this crate.
//!
//! * [`load_config`]  – read `myfonty.toml` / `.json`
//! * [`scan`]         – list files + resolved mappings (cheap; for the UI file table)
//! * [`preview`]      – parse geometry for on-screen glyph previews
//! * [`build`]        – produce every requested format on disk
//! * [`validate_file`]– structural check of an existing font

use std::path::{Path, PathBuf};

use rayon::prelude::*;
use serde::Serialize;

pub use myfonty_import::{Mapping, ScanEntry, ScanResult};
pub use myfonty_model::*;

/// Load a config file (TOML or JSON by extension). Relative `input.dir` / `output.dir`
/// are resolved against the config file's directory.
pub fn load_config(path: &Path) -> Result<Config> {
    let text = std::fs::read_to_string(path).map_err(|e| Error::io(path, e))?;
    let mut cfg: Config = match path.extension().and_then(|e| e.to_str()) {
        Some("json") => serde_json::from_str(&text).map_err(|e| Error::Config(e.to_string()))?,
        _ => toml::from_str(&text).map_err(|e| Error::Config(e.to_string()))?,
    };
    let base = path.parent().unwrap_or_else(|| Path::new("."));
    if cfg.input.dir.is_relative() {
        cfg.input.dir = base.join(&cfg.input.dir);
    }
    if cfg.output.dir.is_relative() {
        cfg.output.dir = base.join(&cfg.output.dir);
    }
    Ok(cfg)
}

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

/// Full pipeline: import -> sfnt -> web formats -> write files.
pub fn build(cfg: &Config, sink: &dyn ProgressSink) -> Result<BuildReport> {
    progress(sink, Stage::Import, 0, 1, "Importing SVG glyphs");
    let imported = myfonty_import::import(cfg, sink)?;
    let mut diagnostics = imported.diagnostics;
    fail_on_errors(cfg, &diagnostics)?;
    let font = imported.font;
    let base = font.file_basename(cfg.output.basename.as_deref());

    let wants = |f: Format| cfg.output.formats.contains(&f);
    let need_ttf = wants(Format::Ttf) || wants(Format::Woff) || wants(Format::Woff2) || wants(Format::Eot);
    let need_otf = wants(Format::Otf);

    // Encode sfnt flavours in parallel (DRY: one table-driven list of encoders).
    progress(sink, Stage::Build, 0, 2, "Building font tables");
    let (ttf, otf) = rayon::join(
        || need_ttf.then(|| myfonty_sfnt::build_ttf(&font)).transpose(),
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

    progress(sink, Stage::Write, 0, encoded.len(), "Writing files");
    let out = &cfg.output.dir;
    std::fs::create_dir_all(out).map_err(|e| Error::io(out, e))?;
    let mut artifacts = Vec::new();
    let write = |name: &str, bytes: &[u8]| -> Result<u64> {
        let p = out.join(name);
        std::fs::write(&p, bytes).map_err(|e| Error::io(p, e))?;
        Ok(bytes.len() as u64)
    };
    for r in encoded {
        let (fmt, bytes) = r?;
        let file_name = format!("{base}.{}", fmt.extension());
        let size = write(&file_name, &bytes)?;
        artifacts.push(Artifact { file_name, format: Some(fmt), size, sha256: Some(myfonty_web::sha256_hex(&bytes)) });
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
        let size = write(&name, text.as_bytes())?;
        artifacts.push(Artifact {
            file_name: name,
            format: None,
            size,
            sha256: Some(myfonty_web::sha256_hex(text.as_bytes())),
        });
    }
    let manifest = myfonty_web::manifest(&font, &artifacts)?;
    let size = write("myfonty.json", manifest.as_bytes())?;
    // The manifest cannot contain its own hash.
    artifacts.push(Artifact { file_name: "myfonty.json".into(), format: None, size, sha256: None });

    progress(sink, Stage::Done, 1, 1, "Done");
    Ok(BuildReport {
        family: font.names.family.clone(),
        subfamily: font.subfamily(),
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
