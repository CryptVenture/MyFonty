//! Project files, metadata advice and version bumping through the public API only.

use std::path::Path;

use myfonty_core::{
    BumpKind, Config, Error, NullSink, Severity, apply_version_bump, build, load_config, metadata_advice, save_config,
    update_project_version,
};

fn glyphs(dir: &Path) {
    for (name, w) in [("A.svg", 10), ("B.svg", 12)] {
        std::fs::write(
            dir.join(name),
            format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} 20"><rect width="{w}" height="20"/></svg>"#
            ),
        )
        .unwrap();
    }
}

fn cfg(input: &Path, output: &Path) -> Config {
    let mut c = Config::default();
    c.input.dir = input.to_path_buf();
    c.output.dir = output.to_path_buf();
    c.output.timestamp = Some(1_700_000_000);
    c
}

fn advice_codes(d: &[myfonty_core::Diagnostic]) -> Vec<&str> {
    d.iter().filter(|d| d.code.starts_with("MF05")).map(|d| d.code.as_str()).collect()
}

#[test]
fn build_reports_metadata_advice_as_non_fatal_diagnostics() {
    let t = tempfile::tempdir().unwrap();
    let input = t.path().join("in");
    std::fs::create_dir(&input).unwrap();
    glyphs(&input);
    let c = cfg(&input, &t.path().join("out"));
    let rep = build(&c, &NullSink).expect("advice never fails a non-strict build");
    let expected: Vec<String> = metadata_advice(&c).into_iter().map(|d| d.code).collect();
    assert!(!expected.is_empty());
    assert_eq!(advice_codes(&rep.diagnostics), expected.iter().map(String::as_str).collect::<Vec<_>>());
    assert!(rep.diagnostics.iter().filter(|d| d.code.starts_with("MF05")).all(|d| d.severity != Severity::Error));
    assert_eq!(rep.version, "1.000");
    assert_eq!(rep.new_version, None);
}

#[test]
fn strict_promotes_advice_warnings_and_complete_metadata_passes() {
    let t = tempfile::tempdir().unwrap();
    let input = t.path().join("in");
    std::fs::create_dir(&input).unwrap();
    glyphs(&input);
    let mut c = cfg(&input, &t.path().join("out"));
    c.strict = true;
    match build(&c, &NullSink) {
        Err(Error::Diagnostics(d)) => {
            assert!(d.iter().any(|d| d.code == "MF050"), "{d:?}");
            assert!(d.iter().all(|d| d.severity == Severity::Warning), "infos never fail a build: {d:?}");
        }
        other => {
            panic!("strict build with default metadata must fail on advice, got {:?}", other.map(|r| r.diagnostics))
        }
    }
    assert!(!t.path().join("out").exists(), "failing early writes nothing");

    c.names.family = "Strict Sans".into();
    c.names.copyright = "Copyright (c) 2026 Acme".into();
    c.names.license_url = "https://example.org/license".into();
    c.names.vendor_id = "ACME".into();
    c.names.designer = "Acme".into();
    let rep = build(&c, &NullSink).expect("complete metadata passes --strict");
    assert!(advice_codes(&rep.diagnostics).is_empty(), "{:?}", rep.diagnostics);
}

#[test]
fn ignored_codes_vanish_and_never_fail_strict_but_errors_stay() {
    let t = tempfile::tempdir().unwrap();
    let input = t.path().join("in");
    std::fs::create_dir(&input).unwrap();
    glyphs(&input);
    let mut c = cfg(&input, &t.path().join("out"));
    c.strict = true;
    let all: Vec<String> = metadata_advice(&c).into_iter().map(|d| d.code).collect();
    assert!(all.len() > 1, "default metadata has several findings: {all:?}");
    // silence every warning the default metadata raises: strict now passes and they are not reported
    c.ignore = all.iter().map(|s| s.to_lowercase()).collect(); // codes match in any case
    assert!(metadata_advice(&c).is_empty());
    let rep = build(&c, &NullSink).expect("ignored warnings do not fail --strict");
    assert!(advice_codes(&rep.diagnostics).is_empty(), "{:?}", rep.diagnostics);
    // one code only: the others still fail strict
    c.ignore = vec!["MF050".into()];
    assert!(metadata_advice(&c).iter().all(|d| d.code != "MF050"));
    assert!(matches!(build(&c, &NullSink), Err(Error::Diagnostics(_))));
    // an error is never silenced
    let broken = t.path().join("broken");
    std::fs::create_dir(&broken).unwrap();
    let mut e = cfg(&broken, &t.path().join("out2")); // no glyphs at all
    e.ignore = vec!["MF001".into(), "MF002".into(), "MF003".into(), "MF004".into(), "MF005".into()];
    assert!(build(&e, &NullSink).is_err(), "an empty input folder still fails");
}

