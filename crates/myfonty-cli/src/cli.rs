//! Command line definition (clap). Contains no behaviour: flags are mapped onto
//! `myfonty_model::Config` by [`crate::overrides`].
//!
//! Doc comments on args are the `--help` text, so placeholders like `<family>-<style>` stay literal.
#![allow(rustdoc::invalid_html_tags)]

use std::path::PathBuf;

use clap::builder::{PossibleValuesParser, TypedValueParser};
use clap::{Args, Parser, Subcommand, ValueHint};
use clap_complete::Shell;
use myfonty_core::{
    DEPTH_RANGE, LOOSENESS_RANGE, ProjectFormat, SYNTH_MITER_RANGE, SYNTH_STRENGTH_RANGE, WEIGHT_RANGE,
};
use myfonty_model::{
    BumpKind, ConflictPolicy, CornerStyle, FontDisplay, Format, HorizontalMode, InstanceConfig, KernOverride,
    KerningMode, LicenseChoice, MasterConfig, ScaleMode, SpacingMode, VerticalMode,
};
use serde::de::IntoDeserializer;
use serde::de::value::{Error as DeError, StrDeserializer};

/// Name of the project file looked up in the working directory.
pub const CONFIG_FILE: &str = "myfonty.toml";

/// Project file names looked up automatically, in order (see docs/PROJECT-FILE.md).
pub const PROJECT_FILE_NAMES: [&str; 2] = ["myfonty.toml", "myfonty.json"];

pub const LONG_VERSION: &str = concat!(
    env!("CARGO_PKG_VERSION"),
    " (",
    env!("MYFONTY_GIT"),
    ", ",
    env!("MYFONTY_TARGET"),
    ", ",
    env!("MYFONTY_PROFILE"),
    ")"
);

const ABOUT_EXIT_CODES: &str = "\
Exit codes:
  0  success
  1  build or validation errors (diagnostics with severity `error`, or warnings with --strict)
  2  usage or configuration error (bad flag, bad project file, missing DIR)
  3  I/O error (missing config or font file, unreadable input folder, unwritable output)

`--quiet` hides progress and warnings only: errors, and the diagnostics that made a build fail
(including warnings promoted by --strict), are always printed.

Colour follows NO_COLOR / CLICOLOR and is disabled when output is not a terminal.
Machine output: --json prints the result on stdout; human logs always go to stderr.";

#[derive(Debug, Parser)]
#[command(
    name = "myfonty",
    version = LONG_VERSION,
    about = "Turn a folder of SVG glyphs into TTF, OTF, WOFF, WOFF2, EOT and SVG fonts",
    after_long_help = ABOUT_EXIT_CODES,
    arg_required_else_help = false,
    propagate_version = true
)]
pub struct Cli {
    /// Only print errors (and `--json` output).
    #[arg(short, long, global = true, conflicts_with = "verbose")]
    pub quiet: bool,

    /// More detail: info diagnostics and per-stage progress (repeatable).
    #[arg(short, long, global = true, action = clap::ArgAction::Count)]
    pub verbose: u8,

    /// When to use colour.
    #[arg(long, global = true, value_name = "WHEN", default_value = "auto", value_parser = ["auto", "always", "never"])]
    pub color: String,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Build font files from a folder of SVGs (the default headless pipeline).
    Build(BuildArgs),
    /// List the SVG files and how each name maps to a codepoint / ligature.
    Scan(ScanArgs),
    /// Structurally validate existing font files.
    Validate(ValidateArgs),
    /// Write a commented myfonty.toml template.
    Init(InitArgs),
    /// Guided prompts that propose settings from the folder, then save and build.
    #[command(visible_alias = "interactive")]
    Wizard(WizardArgs),
    /// Print names, metrics, glyph count and tables of a font file.
    Info(InfoArgs),
    /// Zip an existing build (fonts, web files, licence, README, checksums) without rebuilding.
    Package(PackageArgs),
    /// List the standard licences MyFonty knows (ids for `--package-license`, texts for names.license).
    Licenses(LicensesArgs),
    /// Inspect, convert and migrate project files (myfonty.toml / .json / .myfonty).
    Project(ProjectArgs),
    /// Install the built fonts for the current user (macOS, Windows, Linux; no admin rights).
    Install(crate::cmd::install::InstallArgs),
    /// Remove fonts that `myfonty install` installed (only those files).
    Uninstall(crate::cmd::install::UninstallArgs),
    /// Generate shell completions on stdout.
    Completions {
        /// Target shell.
        shell: Shell,
    },
    /// Generate man pages (stdout, or files with --out).
    Man {
        /// Write `myfonty.1`, `myfonty-build.1`, ... into this directory.
        #[arg(long, value_name = "DIR", value_hint = ValueHint::DirPath)]
        out: Option<PathBuf>,
    },
}

#[derive(Debug, Args)]
pub struct BuildArgs {
    /// Folder containing the SVG glyphs (overrides `input.dir`).
    #[arg(value_name = "DIR", value_hint = ValueHint::DirPath)]
    pub dir: Option<PathBuf>,

    /// Project file (default: ./myfonty.toml, or DIR/myfonty.toml, when present).
    #[arg(short, long, value_name = "FILE", value_hint = ValueHint::FilePath)]
    pub config: Option<PathBuf>,

