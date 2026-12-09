//! `myfonty project show | convert | migrate`: thin wrappers over `myfonty_core`'s project API.

use std::fmt::Write as _;
use std::path::Path;

use myfonty_core::{
    CURRENT_FORMAT_VERSION, Config, Diagnostic, ProjectFormat, Severity, convert_project, is_project_file,
    metadata_advice, migrate_project, read_project,
};
use serde::Serialize;

use super::{print_json, print_out};
use crate::cli::{ProjectArgs, ProjectCommand, ProjectConvertArgs, ProjectMigrateArgs, ProjectShowArgs};
use crate::error::CliError;
use crate::ui::{self, Ui};

pub fn run(args: ProjectArgs, ui: &Ui) -> Result<(), CliError> {
    match args.command {
        ProjectCommand::Show(a) => show(&a, ui),
        ProjectCommand::Convert(a) => convert(&a, ui),
        ProjectCommand::Migrate(a) => migrate(&a, ui),
    }
}

/// `project show --json`.
#[derive(Serialize)]
struct ShowJson<'a> {
    file: String,
    format: ProjectFormat,
    /// `format_version` as written in the file (`null` when the file has none).
    declared_format_version: Option<u32>,
    current_format_version: u32,
    needs_migration: bool,
    /// The resolved configuration (relative paths made absolute, defaults filled in).
    config: &'a Config,
    advice: &'a [Diagnostic],
}

fn show(args: &ProjectShowArgs, ui: &Ui) -> Result<(), CliError> {
    let loaded = read_project(&args.file)?;
    let advice = metadata_advice(&loaded.config);
    if args.json {
        print_json(&ShowJson {
            file: args.file.display().to_string(),
            format: loaded.format,
            declared_format_version: loaded.declared_version,
            current_format_version: CURRENT_FORMAT_VERSION,
            needs_migration: loaded.needs_migration(),
            config: &loaded.config,
            advice: &advice,
        })?;
    } else {
        print_out(&summary(&args.file, &loaded.config, loaded.format, loaded.declared_version))?;
        if loaded.needs_migration() {
            ui.log(format!(
                "note: this file has no current format_version; run `myfonty project migrate {}`",
                args.file.display()
            ));
        }
    }
    // The review is the point of `show`, so infos are printed too (not only with -v).
    if !advice.is_empty() && !ui.quiet {
        let mut err = anstream::stderr();
        let _ = ui::write_diagnostics(&mut err, &advice, false, true);
    }
    if args.strict && advice.iter().any(|d| d.severity == Severity::Warning) {
        return Err(CliError::Failed);
    }
    Ok(())
}

/// Human summary printed on stdout.
fn summary(file: &Path, cfg: &Config, format: ProjectFormat, declared: Option<u32>) -> String {
    let mut s = String::new();
    let version = declared.map_or_else(|| "no format_version".to_string(), |v| format!("format_version {v}"));
    let _ = writeln!(s, "Project       {} ({}, {version})", file.display(), format.name());
    let n = &cfg.names;
    let style = if n.subfamily.is_empty() { "(derived)" } else { n.subfamily.as_str() };
    let _ = writeln!(s, "Font          {} / {style}, version {}", n.family, n.version);
    let _ = writeln!(s, "Designer      {}", if n.designer.is_empty() { "-" } else { n.designer.as_str() });
    let _ = writeln!(s, "Copyright     {}", if n.copyright.is_empty() { "-" } else { n.copyright.as_str() });
    let license = [n.license.as_str(), n.license_url.as_str()]
        .into_iter()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let _ = writeln!(s, "License       {}", if license.is_empty() { "-" } else { license.as_str() });
    let _ = writeln!(s, "Vendor ID     {}", n.vendor_id);
    let _ = writeln!(
        s,
        "Input         {}{}",
        cfg.input.dir.display(),
        if cfg.input.recursive { " (recursive)" } else { "" }
    );
    let formats = cfg.output.formats.iter().map(|f| f.extension()).collect::<Vec<_>>().join(", ");
    let _ = writeln!(s, "Output        {} [{formats}]", cfg.output.dir.display());
    let bump = serde_json::to_value(cfg.output.bump_version)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default();
    let _ = writeln!(s, "Bump version  {bump}");
    if !cfg.masters.is_empty() {
        let _ = writeln!(s, "Weights       {}", weights_line(cfg));
        let outputs = [("variable font", cfg.variable.enabled), ("static instances", cfg.variable.static_instances)]
            .iter()
            .filter(|(_, on)| *on)
            .map(|(n, _)| *n)
            .collect::<Vec<_>>()
            .join(" + ");
        let _ = writeln!(s, "Weight output {outputs}");
    }
    let _ = writeln!(s, "Overrides     {} per-glyph", cfg.glyphs.len());
    let _ = writeln!(s, "Strict        {}", if cfg.strict { "yes" } else { "no" });
    s
}

