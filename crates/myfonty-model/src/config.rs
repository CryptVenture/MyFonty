//! User configuration. One struct, loaded from `myfonty.toml`, JSON (desktop UI),
//! or built from CLI flags (flags only override fields). See docs/PLACEMENT.md.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::Format;

/// The project-file format this build of MyFonty reads and writes (see docs/PROJECT-FILE.md).
/// Files declaring a larger `format_version` are refused; older ones are migrated on load.
pub const CURRENT_FORMAT_VERSION: u32 = 1;

fn default_format_version() -> u32 {
    CURRENT_FORMAT_VERSION
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Version of the project-file format (`1`). Written on save; a file without it is version 1.
    #[serde(default = "default_format_version")]
    pub format_version: u32,
    /// Which MyFonty wrote the file (`"myfonty 0.1.0"`). Written on save, ignored on load.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generator: Option<String>,
    pub input: InputConfig,
    pub names: FontNames,
    pub style: StyleConfig,
    pub metrics: MetricsConfig,
    /// Side-bearing and kerning generation (see docs/SPACING.md).
    pub spacing: SpacingConfig,
    pub features: FeatureConfig,
    pub output: OutputConfig,
    pub web: WebConfig,
    /// Manual kerning pairs; they win over automatic kerning. TOML: `[[kerning]]`.
    pub kerning: Vec<KernOverride>,
    /// Per-glyph overrides keyed by the SVG file stem (e.g. `"U+0067"`, `"g"`).
    pub glyphs: BTreeMap<String, GlyphOverride>,
    /// Promote warnings to errors.
    pub strict: bool,
    /// Diagnostic codes (`"MF051"`) to silence: info and warning diagnostics with these codes are
    /// dropped from every report and never fail a `strict` build. Errors cannot be silenced.
    pub ignore: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            format_version: CURRENT_FORMAT_VERSION,
            generator: None,
            input: InputConfig::default(),
            names: FontNames::default(),
            style: StyleConfig::default(),
            metrics: MetricsConfig::default(),
            spacing: SpacingConfig::default(),
            features: FeatureConfig::default(),
            output: OutputConfig::default(),
            web: WebConfig::default(),
            kerning: Vec::new(),
            glyphs: BTreeMap::new(),
            strict: false,
            ignore: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct InputConfig {
    /// Folder containing the SVG glyphs.
    pub dir: PathBuf,
    pub recursive: bool,
    /// How to resolve two files mapping to the same codepoint.
    pub prefer: ConflictPolicy,
    /// Assign Private Use Area codepoints to glyphs that have no Unicode mapping.
    pub pua: bool,
    /// Resource limits applied to the (untrusted) SVG files.
    pub limits: Limits,
}

impl Default for InputConfig {
    fn default() -> Self {
        Self {
            dir: PathBuf::new(),
            recursive: false,
            prefer: ConflictPolicy::Error,
            pua: false,
            limits: Limits::default(),
        }
    }
}

/// Resource limits for reading untrusted SVG files. A file that exceeds one is skipped with a
/// warning diagnostic (`MF025`, `MF027`, `MF028`) and the build continues; too many files give the
/// error `MF026`. See docs/SECURITY.md.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    /// Largest accepted SVG file, in bytes (`MF025`).
    pub max_file_bytes: u64,
    /// Largest number of SVG files in one project (`MF026`).
    pub max_files: usize,
    /// Most path segments per glyph, counting strokes and dashes (`MF027`).
    pub max_points: usize,
    /// Most separate contours per glyph (`MF027`).
    pub max_contours: usize,
    /// Largest accepted absolute coordinate / viewBox value, in SVG user units (`MF028`).
    pub max_coordinate: f64,
    /// Deepest element nesting, including `<use>` expansion (`MF027`).
    pub max_depth: u32,
    /// Most elements after `<use>` / reference expansion (`MF027`).
    pub max_elements: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_file_bytes: 10 * 1024 * 1024,
            max_files: 20_000,
            max_points: 500_000,
            max_contours: 5_000,
            max_coordinate: 1e7,
            max_depth: 128,
            max_elements: 200_000,
        }
    }
}

