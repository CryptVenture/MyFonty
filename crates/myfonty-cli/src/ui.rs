//! Human-facing output: colour, verbosity, grouped diagnostics and the indicatif progress
//! bridge. Everything human goes to stderr; stdout is reserved for results / `--json`.

use std::io::{IsTerminal, Write};
use std::sync::Mutex;
use std::time::Duration;

use anstream::{eprintln, stderr};
use anstyle::{AnsiColor, Style};
use indicatif::{ProgressBar, ProgressDrawTarget, ProgressStyle};
use myfonty_core::{Diagnostic, ProgressEvent, ProgressSink, Severity, Stage};

pub const ERROR: Style = AnsiColor::Red.on_default().bold();
pub const WARN: Style = AnsiColor::Yellow.on_default().bold();
pub const INFO: Style = AnsiColor::Cyan.on_default();
pub const OK: Style = AnsiColor::Green.on_default().bold();
pub const DIM: Style = Style::new().dimmed();

#[derive(Debug, Clone, Copy)]
pub struct Ui {
    pub quiet: bool,
    pub verbose: u8,
}

impl Ui {
    pub fn new(quiet: bool, verbose: u8) -> Self {
        Self { quiet, verbose }
    }

    /// Normal status line (hidden by `--quiet`).
    pub fn log(&self, msg: impl std::fmt::Display) {
        if !self.quiet {
            eprintln!("{msg}");
        }
    }

    /// Extra detail, shown with `-v`.
    pub fn detail(&self, msg: impl std::fmt::Display) {
        if !self.quiet && self.verbose > 0 {
            eprintln!("{DIM}{msg}{DIM:#}");
        }
    }

    pub fn error(&self, msg: impl std::fmt::Display) {
        eprintln!("{ERROR}error{ERROR:#}: {msg}");
    }

    pub fn success(&self, msg: impl std::fmt::Display) {
        if !self.quiet {
            eprintln!("{OK}{msg}{OK:#}");
        }
    }

    /// Print diagnostics grouped by severity (errors, warnings, then infos with `-v`).
    pub fn diagnostics(&self, diags: &[Diagnostic]) {
        let mut err = stderr();
        let _ = write_diagnostics(&mut err, diags, self.quiet, self.verbose > 0);
    }

    /// Like [`Ui::diagnostics`], for commands that can fail on them: under `--strict` the
    /// warnings that make the command fail are shown as the errors they became, so they are
    /// printed even with `--quiet` (a failure must always show its cause).
    pub fn diagnostics_strict(&self, diags: &[Diagnostic], strict: bool) {
        self.diagnostics(&promote_strict(diags, strict));
    }

    /// Progress sink: an indicatif bar on a TTY, per-stage lines with `-v`, nothing otherwise.
    pub fn progress(&self) -> Progress {
        Progress::new(self.quiet, self.verbose > 0)
    }
}

pub fn counts(diags: &[Diagnostic]) -> (usize, usize, usize) {
    let n = |s| diags.iter().filter(|d| d.severity == s).count();
    (n(Severity::Error), n(Severity::Warning), n(Severity::Info))
}

/// True when the diagnostics make a build/validation fail (errors, or warnings if `strict`).
pub fn is_failure(diags: &[Diagnostic], strict: bool) -> bool {
    diags.iter().any(|d| d.severity == Severity::Error || (strict && d.severity == Severity::Warning))
}

/// Under `--strict` warnings are failures: mark them as errors (with a note) for display.
pub fn promote_strict(diags: &[Diagnostic], strict: bool) -> Vec<Diagnostic> {
    diags
        .iter()
        .cloned()
        .map(|mut d| {
            if strict && d.severity == Severity::Warning {
                d.severity = Severity::Error;
                d.message.push_str(" (warning promoted by --strict)");
            }
            d
        })
        .collect()
}

pub fn write_diagnostics(w: &mut dyn Write, diags: &[Diagnostic], quiet: bool, show_info: bool) -> std::io::Result<()> {
    let groups: [(Severity, &str, Style); 3] =
        [(Severity::Error, "error", ERROR), (Severity::Warning, "warning", WARN), (Severity::Info, "info", INFO)];
    for (sev, label, style) in groups {
        if quiet && sev != Severity::Error {
            continue;
        }
        if sev == Severity::Info && !show_info {
            continue;
        }
        for d in diags.iter().filter(|d| d.severity == sev) {
            writeln!(w, "{style}{label}[{}]{style:#} {}", d.code, d.message)?;
            let mut place = Vec::new();
            if let Some(f) = &d.file {
                place.push(format!("file {}", f.display()));
            }
            if let Some(g) = &d.glyph {
                place.push(format!("glyph {g}"));
            }
            if !place.is_empty() {
                writeln!(w, "  {DIM}--> {}{DIM:#}", place.join(", "))?;
            }
        }
    }
    Ok(())
}

