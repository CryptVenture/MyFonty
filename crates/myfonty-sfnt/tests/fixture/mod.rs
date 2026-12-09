//! Shared test fixture: a small but feature-complete `Font` built in code.
#![allow(dead_code)]

use kurbo::{BezPath, Circle, Shape};
use myfonty_model::{Font, FontMetrics, FontNames, Glyph, GlyphKind, StyleConfig};

pub fn square(x0: f64, y0: f64, x1: f64, y1: f64, clockwise: bool) -> BezPath {
    let mut p = BezPath::new();
    p.move_to((x0, y0));
    if clockwise {
        p.line_to((x0, y1));
        p.line_to((x1, y1));
        p.line_to((x1, y0));
    } else {
        p.line_to((x1, y0));
        p.line_to((x1, y1));
        p.line_to((x0, y1));
    }
    p.close_path();
    p
}

/// Cubic circle (kurbo emits cubics for `Circle::to_path`... converted explicitly).
pub fn ring(cx: f64, cy: f64, r_out: f64, r_in: f64) -> BezPath {
    // Circle::to_path yields cubics (and one quad-free sequence).
    let mut outer = Circle::new((cx, cy), r_out).to_path(0.01);
    let mut inner = Circle::new((cx, cy), r_in).to_path(0.01);
    // Make the inner contour run opposite to the outer one.
    inner = reverse(&inner);
    outer.extend(inner);
    outer
}

fn reverse(p: &BezPath) -> BezPath {
    // kurbo 0.13 has `reverse_subpaths`.
    p.reverse_subpaths()
}

fn glyph(name: &str, cps: &[char], outline: BezPath, advance: u16) -> Glyph {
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

pub fn sample_font() -> Font {
    let mut glyphs = Vec::new();

    let mut notdef = square(50.0, 0.0, 450.0, 700.0, true);
    notdef.extend(square(100.0, 50.0, 400.0, 650.0, false));
    let mut g = glyph(".notdef", &[], notdef, 500);
    g.kind = GlyphKind::Generated;
    glyphs.push(g);

    for (name, cp, adv) in [(".null", '\0', 0u16), ("CR", '\r', 0), ("space", ' ', 250)] {
        let mut g = glyph(name, &[cp], BezPath::new(), adv);
        g.kind = GlyphKind::Generated;
        glyphs.push(g);
    }

    // A: triangle with a hole (lines only)
    let mut a = BezPath::new();
    a.move_to((50.0, 0.0));
    a.line_to((300.0, 700.0));
    a.line_to((550.0, 0.0));
    a.close_path();
    a.extend(square_tri_hole());
    glyphs.push(glyph("A", &['A'], a, 600));

    glyphs.push(glyph("B", &['B'], square(60.0, 0.0, 540.0, 700.0, true), 600));
    glyphs.push(glyph("o", &['o'], ring(300.0, 250.0, 250.0, 130.0), 600));
    glyphs.push(glyph("f", &['f'], square(100.0, 0.0, 220.0, 720.0, true), 340));
    glyphs.push(glyph("i", &['i'], square(80.0, 0.0, 200.0, 520.0, true), 280));

    // f_i ligature: ink spans the combined width
    let mut fi = glyph("f_i", &[], square(100.0, 0.0, 480.0, 720.0, true), 620);
    fi.ligature = Some(vec!['f', 'i']);
    glyphs.push(fi);

    // Overlapping contours (two squares crossing), same direction.
    let mut ov = square(0.0, 0.0, 400.0, 400.0, true);
    ov.extend(square(200.0, 200.0, 600.0, 600.0, true));
    glyphs.push(glyph("O", &['O'], ov, 700));

    // Astral code point
    glyphs.push(glyph("smile", &['\u{1F600}'], ring(400.0, 350.0, 320.0, 60.0), 800));

    // Alternate for A
    let mut alt = glyph("A.ss01", &[], square(50.0, 0.0, 550.0, 650.0, true), 600);
    alt.feature = Some("ss01".into());
    alt.alternate_of = Some("A".into());
    glyphs.push(alt);

    // Glyph with negative left side bearing and a quadratic curve
    let mut q = BezPath::new();
    q.move_to((-40.0, 0.0));
    q.quad_to((300.0, 800.0), (640.0, 0.0));
    q.close_path();
    glyphs.push(glyph("Q", &['Q'], q, 600));

    Font {
        kerning: Vec::new(),
        variation: None,
        names: FontNames {
            family: "Test Font".into(),
            copyright: "Copyright (c) Test".into(),
            vendor_id: "TEST".into(),
            ..FontNames::default()
        },
        style: StyleConfig::default(),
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
        glyphs,
        timestamp: 1_700_000_000,
    }
}

fn square_tri_hole() -> BezPath {
    let mut h = BezPath::new();
    h.move_to((230.0, 150.0));
    h.line_to((370.0, 150.0));
    h.line_to((300.0, 350.0));
    h.close_path();
    h
}
