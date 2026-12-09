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
    /// Extra weights besides the base master (`input.dir` at `style.weight`). Empty = a normal
    /// single-style font. TOML: `[[masters]]`. See docs/WEIGHTS.md.
    pub masters: Vec<MasterConfig>,
    /// Extra named instances (weights between the masters). TOML: `[[instances]]`.
    pub instances: Vec<InstanceConfig>,
    /// Variable-font output switches (only used when there are masters).
    pub variable: VariableConfig,
    /// How weights without drawings are synthesized from the base master.
    pub synthesis: SynthConfig,
    /// An optional italic companion (drawn, synthesized or mixed) for every weight. See docs/ITALICS.md.
    pub italic: ItalicConfig,
    /// Distribution package (a zip of the build with licence and readme). See docs/PACKAGING.md.
    pub package: PackageConfig,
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
            masters: Vec::new(),
            instances: Vec::new(),
            variable: VariableConfig::default(),
            synthesis: SynthConfig::default(),
            italic: ItalicConfig::default(),
            package: PackageConfig::default(),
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
    /// Mark the base font ITSELF as italic (your drawings already are italic). This is not the
    /// switch for an italic companion; see `[italic]`.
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

/// Which licence text goes into the distribution package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LicenseChoice {
    /// Recognise `names.license` / `names.license_url` (OFL, Apache-2.0, MIT, CC0); anything else
    /// that is long enough to be a licence text is written as is; otherwise a note says none was set.
    #[default]
    Auto,
    /// SIL Open Font License 1.1, filled in with `names.copyright` and the reserved font name.
    Ofl,
    Apache2,
    Mit,
    Cc0,
    /// Do not add a licence file (the package then says so in its README).
    None,
}

/// The distribution package: one zip in the output folder with every built file, the licence, a
/// readme and checksums, ready to hand to users.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PackageConfig {
    /// Write the zip after a successful build.
    pub enabled: bool,
    /// Zip base name (no extension); default `<family>-<version>` sanitised.
    pub name: Option<String>,
    pub license: LicenseChoice,
    /// A licence text file to include instead of a built-in one (relative to the project file).
    pub license_file: Option<PathBuf>,
    /// Write a README.txt (fonts, styles, formats, web usage, licence, version).
    pub readme: bool,
    /// Add SHA-256 checksums of every file in the package.
    pub checksums: bool,
    /// Extra files to include at the top of the package (FONTLOG.txt, OFL-FAQ, ...).
    pub extra: Vec<PathBuf>,
}

impl Default for PackageConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            name: None,
            license: LicenseChoice::Auto,
            license_file: None,
            readme: true,
            checksums: true,
            extra: Vec::new(),
        }
    }
}

/// One extra weight of the family. With `dir` it is drawn by the designer (a folder of SVGs with the
/// same file names as the base folder); without `dir` MyFonty synthesizes it from the base master.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MasterConfig {
    /// Style name, e.g. "Light", "Bold" (used for the instance and static file names).
    pub name: String,
    /// Weight on the `wght` axis, 1..=1000 (400 regular, 700 bold). Must differ from every other master.
    pub weight: u16,
    /// Folder of SVG glyphs for this weight; relative paths resolve against the project file.
    /// `None` = synthesize this weight from the base master.
    pub dir: Option<PathBuf>,
    /// Synthesized masters only: stem growth in font units per side, overriding the automatic value.
    pub grow: Option<f32>,
}

impl Default for MasterConfig {
    fn default() -> Self {
        Self { name: String::new(), weight: 400, dir: None, grow: None }
    }
}

/// A named point on the weight axis that gets its own entry in the variable font and (optionally)
/// its own static font file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct InstanceConfig {
    pub name: String,
    pub weight: u16,
}

impl Default for InstanceConfig {
    fn default() -> Self {
        Self { name: String::new(), weight: 400 }
    }
}

