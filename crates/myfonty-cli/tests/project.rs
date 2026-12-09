//! Project files from the command line: init formats, `project show|convert|migrate`,
//! `--bump-version`, metadata advice in `build`, and exit codes.

use std::path::Path;
use std::time::Duration;

use assert_cmd::Command;
use myfonty_core::{BumpKind, Config, load_config};
use predicates::prelude::*;
use tempfile::TempDir;

fn myfonty() -> Command {
    let mut c = Command::cargo_bin("myfonty").expect("binary builds");
    c.env_remove("NO_COLOR").env_remove("CLICOLOR_FORCE").env_remove("SOURCE_DATE_EPOCH");
    c.timeout(Duration::from_secs(60));
    c
}

const SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><path d="M10 10H90V90H10Z"/></svg>"#;

/// A project folder with two glyphs and complete metadata (no advice).
fn project(ext: &str) -> TempDir {
    let t = tempfile::tempdir().unwrap();
    for n in ["A.svg", "B.svg"] {
        std::fs::write(t.path().join(n), SVG).unwrap();
    }
    let mut cfg = Config::default();
    cfg.input.dir = t.path().to_path_buf();
    cfg.output.dir = t.path().join("dist");
    cfg.output.timestamp = Some(1_700_000_000);
    cfg.output.formats = [myfonty_core::Format::Ttf].into();
    cfg.names.family = "Proj Sans".into();
    cfg.names.copyright = "Copyright (c) 2026 P".into();
    cfg.names.license_url = "https://example.org/l".into();
    cfg.names.vendor_id = "PROJ".into();
    cfg.names.designer = "P".into();
    myfonty_core::save_config(&t.path().join(format!("myfonty.{ext}")), &cfg).unwrap();
    t
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap()
}

#[test]
fn init_writes_toml_by_default_json_with_format_and_by_file_name() {
    let t = tempfile::tempdir().unwrap();
    let toml = t.path().join("a");
    myfonty().args(["init", toml.to_str().unwrap()]).assert().success();
    let text = read(&toml.join("myfonty.toml"));
    assert!(
        text.contains("format_version = 1")
            && text.contains("generator = \"myfonty ")
            && text.contains("# Family name.")
    );

    let json = t.path().join("b");
    myfonty().args(["init", json.to_str().unwrap(), "--format", "json", "--family", "J"]).assert().success();
    let text = read(&json.join("myfonty.json"));
    assert!(text.trim_start().starts_with('{') && text.contains("\"format_version\": 1"), "{text}");
    assert_eq!(load_config(&json.join("myfonty.json")).unwrap().names.family, "J");
    assert!(!json.join("myfonty.toml").exists());

    let named = t.path().join("c/proj.json");
    myfonty().args(["init", named.to_str().unwrap()]).assert().success();
    assert!(read(&named).trim_start().starts_with('{'));
    let mf = t.path().join("d.myfonty");
    myfonty().args(["init", mf.to_str().unwrap()]).assert().success();
    assert!(read(&mf).trim_start().starts_with('{'));

    // a font format list still works next to the project format
    let both = t.path().join("e");
    myfonty().args(["init", both.to_str().unwrap(), "--format", "json,ttf"]).assert().success();
    assert_eq!(load_config(&both.join("myfonty.json")).unwrap().output.formats.len(), 1);
}

#[test]
fn init_refuses_overwrite_conflicts_and_stdout_formats() {
    let t = tempfile::tempdir().unwrap();
    let f = t.path().join("p.json");
    myfonty().args(["init", f.to_str().unwrap()]).assert().success();
    myfonty().args(["init", f.to_str().unwrap()]).assert().code(2).stderr(predicate::str::contains("--force"));
    myfonty().args(["init", f.to_str().unwrap(), "--force"]).assert().success();
    myfonty()
        .args(["init", f.to_str().unwrap(), "--format", "toml", "--force"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("contradicts"));
    let out = myfonty().args(["init", "--stdout", "--format", "json"]).output().unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).trim_start().starts_with('{'));
    let out = myfonty().args(["init", "--stdout"]).output().unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("[names]"));
}

#[test]
fn project_format_flag_is_rejected_outside_init() {
    let t = project("toml");
    myfonty()
        .args(["build", "--format", "json", "-c", t.path().join("myfonty.toml").to_str().unwrap()])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("only applies to `myfonty init`"));
}

