//! SVG -> outline. Parses one SVG with `usvg` and flattens everything drawable
//! (shapes, groups, `use`, transforms, strokes) into a single [`BezPath`] in
//! absolute **SVG user units, y-down**, with the origin at the viewBox corner.
//!
//! Diagnostics emitted here (the caller attaches the file name):
//!
//! | code  | severity | meaning |
//! |-------|----------|---------|
//! | MF020 | error    | file unreadable or not a parsable SVG (only that file is lost) |
//! | MF021 | warning  | gradient / pattern fill replaced by a flat fill |
//! | MF022 | warning  | unsupported feature ignored (text, image, filter, clip-path, mask) |
//! | MF023 | info     | invisible content skipped (`display:none`, transparent, `fill="none"`) |

use std::path::Path;

use kurbo::{Affine, BezPath, Cap, Join, PathEl, Point, Rect, Shape, Stroke, StrokeOpts};
use myfonty_model::Diagnostic;
use usvg::tiny_skia_path::{self, PathSegment};

use crate::orient::{self, FillRule, OuterSign};

/// Files bigger than this are rejected (a glyph is a few KiB).
const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;
/// Coordinates are rounded to this step (user units) to remove `f32` noise.
const COORD_STEP: f64 = 1e-3;
/// Curve tolerance (user units) for stroke outlines.
const STROKE_TOLERANCE: f64 = 2e-3;

/// A parsed glyph drawing.
#[derive(Debug, Clone)]
pub struct ParsedSvg {
    /// viewBox size (user units); the "artboard".
    pub width: f64,
    pub height: f64,
    /// All filled area as non-zero-fill contours, y-down, viewBox origin at (0,0).
    /// Outer contours have a *positive* shoelace area (see `orient`).
    pub outline: BezPath,
    /// Exact bounding box of `outline` (`None` when nothing is drawn).
    pub ink: Option<Rect>,
}

