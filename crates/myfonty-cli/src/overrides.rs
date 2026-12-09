//! Maps CLI flags onto `Config` and resolves which project file to load.
//! Pure functions only (no printing) so the logic is unit-testable.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use myfonty_core::{Config, Format, ProjectFormat};

use crate::cli::{CONFIG_FILE, ConfigArgs, FormatArg, PROJECT_FILE_NAMES};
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

    // spacing & kerning
    let sp = &mut cfg.spacing;
    set(&mut sp.mode, &a.spacing);
    set(&mut sp.looseness, &a.looseness);
    set(&mut sp.depth, &a.depth);
    set(&mut sp.tracking, &a.tracking);
    set(&mut sp.kerning, &a.kerning);
    set(&mut sp.kern_threshold, &a.kern_threshold);
    set(&mut sp.kern_limit, &a.kern_limit);
    // `--kern` adds to the file's pairs; a pair given again replaces the earlier value
    for k in &a.kern {
        match cfg.kerning.iter_mut().find(|e| e.left == k.left && e.right == k.right) {
            Some(e) => e.value = k.value,
            None => cfg.kerning.push(k.clone()),
        }
    }

    // weights: a --master / --instance list replaces the file's list (a partial merge by name would
    // make it impossible to remove a weight from the command line)
    if !a.master.is_empty() {
        cfg.masters = a.master.clone();
    }
    if !a.instance.is_empty() {
        cfg.instances = a.instance.clone();
    }
    set_flag(&mut cfg.variable.enabled, a.variable, a.no_variable);
    set_flag(&mut cfg.variable.static_instances, a.static_instances, a.no_static_instances);
    let sy = &mut cfg.synthesis;
    set(&mut sy.strength, &a.synth_strength);
    if let Some(v) = a.synth_contrast {
        sy.contrast = Some(v);
    }
    set(&mut sy.corners, &a.synth_corners);
    set(&mut sy.miter_limit, &a.synth_miter_limit);
    set_flag(&mut sy.keep_heights, a.keep_heights, a.no_keep_heights);
    set_flag(&mut sy.respace, a.respace, a.no_respace);
    set_flag(&mut sy.auto_weights, a.auto_weights, a.no_auto_weights);
    set_flag(&mut sy.detect_weight, a.detect_weight, a.no_detect_weight);
    set_flag(&mut sy.limit_range, a.limit_range, a.no_limit_range);

    // italic companion (`--italic` / `--italic-angle` above are about the base font itself)
    let it = &mut cfg.italic;
    set_flag(&mut it.enabled, a.make_italic, a.no_make_italic);
    if a.italic_dir.is_some() && !a.no_make_italic {
        it.enabled = true;
    }
    if let Some(d) = &a.italic_dir {
        it.dir = Some(d.clone());
    }
    set(&mut it.angle, &a.slant);
    set_flag(&mut it.compensate, a.italic_compensate, a.no_italic_compensate);

    // features
    set_flag(&mut cfg.features.ligatures, a.ligatures, a.no_ligatures);
    set_flag(&mut cfg.features.alternates, a.alternates, a.no_alternates);

    // output
    set(&mut cfg.output.dir, &a.out);
    if let Some(v) = &a.basename {
        cfg.output.basename = Some(v.clone());
    }
    let fonts: BTreeSet<Format> = a
        .formats
        .iter()
        .flat_map(|f| match f {
            FormatArg::One(f) => vec![*f],
            FormatArg::All => Format::ALL.to_vec(),
            FormatArg::Project(_) => vec![],
        })
        .collect();
    if !fonts.is_empty() {
        cfg.output.formats = fonts;
    }
    if let Some(t) = a.timestamp {
        cfg.output.timestamp = Some(t);
    }
    set_flag(&mut cfg.strict, a.strict, a.no_strict);
    for code in &a.allow {
        if !cfg.ignore.iter().any(|c| c.eq_ignore_ascii_case(code)) {
            cfg.ignore.push(code.clone());
        }
    }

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

    // package
    set_flag(&mut cfg.package.enabled, a.package, a.no_package);
    if let Some(v) = &a.package_name {
        cfg.package.name = Some(v.clone());
    }
    set(&mut cfg.package.license, &a.package_license);
    if let Some(v) = &a.package_license_file {
        cfg.package.license_file = Some(v.clone());
    }
    for f in &a.package_extra {
        if !cfg.package.extra.contains(f) {
            cfg.package.extra.push(f.clone());
        }
    }
}

