//! Output safety through the public `build()` API.

use std::path::Path;

use myfonty_core::{Config, Error, Format, NullSink, build};

fn glyph_dir(dir: &Path) {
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

#[test]
fn basename_cannot_escape_the_output_dir() {
    let t = tempfile::tempdir().unwrap();
    let input = t.path().join("in");
    std::fs::create_dir(&input).unwrap();
    glyph_dir(&input);
    for bad in ["../evil", "..", "sub/dir", "a\\b", "/abs/path"] {
        let mut c = cfg(&input, &t.path().join("out"));
        c.output.basename = Some(bad.into());
        assert!(matches!(build(&c, &NullSink), Err(Error::Config(_))), "{bad}");
    }
    assert!(!t.path().join("out").exists(), "nothing created for a rejected basename");
    assert!(!t.path().join("evil.ttf").exists());
}

#[test]
fn family_names_with_separators_stay_inside_the_output_dir() {
    let t = tempfile::tempdir().unwrap();
    let input = t.path().join("in");
    std::fs::create_dir(&input).unwrap();
    glyph_dir(&input);
    let mut c = cfg(&input, &t.path().join("out"));
    c.names.family = "../../etc/passwd".into();
    let rep = build(&c, &NullSink).unwrap();
    for a in &rep.artifacts {
        assert!(!a.file_name.contains(['/', '\\']), "{}", a.file_name);
        assert!(t.path().join("out").join(&a.file_name).is_file());
    }
}

#[test]
fn svg_font_never_overwrites_an_input_glyph() {
    let t = tempfile::tempdir().unwrap();
    glyph_dir(t.path());
    let before = std::fs::read(t.path().join("A.svg")).unwrap();
    let mut c = cfg(t.path(), t.path());
    c.output.formats = [Format::Svg].into();
    c.output.basename = Some("A".into());
    let err = build(&c, &NullSink).unwrap_err();
    assert!(matches!(err, Error::Config(ref m) if m.contains("A.svg")), "{err}");
    assert_eq!(std::fs::read(t.path().join("A.svg")).unwrap(), before);
    assert!(!t.path().join("myfonty.json").exists(), "a refused build writes nothing");

    // a non-colliding name in the same folder is allowed
    c.output.basename = Some("Font".into());
    build(&c, &NullSink).unwrap();
    assert_eq!(std::fs::read(t.path().join("A.svg")).unwrap(), before);
    assert!(t.path().join("Font.svg").is_file());
}

#[test]
fn successful_build_leaves_no_temp_files() {
    let t = tempfile::tempdir().unwrap();
    let input = t.path().join("in");
    std::fs::create_dir(&input).unwrap();
    glyph_dir(&input);
    let out = t.path().join("out");
    build(&cfg(&input, &out), &NullSink).unwrap();
    let leftovers: Vec<_> = std::fs::read_dir(&out)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with('.') || n.ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn failed_write_keeps_previous_outputs() {
    let t = tempfile::tempdir().unwrap();
    let input = t.path().join("in");
    std::fs::create_dir(&input).unwrap();
    glyph_dir(&input);
    let out = t.path().join("out");
    let c = cfg(&input, &out);
    build(&c, &NullSink).unwrap();
    let ttf = out.join("MyFont-Regular.ttf");
    let good = std::fs::read(&ttf).unwrap();
    // Make the manifest name unusable (a directory): the rebuild must fail before replacing anything.
    std::fs::remove_file(out.join("myfonty.json")).unwrap();
    std::fs::create_dir(out.join("myfonty.json")).unwrap();
    let mut c2 = c.clone();
    c2.names.version = "9.000".into();
    assert!(matches!(build(&c2, &NullSink), Err(Error::Io { .. })));
    assert_eq!(std::fs::read(&ttf).unwrap(), good, "old font untouched");
}
