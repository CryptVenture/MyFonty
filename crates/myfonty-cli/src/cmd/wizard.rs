use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};

use myfonty_core::{Config, Format, ScanResult};

use super::build;
use crate::cli::{CONFIG_FILE, FormatArg, WizardArgs, parse_format_arg, parse_master};
use crate::error::CliError;
use crate::prompt::Prompter;
use crate::template;
use crate::ui::{self, Ui};

/// Refuse to run without a terminal instead of hanging on a pipe or in CI.
pub fn ensure_interactive(stdin_tty: bool, stderr_tty: bool) -> Result<(), CliError> {
    if stdin_tty && stderr_tty {
        return Ok(());
    }
    Err(CliError::Usage(
        "the wizard needs an interactive terminal (stdin and stderr must be a TTY).\n\
         For scripts and CI use `myfonty init` to create myfonty.toml, edit it, then `myfonty build`,\n\
         or pass every setting as flags: `myfonty build DIR --family NAME --format ttf,woff2`."
            .into(),
    ))
}

pub fn run(args: WizardArgs, ui: &Ui) -> Result<(), CliError> {
    ensure_interactive(std::io::stdin().is_terminal(), std::io::stderr().is_terminal())?;
    let stdin = std::io::stdin();
    let mut p = Prompter::new(stdin.lock(), anstream::stderr());
    wizard(&mut p, &args, ui)
}

/// What the user chose.
#[derive(Debug)]
pub struct Outcome {
    pub config: Config,
    pub save: bool,
    pub build: bool,
}

fn wizard<R: BufRead, W: Write>(p: &mut Prompter<R, W>, args: &WizardArgs, ui: &Ui) -> Result<(), CliError> {
    let dir = args.dir.clone().unwrap_or_else(|| PathBuf::from("."));
    if !dir.is_dir() {
        return Err(CliError::Usage(format!("{} is not a folder", dir.display())));
    }
    let save_path = args.config.clone().unwrap_or_else(|| dir.join(CONFIG_FILE));

    p.say("MyFonty wizard: answer the questions, or press Enter to accept the [default].")?;
    let mut base = Config::default();
    if save_path.is_file()
        && p.confirm(&format!("Use the existing {} as the starting point?", save_path.display()), true)?
    {
        base = myfonty_core::load_config(&save_path)?;
    }
    base.input.dir = dir.clone();

    let scan = myfonty_core::scan(&base);
    match &scan {
        Ok(s) => p.say(&scan_summary(s, &dir))?,
        Err(e) => p.say(&format!("(could not scan {}: {e})", dir.display()))?,
    }

    let folder_name =
        std::fs::canonicalize(&dir).ok().and_then(|d| d.file_name().map(|n| n.to_string_lossy().into_owned()));
    let outcome = collect(p, base, folder_name.as_deref(), &save_path)?;
    let mut cfg = outcome.config;

    let mut anchor = dir.clone();
    if outcome.save {
        let mut to_save = cfg.clone();
        let same = match (
            save_path.parent().map(|d| if d.as_os_str().is_empty() { Path::new(".") } else { d }),
            Some(dir.as_path()),
        ) {
            (Some(a), Some(b)) => std::fs::canonicalize(a).ok() == std::fs::canonicalize(b).ok(),
            _ => false,
        };
        to_save.input.dir =
            if same { PathBuf::from(".") } else { std::fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone()) };
        let text = template::render(&to_save)?;
        std::fs::write(&save_path, text).map_err(|e| CliError::io(&save_path.display().to_string(), e))?;
        ui.success(format!("saved {}", save_path.display()));
        if let Some(parent) = save_path.parent().filter(|d| !d.as_os_str().is_empty()) {
            anchor = parent.to_path_buf();
        }
    }
    if outcome.build {
        if cfg.output.dir.is_relative() {
            cfg.output.dir = anchor.join(&cfg.output.dir);
        }
        let result = build::build_once(&cfg, ui);
        build::report(result, &cfg, false, ui)?;
    } else if outcome.save {
        ui.log("run `myfonty build` in that folder when you are ready");
    }
    Ok(())
}

fn scan_summary(s: &ScanResult, dir: &Path) -> String {
    let (errors, warnings, _) = ui::counts(&s.diagnostics);
    format!(
        "Found {} SVG file(s) in {} ({errors} error(s), {warnings} warning(s) in naming).",
        s.entries.len(),
        dir.display()
    )
}

fn yes_no(s: &str) -> Result<bool, String> {
    match s.to_ascii_lowercase().as_str() {
        "y" | "yes" | "true" | "on" => Ok(true),
        "n" | "no" | "false" | "off" => Ok(false),
        _ => Err("answer yes or no".into()),
    }
}

fn formats(s: &str) -> Result<std::collections::BTreeSet<Format>, String> {
    let mut set = std::collections::BTreeSet::new();
    for part in s.split([',', ' ']).filter(|x| !x.is_empty()) {
        match parse_format_arg(part)? {
            FormatArg::One(f) => {
                set.insert(f);
            }
            FormatArg::All => set.extend(Format::ALL),
            FormatArg::Project(_) => return Err(format!("`{part}` is a project file format, not a font format")),
        }
    }
    if set.is_empty() { Err("choose at least one format".into()) } else { Ok(set) }
}