    #[command(flatten)]
    pub cfg: ConfigArgs,

    /// Print the BuildReport as JSON on stdout.
    #[arg(long)]
    pub json: bool,

    /// After a successful build, increase the font version (patch +0.001, minor +0.010, major
    /// +1.000) and save it to the project file the configuration was loaded from.
    #[arg(long, value_name = "KIND", conflicts_with = "watch", value_parser = enum_parser::<BumpKind>(&["none", "patch", "minor", "major"]))]
    pub bump_version: Option<BumpKind>,

    /// Rebuild whenever an SVG or the config file changes (polls mtimes; Ctrl-C to stop).
    #[arg(long)]
    pub watch: bool,

    /// Polling interval for --watch, in milliseconds.
    #[arg(long, value_name = "MS", default_value_t = 500, hide = true)]
    pub poll_interval: u64,

    #[command(flatten)]
    pub install: crate::cmd::install::BuildInstall,
}

#[derive(Debug, Args)]
pub struct ScanArgs {
    /// Folder containing the SVG glyphs.
    #[arg(value_name = "DIR", value_hint = ValueHint::DirPath)]
    pub dir: Option<PathBuf>,

    /// Project file (default: ./myfonty.toml when present).
    #[arg(short, long, value_name = "FILE", value_hint = ValueHint::FilePath)]
    pub config: Option<PathBuf>,

    #[command(flatten)]
    pub cfg: ConfigArgs,

    /// Print the ScanResult as JSON on stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ValidateArgs {
    /// Font files to check.
    #[arg(required = true, value_name = "FONT", value_hint = ValueHint::FilePath)]
    pub fonts: Vec<PathBuf>,

    /// Treat warnings as failures.
    #[arg(long)]
    pub strict: bool,

    /// Print per-file results as JSON on stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct InfoArgs {
    /// Font file (TTF/OTF; WOFF/WOFF2 headers only).
    #[arg(value_name = "FONT", value_hint = ValueHint::FilePath)]
    pub font: PathBuf,

    /// Print as JSON on stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct PackageArgs {
    /// Project file, or the project / output folder to package (default: ./myfonty.toml).
    #[arg(value_name = "DIR|CONFIG", value_hint = ValueHint::AnyPath)]
    pub path: Option<PathBuf>,

    #[command(flatten)]
    pub cfg: ConfigArgs,

    /// Print the BuildReport (with the zip) as JSON on stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct LicensesArgs {
    /// Print the catalog as JSON on stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct InitArgs {
    /// Directory to write myfonty.toml (or myfonty.json) into, created if needed. A path ending
    /// in .toml, .json or .myfonty is used as the project file itself.
    #[arg(value_name = "DIR|FILE", default_value = ".", value_hint = ValueHint::AnyPath)]
    pub dir: PathBuf,

    /// Overwrite an existing project file.
    #[arg(long)]
    pub force: bool,

    /// Print the template on stdout instead of writing a file.
    #[arg(long)]
    pub stdout: bool,

    #[command(flatten)]
    pub cfg: ConfigArgs,
}

#[derive(Debug, Args)]
pub struct ProjectArgs {
    #[command(subcommand)]
    pub command: ProjectCommand,
}

#[derive(Debug, Subcommand)]
pub enum ProjectCommand {
    /// Print the resolved configuration of a project file and review its metadata.
    Show(ProjectShowArgs),
    /// Convert a project file between TOML and JSON (by file extension).
    Convert(ProjectConvertArgs),
    /// Rewrite a project file in the current format version, keeping a .bak copy.
    Migrate(ProjectMigrateArgs),
}

#[derive(Debug, Args)]
pub struct ProjectShowArgs {
    /// Project file (.toml, .json or .myfonty).
    #[arg(value_name = "FILE", value_hint = ValueHint::FilePath)]
    pub file: PathBuf,

    /// Print the resolved configuration and the metadata advice as JSON on stdout.
    #[arg(long)]
    pub json: bool,

    /// Exit 1 when the metadata review has warnings.
    #[arg(long)]
    pub strict: bool,
}

#[derive(Debug, Args)]
pub struct ProjectConvertArgs {
    /// Existing project file.
    #[arg(value_name = "FROM", value_hint = ValueHint::FilePath)]
    pub from: PathBuf,

    /// New project file; its extension (.toml, .json, .myfonty) picks the format.
    #[arg(value_name = "TO", value_hint = ValueHint::FilePath)]
    pub to: PathBuf,

    /// Overwrite TO when it exists.
    #[arg(long)]
    pub force: bool,
}

#[derive(Debug, Args)]
pub struct ProjectMigrateArgs {
    /// Project file to bring up to the current format version.
    #[arg(value_name = "FILE", value_hint = ValueHint::FilePath)]
    pub file: PathBuf,
}

#[derive(Debug, Args)]
pub struct WizardArgs {
    /// Folder containing the SVG glyphs (default: current directory).
    #[arg(value_name = "DIR", value_hint = ValueHint::DirPath)]
    pub dir: Option<PathBuf>,

    /// Where to save the project file (default: DIR/myfonty.toml).
    #[arg(short, long, value_name = "FILE", value_hint = ValueHint::FilePath)]
    pub config: Option<PathBuf>,
}

