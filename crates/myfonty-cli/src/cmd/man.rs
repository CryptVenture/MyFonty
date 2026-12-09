use std::path::{Path, PathBuf};

use clap::CommandFactory;
use clap_mangen::Man;

use crate::cli::Cli;
use crate::error::CliError;
use crate::ui::Ui;

/// Render the root page and one page per subcommand as `(file name, roff)`.
pub fn render_all() -> Result<Vec<(String, Vec<u8>)>, CliError> {
    let cmd = Cli::command();
    let mut pages = Vec::new();
    let mut render = |name: String, c: clap::Command| -> Result<(), CliError> {
        let mut buf = Vec::new();
        Man::new(c).render(&mut buf).map_err(|e| CliError::io("man page", e))?;
        pages.push((format!("{name}.1"), buf));
        Ok(())
    };
    render("myfonty".into(), cmd.clone())?;
    for sub in cmd.get_subcommands().filter(|s| !s.is_hide_set()) {
        let name = format!("myfonty-{}", sub.get_name());
        // clap_mangen names the page after the command, so give it the full dashed name.
        render(name.clone(), sub.clone().name(name))?;
    }
    Ok(pages)
}

pub fn run(out: Option<PathBuf>, ui: &Ui) -> Result<(), CliError> {
    let pages = render_all()?;
    match out {
        None => {
            let (_, root) = &pages[0];
            super::print_out(&String::from_utf8_lossy(root))
        }
        Some(dir) => {
            std::fs::create_dir_all(&dir).map_err(|e| CliError::io(&dir.display().to_string(), e))?;
            for (name, bytes) in &pages {
                let p: &Path = &dir;
                let path = p.join(name);
                std::fs::write(&path, bytes).map_err(|e| CliError::io(&path.display().to_string(), e))?;
                ui.detail(format!("wrote {}", path.display()));
            }
            ui.log(format!("wrote {} man pages to {}", pages.len(), dir.display()));
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_and_subcommand_pages() {
        let pages = render_all().unwrap();
        let names: Vec<_> = pages.iter().map(|(n, _)| n.as_str()).collect();
        assert!(
            names.contains(&"myfonty.1") && names.contains(&"myfonty-build.1") && names.contains(&"myfonty-wizard.1")
        );
        let root = String::from_utf8(pages[0].1.clone()).unwrap();
        assert!(root.contains(".TH myfonty"));
    }
}
