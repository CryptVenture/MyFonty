//! Maps CLI flags onto `Config` and resolves which project file to load.
//! Pure functions only (no printing) so the logic is unit-testable.

use std::path::{Path, PathBuf};

use myfonty_core::{Config, Format};

use crate::cli::{CONFIG_FILE, ConfigArgs, FormatArg};
use crate::error::CliError;

/// `Some(true)` for `--x`, `Some(false)` for `--no-x`, `None` when neither was given.
fn tri(yes: bool, no: bool) -> Option<bool> {
    match (yes, no) {
        (true, _) => Some(true),
        (_, true) => Some(false),
        _ => None,
    }
}

fn set<T>(slot: &mut T, v: &Option<T>)
where
    T: Clone,
{
    if let Some(v) = v {
        *slot = v.clone();
    }
}

fn set_flag(slot: &mut bool, yes: bool, no: bool) {
    if let Some(v) = tri(yes, no) {
        *slot = v;
    }
}

/// Apply every flag that was given on top of `cfg`. Flags that were not given never touch it.
pub fn apply_overrides(cfg: &mut Config, a: &ConfigArgs) {
    // input
    set_flag(&mut cfg.input.recursive, a.recursive, a.no_recursive);
    set(&mut cfg.input.prefer, &a.prefer);
    set_flag(&mut cfg.input.pua, a.pua, a.no_pua);

    // names
    let n = &mut cfg.names;
    set(&mut n.family, &a.family);
    set(&mut n.subfamily, &a.style);
    if let Some(v) = &a.full_name {
        n.full_name = Some(v.clone());
    }
    if let Some(v) = &a.postscript_name {
        n.postscript_name = Some(v.clone());
    }
    set(&mut n.version, &a.font_version);
    set(&mut n.copyright, &a.copyright);
    set(&mut n.trademark, &a.trademark);
    set(&mut n.license, &a.license);
    set(&mut n.license_url, &a.license_url);
    set(&mut n.description, &a.description);
    set(&mut n.designer, &a.designer);
    set(&mut n.designer_url, &a.designer_url);
    set(&mut n.manufacturer, &a.manufacturer);
    set(&mut n.vendor_url, &a.vendor_url);
    set(&mut n.vendor_id, &a.vendor_id);

    // style
    set(&mut cfg.style.weight, &a.weight);
    set(&mut cfg.style.width, &a.width);
    set_flag(&mut cfg.style.italic, a.italic, a.no_italic);
    set(&mut cfg.style.italic_angle, &a.italic_angle);

    // metrics
    let m = &mut cfg.metrics;
    set(&mut m.units_per_em, &a.upem);
    set(&mut m.ascent, &a.ascent);
    set(&mut m.descent, &a.descent);
    set(&mut m.line_gap, &a.line_gap);
    set(&mut m.cap_height, &a.cap_height);
    set(&mut m.scale, &a.scale);
    set(&mut m.vertical, &a.vertical);
    set(&mut m.horizontal, &a.horizontal);
    set(&mut m.frame_baseline, &a.frame_baseline);
    set(&mut m.side_bearing, &a.side_bearing);
    if let Some(v) = a.space_width {
        m.space_width = Some(v);
    }
    set(&mut m.tolerance, &a.tolerance);

    // features
    set_flag(&mut cfg.features.ligatures, a.ligatures, a.no_ligatures);
    set_flag(&mut cfg.features.alternates, a.alternates, a.no_alternates);

    // output
    set(&mut cfg.output.dir, &a.out);
    if let Some(v) = &a.basename {
        cfg.output.basename = Some(v.clone());
    }
    if !a.formats.is_empty() {
        cfg.output.formats = a
            .formats
            .iter()
            .flat_map(|f| match f {
                FormatArg::One(f) => vec![*f],
                FormatArg::All => Format::ALL.to_vec(),
            })
            .collect();
    }
    if let Some(t) = a.timestamp {
        cfg.output.timestamp = Some(t);
    }
    set_flag(&mut cfg.strict, a.strict, a.no_strict);

    // web
    set(&mut cfg.web.font_display, &a.font_display);
    set(&mut cfg.web.url_prefix, &a.url_prefix);
    set_flag(&mut cfg.web.unicode_range, a.unicode_range, a.no_unicode_range);
    if let Some(v) = tri(a.no_css, a.css) {
        cfg.web.css = !v;
    }
    if let Some(v) = tri(a.no_specimen, a.specimen) {
        cfg.web.specimen = !v;
    }
}