#[test]
fn ignore_entries_must_be_diagnostic_codes() {
    let t = tempfile::tempdir().unwrap();
    glyphs(t.path());
    // "Mé00" and "ÀMF1" are 5 bytes with a multi-byte character across index 2: must be an error, not a panic
    for bad in ["", "MF05", "X051", "MF05a", "MF0510", "all", "Mé00", "ÀMF1", "MF0é"] {
        let mut c = cfg(t.path(), &t.path().join("out"));
        c.ignore = vec![bad.into()];
        assert!(matches!(build(&c, &NullSink), Err(Error::Config(_))), "{bad:?} must be rejected");
        assert!(myfonty_core::scan(&c).is_err() && myfonty_core::preview(&c).is_err());
    }
}

#[test]
fn build_never_bumps_or_writes_project_files_but_front_ends_can() {
    let t = tempfile::tempdir().unwrap();
    let input = t.path().join("in");
    std::fs::create_dir(&input).unwrap();
    glyphs(&input);
    let project = t.path().join("myfonty.toml");
    let mut c = cfg(&input, &t.path().join("out"));
    c.output.bump_version = BumpKind::Patch;
    save_config(&project, &c).unwrap();
    let before = std::fs::read(&project).unwrap();

    let mut loaded = load_config(&project).unwrap();
    let mut rep = build(&loaded, &NullSink).unwrap();
    assert_eq!(rep.version, "1.000");
    assert_eq!(std::fs::read(&project).unwrap(), before, "build() must not touch the project file");

    // The front end bumps after success and writes the version back.
    rep.new_version = apply_version_bump(&mut loaded, &rep);
    assert_eq!(rep.new_version.as_deref(), Some("1.001"));
    assert_eq!(loaded.names.version, "1.001");
    update_project_version(&project, "1.001").unwrap();
    assert_eq!(load_config(&project).unwrap().names.version, "1.001");

    // The next build uses (and reports) the bumped version.
    let again = build(&load_config(&project).unwrap(), &NullSink).unwrap();
    assert_eq!(again.version, "1.001");
}

#[test]
fn a_failed_build_gives_nothing_to_bump() {
    let t = tempfile::tempdir().unwrap();
    let mut c = cfg(&t.path().join("does-not-exist"), &t.path().join("out"));
    c.output.bump_version = BumpKind::Major;
    assert!(build(&c, &NullSink).is_err());
    assert_eq!(c.names.version, "1.000", "nothing changed: bumping needs a BuildReport");
}

fn mini() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/mini")
}

#[test]
fn the_mini_fixture_loads_identically_from_toml_and_json() {
    let (toml, json) =
        (load_config(&mini().join("myfonty.toml")).unwrap(), load_config(&mini().join("myfonty.json")).unwrap());
    assert_eq!(toml, json);
    assert_eq!(toml.names.family, "Mini Fixture");
    assert_eq!(toml.output.formats.len(), 6);
    assert_eq!(toml.format_version, 1);
}

#[test]
fn converting_the_mini_fixture_roundtrips_in_a_scratch_copy() {
    let t = tempfile::tempdir().unwrap();
    let a = t.path().join("a.json");
    myfonty_core::convert_project(&mini().join("myfonty.toml"), &a).unwrap();
    let b = t.path().join("b.toml");
    myfonty_core::convert_project(&a, &b).unwrap();
    assert_eq!(load_config(&b).unwrap(), load_config(&mini().join("myfonty.toml")).unwrap());
}
