//! SVG -> outline. Parses one SVG with `usvg` and flattens everything drawable
//! (shapes, groups, `use`, transforms, strokes) into a single [`BezPath`] in
//! absolute **SVG user units, y-down**, with the origin at the viewBox corner.
//!
//! Diagnostics emitted here (the caller attaches the file name):
//!
//! | code  | severity | meaning |
//! |-------|----------|---------|
//! | MF020 | warning  | file unreadable or not a parsable SVG (only that file is lost) |
//! | MF021 | warning  | gradient / pattern fill replaced by a flat fill |
//! | MF022 | warning  | unsupported feature ignored (text, image, filter, clip-path, mask) |
//! | MF023 | info     | invisible content skipped (`display:none`, transparent, `fill="none"`) |
//! | MF025 | warning  | file larger than `input.limits.max_file_bytes` (only that file is lost) |
//! | MF027 | warning  | too complex: too many segments / contours / elements, too deep, or a dash explosion |
//! | MF028 | warning  | non-finite or absurdly large coordinate or viewBox (`input.limits.max_coordinate`) |
//! | MF029 | warning  | contours of one path cross each other (even-odd, or opposite winding under non-zero); may render differently |
//!
//! SVG files are untrusted, so every stage is bounded by [`Limits`]. Billion-laughs style
//! `<use>` / reference fan-out is rejected by a linear-time pre-scan of the XML tree *before*
//! `usvg` expands it (`usvg` itself only limits nesting depth, not the expanded size).

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::Path;

use kurbo::{Affine, BezPath, Cap, Join, ParamCurveArclen, PathEl, Point, Rect, Shape, Stroke, StrokeOpts};
use myfonty_model::{Diagnostic, Limits};
use usvg::tiny_skia_path::{self, PathSegment};

use crate::orient::{self, FillRule, OuterSign};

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

/// Read and parse a file with the default [`Limits`]. Diagnostics carry the file path.
pub fn parse_file(path: &Path) -> ParseOutput {
    parse_file_with(path, &Limits::default())
}

/// Read and parse a file. The size limit is enforced while reading, so a file that grows or is
/// not really a regular file cannot make us read more than `max_file_bytes + 1` bytes.
pub fn parse_file_with(path: &Path, limits: &Limits) -> ParseOutput {
    let out = match read_limited(path, limits.max_file_bytes) {
        Ok(data) => parse_bytes_with(&data, limits),
        Err(out) => out,
    };
    ParseOutput { svg: out.svg, diagnostics: out.diagnostics.into_iter().map(|d| d.with_file(path)).collect() }
}

fn too_large(len: u64, max: u64) -> ParseOutput {
    skip_output(
        "MF025",
        format!("file is too large ({len} bytes; the limit `input.limits.max_file_bytes` is {max}); file skipped"),
    )
}

fn read_limited(path: &Path, max: u64) -> Result<Vec<u8>, ParseOutput> {
    let io_err = |e: std::io::Error| skip_output("MF020", format!("cannot read file: {e}"));
    let file = std::fs::File::open(path).map_err(io_err)?;
    let len = file.metadata().map_err(io_err)?.len();
    if len > max {
        return Err(too_large(len, max));
    }
    let mut data = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
    file.take(max.saturating_add(1)).read_to_end(&mut data).map_err(io_err)?;
    if data.len() as u64 > max {
        return Err(too_large(data.len() as u64, max));
    }
    Ok(data)
}

fn skip_output(code: &'static str, msg: String) -> ParseOutput {
    ParseOutput { svg: None, diagnostics: vec![Diagnostic::warning(code, msg)] }
}

/// Parse SVG source bytes with the default [`Limits`].
pub fn parse_bytes(data: &[u8]) -> ParseOutput {
    parse_bytes_with(data, &Limits::default())
}