/// Parse outcome: the drawing (unless the file was unusable) plus findings.
#[derive(Debug, Clone, Default)]
pub struct ParseOutput {
    pub svg: Option<ParsedSvg>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Read and parse a file. Diagnostics carry the file path.
pub fn parse_file(path: &Path) -> ParseOutput {
    let out = match std::fs::metadata(path) {
        Err(e) => error_output(format!("cannot read file: {e}")),
        Ok(m) if m.len() > MAX_FILE_BYTES => error_output(format!("file is too large ({} bytes)", m.len())),
        Ok(_) => match std::fs::read(path) {
            Ok(data) => parse_bytes(&data),
            Err(e) => error_output(format!("cannot read file: {e}")),
        },
    };
    ParseOutput { svg: out.svg, diagnostics: out.diagnostics.into_iter().map(|d| d.with_file(path)).collect() }
}

fn error_output(msg: String) -> ParseOutput {
    ParseOutput { svg: None, diagnostics: vec![Diagnostic::error("MF020", msg)] }
}

/// Parse SVG source bytes.
pub fn parse_bytes(data: &[u8]) -> ParseOutput {
    let opt = usvg::Options::default();
    let tree = match usvg::Tree::from_data(data, &opt, &usvg::Resolvers::default()) {
        Ok(t) => t,
        Err(e) => return error_output(format!("not a valid SVG: {e}")),
    };

    let mut notes = Notes::default();
    let doc = scan_xml(data, &mut notes);

    let size = tree.size();
    let (sw, sh) = (f64::from(size.width()), f64::from(size.height()));
    // `usvg` reports the rendered size (width/height attributes); glyph geometry is wanted in
    // viewBox user units, so undo any size/viewBox scaling.
    let (width, height) = match doc.view_box {
        Some((w, h)) => (w, h),
        None => (sw, sh),
    };
    let to_user = Affine::scale_non_uniform(width / sw, height / sh);

    let mut outline = BezPath::new();
    collect_group(tree.root(), to_user, &mut outline, &mut notes);
    let outline = orient::quantize(&outline, COORD_STEP);
    // Quantising can in theory create degenerate contours again; clean once more.
    let outline = orient::normalize(&outline, FillRule::NonZero, OuterSign::Positive).path;

    if !outline.is_finite() {
        return error_output("geometry contains non-finite coordinates".into());
    }
    let ink = if outline.elements().is_empty() { None } else { Some(outline.bounding_box()) };

    ParseOutput { svg: Some(ParsedSvg { width, height, outline, ink }), diagnostics: notes.into_diagnostics() }
}

/// Things worth telling the user about, counted while walking the document.
#[derive(Default)]
struct Notes {
    text: usize,
    images: usize,
    filters: usize,
    clips: usize,
    masks: usize,
    gradients: usize,
    patterns: usize,
    hidden: usize,
    transparent: usize,
    no_paint: usize,
}

impl Notes {
    fn into_diagnostics(self) -> Vec<Diagnostic> {
        let mut d = Vec::new();
        let mut warn22 = |count: usize, what: &str, advice: &str| {
            if count > 0 {
                d.push(Diagnostic::warning("MF022", format!("{count} {what} ignored; {advice}")));
            }
        };
        warn22(self.text, "<text> element(s)", "convert text to outlines in your editor");
        warn22(self.images, "raster/embedded <image> element(s)", "trace images to vector paths");
        warn22(self.filters, "filter(s)", "the unfiltered shape is used");
        warn22(self.clips, "clip-path(s)", "the unclipped shape is used; expand/merge the clip in your editor");
        warn22(self.masks, "mask(s)", "the unmasked shape is used");
        let flat = self.gradients + self.patterns;
        if flat > 0 {
            d.push(Diagnostic::warning(
                "MF021",
                format!("{flat} gradient/pattern fill(s) replaced by a flat fill (fonts are single colour)"),
            ));
        }
        let skipped = self.hidden + self.transparent + self.no_paint;
        if skipped > 0 {
            d.push(Diagnostic::info(
                "MF023",
                format!(
                    "skipped {skipped} invisible item(s) ({} hidden, {} fully transparent, {} without fill/stroke)",
                    self.hidden, self.transparent, self.no_paint
                ),
            ));
        }
        d
    }
}

#[derive(Default)]
struct XmlFacts {
    view_box: Option<(f64, f64)>,
}

/// Cheap XML pre-scan for facts `usvg` has already dropped: `<text>` elements (the `text`
/// feature is compiled out), `display:none` content and the viewBox size.
fn scan_xml(data: &[u8], notes: &mut Notes) -> XmlFacts {
    let mut facts = XmlFacts::default();
    let Ok(text) = std::str::from_utf8(data) else { return facts };
    let Ok(doc) = usvg::roxmltree::Document::parse(text) else { return facts };
    let root = doc.root_element();
    facts.view_box = root.attribute("viewBox").and_then(parse_view_box);
    for node in doc.descendants().filter(|n| n.is_element()) {
        let name = node.tag_name().name();
        // Text inside <defs>/<symbol> that is never `use`d is harmless, but flagging it is cheap
        // and safer than silently ignoring real text.
        if name == "text" {
            notes.text += 1;
        }
        let hidden_attr = node.attribute("display").is_some_and(|v| v.trim() == "none");
        let hidden_style = node.attribute("style").is_some_and(|s| {
            s.split(';').any(|decl| {
                let mut kv = decl.splitn(2, ':');
                matches!((kv.next(), kv.next()), (Some(k), Some(v)) if k.trim() == "display" && v.trim() == "none")
            })
        });
        if hidden_attr || hidden_style {
            notes.hidden += 1;
        }
    }
    facts
}

fn parse_view_box(s: &str) -> Option<(f64, f64)> {
    let nums: Vec<f64> = s
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|t| !t.is_empty())
        .filter_map(|t| t.parse().ok())
        .collect();
    match nums[..] {
        [_, _, w, h] if w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite() => Some((w, h)),
        _ => None,
    }
}

