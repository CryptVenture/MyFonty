//! `myfonty package`: zip an existing build without rebuilding (core: `package_existing`).

use std::path::Path;

use myfonty_core::{Config, DEFAULT_PROJECT_FILE};

use super::{human_size, print_json};
use crate::cli::PackageArgs;
use crate::error::CliError;
use crate::overrides::{self, apply_overrides};
use crate::ui::{self, Ui};

/// `myfonty.json` is also the name of the build manifest; a build folder is not a project.
fn project_in(dir: Option<&Path>) -> Option<std::path::PathBuf> {
    overrides::discover_config(dir, None).filter(|f| {
        let text = std::fs::read_to_string(f).unwrap_or_default();
        !(f.file_name().is_some_and(|n| n == "myfonty.json")
            && text.contains("\"schema\"")
            && text.contains("\"artifacts\""))
    })
}

/// The project to package: a project file, a folder holding one, or a folder with a build in it.
fn resolve(path: Option<&Path>, args: &PackageArgs) -> Result<Config, CliError> {
    args.cfg.reject_project_format()?;
    let (file, folder) = match path {
        Some(p) if p.is_file() => (Some(p.to_path_buf()), None),
        Some(p) if p.is_dir() => (project_in(Some(p)), Some(p)),
        Some(p) => return Err(CliError::Usage(format!("{} is neither a project file nor a folder", p.display()))),
        None => (project_in(None), None),
    };
    let mut cfg = match (&file, folder) {
        (Some(f), _) => myfonty_core::load_config(f)?,
        (None, Some(dir)) => {
            let mut c = Config::default();
            c.output.dir = dir.to_path_buf();
            c
        }
        (None, None) => {
            return Err(CliError::Usage(format!(
                "no {DEFAULT_PROJECT_FILE} here: pass the project file or the output folder of a build"
            )));
        }
    };
    apply_overrides(&mut cfg, &args.cfg);
    Ok(cfg)
}

pub fn run(args: PackageArgs, ui: &Ui) -> Result<(), CliError> {
    let cfg = resolve(args.path.as_deref(), &args)?;
    let rep = myfonty_core::package_existing(&cfg)?;
    if args.json {
        print_json(&rep)?;
    }
    ui.diagnostics_strict(&rep.diagnostics, cfg.strict);
    if ui::is_failure(&rep.diagnostics, cfg.strict) {
        return Err(CliError::Failed);
    }
    if let Some(z) = rep.artifacts.iter().rfind(|a| a.file_name.ends_with(".zip")) {
        ui.success(format!(
            "Packaged {} {}: {} ({})",
            rep.family,
            rep.version,
            rep.output_dir.join(&z.file_name).display(),
            human_size(z.size)
        ));
    }
    Ok(())
}
