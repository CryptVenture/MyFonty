use myfonty_core::{BuildReport, Config, Error};
use serde::Serialize;

use super::{human_size, print_json};
use crate::cli::{BuildArgs, ConfigArgs};
use crate::error::CliError;
use crate::overrides::{self, Resolved};
use crate::ui::{self, Ui};
use crate::watch;

/// Arguments equivalent to a bare `myfonty build` (used when no subcommand is given).
pub fn default_args() -> BuildArgs {
    BuildArgs { dir: None, config: None, cfg: ConfigArgs::default(), json: false, watch: false, poll_interval: 500 }
}

/// JSON emitted on stdout when a build fails (successful builds print core's `BuildReport`).
#[derive(Serialize)]
struct FailureJson<'a> {
    error: String,
    diagnostics: &'a [myfonty_core::Diagnostic],
}

pub fn run(args: BuildArgs, ui: &Ui) -> Result<(), CliError> {
    let Resolved { config, config_path } = overrides::resolve(args.dir.as_deref(), args.config.as_deref(), &args.cfg)?;
    if let Some(p) = &config_path {
        ui.detail(format!("using {}", p.display()));
    }
    if args.watch {
        let reload = || overrides::resolve(args.dir.as_deref(), args.config.as_deref(), &args.cfg).map(|r| r.config);
        let build = |cfg: &Config| report(build_once(cfg, ui), cfg, args.json, ui);
        return watch::run(&config, config_path.as_deref(), args.poll_interval, ui, reload, build);
    }
    report(build_once(&config, ui), &config, args.json, ui)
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
            ui.diagnostics(&rep.diagnostics);
            if ui::is_failure(&rep.diagnostics, cfg.strict) {
                return Err(CliError::Failed);
            }
            summarize(&rep, ui);
            Ok(())
        }
        Err(e) => {
            let err = CliError::Core(e);
            ui.diagnostics(&as_shown(err.diagnostics(), cfg.strict));
            if json {
                print_json(&FailureJson { error: err.message(), diagnostics: err.diagnostics() })?;
            }
            Err(err)
        }
    }
}

/// Under `--strict` core fails with the offending *warnings*; show them as the errors they
/// became so the message ("N error(s) found") matches what is printed. JSON keeps the originals.
fn as_shown(diags: &[myfonty_core::Diagnostic], strict: bool) -> Vec<myfonty_core::Diagnostic> {
    diags
        .iter()
        .cloned()
        .map(|mut d| {
            if strict && d.severity == myfonty_core::Severity::Warning {
                d.severity = myfonty_core::Severity::Error;
                d.message.push_str(" (warning promoted by --strict)");
            }
            d
        })
        .collect()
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
            glyph_count: 1,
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
    fn errors_keep_their_exit_code() {
        let ui = Ui::new(true, 0);
        let cfg = Config::default();
        let e = report(Err(Error::NotImplemented("x")), &cfg, false, &ui).unwrap_err();
        assert_eq!(e.exit_code(), 1);
        let e = report(Err(Error::Config("bad".into())), &cfg, false, &ui).unwrap_err();
        assert_eq!(e.exit_code(), 2);
    }
}
