//! Output-side safety: where build results may be written and how.
//!
//! * `output.basename` must be a plain file name (no separators, no `..`).
//! * A build never overwrites an `.svg` file that lives inside the input folder (the SVG-font
//!   format writes `<basename>.svg`, which could otherwise destroy a glyph when `output.dir`
//!   is the input folder).
//! * Files are staged as hidden temp files in the output folder and renamed into place, so a
//!   failed or interrupted build never leaves a half-written font behind; every file is either
//!   the old complete one or the new complete one.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use myfonty_model::{Config, Error, Result};

/// Reject `output.basename` values that could name anything but a single file in the output folder.
pub(crate) fn validate_basename(basename: Option<&str>) -> Result<()> {
    let Some(name) = basename.filter(|n| !n.is_empty()) else { return Ok(()) };
    let bad = name.contains(['/', '\\']) || name.contains("..") || name.chars().any(char::is_control);
    if bad || name.chars().all(char::is_whitespace) {
        return Err(Error::Config(format!(
            "output.basename `{}` must be a plain file name: no path separators, `..` or control characters",
            name.escape_debug()
        )));
    }
    Ok(())
}

fn is_svg(name: &str) -> bool {
    Path::new(name).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("svg"))
}

/// Refuse to write a name that would replace an existing `.svg` inside the input folder or inside
/// any weight (master) folder. Compares real (canonical) locations, so symlinks and case-insensitive
/// disks are covered.
pub(crate) fn check_no_input_overwrite(cfg: &Config, names: &[String]) -> Result<()> {
    // A missing output folder cannot contain anything to overwrite.
    let Ok(out) = fs::canonicalize(&cfg.output.dir) else { return Ok(()) };
    for dir in crate::weights::glyph_dirs(cfg) {
        let Ok(input) = fs::canonicalize(dir) else { continue };
        if !out.starts_with(&input) {
            // The output folder is elsewhere; a symlink *inside* it is replaced, never followed.
            continue;
        }
        for name in names.iter().filter(|n| is_svg(n)) {
            let target = out.join(name);
            if fs::symlink_metadata(&target).is_ok() {
                return Err(Error::Config(format!(
                    "refusing to overwrite the input file `{}`: the output name `{name}` collides with an SVG in the input folder. Choose another `output.dir` or `output.basename`",
                    target.display()
                )));
            }
        }
    }
    Ok(())
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

pub(crate) fn temp_name(final_name: &str) -> String {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    format!(".{final_name}.{}.{nanos}.{}.tmp", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed))
}

fn cleanup(staged: &[(PathBuf, PathBuf)]) {
    for (tmp, _) in staged {
        let _ = fs::remove_file(tmp);
    }
}

