use std::path::Path;

use myfonty_core::{BuildReport, BumpKind, Config, Error};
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
    report(outcome, &config, args.json, ui)?;
    if let (Some(new), Some(old)) = (new_version, old_version) {
        save_bump(&old, &new, config_path.as_deref(), ui)?;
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
    ui.success(format!(
        "Built {} {}: {} glyphs, {} files in {}",
        rep.family,
        rep.subfamily,
        rep.glyph_count,
        rep.artifacts.len(),
        rep.output_dir.display()
    ));
    for a in &rep.artifacts {
        ui.log(format!("  {:<32} {:>9}", a.file_name, human_size(a.size)));
    }
    if warnings > 0 {
        ui.log(format!("{warnings} warning(s); rerun with -v for details or --strict to fail on them"));
    }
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
}