/// Parse SVG source bytes.
pub fn parse_bytes_with(data: &[u8], limits: &Limits) -> ParseOutput {
    if data.len() as u64 > limits.max_file_bytes {
        return too_large(data.len() as u64, limits.max_file_bytes);
    }
    if data.starts_with(&[0x1f, 0x8b]) {
        return skip_output("MF020", "not a valid SVG: compressed (.svgz) files are not supported".into());
    }
    let text = match std::str::from_utf8(data) {
        Ok(t) => t,
        Err(_) => return skip_output("MF020", "not a valid SVG: not valid UTF-8 text".into()),
    };
    // Entity expansion and node counts are bounded by roxmltree itself; `usvg` historically
    // allows a DTD (old Illustrator exports declare namespace entities), so we do too.
    let xml_opt = usvg::roxmltree::ParsingOptions {
        allow_dtd: true,
        nodes_limit: u32::try_from(limits.max_elements.saturating_mul(8)).unwrap_or(u32::MAX),
        ..Default::default()
    };
    let xml = match usvg::roxmltree::Document::parse_with_options(text, xml_opt) {
        Ok(x) => x,
        Err(e) => return skip_output("MF020", format!("not a valid SVG: {e}")),
    };
    if let Some(d) = precheck(&xml, limits) {
        return ParseOutput { svg: None, diagnostics: vec![d] };
    }

    let opt = usvg::Options { max_depth: limits.max_depth, ..usvg::Options::default() };
    let tree = match usvg::Tree::from_xmltree(&xml, &opt, &usvg::Resolvers::default()) {
        Ok(t) => t,
        Err(
            usvg::Error::ElementsLimitReached | usvg::Error::ParsingFailed(usvg::roxmltree::Error::NodesLimitReached),
        ) => {
            return skip_output(
                "MF027",
                "too many elements or nested too deeply (`input.limits.max_elements` / `max_depth`)".into(),
            );
        }
        Err(e) => return skip_output("MF020", format!("not a valid SVG: {e}")),
    };

    let mut notes = Notes::default();
    let doc = scan_xml(&xml, &mut notes);
    drop(xml);

    let size = tree.size();
    let (sw, sh) = (f64::from(size.width()), f64::from(size.height()));
    if !coord_ok(sw, limits.max_coordinate) || !coord_ok(sh, limits.max_coordinate) {
        return skip_output("MF028", format!("the image size {sw} x {sh} is outside the supported range"));
    }
    // `usvg` maps the viewBox onto the rendered size (`width`/`height`) with the exact fit
    // transform of `preserveAspectRatio` (uniform scale plus alignment, or a stretch for `none`).
    // Glyph geometry is wanted in viewBox user units with the viewBox corner as origin, so undo
    // that fit transform exactly and then move the viewBox origin to (0, 0).
    let (width, height, to_user) = match doc.view_box {
        Some(vb) => {
            let fit = vb.fit_transform(sw, sh);
            (vb.w, vb.h, Affine::translate((-vb.x, -vb.y)) * fit.inverse())
        }
        None => (sw, sh, Affine::IDENTITY),
    };

    let mut outline = BezPath::new();
    let mut guard = Guard::new(limits);
    collect_group(tree.root(), to_user, &mut outline, &mut notes, &mut guard);
    if let Some(d) = guard.violation {
        return ParseOutput { svg: None, diagnostics: vec![d] };
    }
    let outline = orient::quantize(&outline, COORD_STEP);
    // Quantising can in theory create degenerate contours again; clean once more.
    let outline = orient::normalize(&outline, FillRule::NonZero, OuterSign::Positive).path;

    if !outline.is_finite() || !coords_ok(&outline, limits.max_coordinate) {
        return skip_output("MF028", "geometry contains non-finite or out-of-range coordinates".into());
    }
    let ink = if outline.elements().is_empty() { None } else { Some(outline.bounding_box()) };

    ParseOutput { svg: Some(ParsedSvg { width, height, outline, ink }), diagnostics: notes.into_diagnostics() }
}

fn coord_ok(v: f64, max: f64) -> bool {
    v.is_finite() && v.abs() <= max
}

fn coords_ok(path: &BezPath, max: f64) -> bool {
    path.elements().iter().all(|el| match el {
        PathEl::MoveTo(a) | PathEl::LineTo(a) => coord_ok(a.x, max) && coord_ok(a.y, max),
        PathEl::QuadTo(a, b) => [a, b].iter().all(|p| coord_ok(p.x, max) && coord_ok(p.y, max)),
        PathEl::CurveTo(a, b, c) => [a, b, c].iter().all(|p| coord_ok(p.x, max) && coord_ok(p.y, max)),
        PathEl::ClosePath => true,
    })
}

/// Running budget while walking the converted tree. The first violation wins and stops the walk.
struct Guard<'a> {
    limits: &'a Limits,
    points: usize,
    contours: usize,
    violation: Option<Diagnostic>,
}

impl<'a> Guard<'a> {
    fn new(limits: &'a Limits) -> Self {
        Self { limits, points: 0, contours: 0, violation: None }
    }

    fn fail(&mut self, code: &'static str, msg: String) {
        if self.violation.is_none() {
            self.violation = Some(Diagnostic::warning(code, msg));
        }
    }

    fn add_points(&mut self, n: usize, what: &str) {
        self.points = self.points.saturating_add(n);
        if self.points > self.limits.max_points {
            let max = self.limits.max_points;
            self.fail("MF027", format!("too many path segments ({what}; `input.limits.max_points` is {max})"));
        }
    }

    fn add_contours(&mut self, path: &BezPath) {
        let n = path.elements().iter().filter(|e| matches!(e, PathEl::MoveTo(_))).count();
        self.contours = self.contours.saturating_add(n);
        if self.contours > self.limits.max_contours {
            let max = self.limits.max_contours;
            self.fail("MF027", format!("too many contours (`input.limits.max_contours` is {max})"));
        }
    }

    fn check_coords(&mut self, path: &BezPath) {
        if !coords_ok(path, self.limits.max_coordinate) {
            let max = self.limits.max_coordinate;
            self.fail("MF028", format!("coordinate is not finite or exceeds `input.limits.max_coordinate` ({max})"));
        }
    }
}

