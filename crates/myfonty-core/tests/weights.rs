//! Multi-weight projects through the public API: configuration checks, project files, scans.
//! Tests that need the importer's weight pipeline and the variable-font writer are `#[ignore]`d
//! until those land (the end-to-end set lives in `myfonty-e2e/tests/weights.rs`).

use std::path::Path;

use myfonty_core::{
    Config, Error, Format, InstanceConfig, MasterConfig, NullSink, build, load_config, preview_weight, save_config,
    scan_weights,
};

fn glyph_dir(dir: &Path, names: &[&str]) {
    std::fs::create_dir_all(dir).unwrap();
    for n in names {
        std::fs::write(
            dir.join(n),
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 20"><rect width="10" height="20"/></svg>"#,
        )
        .unwrap();
    }
}

fn cfg(root: &Path) -> Config {
    let mut c = Config::default();
    c.input.dir = root.join("Regular");
    c.output.dir = root.join("out");
    c.output.timestamp = Some(1_700_000_000);
    c.masters = vec![
        MasterConfig { name: "Light".into(), weight: 300, dir: None, grow: None },
        MasterConfig { name: "Bold".into(), weight: 700, dir: Some(root.join("Bold")), grow: None },
    ];
    c
}

#[test]
fn invalid_weights_are_config_errors_and_write_nothing() {
    let t = tempfile::tempdir().unwrap();
    glyph_dir(&t.path().join("Regular"), &["A.svg"]);
    glyph_dir(&t.path().join("Bold"), &["A.svg"]);
    type Edit = fn(&mut Config);
    let cases: [(&str, Edit); 6] = [
        ("duplicate base weight", |c| c.masters[0].weight = 400),
        ("duplicate master weight", |c| c.masters[0].weight = 700),
        ("empty name", |c| c.masters[0].name.clear()),
        ("instance equals master", |c| c.instances = vec![InstanceConfig { name: "Heavy".into(), weight: 700 }]),
        ("instance out of range", |c| c.instances = vec![InstanceConfig { name: "Heavy".into(), weight: 900 }]),
        ("nothing to build", |c| {
            c.variable.enabled = false;
            c.variable.static_instances = false;
        }),
    ];
    for (what, edit) in cases {
        let mut c = cfg(t.path());
        edit(&mut c);
        assert!(matches!(build(&c, &NullSink), Err(Error::Config(_))), "{what}");
        assert!(matches!(preview_weight(&c, None), Err(Error::Config(_))) || what.is_empty(), "{what}");
    }
    assert!(!t.path().join("out").exists(), "a rejected configuration creates no output folder");
}

#[test]
fn a_project_without_masters_is_untouched_by_the_weight_checks() {
    let t = tempfile::tempdir().unwrap();
    glyph_dir(&t.path().join("Regular"), &["A.svg", "B.svg"]);
    let mut c = Config::default();
    c.input.dir = t.path().join("Regular");
    c.output.dir = t.path().join("out");
    c.output.formats = [Format::Ttf].into();
    c.output.timestamp = Some(1_700_000_000);
    let rep = build(&c, &NullSink).unwrap();
    assert!(rep.weights.is_empty());
    assert!(rep.artifacts.iter().all(|a| a.instance.is_none() && !a.variable && a.weight.is_none()));
    let json = serde_json::to_value(&rep).unwrap();
    assert!(json["artifacts"][0].get("variable").is_none() && json["artifacts"][0].get("instance").is_none());
    assert_eq!(json["weights"], serde_json::json!([]));
    let p = preview_weight(&c, None).unwrap();
    assert!(p.weights.is_empty() && p.weight.is_none() && p.weight_range.is_none());
    assert!(scan_weights(&c).unwrap().is_empty());
}

#[test]
fn master_folders_are_saved_relative_and_resolved_on_load() {
    let t = tempfile::tempdir().unwrap();
    let mut c = cfg(t.path());
    c.masters[1].dir = Some(t.path().join("Bold"));
    let file = t.path().join("myfonty.toml");
    save_config(&file, &c).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("[[masters]]") && text.contains("dir = \"Bold\""), "{text}");
    assert!(!text.contains(&t.path().display().to_string()), "no absolute path inside the project folder: {text}");
    let back = load_config(&file).unwrap();
    assert_eq!(back.masters[1].dir.as_deref(), Some(t.path().join("Bold").as_path()));
    assert_eq!(back.masters[0].dir, None);
    // moving the project folder keeps the master folder working
    let moved = tempfile::tempdir().unwrap();
    std::fs::copy(&file, moved.path().join("myfonty.toml")).unwrap();
    let again = load_config(&moved.path().join("myfonty.toml")).unwrap();
    assert_eq!(again.masters[1].dir.as_deref(), Some(moved.path().join("Bold").as_path()));
}

#[test]
fn json_projects_carry_the_weights_too() {
    let t = tempfile::tempdir().unwrap();
    let mut c = cfg(t.path());
    c.instances = vec![InstanceConfig { name: "Medium".into(), weight: 500 }];
    let file = t.path().join("p.json");
    save_config(&file, &c).unwrap();
    let back = load_config(&file).unwrap();
    assert_eq!(back.masters, c.masters);
    assert_eq!(back.instances, c.instances);
    assert_eq!(back.synthesis, c.synthesis);
    assert_eq!(back.variable, c.variable);
}

#[test]
fn old_project_files_without_weight_keys_still_load() {
    let t = tempfile::tempdir().unwrap();
    let file = t.path().join("myfonty.toml");
    std::fs::write(&file, "format_version = 1\n[names]\nfamily = \"Old\"\n").unwrap();
    let c = load_config(&file).unwrap();
    assert!(c.masters.is_empty() && c.instances.is_empty());
    assert!(c.variable.enabled && c.variable.static_instances);
}

#[test]
fn output_may_not_overwrite_an_svg_in_a_master_folder() {
    let t = tempfile::tempdir().unwrap();
    glyph_dir(&t.path().join("Regular"), &["A.svg"]);
    glyph_dir(&t.path().join("Bold"), &["A.svg", "MyFont-Bold.svg"]);
    let mut c = cfg(t.path());
    c.masters.remove(0);
    c.output.dir = t.path().join("Bold");
    c.output.formats = [Format::Svg].into();
    c.variable.enabled = false;
    // (fails before or after the importer: either way it must be a refusal, never a silent overwrite)
    let before = std::fs::read(t.path().join("Bold/MyFont-Bold.svg")).unwrap();
    let r = build(&c, &NullSink);
    assert!(r.is_err());
    assert_eq!(std::fs::read(t.path().join("Bold/MyFont-Bold.svg")).unwrap(), before);
}
