//! `myfonty` - command line front end. Contains no font logic: it maps flags onto `Config`,
//! calls `myfonty-core`, and renders the results (human logs on stderr, `--json` on stdout).

mod cli;
mod cmd;
mod error;
mod overrides;
mod prompt;
mod template;
mod ui;
mod watch;

use std::process::ExitCode;

use clap::{CommandFactory, Parser};

use cli::{Cli, Command};
use error::{CliError, EXIT_USAGE};
use ui::Ui;

/// Stack size of the thread that does all the work. The Windows main thread only gets 1 MiB
/// (Linux/macOS: 8 MiB) and clap's derive of the large `Cli` tree overflows that in debug
/// builds (STATUS_STACK_OVERFLOW before a single line of output), so never run on it.
const WORK_STACK_BYTES: usize = 16 * 1024 * 1024;

fn main() -> ExitCode {
    let worker = std::thread::Builder::new().name("myfonty-main".into()).stack_size(WORK_STACK_BYTES).spawn(real_main);
    match worker {
        Ok(handle) => handle.join().unwrap_or_else(|_| {
            // The panic message was already printed by the panic hook.
            ExitCode::from(101)
        }),
        // Could not even spawn a thread: fall back to the (smaller) main stack.
        Err(_) => real_main(),
    }
}

fn real_main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(c) => c,
        Err(e) => {
            // clap prints help/version to stdout (exit 0) and usage errors to stderr (exit 2).
            let code = if e.use_stderr() { EXIT_USAGE } else { 0 };
            let _ = e.print();
            return exit(code);
        }
    };
    set_color(&cli.color);
    let ui = Ui::new(cli.quiet, cli.verbose);
    match run(cli, &ui) {
        Ok(()) => exit(0),
        Err(e) => {
            if !matches!(e, CliError::BrokenPipe) {
                ui.error(e.message());
            }
            exit(e.exit_code())
        }
    }
}

fn exit(code: i32) -> ExitCode {
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

fn set_color(when: &str) {
    use anstream::ColorChoice;
    match when {
        "always" => ColorChoice::Always.write_global(),
        "never" => ColorChoice::Never.write_global(),
        _ => {}
    }
}

fn run(cli: Cli, ui: &Ui) -> Result<(), CliError> {
    match cli.command {
        Some(Command::Build(a)) => cmd::build::run(a, ui),
        Some(Command::Scan(a)) => cmd::scan::run(a, ui),
        Some(Command::Validate(a)) => cmd::validate::run(a, ui),
        Some(Command::Init(a)) => cmd::init::run(a, ui),
        Some(Command::Wizard(a)) => cmd::wizard::run(a, ui),
        Some(Command::Info(a)) => cmd::info::run(a, ui),
        Some(Command::Project(a)) => cmd::project::run(a, ui),
        Some(Command::Package(a)) => cmd::package::run(a, ui),
        Some(Command::Install(a)) => cmd::install::run(a, ui),
        Some(Command::Uninstall(a)) => cmd::install::run_uninstall(a, ui),
        Some(Command::Licenses(a)) => cmd::licenses::run(a),
        Some(Command::Completions { shell }) => cmd::completions::run(shell),
        Some(Command::Man { out }) => cmd::man::run(out, ui),
        None => {
            // No subcommand: behave like `build` when a project file is present, else show help.
            if overrides::discover_config(None, None).is_some() {
                let args = cmd::build::default_args();
                cmd::build::run(args, ui)
            } else {
                let mut c = Cli::command();
                c.print_help().map_err(CliError::from)?;
                Ok(())
            }
        }
    }
}