/// Linear-time structural checks on the XML tree before `usvg` expands anything: viewBox sanity,
/// element nesting and the size of the document after `<use>` / `url(#id)` references are
/// expanded (billion-laughs style fan-out).
fn precheck(xml: &usvg::roxmltree::Document, limits: &Limits) -> Option<Diagnostic> {
    let root = xml.root_element();
    if let Some(vb) = root.attribute("viewBox") {
        let nums: Vec<f64> = vb
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|t| !t.is_empty())
            .filter_map(|t| t.parse().ok())
            .collect();
        if nums.iter().any(|v| !coord_ok(*v, limits.max_coordinate)) {
            return Some(Diagnostic::warning(
                "MF028",
                format!("viewBox `{vb}` is not finite or exceeds `input.limits.max_coordinate`"),
            ));
        }
    }
    // Plain nesting depth (iterative: the tree may be arbitrarily deep).
    let mut stack = vec![(root, 1u32)];
    while let Some((n, depth)) = stack.pop() {
        if depth > limits.max_depth {
            return Some(Diagnostic::warning(
                "MF027",
                format!("elements are nested more than {} levels deep (`input.limits.max_depth`)", limits.max_depth),
            ));
        }
        stack.extend(n.children().filter(|c| c.is_element()).map(|c| (c, depth + 1)));
    }
    let mut ex =
        Expander { limits, ids: HashMap::new(), style_links: Vec::new(), memo: HashMap::new(), active: HashSet::new() };
    for n in xml.descendants().filter(|n| n.is_element()) {
        if let Some(id) = n.attribute("id") {
            ex.ids.entry(id).or_insert(n);
        }
    }
    // `<style>` rules can set `fill:url(#id)` etc. on any element through selectors we do not
    // evaluate, so every `url(#id)` mentioned in a stylesheet counts as a link of every element.
    let mut style_links = Vec::new();
    for n in xml.descendants().filter(|n| n.is_element() && n.tag_name().name() == "style") {
        for t in n.descendants().filter(|t| t.is_text()).filter_map(|t| t.text()) {
            ex.url_targets(t, &mut style_links);
        }
    }
    let mut seen = HashSet::new();
    style_links.retain(|n| seen.insert(n.id()));
    ex.style_links = style_links;
    match ex.size(root, 1) {
        Ok(_) => None,
        Err(Overflow::Depth) => Some(Diagnostic::warning(
            "MF027",
            format!("references are nested more than {} levels deep (`input.limits.max_depth`)", limits.max_depth),
        )),
        Err(Overflow::Elements) => Some(Diagnostic::warning(
            "MF027",
            format!(
                "the document expands to more than {} elements once `<use>` and other references are resolved (`input.limits.max_elements`); this looks like a reference bomb",
                limits.max_elements
            ),
        )),
    }
}

enum Overflow {
    Depth,
    Elements,
}

/// Computes the expanded element count of each node (children plus the targets of `href` and
/// `url(#id)` references) with memoisation, so a DAG of exponential fan-out costs linear time.
struct Expander<'a, 'input> {
    limits: &'a Limits,
    ids: HashMap<&'a str, usvg::roxmltree::Node<'a, 'input>>,
    /// Elements referenced from `<style>` text; treated as linked from every element.
    style_links: Vec<usvg::roxmltree::Node<'a, 'input>>,
    memo: HashMap<usvg::roxmltree::NodeId, usize>,
    active: HashSet<usvg::roxmltree::NodeId>,
}

impl<'a, 'input> Expander<'a, 'input> {
    fn size(&mut self, node: usvg::roxmltree::Node<'a, 'input>, depth: u32) -> Result<usize, Overflow> {
        if depth > self.limits.max_depth {
            return Err(Overflow::Depth);
        }
        if let Some(n) = self.memo.get(&node.id()) {
            return Ok(*n);
        }
        if !self.active.insert(node.id()) {
            return Ok(0); // reference cycle: `usvg` drops these
        }
        let mut total = 1usize;
        for child in node.children().filter(|c| c.is_element()) {
            total = total.saturating_add(self.size(child, depth + 1)?);
            if total > self.limits.max_elements {
                return Err(Overflow::Elements);
            }
        }
        for target in self.links(node) {
            // Charge at least one element per link, even for cycle targets (which report 0), so
            // the work this checker does stays proportional to `max_elements`.
            total = total.saturating_add(self.size(target, depth + 1)?.max(1));
            if total > self.limits.max_elements {
                return Err(Overflow::Elements);
            }
        }
        self.active.remove(&node.id());
        self.memo.insert(node.id(), total);
        Ok(total)
    }

    /// Elements this node pulls in: `href="#id"`, every `url(#id)` in its attributes and every
    /// `url(#id)` mentioned in a `<style>` element.
    fn links(&self, node: usvg::roxmltree::Node<'a, 'input>) -> Vec<usvg::roxmltree::Node<'a, 'input>> {
        let mut out = self.style_links.clone();
        for a in node.attributes() {
            let v = a.value();
            if a.name() == "href"
                && let Some(t) = v.trim().strip_prefix('#').and_then(|id| self.ids.get(id))
            {
                out.push(*t);
            }
            self.url_targets(v, &mut out);
        }
        out
    }

    /// Pushes the element behind every `url(#id)` found in `text`.
    fn url_targets(&self, text: &str, out: &mut Vec<usvg::roxmltree::Node<'a, 'input>>) {
        let mut rest = text;
        while let Some(i) = rest.find("url(") {
            rest = &rest[i + 4..];
            let end = rest.find(')').unwrap_or(rest.len());
            let id = rest[..end].trim().trim_matches(['\'', '"']).trim();
            if let Some(t) = id.strip_prefix('#').and_then(|id| self.ids.get(id)) {
                out.push(*t);
            }
        }
    }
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
    /// Paths whose contours cross each other under even-odd / with opposite winding under non-zero.
    overlap_evenodd: usize,
    overlap_nonzero: usize,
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
        if self.overlap_evenodd > 0 {
            d.push(Diagnostic::warning(
                "MF029",
                format!(
                    "overlapping contours under even-odd fill may render differently in the font ({} path(s)); \
                     the overlap is filled in the font. Merge the shapes (path union) in your editor",
                    self.overlap_evenodd
                ),
            ));
        }
        if self.overlap_nonzero > 0 {
            d.push(Diagnostic::warning(
                "MF029",
                format!(
                    "overlapping contours with opposite winding under non-zero fill may render differently in the font \
                     ({} path(s)); merge the shapes (path union) in your editor",
                    self.overlap_nonzero
                ),
            ));
        }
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
    view_box: Option<ViewBox>,
}

/// The root `viewBox` and `preserveAspectRatio`, as `usvg` interprets them.
#[derive(Debug, Clone, Copy)]
struct ViewBox {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    /// Alignment as the fraction of the free space before the content (`None` = `preserveAspectRatio="none"`).
    align: Option<(f64, f64)>,
    slice: bool,
}

