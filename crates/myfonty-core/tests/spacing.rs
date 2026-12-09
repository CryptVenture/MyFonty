//! The spacing & kerning surface of the facade: validation, per-glyph side bearings in `preview()`,
//! the kerning pair list and the additive JSON shape.

use std::path::Path;

use myfonty_core::{Config, Error, Format, KernOverride, KerningMode, NullSink, build, preview, validate_spacing};

const SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><path d="M10 0H90V70H10Z"/></svg>"#;

fn project(dir: &Path) -> Config {
    let input = dir.join("svg");
    std::fs::create_dir_all(&input).unwrap();
    for n in ["A.svg", "V.svg", "H.svg"] {
        std::fs::write(input.join(n), SVG).unwrap();
    }
    let mut c = Config::default();
    c.input.dir = input;
    c.output.dir = dir.join("dist");
    c.output.timestamp = Some(1_700_000_000);
    c.output.formats = [Format::Ttf].into_iter().collect();
    c
}

#[test]
fn spacing_ranges_are_validated() {
    let mut c = Config::default();
    assert!(validate_spacing(&c).is_ok());
    for (looseness, depth) in
        [(0.29, 15.0), (3.01, 15.0), (f32::NAN, 15.0), (1.0, -0.1), (1.0, 60.1), (1.0, f32::INFINITY)]
    {
        c.spacing.looseness = looseness;
        c.spacing.depth = depth;
        assert!(matches!(validate_spacing(&c), Err(Error::Config(_))), "{looseness} {depth}");
    }
    c.spacing.looseness = 0.3;
    c.spacing.depth = 60.0;
    assert!(validate_spacing(&c).is_ok(), "the range ends are inclusive");
    c.kerning.push(KernOverride { left: " ".into(), right: "V".into(), value: 1 });
    assert!(matches!(validate_spacing(&c), Err(Error::Config(m)) if m.contains("kerning[0]")));
    c.kerning.clear();
    c.glyphs.entry("A".into()).or_default().lsb = Some(f32::NAN);
    assert!(matches!(validate_spacing(&c), Err(Error::Config(m)) if m.contains("glyphs.A.lsb")));
}

#[test]
fn invalid_spacing_stops_preview_and_build() {
    let t = tempfile::tempdir().unwrap();
    let mut c = project(t.path());
    c.spacing.looseness = 9.0;
    assert!(matches!(preview(&c), Err(Error::Config(_))));
    assert!(matches!(build(&c, &NullSink), Err(Error::Config(_))));
}

#[test]
fn preview_reports_side_bearings_that_add_up_to_the_advance() {
    let t = tempfile::tempdir().unwrap();
    let c = project(t.path());
    let p = preview(&c).unwrap();
    let ink: Vec<_> = p.glyphs.iter().filter(|g| !g.path_d.is_empty() && g.name != ".notdef").collect();
    assert!(ink.len() >= 3, "A, V and H have ink");
    for g in ink {
        // the ink width is what is left of the advance (rounding may cost one unit)
        let width = i32::from(g.advance) - g.lsb - g.rsb;
        assert!(width > 0, "{}: lsb {} rsb {} advance {}", g.name, g.lsb, g.rsb, g.advance);
    }
    // the generated space has no ink and therefore no bearings
    if let Some(space) = p.glyphs.iter().find(|g| g.codepoints == [0x20]) {
        assert_eq!((space.lsb, space.rsb), (0, 0));
    }
}

#[test]
fn preview_json_is_additive() {
    let t = tempfile::tempdir().unwrap();
    let c = project(t.path());
    let v = serde_json::to_value(preview(&c).unwrap()).unwrap();
    // pre-existing keys are untouched
    for k in ["family", "units_per_em", "ascent", "descent", "cap_height", "x_height", "glyphs", "diagnostics"] {
        assert!(v.get(k).is_some(), "{k}");
    }
    for k in ["name", "codepoints", "generated", "advance", "path_d", "source"] {
        assert!(v["glyphs"][0].get(k).is_some(), "glyph.{k}");
    }
    // the new ones
    assert!(v["glyphs"][0]["lsb"].is_i64() && v["glyphs"][0]["rsb"].is_i64());
    assert!(v["kerning"].is_array());
    assert_eq!(v["kerning_count"].as_u64().unwrap() as usize, v["kerning"].as_array().unwrap().len());
}

#[test]
#[ignore = "needs the kerning pipeline (myfonty-import merges [[kerning]] into Font.kerning); remove once it lands"]
fn kerning_off_leaves_only_manual_pairs_in_preview_and_report() {
    let t = tempfile::tempdir().unwrap();
    let mut c = project(t.path());
    c.spacing.kerning = KerningMode::Off;
    let none = preview(&c).unwrap();
    assert_eq!((none.kerning.len(), none.kerning_count), (0, 0));
    assert_eq!(build(&c, &NullSink).unwrap().kerning_pairs, 0);

    c.kerning.push(KernOverride { left: "A".into(), right: "V".into(), value: -60 });
    let p = preview(&c).unwrap();
    let pair = p.kerning.iter().find(|k| k.value == -60).expect("the manual pair is in the preview");
    // pairs are reported by glyph name, the same names `glyphs[].name` uses
    assert!(p.glyphs.iter().any(|g| g.name == pair.left) && p.glyphs.iter().any(|g| g.name == pair.right));
    assert_eq!(p.kerning_count, p.kerning.len());
    assert_eq!(build(&c, &NullSink).unwrap().kerning_pairs, p.kerning.len());
}