fn collect_group(group: &usvg::Group, to_user: Affine, out: &mut BezPath, notes: &mut Notes) {
    if group.opacity().get() <= 0.0 {
        notes.transparent += 1;
        return;
    }
    if group.clip_path().is_some() {
        notes.clips += 1;
    }
    if group.mask().is_some() {
        notes.masks += 1;
    }
    notes.filters += group.filters().len();
    for node in group.children() {
        match node {
            usvg::Node::Group(g) => collect_group(g, to_user, out, notes),
            usvg::Node::Path(p) => collect_path(p, to_user, out, notes),
            usvg::Node::Image(_) => notes.images += 1,
            // Only reachable if usvg is built with its `text` feature (it is not by default).
            usvg::Node::Text(_) => notes.text += 1,
        }
    }
}

fn collect_path(p: &usvg::Path, to_user: Affine, out: &mut BezPath, notes: &mut Notes) {
    if !p.is_visible() {
        notes.hidden += 1;
        return;
    }
    let local = to_bez(p.data());
    let abs = to_user * affine(p.abs_transform());
    let mut drew = false;

    if let Some(fill) = p.fill() {
        if fill.opacity().get() <= 0.0 {
            notes.transparent += 1;
        } else {
            match fill.paint() {
                usvg::Paint::Color(_) => {}
                usvg::Paint::LinearGradient(_) | usvg::Paint::RadialGradient(_) => notes.gradients += 1,
                usvg::Paint::Pattern(_) => notes.patterns += 1,
            }
            let rule = match fill.rule() {
                usvg::FillRule::NonZero => FillRule::NonZero,
                usvg::FillRule::EvenOdd => FillRule::EvenOdd,
            };
            let mut shape = local.clone();
            shape.apply_affine(abs);
            let shape = orient::quantize(&shape, COORD_STEP);
            out.extend(orient::normalize(&shape, rule, OuterSign::Positive).path.elements().iter().copied());
            drew = true;
        }
    }

    if let Some(stroke) = p.stroke() {
        if stroke.opacity().get() <= 0.0 {
            notes.transparent += 1;
        } else {
            if !matches!(stroke.paint(), usvg::Paint::Color(_)) {
                notes.gradients += 1;
            }
            // Stroke in local space (the transform may be non-uniform), then transform the outline.
            let scale = abs.determinant().abs().sqrt().max(1e-9);
            let style = stroke_style(stroke);
            let outline = kurbo::stroke(
                local.elements().iter().copied(),
                &style,
                &StrokeOpts::default(),
                STROKE_TOLERANCE / scale,
            );
            let mut shape = outline;
            shape.apply_affine(abs);
            let shape = orient::quantize(&shape, COORD_STEP);
            out.extend(
                orient::normalize(&shape, FillRule::NonZero, OuterSign::Positive).path.elements().iter().copied(),
            );
            drew = true;
        }
    }

    if !drew && p.fill().is_none() && p.stroke().is_none() {
        notes.no_paint += 1;
    }
}

fn stroke_style(s: &usvg::Stroke) -> Stroke {
    let cap = match s.linecap() {
        usvg::LineCap::Butt => Cap::Butt,
        usvg::LineCap::Round => Cap::Round,
        usvg::LineCap::Square => Cap::Square,
    };
    let join = match s.linejoin() {
        usvg::LineJoin::Miter | usvg::LineJoin::MiterClip => Join::Miter,
        usvg::LineJoin::Round => Join::Round,
        usvg::LineJoin::Bevel => Join::Bevel,
    };
    let mut style = Stroke::new(f64::from(s.width().get()))
        .with_caps(cap)
        .with_join(join)
        .with_miter_limit(f64::from(s.miterlimit().get()));
    if let Some(d) = s.dasharray() {
        let dashes: Vec<f64> = d.iter().map(|v| f64::from(*v)).collect();
        if !dashes.is_empty() {
            style = style.with_dashes(f64::from(s.dashoffset()), dashes);
        }
    }
    style
}

fn affine(t: usvg::Transform) -> Affine {
    Affine::new([f64::from(t.sx), f64::from(t.ky), f64::from(t.kx), f64::from(t.sy), f64::from(t.tx), f64::from(t.ty)])
}