/// Every flag here only *overrides* a field of `Config`; unset flags leave the value loaded
/// from `myfonty.toml` (or the default) untouched. Boolean settings come as a `--x` /
/// `--no-x` pair.
#[derive(Debug, Args, Default, Clone)]
pub struct ConfigArgs {
    // ---- input ----------------------------------------------------------------------------
    /// Also scan sub-folders.
    #[arg(long, help_heading = "Input", overrides_with = "no_recursive")]
    pub recursive: bool,
    #[arg(long, hide = true, overrides_with = "recursive")]
    pub no_recursive: bool,
    /// How to resolve two files mapping to one codepoint.
    #[arg(long, value_name = "POLICY", help_heading = "Input", value_parser = enum_parser::<ConflictPolicy>(&["error", "first", "last", "largest"]))]
    pub prefer: Option<ConflictPolicy>,
    /// Assign Private Use Area codepoints to unmapped glyphs.
    #[arg(long, help_heading = "Input", overrides_with = "no_pua")]
    pub pua: bool,
    #[arg(long, hide = true, overrides_with = "pua")]
    pub no_pua: bool,

    // ---- names ----------------------------------------------------------------------------
    /// Family name.
    #[arg(long, help_heading = "Names")]
    pub family: Option<String>,
    /// Style / subfamily name, e.g. "Bold Italic" (default: derived from weight + italic).
    #[arg(long, help_heading = "Names")]
    pub style: Option<String>,
    /// Full font name (name ID 4).
    #[arg(long, help_heading = "Names")]
    pub full_name: Option<String>,
    /// PostScript name (name ID 6).
    #[arg(long, help_heading = "Names")]
    pub postscript_name: Option<String>,
    /// Font version string, e.g. "1.000" (`--version` shows the tool version).
    #[arg(long = "font-version", value_name = "VERSION", help_heading = "Names")]
    pub font_version: Option<String>,
    /// Copyright notice.
    #[arg(long, help_heading = "Names")]
    pub copyright: Option<String>,
    /// Trademark notice.
    #[arg(long, help_heading = "Names")]
    pub trademark: Option<String>,
    /// License description.
    #[arg(long, help_heading = "Names")]
    pub license: Option<String>,
    /// License URL.
    #[arg(long, help_heading = "Names")]
    pub license_url: Option<String>,
    /// Font description.
    #[arg(long, help_heading = "Names")]
    pub description: Option<String>,
    /// Designer name.
    #[arg(long, help_heading = "Names")]
    pub designer: Option<String>,
    /// Designer URL.
    #[arg(long, help_heading = "Names")]
    pub designer_url: Option<String>,
    /// Manufacturer name.
    #[arg(long, help_heading = "Names")]
    pub manufacturer: Option<String>,
    /// Vendor URL.
    #[arg(long, help_heading = "Names")]
    pub vendor_url: Option<String>,
    /// Four-character OS/2 vendor ID.
    #[arg(long, value_name = "TAG", help_heading = "Names")]
    pub vendor_id: Option<String>,

    // ---- style ----------------------------------------------------------------------------
    /// Weight class 1..=1000 (400 regular, 700 bold).
    #[arg(long, value_name = "N", help_heading = "Style", value_parser = clap::value_parser!(u16).range(1..=1000))]
    pub weight: Option<u16>,
    /// Width class 1..=9 (5 = normal).
    #[arg(long, value_name = "N", help_heading = "Style", value_parser = clap::value_parser!(u16).range(1..=9))]
    pub width: Option<u16>,
    /// Mark the font italic.
    #[arg(long, help_heading = "Style", overrides_with = "no_italic")]
    pub italic: bool,
    #[arg(long, hide = true, overrides_with = "italic")]
    pub no_italic: bool,
    /// Italic angle in degrees (counter-clockwise from vertical, usually negative).
    #[arg(long, value_name = "DEG", help_heading = "Style", allow_negative_numbers = true)]
    pub italic_angle: Option<f32>,

    // ---- metrics --------------------------------------------------------------------------
    /// Units per em.
    #[arg(long, value_name = "N", help_heading = "Metrics", value_parser = clap::value_parser!(u16).range(16..=16384))]
    pub upem: Option<u16>,
    /// Ascent above the baseline, in font units.
    #[arg(long, value_name = "UNITS", help_heading = "Metrics")]
    pub ascent: Option<i16>,
    /// Descent below the baseline (positive), in font units.
    #[arg(long, value_name = "UNITS", help_heading = "Metrics")]
    pub descent: Option<i16>,
    /// Extra line gap, in font units.
    #[arg(long, value_name = "UNITS", help_heading = "Metrics")]
    pub line_gap: Option<i16>,
    /// Target cap height in font units (used by `--scale auto`).
    #[arg(long, value_name = "UNITS", help_heading = "Metrics")]
    pub cap_height: Option<i16>,
    /// `auto`, or a fixed number of font units per SVG user unit.
    #[arg(long, value_name = "auto|N", help_heading = "Metrics", value_parser = parse_scale)]
    pub scale: Option<ScaleMode>,
    /// Vertical placement mode.
    #[arg(long, value_name = "MODE", help_heading = "Metrics", value_parser = enum_parser::<VerticalMode>(&["auto", "frame", "tight"]))]
    pub vertical: Option<VerticalMode>,
    /// Horizontal spacing mode.
    #[arg(long, value_name = "MODE", help_heading = "Metrics", value_parser = enum_parser::<HorizontalMode>(&["auto", "ink", "frame"]))]
    pub horizontal: Option<HorizontalMode>,
    /// Baseline position as a fraction of viewBox height from the top (`--vertical frame`).
    #[arg(long, value_name = "FRACTION", help_heading = "Metrics")]
    pub frame_baseline: Option<f32>,
    /// Side bearing added each side of the ink (`--horizontal ink`), in font units.
    #[arg(long, value_name = "UNITS", help_heading = "Metrics", allow_negative_numbers = true)]
    pub side_bearing: Option<i16>,
    /// Advance of the generated space glyph (default: 25% em).
    #[arg(long, value_name = "UNITS", help_heading = "Metrics")]
    pub space_width: Option<u16>,
    /// Max curve-conversion error for TrueType output, in font units.
    #[arg(long, value_name = "UNITS", help_heading = "Metrics")]
    pub tolerance: Option<f32>,

