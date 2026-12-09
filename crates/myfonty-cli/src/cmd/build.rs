use std::path::Path;

use myfonty_core::{Artifact, BuildReport, BumpKind, Config, Error};
use serde::Serialize;

use super::{human_size, print_json};
use crate::cli::{BuildArgs, ConfigArgs};
use crate::error::CliError;
use crate::overrides::{self, Resolved};
use crate::ui::{self, Ui};
use crate::watch;

/// Arguments equivalent to a bare `myfonty build` (used when no subcommand is given).
pub fn default_args() -> BuildArgs {
    BuildArgs {
        dir: None,
        config: None,
        cfg: ConfigArgs::default(),
        json: false,
        bump_version: None,
        watch: false,
        poll_interval: 500,
        install: Default::default(),
    }
}

/// JSON emitted on stdout when a build fails (successful builds print core's `BuildReport`).
#[derive(Serialize)]
struct FailureJson<'a> {
    error: String,
    diagnostics: &'a [myfonty_core::Diagnostic],
}

pub fn run(args: BuildArgs, ui: &Ui) -> Result<(), CliError> {
    let Resolved { mut config, config_path } =
        overrides::resolve(args.dir.as_deref(), args.config.as_deref(), &args.cfg)?;
    if let Some(kind) = args.bump_version {
        config.output.bump_version = kind;
    }
    if let Some(p) = &config_path {
        ui.detail(format!("using {}", p.display()));
    }
    if args.watch {
        if config.output.bump_version != BumpKind::None {
            ui.log("note: output.bump_version is ignored with --watch (every rebuild would bump the version)");
            config.output.bump_version = BumpKind::None;
        }
        let reload = || overrides::resolve(args.dir.as_deref(), args.config.as_deref(), &args.cfg).map(|r| r.config);
        let build = |cfg: &Config| report(build_once(cfg, ui), cfg, args.json, ui);
        return watch::run(&config, config_path.as_deref(), args.poll_interval, ui, reload, build);
    }
    // The bump is decided from the successful report, printed with it (`--json`), and only then
    // written back to the project file.
    let mut bumped = config.clone();
    let outcome = build_once(&config, ui).map(|mut rep| {
        if !ui::is_failure(&rep.diagnostics, config.strict) {
            rep.new_version = myfonty_core::apply_version_bump(&mut bumped, &rep);
        }
        rep
    });
    let new_version = outcome.as_ref().ok().and_then(|r| r.new_version.clone());
    let old_version = outcome.as_ref().ok().map(|r| r.version.clone());
    let installable = outcome.as_ref().ok().filter(|_| args.install.install).cloned();
    report(outcome, &config, args.json, ui)?;
    if let (Some(new), Some(old)) = (new_version, old_version) {
        save_bump(&old, &new, config_path.as_deref(), ui)?;
    }
    // `--install`: only after a successful, validated build (`report` failed above otherwise).
    if let Some(rep) = installable {
        super::install::after_build(&rep, &args.install, args.json, ui)?;
    }
    Ok(())
}

/// Persist a version bump into the project file the configuration came from; without one, only
/// say what the next version would be.
fn save_bump(old: &str, new: &str, project: Option<&Path>, ui: &Ui) -> Result<(), CliError> {
    match project {
        Some(path) => {
            myfonty_core::update_project_version(path, new)?;
            ui.success(format!("Version {old} -> {new} saved to {}", path.display()));
        }
        None => ui.log(format!(
            "Next version would be {new} (no project file was loaded, so nothing was saved; use --font-version {new})"
        )),
    }
    Ok(())
}

/// Run the core pipeline with progress rendering.
pub fn build_once(cfg: &Config, ui: &Ui) -> Result<BuildReport, Error> {
    let progress = ui.progress();
    let r = myfonty_core::build(cfg, &progress);
    progress.finish();
    r
}

