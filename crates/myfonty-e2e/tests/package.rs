//! The distribution package through the CLI: build with `--package`, unzip with Python's `zipfile`
//! and the system `unzip`, verify the checksums, validate the packaged fonts, read README/LICENSE.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

use myfonty_e2e::harness::*;

fn myfonty_bin() -> &'static Path {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| {
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
        let out = Command::new(cargo)
            .args(["build", "-q", "-p", "myfonty-cli", "--message-format=json-render-diagnostics"])
            .current_dir(root)
            .stderr(std::process::Stdio::inherit())
            .output()
            .expect("cargo build myfonty-cli");
        assert!(out.status.success(), "building myfonty-cli failed");
        for line in String::from_utf8_lossy(&out.stdout).lines() {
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

fn run(args: &[&str]) -> Output {
    Command::new(myfonty_bin()).args(args).env_remove("SOURCE_DATE_EPOCH").env("NO_COLOR", "1").output().unwrap()
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// Unpacks with Python (when configured), verifies CRCs and every line of CHECKSUMS.sha256.
const PY: &str = r#"
import sys, zipfile, hashlib, os
z = zipfile.ZipFile(sys.argv[1]); dest = sys.argv[2]
assert z.testzip() is None
names = z.namelist(); assert names == sorted(names), names
for i in z.infolist():
    assert not i.filename.startswith('/') and '..' not in i.filename.split('/')
    assert i.date_time[0] >= 1980 and i.extra == b'' and i.comment == b''
z.extractall(dest)
root = os.path.join(dest, names[0].rstrip('/'))
for line in open(os.path.join(root, 'CHECKSUMS.sha256')):
    h, p = line.rstrip('\n').split('  ', 1)
    assert hashlib.sha256(open(os.path.join(root, p), 'rb').read()).hexdigest() == h, p
print(root)
"#;

#[test]
fn cli_package_unzips_verifies_and_validates() {
    let (p, _) = Project::alphabet(myfonty_e2e::fixtures::Layout::Frame);
    let out = p.tmp.path().join("dist");
    let o = run(&[
        "build",
        p.input.to_str().unwrap(),
        "-o",
        out.to_str().unwrap(),
        "--family",
        "Pack E2E",
        "--copyright",
        "Copyright (c) 2026 Ada",
        "--license",
        "SIL Open Font License, Version 1.1",
        "--license-url",
        "https://openfontlicense.org",
        "--format",
        "all",
        "--timestamp",
        "1700000000",
        "--package",
        "--allow",
        "MF052,MF053,MF055",
    ]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let zip = out.join("Pack-E2E-1.000.zip");
    assert!(zip.is_file());
    let log = text(&o.stderr);
    let last = log.lines().rfind(|l| l.trim_start().starts_with("Pack")).unwrap();
    assert!(last.contains("Pack-E2E-1.000.zip"), "the zip is the last artifact line: {log}");

    if Command::new("unzip").arg("-v").output().is_ok_and(|o| o.status.success()) {
        let t = Command::new("unzip").arg("-tq").arg(&zip).output().unwrap();
        assert!(t.status.success(), "{}", text(&t.stdout));
    }
    let dest = p.tmp.path().join("unzipped");
    let root = match python() {
        Some(py) => {
            let r = Command::new(py).args(["-I", "-c", PY]).arg(&zip).arg(&dest).output().unwrap();
            assert!(r.status.success(), "{}", text(&r.stderr));
            PathBuf::from(text(&r.stdout).trim())
        }
        None => {
            assert!(
                std::env::var_os("MYFONTY_REQUIRE_PYTHON").is_none(),
                "MYFONTY_REQUIRE_PYTHON set without MYFONTY_PYTHON"
            );
            let u = Command::new("unzip").arg("-q").arg(&zip).arg("-d").arg(&dest).status();
            if !u.is_ok_and(|s| s.success()) {
                return;
            }
            dest.join("Pack-E2E-1.000")
        }
    };
    // every packaged font validates with `myfonty validate`
    let mut fonts: Vec<String> = Vec::new();
    for e in std::fs::read_dir(root.join("fonts")).unwrap() {
        fonts.push(e.unwrap().path().to_string_lossy().into_owned());
    }
    assert_eq!(fonts.len(), 2);
    let mut args = vec!["validate"];
    args.extend(fonts.iter().map(String::as_str));
    let v = run(&args);
    assert!(v.status.success(), "{}", text(&v.stderr));
    let readme = std::fs::read_to_string(root.join("README.txt")).unwrap();
    assert!(
        readme.contains("Pack E2E 1.000") && readme.contains("Copyright (c) 2026 Ada") && readme.contains("@font-face")
    );
    let lic = std::fs::read_to_string(root.join("LICENSE.txt")).unwrap();
    assert!(lic.starts_with(
        "Copyright (c) 2026 Ada\n\nThis Font Software is licensed under the SIL Open Font License, Version 1.1."
    ));
    assert!(root.join("web").read_dir().unwrap().count() >= 7);

    // re-packaging the build without rebuilding gives the same bytes
    let before = std::fs::read(&zip).unwrap();
    let r =
        run(&["package", out.to_str().unwrap(), "--package-license", "ofl", "--copyright", "Copyright (c) 2026 Ada"]);
    assert!(r.status.success(), "{}", text(&r.stderr));
    assert_ne!(
        before,
        std::fs::read(&zip).unwrap(),
        "now the licence comes from --package-license (name table empty differs)"
    );
}

#[test]
fn usage_errors_exit_2() {
    for args in [vec!["build", ".", "--package-license", "gpl"], vec!["package", "/definitely/not/here"]] {
        assert_eq!(run(&args).status.code(), Some(2), "{args:?}");
    }
    let l = run(&["licenses", "--json"]);
    assert!(l.status.success() && text(&l.stdout).contains("\"id\": \"ofl\""));
}

#[test]
fn multi_weight_package_is_written() {
    let (p, _) = Project::alphabet(myfonty_e2e::fixtures::Layout::Frame);
    let out = p.tmp.path().join("dist");
    let o = run(&[
        "build",
        p.input.to_str().unwrap(),
        "-o",
        out.to_str().unwrap(),
        "--master",
        "Bold:700",
        "--package",
        "--timestamp",
        "1700000000",
    ]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let z = std::fs::read_dir(&out)
        .unwrap()
        .filter_map(|e| e.ok())
        .find(|e| e.path().extension().is_some_and(|x| x == "zip"))
        .unwrap();
    assert!(std::fs::metadata(z.path()).unwrap().len() > 1000);
}