impl ConfigArgs {
    /// The project file format asked for with `--format toml|json` (only `init` accepts it).
    pub fn project_format(&self) -> Option<ProjectFormat> {
        self.formats.iter().rev().find_map(|f| if let FormatArg::Project(p) = f { Some(*p) } else { None })
    }

    /// Commands other than `init` have no use for `--format toml|json`: say so instead of ignoring it.
    pub fn reject_project_format(&self) -> Result<(), CliError> {
        match self.project_format() {
            None => Ok(()),
            Some(_) => Err(CliError::Usage(
                "`--format toml|json` only applies to `myfonty init`; use ttf, otf, woff, woff2, eot, svg or all here"
                    .into(),
            )),
        }
    }
}

/// Which project file to use: explicit `-c`, else `DIR/myfonty.toml` (or `myfonty.json`), else the
/// same in the working directory (only when `DIR` was not given).
pub fn discover_config(dir: Option<&Path>, explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        return Some(p.to_path_buf());
    }
    let folder = dir.unwrap_or_else(|| Path::new(""));
    PROJECT_FILE_NAMES.iter().map(|n| folder.join(n)).find(|p| p.is_file())
}

/// A fully resolved configuration plus where it came from.
#[derive(Debug)]
pub struct Resolved {
    pub config: Config,
    pub config_path: Option<PathBuf>,
}

/// Load (or default) the config, then apply `DIR` and the flag overrides, then sanity-check.
pub fn resolve(dir: Option<&Path>, explicit: Option<&Path>, args: &ConfigArgs) -> Result<Resolved, CliError> {
    args.reject_project_format()?;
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
    myfonty_core::validate_spacing(cfg)?;
    myfonty_core::validate_weights(cfg)?;
    myfonty_core::validate_italic(cfg)?;
    check_input_dir(&cfg.input.dir)?;
    for m in &cfg.masters {
        if let Some(d) = &m.dir {
            check_folder(d, &format!("folder of master `{}`", m.name), "`dir` of that [[masters]] entry")?;
        }
    }
    if cfg.italic.enabled
        && let Some(d) = &cfg.italic.dir
    {
        check_folder(d, "italic folder", "`dir` under [italic] or --italic-dir")?;
    }
    Ok(())
}

/// Exit-code contract for the input folder: a path that is not there (or not a folder) is a
/// usage error (2); a folder that exists but cannot be read is an I/O failure (3).
fn check_input_dir(dir: &std::path::Path) -> Result<(), CliError> {
    check_folder(dir, "input folder", &format!("pass the SVG folder as DIR or set `input.dir` in {CONFIG_FILE}"))
}