/// Print the outcome (human on stderr, JSON on stdout) and translate it to a result.
pub fn report(outcome: Result<BuildReport, Error>, cfg: &Config, json: bool, ui: &Ui) -> Result<(), CliError> {
    match outcome {
        Ok(rep) => {
            if json {
                print_json(&rep)?;
            }
            ui.diagnostics_strict(&rep.diagnostics, cfg.strict);
            if ui::is_failure(&rep.diagnostics, cfg.strict) {
                return Err(CliError::Failed);
            }
            summarize(&rep, ui);
            Ok(())
        }
        Err(e) => {
            let err = CliError::Core(e);
            ui.diagnostics_strict(err.diagnostics(), cfg.strict);
            if json {
                print_json(&FailureJson { error: err.message(), diagnostics: err.diagnostics() })?;
            }
            Err(err)
        }
    }
}

fn summarize(rep: &BuildReport, ui: &Ui) {
    let (_, warnings, _) = ui::counts(&rep.diagnostics);
    let weights = if rep.weights.is_empty() { String::new() } else { format!(", {} weights", rep.weights.len()) };
    if let Some(it) = &rep.italic {
        ui.log(format!("Italic: {}\u{b0} lean, {} glyph(s) drawn, {} synthesized", it.angle, it.drawn, it.synthesized));
    }
    ui.success(format!(
        "Built {} {}: {} glyphs{weights}, {} files in {}",
        rep.family,
        rep.subfamily,
        rep.glyph_count,
        rep.artifacts.len(),
        rep.output_dir.display()
    ));
    for line in file_lines(rep) {
        ui.log(line);
    }
    if warnings > 0 {
        ui.log(format!("{warnings} warning(s); rerun with -v for details or --strict to fail on them"));
    }
}