impl Limits {
    /// Every limit must be positive (and the coordinate limit finite).
    pub fn check(&self) -> crate::Result<()> {
        let zero = |name: &str| Err(crate::Error::Config(format!("input.limits.{name} must be greater than 0")));
        if self.max_file_bytes == 0 {
            return zero("max_file_bytes");
        }
        if self.max_files == 0 {
            return zero("max_files");
        }
        if self.max_points == 0 {
            return zero("max_points");
        }
        if self.max_contours == 0 {
            return zero("max_contours");
        }
        if !(self.max_coordinate.is_finite() && self.max_coordinate > 0.0) {
            return Err(crate::Error::Config("input.limits.max_coordinate must be a positive, finite number".into()));
        }
        if self.max_depth == 0 {
            return zero("max_depth");
        }
        if self.max_elements == 0 {
            return zero("max_elements");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConflictPolicy {
    #[default]
    Error,
    First,
    Last,
    Largest,
}

/// Name-table inputs. Empty strings / `None` are derived (see `Font::resolved_names` in sfnt).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FontNames {
    pub family: String,
    /// Style/subfamily, e.g. "Regular", "Bold Italic". Derived from `style` when empty.
    pub subfamily: String,
    pub full_name: Option<String>,
    pub postscript_name: Option<String>,
    pub version: String,
    pub copyright: String,
    pub trademark: String,
    pub license: String,
    pub license_url: String,
    pub description: String,
    pub designer: String,
    pub designer_url: String,
    pub manufacturer: String,
    pub vendor_url: String,
    /// 4-char OS/2 achVendID.
    pub vendor_id: String,
}

impl Default for FontNames {
    fn default() -> Self {
        Self {
            family: "MyFont".into(),
            subfamily: String::new(),
            full_name: None,
            postscript_name: None,
            version: "1.000".into(),
            copyright: String::new(),
            trademark: String::new(),
            license: String::new(),
            license_url: String::new(),
            description: String::new(),
            designer: String::new(),
            designer_url: String::new(),
            manufacturer: String::new(),
            vendor_url: String::new(),
            vendor_id: "NONE".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StyleConfig {
    /// CSS/OS2 weight 1..=1000 (400 regular, 700 bold).
    pub weight: u16,
    /// OS/2 width class 1..=9 (5 = normal).
    pub width: u16,
    pub italic: bool,
    pub italic_angle: f32,
}

impl Default for StyleConfig {
    fn default() -> Self {
        Self { weight: 400, width: 5, italic: false, italic_angle: 0.0 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MetricsConfig {
    pub units_per_em: u16,
    /// Positive distance above the baseline.
    pub ascent: i16,
    /// Positive distance below the baseline.
    pub descent: i16,
    pub line_gap: i16,
    /// Target cap height in font units for `scale = auto`.
    pub cap_height: i16,
    pub scale: ScaleMode,
    pub vertical: VerticalMode,
    pub horizontal: HorizontalMode,
    /// `frame` vertical mode: baseline position as a fraction of viewBox height from the top.
    pub frame_baseline: f32,
    /// Font units added each side of the ink in `ink` horizontal mode.
    pub side_bearing: i16,
    /// Advance of the generated space glyph (font units); `None` = 25% em.
    pub space_width: Option<u16>,
    /// Max cubic->quadratic error (font units) for TrueType output.
    pub tolerance: f32,
}

impl Default for MetricsConfig {
    fn default() -> Self {
        Self {
            units_per_em: 1000,
            ascent: 800,
            descent: 200,
            line_gap: 0,
            cap_height: 700,
            scale: ScaleMode::Auto,
            vertical: VerticalMode::Auto,
            horizontal: HorizontalMode::Auto,
            frame_baseline: 0.8,
            side_bearing: 50,
            space_width: None,
            tolerance: 0.5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ScaleMode {
    #[default]
    Auto,
    /// Font units per SVG user unit.
    Fixed(f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VerticalMode {
    #[default]
    Auto,
    Frame,
    Tight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HorizontalMode {
    #[default]
    Auto,
    Ink,
    Frame,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FeatureConfig {
    /// Build `liga` from ligature files (`f_i.svg`).
    pub ligatures: bool,
    /// Expose `.ssNN` / `.alt` glyphs through GSUB.
    pub alternates: bool,
}

impl Default for FeatureConfig {
    fn default() -> Self {
        Self { ligatures: true, alternates: true }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OutputConfig {
    pub dir: PathBuf,
    /// File basename; defaults to `<family>-<subfamily>` sanitised.
    pub basename: Option<String>,
    pub formats: BTreeSet<Format>,
    /// Unix seconds for head.created/modified. `None` = `SOURCE_DATE_EPOCH` or now.
    pub timestamp: Option<i64>,
    /// After a successful build, increase `names.version` in the project (front ends apply it;
    /// `build()` itself never writes project files). See `myfonty_core::bump_version`.
    pub bump_version: BumpKind,
}

impl Default for OutputConfig {
    fn default() -> Self {
        Self {
            dir: PathBuf::from("dist"),
            basename: None,
            formats: [Format::Ttf, Format::Otf, Format::Woff, Format::Woff2].into(),
            timestamp: None,
            bump_version: BumpKind::None,
        }
    }
}

/// Which part of the font version to increase after a successful build.
/// `"1.234"` is major 1, minor 23, patch 4: `patch` -> `1.235`, `minor` -> `1.240`, `major` -> `2.000`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BumpKind {
    #[default]
    None,
    Patch,
    Minor,
    Major,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WebConfig {
    pub css: bool,
    pub specimen: bool,
    pub font_display: FontDisplay,
    /// Prefix for font URLs in the CSS (e.g. `/fonts/`). Empty = relative.
    pub url_prefix: String,
    /// Emit a `unicode-range` descriptor.
    pub unicode_range: bool,
}

impl Default for WebConfig {
    fn default() -> Self {
        Self {
            css: true,
            specimen: true,
            font_display: FontDisplay::Swap,
            url_prefix: String::new(),
            unicode_range: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FontDisplay {
    Auto,
    Block,
    #[default]
    Swap,
    Fallback,
    Optional,
}

/// Per-glyph overrides. All fields optional.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GlyphOverride {
    /// Force the mapping: `"U+0067"`, `"g"`, or a list for ligatures `"f_i"`.
    pub unicode: Option<String>,
    pub name: Option<String>,
    /// Do not include this file.
    pub ignore: bool,
    /// Advance override in font units.
    pub advance: Option<u16>,
    /// y of the ink bottom relative to the baseline in SVG units, y-up: negative = below the baseline.
    pub bottom: Option<f32>,
    /// Named placement class, see docs/PLACEMENT.md (`baseline`, `top-xheight`, `axis`, ...).
    pub align: Option<String>,
    /// Extra multiplier applied to the global scale.
    pub scale: Option<f32>,
    /// Left side bearing in font units; replaces the automatic value.
    pub lsb: Option<f32>,
    /// Right side bearing in font units; replaces the automatic value.
    pub rsb: Option<f32>,
}

/// How side bearings (the space either side of each glyph) and kerning pairs are produced.
/// Defaults give optically even spacing; see docs/SPACING.md.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SpacingConfig {
    /// `auto`: optical, area-based side bearings per glyph (best practice, default).
    /// `uniform`: the same `metrics.side_bearing` for every glyph (the old behaviour).
    /// `keep`: keep the designer's artboard bearings exactly (frame-mode artwork).
    pub mode: SpacingMode,
    /// Overall looseness multiplier for `auto` (1.0 = normal text, 1.2 = looser, 0.85 = tighter).
    pub looseness: f32,
    /// How far into concave shapes (the open side of `C`, `E`, `T`, `V`...) the spacing probe may
    /// reach, as a percentage of the x-height. Typical 10-25.
    pub depth: f32,
    /// Units added to BOTH side bearings of every glyph after auto-spacing (global tracking).
    pub tracking: i16,
    /// Generate pair kerning (GPOS `kern`) automatically.
    pub kerning: KerningMode,
    /// Automatic pairs smaller than this many units are dropped.
    pub kern_threshold: u16,
    /// Automatic pairs are clamped to this many units (0 = no clamp).
    pub kern_limit: u16,
}

impl Default for SpacingConfig {
    fn default() -> Self {
        Self {
            mode: SpacingMode::Auto,
            looseness: 1.0,
            depth: 15.0,
            tracking: 0,
            kerning: KerningMode::Auto,
            kern_threshold: 6,
            kern_limit: 300,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SpacingMode {
    #[default]
    Auto,
    Uniform,
    Keep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum KerningMode {
    #[default]
    Auto,
    /// No automatic kerning (manual `[[kerning]]` pairs are still written).
    Off,
}

/// A manual kerning pair. `left` / `right` accept anything a file stem accepts: a character
/// (`"A"`), `"U+0056"`, or a glyph name (`"period"`). `value` is in font units (negative = closer).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KernOverride {
    pub left: String,
    pub right: String,
    pub value: i16,
}

#[cfg(test)]
mod limits_tests {
    use super::*;

    #[test]
    fn limits_default_when_omitted_and_are_additive() {
        let cfg: Config = toml::from_str("[input]\ndir = \"x\"\n").unwrap();
        assert_eq!(cfg.input.limits, Limits::default());
        let cfg: Config = toml::from_str("[input.limits]\nmax_files = 7\n").unwrap();
        assert_eq!(cfg.input.limits.max_files, 7);
        assert_eq!(cfg.input.limits.max_file_bytes, 10 * 1024 * 1024);
        assert!(toml::from_str::<Config>("[input.limits]\nmax_filez = 7\n").is_err(), "unknown keys are errors");
    }

    #[test]
    fn limits_must_be_positive() {
        assert!(Limits::default().check().is_ok());
        for f in [
            |l: &mut Limits| l.max_file_bytes = 0,
            |l: &mut Limits| l.max_files = 0,
            |l: &mut Limits| l.max_points = 0,
            |l: &mut Limits| l.max_contours = 0,
            |l: &mut Limits| l.max_coordinate = 0.0,
            |l: &mut Limits| l.max_coordinate = f64::NAN,
            |l: &mut Limits| l.max_depth = 0,
            |l: &mut Limits| l.max_elements = 0,
        ] {
            let mut l = Limits::default();
            f(&mut l);
            assert!(matches!(l.check(), Err(crate::Error::Config(_))), "{l:?}");
        }
    }
}
