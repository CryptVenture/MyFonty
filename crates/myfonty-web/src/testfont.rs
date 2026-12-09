//! Shared fixtures for the generator tests: a small in-memory `Font` and artifact lists.

use myfonty_model::kurbo::BezPath;
use myfonty_model::*;

fn glyph(name: &str, cps: &[char], advance: u16, outline: BezPath) -> Glyph {
    Glyph {
        name: name.into(),
        codepoints: cps.to_vec(),
        ligature: None,
        feature: None,
        alternate_of: None,
        outline,
        advance,
        kind: GlyphKind::Imported,
        source: None,
    }
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> BezPath {
    let mut p = BezPath::new();
    p.move_to((x0, y0));
    p.line_to((x1, y0));
    p.line_to((x1, y1));
    p.line_to((x0, y1));
    p.close_path();
    p
}

pub fn font() -> Font {
    let names = FontNames {
        family: "Test Sans".into(),
        designer: "Ada <Lovelace> & \"Co\"".into(),
        designer_url: "https://example.com/ada?a=1&b=2".into(),
        license: "OFL 1.1".into(),
        license_url: "javascript:alert(1)".into(),
        copyright: "Copyright (c) 2025".into(),
        ..Default::default()
    };

    let mut a = BezPath::new();
    a.move_to((0.0, 0.0));
    a.line_to((300.0, 700.0));
    a.line_to((600.0, 0.0));
    a.close_path();

    let mut b = BezPath::new();
    b.move_to((50.0, 0.0));
    b.quad_to((300.0, 400.5), (550.0, 0.0));
    b.curve_to((400.0, -100.0), (200.0, -100.25), (50.0, 0.0));
    b.close_path();

    let mut fi = glyph("f_i", &[], 650, rect(10.0, 0.0, 640.0, 720.0));
    fi.ligature = Some(vec!['f', 'i']);
    let mut a_alt = glyph("A.ss01", &[], 620, rect(0.0, 0.0, 620.0, 700.0));
    a_alt.feature = Some("ss01".into());
    a_alt.alternate_of = Some("A".into());

    let mut space = glyph("space", &[' ', '\u{A0}'], 250, BezPath::new());
    space.kind = GlyphKind::Generated;
    let mut notdef = glyph(".notdef", &[], 500, rect(50.0, 0.0, 450.0, 700.0));
    notdef.kind = GlyphKind::Generated;

    Font {
        kerning: Vec::new(),
        names,
        style: StyleConfig { weight: 700, width: 5, italic: true, italic_angle: -10.0 },
        metrics: FontMetrics {
            units_per_em: 1000,
            ascent: 800,
            descent: 200,
            line_gap: 0,
            cap_height: 700,
            x_height: 500,
            underline_position: -100,
            underline_thickness: 50,
        },
        glyphs: vec![
            notdef,
            space,
            glyph("A", &['A'], 600, a),
            glyph("B", &['B'], 600, b),
            glyph("uniE000", &['\u{E000}'], 500, rect(0.0, 0.0, 500.0, 500.0)),
            glyph("ampersand", &['&', '<'], 640, rect(5.0, 0.0, 600.0, 700.0)),
            fi,
            a_alt,
        ],
        timestamp: 0,
    }
}

pub fn artifacts(formats: &[Format]) -> Vec<Artifact> {
    formats
        .iter()
        .enumerate()
        .map(|(i, f)| Artifact {
            file_name: format!("TestSans-BoldItalic.{}", f.extension()),
            format: Some(*f),
            size: 1000 + i as u64,
            sha256: None,
        })
        .collect()
}