/// The artifact list: flat for a single-style build; for a multi-weight build grouped as the
/// variable font, then each instance by weight, then the companion files.
fn file_lines(rep: &BuildReport) -> Vec<String> {
    let line = |indent: &str, a: &Artifact| format!("{indent}{:<32} {:>9}", a.file_name, human_size(a.size));
    if rep.weights.is_empty() {
        return rep.artifacts.iter().map(|a| line("  ", a)).collect();
    }
    let mut out = Vec::new();
    let vf: Vec<&Artifact> = rep.artifacts.iter().filter(|a| a.variable).collect();
    if !vf.is_empty() {
        out.push("  Variable font".to_string());
        out.extend(vf.into_iter().map(|a| line("    ", a)));
    }
    for w in &rep.weights {
        let files: Vec<&Artifact> = rep
            .artifacts
            .iter()
            .filter(|a| a.instance.as_deref() == Some(w.name.as_str()) && a.weight == Some(w.weight))
            .collect();
        if files.is_empty() {
            continue;
        }
        let kind = if w.synthetic { ", synthesized" } else { "" };
        out.push(format!("  {} ({}{kind})", w.name, w.weight));
        out.extend(files.into_iter().map(|a| line("    ", a)));
    }
    let others: Vec<&Artifact> = rep.artifacts.iter().filter(|a| !a.variable && a.instance.is_none()).collect();
    if !others.is_empty() {
        out.push("  Other files".to_string());
        out.extend(others.into_iter().map(|a| line("    ", a)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use myfonty_core::Diagnostic;

    fn rep(diags: Vec<Diagnostic>) -> BuildReport {
        BuildReport {
            family: "F".into(),
            subfamily: "Regular".into(),
            version: "1.000".into(),
            new_version: None,
            glyph_count: 1,
            kerning_pairs: 0,
            output_dir: "dist".into(),
            artifacts: vec![],
            diagnostics: diags,
            weights: vec![],
            italic: None,
        }
    }

    #[test]
    fn strict_turns_warnings_into_failure_even_if_core_did_not() {
        let ui = Ui::new(true, 0);
        let mut cfg = Config::default();
        let r = rep(vec![Diagnostic::warning("MF013", "x")]);
        assert!(report(Ok(r.clone()), &cfg, false, &ui).is_ok());
        cfg.strict = true;
        assert_eq!(report(Ok(r), &cfg, false, &ui).unwrap_err().exit_code(), 1);
    }

    #[test]
    fn json_failure_keeps_original_severities() {
        // `as_shown` promotion is display-only; the diagnostics inside the error stay untouched.
        let d = vec![Diagnostic::warning("MF013", "x")];
        let shown = ui::promote_strict(&d, true);
        assert_eq!(shown[0].severity, myfonty_core::Severity::Error);
        assert_eq!(d[0].severity, myfonty_core::Severity::Warning);
    }

    #[test]
    fn errors_keep_their_exit_code() {
        let ui = Ui::new(true, 0);
        let cfg = Config::default();
        let e = report(Err(Error::NotImplemented("x")), &cfg, false, &ui).unwrap_err();
        assert_eq!(e.exit_code(), 1);
        let e = report(Err(Error::Config("bad".into())), &cfg, false, &ui).unwrap_err();
        assert_eq!(e.exit_code(), 2);
    }

    #[test]
    fn multi_weight_files_are_grouped_variable_first() {
        use myfonty_core::{Format, WeightSummary};
        let art = |name: &str, f: Format, inst: Option<&str>, w: Option<u16>, var: bool| Artifact {
            file_name: name.into(),
            format: Some(f),
            size: 2048,
            instance: inst.map(Into::into),
            weight: w,
            variable: var,
            ..Default::default()
        };
        let mut r = rep(vec![]);
        r.weights = vec![
            WeightSummary { name: "Light".into(), weight: 300, synthetic: true },
            WeightSummary { name: "Regular".into(), weight: 400, synthetic: false },
        ];
        r.artifacts = vec![
            art("F-VF.ttf", Format::Ttf, None, None, true),
            art("F-Light.ttf", Format::Ttf, Some("Light"), Some(300), false),
            art("F-Regular.ttf", Format::Ttf, Some("Regular"), Some(400), false),
            Artifact { file_name: "F.css".into(), size: 10, ..Default::default() },
        ];
        let lines = file_lines(&r);
        let pos = |needle: &str| {
            lines.iter().position(|l| l.contains(needle)).unwrap_or_else(|| panic!("{needle}: {lines:?}"))
        };
        assert!(pos("Variable font") < pos("F-VF.ttf") && pos("F-VF.ttf") < pos("Light (300, synthesized)"));
        assert!(pos("F-Light.ttf") < pos("Regular (400)") && pos("F-Regular.ttf") < pos("Other files"));
        assert!(pos("F.css") > pos("Other files"));
        // italics sit with their weight; the italic variable font next to the upright one
        r.artifacts.push(Artifact {
            instance: Some("Light".into()),
            weight: Some(300),
            italic: true,
            ..art("F-LightItalic.ttf", Format::Ttf, Some("Light"), Some(300), false)
        });
        r.artifacts.push(Artifact { italic: true, ..art("F-Italic-VF.ttf", Format::Ttf, None, None, true) });
        let lines = file_lines(&r);
        let pos = |needle: &str| {
            lines.iter().position(|l| l.contains(needle)).unwrap_or_else(|| panic!("{needle}: {lines:?}"))
        };
        assert!(pos("F-VF.ttf") < pos("F-Italic-VF.ttf") && pos("F-Italic-VF.ttf") < pos("Light (300, synthesized)"));
        assert!(
            pos("Light (300, synthesized)") < pos("F-LightItalic.ttf")
                && pos("F-LightItalic.ttf") < pos("Regular (400)")
        );
        // single-style builds stay flat
        let mut flat = rep(vec![]);
        flat.artifacts = vec![art("F.ttf", Format::Ttf, None, None, false)];
        assert_eq!(file_lines(&flat).len(), 1);
    }
}