impl ViewBox {
    /// The transform from viewBox user units to the `width` x `height` viewport (mirrors
    /// `usvg::ViewBox::to_transform`, which is not public).
    fn fit_transform(&self, width: f64, height: f64) -> Affine {
        let (sx, sy) = (width / self.w, height / self.h);
        let (sx, sy) = match self.align {
            None => (sx, sy),
            Some(_) => {
                let s = if self.slice { sx.max(sy) } else { sx.min(sy) };
                (s, s)
            }
        };
        let (fx, fy) = self.align.unwrap_or((0.0, 0.0));
        let tx = -self.x * sx + (width - self.w * sx) * fx;
        let ty = -self.y * sy + (height - self.h * sy) * fy;
        Affine::new([sx, 0.0, 0.0, sy, tx, ty])
    }
}

/// `preserveAspectRatio`: `[defer] <align> [meet|slice]`. Invalid values mean the default
/// (`xMidYMid meet`), as in `usvg`.
fn parse_aspect(s: Option<&str>) -> (Option<(f64, f64)>, bool) {
    const DEFAULT: (Option<(f64, f64)>, bool) = (Some((0.5, 0.5)), false);
    let Some(s) = s else { return DEFAULT };
    let mut tokens = s.split_whitespace().peekable();
    if tokens.peek() == Some(&"defer") {
        tokens.next();
    }
    let frac = |c: &str| match c {
        "Min" => Some(0.0),
        "Mid" => Some(0.5),
        "Max" => Some(1.0),
        _ => None,
    };
    let align = match tokens.next() {
        Some("none") => None,
        Some(a) if a.is_ascii() && a.len() == 8 && a.starts_with('x') && &a[4..5] == "Y" => {
            match (frac(&a[1..4]), frac(&a[5..8])) {
                (Some(x), Some(y)) => Some((x, y)),
                _ => return DEFAULT,
            }
        }
        _ => return DEFAULT,
    };
    match (tokens.next(), tokens.next()) {
        (None, None) | (Some("meet"), None) => (align, false),
        (Some("slice"), None) => (align, true),
        _ => DEFAULT,
    }
}

/// Cheap XML pre-scan for facts `usvg` has already dropped: `<text>` elements (the `text`
/// feature is compiled out), `display:none` content and the viewBox size.
fn scan_xml(doc: &usvg::roxmltree::Document, notes: &mut Notes) -> XmlFacts {
    let mut facts = XmlFacts::default();
    let root = doc.root_element();
    facts.view_box = root.attribute("viewBox").and_then(|vb| {
        let (x, y, w, h) = parse_view_box(vb)?;
        let (align, slice) = parse_aspect(root.attribute("preserveAspectRatio"));
        Some(ViewBox { x, y, w, h, align, slice })
    });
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

fn parse_view_box(s: &str) -> Option<(f64, f64, f64, f64)> {
    let nums: Vec<f64> = s
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|t| !t.is_empty())
        .filter_map(|t| t.parse().ok())
        .collect();
    match nums[..] {
        [x, y, w, h] if [x, y, w, h].iter().all(|v| v.is_finite()) && w > 0.0 && h > 0.0 => Some((x, y, w, h)),
        _ => None,
    }
}

fn collect_group(group: &usvg::Group, to_user: Affine, out: &mut BezPath, notes: &mut Notes, guard: &mut Guard<'_>) {
    if guard.violation.is_some() {
        return;
    }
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
            usvg::Node::Group(g) => collect_group(g, to_user, out, notes, guard),
            usvg::Node::Path(p) => collect_path(p, to_user, out, notes, guard),
            usvg::Node::Image(_) => notes.images += 1,
            // Only reachable if usvg is built with its `text` feature (it is not by default).
            usvg::Node::Text(_) => notes.text += 1,
        }
        if guard.violation.is_some() {
            return;
        }
    }
}

/// Add already-normalised contours to `out`, updating the budget.
fn push_contours(out: &mut BezPath, shape: &BezPath, guard: &mut Guard<'_>) {
    guard.add_contours(shape);
    guard.add_points(shape.elements().len(), "after normalisation");
    if guard.violation.is_none() {
        out.extend(shape.elements().iter().copied());
    }
}

/// Estimated number of dash segments `kurbo` would emit for `path` (it has no limit of its own).
fn dash_estimate(path: &BezPath, dashes: &[f64]) -> f64 {
    let period: f64 = dashes.iter().sum();
    if !(period.is_finite() && period > 0.0) {
        return 0.0;
    }
    let length: f64 = path.segments().map(|s| s.arclen(0.5)).sum();
    length / period * dashes.len() as f64
}

fn collect_path(p: &usvg::Path, to_user: Affine, out: &mut BezPath, notes: &mut Notes, guard: &mut Guard<'_>) {
    if !p.is_visible() {
        notes.hidden += 1;
        return;
    }
    let local = to_bez(p.data());
    guard.add_points(local.elements().len(), "in one path");
    guard.check_coords(&local);
    if guard.violation.is_some() {
        return;
    }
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
            guard.check_coords(&shape);
            if guard.violation.is_some() {
                return;
            }
            let shape = orient::quantize(&shape, COORD_STEP);
            let normalized = orient::normalize(&shape, rule, OuterSign::Positive);
            if normalized.crossing {
                match rule {
                    FillRule::EvenOdd => notes.overlap_evenodd += 1,
                    FillRule::NonZero => notes.overlap_nonzero += 1,
                }
            }
            push_contours(out, &normalized.path, guard);
            drew = true;
        }
    }

    if guard.violation.is_none()
        && let Some(stroke) = p.stroke()
    {
        if stroke.opacity().get() <= 0.0 {
            notes.transparent += 1;
        } else {
            if !matches!(stroke.paint(), usvg::Paint::Color(_)) {
                notes.gradients += 1;
            }
            drew |= collect_stroke(stroke, &local, abs, out, guard);
        }
    }

    if !drew && p.fill().is_none() && p.stroke().is_none() {
        notes.no_paint += 1;
    }
}

