//! Dev helper: writes the sample fixture font(s) so they can be inspected with other tools.
//!
//!     MYFONTY_DUMP_DIR=/tmp/out cargo run -p myfonty-sfnt --example dump_font
//!
//! Writes `<dir>/sample.ttf` (and `sample.otf` once the CFF writer is wired in). The directory
//! defaults to the current directory when the variable is unset.

#[path = "../tests/fixture/mod.rs"]
mod fixture;

use std::path::PathBuf;

fn main() {
    let dir = PathBuf::from(std::env::var_os("MYFONTY_DUMP_DIR").unwrap_or_else(|| ".".into()));
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("cannot create {}: {e}", dir.display());
        std::process::exit(1);
    }
    let font = fixture::sample_font();
    let mut failed = false;
    for (name, result) in
        [("sample.ttf", myfonty_sfnt::build_ttf(&font)), ("sample.otf", myfonty_sfnt::build_otf(&font))]
    {
        match result {
            Ok(bytes) => {
                let path = dir.join(name);
                match std::fs::write(&path, &bytes) {
                    Ok(()) => println!("wrote {} ({} bytes)", path.display(), bytes.len()),
                    Err(e) => {
                        eprintln!("write {}: {e}", path.display());
                        failed = true;
                    }
                }
                for d in myfonty_sfnt::validate(&bytes) {
                    println!("  [{:?}] {} {}", d.severity, d.code, d.message);
                }
            }
            Err(e) => println!("skipped {name}: {e}"),
        }
    }
    if failed {
        std::process::exit(1);
    }
}
