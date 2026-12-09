//! `build()` honours metrics options (tolerance) and rejects invalid values.

use std::path::Path;

use myfonty_core::{Config, Error, Format, NullSink, build};

fn curvy_dir(dir: &Path) {
    // A circle (cubic arcs) tall enough for visible conversion differences.
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><circle cx="50" cy="50" r="50"/></svg>"#;
    std::fs::write(dir.join("O.svg"), svg).unwrap();
    std::fs::write(dir.join("H.svg"), svg).unwrap();
}

fn cfg(input: &Path, output: &Path, tolerance: f32) -> Config {
    let mut c = Config::default();
    c.input.dir = input.to_path_buf();
    c.output.dir = output.to_path_buf();
    c.output.timestamp = Some(1_700_000_000);
    c.output.formats = [Format::Ttf].into_iter().collect();
    c.metrics.tolerance = tolerance;
    c
}

fn ttf_bytes(input: &Path, root: &Path, tolerance: f32) -> Vec<u8> {
    let out = root.join(format!("out-{tolerance}"));
    let rep = build(&cfg(input, &out, tolerance), &NullSink).unwrap();
    let a = rep.artifacts.iter().find(|a| a.format == Some(Format::Ttf)).unwrap();
    std::fs::read(out.join(&a.file_name)).unwrap()
}

#[test]
fn tolerance_is_applied_to_the_truetype_output() {
    let t = tempfile::tempdir().unwrap();
    let input = t.path().join("in");
    std::fs::create_dir(&input).unwrap();
    curvy_dir(&input);
    let tight = ttf_bytes(&input, t.path(), 0.05);
    let loose = ttf_bytes(&input, t.path(), 8.0);
    assert_ne!(tight, loose, "a different tolerance must change the glyf data");
    assert!(tight.len() > loose.len(), "tight {} vs loose {} bytes", tight.len(), loose.len());
}

#[test]
fn invalid_tolerance_is_a_config_error() {
    let t = tempfile::tempdir().unwrap();
    let input = t.path().join("in");
    std::fs::create_dir(&input).unwrap();
    curvy_dir(&input);
    for bad in [0.0, -1.0, 10.5, f32::NAN, f32::INFINITY] {
        let c = cfg(&input, &t.path().join("out"), bad);
        assert!(matches!(build(&c, &NullSink), Err(Error::Config(m)) if m.contains("tolerance")), "{bad}");
    }
    assert!(!t.path().join("out").exists());
    // the boundary is accepted
    build(&cfg(&input, &t.path().join("out"), 10.0), &NullSink).unwrap();
}