    // ---- spacing & kerning --------------------------------------------------------------------
    /// How side bearings are set: `auto` (optical, default), `uniform` (`--side-bearing` everywhere)
    /// or `keep` (your artboard bearings).
    #[arg(long, value_name = "MODE", help_heading = "Spacing & kerning", value_parser = enum_parser::<SpacingMode>(&["auto", "uniform", "keep"]))]
    pub spacing: Option<SpacingMode>,
    /// Overall spacing for `--spacing auto`, 0.3..=3 (1 = normal, 1.2 = looser, 0.85 = tighter).
    #[arg(long, value_name = "N", help_heading = "Spacing & kerning", value_parser = parse_looseness)]
    pub looseness: Option<f32>,
    /// How far spacing probes reach into open shapes (C, E, T, V), 0..=60 percent of the x-height.
    #[arg(long, value_name = "PERCENT", help_heading = "Spacing & kerning", value_parser = parse_depth)]
    pub depth: Option<f32>,
    /// Font units added to both side bearings of every glyph (global tracking; may be negative).
    #[arg(long, value_name = "UNITS", help_heading = "Spacing & kerning", allow_negative_numbers = true)]
    pub tracking: Option<i16>,
    /// Pair kerning: `auto` generates pairs (default), `off` writes only the manual `--kern` pairs.
    #[arg(long, value_name = "MODE", help_heading = "Spacing & kerning", value_parser = enum_parser::<KerningMode>(&["auto", "off"]))]
    pub kerning: Option<KerningMode>,
    /// Drop automatic kerning pairs smaller than this many font units.
    #[arg(long, value_name = "UNITS", help_heading = "Spacing & kerning")]
    pub kern_threshold: Option<u16>,
    /// Clamp automatic kerning pairs to this many font units (0 = no clamp).
    #[arg(long, value_name = "UNITS", help_heading = "Spacing & kerning")]
    pub kern_limit: Option<u16>,
    /// Add a manual kerning pair, e.g. `--kern A,V=-60` or `--kern T,U+002E=-40` (repeatable;
    /// LEFT and RIGHT are a character, U+XXXX or a glyph name; negative VALUE pulls closer).
    #[arg(long, value_name = "LEFT,RIGHT=VALUE", help_heading = "Spacing & kerning", action = clap::ArgAction::Append, value_parser = parse_kern)]
    pub kern: Vec<KernOverride>,

    // ---- weights --------------------------------------------------------------------------
    /// Add a weight of the family (repeatable): `NAME:WEIGHT` synthesizes it from the base,
    /// `NAME:WEIGHT:DIR` uses a folder of SVGs you drew (e.g. `--master Light:300:Light/`). The base is
    /// your input folder at `--weight`. Given at least once, replaces `[[masters]]` of the project file.
    #[arg(long, value_name = "NAME:WEIGHT[:DIR]", help_heading = "Weights", action = clap::ArgAction::Append, value_parser = parse_master)]
    pub master: Vec<MasterConfig>,
    /// Add a named weight between the masters (repeatable), e.g. `--instance Medium:500`. Given at
    /// least once, replaces `[[instances]]` of the project file.
    #[arg(long, value_name = "NAME:WEIGHT", help_heading = "Weights", action = clap::ArgAction::Append, value_parser = parse_instance)]
    pub instance: Vec<InstanceConfig>,
    /// With weights: do not write the variable font.
    #[arg(long, help_heading = "Weights", overrides_with = "variable")]
    pub no_variable: bool,
    #[arg(long, hide = true, overrides_with = "no_variable")]
    pub variable: bool,
    /// With weights: do not write one static font per weight.
    #[arg(long, help_heading = "Weights", overrides_with = "static_instances")]
    pub no_static_instances: bool,
    #[arg(long, hide = true, overrides_with = "no_static_instances")]
    pub static_instances: bool,
    /// Scale of synthesized weights, 0.1..=4 (1 = stems change by the weight difference).
    #[arg(long, value_name = "N", help_heading = "Weights", value_parser = parse_synth_strength)]
    pub synth_strength: Option<f32>,
    /// How much less horizontal strokes change than vertical ones, 0..=1 (default: measured from the base).
    #[arg(long, value_name = "N", help_heading = "Weights", value_parser = parse_synth_contrast)]
    pub synth_contrast: Option<f32>,
    /// Corner finish of synthesized weights.
    #[arg(long, value_name = "STYLE", help_heading = "Weights", value_parser = enum_parser::<CornerStyle>(&["miter", "round", "bevel"]))]
    pub synth_corners: Option<CornerStyle>,
    /// Miter limit for `--synth-corners miter`, 1..=20.
    #[arg(long, value_name = "N", help_heading = "Weights", value_parser = parse_synth_miter)]
    pub synth_miter_limit: Option<f32>,
    /// Let heavier synthesized weights grow taller instead of keeping baseline / x-height / cap height.
    #[arg(long, help_heading = "Weights", overrides_with = "keep_heights")]
    pub no_keep_heights: bool,
    #[arg(long, hide = true, overrides_with = "no_keep_heights")]
    pub keep_heights: bool,
    /// Keep the base side bearings and kerning for synthesized weights instead of recomputing them.
    #[arg(long, help_heading = "Weights", overrides_with = "respace")]
    pub no_respace: bool,
    #[arg(long, hide = true, overrides_with = "no_respace")]
    pub respace: bool,