/// Variable-font switches. With no masters nothing here matters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VariableConfig {
    /// Write the variable font (`<base>-VF.ttf`, and WOFF/WOFF2 of it when those formats are on).
    pub enabled: bool,
    /// Also write one static font per instance (every master and every `[[instances]]` entry),
    /// in each selected format.
    pub static_instances: bool,
}

impl Default for VariableConfig {
    fn default() -> Self {
        Self { enabled: true, static_instances: true }
    }
}

/// How the corners of a grown (or shrunk) outline are finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CornerStyle {
    /// Keep sharp corners up to `miter_limit`, then bevel (right for geometric / sharp designs).
    #[default]
    Miter,
    /// Round every convex corner.
    Round,
    Bevel,
}

/// Weight synthesis: grows or thins the base outlines with the point structure preserved, so the
/// results interpolate with the base. See docs/WEIGHTS.md.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SynthConfig {
    /// Scales the automatic growth (1.0 = calibrated so stems change by the weight difference).
    pub strength: f32,
    /// How much less horizontal strokes change than vertical ones (0 = equal, 1 = horizontals
    /// unchanged). `None` = measured from the base (H crossbar vs stem).
    pub contrast: Option<f32>,
    pub corners: CornerStyle,
    /// Miter limit for `corners = "miter"` (ratio, >= 1).
    pub miter_limit: f32,
    /// Keep baseline, x-height and cap-height where they are (counter-scale vertically) instead of
    /// letting heavier weights grow taller.
    pub keep_heights: bool,
    /// Recompute optical side bearings and kerning for each synthesized weight.
    pub respace: bool,
    /// When no `[[masters]]` are listed, synthesize the standard weights (Light 300 to Black 900)
    /// around `style.weight` automatically. Listed `[[masters]]` always win. Off by default.
    pub auto_weights: bool,
    /// With `auto_weights`: measure how heavy the drawing really is and build the family around
    /// that weight when it disagrees with `style.weight` by 150 or more (a bold drawing declared as
    /// 400 would otherwise give extreme Bold and Black). Off by default: `style.weight` is yours.
    pub detect_weight: bool,
    /// With `auto_weights`: only make the standard weights this design can reach faithfully
    /// (counters stay open, strokes stay intact); the others are dropped with a diagnostic. Turn
    /// off for the full Light-to-Black list whatever the geometry allows.
    pub limit_range: bool,
}

impl Default for SynthConfig {
    fn default() -> Self {
        Self {
            strength: 1.0,
            contrast: None,
            corners: CornerStyle::Miter,
            miter_limit: 4.0,
            keep_heights: true,
            respace: true,
            auto_weights: false,
            detect_weight: false,
            limit_range: true,
        }
    }
}

/// Accepted `italic.angle` range, degrees of lean to the right (negative = backslant, 0 = no slant added).
pub const ITALIC_ANGLE_RANGE: std::ops::RangeInclusive<f32> = -30.0..=30.0;
/// Default `italic.angle`: the usual slant of an oblique roman.
pub const DEFAULT_ITALIC_ANGLE: f32 = 12.0;

/// The italic companion of the family: an italic (or oblique) version of every weight, made from
/// the upright outlines, from a folder of drawn italic glyphs, or both (per glyph: drawn where the
/// folder has the glyph, synthesized where it does not). Off by default. Not to be confused with
/// `style.italic`, which only marks the base font itself as italic.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ItalicConfig {
    /// Build the italic companion: `<Family>-Italic`, `<Family>-BoldItalic`, ... and a variable
    /// italic font when the family has weights.
    pub enabled: bool,
    /// Lean in degrees, positive = to the right (`post.italicAngle` becomes the negative). It is the
    /// slant ADDED to the synthesized glyphs (0 adds none: right for fonts that already lean, such
    /// as scripts) and the lean that describes the drawn ones. Range -30..=30.
    pub angle: f32,
    /// Folder of drawn italic glyphs (same file naming as the upright folder); relative paths
    /// resolve against the project file. Glyphs it lacks are synthesized from the upright ones.
    pub dir: Option<PathBuf>,
    /// Synthesized glyphs only: widen vertical strokes slightly so the slanted stems keep the
    /// upright stems' perpendicular thickness (a shear thins them by `cos(angle)`).
    pub compensate: bool,
}

