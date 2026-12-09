//! Round-trip tests: encode a font to CFF, wrap it in a minimal sfnt, and re-read it
//! with skrifa/read-fonts. Independent of the shared table builders.

use kurbo::{BezPath, ParamCurve, ParamCurveNearest, PathEl, PathSeg, Shape};
use myfonty_model::{Font, FontMetrics, FontNames, Glyph, GlyphKind, StyleConfig};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};

use super::encode_cff;

// ---------------------------------------------------------------------------
// Minimal sfnt wrapper
// ---------------------------------------------------------------------------

fn be16(v: u16) -> [u8; 2] {
    v.to_be_bytes()
}

fn minimal_otf(font: &Font, cff: &[u8]) -> Vec<u8> {
    let n = font.glyphs.len() as u16;
    let mut head = vec![0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x5f, 0x0f, 0x3c, 0xf5, 0, 0];
    head.extend(be16(font.metrics.units_per_em));
    head.extend([0u8; 16]);
    head.extend([0u8; 8]); // bbox
    head.extend([0u8; 2 + 2 + 2]); // macStyle, lowestRecPPEM, fontDirectionHint
    head.extend([0u8; 2 + 2]); // indexToLocFormat, glyphDataFormat
    assert_eq!(head.len(), 54);

    let mut hhea = vec![0, 1, 0, 0];
    hhea.extend([0u8; 30]);
    hhea.extend(be16(n)); // numberOfHMetrics
    assert_eq!(hhea.len(), 36);

    let mut maxp = vec![0, 0, 0x50, 0];
    maxp.extend(be16(n));

    let mut hmtx = Vec::new();
    for g in &font.glyphs {
        hmtx.extend(be16(g.advance));
        hmtx.extend(be16(0));
    }

    let tables: Vec<([u8; 4], Vec<u8>)> =
        vec![(*b"CFF ", cff.to_vec()), (*b"head", head), (*b"hhea", hhea), (*b"hmtx", hmtx), (*b"maxp", maxp)];
    let mut out = vec![b'O', b'T', b'T', b'O'];
    out.extend(be16(tables.len() as u16));
    out.extend([0u8; 6]); // search params (unused by readers)
    let mut off = 12 + 16 * tables.len();
    for (tag, data) in &tables {
        out.extend(tag);
        out.extend([0u8; 4]);
        out.extend((off as u32).to_be_bytes());
        out.extend((data.len() as u32).to_be_bytes());
        off += data.len().div_ceil(4) * 4;
    }
    for (_, data) in &tables {
        out.extend(data);
        out.extend(std::iter::repeat_n(0u8, data.len().div_ceil(4) * 4 - data.len()));
    }
    out
}

// ---------------------------------------------------------------------------
// Reading back
// ---------------------------------------------------------------------------

#[derive(Default)]
struct PathPen(BezPath);

