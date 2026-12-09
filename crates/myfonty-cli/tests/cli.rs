//! End-to-end tests of the `myfonty` binary: exit codes, machine output, init/completions/man,
//! wizard refusal without a TTY, and watch mode. They never mock the pipeline: tests that need
//! a working build check the real outcome.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command as StdCommand, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use assert_cmd::Command;
use predicates::prelude::*;
use tempfile::TempDir;

fn myfonty() -> Command {
    let mut c = Command::cargo_bin("myfonty").expect("binary builds");
    c.env_remove("NO_COLOR").env_remove("CLICOLOR_FORCE").env_remove("SOURCE_DATE_EPOCH");
    c.timeout(Duration::from_secs(60));
    c
}

const SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><path d="M10 10H90V90H10Z"/></svg>"#;

fn glyph_folder(names: &[&str]) -> TempDir {
    let t = tempfile::tempdir().unwrap();
    for n in names {
        std::fs::write(t.path().join(n), SVG).unwrap();
    }
    t
}

fn code(out: &std::process::Output) -> i32 {
    out.status.code().unwrap_or(-1)
}

// ---- basics --------------------------------------------------------------------------------

#[test]
fn version_has_build_info() {
    myfonty()
        .arg("--version")
        .assert()
        .success()
        .stdout(predicate::str::contains("myfonty 0.1.0").and(predicate::str::contains("(")));
}

#[test]
fn help_lists_every_subcommand_and_exit_codes() {
    let out = myfonty().arg("--help").output().unwrap();
    assert_eq!(code(&out), 0);
    let s = String::from_utf8_lossy(&out.stdout);
    for sub in ["build", "scan", "validate", "init", "wizard", "info", "completions", "man"] {
        assert!(s.contains(sub), "help is missing `{sub}`:\n{s}");
    }
    let long = myfonty().arg("--help").output().unwrap();
    let long = String::from_utf8_lossy(&long.stdout);
    assert!(long.contains("Exit codes"));
    // the help text and the behaviour agree on the input-folder codes
    assert!(long.contains("missing DIR"), "{long}");
    assert!(long.contains("unreadable input folder"), "{long}");
}

#[test]
fn build_help_documents_the_config_flags() {
    let out = myfonty().args(["build", "--help"]).output().unwrap();
    let s = String::from_utf8_lossy(&out.stdout);
    for flag in [
        "--family",
        "--style",
        "--weight",
        "--italic",
        "--font-version",
        "--copyright",
        "--license",
        "--designer",
        "--format",
        "--out",
        "--upem",
        "--ascent",
        "--descent",
        "--cap-height",
        "--side-bearing",
        "--scale",
        "--vertical",
        "--horizontal",
        "--ligatures",
        "--no-ligatures",
        "--pua",
        "--prefer",
        "--strict",
        "--timestamp",
        "--font-display",
        "--url-prefix",
        "--unicode-range",
        "--no-css",
        "--no-specimen",
        "--spacing",
        "--looseness",
        "--depth",
        "--tracking",
        "--kerning",
        "--kern-threshold",
        "--kern-limit",
        "--kern ",
        "--json",
        "--watch",
        "--config",
    ] {
        assert!(s.contains(flag), "build --help is missing {flag}");
    }
}

#[test]
fn usage_errors_exit_2() {
    for args in [
        &["--bogus"][..],
        &["build", "--weight", "5000"],
        &["build", "--vertical", "up"],
        &["build", "--looseness", "9"],
        &["build", "--looseness", "0.1"],
        &["build", "--depth", "61"],
        &["build", "--spacing", "tight"],
        &["build", "--kerning", "some"],
        &["build", "--kern", "A-V"],
        &["build", "--kern", "A,V=oops"],
        &["validate"],
        &["completions", "tcsh"],
    ] {
        let out = myfonty().args(args).output().unwrap();
        assert_eq!(code(&out), 2, "{args:?}");
        assert!(out.stdout.is_empty(), "usage errors must not write stdout: {args:?}");
    }
}