    /// With no `--master`, synthesize the standard weights (Light 300 to Black 900) around `--weight`.
    #[arg(long, help_heading = "Weights", overrides_with = "no_auto_weights")]
    pub auto_weights: bool,
    #[arg(long, hide = true, overrides_with = "auto_weights")]
    pub no_auto_weights: bool,
    /// With `--auto-weights`: measure how heavy the drawing really is and build the family around that
    /// weight when `--weight` is 150 or more off (a bold drawing declared as 400 gives extreme weights).
    #[arg(long, help_heading = "Weights", overrides_with = "no_detect_weight")]
    pub detect_weight: bool,
    #[arg(long, hide = true, overrides_with = "detect_weight")]
    pub no_detect_weight: bool,
    /// With `--auto-weights`: offer every standard weight, not only those the design can reach faithfully.
    #[arg(long, help_heading = "Weights", overrides_with = "limit_range")]
    pub no_limit_range: bool,
    #[arg(long, hide = true, overrides_with = "no_limit_range")]
    pub limit_range: bool,

    // ---- italics --------------------------------------------------------------------------
    /// Also build an italic companion of every weight: synthesized from the upright, or drawn where
    /// `--italic-dir` has the glyph. (`--italic` is different: it marks the base font itself as italic.)
    #[arg(long, help_heading = "Italics", overrides_with = "no_make_italic")]
    pub make_italic: bool,
    #[arg(long, hide = true, overrides_with = "make_italic")]
    pub no_make_italic: bool,
    /// Lean of the italic in degrees to the right, -30..=30 (12 is usual; 0 adds no slant, for fonts that already lean).
    #[arg(long, value_name = "DEG", help_heading = "Italics", allow_negative_numbers = true, value_parser = parse_slant)]
    pub slant: Option<f32>,
    /// Folder of drawn italic glyphs (same file names as the input folder); glyphs it lacks are
    /// synthesized. Implies `--make-italic`.
    #[arg(long, value_name = "DIR", help_heading = "Italics")]
    pub italic_dir: Option<PathBuf>,
    /// Do not widen the vertical strokes of synthesized italics to keep their thickness after the slant.
    #[arg(long, help_heading = "Italics", overrides_with = "italic_compensate")]
    pub no_italic_compensate: bool,
    #[arg(long, hide = true, overrides_with = "no_italic_compensate")]
    pub italic_compensate: bool,

    // ---- features -------------------------------------------------------------------------
    /// Build `liga` from ligature files such as f_i.svg (default on).
    #[arg(long, help_heading = "Features", overrides_with = "no_ligatures")]
    pub ligatures: bool,
    /// Do not build ligatures.
    #[arg(long, help_heading = "Features", overrides_with = "ligatures")]
    pub no_ligatures: bool,
    /// Expose `.ssNN` / `.alt` glyphs through GSUB (default on).
    #[arg(long, help_heading = "Features", overrides_with = "no_alternates")]
    pub alternates: bool,
    /// Do not expose alternates.
    #[arg(long, help_heading = "Features", overrides_with = "alternates")]
    pub no_alternates: bool,

    // ---- output ---------------------------------------------------------------------------
    /// Output directory (default: dist).
    #[arg(short, long, value_name = "DIR", help_heading = "Output", value_hint = ValueHint::DirPath)]
    pub out: Option<PathBuf>,
    /// Output file basename (default: <family>-<style>).
    #[arg(long, help_heading = "Output")]
    pub basename: Option<String>,
    /// Formats to write, comma separated or repeated: ttf otf woff woff2 eot svg, or `all`.
    /// (`myfonty init` also takes `toml` or `json` here to choose the project file format.)
    #[arg(short, long = "format", value_name = "FMT", help_heading = "Output", value_delimiter = ',', value_parser = parse_format_arg)]
    pub formats: Vec<FormatArg>,
    /// Unix timestamp for head.created/modified (default: SOURCE_DATE_EPOCH, else now).
    #[arg(long, value_name = "SECONDS", help_heading = "Output", allow_negative_numbers = true)]
    pub timestamp: Option<i64>,
    /// Treat warnings as errors.
    #[arg(long, help_heading = "Output", overrides_with = "no_strict")]
    pub strict: bool,
    #[arg(long, hide = true, overrides_with = "strict")]
    pub no_strict: bool,
    /// Silence a diagnostic code (info or warning) so it is not shown and never fails `--strict`,
    /// e.g. `--allow MF051,MF052`. Repeatable; adds to `ignore` in the project file. Errors stay.
    #[arg(long, value_name = "CODE", help_heading = "Output", value_delimiter = ',', action = clap::ArgAction::Append, value_parser = parse_code)]
    pub allow: Vec<String>,