impl Default for ItalicConfig {
    fn default() -> Self {
        Self { enabled: false, angle: DEFAULT_ITALIC_ANGLE, dir: None, compensate: true }
    }
}

impl ItalicConfig {
    /// Value checks that need no file system (the folder is checked where it is read).
    /// `style_italic` is `style.italic`: a base font already marked italic cannot get a companion.
    pub fn check(&self, style_italic: bool) -> crate::Result<()> {
        if !self.enabled {
            return Ok(());
        }
        if !(self.angle.is_finite() && ITALIC_ANGLE_RANGE.contains(&self.angle)) {
            return Err(crate::Error::Config(format!(
                "italic.angle must be between {} and {} degrees (got {})",
                ITALIC_ANGLE_RANGE.start(),
                ITALIC_ANGLE_RANGE.end(),
                self.angle
            )));
        }
        if style_italic {
            return Err(crate::Error::Config(
                "italic.enabled makes an italic companion of an upright family, but style.italic marks the base \
                 font itself as italic; turn one of them off"
                    .into(),
            ));
        }
        if self.dir.as_ref().is_some_and(|d| d.as_os_str().is_empty()) {
            return Err(crate::Error::Config(
                "italic.dir must not be empty (omit it to synthesize every glyph)".into(),
            ));
        }
        Ok(())
    }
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

#[cfg(test)]
mod italic_tests {
    use super::*;

    #[test]
    fn italic_is_off_by_default_and_the_section_is_optional() {
        let cfg = Config::default();
        assert!(!cfg.italic.enabled && cfg.italic.dir.is_none() && cfg.italic.compensate);
        assert_eq!(cfg.italic.angle, DEFAULT_ITALIC_ANGLE);
        let cfg: Config = toml::from_str("[input]\ndir = \"x\"\n").unwrap();
        assert!(!cfg.italic.enabled);
        let cfg: Config = toml::from_str("[italic]\nenabled = true\nangle = -6.5\ndir = \"it\"\n").unwrap();
        assert_eq!((cfg.italic.enabled, cfg.italic.angle), (true, -6.5));
        assert_eq!(cfg.italic.dir.as_deref(), Some(std::path::Path::new("it")));
        assert!(toml::from_str::<Config>("[italic]\nangel = 3\n").is_err(), "unknown keys are errors");
        let json = serde_json::to_string(&Config::default()).unwrap();
        assert_eq!(serde_json::from_str::<Config>(&json).unwrap().italic, ItalicConfig::default());
    }

    #[test]
    fn italic_settings_are_checked_only_when_enabled() {
        let on = ItalicConfig { enabled: true, ..Default::default() };
        assert!(on.check(false).is_ok());
        for angle in [0.0, -30.0, 30.0, 12.5, -0.1] {
            assert!(ItalicConfig { angle, ..on.clone() }.check(false).is_ok(), "{angle}");
        }
        for angle in [30.1, -31.0, f32::NAN, f32::INFINITY] {
            assert!(ItalicConfig { angle, ..on.clone() }.check(false).is_err(), "{angle}");
        }
        let e = on.check(true).unwrap_err().to_string();
        assert!(e.contains("style.italic") && e.contains("italic.enabled"), "{e}");
        assert!(ItalicConfig { dir: Some("".into()), ..on.clone() }.check(false).is_err());
        // an off section is never an error, whatever it holds
        let off = ItalicConfig { enabled: false, angle: 99.0, ..Default::default() };
        assert!(off.check(true).is_ok());
    }
}