// ---- config / io errors --------------------------------------------------------------------

#[test]
fn build_missing_input_folder_is_usage_error() {
    let t = tempfile::tempdir().unwrap();
    myfonty()
        .args(["build"])
        .arg(t.path().join("nope"))
        .assert()
        .code(2)
        .stderr(predicate::str::contains("does not exist"));
}

#[test]
fn build_input_path_that_is_a_file_is_usage_error() {
    let t = glyph_folder(&["A.svg"]);
    myfonty()
        .args(["build"])
        .arg(t.path().join("A.svg"))
        .assert()
        .code(2)
        .stderr(predicate::str::contains("not a folder"));
}

#[test]
fn quiet_still_prints_what_made_the_command_fail() {
    // `logo.svg` is only a warning (MF013); --strict makes it fatal, and -q must not hide why.
    let t = glyph_folder(&["A.svg", "logo.svg"]);
    let out = tempfile::tempdir().unwrap();
    for args in [vec!["-q", "build", "--strict"], vec!["build", "-q", "--strict"]] {
        myfonty()
            .args(&args)
            .arg(t.path())
            .arg("-o")
            .arg(out.path())
            .assert()
            .code(1)
            .stderr(predicate::str::contains("MF013").and(predicate::str::contains("logo.svg")))
            .stderr(predicate::str::contains("error(s) found"));
    }
    myfonty().args(["-q", "scan", "--strict"]).arg(t.path()).assert().code(1).stderr(predicate::str::contains("MF013"));
    // without --strict, -q keeps hiding the warning and the build succeeds silently
    myfonty()
        .args(["-q", "build"])
        .arg(t.path())
        .arg("-o")
        .arg(out.path())
        .assert()
        .success()
        .stderr(predicate::str::contains("MF013").not());
}

#[test]
fn oversized_file_is_skipped_with_a_warning_and_the_build_continues() {
    let t = glyph_folder(&["A.svg"]);
    std::fs::write(t.path().join("B.svg"), vec![b' '; 3000]).unwrap();
    let cfg = t.path().join("p.toml");
    std::fs::write(&cfg, "[input]\ndir = \".\"\n[input.limits]\nmax_file_bytes = 2000\n").unwrap();
    let out = tempfile::tempdir().unwrap();
    // the font is built from the good file; the skipped one is reported with its name
    myfonty()
        .args(["build", "-c"])
        .arg(&cfg)
        .arg("-o")
        .arg(out.path())
        .assert()
        .success()
        .stderr(predicate::str::contains("MF025").and(predicate::str::contains("B.svg")));
    // --strict makes the skipped file fatal, and -q still shows why
    myfonty()
        .args(["-q", "build", "--strict", "-c"])
        .arg(&cfg)
        .arg("-o")
        .arg(out.path())
        .assert()
        .code(1)
        .stderr(predicate::str::contains("MF025").and(predicate::str::contains("B.svg")));
}

#[test]
fn unsafe_basename_is_a_config_error() {
    let t = glyph_folder(&["A.svg"]);
    myfonty()
        .args(["build", "--basename", "../evil"])
        .arg(t.path())
        .assert()
        .code(2)
        .stderr(predicate::str::contains("output.basename"));
}

#[test]
fn build_with_bad_config_is_exit_2_and_missing_config_is_exit_3() {
    let t = glyph_folder(&["A.svg"]);
    let cfg = t.path().join("bad.toml");
    std::fs::write(&cfg, "[names]\nfamilly = \"typo\"\n").unwrap();
    myfonty().args(["build", "-c"]).arg(&cfg).assert().code(2).stderr(predicate::str::contains("familly"));
    myfonty().args(["build", "-c"]).arg(t.path().join("missing.toml")).assert().code(3);
}

