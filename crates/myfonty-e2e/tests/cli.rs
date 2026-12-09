//! Smoke tests for the `myfonty` binary. The binary lives in another package, so it is built with
//! `cargo build -p myfonty-cli` (once per test run) and invoked from the target directory.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

use myfonty_core::Format;
use myfonty_e2e::check::*;
use myfonty_e2e::fixtures::Layout;
use myfonty_e2e::harness::*;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// Build the CLI once and return the path to the executable.
fn myfonty_bin() -> &'static Path {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| {
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let root = workspace_root();
        let status = Command::new(&cargo)
            .args(["build", "-q", "-p", "myfonty-cli", "--message-format=json-render-diagnostics"])
            .current_dir(&root)
            .stderr(std::process::Stdio::inherit())
            .output()
            .expect("cargo build myfonty-cli");
        assert!(status.status.success(), "building myfonty-cli failed");
        // Find the executable path in cargo's JSON stream.
        let stdout = String::from_utf8_lossy(&status.stdout);
        for line in stdout.lines() {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(line)
                && v["reason"] == "compiler-artifact"
                && v["target"]["name"] == "myfonty"
                && let Some(exe) = v["executable"].as_str()
            {
                return PathBuf::from(exe);
            }
        }
        panic!("cargo did not report the myfonty executable");
    })
}

fn run(cwd: &Path, args: &[&str]) -> Output {
    Command::new(myfonty_bin())
        .args(args)
        .current_dir(cwd)
        .env_remove("SOURCE_DATE_EPOCH")
        .env("NO_COLOR", "1")
        .output()
        .expect("run myfonty")
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn ok(o: &Output) {
    assert!(
        o.status.success(),
        "exit {:?}\nstdout:\n{}\nstderr:\n{}",
        o.status.code(),
        text(&o.stdout),
        text(&o.stderr)
    );
}

#[test]
fn version_and_help() {
    let tmp = tempfile::tempdir().unwrap();
    let v = run(tmp.path(), &["--version"]);
    ok(&v);
    assert!(text(&v.stdout).starts_with("myfonty "), "{}", text(&v.stdout));
    let h = run(tmp.path(), &["--help"]);
    ok(&h);
    let help = text(&h.stdout);
    for sub in ["build", "scan", "validate", "init"] {
        assert!(help.contains(sub), "help lacks `{sub}`");
    }
}

#[test]
fn build_writes_fonts_and_json_report() {
    let (project, _) = Project::alphabet(Layout::Tight);
    let out = project.tmp.path().join("cli-out");
    let o = run(
        project.tmp.path(),
        &[
            "build",
            project.input.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
            "--family",
            FAMILY,
            "-f",
            "ttf,otf,woff,woff2",
            "--timestamp",
            "1700000000",
            "--json",
        ],
    );
    // `logo.svg` is only a warning, so the build succeeds.
    ok(&o);
    let report: serde_json::Value =
        serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", text(&o.stdout)));
    let artifacts = report["artifacts"].as_array().expect("artifacts[]");
    assert!(artifacts.iter().any(|a| a["file_name"].as_str().is_some_and(|n| n.ends_with(".woff2"))));
    assert!(report["glyph_count"].as_u64().unwrap() > 60);
    assert!(report["diagnostics"].as_array().unwrap().iter().any(|d| d["code"] == "MF013"));

    let ttf_name = artifacts.iter().find_map(|a| a["file_name"].as_str().filter(|n| n.ends_with(".ttf"))).unwrap();
    let ttf = std::fs::read(out.join(ttf_name)).unwrap();
    assert_container_valid(&ttf);
    Sfnt::parse(&ttf).assert_sane(report["glyph_count"].as_u64().unwrap() as usize);
    // Only the requested formats exist.
    assert!(!std::fs::read_dir(&out).unwrap().any(|e| e.unwrap().path().extension().is_some_and(|x| x == "eot")));
}

#[test]
fn cli_and_library_produce_identical_bytes() {
    let (project, _) = Project::alphabet(Layout::Frame);
    let out = project.tmp.path().join("cli-out");
    ok(&run(
        project.tmp.path(),
        &[
            "build",
            project.input.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
            "--family",
            FAMILY,
            "-f",
            "ttf,otf,woff,woff2",
            "--timestamp",
            &TIMESTAMP.to_string(),
            "-q",
        ],
    ));
    let mut cfg = project.config("lib-out");
    cfg.output.formats = [Format::Ttf, Format::Otf, Format::Woff, Format::Woff2].into();
    let report = build(&cfg);
    for f in [Format::Ttf, Format::Otf, Format::Woff, Format::Woff2] {
        let lib = read_artifact(&report, f);
        let name = artifact_path(&report, f).file_name().unwrap().to_owned();
        let cli = std::fs::read(out.join(&name)).unwrap_or_else(|e| panic!("CLI did not write {name:?}: {e}"));
        assert!(lib == cli, "{name:?}: CLI output differs from library output");
    }
}

#[test]
fn scan_lists_mappings_without_building() {
    let (project, _) = Project::alphabet(Layout::Tight);
    let o = run(project.tmp.path(), &["scan", project.input.to_str().unwrap(), "--json"]);
    ok(&o);
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).expect("scan --json");
    let entries = v["entries"].as_array().expect("entries[]");
    assert!(entries.len() > 60);
    assert!(entries.iter().any(|e| e["stem"] == "f_i"));
    assert!(!project.tmp.path().join("dist").exists(), "scan must not write files");
}

