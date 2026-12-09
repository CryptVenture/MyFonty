use std::path::{Path, PathBuf};

use myfonty_core::{Config, ProjectFormat, is_project_file};

use super::print_out;
use crate::cli::{CONFIG_FILE, InitArgs};
use crate::error::CliError;
use crate::overrides::apply_overrides;
use crate::template;
use crate::ui::Ui;

/// The config `init` writes: defaults, `input.dir = "."` (the file sits next to the SVGs),
/// then any flags.
pub fn initial_config(args: &InitArgs) -> Config {
    let mut cfg = Config::default();
    cfg.input.dir = PathBuf::from(".");
    apply_overrides(&mut cfg, &args.cfg);
    cfg
}

/// Where `init` writes and in which format: `DIR` may itself be a project file name
/// (`proj.json`); `--format toml|json` picks the format of `DIR/myfonty.<ext>` and must agree with
/// an explicit file name.
pub fn target(args: &InitArgs) -> Result<(PathBuf, ProjectFormat), CliError> {
    let asked = args.cfg.project_format();
    if is_project_file(&args.dir) {
        let by_name = ProjectFormat::from_path(&args.dir);
        if asked.is_some_and(|a| a != by_name) {
            return Err(CliError::Usage(format!(
                "--format {} contradicts the file name {}",
                asked.map(ProjectFormat::name).unwrap_or_default().to_lowercase(),
                args.dir.display()
            )));
        }
        return Ok((args.dir.clone(), by_name));
    }
    let format = asked.unwrap_or(ProjectFormat::Toml);
    let name = match format {
        ProjectFormat::Toml => CONFIG_FILE,
        ProjectFormat::Json => "myfonty.json",
    };
    Ok((args.dir.join(name), format))
}

pub fn run(args: InitArgs, ui: &Ui) -> Result<(), CliError> {
    let (path, format) = target(&args)?;
    // Stamp format_version / generator and keep `input.dir = "."` relative to the new file.
    let cfg = myfonty_core::config_for_project_file(&initial_config(&args), &path);
    if args.stdout {
        return match format {
            ProjectFormat::Toml => print_out(&template::render(&cfg)?),
            ProjectFormat::Json => print_out(&myfonty_core::serialize_config(&path, &cfg)?),
        };
    }
    let folder = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    if folder.exists() && !folder.is_dir() {
        return Err(CliError::Usage(format!("{} is not a directory", folder.display())));
    }
    std::fs::create_dir_all(folder).map_err(|e| CliError::io(&folder.display().to_string(), e))?;
    if path.exists() && !args.force {
        return Err(CliError::Usage(format!("{} already exists (use --force to overwrite)", path.display())));
    }
    match format {
        ProjectFormat::Toml => {
            let text = template::render(&cfg)?;
            myfonty_core::write_atomic(&path, text.as_bytes())?;
        }
        ProjectFormat::Json => myfonty_core::save_config(&path, &cfg)?,
    }
    ui.success(format!("wrote {}", path.display()));
    ui.log("next: put your SVG glyphs next to it, then run `myfonty build`");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{Cli, Command};
    use clap::Parser;

    fn init_args(extra: &[&str]) -> InitArgs {
        let mut argv = vec!["myfonty", "init"];
        argv.extend_from_slice(extra);
        match Cli::try_parse_from(argv).unwrap().command {
            Some(Command::Init(a)) => a,
            _ => unreachable!(),
        }
    }

    #[test]
    fn flags_flow_into_template_and_roundtrip() {
        let a = init_args(&["--family", "Acme", "--designer", "Me", "-f", "ttf,woff2", "--no-ligatures"]);
        let cfg = initial_config(&a);
        let text = template::render(&cfg).unwrap();
        let parsed: Config = toml::from_str(&text).unwrap();
        assert_eq!(parsed, cfg);
        assert_eq!(parsed.names.family, "Acme");
        assert!(!parsed.features.ligatures);
        assert_eq!(parsed.input.dir, PathBuf::from("."));
    }

    #[test]
    fn writes_file_and_refuses_overwrite() {
        let t = tempfile::tempdir().unwrap();
        let ui = Ui::new(true, 0);
        let dir = t.path().join("proj");
        let a = init_args(&[dir.to_str().unwrap()]);
        run(a, &ui).unwrap();
        assert!(dir.join(CONFIG_FILE).is_file());
        let again = init_args(&[dir.to_str().unwrap()]);
        assert_eq!(run(again, &ui).unwrap_err().exit_code(), 2);
        let forced = init_args(&[dir.to_str().unwrap(), "--force", "--family", "Z"]);
        run(forced, &ui).unwrap();
        let cfg = myfonty_core::load_config(&dir.join(CONFIG_FILE)).unwrap();
        assert_eq!(cfg.names.family, "Z");
    }

    #[test]
    fn target_follows_file_name_and_format_flag() {
        let t = |extra: &[&str]| target(&init_args(extra));
        assert_eq!(t(&[]).unwrap(), (PathBuf::from("./myfonty.toml"), ProjectFormat::Toml));
        assert_eq!(t(&["d", "--format", "json"]).unwrap(), (PathBuf::from("d/myfonty.json"), ProjectFormat::Json));
        assert_eq!(t(&["p.json"]).unwrap(), (PathBuf::from("p.json"), ProjectFormat::Json));
        assert_eq!(t(&["p.myfonty", "--format", "json"]).unwrap().1, ProjectFormat::Json);
        assert_eq!(t(&["p.toml", "--format", "toml"]).unwrap().1, ProjectFormat::Toml);
        assert!(t(&["p.toml", "--format", "json"]).is_err());
        // font formats alone do not change the project format
        assert_eq!(t(&["-f", "ttf"]).unwrap().1, ProjectFormat::Toml);
    }
}