fn num<T: std::str::FromStr>(s: &str) -> Result<T, String> {
    s.parse::<T>().map_err(|_| format!("`{s}` is not a valid number"))
}

fn list(set: &std::collections::BTreeSet<Format>) -> String {
    set.iter().map(|f| f.extension()).collect::<Vec<_>>().join(",")
}

/// The question flow. Pure over the prompter so tests can script it.
pub fn collect<R: BufRead, W: Write>(
    p: &mut Prompter<R, W>,
    mut cfg: Config,
    folder_name: Option<&str>,
    save_path: &Path,
) -> Result<Outcome, CliError> {
    let default_family = if cfg.names.family == Config::default().names.family {
        folder_name.unwrap_or(&cfg.names.family)
    } else {
        &cfg.names.family
    };
    let default_family = default_family.to_string();
    cfg.names.family = p.text("Font family name", &default_family)?;
    let style_default =
        if cfg.names.subfamily.is_empty() { "Regular".to_string() } else { cfg.names.subfamily.clone() };
    let style = p.text("Style name", &style_default)?;
    // "Regular" is the derived default; keep the config empty so weight/italic can still derive it.
    cfg.names.subfamily = if style == "Regular" { String::new() } else { style };
    cfg.names.version = p.text("Version", &cfg.names.version.clone())?;
    cfg.names.designer = p.text("Designer", &cfg.names.designer.clone())?;
    cfg.names.copyright = p.text("Copyright", &cfg.names.copyright.clone())?;
    cfg.names.license = p.text("License", &cfg.names.license.clone())?;
    cfg.output.formats =
        p.parsed("Formats (ttf,otf,woff,woff2,eot,svg or all)", &list(&cfg.output.formats), formats)?;
    cfg.output.dir = PathBuf::from(p.text("Output folder", &cfg.output.dir.display().to_string())?);
    cfg.features.ligatures =
        p.parsed("Build ligatures from files like f_i.svg? (yes/no)", yn(cfg.features.ligatures), yes_no)?;
    cfg.input.pua = p.parsed("Assign Private Use codepoints to unmapped files? (yes/no)", yn(cfg.input.pua), yes_no)?;

    add_weights(p, &mut cfg)?;

    if p.confirm("Adjust metrics and web options?", false)? {
        let m = &mut cfg.metrics;
        m.units_per_em = p.parsed("Units per em", &m.units_per_em.to_string(), num::<u16>)?;
        m.ascent = p.parsed("Ascent", &m.ascent.to_string(), num::<i16>)?;
        m.descent = p.parsed("Descent (positive)", &m.descent.to_string(), num::<i16>)?;
        m.cap_height = p.parsed("Cap height", &m.cap_height.to_string(), num::<i16>)?;
        m.side_bearing = p.parsed("Side bearing", &m.side_bearing.to_string(), num::<i16>)?;
        cfg.style.weight = p.parsed("Weight (400 regular, 700 bold)", &cfg.style.weight.to_string(), num::<u16>)?;
        cfg.style.italic = p.parsed("Italic? (yes/no)", yn(cfg.style.italic), yes_no)?;
        cfg.web.css = p.parsed("Write CSS? (yes/no)", yn(cfg.web.css), yes_no)?;
        cfg.web.specimen = p.parsed("Write specimen page? (yes/no)", yn(cfg.web.specimen), yes_no)?;
        cfg.strict = p.parsed("Treat warnings as errors? (yes/no)", yn(cfg.strict), yes_no)?;
    }

    let save = p.confirm(&format!("Save these settings to {}?", save_path.display()), true)?;
    let build = p.confirm("Build the fonts now?", true)?;
    Ok(Outcome { config: cfg, save, build })
}