/// `what` is shown in messages ("input folder"); `hint` says where the path comes from.
fn check_folder(dir: &std::path::Path, what: &str, hint: &str) -> Result<(), CliError> {
    match std::fs::metadata(dir) {
        Ok(m) if m.is_dir() => std::fs::read_dir(dir)
            .map(|_| ())
            .map_err(|e| CliError::Io(format!("cannot read {what} {}: {e}", dir.display()))),
        Ok(_) => Err(CliError::Usage(format!("{what} path {} is not a folder", dir.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Err(CliError::Usage(format!("{what} {} does not exist ({hint})", dir.display())))
        }
        Err(e) => Err(CliError::Io(format!("cannot read {what} {}: {e}", dir.display()))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{Cli, Command};
    use clap::Parser;
    use myfonty_core::{
        ConflictPolicy, FontDisplay, HorizontalMode, KerningMode, ScaleMode, SpacingMode, VerticalMode,
    };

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
    fn spacing_flags_override_and_kern_pairs_accumulate() {
        let mut cfg = Config::default();
        cfg.kerning.push(myfonty_core::KernOverride { left: "A".into(), right: "V".into(), value: -10 });
        cfg.spacing.tracking = 5;
        apply_overrides(&mut cfg, &parse(&[]));
        assert_eq!(cfg.spacing, myfonty_core::SpacingConfig { tracking: 5, ..Default::default() });
        let a = parse(&[
            "--spacing",
            "uniform",
            "--looseness",
            "1.25",
            "--depth",
            "20",
            "--tracking",
            "-8",
            "--kerning",
            "off",
            "--kern-threshold",
            "10",
            "--kern-limit",
            "0",
            "--kern",
            "A,V=-60",
            "--kern",
            "T,period=-40",
        ]);
        apply_overrides(&mut cfg, &a);
        let s = &cfg.spacing;
        assert_eq!((s.mode, s.looseness, s.depth, s.tracking), (SpacingMode::Uniform, 1.25, 20.0, -8));
        assert_eq!((s.kerning, s.kern_threshold, s.kern_limit), (KerningMode::Off, 10, 0));
        let pairs: Vec<_> = cfg.kerning.iter().map(|k| (k.left.as_str(), k.right.as_str(), k.value)).collect();
        assert_eq!(pairs, vec![("A", "V", -60), ("T", "period", -40)]);
        assert!(check_spacing_only(&cfg));
    }

    fn check_spacing_only(cfg: &Config) -> bool {
        myfonty_core::validate_spacing(cfg).is_ok()
    }

    #[test]
    fn spacing_values_are_validated() {
        for bad in [
            &["--spacing", "wide"][..],
            &["--looseness", "0.2"],
            &["--looseness", "3.5"],
            &["--looseness", "nan"],
            &["--depth", "61"],
            &["--depth", "-1"],
            &["--kerning", "maybe"],
            &["--kern", "AV"],
            &["--kern-limit", "70000"],
        ] {
            let mut argv = vec!["myfonty", "build"];
            argv.extend_from_slice(bad);
            assert!(Cli::try_parse_from(argv).is_err(), "{bad:?} should be rejected");
        }
        // values that arrive through a project file are checked by `check`
        let t = tempfile::tempdir().unwrap();
        let mut cfg = Config::default();
        cfg.input.dir = t.path().to_path_buf();
        assert!(check(&cfg).is_ok());
        cfg.spacing.looseness = 5.0;
        assert_eq!(check(&cfg).unwrap_err().exit_code(), 2);
        cfg.spacing.looseness = 1.0;
        cfg.spacing.depth = 80.0;
        assert_eq!(check(&cfg).unwrap_err().exit_code(), 2);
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
    fn input_folder_exit_codes_are_exact() {
        let t = tempfile::tempdir().unwrap();
        assert!(check_input_dir(t.path()).is_ok());
        // missing path: usage (2)
        let e = check_input_dir(&t.path().join("nope")).unwrap_err();
        assert_eq!(e.exit_code(), 2);
        assert!(e.message().contains("does not exist"));
        // a file instead of a folder: usage (2)
        let f = t.path().join("file.svg");
        std::fs::write(&f, "x").unwrap();
        let e = check_input_dir(&f).unwrap_err();
        assert_eq!(e.exit_code(), 2);
        assert!(e.message().contains("not a folder"));
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_input_folder_is_an_io_error() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("locked");
        std::fs::create_dir(&d).unwrap();
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o000)).unwrap();
        let result = check_input_dir(&d);
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o755)).unwrap();
        // root can read anything; only assert when the OS really denied access
        if let Err(e) = result {
            assert_eq!(e.exit_code(), 3, "{}", e.message());
            assert!(e.message().contains("cannot read input folder"));
        }
    }

    #[test]
    fn empty_formats_in_config_is_usage_error() {
        let t = tempfile::tempdir().unwrap();
        let mut cfg = Config::default();
        cfg.input.dir = t.path().to_path_buf();
        cfg.output.formats.clear();
        assert_eq!(check(&cfg).unwrap_err().exit_code(), 2);
    }

    #[test]
    fn project_format_values_do_not_touch_font_formats() {
        let mut cfg = Config::default();
        let before = cfg.output.formats.clone();
        let args = parse(&["--format", "json"]);
        apply_overrides(&mut cfg, &args);
        assert_eq!(cfg.output.formats, before);
        assert_eq!(args.project_format(), Some(ProjectFormat::Json));
        assert!(args.reject_project_format().is_err());
        let mixed = parse(&["--format", "toml,woff2"]);
        apply_overrides(&mut cfg, &mixed);
        assert_eq!(cfg.output.formats.iter().copied().collect::<Vec<_>>(), vec![Format::Woff2]);
        assert!(parse(&[]).reject_project_format().is_ok());
    }

    #[test]
    fn discovery_prefers_toml_then_json() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(discover_config(Some(t.path()), None), None);
        std::fs::write(t.path().join("myfonty.json"), "{}").unwrap();
        assert_eq!(discover_config(Some(t.path()), None), Some(t.path().join("myfonty.json")));
        std::fs::write(t.path().join("myfonty.toml"), "").unwrap();
        assert_eq!(discover_config(Some(t.path()), None), Some(t.path().join("myfonty.toml")));
        let explicit = t.path().join("x.json");
        assert_eq!(discover_config(Some(t.path()), Some(&explicit)), Some(explicit));
    }

    #[test]
    fn italic_flags_do_not_collide_with_the_base_font_italic_flags() {
        // --italic / --italic-angle still mean "the base font itself is italic"
        let mut cfg = Config::default();
        apply_overrides(&mut cfg, &parse(&["--italic", "--italic-angle", "-9"]));
        assert!(cfg.style.italic && cfg.style.italic_angle == -9.0 && !cfg.italic.enabled);

        // the companion is asked for with --make-italic / --slant / --italic-dir
        let mut cfg = Config::default();
        apply_overrides(&mut cfg, &parse(&["--make-italic", "--slant", "-6.5"]));
        assert!(cfg.italic.enabled && cfg.italic.angle == -6.5 && !cfg.style.italic);
        assert!(cfg.italic.dir.is_none() && cfg.italic.compensate);

        // a drawn folder implies the companion; --no-make-italic wins over it
        let mut cfg = Config::default();
        apply_overrides(&mut cfg, &parse(&["--italic-dir", "it", "--no-italic-compensate"]));
        assert!(cfg.italic.enabled && !cfg.italic.compensate);
        assert_eq!(cfg.italic.dir, Some(PathBuf::from("it")));
        apply_overrides(&mut cfg, &parse(&["--make-italic", "--no-make-italic", "--italic-dir", "it"]));
        assert!(!cfg.italic.enabled);

        // no flag: the project file's section is left alone
        let mut cfg = Config::default();
        cfg.italic.enabled = true;
        cfg.italic.angle = 8.0;
        let before = cfg.clone();
        apply_overrides(&mut cfg, &parse(&[]));
        assert_eq!(cfg, before);
    }

    #[test]
    fn slant_is_range_checked_and_italic_settings_are_validated() {
        for bad in ["31", "-30.5", "x", "nan"] {
            assert!(Cli::try_parse_from(["myfonty", "build", "svg", "--slant", bad]).is_err(), "{bad}");
        }
        for ok in ["30", "-30", "0", "12.5"] {
            assert!(Cli::try_parse_from(["myfonty", "build", "svg", "--slant", ok]).is_ok(), "{ok}");
        }
        let t = tempfile::tempdir().unwrap();
        let mut cfg = Config::default();
        cfg.input.dir = t.path().to_path_buf();
        cfg.italic.enabled = true;
        cfg.style.italic = true;
        assert_eq!(check(&cfg).unwrap_err().exit_code(), 2, "style.italic together with the companion");
        cfg.style.italic = false;
        cfg.italic.dir = Some(t.path().join("nope"));
        let e = check(&cfg).unwrap_err();
        assert_eq!(e.exit_code(), 2);
        assert!(e.message().contains("italic"), "{}", e.message());
    }

    #[test]
    #[allow(clippy::field_reassign_with_default)]
    fn weight_flags_override_and_lists_replace() {
        use myfonty_core::{CornerStyle, InstanceConfig, MasterConfig};
        let mut cfg = Config::default();
        cfg.masters = vec![MasterConfig { name: "Old".into(), weight: 200, dir: None, grow: Some(3.0) }];
        cfg.instances = vec![InstanceConfig { name: "OldInst".into(), weight: 300 }];
        let before = cfg.clone();
        apply_overrides(&mut cfg, &parse(&[]));
        assert_eq!(cfg, before, "no weight flags: the project file's weights stay");
        // only --instance given: masters stay
        apply_overrides(&mut cfg, &parse(&["--instance", "Medium:500"]));
        assert_eq!(cfg.masters, before.masters);
        assert_eq!(cfg.instances, vec![InstanceConfig { name: "Medium".into(), weight: 500 }]);
        let a = parse(&[
            "--master",
            "Light:300",
            "--master",
            "Bold:700:fonts/Bold",
            "--no-variable",
            "--no-static-instances",
            "--synth-strength",
            "1.5",
            "--synth-contrast",
            "0.3",
            "--synth-corners",
            "round",
            "--synth-miter-limit",
            "6",
            "--no-keep-heights",
            "--no-respace",
        ]);
        apply_overrides(&mut cfg, &a);
        assert_eq!(cfg.masters.len(), 2);
        assert_eq!(cfg.masters[1].dir, Some(PathBuf::from("fonts/Bold")));
        assert!(!cfg.variable.enabled && !cfg.variable.static_instances);
        let s = &cfg.synthesis;
        assert_eq!((s.strength, s.contrast, s.corners, s.miter_limit), (1.5, Some(0.3), CornerStyle::Round, 6.0));
        assert!(!s.keep_heights && !s.respace);
        // positive spellings flip them back; last wins
        apply_overrides(&mut cfg, &parse(&["--variable", "--static-instances", "--keep-heights", "--respace"]));
        assert!(
            cfg.variable.enabled
                && cfg.variable.static_instances
                && cfg.synthesis.keep_heights
                && cfg.synthesis.respace
        );
    }

    #[test]
    fn bad_weight_values_are_usage_errors() {
        for bad in [
            &["--master", "Light"][..],
            &["--master", "Light:0"],
            &["--master", "Light:1001"],
            &["--master", "Light:300:"],
            &["--instance", "Medium"],
            &["--instance", "Medium:abc"],
            &["--synth-strength", "0"],
            &["--synth-strength", "9"],
            &["--synth-contrast", "1.5"],
            &["--synth-corners", "pointy"],
            &["--synth-miter-limit", "0.2"],
        ] {
            let mut argv = vec!["myfonty", "build"];
            argv.extend_from_slice(bad);
            assert!(Cli::try_parse_from(argv).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn weight_configuration_errors_exit_2() {
        use myfonty_core::MasterConfig;
        let t = tempfile::tempdir().unwrap();
        let mut cfg = Config::default();
        cfg.input.dir = t.path().to_path_buf();
        assert!(check(&cfg).is_ok());
        cfg.masters = vec![MasterConfig { name: "Light".into(), weight: 400, dir: None, grow: None }];
        let e = check(&cfg).unwrap_err();
        assert_eq!(e.exit_code(), 2);
        assert!(e.message().contains("already used by the base master"), "{}", e.message());
        cfg.masters[0].weight = 300;
        assert!(check(&cfg).is_ok());
        // a master folder that does not exist is a usage error too
        cfg.masters[0].dir = Some(t.path().join("nope"));
        let e = check(&cfg).unwrap_err();
        assert_eq!(e.exit_code(), 2);
        assert!(e.message().contains("master `Light`") && e.message().contains("does not exist"), "{}", e.message());
        std::fs::create_dir(t.path().join("nope")).unwrap();
        assert!(check(&cfg).is_ok(), "an existing folder other than the base folder is fine");
        cfg.masters[0].dir = Some(t.path().to_path_buf());
        assert_eq!(check(&cfg).unwrap_err().exit_code(), 2, "the base folder cannot be reused as a master");
    }
}