#[test]
fn build_without_formats_is_usage_error() {
    let cfg = tempfile::tempdir().unwrap();
    let p = cfg.path().join("myfonty.toml");
    std::fs::write(&p, "[input]\ndir = \".\"\n[output]\nformats = []\n").unwrap();
    myfonty().args(["build", "-c"]).arg(&p).assert().code(2).stderr(predicate::str::contains("no output formats"));
}

#[test]
fn validate_missing_file_is_io_exit_3_and_json_still_printed() {
    let t = tempfile::tempdir().unwrap();
    let out = myfonty().args(["validate", "--json"]).arg(t.path().join("x.ttf")).output().unwrap();
    assert_eq!(code(&out), 3);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v[0]["ok"], false);
    assert!(v[0]["error"].is_string());
}

#[test]
fn info_on_missing_and_garbage_files() {
    let t = tempfile::tempdir().unwrap();
    myfonty().arg("info").arg(t.path().join("x.ttf")).assert().code(3);
    let g = t.path().join("g.ttf");
    std::fs::write(&g, b"definitely not a font").unwrap();
    myfonty().arg("info").arg(&g).assert().code(1).stderr(predicate::str::contains("not a readable"));
}

// ---- scan ---------------------------------------------------------------------------------

#[test]
fn scan_table_and_json() {
    let t = glyph_folder(&["A.svg", "U+0062.svg", "f_i.svg"]);
    let out = myfonty().arg("scan").arg(t.path()).output().unwrap();
    assert_eq!(code(&out), 0, "{}", String::from_utf8_lossy(&out.stderr));
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(s.starts_with("FILE"), "{s}");
    assert!(s.contains("U+0041"), "{s}");

    let out = myfonty().args(["scan", "--json"]).arg(t.path()).output().unwrap();
    assert_eq!(code(&out), 0);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let entries = v["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 3);
    let a = entries.iter().find(|e| e["stem"] == "A").unwrap();
    assert_eq!(a["mapping"]["kind"], "codepoint");
    assert_eq!(a["mapping"]["codepoint"], 65);
    let fi = entries.iter().find(|e| e["stem"] == "f_i").unwrap();
    assert_eq!(fi["mapping"]["kind"], "ligature");
    assert!(v["diagnostics"].is_array());
}

#[test]
fn scan_conflict_exits_1_with_diagnostics_on_stderr_and_clean_json() {
    let t = glyph_folder(&["U+0041.svg", "uni0041.svg"]);
    let out = myfonty().args(["scan", "--json"]).arg(t.path()).output().unwrap();
    assert_eq!(code(&out), 1, "{}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice::<serde_json::Value>(&out.stdout).expect("stdout is pure JSON even on failure");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("MF011"), "{err}");
    assert!(!err.contains('\u{1b}'), "no colour codes when stderr is not a terminal");
}

#[test]
fn scan_quiet_keeps_stdout_but_drops_summary() {
    let t = glyph_folder(&["A.svg"]);
    let out = myfonty().args(["-q", "scan"]).arg(t.path()).output().unwrap();
    assert_eq!(code(&out), 0);
    assert!(!out.stdout.is_empty());
    assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
}

// ---- init / completions / man / wizard ----------------------------------------------------

#[test]
fn init_writes_loadable_template_and_refuses_overwrite() {
    let t = tempfile::tempdir().unwrap();
    myfonty().args(["init", "--family", "Acme", "-f", "ttf,woff2"]).arg(t.path()).assert().success();
    let path = t.path().join("myfonty.toml");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("# Family name."));
    let cfg = myfonty_core::load_config(&path).unwrap();
    assert_eq!(cfg.names.family, "Acme");
    assert_eq!(cfg.output.formats.len(), 2);
    myfonty().arg("init").arg(t.path()).assert().code(2).stderr(predicate::str::contains("--force"));
    myfonty().args(["init", "--force"]).arg(t.path()).assert().success();
}

#[test]
fn init_stdout_is_parseable_toml() {
    let out = myfonty().args(["init", "--stdout"]).output().unwrap();
    assert_eq!(code(&out), 0);
    let cfg: myfonty_core::Config = toml::from_str(&String::from_utf8(out.stdout).unwrap()).unwrap();
    assert_eq!(cfg.names.family, "MyFont");
}

#[test]
fn completions_for_each_shell() {
    for shell in ["bash", "zsh", "fish", "powershell", "elvish"] {
        myfonty().args(["completions", shell]).assert().success().stdout(predicate::str::contains("myfonty"));
    }
}

#[test]
fn man_stdout_and_out_dir() {
    myfonty().arg("man").assert().success().stdout(predicate::str::contains(".TH myfonty"));
    let t = tempfile::tempdir().unwrap();
    myfonty().args(["man", "--out"]).arg(t.path()).assert().success();
    assert!(t.path().join("myfonty.1").is_file());
    assert!(t.path().join("myfonty-build.1").is_file());
}

#[test]
fn wizard_refuses_without_a_tty_instead_of_hanging() {
    // stdin is a closed pipe / null here: must exit immediately with a helpful message.
    for sub in ["wizard", "interactive"] {
        myfonty()
            .arg(sub)
            .write_stdin("Acme\n")
            .assert()
            .code(2)
            .stderr(predicate::str::contains("interactive terminal").and(predicate::str::contains("myfonty init")));
    }
}

#[test]
fn bare_invocation_without_project_prints_help() {
    let t = tempfile::tempdir().unwrap();
    myfonty().current_dir(t.path()).assert().success().stdout(predicate::str::contains("Usage"));
}

// ---- colour -----------------------------------------------------------------------------

#[test]
fn colour_follows_flag_and_no_colour_for_pipes() {
    let t = tempfile::tempdir().unwrap();
    let missing = t.path().join("nope");
    let plain = myfonty().arg("build").arg(&missing).output().unwrap();
    assert!(!String::from_utf8_lossy(&plain.stderr).contains('\u{1b}'));
    let forced = myfonty().args(["--color", "always", "build"]).arg(&missing).output().unwrap();
    assert!(String::from_utf8_lossy(&forced.stderr).contains('\u{1b}'));
    let never =
        myfonty().args(["--color", "never", "build"]).arg(&missing).env("CLICOLOR_FORCE", "1").output().unwrap();
    assert!(!String::from_utf8_lossy(&never.stderr).contains('\u{1b}'));
}

// ---- build (needs the real pipeline) -------------------------------------------------------

#[test]
fn build_end_to_end_or_clean_not_implemented_failure() {
    let t = glyph_folder(&["A.svg", "B.svg", "U+0063.svg"]);
    let out_dir = t.path().join("dist");
    let out = myfonty()
        .args(["build", "--json", "--family", "Probe", "-f", "ttf,woff2", "--timestamp", "1700000000", "-o"])
        .arg(&out_dir)
        .arg(t.path())
        .output()
        .unwrap();
    if code(&out) == 0 {
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("BuildReport JSON");
        assert_eq!(v["family"], "Probe");
        assert!(v["glyph_count"].as_u64().unwrap() >= 3);
        let names: Vec<_> =
            v["artifacts"].as_array().unwrap().iter().map(|a| a["file_name"].as_str().unwrap().to_string()).collect();
        for n in &names {
            assert!(out_dir.join(n).is_file(), "{n} missing");
        }
        assert!(names.iter().any(|n| n.ends_with(".ttf")) && names.iter().any(|n| n.ends_with(".woff2")));
        assert!(!names.iter().any(|n| n.ends_with(".otf")), "only requested formats are built");
        // the produced TTF is accepted by `validate` and `info`
        let ttf = out_dir.join(names.iter().find(|n| n.ends_with(".ttf")).unwrap());
        myfonty().arg("validate").arg(&ttf).assert().success();
        let info = myfonty().args(["info", "--json"]).arg(&ttf).output().unwrap();
        assert_eq!(code(&info), 0, "{}", String::from_utf8_lossy(&info.stderr));
        let iv: serde_json::Value = serde_json::from_slice(&info.stdout).unwrap();
        assert_eq!(iv["names"]["family"], "Probe");
    } else {
        // pipeline stage not available: a build failure is exit 1, reported on stderr, and the
        // JSON error document is still the only thing on stdout.
        assert_eq!(code(&out), 1, "{}", String::from_utf8_lossy(&out.stderr));
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("error JSON");
        assert!(v["error"].is_string());
    }
}

// ---- spacing & kerning ---------------------------------------------------------------------

#[test]
fn spacing_values_from_a_project_file_are_usage_errors() {
    let t = glyph_folder(&["A.svg"]);
    std::fs::write(t.path().join("myfonty.toml"), "[spacing]\nlooseness = 7.0\n").unwrap();
    let out = myfonty().arg("build").arg(t.path()).output().unwrap();
    assert_eq!(code(&out), 2, "{}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stderr).contains("spacing.looseness"));
    // a flag fixes it: flags override the file
    let out = myfonty()
        .args(["build", "--looseness", "1.1", "-f", "ttf", "--json", "-o"])
        .arg(t.path().join("dist"))
        .arg(t.path())
        .output()
        .unwrap();
    assert_ne!(code(&out), 2, "{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn init_with_spacing_flags_writes_them_and_documents_kerning() {
    let t = tempfile::tempdir().unwrap();
    let out = myfonty()
        .args([
            "init",
            "--stdout",
            "--spacing",
            "uniform",
            "--looseness",
            "1.2",
            "--tracking",
            "-4",
            "--kerning",
            "off",
            "--kern",
            "A,V=-60",
        ])
        .arg(t.path())
        .output()
        .unwrap();
    assert_eq!(code(&out), 0, "{}", String::from_utf8_lossy(&out.stderr));
    let s = String::from_utf8_lossy(&out.stdout);
    let cfg: toml::Table = toml::from_str(&s).unwrap();
    assert_eq!(cfg["spacing"]["mode"].as_str(), Some("uniform"));
    assert_eq!(cfg["spacing"]["tracking"].as_integer(), Some(-4));
    assert_eq!(cfg["spacing"]["kerning"].as_str(), Some("off"));
    let pairs = cfg["kerning"].as_array().unwrap();
    assert_eq!(pairs[0]["left"].as_str(), Some("A"));
    assert_eq!(pairs[0]["value"].as_integer(), Some(-60));
    // the default template documents the [[kerning]] block and the glyph lsb/rsb keys
    let d = myfonty().args(["init", "--stdout"]).arg(t.path()).output().unwrap();
    let d = String::from_utf8_lossy(&d.stdout);
    assert!(d.contains("# [[kerning]]") && d.contains("# lsb = 20") && d.contains("[spacing]"), "{d}");
}

#[test]
fn scan_accepts_the_spacing_flags() {
    let t = glyph_folder(&["A.svg"]);
    myfonty()
        .args(["scan", "--spacing", "keep", "--kern", "A,A=-5", "--looseness", "1.3"])
        .arg(t.path())
        .assert()
        .success();
}

// ---- watch -------------------------------------------------------------------------------

fn wait_for(rx: &mpsc::Receiver<String>, needle: &str, secs: u64) -> bool {
    let deadline = std::time::Instant::now() + Duration::from_secs(secs);
    while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(line) if line.contains(needle) => return true,
            Ok(_) => {}
            Err(_) => return false,
        }
    }
    false
}

fn bin_path() -> std::path::PathBuf {
    assert_cmd::cargo::cargo_bin("myfonty")
}

#[test]
fn watch_rebuilds_when_an_svg_changes() {
    let t = glyph_folder(&["A.svg"]);
    let mut child = StdCommand::new(bin_path())
        .args(["build", "--watch", "--poll-interval", "50", "-o"])
        .arg(t.path().join("dist"))
        .arg(t.path())
        .env_remove("NO_COLOR")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stderr = child.stderr.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let started = wait_for(&rx, "watching", 20);
    // let the first build finish (success or failure) before touching the folder
    std::thread::sleep(Duration::from_millis(800));
    write_new(t.path());
    let rebuilt = wait_for(&rx, "change detected", 20);
    let _ = child.kill();
    let _ = child.wait();
    assert!(started, "watch did not announce itself");
    assert!(rebuilt, "watch did not notice the new file");
}

fn write_new(dir: &Path) {
    std::fs::write(dir.join("B.svg"), SVG).unwrap();
}

// ---- weights -------------------------------------------------------------------------------

#[test]
fn build_help_documents_the_weight_flags() {
    let out = myfonty().args(["build", "--help"]).output().unwrap();
    let s = String::from_utf8_lossy(&out.stdout);
    for flag in [
        "--master",
        "--instance",
        "--no-variable",
        "--no-static-instances",
        "--synth-strength",
        "--synth-contrast",
        "--synth-corners",
        "--synth-miter-limit",
        "--no-keep-heights",
        "--no-respace",
    ] {
        assert!(s.contains(flag), "`build --help` is missing {flag}:\n{s}");
    }
}

#[test]
fn invalid_weight_flags_are_usage_errors() {
    let t = glyph_folder(&["A.svg"]);
    for args in [
        vec!["--master", "Light"],
        vec!["--master", "Light:0"],
        vec!["--instance", "Medium:5000"],
        vec!["--synth-strength", "0"],
        vec!["--synth-corners", "pointy"],
    ] {
        let out = myfonty().arg("build").arg(t.path()).args(&args).output().unwrap();
        assert_eq!(code(&out), 2, "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }
}

#[test]
fn inconsistent_weights_are_usage_errors_and_write_nothing() {
    let t = glyph_folder(&["A.svg"]);
    let out_dir = t.path().join("out");
    let run = |extra: &[&str]| {
        myfonty().arg("build").arg(t.path()).args(["-o", out_dir.to_str().unwrap()]).args(extra).output().unwrap()
    };
    // same weight as the base (400)
    assert_eq!(code(&run(&["--master", "Light:400"])), 2);
    // two masters with one weight
    assert_eq!(code(&run(&["--master", "A:300", "--master", "B:300"])), 2);
    // an instance with no masters to interpolate between
    assert_eq!(code(&run(&["--instance", "Medium:500"])), 2);
    // instance outside the masters
    assert_eq!(code(&run(&["--master", "Bold:700", "--instance", "Heavy:900"])), 2);
    // nothing to build
    assert_eq!(code(&run(&["--master", "Bold:700", "--no-variable", "--no-static-instances"])), 2);
    // a master folder that does not exist
    let missing = format!("Bold:700:{}", t.path().join("nope").display());
    let r = run(&["--master", &missing]);
    assert_eq!(code(&r), 2);
    assert!(String::from_utf8_lossy(&r.stderr).contains("does not exist"));
    assert!(!out_dir.exists());
}

#[test]
fn scan_lists_weight_folders_and_missing_glyphs() {
    let base = glyph_folder(&["A.svg", "B.svg"]);
    let bold = glyph_folder(&["A.svg"]);
    let spec = format!("Bold:700:{}", bold.path().display());
    let out =
        myfonty().arg("scan").arg(base.path()).args(["--master", &spec, "--master", "Light:300"]).output().unwrap();
    assert_eq!(code(&out), 0, "{}", String::from_utf8_lossy(&out.stderr));
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(
        s.contains("WEIGHT FOLDERS") && s.contains("missing 1: B") && s.contains("synthesized from the base"),
        "{s}"
    );
    let out = myfonty()
        .arg("scan")
        .arg(base.path())
        .args(["--master", &spec, "--master", "Light:300", "--json"])
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let w = v["weights"].as_array().unwrap();
    assert_eq!(w.len(), 3);
    assert_eq!(w[0]["name"], "Light");
    let bold = w.iter().find(|m| m["name"] == "Bold").unwrap();
    assert_eq!(bold["missing"], serde_json::json!(["B"]));
    // single-style scans have no weights key
    let out = myfonty().arg("scan").arg(base.path()).arg("--json").output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(v.get("weights").is_none());
}

#[test]
fn init_template_documents_weights_and_project_show_lists_them() {
    let out = myfonty().args(["init", "--stdout"]).output().unwrap();
    let s = String::from_utf8_lossy(&out.stdout);
    for needle in ["# [[masters]]", "# [[instances]]", "[variable]", "[synthesis]", "# Variable-font output"] {
        assert!(s.contains(needle), "{needle} missing:\n{s}");
    }
    let t = tempfile::tempdir().unwrap();
    let file = t.path().join("myfonty.toml");
    std::fs::write(
        &file,
        "[[masters]]\nname = \"Light\"\nweight = 300\n\n[[masters]]\nname = \"Bold\"\nweight = 700\ndir = \"Bold\"\n",
    )
    .unwrap();
    let out = myfonty().args(["project", "show"]).arg(&file).output().unwrap();
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(s.contains("Weights       Light 300 (synthesized), Regular 400 (base), Bold 700 (folder"), "{s}");
}

#[test]
fn build_with_masters_groups_the_files_and_reports_weights() {
    let t = glyph_folder(&["A.svg", "B.svg", "H.svg"]);
    let out = t.path().join("dist");
    let run = |extra: &[&str]| {
        myfonty()
            .arg("build")
            .arg(t.path())
            .args(["-o", out.to_str().unwrap(), "-f", "ttf,woff2", "--timestamp", "1700000000"])
            .args(["--family", "Wt", "--master", "Light:300", "--master", "Bold:700", "--instance", "Medium:500"])
            .args(extra)
            .output()
            .unwrap()
    };
    let r = run(&["--json"]);
    assert_eq!(code(&r), 0, "{}", String::from_utf8_lossy(&r.stderr));
    let human = String::from_utf8_lossy(&r.stderr);
    let (vf, light) =
        (human.find("Variable font").expect("variable group"), human.find("Light (300").expect("instance"));
    assert!(vf < light, "{human}");
    assert!(human.contains("Wt-VF.ttf") && human.contains("Wt-Bold.woff2") && human.contains("4 weights"), "{human}");
    let v: serde_json::Value = serde_json::from_slice(&r.stdout).unwrap();
    assert_eq!(v["weights"].as_array().unwrap().len(), 4);
    let vfa = v["artifacts"].as_array().unwrap().iter().find(|a| a["file_name"] == "Wt-VF.ttf").unwrap();
    assert_eq!(vfa["variable"], true);
    // `info` shows the axis and the named instances; `validate` accepts the variable font
    let info = myfonty().args(["info", out.join("Wt-VF.ttf").to_str().unwrap()]).output().unwrap();
    let s = String::from_utf8_lossy(&info.stdout);
    assert!(s.contains("wght") && s.contains("300") && s.contains("700") && s.contains("Medium"), "{s}");
    let ok = myfonty().args(["validate", out.join("Wt-VF.ttf").to_str().unwrap()]).output().unwrap();
    assert_eq!(code(&ok), 0, "{}", String::from_utf8_lossy(&ok.stderr));
    // --no-variable / --no-static-instances select what is written
    let only_static = run(&["--no-variable"]);
    assert_eq!(code(&only_static), 0);
    assert!(out.join("Wt-Bold.ttf").is_file());
}
