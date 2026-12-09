//! `myfonty install`, `myfonty uninstall` and the `build --install` tail. All logic is core's
//! (`myfonty_core::install` / `uninstall`); this file resolves what to install, asks before
//! replacing an installed copy, and renders the result. See docs/INSTALL.md.

use std::io::IsTerminal;
use std::path::{Path, PathBuf};

use clap::{Args, ValueHint};
use myfonty_core::{Format, InstallOptions, InstallOutcome, InstallSource, Platform, SystemPlatform, UninstallReport};

use super::print_json;
use crate::error::CliError;
use crate::prompt::Prompter;
use crate::ui::Ui;

fn font_format(s: &str) -> Result<Format, String> {
    match s.to_ascii_lowercase().as_str() {
        "ttf" => Ok(Format::Ttf),
        "otf" => Ok(Format::Otf),
        _ => Err("expected ttf or otf".into()),
    }
}

#[derive(Debug, Args)]
pub struct InstallArgs {
    /// What to install: the project's output folder, a folder of fonts, a project file, or font files
    /// (default: the output folder of ./myfonty.toml).
    #[arg(value_name = "DIR|CONFIG|FONT", value_hint = ValueHint::AnyPath)]
    pub inputs: Vec<PathBuf>,

    /// Install only this format: ttf (default; otf when a style has no ttf) or otf. Never both.
    #[arg(short, long, value_name = "FMT", value_parser = font_format)]
    pub format: Option<Format>,

    /// Install the variable font (`<Family>-VF.ttf`) instead of the static fonts.
    #[arg(long)]
    pub variable: bool,

    /// Replace an installed copy without asking.
    #[arg(short, long)]
    pub yes: bool,

    /// Only copy the fonts into DIR (no registration, no fc-cache, no registry). For testing and
    /// portable use; the install record is kept in DIR.
    #[arg(long, value_name = "DIR", value_hint = ValueHint::DirPath)]
    pub dest: Option<PathBuf>,

    /// Print the result as JSON on stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct UninstallArgs {
    /// Project output folder or project file whose fonts to remove (default: ./myfonty.toml).
    #[arg(value_name = "DIR|CONFIG", value_hint = ValueHint::AnyPath)]
    pub input: Option<PathBuf>,

    /// Family to uninstall (repeatable); no build output needed.
    #[arg(long = "family", value_name = "NAME")]
    pub families: Vec<String>,

    /// The folder given to `install --dest`.
    #[arg(long, value_name = "DIR", value_hint = ValueHint::DirPath)]
    pub dest: Option<PathBuf>,

    /// Print the result as JSON on stdout.
    #[arg(long)]
    pub json: bool,
}

/// `build --install` and its companions (flattened into `BuildArgs`).
#[derive(Debug, Args, Default, Clone)]
pub struct BuildInstall {
    /// After a successful build, install the fonts for the current user (see `myfonty install`).
    #[arg(long, conflicts_with = "watch")]
    pub install: bool,

    /// With --install: the format to install, ttf (default) or otf.
    #[arg(long, value_name = "FMT", value_parser = font_format, requires = "install")]
    pub install_format: Option<Format>,

    /// With --install: install the variable font instead of the static fonts.
    #[arg(long, requires = "install")]
    pub install_variable: bool,

    /// With --install: replace an installed copy without asking.
    #[arg(short, long, requires = "install")]
    pub yes: bool,
}

/// Install `source`, asking before an installed copy is replaced.
pub fn install_fonts(
    platform: &dyn Platform,
    source: InstallSource,
    mut opts: InstallOptions,
    yes: bool,
    json: bool,
    ui: &Ui,
) -> Result<(), CliError> {
    opts.overwrite |= yes;
    let mut outcome = myfonty_core::install(platform, source, &opts).map_err(|e| fail(e, json, ui))?;
    if let InstallOutcome::AlreadyInstalled(c) = &outcome {
        let interactive = !json && std::io::stdin().is_terminal() && std::io::stderr().is_terminal();
        if !interactive {
            if json {
                print_json(&outcome)?;
            }
            ui.error(format!("{}; nothing was changed", c.not_replaced().message));
            return Err(CliError::Failed);
        }
        eprintln!("{} is already installed in {}: {}", c.family, c.destination.display(), c.summary);
        for f in &c.files {
            let what = if f.stale {
                "would be removed"
            } else if f.same_content {
                "identical"
            } else {
                "differs"
            };
            eprintln!("  {}  ({what})", f.file_name);
        }
        let mut p = Prompter::new(std::io::stdin().lock(), anstream::stderr());
        if !p.confirm("Replace the installed copy?", false)? {
            ui.log("Left the installed copy unchanged.");
            return Ok(());
        }
        opts.overwrite = true;
        outcome = myfonty_core::install(platform, source, &opts).map_err(|e| fail(e, json, ui))?;
    }
    if json {
        print_json(&outcome)?;
    }
    match &outcome {
        InstallOutcome::Installed(r) | InstallOutcome::UpToDate(r) => {
            ui.diagnostics(&r.diagnostics);
            let up_to_date = matches!(outcome, InstallOutcome::UpToDate(_));
            let n = r.files.len();
            let verb = if up_to_date {
                "Already up to date:"
            } else if r.copy_only {
                "Copied"
            } else {
                "Installed"
            };
            ui.success(format!("{verb} {n} font file(s) in {}", r.destination.display()));
            for f in &r.files {
                ui.log(format!("  {}{}", f.file_name, if f.replaced { "  (replaced)" } else { "" }));
            }
            if !up_to_date && !r.hint.is_empty() {
                ui.log(&r.hint);
            }
        }
        InstallOutcome::AlreadyInstalled(_) => unreachable!("overwrite was set"),
    }
    Ok(())
}