#[test]
fn show_prints_summary_advice_and_json() {
    let t = project("toml");
    let f = t.path().join("myfonty.toml");
    let out = myfonty().args(["project", "show", f.to_str().unwrap()]).output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let so = String::from_utf8_lossy(&out.stdout);
    assert!(so.contains("Proj Sans") && so.contains("format_version 1") && so.contains("(TOML"), "{so}");

    // a bare config has advice; infos are shown without -v
    let bare = t.path().join("bare.json");
    std::fs::write(&bare, "{}").unwrap();
    let out = myfonty().args(["project", "show", bare.to_str().unwrap()]).output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let se = String::from_utf8_lossy(&out.stderr);
    assert!(se.contains("warning[MF050]") && se.contains("info[MF055]") && se.contains("project migrate"), "{se}");
    assert!(String::from_utf8_lossy(&out.stdout).contains("no format_version"));
    myfonty().args(["project", "show", "--strict", bare.to_str().unwrap()]).assert().code(1);
    myfonty().args(["project", "show", "--strict", f.to_str().unwrap()]).assert().success();

    let out = myfonty().args(["project", "show", "--json", bare.to_str().unwrap()]).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["format"], "json");
    assert_eq!(v["declared_format_version"], serde_json::Value::Null);
    assert_eq!(v["current_format_version"], 1);
    assert_eq!(v["needs_migration"], true);
    assert_eq!(v["config"]["names"]["family"], "MyFont");
    assert!(v["advice"].as_array().unwrap().iter().any(|d| d["code"] == "MF050" && d["severity"] == "warning"));
}

#[test]
fn show_errors_use_the_documented_exit_codes() {
    let t = tempfile::tempdir().unwrap();
    myfonty().args(["project", "show", t.path().join("missing.toml").to_str().unwrap()]).assert().code(3);
    let typo = t.path().join("typo.toml");
    std::fs::write(&typo, "[names]\nfamly = \"X\"\n").unwrap();
    myfonty()
        .args(["project", "show", typo.to_str().unwrap()])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("famly").and(predicate::str::contains("typo.toml")));
    let future = t.path().join("future.json");
    std::fs::write(&future, r#"{"format_version": 7}"#).unwrap();
    myfonty()
        .args(["project", "show", future.to_str().unwrap()])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("upgrade MyFonty"));
}

#[test]
fn convert_between_formats_and_guards() {
    let t = project("toml");
    let from = t.path().join("myfonty.toml");
    let to = t.path().join("myfonty.json");
    myfonty().args(["project", "convert", from.to_str().unwrap(), to.to_str().unwrap()]).assert().success();
    assert_eq!(load_config(&from).unwrap(), load_config(&to).unwrap());
    myfonty()
        .args(["project", "convert", from.to_str().unwrap(), to.to_str().unwrap()])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("--force"));
    myfonty().args(["project", "convert", from.to_str().unwrap(), to.to_str().unwrap(), "--force"]).assert().success();
    myfonty().args(["project", "convert", from.to_str().unwrap(), from.to_str().unwrap(), "--force"]).assert().code(2);
    myfonty()
        .args(["project", "convert", from.to_str().unwrap(), t.path().join("x.txt").to_str().unwrap()])
        .assert()
        .code(2);
    myfonty()
        .args([
            "project",
            "convert",
            t.path().join("none.toml").to_str().unwrap(),
            t.path().join("y.json").to_str().unwrap(),
        ])
        .assert()
        .code(3);
}

#[test]
fn migrate_stamps_old_files_keeps_a_backup_and_is_idempotent() {
    let t = tempfile::tempdir().unwrap();
    let f = t.path().join("old.toml");
    std::fs::write(&f, "[names]\nfamily = \"Old\"\n").unwrap();
    myfonty()
        .args(["project", "migrate", f.to_str().unwrap()])
        .assert()
        .success()
        .stderr(predicate::str::contains("old.toml.bak"));
    assert_eq!(read(&t.path().join("old.toml.bak")), "[names]\nfamily = \"Old\"\n");
    assert!(read(&f).contains("format_version = 1"));
    myfonty()
        .args(["project", "migrate", f.to_str().unwrap()])
        .assert()
        .success()
        .stderr(predicate::str::contains("nothing to do"));
    assert!(!t.path().join("old.toml.bak.1").exists());
}

