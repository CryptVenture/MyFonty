//! `myfonty install` / `uninstall` through the real binary, always with `--dest <tempdir>` (copy
//! only): the real font folders, registry and `fc-cache` are never touched by an automated test.
//! The platform-specific parts are unit-tested in `myfonty-core` with a fake platform.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;

use myfonty_core::Format;
use myfonty_e2e::fixtures::Layout;
use myfonty_e2e::harness::*;

fn myfonty_bin() -> &'static Path {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| {
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
        let out = Command::new(&cargo)
            .args(["build", "-q", "-p", "myfonty-cli", "--message-format=json-render-diagnostics"])
            .current_dir(&root)
            .stderr(Stdio::inherit())
            .output()
            .expect("cargo build myfonty-cli");
        assert!(out.status.success(), "building myfonty-cli failed");
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .find(|v| {
                v["reason"] == "compiler-artifact" && v["target"]["name"] == "myfonty" && v["executable"].is_string()
            })
            .map(|v| PathBuf::from(v["executable"].as_str().unwrap()))
            .expect("myfonty executable")
    })
}

fn run(args: &[&std::ffi::OsStr]) -> Output {
    Command::new(myfonty_bin()).args(args).stdin(Stdio::null()).output().expect("run myfonty")
}

fn os(s: &str) -> &std::ffi::OsStr {
    s.as_ref()
}

/// Build the alphabet fixture as TTF + OTF into `<tmp>/dist`.
fn built() -> (Project, PathBuf) {
    let (p, _) = Project::alphabet(Layout::Frame);
    let mut cfg = p.config("dist");
    cfg.output.formats = [Format::Ttf, Format::Otf, Format::Woff2].into();
    let rep = build(&cfg);
    (p, rep.output_dir)
}

fn listing(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.'))
        .collect();
    v.sort();
    v
}

#[test]
fn install_dest_copies_the_ttf_byte_for_byte_and_fonttools_ots_accept_it() {
    let (p, out) = built();
    let dest = p.tmp.path().join("dest");
    let o = run(&[os("install"), out.as_os_str(), os("--dest"), dest.as_os_str(), os("--json")]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let json: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(json["status"], "installed");
    let names = listing(&dest);
    assert_eq!(names.len(), 1, "one file per style, never TTF and OTF both, never woff2: {names:?}");
    assert!(names[0].ends_with(".ttf"));
    let copy = std::fs::read(dest.join(&names[0])).unwrap();
    assert_eq!(copy, std::fs::read(out.join(&names[0])).unwrap());
    assert!(myfonty_sfnt::validate(&copy).iter().all(|d| d.severity != myfonty_core::Severity::Error));
    if let Some(py) = python() {
        let ok = Command::new(&py)
            .args(["-c", "import sys; from fontTools.ttLib import TTFont; TTFont(sys.argv[1]); print('ok')"])
            .arg(dest.join(&names[0]))
            .output()
            .unwrap();
        assert!(ok.status.success(), "fontTools: {}", String::from_utf8_lossy(&ok.stderr));
        let ots = Command::new(&py).args(["-m", "ots"]).arg(dest.join(&names[0])).output().unwrap();
        assert!(
            ots.status.success(),
            "OTS: {}{}",
            String::from_utf8_lossy(&ots.stdout),
            String::from_utf8_lossy(&ots.stderr)
        );
    } else {
        assert!(
            std::env::var_os("MYFONTY_REQUIRE_PYTHON").is_none(),
            "MYFONTY_REQUIRE_PYTHON is set but MYFONTY_PYTHON is not"
        );
    }
}

#[test]
fn format_flag_picks_the_otf() {
    let (p, out) = built();
    let dest = p.tmp.path().join("dest");
    let o = run(&[os("install"), out.as_os_str(), os("--format"), os("otf"), os("--dest"), dest.as_os_str()]);
    assert!(o.status.success());
    assert!(listing(&dest)[0].ends_with(".otf") && listing(&dest).len() == 1);
}

#[test]
fn reinstall_identical_is_up_to_date_and_changed_needs_yes_without_a_terminal() {
    let (p, out) = built();
    let dest = p.tmp.path().join("dest");
    let install = |extra: &[&str], dir: &Path| {
        let mut a: Vec<&std::ffi::OsStr> = vec![os("install"), dir.as_os_str(), os("--dest"), dest.as_os_str()];
        a.extend(extra.iter().map(|s| os(s)));
        run(&a)
    };
    assert!(install(&[], &out).status.success());
    let again = install(&["--json"], &out);
    assert!(again.status.success());
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&again.stdout).unwrap()["status"], "up-to-date");

    // A different build of the same family (new version) differs from the installed copy.
    let (_, out2) = {
        let mut cfg = p.config("dist2");
        cfg.names.version = "2.000".into();
        cfg.output.formats = [Format::Ttf].into();
        (0, build(&cfg).output_dir)
    };
    let name = listing(&dest).remove(0);
    let before = std::fs::read(dest.join(&name)).unwrap();
    let no = install(&["--json"], &out2);
    assert_eq!(no.status.code(), Some(1), "non-interactive without --yes exits 1");
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&no.stdout).unwrap()["status"], "already-installed");
    assert!(String::from_utf8_lossy(&no.stderr).contains("not replaced"));
    assert_eq!(std::fs::read(dest.join(&name)).unwrap(), before, "nothing was written");

    let yes = install(&["--yes"], &out2);
    assert!(yes.status.success(), "{}", String::from_utf8_lossy(&yes.stderr));
    assert_ne!(std::fs::read(dest.join(&name)).unwrap(), before);
    assert_eq!(listing(&dest), std::slice::from_ref(&name));
}