    // ---- web ------------------------------------------------------------------------------
    /// `font-display` value written to the CSS.
    #[arg(long, value_name = "VALUE", help_heading = "Web", value_parser = enum_parser::<FontDisplay>(&["auto", "block", "swap", "fallback", "optional"]))]
    pub font_display: Option<FontDisplay>,
    /// Prefix for font URLs in the CSS, e.g. /fonts/.
    #[arg(long, value_name = "PREFIX", help_heading = "Web")]
    pub url_prefix: Option<String>,
    /// Emit a `unicode-range` descriptor in the CSS.
    #[arg(long, help_heading = "Web", overrides_with = "no_unicode_range")]
    pub unicode_range: bool,
    #[arg(long, hide = true, overrides_with = "unicode_range")]
    pub no_unicode_range: bool,
    /// Do not write the CSS file.
    #[arg(long, help_heading = "Web", overrides_with = "css")]
    pub no_css: bool,
    #[arg(long, hide = true, overrides_with = "no_css")]
    pub css: bool,
    /// Do not write the specimen page.
    #[arg(long, help_heading = "Web", overrides_with = "specimen")]
    pub no_specimen: bool,
    #[arg(long, hide = true, overrides_with = "no_specimen")]
    pub specimen: bool,

    // ---- package --------------------------------------------------------------------------
    /// After the build, write a distribution zip (fonts, web files, licence, README, checksums).
    #[arg(long, help_heading = "Package", overrides_with = "no_package")]
    pub package: bool,
    /// Do not write the distribution zip.
    #[arg(long, help_heading = "Package", overrides_with = "package")]
    pub no_package: bool,
    /// Zip and top-level folder name without extension (default: <family>-<version>).
    #[arg(long, value_name = "NAME", help_heading = "Package")]
    pub package_name: Option<String>,
    /// Licence text of the package: auto (follow names.license), ofl, apache2, mit, cc0 or none.
    #[arg(long, value_name = "LICENSE", help_heading = "Package", value_parser = enum_parser::<LicenseChoice>(&["auto", "ofl", "apache2", "mit", "cc0", "none"]))]
    pub package_license: Option<LicenseChoice>,
    /// Use this file as the licence text of the package instead of a built-in one.
    #[arg(long, value_name = "PATH", help_heading = "Package", value_hint = ValueHint::FilePath)]
    pub package_license_file: Option<PathBuf>,
    /// Add a file to the package (repeatable; adds to `package.extra`).
    #[arg(long, value_name = "PATH", help_heading = "Package", action = clap::ArgAction::Append, value_hint = ValueHint::FilePath)]
    pub package_extra: Vec<PathBuf>,
}

/// `--format` value: one font format, `all`, or (for `init` only) a project file format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatArg {
    One(Format),
    All,
    /// `toml` / `json`: the format of the project file `init` writes. Rejected by other commands.
    Project(ProjectFormat),
}

pub fn parse_format_arg(s: &str) -> Result<FormatArg, String> {
    if s.eq_ignore_ascii_case("all") {
        return Ok(FormatArg::All);
    }
    if s.eq_ignore_ascii_case("toml") {
        return Ok(FormatArg::Project(ProjectFormat::Toml));
    }
    if s.eq_ignore_ascii_case("json") {
        return Ok(FormatArg::Project(ProjectFormat::Json));
    }
    s.parse::<Format>()
        .map(FormatArg::One)
        .map_err(|e| e.to_string().replace("invalid configuration: ", "") + " or `all`")
}

fn parse_scale(s: &str) -> Result<ScaleMode, String> {
    if s.eq_ignore_ascii_case("auto") {
        return Ok(ScaleMode::Auto);
    }
    match s.parse::<f32>() {
        Ok(v) if v.is_finite() && v > 0.0 => Ok(ScaleMode::Fixed(v)),
        _ => Err(format!("`{s}` is not `auto` or a positive number")),
    }
}

fn parse_looseness(s: &str) -> Result<f32, String> {
    match s.parse::<f32>() {
        Ok(v) if v.is_finite() && LOOSENESS_RANGE.contains(&v) => Ok(v),
        _ => Err(format!("`{s}` is not a number between {} and {}", LOOSENESS_RANGE.start(), LOOSENESS_RANGE.end())),
    }
}

fn parse_depth(s: &str) -> Result<f32, String> {
    match s.parse::<f32>() {
        Ok(v) if v.is_finite() && DEPTH_RANGE.contains(&v) => Ok(v),
        _ => Err(format!("`{s}` is not a number between {} and {}", DEPTH_RANGE.start(), DEPTH_RANGE.end())),
    }
}

