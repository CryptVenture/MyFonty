//! User configuration. One struct, loaded from `myfonty.toml`, JSON (desktop UI),
//! or built from CLI flags (flags only override fields). See docs/PLACEMENT.md.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::Format;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub input: InputConfig,
    pub names: FontNames,
    pub style: StyleConfig,
    pub metrics: MetricsConfig,
    pub features: FeatureConfig,
    pub output: OutputConfig,
    pub web: WebConfig,
    /// Per-glyph overrides keyed by the SVG file stem (e.g. `"U+0067"`, `"g"`).
    pub glyphs: BTreeMap<String, GlyphOverride>,
    /// Promote warnings to errors.
    pub strict: bool,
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
}

impl Default for InputConfig {
    fn default() -> Self {
        Self { dir: PathBuf::new(), recursive: false, prefer: ConflictPolicy::Error, pua: false }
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
}

impl Default for OutputConfig {
    fn default() -> Self {
        Self {
            dir: PathBuf::from("dist"),
            basename: None,
            formats: [Format::Ttf, Format::Otf, Format::Woff, Format::Woff2].into(),
            timestamp: None,
        }
    }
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
}