impl OutlinePen for PathPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to((f64::from(x), f64::from(y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to((f64::from(x), f64::from(y)));
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.0.quad_to((f64::from(cx0), f64::from(cy0)), (f64::from(x), f64::from(y)));
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.curve_to(
            (f64::from(cx0), f64::from(cy0)),
            (f64::from(cx1), f64::from(cy1)),
            (f64::from(x), f64::from(y)),
        );
    }
    fn close(&mut self) {
        self.0.close_path();
    }
}

fn subpaths(p: &BezPath) -> Vec<BezPath> {
    let mut out: Vec<BezPath> = Vec::new();
    for el in p.elements() {
        if matches!(el, PathEl::MoveTo(_)) {
            let mut b = BezPath::new();
            b.push(*el);
            out.push(b);
        } else if let Some(last) = out.last_mut() {
            last.push(*el);
        }
    }
    out.iter_mut().for_each(|b| {
        if !matches!(b.elements().last(), Some(PathEl::ClosePath)) {
            b.close_path();
        }
    });
    out
}

/// Max distance from sampled points of `a` to the outline `b` (all subpaths).
fn max_deviation(a: &BezPath, b: &BezPath) -> f64 {
    let b_segs: Vec<PathSeg> = b.segments().collect();
    let mut worst: f64 = 0.0;
    for seg in a.segments() {
        for i in 0..=8 {
            let p = seg.eval(f64::from(i) / 8.0);
            let d = b_segs.iter().map(|s| s.nearest(p, 1e-3).distance_sq).fold(f64::INFINITY, f64::min).sqrt();
            worst = worst.max(d);
        }
    }
    worst
}

fn check_roundtrip(font: &Font) {
    let cff = encode_cff(font).expect("encode");
    assert_font_matches(font, &minimal_otf(font, &cff));
}

/// Re-read `data` (any sfnt with a `CFF ` table) with skrifa and compare glyph names,
/// advances and outlines (direction-reversed, within 1 unit) against `font`.
pub(crate) fn assert_font_matches(font: &Font, data: &[u8]) {
    let fref = FontRef::new(data).expect("parse sfnt");
    let outlines = fref.outline_glyphs();
    let names = fref.glyph_names();
    let metrics = fref.glyph_metrics(Size::unscaled(), LocationRef::default());
    for (i, g) in font.glyphs.iter().enumerate() {
        let gid = GlyphId::new(i as u32);
        let name = names.get(gid).map(|n| n.to_string()).unwrap_or_default();
        assert_eq!(name, if i == 0 { ".notdef" } else { g.name.as_str() }, "name of glyph {i}");
        let adv = metrics.advance_width(gid).unwrap_or(-1.0);
        assert!((adv - f32::from(g.advance)).abs() < 0.01, "advance of {}: {adv} != {}", g.name, g.advance);

        let outline = outlines.get(gid).unwrap_or_else(|| panic!("no outline for {}", g.name));
        let mut pen = PathPen::default();
        outline.draw(DrawSettings::unhinted(Size::unscaled(), LocationRef::default()), &mut pen).expect("draw");
        let got = pen.0;

        let want_subs = subpaths(&g.outline);
        let got_subs = subpaths(&got);
        assert_eq!(want_subs.len(), got_subs.len(), "contour count of {}", g.name);
        // contours come back in the same order, reversed, same start point.
        for (w, r) in want_subs.iter().zip(&got_subs) {
            let (wa, ra) = (w.area(), r.area());
            // integer rounding moves the boundary by <= 0.5 units, so area may change by 0.5 * perimeter
            assert!((wa + ra).abs() <= 2.0 + 0.5 * w.perimeter(0.1), "{}: area {wa} vs {ra} (must be negated)", g.name);
            assert!(max_deviation(w, r) < 1.01, "{}: input deviates from output", g.name);
            assert!(max_deviation(r, w) < 1.01, "{}: output deviates from input", g.name);
            let (wb, rb) = (w.bounding_box(), r.bounding_box());
            for (x, y) in [(wb.x0, rb.x0), (wb.y0, rb.y0), (wb.x1, rb.x1), (wb.y1, rb.y1)] {
                assert!((x - y).abs() <= 1.01, "{}: bbox {wb:?} vs {rb:?}", g.name);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Test fonts
// ---------------------------------------------------------------------------

fn glyph(name: &str, cp: Option<char>, advance: u16, outline: BezPath) -> Glyph {
    Glyph {
        name: name.into(),
        codepoints: cp.into_iter().collect(),
        ligature: None,
        feature: None,
        alternate_of: None,
        outline,
        advance,
        kind: GlyphKind::Imported,
        source: None,
    }
}

/// TrueType-convention (clockwise, y-up) rectangle.
fn rect_cw(x0: f64, y0: f64, x1: f64, y1: f64) -> BezPath {
    let mut p = BezPath::new();
    p.move_to((x0, y0));
    p.line_to((x0, y1));
    p.line_to((x1, y1));
    p.line_to((x1, y0));
    p.close_path();
    p
}

/// Counter-clockwise rectangle (a hole in the TrueType convention).
fn rect_ccw(x0: f64, y0: f64, x1: f64, y1: f64) -> BezPath {
    let mut p = BezPath::new();
    p.move_to((x0, y0));
    p.line_to((x1, y0));
    p.line_to((x1, y1));
    p.line_to((x0, y1));
    p.close_path();
    p
}

/// Clockwise ellipse from four quadratic arcs (TrueType style, off-curve at the corners).
fn quad_ellipse(cx: f64, cy: f64, rx: f64, ry: f64, clockwise: bool) -> BezPath {
    let s = if clockwise { -1.0 } else { 1.0 };
    let mut p = BezPath::new();
    p.move_to((cx + rx, cy));
    p.quad_to((cx + rx, cy + s * ry), (cx, cy + s * ry));
    p.quad_to((cx - rx, cy + s * ry), (cx - rx, cy));
    p.quad_to((cx - rx, cy - s * ry), (cx, cy - s * ry));
    p.quad_to((cx + rx, cy - s * ry), (cx + rx, cy));
    p.close_path();
    p
}

/// Cubic ellipse with horizontal/vertical tangents (exercises hv/vh/vv/hh operators).
fn cubic_ellipse(cx: f64, cy: f64, rx: f64, ry: f64, clockwise: bool) -> BezPath {
    let k = 0.5522847498;
    let s = if clockwise { -1.0 } else { 1.0 };
    let mut p = BezPath::new();
    p.move_to((cx + rx, cy));
    p.curve_to((cx + rx, cy + s * k * ry), (cx + k * rx, cy + s * ry), (cx, cy + s * ry));
    p.curve_to((cx - k * rx, cy + s * ry), (cx - rx, cy + s * k * ry), (cx - rx, cy));
    p.curve_to((cx - rx, cy - s * k * ry), (cx - k * rx, cy - s * ry), (cx, cy - s * ry));
    p.curve_to((cx + k * rx, cy - s * ry), (cx + rx, cy - s * k * ry), (cx + rx, cy));
    p.close_path();
    p
}

pub(crate) fn test_font(upem: u16, scale: f64, many: usize) -> Font {
    let s = scale;
    let mut glyphs = Vec::new();
    // .notdef: box with a hole
    let mut notdef = rect_cw(50.0 * s, 0.0, 450.0 * s, 700.0 * s);
    notdef.extend(rect_ccw(100.0 * s, 50.0 * s, 400.0 * s, 650.0 * s));
    glyphs.push(glyph(".notdef", None, 500, notdef));

    // "A": diagonal triangle, fractional coordinates, no explicit close, with a hole.
    let mut a = BezPath::new();
    a.move_to((10.4 * s, 0.0));
    a.line_to((300.6 * s, 700.2 * s));
    a.line_to((590.5 * s, 0.0));
    a.line_to((470.0 * s, 0.0));
    a.line_to((300.0 * s, 420.0 * s));
    a.line_to((130.0 * s, 0.0));
    a.extend(rect_ccw(250.0 * s, 150.0 * s, 350.0 * s, 250.0 * s));
    glyphs.push(glyph("A", Some('A'), 640, a));

    glyphs.push(glyph("space", Some(' '), 250, BezPath::new()));

    let mut o = quad_ellipse(300.0 * s, 350.0 * s, 280.0 * s, 350.0 * s, true);
    o.extend(quad_ellipse(300.0 * s, 350.0 * s, 150.0 * s, 250.0 * s, false));
    glyphs.push(glyph("o", Some('o'), 600, o));

    let mut oc = cubic_ellipse(350.0 * s, 350.0 * s, 330.0 * s, 350.0 * s, true);
    oc.extend(cubic_ellipse(350.0 * s, 350.0 * s, 200.0 * s, 250.0 * s, false));
    glyphs.push(glyph("O", Some('O'), 700, oc));

    // Custom (non-standard) names, explicit non-closing path with a final lineto back to the start.
    let mut p = BezPath::new();
    p.move_to((0.0, 0.0));
    p.line_to((0.0, 500.0 * s));
    p.line_to((200.0 * s, 500.0 * s));
    p.curve_to((300.0 * s, 500.0 * s), (400.0 * s, 400.0 * s), (400.0 * s, 300.0 * s));
    p.line_to((400.0 * s, 0.0));
    p.line_to((0.0, 0.0));
    glyphs.push(glyph("uni0041.alt", None, 480, p));

    // Zig-zag with many points: exercises the 48 argument stack limit.
    let mut z = BezPath::new();
    z.move_to((0.0, 0.0));
    for i in 0..120 {
        let x = f64::from(i) * 3.0 + 3.0;
        z.line_to((x * s, if i % 2 == 0 { 20.0 * s } else { 5.0 * s }));
    }
    z.line_to((370.0 * s, -100.0 * s));
    z.line_to((0.0, -100.0 * s));
    z.close_path();
    glyphs.push(glyph("zigzag", None, 400, z));

    // Many smooth curves in a row (chains of curve operators).
    let mut w = BezPath::new();
    w.move_to((0.0, 0.0));
    for i in 0..30 {
        let x = f64::from(i) * 20.0;
        w.curve_to(((x + 5.0) * s, 30.0 * s), ((x + 15.0) * s, 30.0 * s), ((x + 20.0) * s, 0.0));
    }
    w.line_to((600.0 * s, -50.0 * s));
    w.line_to((0.0, -50.0 * s));
    w.close_path();
    glyphs.push(glyph("wave", None, 650, w));

    // Negative coordinates, large values needing the 3-byte number form.
    glyphs.push(glyph("neg", None, 1200, rect_cw(-300.0 * s, -200.0 * s, 1500.0 * s, 1400.0 * s)));

    for i in 0..many {
        let x = 20.0 + (i % 50) as f64 * 5.0;
        glyphs.push(glyph(
            &format!("sq{i:04}"),
            None,
            500 + (i % 7) as u16 * 3,
            rect_cw(x * s, 0.0, (x + 200.0) * s, 300.0 * s),
        ));
    }
    Font {
        kerning: Vec::new(),
        variation: None,
        names: FontNames { family: "Round Trip".into(), copyright: "(c) test".into(), ..FontNames::default() },
        style: StyleConfig::default(),
        metrics: FontMetrics {
            units_per_em: upem,
            ascent: 800,
            descent: -200,
            line_gap: 0,
            cap_height: 700,
            x_height: 500,
            underline_position: -100,
            underline_thickness: 50,
        },
        glyphs,
        timestamp: 0,
    }
}

#[test]
fn roundtrip_upem_1000() {
    check_roundtrip(&test_font(1000, 1.0, 0));
}

#[test]
fn roundtrip_upem_2048_uses_font_matrix() {
    check_roundtrip(&test_font(2048, 2.048, 0));
}

#[test]
fn roundtrip_with_many_glyphs_exercises_charset_and_index_sizes() {
    // 3000 glyphs => charset ranges / 3-byte INDEX offsets
    check_roundtrip(&test_font(1000, 1.0, 3000));
}

#[test]
fn outer_contours_are_counter_clockwise_in_output() {
    let font = test_font(1000, 1.0, 0);
    let cff = encode_cff(&font).unwrap();
    let data = minimal_otf(&font, &cff);
    let fref = FontRef::new(&data).unwrap();
    let outlines = fref.outline_glyphs();
    // glyph 4 = "O": outer first (CCW => positive area in y-up), inner second (CW => negative)
    let mut pen = PathPen::default();
    outlines
        .get(GlyphId::new(4))
        .unwrap()
        .draw(DrawSettings::unhinted(Size::unscaled(), LocationRef::default()), &mut pen)
        .unwrap();
    let subs = subpaths(&pen.0);
    assert!(subs[0].area() > 0.0 && subs[1].area() < 0.0);
}

#[test]
fn width_encoding_smaller_than_naive() {
    // Fonts whose glyphs share one width must not spend bytes on widths.
    let mut f = test_font(1000, 1.0, 40);
    for g in &mut f.glyphs {
        g.advance = 600;
    }
    let same = encode_cff(&f).unwrap().len();
    for (i, g) in f.glyphs.iter_mut().enumerate() {
        g.advance = 300 + (i as u16 * 37) % 700;
    }
    let varied = encode_cff(&f).unwrap().len();
    assert!(same < varied);
    check_roundtrip(&f);
}

#[test]
fn empty_font_is_an_error() {
    let mut f = test_font(1000, 1.0, 0);
    f.glyphs.clear();
    assert!(encode_cff(&f).is_err());
}