#[test]
fn validate_and_info() {
    let (project, _) = Project::alphabet(Layout::Tight);
    let report = build(&project.config("dist"));
    let ttf = artifact_path(&report, Format::Ttf);
    let otf = artifact_path(&report, Format::Otf);
    ok(&run(project.tmp.path(), &["validate", ttf.to_str().unwrap(), otf.to_str().unwrap()]));
    let info = run(project.tmp.path(), &["info", ttf.to_str().unwrap(), "--json"]);
    ok(&info);
    serde_json::from_slice::<serde_json::Value>(&info.stdout).expect("info --json is JSON");

    let junk = project.tmp.path().join("junk.ttf");
    std::fs::write(&junk, b"not a font").unwrap();
    let bad = run(project.tmp.path(), &["validate", junk.to_str().unwrap()]);
    assert_eq!(bad.status.code(), Some(1), "invalid font => exit 1: {}", text(&bad.stderr));
}

#[test]
fn init_then_build_with_project_file() {
    let (project, _) = Project::alphabet(Layout::Tight);
    // The project file lives next to the SVGs' parent folder and is picked up from the cwd.
    let work = project.tmp.path();
    ok(&run(work, &["init", "."]));
    let toml = work.join("myfonty.toml");
    assert!(toml.is_file(), "init must write myfonty.toml");
    let mut text = std::fs::read_to_string(&toml).unwrap();
    assert!(myfonty_core::load_config(&toml).is_ok(), "template must be a valid config:\n{text}");
    text.push_str("\n# appended by test\n");
    std::fs::write(&toml, text).unwrap();
    let o = run(work, &["build", "svg", "-o", "built", "--family", "From Init", "-f", "ttf", "-q"]);
    ok(&o);
    assert!(work.join("built").is_dir());
    // init refuses to overwrite without --force.
    assert!(!run(work, &["init", "."]).status.success());
    ok(&run(work, &["init", ".", "--force"]));
}

#[test]
fn exit_codes_follow_the_contract() {
    let (project, _) = Project::alphabet(Layout::Tight);
    let work = project.tmp.path();
    let input = project.input.to_str().unwrap();
    // 2: usage / configuration errors.
    assert_eq!(run(work, &["build", input, "-f", "exe"]).status.code(), Some(2));
    assert_eq!(run(work, &["no-such-subcommand"]).status.code(), Some(2));
    // 1: --strict promotes the MF013 warning for logo.svg.
    let strict = run(work, &["build", input, "-o", "strict-out", "--strict"]);
    assert_eq!(strict.status.code(), Some(1), "{}", text(&strict.stderr));
    assert!(text(&strict.stderr).contains("MF013"), "{}", text(&strict.stderr));
    // A missing input folder given on the command line is a usage error: exactly 2, no crash.
    let missing = run(work, &["build", work.join("nope").to_str().unwrap(), "-o", "x"]);
    assert_eq!(missing.status.code(), Some(2), "{}", text(&missing.stderr));
    assert!(text(&missing.stderr).contains("nope"), "the message must name the folder: {}", text(&missing.stderr));
    // -q never hides the cause of a failure.
    let quiet = run(work, &["build", input, "-o", "strict-out", "--strict", "-q"]);
    assert_eq!(quiet.status.code(), Some(1));
    assert!(text(&quiet.stderr).contains("MF013"), "{}", text(&quiet.stderr));
    // 3: an unreadable font file.
    let no_font = run(work, &["validate", work.join("nope.ttf").to_str().unwrap()]);
    assert_eq!(no_font.status.code(), Some(3), "{}", text(&no_font.stderr));
}

#[test]
fn completions_and_man_pages() {
    let tmp = tempfile::tempdir().unwrap();
    let c = run(tmp.path(), &["completions", "bash"]);
    ok(&c);
    assert!(text(&c.stdout).contains("myfonty"));
    let man_dir = tmp.path().join("man");
    ok(&run(tmp.path(), &["man", "--out", man_dir.to_str().unwrap()]));
    assert!(man_dir.join("myfonty.1").is_file());
}
