use clap::CommandFactory;
use clap_complete::Shell;

use crate::cli::Cli;
use crate::error::CliError;

pub fn run(shell: Shell) -> Result<(), CliError> {
    let mut cmd = Cli::command();
    let mut buf = Vec::new();
    clap_complete::generate(shell, &mut cmd, "myfonty", &mut buf);
    super::print_out(&String::from_utf8_lossy(&buf))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shell_generates_something_mentioning_subcommands() {
        for shell in [Shell::Bash, Shell::Zsh, Shell::Fish, Shell::PowerShell, Shell::Elvish] {
            let mut cmd = Cli::command();
            let mut buf = Vec::new();
            clap_complete::generate(shell, &mut cmd, "myfonty", &mut buf);
            let s = String::from_utf8(buf).unwrap();
            assert!(s.contains("myfonty") && s.contains("wizard") && s.contains("scan"), "{shell:?}");
        }
    }
}
