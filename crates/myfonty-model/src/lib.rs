//! Shared data model for MyFonty. No I/O, no font logic — only types every crate agrees on.

mod config;
mod font;

pub use config::*;
pub use font::*;
pub use kurbo; // re-exported so downstream crates use the exact same kurbo version

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Output formats. `Ord` so config sets / build order are deterministic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Ttf,
    Otf,
    Woff,
    Woff2,
    Eot,
    Svg,
}

impl Format {
    pub const ALL: [Format; 6] = [Format::Ttf, Format::Otf, Format::Woff, Format::Woff2, Format::Eot, Format::Svg];

    pub fn extension(self) -> &'static str {
        match self {
            Format::Ttf => "ttf",
            Format::Otf => "otf",
            Format::Woff => "woff",
            Format::Woff2 => "woff2",
            Format::Eot => "eot",
            Format::Svg => "svg",
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Format::Ttf => "font/ttf",
            Format::Otf => "font/otf",
            Format::Woff => "font/woff",
            Format::Woff2 => "font/woff2",
            Format::Eot => "application/vnd.ms-fontobject",
            Format::Svg => "image/svg+xml",
        }
    }

    /// Value for the CSS `format()` hint.
    pub fn css_format(self) -> &'static str {
        match self {
            Format::Ttf => "truetype",
            Format::Otf => "opentype",
            Format::Woff => "woff",
            Format::Woff2 => "woff2",
            Format::Eot => "embedded-opentype",
            Format::Svg => "svg",
        }
    }
}

impl std::str::FromStr for Format {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        Format::ALL
            .into_iter()
            .find(|f| f.extension().eq_ignore_ascii_case(s))
            .ok_or_else(|| Error::Config(format!("unknown format `{s}` (expected ttf, otf, woff, woff2, eot, svg)")))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Info,
    Warning,
    Error,
}

/// A non-fatal (or fatal, if `Error`) finding. Stable `code`s are listed in docs/ARCHITECTURE.md.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub severity: Severity,
    /// Stable identifier, e.g. `MF011`.
    pub code: String,
    pub message: String,
    pub file: Option<PathBuf>,
    pub glyph: Option<String>,
}

impl Diagnostic {
    pub fn new(severity: Severity, code: &str, message: impl Into<String>) -> Self {
        Self { severity, code: code.into(), message: message.into(), file: None, glyph: None }
    }
    pub fn info(code: &str, message: impl Into<String>) -> Self {
        Self::new(Severity::Info, code, message)
    }
    pub fn warning(code: &str, message: impl Into<String>) -> Self {
        Self::new(Severity::Warning, code, message)
    }
    pub fn error(code: &str, message: impl Into<String>) -> Self {
        Self::new(Severity::Error, code, message)
    }
    pub fn with_file(mut self, f: impl Into<PathBuf>) -> Self {
        self.file = Some(f.into());
        self
    }
    pub fn with_glyph(mut self, g: impl Into<String>) -> Self {
        self.glyph = Some(g.into());
        self
    }
}

/// A file produced by a build (font, CSS, specimen, manifest).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Artifact {
    /// File name relative to the output directory.
    pub file_name: String,
    /// `None` for non-font artifacts (css, html, json).
    pub format: Option<Format>,
    pub size: u64,
    /// Lowercase hex SHA-256 of the file contents, when the build recorded it
    /// (`myfonty_web::sha256_hex`). Listed in the manifest when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// Multi-weight builds: the instance (style) name of a static font, e.g. `"Light"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    /// Multi-weight builds: true for the variable font (and its WOFF/WOFF2 conversions).
    #[serde(default, skip_serializing_if = "is_false")]
    pub variable: bool,
    /// Multi-weight builds: weight of a static instance font (`None` for the variable font and for
    /// ordinary single-weight builds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<u16>,
    /// True for the files of the italic companion (static italic instances and the italic variable
    /// font). Their `instance` is still the upright style name (`"Bold"`), so a front end can pair
    /// each italic with its upright weight.
    #[serde(default, skip_serializing_if = "is_false")]
    pub italic: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Build stages reported to a [`ProgressSink`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stage {
    Scan,
    Import,
    Build,
    Encode,
    Validate,
    Write,
    Done,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressEvent {
    pub stage: Stage,
    pub current: usize,
    pub total: usize,
    pub message: String,
}

/// Library code reports progress through this; front ends decide how to render it.
pub trait ProgressSink: Send + Sync {
    fn emit(&self, event: ProgressEvent);
}

pub struct NullSink;
impl ProgressSink for NullSink {
    fn emit(&self, _: ProgressEvent) {}
}

impl<F: Fn(ProgressEvent) + Send + Sync> ProgressSink for F {
    fn emit(&self, e: ProgressEvent) {
        self(e)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid configuration: {0}")]
    Config(String),
    #[error("{path}: {message}")]
    Svg { path: PathBuf, message: String },
    #[error("font build failed: {0}")]
    Build(String),
    #[error("{0} is not implemented yet")]
    NotImplemented(&'static str),
    #[error("{} error(s) found", .0.len())]
    Diagnostics(Vec<Diagnostic>),
}

impl Error {
    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Error::Io { path: path.into(), source }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrips_toml_and_json() {
        let cfg = Config::default();
        let t = toml::to_string(&cfg).unwrap();
        assert_eq!(toml::from_str::<Config>(&t).unwrap(), cfg);
        let j = serde_json::to_string(&cfg).unwrap();
        assert_eq!(serde_json::from_str::<Config>(&j).unwrap(), cfg);
    }

    #[test]
    fn partial_toml_uses_defaults() {
        let cfg: Config = toml::from_str("[names]\nfamily = \"WebVentures\"\n").unwrap();
        assert_eq!(cfg.names.family, "WebVentures");
        assert_eq!(cfg.metrics.units_per_em, 1000);
    }

    #[test]
    fn format_parse() {
        assert_eq!("WOFF2".parse::<Format>().unwrap(), Format::Woff2);
        assert!("exe".parse::<Format>().is_err());
    }
}
