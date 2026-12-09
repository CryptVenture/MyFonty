//! CLI error type and the exit-code contract (0 ok, 1 build/validation, 2 usage/config, 3 I/O).

use myfonty_core::{Diagnostic, Error};

pub const EXIT_OK: i32 = 0;
pub const EXIT_FAILED: i32 = 1;
pub const EXIT_USAGE: i32 = 2;
pub const EXIT_IO: i32 = 3;

#[derive(Debug)]
pub enum CliError {
    /// Bad invocation or configuration (exit 2).
    Usage(String),
    /// Error from `myfonty-core`; the variant decides the exit code.
    Core(Error),
    /// Operation finished but reported failures that were already printed (exit 1).
    Failed,
    /// Local I/O (stdout/stderr, template files, ...) (exit 3).
    Io(String),
    /// Reader of our stdout went away (`| head`); exit quietly.
    BrokenPipe,
}

impl CliError {
    pub fn exit_code(&self) -> i32 {
        match self {
            CliError::Usage(_) => EXIT_USAGE,
            CliError::Core(Error::Config(_)) => EXIT_USAGE,
            CliError::Core(Error::Io { .. }) | CliError::Io(_) => EXIT_IO,
            CliError::Core(_) | CliError::Failed => EXIT_FAILED,
            CliError::BrokenPipe => EXIT_OK,
        }
    }

    /// Diagnostics carried by the error, for grouped printing and JSON.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        match self {
            CliError::Core(Error::Diagnostics(d)) => d,
            _ => &[],
        }
    }

    pub fn message(&self) -> String {
        match self {
            CliError::Usage(m) | CliError::Io(m) => m.clone(),
            CliError::Core(e) => e.to_string(),
            CliError::Failed => "command reported failures (see above)".into(),
            CliError::BrokenPipe => String::new(),
        }
    }

    pub fn io(context: &str, e: std::io::Error) -> Self {
        if e.kind() == std::io::ErrorKind::BrokenPipe {
            CliError::BrokenPipe
        } else {
            CliError::Io(format!("{context}: {e}"))
        }
    }
}

impl From<Error> for CliError {
    fn from(e: Error) -> Self {
        CliError::Core(e)
    }
}

impl From<std::io::Error> for CliError {
    fn from(e: std::io::Error) -> Self {
        CliError::io("I/O error", e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn exit_codes() {
        assert_eq!(CliError::Usage("x".into()).exit_code(), 2);
        assert_eq!(CliError::Core(Error::Config("x".into())).exit_code(), 2);
        let io = Error::io(PathBuf::from("a"), std::io::Error::other("boom"));
        assert_eq!(CliError::Core(io).exit_code(), 3);
        assert_eq!(CliError::Io("x".into()).exit_code(), 3);
        assert_eq!(CliError::Core(Error::NotImplemented("x")).exit_code(), 1);
        assert_eq!(CliError::Core(Error::Build("x".into())).exit_code(), 1);
        assert_eq!(CliError::Core(Error::Diagnostics(vec![])).exit_code(), 1);
        assert_eq!(CliError::Failed.exit_code(), 1);
        assert_eq!(CliError::BrokenPipe.exit_code(), 0);
    }

    #[test]
    fn broken_pipe_is_quiet() {
        let e = std::io::Error::from(std::io::ErrorKind::BrokenPipe);
        assert!(matches!(CliError::from(e), CliError::BrokenPipe));
    }
}