/// `NAME:WEIGHT[:DIR]`. NAME and WEIGHT are read from the left; everything after the second colon is
/// the folder, so a Windows path (`Bold:700:C:\\fonts\\Bold`) works.
pub fn parse_master(s: &str) -> Result<MasterConfig, String> {
    let bad = || format!("`{s}` is not NAME:WEIGHT[:DIR] (for example `Light:300` or `Bold:700:Bold/`)");
    let mut it = s.splitn(3, ':');
    let name = it.next().map(str::trim).filter(|n| !n.is_empty()).ok_or_else(bad)?;
    let weight = parse_weight(it.next().ok_or_else(bad)?)?;
    let dir = match it.next() {
        None => None,
        Some(d) if d.trim().is_empty() => return Err(format!("`{s}`: the folder after the second `:` is empty")),
        Some(d) => Some(PathBuf::from(d)),
    };
    Ok(MasterConfig { name: name.into(), weight, dir, grow: None })
}

/// `NAME:WEIGHT`.
fn parse_instance(s: &str) -> Result<InstanceConfig, String> {
    let bad = || format!("`{s}` is not NAME:WEIGHT (for example `Medium:500`)");
    let (name, weight) = s.split_once(':').ok_or_else(bad)?;
    let name = name.trim();
    if name.is_empty() || weight.contains(':') {
        return Err(bad());
    }
    Ok(InstanceConfig { name: name.into(), weight: parse_weight(weight)? })
}

fn parse_weight(w: &str) -> Result<u16, String> {
    match w.trim().parse::<u16>() {
        Ok(v) if WEIGHT_RANGE.contains(&v) => Ok(v),
        _ => Err(format!("weight `{}` is not a whole number between 1 and 1000", w.trim())),
    }
}

fn ranged(s: &str, range: &std::ops::RangeInclusive<f32>) -> Result<f32, String> {
    match s.parse::<f32>() {
        Ok(v) if v.is_finite() && range.contains(&v) => Ok(v),
        _ => Err(format!("`{s}` is not a number between {} and {}", range.start(), range.end())),
    }
}

fn parse_slant(s: &str) -> Result<f32, String> {
    let v: f32 = s.trim().parse().map_err(|_| format!("`{s}` is not a number"))?;
    if v.is_finite() && myfonty_core::ITALIC_ANGLE_RANGE.contains(&v) {
        Ok(v)
    } else {
        Err(format!(
            "the slant must be between {} and {} degrees",
            myfonty_core::ITALIC_ANGLE_RANGE.start(),
            myfonty_core::ITALIC_ANGLE_RANGE.end()
        ))
    }
}

fn parse_synth_strength(s: &str) -> Result<f32, String> {
    ranged(s, &SYNTH_STRENGTH_RANGE)
}

fn parse_synth_contrast(s: &str) -> Result<f32, String> {
    ranged(s, &(0.0..=1.0))
}

fn parse_synth_miter(s: &str) -> Result<f32, String> {
    ranged(s, &SYNTH_MITER_RANGE)
}

/// A diagnostic code such as `MF051` (any case); stored upper-case.
fn parse_code(s: &str) -> Result<String, String> {
    let c = s.trim().to_ascii_uppercase();
    let b = c.as_bytes();
    let ok = b.len() == 5 && b.starts_with(b"MF") && b[2..].iter().all(u8::is_ascii_digit);
    if ok { Ok(c) } else { Err(format!("`{s}` is not a diagnostic code (for example `MF051`)")) }
}

/// `LEFT,RIGHT=VALUE`: the value follows the last `=`, the glyphs are split at the first `,` (so a
/// glyph named by a character may itself be `=`, but not `,`; use `U+002C` for a comma).
fn parse_kern(s: &str) -> Result<KernOverride, String> {
    let bad = || format!("`{s}` is not LEFT,RIGHT=VALUE (for example `A,V=-60`)");
    let (pair, value) = s.rsplit_once('=').ok_or_else(bad)?;
    let (left, right) = pair.split_once(',').ok_or_else(bad)?;
    let (left, right) = (left.trim(), right.trim());
    if left.is_empty() || right.is_empty() {
        return Err(bad());
    }
    let value = value.trim().parse::<i16>().map_err(|_| {
        format!("kerning value `{}` is not a whole number of font units between -32768 and 32767", value.trim())
    })?;
    Ok(KernOverride { left: left.into(), right: right.into(), value })
}

/// Value parser for a kebab-case serde enum from the model: validates against `values` (so
/// help and completions list them) and converts through the enum's own `Deserialize`.
fn enum_parser<T>(values: &'static [&'static str]) -> impl TypedValueParser<Value = T>
where
    T: serde::de::DeserializeOwned + Clone + Send + Sync + 'static,
{
    PossibleValuesParser::new(values.iter().copied()).try_map(|s| from_kebab::<T>(&s))
}