/// Which project file to use: explicit `-c`, else `DIR/myfonty.toml`, else `./myfonty.toml`
/// (only when `DIR` was not given).
pub fn discover_config(dir: Option<&Path>, explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        return Some(p.to_path_buf());
    }
    let candidate = match dir {
        Some(d) => d.join(CONFIG_FILE),
        None => PathBuf::from(CONFIG_FILE),
    };
    candidate.is_file().then_some(candidate)
}

/// A fully resolved configuration plus where it came from.
#[derive(Debug)]
pub struct Resolved {
    pub config: Config,
    pub config_path: Option<PathBuf>,
}

/// Load (or default) the config, then apply `DIR` and the flag overrides, then sanity-check.
pub fn resolve(dir: Option<&Path>, explicit: Option<&Path>, args: &ConfigArgs) -> Result<Resolved, CliError> {
    let config_path = discover_config(dir, explicit);
    let mut config = match &config_path {
        Some(p) => myfonty_core::load_config(p)?,
        None => Config::default(),
    };
    if let Some(d) = dir {
        config.input.dir = d.to_path_buf();
    }
    if config.input.dir.as_os_str().is_empty() {
        config.input.dir = PathBuf::from(".");
    }
    apply_overrides(&mut config, args);
    check(&config)?;
    Ok(Resolved { config, config_path })
}