/// Stroke in local space (the transform may be non-uniform), then transform the outline.
fn collect_stroke(
    stroke: &usvg::Stroke,
    local: &BezPath,
    abs: Affine,
    out: &mut BezPath,
    guard: &mut Guard<'_>,
) -> bool {
    let scale = abs.determinant().abs().sqrt().max(1e-9);
    let style = stroke_style(stroke);
    if !style.dash_pattern.is_empty() {
        let estimate = dash_estimate(local, &style.dash_pattern);
        if !estimate.is_finite() || estimate > guard.limits.max_points as f64 {
            guard.fail(
                "MF027",
                format!(
                    "the dash pattern would create about {estimate:.0} segments (`input.limits.max_points` is {})",
                    guard.limits.max_points
                ),
            );
            return false;
        }
    }
    let outline =
        kurbo::stroke(local.elements().iter().copied(), &style, &StrokeOpts::default(), STROKE_TOLERANCE / scale);
    guard.add_points(outline.elements().len(), "after stroking");
    let mut shape = outline;
    shape.apply_affine(abs);
    guard.check_coords(&shape);
    if guard.violation.is_some() {
        return false;
    }
    let shape = orient::quantize(&shape, COORD_STEP);
    push_contours(out, &orient::normalize(&shape, FillRule::NonZero, OuterSign::Positive).path, guard);
    true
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

    fn mf029(out: &ParseOutput) -> Vec<&Diagnostic> {
        out.diagnostics.iter().filter(|d| d.code == "MF029").collect()
    }

    #[test]
    fn partially_overlapping_evenodd_contours_warn() {
        let out =
            parse_bytes(svg("0 0 20 20", r#"<path fill-rule="evenodd" d="M0 0H10V10H0Z M5 5H15V15H5Z"/>"#).as_bytes());
        let w = mf029(&out);
        assert_eq!(w.len(), 1, "{:?}", out.diagnostics);
        assert_eq!(w[0].severity, myfonty_model::Severity::Warning);
        assert!(w[0].message.contains("overlapping contours under even-odd fill may render differently"));
        // behaviour is unchanged: the glyph is still produced
        assert!(out.svg.unwrap().ink.is_some());
    }

    #[test]
    fn clean_shapes_do_not_warn_about_overlaps() {
        for body in [
            // donut (nested, no crossing)
            r#"<path fill-rule="evenodd" d="M0 0H20V20H0Z M5 5H15V15H5Z"/>"#,
            // disjoint and edge-touching contours
            r#"<path fill-rule="evenodd" d="M0 0H5V5H0Z M10 10H15V15H10Z M5 0H8V5H5Z"/>"#,
            // same-winding overlap under non-zero is a plain union
            r#"<path d="M0 0H10V10H0Z M5 5H15V15H5Z"/>"#,
            // circles with a concentric hole
            r#"<path fill-rule="evenodd" d="M10 0A10 10 0 1 1 10 20A10 10 0 1 1 10 0Z M10 5A5 5 0 1 0 10 15A5 5 0 1 0 10 5Z"/>"#,
            // two separate paths overlapping is a union, not a crossing within one path
            r#"<path fill-rule="evenodd" d="M0 0H10V10H0Z"/><path fill-rule="evenodd" d="M5 5H15V15H5Z"/>"#,
        ] {
            let out = parse_bytes(svg("0 0 20 20", body).as_bytes());
            assert!(out.svg.is_some() && mf029(&out).is_empty(), "{body}: {:?}", out.diagnostics);
        }
    }

    #[test]
    fn opposite_winding_overlap_under_nonzero_warns() {
        let out = parse_bytes(svg("0 0 20 20", r#"<path d="M0 0H10V10H0Z M5 5V15H15V5Z"/>"#).as_bytes());
        let w = mf029(&out);
        assert_eq!(w.len(), 1, "{:?}", out.diagnostics);
        assert!(w[0].message.contains("opposite winding"), "{}", w[0].message);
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

    /// Parse `<svg {attrs}><rect x=.. y=.. w=.. h=../></svg>` and return (width, height, ink).
    fn ink_of(attrs: &str, rect: (f64, f64, f64, f64)) -> (f64, f64, Rect) {
        let (x, y, w, h) = rect;
        let s = parse(&format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" {attrs}><rect x="{x}" y="{y}" width="{w}" height="{h}"/></svg>"#
        ));
        (s.width, s.height, s.ink.expect("ink"))
    }

    fn assert_rect(ink: Rect, x0: f64, y0: f64, x1: f64, y1: f64) {
        assert!(
            close(ink.x0, x0) && close(ink.y0, y0) && close(ink.x1, x1) && close(ink.y1, y1),
            "{ink:?} != ({x0}, {y0}, {x1}, {y1})"
        );
    }

    #[test]
    fn aspect_mismatch_between_size_and_viewbox_is_not_distorted() {
        // 100x50 viewport, square 20x20 viewBox: uniform fit + centring in the viewport must be
        // undone, so a full-viewBox square stays a 20x20 square at the origin.
        for attrs in [
            r#"width="100" height="50" viewBox="0 0 20 20""#,
            r#"width="50" height="100" viewBox="0 0 20 20""#,
            r#"width="100" height="50" viewBox="0 0 20 20" preserveAspectRatio="xMinYMin meet""#,
            r#"width="100" height="50" viewBox="0 0 20 20" preserveAspectRatio="xMaxYMax""#,
            r#"width="100" height="50" viewBox="0 0 20 20" preserveAspectRatio="defer xMidYMid slice""#,
            r#"width="100" height="50" viewBox="0 0 20 20" preserveAspectRatio="none""#,
            r#"width="100" height="50" viewBox="0 0 20 20" preserveAspectRatio="bogus""#,
        ] {
            let (w, h, ink) = ink_of(attrs, (0.0, 0.0, 20.0, 20.0));
            assert_eq!((w, h), (20.0, 20.0), "{attrs}");
            assert_rect(ink, 0.0, 0.0, 20.0, 20.0);
            let (_, _, part) = ink_of(attrs, (5.0, 2.0, 10.0, 6.0));
            assert_rect(part, 5.0, 2.0, 15.0, 8.0);
        }
    }

    #[test]
    fn square_and_matching_aspect_viewboxes_are_unchanged() {
        let (w, h, ink) = ink_of(r#"viewBox="0 0 20 20""#, (4.0, 6.0, 8.0, 10.0));
        assert_eq!((w, h), (20.0, 20.0));
        assert_rect(ink, 4.0, 6.0, 12.0, 16.0);
        let (w, h, ink) = ink_of(r#"width="400" height="200" viewBox="0 0 40 20""#, (4.0, 6.0, 8.0, 10.0));
        assert_eq!((w, h), (40.0, 20.0));
        assert_rect(ink, 4.0, 6.0, 12.0, 16.0);
    }

    #[test]
    fn viewbox_origin_is_moved_to_zero() {
        // viewBox with an offset origin and a mismatched viewport
        let (w, h, ink) = ink_of(r#"width="90" height="30" viewBox="10 20 30 30""#, (10.0, 20.0, 30.0, 30.0));
        assert_eq!((w, h), (30.0, 30.0));
        assert_rect(ink, 0.0, 0.0, 30.0, 30.0);
        let (_, _, ink) = ink_of(r#"viewBox="-5 -5 10 10""#, (-5.0, -5.0, 5.0, 5.0));
        assert_rect(ink, 0.0, 0.0, 5.0, 5.0);
    }

    #[test]
    fn preserve_aspect_ratio_none_stretches_back_exactly() {
        let (w, h, ink) =
            ink_of(r#"width="100" height="50" viewBox="0 0 20 20" preserveAspectRatio="none""#, (0.0, 0.0, 10.0, 20.0));
        assert_eq!((w, h), (20.0, 20.0));
        assert_rect(ink, 0.0, 0.0, 10.0, 20.0);
    }

    #[test]
    fn width_and_height_units_do_not_change_viewbox_coordinates() {
        for attrs in [
            r#"width="1em" height="1em" viewBox="0 0 20 10""#,
            r#"width="50%" height="50%" viewBox="0 0 20 10""#,
            r#"width="2in" height="1in" viewBox="0 0 20 10""#,
            r#"width="10mm" viewBox="0 0 20 10""#,
            r#"height="7pt" viewBox="0 0 20 10""#,
            r#"viewBox="0 0 20 10""#,
            r#"width="100%" height="30" viewBox="0 0 20 10""#,
        ] {
            let (w, h, ink) = ink_of(attrs, (2.0, 1.0, 10.0, 5.0));
            assert_eq!((w, h), (20.0, 10.0), "{attrs}");
            assert_rect(ink, 2.0, 1.0, 12.0, 6.0);
        }
    }

    #[test]
    fn without_viewbox_size_attributes_define_the_coordinates() {
        let (w, h, ink) = ink_of(r#"width="40" height="20""#, (4.0, 2.0, 8.0, 6.0));
        assert_eq!((w, h), (40.0, 20.0));
        assert_rect(ink, 4.0, 2.0, 12.0, 8.0);
    }

    #[test]
    fn aspect_parser() {
        assert_eq!(parse_aspect(None), (Some((0.5, 0.5)), false));
        assert_eq!(parse_aspect(Some("none")), (None, false));
        assert_eq!(parse_aspect(Some("xMinYMax slice")), (Some((0.0, 1.0)), true));
        assert_eq!(parse_aspect(Some("defer xMaxYMin meet")), (Some((1.0, 0.0)), false));
        assert_eq!(parse_aspect(Some("xMidYMid junk")), (Some((0.5, 0.5)), false));
        assert_eq!(parse_aspect(Some("é\u{e9}éééé")), (Some((0.5, 0.5)), false));
    }

    #[test]
    fn broken_files_are_errors_not_panics() {
        for bad in
            ["", "not xml", "<svg", "<html></html>", "<svg xmlns='http://www.w3.org/2000/svg' width='0' height='0'/>"]
        {
            let out = parse_bytes(bad.as_bytes());
            assert!(out.svg.is_none(), "{bad:?}");
            assert_eq!(out.diagnostics[0].code, "MF020");
            assert_eq!(out.diagnostics[0].severity, myfonty_model::Severity::Warning);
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

    // ---- resource limits (untrusted input) -------------------------------------------------

    fn rejected(out: &ParseOutput, code: &str) {
        assert!(out.svg.is_none(), "expected rejection with {code}, got a glyph");
        assert_eq!(out.diagnostics.len(), 1, "{:?}", out.diagnostics);
        let d = &out.diagnostics[0];
        assert_eq!(d.code, code, "{d:?}");
        assert_eq!(d.severity, myfonty_model::Severity::Warning);
    }

    fn tight(f: impl FnOnce(&mut Limits)) -> Limits {
        let mut l = Limits::default();
        f(&mut l);
        l
    }

    #[test]
    fn oversized_file_is_rejected_before_parsing() {
        let dir = std::env::temp_dir().join(format!("myfonty-svg-limit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("big.svg");
        std::fs::write(&f, svg("0 0 10 10", &format!("<!-- {} --><rect width='1' height='1'/>", "x".repeat(2000))))
            .unwrap();
        let out = parse_file_with(&f, &tight(|l| l.max_file_bytes = 1000));
        rejected(&out, "MF025");
        assert_eq!(out.diagnostics[0].file.as_deref(), Some(f.as_path()));
        // the same file passes with the default limit
        assert!(parse_file_with(&f, &Limits::default()).svg.is_some());
        // `parse_bytes_with` enforces the same limit for in-memory callers
        rejected(&parse_bytes_with(&std::fs::read(&f).unwrap(), &tight(|l| l.max_file_bytes = 1000)), "MF025");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn bad_viewbox_and_coordinates_are_rejected() {
        for vb in ["0 0 1e30 1e30", "0 0 inf 10", "0 0 NaN 10", "1e12 0 10 10", "0 0 1e8 10"] {
            rejected(&parse_bytes(svg(vb, r#"<rect width="1" height="1"/>"#).as_bytes()), "MF028");
        }
        for body in [
            r#"<path d="M0 0 L1e9 5 L5 5 Z"/>"#,
            r#"<path d="M0 0 L1e39 5 L5 5 Z"/>"#,
            r#"<rect width="1e9" height="5"/>"#,
            r#"<g transform="scale(1e9)"><rect width="5" height="5"/></g>"#,
        ] {
            let out = parse_bytes(svg("0 0 10 10", body).as_bytes());
            // `usvg` may already drop the path (f32 overflow); then nothing is drawn. Never a glyph with ink.
            match &out.svg {
                None => {
                    assert!(out.diagnostics.iter().any(|d| d.severity == myfonty_model::Severity::Warning), "{body}")
                }
                Some(g) => assert!(g.ink.is_none(), "{body}"),
            }
        }
        rejected(&parse_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="1e30" height="1e30"/>"#), "MF028");
    }

    #[test]
    fn too_many_points_or_contours_are_rejected() {
        let mut d = String::from("M0 0");
        for i in 0..2000 {
            d.push_str(&format!(" L{} {}", i % 10, (i * 7) % 10));
        }
        let doc = svg("0 0 10 10", &format!(r#"<path d="{d} Z"/>"#));
        rejected(&parse_bytes_with(doc.as_bytes(), &tight(|l| l.max_points = 1000)), "MF027");
        assert!(parse_bytes_with(doc.as_bytes(), &tight(|l| l.max_points = 5000)).svg.is_some());

        let squares: String = (0..50).map(|i| format!("M{i} 0h0.5v0.5h-0.5z")).collect();
        let doc = svg("0 0 60 10", &format!(r#"<path d="{squares}"/>"#));
        rejected(&parse_bytes_with(doc.as_bytes(), &tight(|l| l.max_contours = 10)), "MF027");
        assert!(parse_bytes_with(doc.as_bytes(), &tight(|l| l.max_contours = 100)).svg.is_some());
    }

    #[test]
    fn dash_explosion_is_rejected_quickly() {
        let started = std::time::Instant::now();
        let doc = svg(
            "0 0 1000000 10",
            r#"<path d="M0 5H1000000" stroke="black" stroke-width="1" stroke-dasharray="0.01 0.01"/>"#,
        );
        rejected(&parse_bytes(doc.as_bytes()), "MF027");
        assert!(started.elapsed().as_secs() < 5, "dash explosion check was slow: {:?}", started.elapsed());
        // an ordinary dash pattern is still fine
        let ok = svg("0 0 100 10", r#"<path d="M0 5H100" stroke="black" stroke-width="1" stroke-dasharray="2 2"/>"#);
        assert!(parse_bytes(ok.as_bytes()).svg.is_some());
    }

    /// Billion-laughs for `<use>`: 2^60 expanded elements from ~60 small groups.
    fn use_bomb(levels: usize) -> String {
        let mut defs = String::from(r#"<g id="l0"><rect width="1" height="1"/></g>"#);
        for i in 1..=levels {
            defs.push_str(&format!(r##"<g id="l{i}"><use href="#l{}"/><use href="#l{}"/></g>"##, i - 1, i - 1));
        }
        svg("0 0 10 10", &format!(r##"<defs>{defs}</defs><use href="#l{levels}"/>"##))
    }

    #[test]
    fn use_bomb_fails_fast() {
        let started = std::time::Instant::now();
        rejected(&parse_bytes(use_bomb(60).as_bytes()), "MF027");
        rejected(&parse_bytes(use_bomb(20).as_bytes()), "MF027"); // 2^20 > 200k elements
        assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
        // a modest amount of reuse is fine
        assert!(parse_bytes(use_bomb(4).as_bytes()).svg.is_some());
    }

    #[test]
    fn reference_bomb_through_fill_urls_fails_fast() {
        let mut defs = String::from(r#"<linearGradient id="p0"><stop offset="0"/></linearGradient>"#);
        for i in 1..=40 {
            defs.push_str(&format!(
                r##"<pattern id="p{i}" width="1" height="1"><rect width="1" height="1" fill="url(#p{})"/><rect width="1" height="1" stroke="url('#p{}')"/></pattern>"##,
                i - 1,
                i - 1
            ));
        }
        let doc = svg("0 0 10 10", &format!(r##"<defs>{defs}</defs><rect width="5" height="5" fill="url(#p40)"/>"##));
        let started = std::time::Instant::now();
        rejected(&parse_bytes(doc.as_bytes()), "MF027");
        assert!(started.elapsed().as_secs() < 5);
    }

    #[test]
    fn reference_cycles_do_not_hang() {
        let doc = svg(
            "0 0 10 10",
            r##"<g id="a"><use href="#b"/></g><g id="b"><use href="#a"/></g><use href="#a"/><rect width="1" height="1"/>"##,
        );
        // `usvg` rejects the cycle by its nesting limit; the point is that this ends quickly.
        let started = std::time::Instant::now();
        let out = parse_bytes(doc.as_bytes());
        assert!(started.elapsed().as_secs() < 5);
        assert!(out.svg.is_some() || out.diagnostics.iter().any(|d| d.severity == myfonty_model::Severity::Warning));
    }

    #[test]
    fn entity_billion_laughs_fails_fast() {
        let mut dtd = String::from(r#"<!ENTITY a0 "lol">"#);
        for i in 1..=9 {
            let prev = format!("&a{};", i - 1);
            dtd.push_str(&format!(r#"<!ENTITY a{i} "{}">"#, prev.repeat(10)));
        }
        let doc = format!(
            r#"<?xml version="1.0"?><!DOCTYPE svg [{dtd}]><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><desc>&a9;</desc><rect width="1" height="1"/></svg>"#
        );
        let started = std::time::Instant::now();
        let out = parse_bytes(doc.as_bytes());
        assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
        // Either rejected by the XML parser or harmless; it must never expand to gigabytes.
        if out.svg.is_none() {
            assert_eq!(out.diagnostics[0].severity, myfonty_model::Severity::Warning);
        }
    }

    /// Run on a thread with a deliberately small stack (rayon workers are not much bigger).
    fn on_small_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
        std::thread::Builder::new().stack_size(1024 * 1024).spawn(f).unwrap().join().expect("stack overflow or panic")
    }

    #[test]
    fn deeply_nested_groups_fail_fast_without_overflowing_the_stack() {
        for depth in [200usize, 5_000, 200_000] {
            let doc = svg(
                "0 0 10 10",
                &format!("{}<rect width='1' height='1'/>{}", "<g>".repeat(depth), "</g>".repeat(depth)),
            );
            let out = on_small_stack(move || parse_bytes(doc.as_bytes()));
            rejected(&out, "MF027");
        }
        // a sane nesting depth still works on the same small stack
        let doc = svg("0 0 10 10", &format!("{}<rect width='1' height='1'/>{}", "<g>".repeat(100), "</g>".repeat(100)));
        assert!(on_small_stack(move || parse_bytes(doc.as_bytes())).svg.is_some());
    }

    #[test]
    fn many_flat_elements_are_bounded() {
        let doc = svg("0 0 10 10", &"<g/>".repeat(250_000));
        rejected(&parse_bytes(doc.as_bytes()), "MF027");
    }

    #[test]
    fn contours_at_the_default_limit_stay_fast() {
        // `max_contours` separate squares: the hole classification is quadratic in the contour count.
        let n = Limits::default().max_contours;
        let squares: String = (0..n).map(|i| format!("M{} {}h0.5v0.5h-0.5z", i % 100, i / 100)).collect();
        let doc = svg("0 0 100 100", &format!(r#"<path d="{squares}"/>"#));
        let started = std::time::Instant::now();
        let out = parse_bytes(doc.as_bytes());
        assert!(out.svg.is_some(), "{:?}", out.diagnostics);
        assert!(started.elapsed().as_secs() < 60, "{:?}", started.elapsed());
    }

    #[test]
    fn empty_svg_has_no_ink() {
        let s = parse(&svg("0 0 10 10", ""));
        assert!(s.ink.is_none());
        assert!(s.outline.elements().is_empty());
    }

    #[test]
    fn reference_bomb_hidden_in_a_style_element_is_rejected() {
        // Each pattern fills with the next one via a CSS class, which the attribute scan cannot see.
        let mut css = String::new();
        let mut defs = String::new();
        for i in 0..40 {
            css.push_str(&format!(".c{i}{{fill:url(#p{});}}", i + 1));
            defs.push_str(&format!(
                r##"<pattern id="p{i}" width="1" height="1"><rect class="c{i}" width="1" height="1"/><rect class="c{i}" width="1" height="1"/></pattern>"##
            ));
        }
        let doc = svg(
            "0 0 10 10",
            &format!(r##"<style>{css}</style><defs>{defs}</defs><rect width="5" height="5" fill="url(#p0)"/>"##),
        );
        let started = std::time::Instant::now();
        let out = parse_bytes_with(doc.as_bytes(), &Limits::default());
        assert!(started.elapsed().as_secs() < 5, "bomb must fail fast");
        assert!(out.svg.is_none());
        assert!(out.diagnostics.iter().any(|d| d.code == "MF027"), "{:?}", out.diagnostics);
    }

    #[test]
    fn many_style_references_over_many_elements_fail_fast() {
        // 3000 distinct url(#id) in a stylesheet x 3000 elements would be 9M link visits if the
        // checker did not charge per link.
        let css: String = (0..3000).map(|i| format!(".a{{fill:url(#g{i});}}")).collect();
        let defs: String = (0..3000).map(|i| format!(r##"<linearGradient id="g{i}"/>"##)).collect();
        let body: String = (0..3000).map(|_| r#"<rect class="a" width="1" height="1"/>"#).collect();
        let doc = svg("0 0 10 10", &format!("<style>{css}</style><defs>{defs}</defs>{body}"));
        let limits = Limits { max_elements: 50_000, ..Limits::default() };
        let started = std::time::Instant::now();
        let out = parse_bytes_with(doc.as_bytes(), &limits);
        assert!(started.elapsed().as_secs() < 5, "took {:?}", started.elapsed());
        assert!(out.diagnostics.iter().any(|d| d.code == "MF027"), "{:?}", out.diagnostics);
    }
}