fn to_bez(path: &tiny_skia_path::Path) -> BezPath {
    let pt = |p: tiny_skia_path::Point| Point::new(f64::from(p.x), f64::from(p.y));
    let els: Vec<PathEl> = path
        .segments()
        .map(|seg| match seg {
            PathSegment::MoveTo(p) => PathEl::MoveTo(pt(p)),
            PathSegment::LineTo(p) => PathEl::LineTo(pt(p)),
            PathSegment::QuadTo(a, b) => PathEl::QuadTo(pt(a), pt(b)),
            PathSegment::CubicTo(a, b, c) => PathEl::CurveTo(pt(a), pt(b), pt(c)),
            PathSegment::Close => PathEl::ClosePath,
        })
        .collect();
    BezPath::from_vec(els)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> ParsedSvg {
        let out = parse_bytes(s.as_bytes());
        out.svg.unwrap_or_else(|| panic!("parse failed: {:?}", out.diagnostics))
    }

    fn svg(vb: &str, body: &str) -> String {
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{vb}">{body}</svg>"#)
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.01
    }

    fn area_signs(p: &BezPath) -> Vec<f64> {
        let mut v = Vec::new();
        let mut cur: Vec<Point> = Vec::new();
        for el in p.elements() {
            match el {
                PathEl::MoveTo(p) => cur = vec![*p],
                PathEl::LineTo(p) => cur.push(*p),
                PathEl::ClosePath => v.push(orient::signed_area(&cur)),
                _ => {}
            }
        }
        v
    }

    #[test]
    fn rect_size_and_ink() {
        let s = parse(&svg("0 0 20 30", r#"<rect x="2" y="3" width="10" height="20"/>"#));
        assert_eq!((s.width, s.height), (20.0, 30.0));
        let ink = s.ink.expect("ink");
        assert!(close(ink.x0, 2.0) && close(ink.y0, 3.0) && close(ink.x1, 12.0) && close(ink.y1, 23.0));
        assert!(area_signs(&s.outline).iter().all(|a| *a > 0.0), "outer contours positive in svg space");
    }

    #[test]
    fn circle_and_transform_and_group() {
        let s =
            parse(&svg("0 0 100 100", r#"<g transform="translate(10 20) scale(2)"><circle cx="5" cy="5" r="5"/></g>"#));
        let ink = s.ink.unwrap();
        assert!(close(ink.x0, 10.0) && close(ink.x1, 30.0), "{ink:?}");
        assert!(close(ink.y0, 20.0) && close(ink.y1, 40.0), "{ink:?}");
    }

    #[test]
    fn use_is_expanded() {
        let s = parse(&svg(
            "0 0 40 10",
            r##"<defs><rect id="r" width="10" height="10"/></defs><use href="#r"/><use href="#r" x="25"/>"##,
        ));
        let ink = s.ink.unwrap();
        assert!(close(ink.x0, 0.0) && close(ink.x1, 35.0));
        assert_eq!(area_signs(&s.outline).len(), 2);
    }

    #[test]
    fn evenodd_donut_has_hole() {
        let s = parse(&svg("0 0 20 20", r#"<path fill-rule="evenodd" d="M0 0H20V20H0Z M5 5H15V15H5Z"/>"#));
        let a = area_signs(&s.outline);
        assert_eq!(a.len(), 2);
        assert!(close(a[0], 400.0) && close(a[1], -100.0), "{a:?}");
    }

    #[test]
    fn stroke_only_line_becomes_fill() {
        let s = parse(&svg(
            "0 0 20 20",
            r#"<path d="M2 10H18" fill="none" stroke="black" stroke-width="4" stroke-linecap="square"/>"#,
        ));
        let ink = s.ink.unwrap();
        // square caps extend by half the width on both ends
        assert!(close(ink.x0, 0.0) && close(ink.x1, 20.0), "{ink:?}");
        assert!(close(ink.y0, 8.0) && close(ink.y1, 12.0), "{ink:?}");
        assert!(area_signs(&s.outline).iter().all(|a| *a > 0.0));
    }

    #[test]
    fn round_cap_and_dash() {
        let s =
            parse(&svg("0 0 40 10", r#"<path d="M0 5H40" stroke="black" stroke-width="2" stroke-dasharray="10 10"/>"#));
        // 40 long, dashes 0-10, 20-30 (and 40-40 is empty): two separate contours
        assert_eq!(area_signs(&s.outline).len(), 2);
        let r =
            parse(&svg("0 0 20 10", r#"<path d="M5 5H15" stroke="black" stroke-width="4" stroke-linecap="round"/>"#));
        let ink = r.ink.unwrap();
        assert!(close(ink.x0, 3.0) && close(ink.x1, 17.0), "{ink:?}");
    }

    #[test]
    fn invisible_things_are_skipped_with_info() {
        let out = parse_bytes(
            svg(
                "0 0 20 20",
                r#"<rect width="5" height="5" display="none"/>
                   <rect width="5" height="5" fill="none"/>
                   <rect width="5" height="5" fill-opacity="0"/>
                   <rect x="10" width="5" height="5"/>"#,
            )
            .as_bytes(),
        );
        let s = out.svg.unwrap();
        assert!(close(s.ink.unwrap().x0, 10.0));
        let d = out.diagnostics.iter().find(|d| d.code == "MF023").expect("MF023");
        assert_eq!(d.severity, myfonty_model::Severity::Info);
    }

    #[test]
    fn gradient_is_flat_with_warning() {
        let out = parse_bytes(
            svg(
                "0 0 10 10",
                r##"<defs><linearGradient id="g"><stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/></linearGradient></defs>
                    <rect width="10" height="10" fill="url(#g)"/>"##,
            )
            .as_bytes(),
        );
        assert!(out.svg.unwrap().ink.is_some());
        assert!(out.diagnostics.iter().any(|d| d.code == "MF021"));
    }

    #[test]
    fn unsupported_features_warn() {
        let out = parse_bytes(
            svg(
                "0 0 10 10",
                r##"<text x="0" y="8">A</text>
                    <image href="data:image/png;base64,iVBORw0KGgo=" width="4" height="4"/>
                    <rect width="10" height="10"/>"##,
            )
            .as_bytes(),
        );
        assert!(out.svg.is_some());
        let n = out.diagnostics.iter().filter(|d| d.code == "MF022").count();
        assert!(n >= 1, "{:?}", out.diagnostics);
        assert!(out.diagnostics.iter().any(|d| d.code == "MF022" && d.message.contains("<text>")));
    }

    #[test]
    fn viewbox_units_win_over_size_attributes() {
        let s = parse(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100" viewBox="0 0 20 10"><rect width="20" height="10"/></svg>"#,
        );
        assert_eq!((s.width, s.height), (20.0, 10.0));
        let ink = s.ink.unwrap();
        assert!(close(ink.x1, 20.0) && close(ink.y1, 10.0), "{ink:?}");
    }

    #[test]
    fn broken_files_are_errors_not_panics() {
        for bad in
            ["", "not xml", "<svg", "<html></html>", "<svg xmlns='http://www.w3.org/2000/svg' width='0' height='0'/>"]
        {
            let out = parse_bytes(bad.as_bytes());
            assert!(out.svg.is_none(), "{bad:?}");
            assert_eq!(out.diagnostics[0].code, "MF020");
            assert_eq!(out.diagnostics[0].severity, myfonty_model::Severity::Error);
        }
        let out = parse_bytes(&[0xff, 0xfe, 0x00]);
        assert!(out.svg.is_none());
    }

    #[test]
    fn missing_file_is_an_error() {
        let out = parse_file(Path::new("/definitely/not/here.svg"));
        assert!(out.svg.is_none());
        assert_eq!(out.diagnostics[0].code, "MF020");
        assert!(out.diagnostics[0].file.is_some());
    }

    #[test]
    fn empty_svg_has_no_ink() {
        let s = parse(&svg("0 0 10 10", ""));
        assert!(s.ink.is_none());
        assert!(s.outline.elements().is_empty());
    }
}