/// Cheap sanity checks that give a clean usage error instead of a deep build failure.
pub fn check(cfg: &Config) -> Result<(), CliError> {
    if cfg.output.formats.is_empty() {
        return Err(CliError::Usage(
            "no output formats selected (use --format ttf,woff2,... or `output.formats` in myfonty.toml)".into(),
        ));
    }
    if !cfg.input.dir.is_dir() {
        return if cfg.input.dir.exists() {
            Err(CliError::Usage(format!("input path {} is not a folder", cfg.input.dir.display())))
        } else {
            Err(CliError::Usage(format!(
                "input folder {} does not exist (pass the SVG folder as DIR or set `input.dir` in {CONFIG_FILE})",
                cfg.input.dir.display()
            )))
        };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{Cli, Command};
    use clap::Parser;
    use myfonty_core::{ConflictPolicy, FontDisplay, HorizontalMode, ScaleMode, VerticalMode};

    fn parse(extra: &[&str]) -> ConfigArgs {
        let mut argv = vec!["myfonty", "build"];
        argv.extend_from_slice(extra);
        match Cli::try_parse_from(argv).unwrap().command {
            Some(Command::Build(b)) => b.cfg,
            _ => unreachable!(),
        }
    }

    #[test]
    fn no_flags_leave_config_untouched() {
        let mut cfg = Config::default();
        cfg.names.family = "FromToml".into();
        cfg.features.ligatures = false;
        cfg.strict = true;
        let before = cfg.clone();
        apply_overrides(&mut cfg, &parse(&[]));
        assert_eq!(cfg, before);
    }

    #[test]
    fn flags_override_every_group() {
        let mut cfg = Config::default();
        let a = parse(&[
            "--recursive",
            "--prefer",
            "largest",
            "--pua",
            "--family",
            "Acme",
            "--style",
            "Bold Italic",
            "--full-name",
            "Acme Bold Italic",
            "--postscript-name",
            "Acme-BoldItalic",
            "--font-version",
            "2.5",
            "--copyright",
            "(c) me",
            "--license",
            "OFL",
            "--designer",
            "Me",
            "--vendor-id",
            "ACME",
            "--weight",
            "700",
            "--width",
            "6",
            "--italic",
            "--italic-angle",
            "-12",
            "--upem",
            "2048",
            "--ascent",
            "1600",
            "--descent",
            "400",
            "--cap-height",
            "1400",
            "--scale",
            "2.5",
            "--vertical",
            "tight",
            "--horizontal",
            "ink",
            "--side-bearing",
            "-20",
            "--space-width",
            "500",
            "--no-ligatures",
            "--no-alternates",
            "-o",
            "out",
            "--basename",
            "acme",
            "-f",
            "ttf,woff2",
            "--timestamp",
            "1700000000",
            "--strict",
            "--font-display",
            "optional",
            "--url-prefix",
            "/fonts/",
            "--unicode-range",
            "--no-css",
            "--no-specimen",
        ]);
        apply_overrides(&mut cfg, &a);
        assert!(cfg.input.recursive && cfg.input.pua);
        assert_eq!(cfg.input.prefer, ConflictPolicy::Largest);
        assert_eq!(cfg.names.family, "Acme");
        assert_eq!(cfg.names.subfamily, "Bold Italic");
        assert_eq!(cfg.names.full_name.as_deref(), Some("Acme Bold Italic"));
        assert_eq!(cfg.names.postscript_name.as_deref(), Some("Acme-BoldItalic"));
        assert_eq!(cfg.names.version, "2.5");
        assert_eq!(cfg.names.vendor_id, "ACME");
        assert_eq!((cfg.style.weight, cfg.style.width, cfg.style.italic), (700, 6, true));
        assert_eq!(cfg.style.italic_angle, -12.0);
        assert_eq!(cfg.metrics.units_per_em, 2048);
        assert_eq!((cfg.metrics.ascent, cfg.metrics.descent, cfg.metrics.cap_height), (1600, 400, 1400));
        assert_eq!(cfg.metrics.scale, ScaleMode::Fixed(2.5));
        assert_eq!((cfg.metrics.vertical, cfg.metrics.horizontal), (VerticalMode::Tight, HorizontalMode::Ink));
        assert_eq!((cfg.metrics.side_bearing, cfg.metrics.space_width), (-20, Some(500)));
        assert!(!cfg.features.ligatures && !cfg.features.alternates);
        assert_eq!(cfg.output.dir, PathBuf::from("out"));
        assert_eq!(cfg.output.basename.as_deref(), Some("acme"));
        assert_eq!(cfg.output.formats, [Format::Ttf, Format::Woff2].into());
        assert_eq!(cfg.output.timestamp, Some(1_700_000_000));
        assert!(cfg.strict);
        assert_eq!(cfg.web.font_display, FontDisplay::Optional);
        assert_eq!(cfg.web.url_prefix, "/fonts/");
        assert!(cfg.web.unicode_range && !cfg.web.css && !cfg.web.specimen);
    }

    #[test]
    fn negative_flags_beat_loaded_config_and_last_one_wins() {
        let mut cfg = Config::default();
        cfg.input.pua = true;
        cfg.strict = true;
        cfg.web.css = false;
        apply_overrides(&mut cfg, &parse(&["--no-pua", "--no-strict", "--css"]));
        assert!(!cfg.input.pua && !cfg.strict && cfg.web.css);

        let mut cfg = Config::default();
        apply_overrides(&mut cfg, &parse(&["--no-ligatures", "--ligatures"]));
        assert!(cfg.features.ligatures);
        apply_overrides(&mut cfg, &parse(&["--ligatures", "--no-ligatures"]));
        assert!(!cfg.features.ligatures);
    }

    #[test]
    fn format_all_and_repeat() {
        let mut cfg = Config::default();
        apply_overrides(&mut cfg, &parse(&["-f", "all"]));
        assert_eq!(cfg.output.formats.len(), Format::ALL.len());
        apply_overrides(&mut cfg, &parse(&["-f", "ttf", "-f", "eot"]));
        assert_eq!(cfg.output.formats, [Format::Ttf, Format::Eot].into());
    }

    #[test]
    fn invalid_values_are_usage_errors() {
        for bad in [
            &["--weight", "0"][..],
            &["--weight", "1001"],
            &["--width", "10"],
            &["--vertical", "sideways"],
            &["--prefer", "random"],
            &["--font-display", "now"],
            &["-f", "exe"],
            &["--scale", "-3"],
            &["--upem", "7"],
        ] {
            let mut argv = vec!["myfonty", "build"];
            argv.extend_from_slice(bad);
            assert!(Cli::try_parse_from(argv).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn discover_prefers_explicit_then_dir() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(discover_config(Some(t.path()), None), None);
        std::fs::write(t.path().join(CONFIG_FILE), "").unwrap();
        assert_eq!(discover_config(Some(t.path()), None), Some(t.path().join(CONFIG_FILE)));
        assert_eq!(discover_config(Some(t.path()), Some(Path::new("x.toml"))), Some(PathBuf::from("x.toml")));
    }

    #[test]
    fn resolve_dir_overrides_config_and_checks_folder() {
        let t = tempfile::tempdir().unwrap();
        let svg = t.path().join("svgs");
        std::fs::create_dir(&svg).unwrap();
        let cfg_path = t.path().join("p.toml");
        std::fs::write(&cfg_path, "[names]\nfamily = \"X\"\n[input]\ndir = \"nowhere\"\n").unwrap();
        let r = resolve(Some(&svg), Some(&cfg_path), &parse(&["--family", "Y"])).unwrap();
        assert_eq!(r.config.input.dir, svg);
        assert_eq!(r.config.names.family, "Y");
        // config's own relative dir that does not exist -> usage error
        let e = resolve(None, Some(&cfg_path), &ConfigArgs::default()).unwrap_err();
        assert_eq!(e.exit_code(), 2);
    }

    #[test]
    fn empty_formats_in_config_is_usage_error() {
        let t = tempfile::tempdir().unwrap();
        let mut cfg = Config::default();
        cfg.input.dir = t.path().to_path_buf();
        cfg.output.formats.clear();
        assert_eq!(check(&cfg).unwrap_err().exit_code(), 2);
    }
}