/// "Add more weights? (none / synthesize / folders)": a comma separated `Name:Weight` list becomes
/// `[[masters]]`, either synthesized from the base or read from sibling folders named like the weight.
fn add_weights<R: BufRead, W: Write>(p: &mut Prompter<R, W>, cfg: &mut Config) -> Result<(), CliError> {
    if !cfg.masters.is_empty() {
        return Ok(());
    }
    let how = p.parsed("Add more weights? (none / synthesize / folders)", "none", |s| {
        match s.to_ascii_lowercase().as_str() {
            "none" | "n" | "no" => Ok(0),
            "synthesize" | "synth" | "s" => Ok(1),
            "folders" | "folder" | "f" => Ok(2),
            _ => Err("answer none, synthesize or folders".to_string()),
        }
    })?;
    if how == 0 {
        return Ok(());
    }
    let sibling_dir = |name: &str| -> PathBuf {
        let abs = std::fs::canonicalize(&cfg.input.dir).unwrap_or_else(|_| cfg.input.dir.clone());
        abs.parent().map_or_else(|| PathBuf::from(name), |d| d.join(name))
    };
    let input_dir = cfg.input.dir.clone();
    let parse = |s: &str| -> Result<Vec<myfonty_core::MasterConfig>, String> {
        let mut v = Vec::new();
        for part in s.split(',').map(str::trim).filter(|x| !x.is_empty()) {
            let mut m = parse_master(part)?;
            if how == 2 && m.dir.is_none() {
                m.dir = Some(sibling_dir(&m.name));
            }
            if how == 1 {
                m.dir = None;
            }
            v.push(m);
        }
        if v.is_empty() { Err("name at least one weight, like Light:300".into()) } else { Ok(v) }
    };
    let label = if how == 2 {
        format!("Weights as NAME:WEIGHT, one folder each next to {} (e.g. Light:300,Bold:700)", input_dir.display())
    } else {
        "Weights to synthesize as NAME:WEIGHT (e.g. Light:300,Bold:700)".to_string()
    };
    let masters = p.parsed(&label, "Light:300,Bold:700", parse)?;
    cfg.masters = masters;
    if let Err(e) = myfonty_core::validate_weights(cfg) {
        p.say(&format!("note: {e}. Fix it in myfonty.toml before building."))?;
    }
    Ok(())
}

fn yn(b: bool) -> &'static str {
    if b { "yes" } else { "no" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_without_tty() {
        let e = ensure_interactive(false, true).unwrap_err();
        assert_eq!(e.exit_code(), 2);
        assert!(e.message().contains("myfonty init"));
        assert!(ensure_interactive(true, false).is_err());
        assert!(ensure_interactive(true, true).is_ok());
    }

    fn run(script: &str, base: Config) -> Result<Outcome, CliError> {
        let mut p = Prompter::new(script.as_bytes(), Vec::new());
        collect(&mut p, base, Some("MyFolder"), Path::new("myfonty.toml"))
    }

    #[test]
    fn all_defaults_use_folder_name_and_default_formats() {
        // 10 text/yn prompts + weights(none) + advanced(n) + save + build, all accepting defaults
        let o = run(&"\n".repeat(14), Config::default()).unwrap();
        assert!(o.config.masters.is_empty());
        assert_eq!(o.config.names.family, "MyFolder");
        assert!(o.config.names.subfamily.is_empty());
        assert_eq!(o.config.output.formats, Config::default().output.formats);
        assert!(o.save && o.build);
        assert!(o.config.features.ligatures);
    }

    #[test]
    fn answers_are_applied_and_bad_answers_reprompted() {
        let script = "Acme\nBold\n2.0\nMe\n(c) Me\nOFL\nbogus\nttf, woff2\nout\nno\nyes\nnone\ny\n1024\n800\n200\n700\n40\n700\nyes\nyes\nno\nyes\nn\ny\n";
        let o = run(script, Config::default()).unwrap();
        let c = o.config;
        assert_eq!(c.names.family, "Acme");
        assert_eq!(c.names.subfamily, "Bold");
        assert_eq!(c.names.designer, "Me");
        assert_eq!(c.output.formats, [Format::Ttf, Format::Woff2].into());
        assert_eq!(c.output.dir, PathBuf::from("out"));
        assert!(!c.features.ligatures && c.input.pua);
        assert_eq!(c.metrics.units_per_em, 1024);
        assert_eq!(c.style.weight, 700);
        assert!(c.style.italic && c.web.css && !c.web.specimen && c.strict);
        assert!(!o.save && o.build);
    }

    #[test]
    fn truncated_input_errors_out() {
        assert_eq!(run("Acme\n", Config::default()).unwrap_err().exit_code(), 2);
    }

    #[test]
    fn weights_can_be_synthesized_or_taken_from_folders() {
        // 10 prompts (default), then the weight questions, then advanced / save / build defaults
        let base = "\n".repeat(9);
        let o = run(&format!("{base}\nbold\nsynthesize\nLight:300, Bold:700\n\n\n\n"), Config::default()).unwrap();
        assert_eq!(o.config.masters.len(), 2);
        assert!(o.config.masters.iter().all(|m| m.dir.is_none()));
        assert_eq!(o.config.masters[1].weight, 700);
        // `bold` is not an answer: re-asked; folders default to siblings of the input folder
        let mut cfg = Config::default();
        cfg.input.dir = PathBuf::from("/tmp/nonexistent-myfonty-wizard/Regular");
        let o = run(&format!("{base}\nfolders\nLight:300,Bold:700:/x/y\n\n\n\n"), cfg).unwrap();
        assert_eq!(o.config.masters[0].dir, Some(PathBuf::from("/tmp/nonexistent-myfonty-wizard/Light")));
        assert_eq!(o.config.masters[1].dir, Some(PathBuf::from("/x/y")));
        // a bad list is re-asked
        let o = run(&format!("{base}\nsynth\nnope\nLight:300\n\n\n\n"), Config::default()).unwrap();
        assert_eq!(o.config.masters.len(), 1);
    }
}