#[test]
fn build_discovers_json_projects_and_prints_metadata_advice() {
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("A.svg"), SVG).unwrap();
    std::fs::write(t.path().join("myfonty.json"), r#"{"output": {"formats": ["ttf"]}}"#).unwrap();
    let out = myfonty().current_dir(t.path()).arg("build").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(t.path().join("dist").is_dir(), "the JSON project in the working folder was used");
    let se = String::from_utf8_lossy(&out.stderr);
    assert!(se.contains("warning[MF050]") && se.contains("warning[MF051]"), "{se}");
    // -q hides the advice, --strict makes it fatal and shown
    let q = myfonty().current_dir(t.path()).args(["-q", "build"]).output().unwrap();
    assert!(q.status.success() && q.stderr.is_empty());
    let strict = myfonty().current_dir(t.path()).args(["-q", "build", "--strict"]).output().unwrap();
    assert_eq!(strict.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&strict.stderr).contains("MF050"));
    // complete metadata passes --strict
    let t2 = project("toml");
    myfonty().current_dir(t2.path()).args(["build", "--strict"]).assert().success();
    // --allow silences codes (comma list or repeated, any case) so --strict passes again, and is not shown
    let allowed = myfonty()
        .current_dir(t.path())
        .args(["build", "--strict", "--allow", "mf050,MF051", "--allow", "MF052,MF053"])
        .output()
        .unwrap();
    let se = String::from_utf8_lossy(&allowed.stderr);
    assert_eq!(allowed.status.code(), Some(0), "{se}");
    assert!(!se.contains("MF05"), "{se}");
    // a mistyped code is a usage error, not a silent no-op
    myfonty().current_dir(t.path()).args(["build", "--allow", "everything"]).assert().code(2);
}

#[test]
fn bump_version_writes_back_to_the_project_file_only_after_success() {
    for ext in ["toml", "json"] {
        let t = project(ext);
        let file = t.path().join(format!("myfonty.{ext}"));
        let out =
            myfonty().current_dir(t.path()).args(["build", "--bump-version", "patch", "--json"]).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["version"], "1.000", "the build used the old version");
        assert_eq!(v["new_version"], "1.001");
        assert_eq!(load_config(&file).unwrap().names.version, "1.001", "{ext}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("1.000 -> 1.001"));
        // minor then major; bump = none leaves it alone
        myfonty().current_dir(t.path()).args(["build", "--bump-version", "minor"]).assert().success();
        assert_eq!(load_config(&file).unwrap().names.version, "1.010");
        myfonty().current_dir(t.path()).args(["build", "--bump-version", "none"]).assert().success();
        myfonty().current_dir(t.path()).arg("build").assert().success();
        assert_eq!(load_config(&file).unwrap().names.version, "1.010");
        myfonty().current_dir(t.path()).args(["build", "--bump-version", "major"]).assert().success();
        assert_eq!(load_config(&file).unwrap().names.version, "2.000");
    }
}

#[test]
fn bump_version_keeps_toml_comments_and_ignores_other_flags() {
    let t = project("toml");
    let file = t.path().join("myfonty.toml");
    let mut text = read(&file);
    text = text.replace("version = \"1.000\"", "version = \"1.000\" # keep this comment");
    std::fs::write(&file, text).unwrap();
    // `-o other` must not leak into the project file
    myfonty().current_dir(t.path()).args(["build", "--bump-version", "patch", "-o", "elsewhere"]).assert().success();
    let after = read(&file);
    assert!(after.contains("version = \"1.001\" # keep this comment"), "{after}");
    assert!(after.contains("dir = \"dist\""), "{after}");
    assert!(t.path().join("elsewhere").is_dir());
}

#[test]
fn config_file_bump_setting_is_honoured_and_failed_builds_do_not_bump() {
    let t = project("toml");
    let file = t.path().join("myfonty.toml");
    let mut cfg = load_config(&file).unwrap();
    cfg.output.bump_version = BumpKind::Patch;
    myfonty_core::save_config(&file, &cfg).unwrap();
    myfonty().current_dir(t.path()).arg("build").assert().success();
    assert_eq!(load_config(&file).unwrap().names.version, "1.001");

    // a build that fails (strict + missing license) must leave the version alone
    let mut cfg = load_config(&file).unwrap();
    cfg.names.license_url.clear();
    myfonty_core::save_config(&file, &cfg).unwrap();
    myfonty().current_dir(t.path()).args(["build", "--strict", "--bump-version", "major"]).assert().code(1);
    assert_eq!(load_config(&file).unwrap().names.version, "1.001");
}

#[test]
fn bump_without_a_project_file_prints_the_suggestion() {
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("A.svg"), SVG).unwrap();
    let out = myfonty()
        .current_dir(t.path())
        .args(["build", ".", "-f", "ttf", "--bump-version", "patch", "-o", "out"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let se = String::from_utf8_lossy(&out.stderr);
    assert!(se.contains("Next version would be 1.001") && se.contains("nothing was saved"), "{se}");
    assert!(!t.path().join("myfonty.toml").exists());
}

#[test]
fn bump_conflicts_with_watch_and_rejects_unknown_kinds() {
    myfonty().args(["build", "--watch", "--bump-version", "patch"]).assert().code(2);
    myfonty().args(["build", "--bump-version", "huge"]).assert().code(2);
}

#[test]
fn help_lists_the_project_commands() {
    let out = myfonty().args(["project", "--help"]).output().unwrap();
    let s = String::from_utf8_lossy(&out.stdout);
    for sub in ["show", "convert", "migrate"] {
        assert!(s.contains(sub), "{s}");
    }
}