fn stage_name(s: Stage) -> &'static str {
    match s {
        Stage::Scan => "scan",
        Stage::Import => "import",
        Stage::Build => "build",
        Stage::Encode => "encode",
        Stage::Validate => "validate",
        Stage::Write => "write",
        Stage::Done => "done",
    }
}

/// `ProgressSink` rendering to stderr.
pub struct Progress {
    bar: Option<ProgressBar>,
    verbose: bool,
    last_stage: Mutex<Option<Stage>>,
}

impl Progress {
    fn new(quiet: bool, verbose: bool) -> Self {
        let bar = (!quiet && std::io::stderr().is_terminal()).then(|| {
            let bar = ProgressBar::with_draw_target(Some(1), ProgressDrawTarget::stderr());
            bar.set_style(
                ProgressStyle::with_template("{spinner:.cyan} {prefix:>8} [{bar:30.cyan/blue}] {pos}/{len} {msg}")
                    .unwrap_or_else(|_| ProgressStyle::default_bar())
                    .progress_chars("=> "),
            );
            bar.enable_steady_tick(Duration::from_millis(100));
            bar
        });
        Self { bar, verbose: verbose && !quiet, last_stage: Mutex::new(None) }
    }

    /// Remove the bar from the terminal (call before printing the summary).
    pub fn finish(&self) {
        if let Some(b) = &self.bar {
            b.finish_and_clear();
        }
    }
}

impl ProgressSink for Progress {
    fn emit(&self, e: ProgressEvent) {
        if let Some(b) = &self.bar {
            b.set_length(e.total.max(1) as u64);
            b.set_position(e.current.min(e.total.max(1)) as u64);
            b.set_prefix(stage_name(e.stage));
            b.set_message(e.message);
        } else if self.verbose {
            let mut last = match self.last_stage.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            if *last != Some(e.stage) {
                *last = Some(e.stage);
                eprintln!("{DIM}[{}] {}{DIM:#}", stage_name(e.stage), e.message);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Diagnostic> {
        vec![
            Diagnostic::info("MF001", "found 3 files"),
            Diagnostic::warning("MF013", "unknown name").with_file("a/logo.svg"),
            Diagnostic::error("MF011", "duplicate").with_file("b.svg").with_glyph("A"),
        ]
    }

    fn render(quiet: bool, info: bool) -> String {
        let mut buf = Vec::new();
        write_diagnostics(&mut buf, &sample(), quiet, info).unwrap();
        String::from_utf8(buf).unwrap()
    }

    #[test]
    fn groups_errors_first_and_hides_info_by_default() {
        let s = render(false, false);
        let e = s.find("error[MF011]").unwrap();
        let w = s.find("warning[MF013]").unwrap();
        assert!(e < w);
        assert!(!s.contains("MF001"));
        assert!(s.contains("file b.svg, glyph A"));
    }

    #[test]
    fn verbose_shows_info_and_quiet_only_errors() {
        assert!(render(false, true).contains("info[MF001]"));
        let q = render(true, true);
        assert!(q.contains("MF011") && !q.contains("MF013") && !q.contains("MF001"));
    }

    #[test]
    fn strict_failures_survive_quiet() {
        let shown = promote_strict(&sample(), true);
        let mut buf = Vec::new();
        write_diagnostics(&mut buf, &shown, true, false).unwrap();
        let q = String::from_utf8(buf).unwrap();
        assert!(q.contains("error[MF013]") && q.contains("promoted by --strict"), "{q}");
        assert!(q.contains("error[MF011]"));
        // without --strict the warning stays a (hidden) warning
        let mut buf = Vec::new();
        write_diagnostics(&mut buf, &promote_strict(&sample(), false), true, false).unwrap();
        assert!(!String::from_utf8(buf).unwrap().contains("MF013"));
    }

    #[test]
    fn failure_rules() {
        let d = sample();
        assert!(is_failure(&d, false));
        assert!(!is_failure(&d[..2], false));
        assert!(is_failure(&d[..2], true));
        assert_eq!(counts(&d), (1, 1, 1));
    }
}
