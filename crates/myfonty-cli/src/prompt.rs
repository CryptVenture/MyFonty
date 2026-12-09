//! Minimal line-based prompts over any reader/writer so the wizard is testable with
//! scripted input. Prompts are written to the writer (stderr in production).

use std::io::{BufRead, Write};

use crate::error::CliError;

pub struct Prompter<R: BufRead, W: Write> {
    input: R,
    out: W,
}

impl<R: BufRead, W: Write> Prompter<R, W> {
    pub fn new(input: R, out: W) -> Self {
        Self { input, out }
    }

    pub fn say(&mut self, text: &str) -> Result<(), CliError> {
        writeln!(self.out, "{text}").map_err(|e| CliError::io("prompt", e))
    }

    fn read_line(&mut self) -> Result<String, CliError> {
        let mut line = String::new();
        let n = self.input.read_line(&mut line).map_err(|e| CliError::io("reading input", e))?;
        if n == 0 {
            return Err(CliError::Usage("input ended before the wizard finished (nothing was written)".into()));
        }
        Ok(line.trim().to_string())
    }

    /// Free text with a default (shown in brackets); empty input accepts the default.
    pub fn text(&mut self, label: &str, default: &str) -> Result<String, CliError> {
        if default.is_empty() { write!(self.out, "{label}: ") } else { write!(self.out, "{label} [{default}]: ") }
            .and_then(|()| self.out.flush())
            .map_err(|e| CliError::io("prompt", e))?;
        let l = self.read_line()?;
        Ok(if l.is_empty() { default.to_string() } else { l })
    }

    pub fn confirm(&mut self, label: &str, default: bool) -> Result<bool, CliError> {
        let hint = if default { "Y/n" } else { "y/N" };
        loop {
            write!(self.out, "{label} [{hint}]: ")
                .and_then(|()| self.out.flush())
                .map_err(|e| CliError::io("prompt", e))?;
            match self.read_line()?.to_ascii_lowercase().as_str() {
                "" => return Ok(default),
                "y" | "yes" => return Ok(true),
                "n" | "no" => return Ok(false),
                _ => self.say("please answer y or n")?,
            }
        }
    }

    /// Prompt until `parse` accepts the answer (default is offered as the empty answer).
    pub fn parsed<T>(
        &mut self,
        label: &str,
        default: &str,
        parse: impl Fn(&str) -> Result<T, String>,
    ) -> Result<T, CliError> {
        loop {
            let ans = self.text(label, default)?;
            match parse(&ans) {
                Ok(v) => return Ok(v),
                Err(m) => self.say(&format!("  {m}"))?,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(input: &str) -> Prompter<&[u8], Vec<u8>> {
        Prompter::new(input.as_bytes(), Vec::new())
    }

    #[test]
    fn text_defaults_and_overrides() {
        let mut pr = p("\nhello\n");
        assert_eq!(pr.text("Name", "dflt").unwrap(), "dflt");
        assert_eq!(pr.text("Name", "dflt").unwrap(), "hello");
        assert!(String::from_utf8(pr.out.clone()).unwrap().contains("Name [dflt]: "));
    }

    #[test]
    fn confirm_retries_on_garbage() {
        let mut pr = p("maybe\nY\n\n");
        assert!(pr.confirm("ok", false).unwrap());
        assert!(!pr.confirm("ok", false).unwrap());
        assert!(pr.confirm("ok", true).unwrap_err().exit_code() == 2); // EOF
    }

    #[test]
    fn parsed_loops_until_valid() {
        let mut pr = p("abc\n42\n");
        let v = pr.parsed("n", "1", |s| s.parse::<u16>().map_err(|e| e.to_string())).unwrap();
        assert_eq!(v, 42);
    }

    #[test]
    fn eof_is_a_usage_error_not_a_hang() {
        let mut pr = p("");
        assert_eq!(pr.text("x", "y").unwrap_err().exit_code(), 2);
    }
}
