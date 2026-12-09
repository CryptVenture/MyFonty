use std::path::PathBuf;

use myfonty_core::Config;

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

pub fn run(args: InitArgs, ui: &Ui) -> Result<(), CliError> {
    let text = template::render(&initial_config(&args))?;
    if args.stdout {
        return print_out(&text);
    }
    if args.dir.exists() && !args.dir.is_dir() {
        return Err(CliError::Usage(format!("{} is not a directory", args.dir.display())));
    }
    std::fs::create_dir_all(&args.dir).map_err(|e| CliError::io(&args.dir.display().to_string(), e))?;
    let path = args.dir.join(CONFIG_FILE);
    if path.exists() && !args.force {
        return Err(CliError::Usage(format!("{} already exists (use --force to overwrite)", path.display())));
    }
    std::fs::write(&path, text).map_err(|e| CliError::io(&path.display().to_string(), e))?;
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
}