#[test]
fn uninstall_removes_only_what_was_installed() {
    let (p, out) = built();
    let dest = p.tmp.path().join("dest");
    std::fs::create_dir_all(&dest).unwrap();
    std::fs::write(dest.join("Other.ttf"), b"not ours").unwrap();
    assert!(run(&[os("install"), out.as_os_str(), os("--dest"), dest.as_os_str()]).status.success());
    let u = run(&[os("uninstall"), out.as_os_str(), os("--dest"), dest.as_os_str()]);
    assert!(u.status.success(), "{}", String::from_utf8_lossy(&u.stderr));
    assert_eq!(listing(&dest), ["Other.ttf"]);
    let again = run(&[os("uninstall"), out.as_os_str(), os("--dest"), dest.as_os_str()]);
    assert!(again.status.success() && String::from_utf8_lossy(&again.stderr).contains("not installed"));
}

#[test]
fn usage_and_refusal_exit_codes() {
    let (p, out) = built();
    let dest = p.tmp.path().join("dest");
    assert_eq!(run(&[os("install"), os("/definitely/not/here")]).status.code(), Some(2));
    assert_eq!(run(&[os("install"), os("--format"), os("woff2")]).status.code(), Some(2));
    let junk = p.tmp.path().join("junk.ttf");
    std::fs::write(&junk, b"not a font").unwrap();
    let o = run(&[os("install"), junk.as_os_str(), os("--dest"), dest.as_os_str()]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("MF133"));
    assert!(!dest.exists(), "a refused install writes nothing");
    // nothing installable in a woff2-only build
    let mut cfg = p.config("web");
    cfg.output.formats = [Format::Woff2].into();
    let web = build(&cfg).output_dir;
    let o = run(&[os("install"), web.as_os_str(), os("--dest"), dest.as_os_str()]);
    assert_eq!(o.status.code(), Some(2), "a folder without fonts is a usage error");
    let _ = out;
}

#[test]
fn build_install_installs_after_a_successful_build() {
    let (p, _) = Project::alphabet(Layout::Frame);
    let dest_note = p.tmp.path().join("dist");
    // `build --install` always installs to the platform folder, so only its refusal path is run here:
    // a woff2-only build has nothing to install and must exit 1 *after* building.
    let o = run(&[
        os("build"),
        p.input.as_os_str(),
        os("-o"),
        dest_note.as_os_str(),
        os("-f"),
        os("woff2"),
        os("--install"),
        os("-q"),
    ]);
    assert_eq!(o.status.code(), Some(1), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(dest_note.join("myfonty.json").exists(), "the build itself succeeded");
    assert!(String::from_utf8_lossy(&o.stderr).contains("MF136"));
}