/// Write every `(file name, bytes)` into `dir` through temp files + rename.
/// Nothing is written when one target is unusable (for example a directory of that name).
pub(crate) fn write_all(dir: &Path, files: &[(String, Vec<u8>)]) -> Result<()> {
    fs::create_dir_all(dir).map_err(|e| Error::io(dir, e))?;
    for (name, _) in files {
        let target = dir.join(name);
        if fs::symlink_metadata(&target).is_ok_and(|m| m.is_dir()) {
            return Err(Error::io(
                target,
                std::io::Error::new(std::io::ErrorKind::AlreadyExists, "a directory with this name exists"),
            ));
        }
    }
    let mut staged: Vec<(PathBuf, PathBuf)> = Vec::with_capacity(files.len());
    for (name, bytes) in files {
        let tmp = dir.join(temp_name(name));
        let result = fs::OpenOptions::new().write(true).create_new(true).open(&tmp).and_then(|mut f| {
            f.write_all(bytes)?;
            f.sync_all()
        });
        staged.push((tmp.clone(), dir.join(name)));
        if let Err(e) = result {
            cleanup(&staged);
            return Err(Error::io(tmp, e));
        }
    }
    for (i, (tmp, target)) in staged.iter().enumerate() {
        if let Err(e) = fs::rename(tmp, target) {
            cleanup(&staged[i..]);
            return Err(Error::io(target, e));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> =
            fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[test]
    fn basename_must_be_a_plain_name() {
        for ok in [None, Some(""), Some("MyFont"), Some("My Font-Bold_1.2"), Some("a.b")] {
            assert!(validate_basename(ok).is_ok(), "{ok:?}");
        }
        for bad in
            ["../x", "..", "a/b", "a\\b", "/etc/passwd", "C:\\x\\y", "x/../y", "a..b", "a\nb", "a\0b", "   ", "\t"]
        {
            assert!(matches!(validate_basename(Some(bad)), Err(Error::Config(_))), "{bad:?}");
        }
    }

    #[test]
    fn write_all_replaces_atomically_and_leaves_no_temp_files() {
        let t = tempfile::tempdir().unwrap();
        let out = t.path().join("dist/nested");
        fs::create_dir_all(&out).unwrap();
        fs::write(out.join("a.ttf"), b"old").unwrap();
        write_all(&out, &[("a.ttf".into(), b"new".to_vec()), ("b.css".into(), b"css".to_vec())]).unwrap();
        assert_eq!(fs::read(out.join("a.ttf")).unwrap(), b"new");
        assert_eq!(names(&out), ["a.ttf", "b.css"]);
    }

    #[test]
    fn unusable_target_writes_nothing_and_leaves_old_files_intact() {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join("a.ttf"), b"old").unwrap();
        fs::create_dir(t.path().join("b.woff")).unwrap();
        let err = write_all(t.path(), &[("a.ttf".into(), b"new".to_vec()), ("b.woff".into(), b"x".to_vec())]);
        assert!(matches!(err, Err(Error::Io { .. })));
        assert_eq!(fs::read(t.path().join("a.ttf")).unwrap(), b"old");
        assert_eq!(names(t.path()), ["a.ttf", "b.woff"], "no temp files left behind");
    }

    #[test]
    fn symlinked_target_is_replaced_not_followed() {
        #[cfg(unix)]
        {
            let t = tempfile::tempdir().unwrap();
            let victim = t.path().join("victim.txt");
            fs::write(&victim, b"precious").unwrap();
            let out = t.path().join("out");
            fs::create_dir(&out).unwrap();
            std::os::unix::fs::symlink(&victim, out.join("a.ttf")).unwrap();
            write_all(&out, &[("a.ttf".into(), b"font".to_vec())]).unwrap();
            assert_eq!(fs::read(&victim).unwrap(), b"precious");
            assert_eq!(fs::read(out.join("a.ttf")).unwrap(), b"font");
        }
    }

    fn cfg(input: &Path, output: &Path) -> Config {
        let mut c = Config::default();
        c.input.dir = input.to_path_buf();
        c.output.dir = output.to_path_buf();
        c
    }

    #[test]
    fn output_in_input_dir_may_not_replace_an_svg() {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join("MyFont-Regular.svg"), b"<svg/>").unwrap();
        fs::write(t.path().join("A.svg"), b"<svg/>").unwrap();
        let c = cfg(t.path(), t.path());
        let list = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(matches!(
            check_no_input_overwrite(&c, &list(&["MyFont-Regular.ttf", "MyFont-Regular.svg"])),
            Err(Error::Config(_))
        ));
        // other names, and non-svg outputs, are fine
        assert!(check_no_input_overwrite(&c, &list(&["Other.svg", "MyFont-Regular.ttf", "A.ttf"])).is_ok());
        // an output folder elsewhere never collides
        let other = tempfile::tempdir().unwrap();
        assert!(check_no_input_overwrite(&cfg(t.path(), other.path()), &list(&["A.svg"])).is_ok());
        // also when the output is a sub-folder of the input and the name exists there
        fs::create_dir(t.path().join("dist")).unwrap();
        fs::write(t.path().join("dist/F.svg"), b"<svg/>").unwrap();
        assert!(matches!(
            check_no_input_overwrite(&cfg(t.path(), &t.path().join("dist")), &list(&["F.svg"])),
            Err(Error::Config(_))
        ));
    }
}
