//! One module per subcommand.

pub mod build;
pub mod completions;
pub mod info;
pub mod init;
pub mod install;
pub mod licenses;
pub mod man;
pub mod package;
pub mod project;
pub mod scan;
pub mod validate;
pub mod wizard;

use std::io::Write;

use crate::error::CliError;

/// Pretty-print a serialisable value as JSON on stdout.
pub fn print_json<T: serde::Serialize>(v: &T) -> Result<(), CliError> {
    let s = serde_json::to_string_pretty(v).map_err(|e| CliError::Io(format!("cannot serialise JSON: {e}")))?;
    let mut out = anstream::stdout();
    writeln!(out, "{s}").map_err(|e| CliError::io("stdout", e))
}

/// Write text to stdout (honours colour settings, maps EPIPE to a quiet exit).
pub fn print_out(text: &str) -> Result<(), CliError> {
    let mut out = anstream::stdout();
    out.write_all(text.as_bytes()).map_err(|e| CliError::io("stdout", e))
}

pub fn human_size(n: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{n} B") } else { format!("{v:.1} {}", UNITS[i]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(human_size(12), "12 B");
        assert_eq!(human_size(2048), "2.0 KB");
        assert_eq!(human_size(5 * 1024 * 1024), "5.0 MB");
    }
}
