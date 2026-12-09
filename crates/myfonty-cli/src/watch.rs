//! `--watch`: poll file mtimes (no extra dependencies) and rebuild on change.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, SystemTime};

use myfonty_core::Config;

use crate::error::CliError;
use crate::ui::Ui;

/// path -> (mtime, size) for every watched file.
pub type Snapshot = BTreeMap<PathBuf, (Option<SystemTime>, u64)>;

fn stat(path: &Path) -> (Option<SystemTime>, u64) {
    match std::fs::metadata(path) {
        Ok(m) => (m.modified().ok(), m.len()),
        Err(_) => (None, 0),
    }
}

fn walk(dir: &Path, recursive: bool, skip: &Path, snap: &mut Snapshot) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.starts_with(skip) {
            continue;
        }
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_dir() {
            if recursive {
                walk(&p, true, skip, snap);
            }
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) {
            let s = stat(&p);
            snap.insert(p, s);
        }
    }
}

/// Snapshot of the SVG files under the input folder plus the config file. The output
/// directory is skipped so writing an SVG font into it cannot retrigger a build.
pub fn snapshot(cfg: &Config, config_path: Option<&Path>) -> Snapshot {
    let mut snap = Snapshot::new();
    walk(&cfg.input.dir, cfg.input.recursive, &cfg.output.dir, &mut snap);
    if let Some(p) = config_path {
        snap.insert(p.to_path_buf(), stat(p));
    }
    snap
}

/// Run `build` now and again after every change, forever (Ctrl-C ends the process).
/// Build failures are reported and do not stop the loop. After a change the configuration is
/// re-resolved through `reload` (config file + flags), so edits to `myfonty.toml` take effect;
/// a config that no longer loads keeps the previous one and reports the error.
pub fn run(
    initial: &Config,
    config_path: Option<&Path>,
    poll_ms: u64,
    ui: &Ui,
    mut reload: impl FnMut() -> Result<Config, CliError>,
    mut build: impl FnMut(&Config) -> Result<(), CliError>,
) -> Result<(), CliError> {
    let interval = Duration::from_millis(poll_ms.clamp(20, 60_000));
    let mut cfg = initial.clone();
    ui.log(format!("watching {} (Ctrl-C to stop)", cfg.input.dir.display()));
    loop {
        let before = snapshot(&cfg, config_path);
        match build(&cfg) {
            Ok(()) => {}
            Err(CliError::BrokenPipe) => return Ok(()),
            Err(e) => ui.error(e.message()),
        }
        // Wait for any change relative to the snapshot taken *before* the build.
        loop {
            sleep(interval);
            if snapshot(&cfg, config_path) != before {
                break;
            }
        }
        // Debounce: let a burst of writes settle.
        sleep(interval.min(Duration::from_millis(200)));
        ui.log("change detected, rebuilding...");
        match reload() {
            Ok(new) => cfg = new,
            Err(e) => ui.error(format!("cannot reload configuration: {}", e.message())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg_for(dir: &Path) -> Config {
        let mut c = Config::default();
        c.input.dir = dir.to_path_buf();
        c.output.dir = dir.join("dist");
        c
    }

    #[test]
    fn snapshot_tracks_svgs_and_config_but_not_output() {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join("a.svg"), "<svg/>").unwrap();
        std::fs::write(t.path().join("notes.txt"), "x").unwrap();
        std::fs::create_dir(t.path().join("dist")).unwrap();
        std::fs::write(t.path().join("dist/F.svg"), "<svg/>").unwrap();
        std::fs::create_dir(t.path().join("sub")).unwrap();
        std::fs::write(t.path().join("sub/b.SVG"), "<svg/>").unwrap();
        let conf = t.path().join("myfonty.toml");
        std::fs::write(&conf, "").unwrap();

        let mut cfg = cfg_for(t.path());
        let s = snapshot(&cfg, Some(&conf));
        assert_eq!(s.len(), 2, "{s:?}"); // a.svg + config; sub/ not recursive
        cfg.input.recursive = true;
        assert_eq!(snapshot(&cfg, Some(&conf)).len(), 3);
    }

    #[test]
    fn snapshot_changes_when_file_changes_or_appears() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join("a.svg");
        std::fs::write(&f, "<svg/>").unwrap();
        let cfg = cfg_for(t.path());
        let s1 = snapshot(&cfg, None);
        assert_eq!(s1, snapshot(&cfg, None));
        std::fs::write(&f, "<svg>longer</svg>").unwrap(); // size changes even with coarse mtimes
        let s2 = snapshot(&cfg, None);
        assert_ne!(s1, s2);
        std::fs::write(t.path().join("b.svg"), "<svg/>").unwrap();
        assert_ne!(s2, snapshot(&cfg, None));
    }
}