/// `Light 300 (synthesized), Regular 400 (base), Bold 700 (folder bold), Medium 500 (instance)`, by weight.
fn weights_line(cfg: &Config) -> String {
    let base = if cfg.names.subfamily.is_empty() { "Regular" } else { cfg.names.subfamily.as_str() };
    let mut v: Vec<(u16, String)> = vec![(cfg.style.weight, format!("{base} {} (base)", cfg.style.weight))];
    for m in &cfg.masters {
        let how = match &m.dir {
            Some(d) => format!("folder {}", d.display()),
            None => "synthesized".into(),
        };
        v.push((m.weight, format!("{} {} ({how})", m.name, m.weight)));
    }
    for i in &cfg.instances {
        v.push((i.weight, format!("{} {} (instance)", i.name, i.weight)));
    }
    v.sort_by_key(|(w, _)| *w);
    v.into_iter().map(|(_, t)| t).collect::<Vec<_>>().join(", ")
}

fn require_project_name(p: &Path, what: &str) -> Result<(), CliError> {
    if is_project_file(p) {
        Ok(())
    } else {
        Err(CliError::Usage(format!("{what} {} must end in .toml, .json or .myfonty", p.display())))
    }
}

fn convert(args: &ProjectConvertArgs, ui: &Ui) -> Result<(), CliError> {
    require_project_name(&args.to, "the target file")?;
    if same_file(&args.from, &args.to) {
        return Err(CliError::Usage(
            "FROM and TO are the same file (use `myfonty project migrate` to update a file in place)".into(),
        ));
    }
    if args.to.exists() && !args.force {
        return Err(CliError::Usage(format!("{} already exists (use --force to overwrite)", args.to.display())));
    }
    convert_project(&args.from, &args.to)?;
    ui.success(format!(
        "converted {} ({}) -> {} ({})",
        args.from.display(),
        ProjectFormat::from_path(&args.from).name(),
        args.to.display(),
        ProjectFormat::from_path(&args.to).name()
    ));
    Ok(())
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

fn migrate(args: &ProjectMigrateArgs, ui: &Ui) -> Result<(), CliError> {
    let out = migrate_project(&args.file)?;
    match &out.backup {
        Some(bak) => ui.success(format!(
            "migrated {} from format_version {} to {} (original kept as {})",
            args.file.display(),
            out.from_version,
            out.to_version,
            bak.display()
        )),
        None => {
            ui.log(format!("{} is already at format_version {}; nothing to do", args.file.display(), out.to_version))
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_lists_the_key_facts() {
        let mut c = Config::default();
        c.names.family = "Acme".into();
        c.glyphs.insert("a".into(), Default::default());
        let s = summary(Path::new("p.toml"), &c, ProjectFormat::Toml, Some(1));
        for needle in [
            "p.toml (TOML, format_version 1)",
            "Acme / (derived), version 1.000",
            "Vendor ID     NONE",
            "Bump version  none",
            "1 per-glyph",
            "ttf, otf, woff, woff2",
        ] {
            assert!(s.contains(needle), "{needle} missing from\n{s}");
        }
        assert!(summary(Path::new("p.json"), &c, ProjectFormat::Json, None).contains("(JSON, no format_version)"));
        assert!(!s.contains("Weights"), "single-style projects have no weights line");
    }

    #[test]
    #[allow(clippy::field_reassign_with_default)]
    fn summary_lists_the_weights() {
        use myfonty_core::{InstanceConfig, MasterConfig};
        let mut c = Config::default();
        c.masters = vec![
            MasterConfig { name: "Bold".into(), weight: 700, dir: Some("bold".into()), grow: None },
            MasterConfig { name: "Light".into(), weight: 300, dir: None, grow: None },
        ];
        c.instances = vec![InstanceConfig { name: "Medium".into(), weight: 500 }];
        c.variable.static_instances = false;
        let s = summary(Path::new("p.toml"), &c, ProjectFormat::Toml, Some(1));
        assert!(
            s.contains("Weights       Light 300 (synthesized), Regular 400 (base), Medium 500 (instance), Bold 700 (folder bold)"),
            "{s}"
        );
        assert!(s.contains("Weight output variable font\n"), "{s}");
    }
}