fn fail(e: myfonty_core::Error, json: bool, ui: &Ui) -> CliError {
    let err = CliError::Core(e);
    ui.diagnostics(err.diagnostics());
    if json {
        let _ = print_json(&serde_json::json!({"error": err.message(), "diagnostics": err.diagnostics()}));
    }
    err
}

enum Source {
    Dir(PathBuf),
    Files(Vec<PathBuf>),
}

impl Source {
    fn as_source(&self) -> InstallSource<'_> {
        match self {
            Source::Dir(d) => InstallSource::Dir(d),
            Source::Files(f) => InstallSource::Files(f),
        }
    }
}

fn is_font_file(p: &Path) -> bool {
    p.is_file()
        && p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("ttf") || e.eq_ignore_ascii_case("otf"))
}

fn has_fonts(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|rd| rd.flatten().any(|e| is_font_file(&e.path())))
}

/// The output folder of the project at `file`.
fn output_of(file: &Path) -> Result<PathBuf, CliError> {
    let cfg = myfonty_core::load_config(file)?;
    if cfg.output.dir.is_dir() {
        Ok(cfg.output.dir)
    } else {
        Err(CliError::Usage(format!(
            "{} has no output folder yet; run `myfonty build` first",
            cfg.output.dir.display()
        )))
    }
}

fn resolve(inputs: &[PathBuf]) -> Result<Source, CliError> {
    let project_in = |dir: Option<&Path>| crate::overrides::discover_config(dir, None);
    match inputs {
        [] => match project_in(None) {
            Some(p) => output_of(&p).map(Source::Dir),
            None => Err(CliError::Usage(
                "nothing to install: pass a folder, a project file or font files (no myfonty.toml in this folder)"
                    .into(),
            )),
        },
        [one] if one.is_dir() => {
            if has_fonts(one) {
                Ok(Source::Dir(one.clone()))
            } else if let Some(p) = project_in(Some(one)) {
                output_of(&p).map(Source::Dir)
            } else {
                Err(CliError::Usage(format!("{} contains no .ttf/.otf files and no project file", one.display())))
            }
        }
        [one] if myfonty_core::is_project_file(one) => output_of(one).map(Source::Dir),
        files if files.iter().all(|f| is_font_file(f)) => Ok(Source::Files(files.to_vec())),
        other => {
            if let Some(missing) = other.iter().find(|p| !p.exists()) {
                return Err(CliError::Usage(format!("{} does not exist", missing.display())));
            }
            Err(CliError::Usage("give one folder or project file, or only .ttf/.otf files".into()))
        }
    }
}

pub fn run(args: InstallArgs, ui: &Ui) -> Result<(), CliError> {
    let source = resolve(&args.inputs)?;
    let opts = InstallOptions { format: args.format, variable: args.variable, dest: args.dest, ..Default::default() };
    install_fonts(&SystemPlatform::new(), source.as_source(), opts, args.yes, args.json, ui)
}

pub fn run_uninstall(args: UninstallArgs, ui: &Ui) -> Result<(), CliError> {
    let mut families = args.families;
    if families.is_empty() {
        let inputs: Vec<PathBuf> = args.input.into_iter().collect();
        families = myfonty_core::source_families(resolve(&inputs)?.as_source())?;
    }
    let rep: UninstallReport = myfonty_core::uninstall(&SystemPlatform::new(), &families, args.dest.as_deref(), &[])?;
    if args.json {
        print_json(&rep)?;
    }
    ui.diagnostics(&rep.diagnostics);
    for e in &rep.entries {
        if e.installed {
            ui.success(format!("Uninstalled {}: {} file(s) removed", e.family, e.removed.len()));
        } else {
            ui.log(format!("{} is not installed by MyFonty; nothing to remove", e.family));
        }
    }
    Ok(())
}

/// The tail of `build --install`: install what that build produced. Errors become exit code 1.
pub fn after_build(rep: &myfonty_core::BuildReport, a: &BuildInstall, json: bool, ui: &Ui) -> Result<(), CliError> {
    let opts = InstallOptions { format: a.install_format, variable: a.install_variable, ..Default::default() };
    install_fonts(&SystemPlatform::new(), InstallSource::Report(rep), opts, a.yes, json, ui)
}
