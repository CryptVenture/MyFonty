use std::io::Write;
use std::path::PathBuf;

use myfonty_core::Diagnostic;
use serde::Serialize;

use super::print_json;
use crate::cli::ValidateArgs;
use crate::error::CliError;
use crate::ui::{self, Ui};

#[derive(Debug, Serialize)]
pub struct FileResult {
    pub file: PathBuf,
    pub ok: bool,
    /// Set when the file could not be read at all.
    pub error: Option<String>,
    pub diagnostics: Vec<Diagnostic>,
}

pub fn check_all(fonts: &[PathBuf], strict: bool) -> (Vec<FileResult>, bool) {
    let mut io_failed = false;
    let results = fonts
        .iter()
        .map(|f| match myfonty_core::validate_file(f) {
            Ok(diagnostics) => {
                FileResult { file: f.clone(), ok: !ui::is_failure(&diagnostics, strict), error: None, diagnostics }
            }
            Err(e) => {
                io_failed |= matches!(e, myfonty_core::Error::Io { .. });
                FileResult { file: f.clone(), ok: false, error: Some(e.to_string()), diagnostics: Vec::new() }
            }
        })
        .collect();
    (results, io_failed)
}

pub fn run(args: ValidateArgs, ui: &Ui) -> Result<(), CliError> {
    let (results, io_failed) = check_all(&args.fonts, args.strict);
    if args.json {
        print_json(&results)?;
    }
    let mut out = anstream::stdout();
    for r in &results {
        if let Some(e) = &r.error {
            ui.error(e);
        } else {
            ui.diagnostics_strict(&r.diagnostics, args.strict);
        }
        if !args.json && !ui.quiet {
            let (e, w, _) = ui::counts(&r.diagnostics);
            let status =
                if r.ok { format!("{}ok{:#}", ui::OK, ui::OK) } else { format!("{}FAIL{:#}", ui::ERROR, ui::ERROR) };
            writeln!(out, "{status}  {}  ({e} error(s), {w} warning(s))", r.file.display())
                .map_err(|e| CliError::io("stdout", e))?;
        }
    }
    if results.iter().all(|r| r.ok) {
        Ok(())
    } else if io_failed {
        Err(CliError::Io(format!("{} file(s) could not be read", results.iter().filter(|r| r.error.is_some()).count())))
    } else {
        Err(CliError::Failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_is_io_failure_with_json_entry() {
        let t = tempfile::tempdir().unwrap();
        let (r, io) = check_all(&[t.path().join("nope.ttf")], false);
        assert!(io && !r[0].ok && r[0].error.is_some());
    }
}