pub fn from_kebab<T: serde::de::DeserializeOwned>(s: &str) -> Result<T, String> {
    let de: StrDeserializer<'_, DeError> = s.into_deserializer();
    T::deserialize(de).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn clap_definition_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn enum_value_lists_match_model() {
        // Every spelled-out value must deserialize; this guards the hand-written lists above.
        for v in ["error", "first", "last", "largest"] {
            assert!(from_kebab::<ConflictPolicy>(v).is_ok(), "{v}");
        }
        for v in ["auto", "frame", "tight"] {
            assert!(from_kebab::<VerticalMode>(v).is_ok(), "{v}");
        }
        for v in ["auto", "ink", "frame"] {
            assert!(from_kebab::<HorizontalMode>(v).is_ok(), "{v}");
        }
        for v in ["auto", "block", "swap", "fallback", "optional"] {
            assert!(from_kebab::<FontDisplay>(v).is_ok(), "{v}");
        }
        for v in ["miter", "round", "bevel"] {
            assert!(from_kebab::<CornerStyle>(v).is_ok(), "{v}");
        }
        assert!(from_kebab::<VerticalMode>("sideways").is_err());
    }

    #[test]
    fn kern_parser() {
        let k = parse_kern("A,V=-60").unwrap();
        assert_eq!((k.left.as_str(), k.right.as_str(), k.value), ("A", "V", -60));
        let k = parse_kern(" T , U+002E = 40 ").unwrap();
        assert_eq!((k.left.as_str(), k.right.as_str(), k.value), ("T", "U+002E", 40));
        let k = parse_kern("=,period=-5").unwrap();
        assert_eq!((k.left.as_str(), k.right.as_str(), k.value), ("=", "period", -5));
        for bad in ["AV=-60", "A,V", "A,V=x", "A,V=40000", ",V=1", "A,=1", "="] {
            assert!(parse_kern(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn scale_parser() {
        assert_eq!(parse_scale("auto").unwrap(), ScaleMode::Auto);
        assert_eq!(parse_scale("1.5").unwrap(), ScaleMode::Fixed(1.5));
        assert!(parse_scale("0").is_err());
        assert!(parse_scale("nan").is_err());
        assert!(parse_scale("big").is_err());
    }

    #[test]
    fn format_parser() {
        assert_eq!(parse_format_arg("WOFF2").unwrap(), FormatArg::One(Format::Woff2));
        assert_eq!(parse_format_arg("all").unwrap(), FormatArg::All);
        assert!(parse_format_arg("exe").is_err());
    }

    #[test]
    fn bump_and_project_format_flags_parse() {
        let b = |extra: &[&str]| {
            let mut argv = vec!["myfonty", "build"];
            argv.extend_from_slice(extra);
            Cli::try_parse_from(argv)
        };
        for (v, k) in [
            ("none", BumpKind::None),
            ("patch", BumpKind::Patch),
            ("minor", BumpKind::Minor),
            ("major", BumpKind::Major),
        ] {
            match b(&["--bump-version", v]).unwrap().command {
                Some(Command::Build(a)) => assert_eq!(a.bump_version, Some(k)),
                _ => unreachable!(),
            }
        }
        assert!(b(&["--bump-version", "huge"]).is_err());
        assert!(b(&["--watch", "--bump-version", "patch"]).is_err());
        assert_eq!(parse_format_arg("JSON").unwrap(), FormatArg::Project(ProjectFormat::Json));
        assert_eq!(parse_format_arg("toml").unwrap(), FormatArg::Project(ProjectFormat::Toml));
    }

    #[test]
    fn master_parser_reads_name_and_weight_from_the_left() {
        let m = parse_master("Light:300").unwrap();
        assert_eq!((m.name.as_str(), m.weight, m.dir.clone()), ("Light", 300, None));
        let m = parse_master("Bold:700:Bold/").unwrap();
        assert_eq!((m.name.as_str(), m.weight, m.dir), ("Bold", 700, Some(PathBuf::from("Bold/"))));
        // Windows drive letters and further colons belong to the folder
        let m = parse_master("Bold:700:C:\\fonts\\Bold").unwrap();
        assert_eq!(m.dir, Some(PathBuf::from("C:\\fonts\\Bold")));
        let m = parse_master(" Semi Bold :600:/a:b/c").unwrap();
        assert_eq!((m.name.as_str(), m.dir), ("Semi Bold", Some(PathBuf::from("/a:b/c"))));
        for bad in
            ["", "Light", ":300", "Light:", "Light:abc", "Light:0", "Light:1001", "Light:-5", "Light:300:", "Light:3.5"]
        {
            assert!(parse_master(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn instance_parser() {
        let i = parse_instance("Medium:500").unwrap();
        assert_eq!((i.name.as_str(), i.weight), ("Medium", 500));
        for bad in ["Medium", ":500", "Medium:0", "Medium:500:x", "Medium:1001"] {
            assert!(parse_instance(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn synthesis_flag_parsers() {
        assert_eq!(parse_synth_strength("1.5").unwrap(), 1.5);
        assert!(
            parse_synth_strength("0").is_err()
                && parse_synth_strength("5").is_err()
                && parse_synth_strength("x").is_err()
        );
        assert_eq!(parse_synth_contrast("0").unwrap(), 0.0);
        assert!(parse_synth_contrast("1.1").is_err() && parse_synth_contrast("-0.1").is_err());
        assert!(
            parse_synth_miter("0.5").is_err() && parse_synth_miter("21").is_err() && parse_synth_miter("4").is_ok()
        );
    }
}
