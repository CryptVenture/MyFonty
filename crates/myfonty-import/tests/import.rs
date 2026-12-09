//! End-to-end `import()` tests on synthetic tight-viewBox glyph folders.

use std::path::Path;
use std::sync::Mutex;

use kurbo::{BezPath, PathEl};
use myfonty_import::{import, orient};
use myfonty_model::{
    Config, Error, GlyphKind, GlyphOverride, HorizontalMode, NullSink, ProgressEvent, Severity, Stage, VerticalMode,
};

fn write(dir: &Path, name: &str, w: f64, h: f64, body: &str) {
    let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}">{body}</svg>"#);
    std::fs::write(dir.join(name), svg).unwrap();
}

fn rect(dir: &Path, name: &str, w: f64, h: f64) {
    write(dir, name, w, h, &format!(r#"<rect width="{w}" height="{h}"/>"#));
}

/// The mini set from `placement` tests, as files (tight viewBoxes, rectangles).
fn mini_set(dir: &Path) {
    rect(dir, "U+0045.svg", 12.0, 20.0); // E
    rect(dir, "U+0048.svg", 14.0, 20.0); // H
    rect(dir, "U+0078.svg", 11.0, 14.8); // x
    rect(dir, "U+006F.svg", 12.0, 15.6); // o
    rect(dir, "U+0067.svg", 12.0, 21.0); // g
    rect(dir, "U+0070.svg", 12.0, 21.0); // p
    rect(dir, "U+002C.svg", 3.0, 7.0); // comma
    rect(dir, "U+002D.svg", 6.0, 2.0); // hyphen
    rect(dir, "U+005F.svg", 20.0, 1.5); // underscore
    rect(dir, "U+0028.svg", 6.0, 30.0); // (
}

fn cfg(dir: &Path) -> Config {
    let mut c = Config::default();
    c.input.dir = dir.to_path_buf();
    c.output.timestamp = Some(1_700_000_000);
    c
}

/// Shoelace area of every (line-only) contour.
fn contour_areas(p: &BezPath) -> Vec<f64> {
    let mut out = Vec::new();
    let mut cur = Vec::new();
    for el in p.elements() {
        match el {
            PathEl::MoveTo(q) => cur = vec![*q],
            PathEl::LineTo(q) => cur.push(*q),
            PathEl::ClosePath => out.push(orient::signed_area(&std::mem::take(&mut cur))),
            _ => {}
        }
    }
    out
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.011
}

fn glyph(f: &myfonty_model::Font, c: char) -> &myfonty_model::Glyph {
    f.glyphs.iter().find(|g| g.codepoints.contains(&c)).unwrap_or_else(|| panic!("no glyph for {c:?}"))
}

#[test]
fn mini_tight_set_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    mini_set(dir.path());
    let r = import(&cfg(dir.path()), &NullSink).unwrap();
    let f = &r.font;

    assert_eq!(f.glyphs[0].name, ".notdef");
    assert_eq!(f.timestamp, 1_700_000_000);
    assert_eq!((f.metrics.cap_height, f.metrics.x_height), (700, 518));
    assert_eq!((f.metrics.ascent, f.metrics.descent), (800, 200));
    for name in [".null", "CR", "space", "nbspace"] {
        assert!(f.glyphs.iter().any(|g| g.name == name && g.kind == GlyphKind::Generated), "{name}");
    }

    let e = glyph(f, 'E');
    let b = e.bounds().unwrap();
    assert!(near(b.y0, 0.0) && near(b.y1, 700.0) && near(b.x0, 50.0) && near(b.x1, 470.0), "{b:?}");
    assert_eq!(e.advance, 520);
    assert_eq!(e.kind, GlyphKind::Imported);
    assert!(e.source.is_some());

    let g = glyph(f, 'g').bounds().unwrap();
    assert!(near(g.y1, 518.0) && near(g.y0, -217.0), "{g:?}");
    let o = glyph(f, 'o').bounds().unwrap();
    assert!(near(o.y0, -14.0) && near(o.y1, 532.0), "{o:?}");
    let c = glyph(f, ',').bounds().unwrap();
    assert!(near(c.y0, -140.0) && near(c.y1, 105.0), "{c:?}");

    // Outer contours are clockwise in y-up font space: negative shoelace area.
    assert_eq!(contour_areas(&e.outline), [-420.0 * 700.0]);

    let info: Vec<_> = r.diagnostics.iter().filter(|d| d.code == "MF030").collect();
    assert_eq!(info.len(), 1);
    assert_eq!(info[0].severity, Severity::Info);
    assert!(info[0].message.contains("vertical=tight") && info[0].message.contains("scale=35.0000"));
}

#[test]
fn import_is_deterministic() {
    let dir = tempfile::tempdir().unwrap();
    mini_set(dir.path());
    let a = import(&cfg(dir.path()), &NullSink).unwrap();
    let b = import(&cfg(dir.path()), &NullSink).unwrap();
    let key = |f: &myfonty_model::Font| {
        f.glyphs.iter().map(|g| (g.name.clone(), g.advance, g.outline.to_svg())).collect::<Vec<_>>()
    };
    assert_eq!(key(&a.font), key(&b.font));
    assert_eq!(a.diagnostics, b.diagnostics);
}

#[test]
fn shapes_strokes_donuts_and_use() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    rect(d, "U+0045.svg", 12.0, 20.0);
    write(d, "U+0048.svg", 14.0, 20.0, r#"<rect width="14" height="20"/>"#);
    // even-odd donut drawn with identical winding for both rings
    write(d, "U+004F.svg", 20.0, 20.0, r#"<path fill-rule="evenodd" d="M0 0H20V20H0Z M5 5H15V15H5Z"/>"#);
    // stroke-only horizontal line, 4 thick -> 20 x 4 outline
    write(d, "U+002D.svg", 20.0, 4.0, r#"<path d="M0 2H20" fill="none" stroke="black" stroke-width="4"/>"#);
    // `use` + transform
    write(
        d,
        "U+0069.svg",
        10.0,
        10.0,
        r##"<defs><rect id="r" width="10" height="10"/></defs><g transform="translate(0 0)"><use href="#r"/></g>"##,
    );
    let r = import(&cfg(d), &NullSink).unwrap();
    let f = &r.font;
    let o = glyph(f, 'O');
    let contours = o.outline.elements().iter().filter(|e| matches!(e, PathEl::MoveTo(_))).count();
    assert_eq!(contours, 2);
    // Outer ring clockwise (negative), hole counter-clockwise (positive), scale 35.
    assert_eq!(contour_areas(&o.outline), [-700.0 * 700.0, 350.0 * 350.0]);
    let dash = glyph(f, '-').bounds().unwrap();
    assert!(near(dash.x1 - dash.x0, 20.0 * 35.0), "{dash:?}");
    assert!(near(dash.y1 - dash.y0, 4.0 * 35.0), "{dash:?}");
    let i = glyph(f, 'i').bounds().unwrap();
    assert!(near(i.x1 - i.x0, 350.0) && near(i.y0, 0.0));
}

#[test]
fn broken_file_only_loses_that_file() {
    let dir = tempfile::tempdir().unwrap();
    mini_set(dir.path());
    std::fs::write(dir.path().join("U+0041.svg"), "this is not svg").unwrap();
    let r = import(&cfg(dir.path()), &NullSink).unwrap();
    let err: Vec<_> = r.diagnostics.iter().filter(|d| d.severity == Severity::Error).collect();
    assert_eq!(err.len(), 1, "{err:?}");
    assert_eq!(err[0].code, "MF020");
    assert!(err[0].file.as_ref().unwrap().ends_with("U+0041.svg"));
    assert!(r.font.glyphs.iter().all(|g| !g.codepoints.contains(&'A')));
    assert!(r.font.glyphs.iter().any(|g| g.codepoints.contains(&'E')));
}

#[test]
fn empty_and_missing_folders_do_not_panic() {
    let dir = tempfile::tempdir().unwrap();
    assert!(import(&cfg(dir.path()), &NullSink).is_err());
    assert!(import(&cfg(&dir.path().join("nope")), &NullSink).is_err());
    // only broken files
    std::fs::write(dir.path().join("U+0041.svg"), "").unwrap();
    match import(&cfg(dir.path()), &NullSink) {
        Err(Error::Diagnostics(d)) => {
            assert!(d.iter().any(|d| d.code == "MF020") && d.iter().any(|d| d.code == "MF045"))
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn invalid_metrics_are_config_errors() {
    let dir = tempfile::tempdir().unwrap();
    mini_set(dir.path());
    let mut c = cfg(dir.path());
    c.metrics.units_per_em = 0;
    assert!(matches!(import(&c, &NullSink), Err(Error::Config(_))));
}

#[test]
fn progress_events_cover_scan_and_import() {
    let dir = tempfile::tempdir().unwrap();
    mini_set(dir.path());
    let events = Mutex::new(Vec::<ProgressEvent>::new());
    let sink = |e: ProgressEvent| events.lock().unwrap().push(e);
    import(&cfg(dir.path()), &sink).unwrap();
    let ev = events.into_inner().unwrap();
    assert!(ev.iter().any(|e| e.stage == Stage::Scan));
    let imports: Vec<_> = ev.iter().filter(|e| e.stage == Stage::Import).collect();
    assert!(
        imports.len() >= 10 && imports.iter().all(|e| e.total == 10 || e.current == imports.last().unwrap().current)
    );
    assert!(imports.iter().any(|e| e.current == 10));
}

#[test]
fn frame_mode_set_and_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    // shared 100 x 100 artboards, baseline at 80 %
    write(d, "U+0045.svg", 100.0, 100.0, r#"<rect x="10" y="10" width="50" height="70"/>"#);
    write(d, "U+0067.svg", 100.0, 100.0, r#"<rect x="10" y="40" width="50" height="55"/>"#);
    let mut c = cfg(d);
    let r = import(&c, &NullSink).unwrap();
    let m = r.diagnostics.iter().find(|d| d.code == "MF030").unwrap();
    assert!(m.message.contains("vertical=frame") && m.message.contains("horizontal=frame"), "{}", m.message);
    let g = glyph(&r.font, 'g').bounds().unwrap();
    assert!(near(g.y0, -150.0), "{g:?}");
    assert_eq!(glyph(&r.font, 'E').advance, 1000);

    // Forcing tight mode with a bottom override on g (SVG units; negative = below baseline).
    c.metrics.vertical = VerticalMode::Tight;
    c.metrics.horizontal = HorizontalMode::Ink;
    c.glyphs.insert("U+0067".into(), GlyphOverride { bottom: Some(-10.0), ..Default::default() });
    let r = import(&c, &NullSink).unwrap();
    // E is 70 tall -> cap 700 -> scale 10; bottom override -10 SVG units -> -100 font units.
    assert!(near(glyph(&r.font, 'g').bounds().unwrap().y0, -100.0));
}

#[test]
fn pua_assigns_unmapped_files() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    rect(d, "U+0045.svg", 12.0, 20.0);
    rect(d, "logo.svg", 20.0, 20.0);
    let mut c = cfg(d);
    c.input.pua = true;
    let r = import(&c, &NullSink).unwrap();
    let logo = r.font.glyphs.iter().find(|g| g.source.as_ref().is_some_and(|p| p.ends_with("logo.svg"))).unwrap();
    assert_eq!(logo.codepoints, ['\u{e000}']);
}

#[test]
fn ignored_files_are_skipped() {
    let dir = tempfile::tempdir().unwrap();
    mini_set(dir.path());
    let mut c = cfg(dir.path());
    c.glyphs.insert("U+0067".into(), GlyphOverride { ignore: true, ..Default::default() });
    let r = import(&c, &NullSink).unwrap();
    assert!(r.font.glyphs.iter().all(|g| !g.codepoints.contains(&'g')));
}
