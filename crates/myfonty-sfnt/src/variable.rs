//! Variable TrueType writer (`glyf` + `gvar`, one `wght` axis). See docs/VARIABLE.md.
//!
//! The default master is written exactly like a static font (same tables, same glyph records);
//! the other masters become `gvar` deltas, `HVAR` advance deltas and, for kerning, `VariationIndex`
//! device tables in `GPOS` backed by a `GDEF` `ItemVariationStore`.
//!
//! ## Compatible quadratic conversion
//!
//! `cubic -> quadratic` conversion is data dependent, so converting every master on its own would
//! give different point counts. Instead each cubic segment gets one quad count `n` for *all*
//! masters (the largest any master needs to stay within the tolerance, at most [`MAX_QUADS`]),
//! is split at `t = k/n`, and every piece becomes one quadratic (control point at the intersection
//! of the end tangents, or the least-squares point when they do not meet). On-curve points are
//! never dropped as "implied", and contour clean-up (closing point, degenerate contours) is
//! decided from the default master once, so every master ends up with exactly the same point
//! structure, which is what `gvar` needs.

use kurbo::{BezPath, CubicBez, ParamCurve, PathEl, Point, Vec2};
use myfonty_model::{Error, Font, Result, Variation, italic_style_name};
use read_fonts::tables::glyf::CurvePoint;
use write_fonts::{
    dump_table,
    tables::{
        avar::{Avar, AxisValueMap, SegmentMaps},
        fvar::{AxisInstanceArrays, Fvar, InstanceRecord, VariationAxisRecord},
        gasp::{Gasp, GaspRange, GaspRangeBehavior},
        gdef::Gdef,
        glyf::{Bbox, Contour, SimpleGlyph},
        gvar::{GlyphDelta, GlyphDeltas, GlyphVariations, Gvar, Tent, iup::iup_delta_optimize},
        hvar::Hvar,
        loca::{Loca, LocaFormat},
        maxp::Maxp,
        mvar::{Mvar, ValueRecord},
        stat::{AxisRecord, AxisValue, AxisValueTableFlags, Stat},
        variations::{RegionAxisCoordinates, VariationRegion, ivs_builder::VariationStoreBuilder},
    },
    types::{F2Dot14, Fixed, GlyphId, MajorMinor, NameId, Tag},
};

use crate::common::{
    Extras, Flavor, GlyphBounds, Table, assemble, common_tables_extra, resolve_names_as, sanitize_ps_name,
    set_loca_format,
};
use crate::gpos::{VarVal, build_var_gpos, normalize_var};
use crate::truetype::{PREP, Pt, clamp_u16, has_overlap, round_pt};
use crate::varmodel::{AxisRange, VariationModel, f2dot14};

/// Most quadratics one cubic segment may become.
pub(crate) const MAX_QUADS: usize = 8;

/// First name ID after the reserved range; the weight axis gets it, instances follow.
const FIRST_CUSTOM_NAME_ID: u16 = 256;

fn build_err(msg: impl Into<String>) -> Error {
    Error::Build(msg.into())
}

// ---------------------------------------------------------------------------------------------
// Compatible cubic -> quadratic conversion
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Line,
    Quad,
    Cubic,
}

/// One path segment: `p` = `[end]`, `[ctrl, end]` or `[c1, c2, end]`.
#[derive(Debug, Clone, Copy)]
struct Seg {
    kind: Kind,
    p: [Point; 3],
}

impl Seg {
    fn end(&self) -> Point {
        match self.kind {
            Kind::Line => self.p[0],
            Kind::Quad => self.p[1],
            Kind::Cubic => self.p[2],
        }
    }
}

#[derive(Debug, Clone)]
struct Sub {
    start: Point,
    segs: Vec<Seg>,
}

fn parse(path: &BezPath) -> Vec<Sub> {
    let mut subs: Vec<Sub> = Vec::new();
    let mut cur: Option<Sub> = None;
    let (mut start, mut last) = (Point::ZERO, Point::ZERO);
    let flush = |subs: &mut Vec<Sub>, cur: &mut Option<Sub>| {
        if let Some(s) = cur.take()
            && !s.segs.is_empty()
        {
            subs.push(s);
        }
    };
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                flush(&mut subs, &mut cur);
                cur = Some(Sub { start: p, segs: Vec::new() });
                start = p;
                last = p;
            }
            PathEl::ClosePath => {
                flush(&mut subs, &mut cur);
                last = start;
            }
            PathEl::LineTo(p) => {
                cur.get_or_insert_with(|| Sub { start: last, segs: Vec::new() })
                    .segs
                    .push(Seg { kind: Kind::Line, p: [p, p, p] });
                last = p;
            }
            PathEl::QuadTo(c, p) => {
                cur.get_or_insert_with(|| Sub { start: last, segs: Vec::new() })
                    .segs
                    .push(Seg { kind: Kind::Quad, p: [c, p, p] });
                last = p;
            }
            PathEl::CurveTo(c1, c2, p) => {
                cur.get_or_insert_with(|| Sub { start: last, segs: Vec::new() })
                    .segs
                    .push(Seg { kind: Kind::Cubic, p: [c1, c2, p] });
                last = p;
            }
        }
    }
    flush(&mut subs, &mut cur);
    subs
}

/// Control point of the single quadratic standing in for a cubic piece: the intersection of the
/// end tangents when they meet in front of both ends, else the point whose elevated cubic is
/// closest in the least-squares sense (`(3(c1+c2) - (p0+p3)) / 4`).
fn quad_control(c: &CubicBez) -> Point {
    let (d1, d2) = (c.p1 - c.p0, c.p2 - c.p3);
    let cross = d1.cross(d2);
    let chord = c.p3 - c.p0;
    if cross.abs() > 1e-9 * d1.hypot() * d2.hypot() && d1.hypot() > 1e-9 && d2.hypot() > 1e-9 {
        let s = chord.cross(d2) / cross;
        let u = chord.cross(d1) / cross;
        if s > 0.0 && u > 0.0 && s < 6.0 && u < 6.0 {
            return c.p0 + d1 * s;
        }
    }
    Point::new((3.0 * (c.p1.x + c.p2.x) - (c.p0.x + c.p3.x)) / 4.0, (3.0 * (c.p1.y + c.p2.y) - (c.p0.y + c.p3.y)) / 4.0)
}

fn dist_to_polyline(p: Point, poly: &[Point]) -> f64 {
    let mut best = f64::MAX;
    for w in poly.windows(2) {
        let (a, b) = (w[0], w[1]);
        let ab = b - a;
        let len2 = ab.hypot2();
        let t = if len2 > 0.0 { ((p - a).dot(ab) / len2).clamp(0.0, 1.0) } else { 0.0 };
        best = best.min((p - (a + ab * t)).hypot());
    }
    best
}

/// True when the quadratic with control point `q` stays within `tol` of the cubic piece `c`
/// (two-sided distance between the curves, not between equal parameters).
fn piece_within(c: &CubicBez, q: Point, tol: f64) -> bool {
    // Equal-parameter bound first: |d(t)| <= 3t(1-t) * max(|e1|, |e2|) <= 0.75 * max(|e1|, |e2|), where
    // e1/e2 are the offsets between the cubic's handles and the quadratic's elevated handles.
    let e1 = (c.p0 + (q - c.p0) * (2.0 / 3.0)) - c.p1;
    let e2 = (c.p3 + (q - c.p3) * (2.0 / 3.0)) - c.p2;
    if 0.75 * e1.hypot().max(e2.hypot()) <= tol {
        return true;
    }
    const N: usize = 16;
    let quad = kurbo::QuadBez::new(c.p0, q, c.p3);
    let cs: Vec<Point> = (0..=N).map(|i| c.eval(i as f64 / N as f64)).collect();
    let qs: Vec<Point> = (0..=N).map(|i| quad.eval(i as f64 / N as f64)).collect();
    cs.iter().all(|p| dist_to_polyline(*p, &qs) <= tol) && qs.iter().all(|p| dist_to_polyline(*p, &cs) <= tol)
}

/// Pieces of `c` split at uniform `t` into `n`.
fn pieces(c: CubicBez, n: usize) -> impl Iterator<Item = CubicBez> {
    (0..n).map(move |k| if n == 1 { c } else { c.subsegment(k as f64 / n as f64..(k + 1) as f64 / n as f64) })
}

/// Fewest uniform pieces (1..=[`MAX_QUADS`]) that each fit a single quadratic within `tol`.
fn quads_needed(c: CubicBez, tol: f64) -> usize {
    (1..=MAX_QUADS).find(|&n| pieces(c, n).all(|p| piece_within(&p, quad_control(&p), tol))).unwrap_or(MAX_QUADS)
}

fn same_structure(a: &[Sub], b: &[Sub]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| x.segs.len() == y.segs.len() && x.segs.iter().zip(&y.segs).all(|(s, t)| s.kind == t.kind))
}

/// One master's contours with every cubic split into `ns[contour][segment]` quadratics.
fn emit(subs: &[Sub], ns: &[Vec<usize>], glyph: &str) -> Result<Vec<Vec<Pt>>> {
    let mut out = Vec::with_capacity(subs.len());
    for (sub, n_of) in subs.iter().zip(ns) {
        let mut pts: Vec<Pt> = Vec::new();
        let mut push = |p: Point, on: bool| -> Result<()> {
            let (x, y) = round_pt(p, glyph)?;
            pts.push(Pt { x, y, on });
            Ok(())
        };
        push(sub.start, true)?;
        let mut cur = sub.start;
        for (seg, &n) in sub.segs.iter().zip(n_of) {
            match seg.kind {
                Kind::Line => push(seg.p[0], true)?,
                Kind::Quad => {
                    push(seg.p[0], false)?;
                    push(seg.p[1], true)?;
                }
                Kind::Cubic => {
                    let cubic = CubicBez::new(cur, seg.p[0], seg.p[1], seg.p[2]);
                    for (k, piece) in pieces(cubic, n).enumerate() {
                        push(quad_control(&piece), false)?;
                        push(if k + 1 == n { seg.p[2] } else { piece.p3 }, true)?;
                    }
                }
            }
            cur = seg.end();
        }
        out.push(pts);
    }
    Ok(out)
}

/// Convert one glyph's outline in every master (index 0 = default) to quadratic contours that all
/// have the same number of points with the same on/off pattern. Returns `[master][contour]`.
pub(crate) fn convert_compatible(
    paths: &[&BezPath],
    master_names: &[&str],
    tol: f64,
    glyph: &str,
) -> Result<Vec<Vec<Vec<Pt>>>> {
    let parsed: Vec<Vec<Sub>> = paths.iter().map(|p| parse(p)).collect();
    for (i, other) in parsed.iter().enumerate().skip(1) {
        if !same_structure(&parsed[0], other) {
            return Err(build_err(format!(
                "glyph `{glyph}`: master `{}` does not have the same contours and segments as the default master",
                master_names[i]
            )));
        }
    }
    // One quad count per cubic segment: the most any master needs.
    let ns: Vec<Vec<usize>> = parsed[0]
        .iter()
        .enumerate()
        .map(|(ci, sub)| {
            sub.segs
                .iter()
                .enumerate()
                .map(|(si, seg)| {
                    if seg.kind != Kind::Cubic {
                        return 1;
                    }
                    parsed
                        .iter()
                        .map(|subs| {
                            let s = &subs[ci];
                            let p0 = if si == 0 { s.start } else { s.segs[si - 1].end() };
                            let sg = &s.segs[si];
                            quads_needed(CubicBez::new(p0, sg.p[0], sg.p[1], sg.p[2]), tol)
                        })
                        .max()
                        .unwrap_or(1)
                })
                .collect()
        })
        .collect();
    let mut all: Vec<Vec<Vec<Pt>>> = Vec::with_capacity(parsed.len());
    for subs in &parsed {
        all.push(emit(subs, &ns, glyph)?);
    }

    // Contour clean-up, decided from the default master and applied to every master.
    let n_contours = all[0].len();
    let mut keep = vec![true; n_contours];
    for c in 0..n_contours {
        let d = &all[0][c];
        let mut trim = 0usize;
        while d.len() - trim > 1 {
            let (f, l) = (d[0], d[d.len() - 1 - trim]);
            if f.on && l.on && f.x == l.x && f.y == l.y {
                trim += 1;
            } else {
                break;
            }
        }
        for m in all.iter_mut() {
            let new_len = m[c].len() - trim;
            m[c].truncate(new_len);
        }
        let d = &all[0][c];
        let (x0, x1) = d.iter().fold((i32::MAX, i32::MIN), |(a, b), p| (a.min(p.x), b.max(p.x)));
        let (y0, y1) = d.iter().fold((i32::MAX, i32::MIN), |(a, b), p| (a.min(p.y), b.max(p.y)));
        keep[c] = d.len() >= 3 && x0 != x1 && y0 != y1;
    }
    for m in all.iter_mut() {
        let mut i = 0;
        m.retain(|_| {
            i += 1;
            keep[i - 1]
        });
    }
    Ok(all)
}

// ---------------------------------------------------------------------------------------------
// Build
// ---------------------------------------------------------------------------------------------

/// Axis, master locations and the variation model, validated.
struct Setup {
    range: AxisRange,
    model: VariationModel,
}

fn setup(font: &Font, var: &Variation) -> Result<Setup> {
    let [axis] = var.axes.as_slice() else {
        return Err(build_err(format!(
            "variable fonts need exactly one axis, the font has {}; only `wght` is supported",
            var.axes.len()
        )));
    };
    if axis.tag != "wght" {
        return Err(build_err(format!("unsupported variation axis `{}`; only `wght` is supported", axis.tag)));
    }
    if var.masters.is_empty() {
        return Err(build_err("a variable font needs at least one master besides the default"));
    }
    let def = axis.default as f64;
    let mut lo = def;
    let mut hi = def;
    for m in &var.masters {
        let l = m.location as f64;
        if !l.is_finite() {
            return Err(build_err(format!("master `{}` has a non-finite weight", m.name)));
        }
        if l < axis.min as f64 || l > axis.max as f64 {
            return Err(build_err(format!(
                "master `{}` (weight {l}) lies outside the `wght` axis range {}..={}",
                m.name, axis.min, axis.max
            )));
        }
        if m.glyphs.len() != font.glyphs.len() {
            return Err(build_err(format!(
                "master `{}` has {} glyphs, the default master has {}",
                m.name,
                m.glyphs.len(),
                font.glyphs.len()
            )));
        }
        lo = lo.min(l);
        hi = hi.max(l);
    }
    // The axis covers exactly what the masters span: a tuple that ends short of the axis maximum
    // would fall back to the default beyond it.
    let range = AxisRange { min: lo, default: def, max: hi };
    let locs: Vec<f64> = var.masters.iter().map(|m| range.normalize(m.location as f64)).collect();
    let model =
        VariationModel::new(&locs).map_err(|e| build_err(format!("{e}; masters must have distinct weights")))?;
    Ok(Setup { range, model })
}

/// A glyph converted for every master.
struct Converted {
    /// Default master contours.
    contours: Vec<Vec<Pt>>,
    /// Per master (variation order) flattened points, same count as the default's.
    masters: Vec<Vec<(i32, i32)>>,
}

fn flatten_points(contours: &[Vec<Pt>]) -> Vec<(i32, i32)> {
    contours.iter().flatten().map(|p| (p.x, p.y)).collect()
}

fn simple_glyph(contours: &[Vec<Pt>]) -> (SimpleGlyph, GlyphBounds) {
    let mut simple = SimpleGlyph {
        bbox: Bbox::default(),
        contours: contours
            .iter()
            .map(|c| Contour::from(c.iter().map(|p| CurvePoint::new(p.x as i16, p.y as i16, p.on)).collect::<Vec<_>>()))
            .collect(),
        instructions: Vec::new(),
        overlaps: has_overlap(contours),
    };
    simple.recompute_bounding_box();
    let b = simple.bbox;
    (simple, GlyphBounds { x_min: b.x_min, y_min: b.y_min, x_max: b.x_max, y_max: b.y_max })
}

fn gdelta(v: i32, what: &str, glyph: &str) -> Result<i16> {
    i16::try_from(v).map_err(|_| build_err(format!("glyph `{glyph}`: {what} delta {v} does not fit 16 bits")))
}

/// Tuple variations of one glyph: one tuple per master that moves anything.
fn glyph_variations(
    gid: usize,
    name: &str,
    conv: &Converted,
    advances: (u16, Vec<u16>),
    setup: &Setup,
    optimize: bool,
) -> Result<GlyphVariations> {
    let default = flatten_points(&conv.contours);
    let n = default.len();
    let total = n + 4;
    let (adv_d, advs) = advances;
    // x block then y block; phantom points last: (0,0), (advance,0), top, bottom.
    let diffs: Vec<Vec<i32>> = conv
        .masters
        .iter()
        .zip(&advs)
        .map(|(m, adv)| {
            let mut v = vec![0i32; 2 * total];
            for (k, (p, d)) in m.iter().zip(&default).enumerate() {
                v[k] = p.0 - d.0;
                v[total + k] = p.1 - d.1;
            }
            v[n + 1] = *adv as i32 - adv_d as i32;
            v
        })
        .collect();
    let deltas = setup.model.deltas(&diffs);

    let mut ends = Vec::new();
    let mut at = 0usize;
    for c in &conv.contours {
        at += c.len();
        ends.push(at - 1);
    }
    let mut coords: Vec<Point> = default.iter().map(|p| Point::new(p.0 as f64, p.1 as f64)).collect();
    coords.extend([Point::ZERO, Point::new(adv_d as f64, 0.0), Point::ZERO, Point::ZERO]);

    let mut tuples = Vec::new();
    for (m, d) in deltas.iter().enumerate() {
        if d.iter().all(|v| *v == 0) {
            continue;
        }
        let mut gd: Vec<GlyphDelta> = Vec::with_capacity(total);
        for k in 0..total {
            gd.push(GlyphDelta::required(gdelta(d[k], "x", name)?, gdelta(d[total + k], "y", name)?));
        }
        if optimize && n > 0 {
            let v: Vec<Vec2> = (0..total).map(|k| Vec2::new(d[k] as f64, d[total + k] as f64)).collect();
            if let Ok(opt) = iup_delta_optimize(v, coords.clone(), 0.0, &ends) {
                gd = opt;
            }
        }
        let r = setup.model.regions[m];
        let tent = Tent::new(f2dot14(r.peak), Some((f2dot14(r.start), f2dot14(r.end))));
        tuples.push(GlyphDeltas::new(vec![tent], gd));
    }
    Ok(GlyphVariations::new(GlyphId::new(gid as u32), tuples))
}

fn variation_region(setup: &Setup, m: usize) -> VariationRegion {
    let r = setup.model.regions[m];
    VariationRegion::new(vec![RegionAxisCoordinates::new(f2dot14(r.start), f2dot14(r.peak), f2dot14(r.end))])
}

/// `avar`: the segment map that puts a user weight at its calibrated design weight
/// (`WeightTuning::weight_map`). `None` when the map is the identity.
fn avar_table(var: &Variation, setup: &Setup) -> Result<Option<Vec<u8>>> {
    let r = &setup.range;
    let kept = var.tuning.avar_points(r.min as f32, r.default as f32, r.max as f32);
    if kept.is_empty() {
        return Ok(None);
    }
    let maps = kept.into_iter().map(|(f, t)| AxisValueMap::new(F2Dot14::from_bits(f), F2Dot14::from_bits(t))).collect();
    let avar = Avar::new(vec![SegmentMaps::new(maps)]);
    dump_table(&avar).map(Some).map_err(|e| build_err(format!("avar: {e}")))
}

/// `MVAR`: underline position / thickness and strikeout size follow the weight
/// (`WeightTuning::line_scale`); heights, ascent, descent and line gap are constant by design.
fn mvar_table(font: &Font, var: &Variation, setup: &Setup) -> Result<Option<Vec<u8>>> {
    let m = &font.metrics;
    if m.underline_thickness <= 0 || var.tuning.line_scale.is_empty() {
        return Ok(None);
    }
    let default_loc = var.axes[0].default;
    let (mut dpos, mut dthick) = (Vec::new(), Vec::new());
    for master in &var.masters {
        let (p, t) = var.tuning.underline_at(master.location, default_loc, m.underline_position, m.underline_thickness);
        dpos.push(vec![i32::from(p) - i32::from(m.underline_position)]);
        dthick.push(vec![i32::from(t) - i32::from(m.underline_thickness)]);
    }
    let (dpos, dthick) = (setup.model.deltas(&dpos), setup.model.deltas(&dthick));
    let mut b = VariationStoreBuilder::new(1);
    let mut ids: Vec<([u8; 4], Option<u32>)> = Vec::new();
    for (tag, deltas) in [(*b"strs", &dthick), (*b"undo", &dpos), (*b"unds", &dthick)] {
        let row: Vec<_> = deltas
            .iter()
            .enumerate()
            .filter(|(_, d)| d[0] != 0)
            .map(|(i, d)| (variation_region(setup, i), d[0]))
            .collect();
        ids.push((tag, if row.is_empty() { None } else { Some(b.add_deltas(row)) }));
    }
    if b.is_empty() {
        return Ok(None);
    }
    let (store, remap) = b.build();
    let records: Vec<ValueRecord> = ids
        .into_iter()
        .filter_map(|(tag, id)| {
            let vi = remap.get(id?)?;
            Some(ValueRecord::new(Tag::new(&tag), vi.delta_set_outer_index, vi.delta_set_inner_index))
        })
        .collect();
    let mvar = Mvar::new(MajorMinor::new(1, 0), Some(store), records);
    dump_table(&mvar).map(Some).map_err(|e| build_err(format!("MVAR: {e}")))
}

/// One glyph's points `(x, y, on_curve)` in `glyf` order.
pub type GlyphPoints = Vec<(i32, i32, bool)>;

/// The quadratic points every master gets, `[master][glyph][point]` as `(x, y, on_curve)`, with
/// master 0 = the default. This is what `glyf` and `gvar` encode; exposed for tests and tooling.
#[doc(hidden)]
pub fn compatible_master_points(font: &Font, tolerance: f64) -> Result<Vec<Vec<GlyphPoints>>> {
    let tol = if tolerance.is_finite() && tolerance > 0.0 { tolerance.min(50.0) } else { crate::DEFAULT_TOLERANCE };
    let var = font.variation.as_ref().ok_or_else(|| build_err("font has no variation data"))?;
    let names: Vec<&str> = std::iter::once("default").chain(var.masters.iter().map(|m| m.name.as_str())).collect();
    let mut out: Vec<Vec<GlyphPoints>> = vec![Vec::new(); names.len()];
    for (gid, g) in font.glyphs.iter().enumerate() {
        let paths: Vec<&BezPath> =
            std::iter::once(&g.outline).chain(var.masters.iter().map(|m| &m.glyphs[gid].outline)).collect();
        for (m, contours) in convert_compatible(&paths, &names, tol, &g.name)?.into_iter().enumerate() {
            out[m].push(contours.iter().flatten().map(|p| (p.x, p.y, p.on)).collect());
        }
    }
    Ok(out)
}

/// Every glyph converted to quadratic contours for every master of a multi-master font, with one
/// point structure per glyph ([`convert_compatible`]). The variable font writes the default master
/// and the others as deltas; a static instance is the same points evaluated at its weight
/// ([`QuadMasters::at`]), so the static font and the variable font at that weight agree on every
/// coordinate. Master 0 is the default, then `font.variation.masters` in order.
pub struct QuadMasters {
    /// `[glyph][master][contour]`; an error is the reason a glyph's masters cannot be paired.
    glyphs: Vec<std::result::Result<Vec<Vec<Vec<Pt>>>, String>>,
}

impl QuadMasters {
    /// Convert every glyph (tolerance in font units, as for the static builder). Glyphs whose masters
    /// do not share contours and segments are kept as errors: [`build_variable_ttf_with_quads`] refuses
    /// them, a static instance builds them from their own outline instead ([`QuadMasters::at`] is
    /// `None`). Errors when the font has no variation data.
    pub fn convert(font: &Font, tolerance: f64) -> Result<Self> {
        let tol = if tolerance.is_finite() && tolerance > 0.0 { tolerance.min(50.0) } else { crate::DEFAULT_TOLERANCE };
        let var = font.variation.as_ref().ok_or_else(|| build_err("font has no variation data"))?;
        let names: Vec<&str> = std::iter::once("default").chain(var.masters.iter().map(|m| m.name.as_str())).collect();
        let glyphs = font
            .glyphs
            .iter()
            .enumerate()
            .map(|(gid, g)| {
                let paths: Vec<&BezPath> = std::iter::once(&g.outline)
                    .chain(var.masters.iter().map(|m| m.glyphs.get(gid).map_or(&g.outline, |x| &x.outline)))
                    .collect();
                convert_compatible(&paths, &names, tol, &g.name).map_err(|e| e.to_string())
            })
            .collect();
        Ok(Self { glyphs })
    }

    /// The first glyph that could not be converted compatibly, if any.
    pub fn first_error(&self) -> Option<&str> {
        self.glyphs.iter().find_map(|g| g.as_ref().err().map(String::as_str))
    }

    /// `(usWinAscent, usWinDescent)` of the family: the extent of every master's points, widened to
    /// the control boxes of the cubic outlines ([`crate::family_win_extent`]) and to the font's
    /// ascent and descent. The variable font carries it and the static instances must too.
    pub fn win_extent(&self, font: &Font) -> (i32, i32) {
        let (mut asc, mut desc) = (0i32, 0i32);
        for masters in self.glyphs.iter().flatten() {
            for p in masters.iter().flatten().flatten() {
                asc = asc.max(p.y);
                desc = desc.max(-p.y);
            }
        }
        if let Some((a, d)) = crate::common::family_win_extent(font) {
            asc = asc.max(a);
            desc = desc.max(d);
        }
        (
            asc.max(i32::from(font.metrics.ascent.unsigned_abs())),
            desc.max(i32::from(font.metrics.descent.unsigned_abs())),
        )
    }

    /// The contours of glyph `gid` evaluated between masters `a` and `b` (indices into the master
    /// order above) at the share `t` of the way from `a` to `b`: what an engine computes for the
    /// variable font at that weight, rounded to whole units. `None` when the glyph has no
    /// compatible conversion.
    pub(crate) fn at(&self, gid: usize, a: usize, b: usize, t: f64) -> Option<Vec<Vec<Pt>>> {
        let masters = self.glyphs.get(gid)?.as_ref().ok()?;
        let (ma, mb) = (masters.get(a)?, masters.get(b)?);
        if t <= 0.0 || a == b {
            return Some(ma.clone());
        }
        if t >= 1.0 {
            return Some(mb.clone());
        }
        let mix = |x: i32, y: i32| (f64::from(x) + f64::from(y - x) * t + 0.5).floor() as i32;
        Some(
            ma.iter()
                .zip(mb)
                .map(|(ca, cb)| {
                    ca.iter().zip(cb).map(|(p, q)| Pt { x: mix(p.x, q.x), y: mix(p.y, q.y), on: p.on }).collect()
                })
                .collect(),
        )
    }
}

/// A static TrueType instance of the multi-master `font`: `instance` is the static font (from
/// `myfonty_import::instance_font`: names, metrics, advances, kerning), its glyph points are the
/// masters `a` and `b` of `quads` evaluated at the share `t`, so it is the variable font at that
/// weight, point for point. Glyphs without a compatible conversion are converted from the
/// instance's own outline. `win_extent` as for [`crate::build_ttf_with_win_extent`].
pub fn build_ttf_instance(
    instance: &Font,
    tolerance: f64,
    win_extent: Option<(i32, i32)>,
    quads: &QuadMasters,
    (a, b, t): (usize, usize, f64),
) -> Result<Vec<u8>> {
    crate::truetype::build_ttf_from_contours(instance, tolerance, win_extent, |gid| quads.at(gid, a, b, t))
}

/// Name-ID allocation: equal strings share one ID.
struct Names {
    entries: Vec<(u16, String)>,
}

impl Names {
    fn id(&mut self, s: &str) -> u16 {
        if let Some((i, _)) = self.entries.iter().find(|(_, t)| t == s) {
            return *i;
        }
        let id = FIRST_CUSTOM_NAME_ID + self.entries.len() as u16;
        self.entries.push((id, s.to_string()));
        id
    }
}

/// Build a variable TrueType font (default master in `glyf`, other masters as `gvar` deltas).
/// `tolerance` is the cubic -> quadratic error bound in font units, as for the static builder.
/// Errors when `font.variation` is `None` or inconsistent.
pub fn build_variable_ttf(font: &Font, tolerance: f64) -> Result<Vec<u8>> {
    build_variable_ttf_with_extent(font, tolerance).map(|(bytes, _)| bytes)
}

/// [`build_variable_ttf`] that also returns the `(usWinAscent, usWinDescent)` it wrote: the extent of
/// every master's glyph points. Pass it to the static builders (`build_ttf_with_win_extent`,
/// `build_otf_with_win_extent`) so every weight and the variable font share one line box.
pub fn build_variable_ttf_with_extent(font: &Font, tolerance: f64) -> Result<(Vec<u8>, (i32, i32))> {
    let quads = QuadMasters::convert(font, tolerance)?;
    build_variable_ttf_with_quads(font, &quads)
}

/// [`build_variable_ttf_with_extent`] from masters already converted ([`QuadMasters::convert`] of the
/// same `font`), so the static instances built from the same [`QuadMasters`] share the conversion.
pub fn build_variable_ttf_with_quads(font: &Font, quads: &QuadMasters) -> Result<(Vec<u8>, (i32, i32))> {
    let var = font
        .variation
        .as_ref()
        .ok_or_else(|| build_err("build_variable_ttf needs a font with variation data (`Font::variation` is None)"))?;
    let setup = setup(font, var)?;
    let n_glyphs = font.glyphs.len();
    if n_glyphs == 0 {
        return Err(build_err("font has no glyphs"));
    }
    if n_glyphs > u16::MAX as usize {
        return Err(build_err(format!("font has {n_glyphs} glyphs; the limit is 65535")));
    }
    if quads.glyphs.len() != n_glyphs {
        return Err(build_err("the converted masters do not belong to this font"));
    }

    // ---- outlines ---------------------------------------------------------------------------
    let mut glyf_bytes: Vec<u8> = Vec::new();
    let mut loca_offsets: Vec<u32> = vec![0];
    let mut bounds: Vec<Option<GlyphBounds>> = Vec::with_capacity(n_glyphs);
    let (mut max_points, mut max_contours) = (0usize, 0usize);
    let mut gvar_in: Vec<GlyphVariations> = Vec::with_capacity(n_glyphs);
    let mut hvar_rows: Vec<Vec<(usize, i32)>> = Vec::with_capacity(n_glyphs);

    for (gid, g) in font.glyphs.iter().enumerate() {
        let mut all = match &quads.glyphs[gid] {
            Ok(a) => a.clone(),
            Err(e) => return Err(build_err(e.clone())),
        };
        let contours = all.remove(0);
        let conv = Converted { masters: all.iter().map(|c| flatten_points(c)).collect(), contours };

        let advs: Vec<u16> = var.masters.iter().map(|m| m.glyphs[gid].advance).collect();
        let diff: Vec<Vec<i32>> = advs.iter().map(|a| vec![*a as i32 - g.advance as i32]).collect();
        let adv_deltas = setup.model.deltas(&diff);
        hvar_rows.push(adv_deltas.iter().enumerate().filter(|(_, d)| d[0] != 0).map(|(m, d)| (m, d[0])).collect());
        gvar_in.push(glyph_variations(gid, &g.name, &conv, (g.advance, advs), &setup, true)?);

        if conv.contours.is_empty() {
            bounds.push(None);
        } else {
            let (simple, b) = simple_glyph(&conv.contours);
            max_points = max_points.max(conv.contours.iter().map(Vec::len).sum());
            max_contours = max_contours.max(conv.contours.len());
            bounds.push(Some(b));
            let bytes = dump_table(&simple).map_err(|e| build_err(format!("glyph `{}`: {e}", g.name)))?;
            glyf_bytes.extend_from_slice(&bytes);
            glyf_bytes.resize(glyf_bytes.len().next_multiple_of(4), 0);
        }
        loca_offsets.push(u32::try_from(glyf_bytes.len()).map_err(|_| build_err("glyf table exceeds 4 GiB"))?);
    }
    let loca = Loca::new(loca_offsets);
    let loca_format = loca.format();
    if glyf_bytes.is_empty() {
        glyf_bytes = vec![0; 4];
    }
    let loca_bytes = dump_table(&loca).map_err(|e| build_err(format!("loca: {e}")))?;

    // ---- gvar / HVAR ------------------------------------------------------------------------
    let gvar = Gvar::new(gvar_in, 1).map_err(|e| build_err(format!("gvar: {e}")))?;
    let gvar_bytes = dump_table(&gvar).map_err(|e| build_err(format!("gvar: {e}")))?;

    let hvar_bytes = if hvar_rows.iter().any(|r| !r.is_empty()) {
        let mut b = VariationStoreBuilder::new_with_implicit_indices(1);
        for row in &hvar_rows {
            b.add_deltas(row.iter().map(|&(m, d)| (variation_region(&setup, m), d)).collect());
        }
        let (store, _) = b.build();
        Some(dump_table(&Hvar::new(store, None, None, None)).map_err(|e| build_err(format!("HVAR: {e}")))?)
    } else {
        None
    };

    // ---- kerning: GPOS with variation devices + GDEF store ------------------------------------
    let (gpos_bytes, gdef_bytes) = match normalize_var(font) {
        None => (None, None),
        Some(k) => {
            let mut b = VariationStoreBuilder::new(1);
            let mut pending: Vec<(i16, Option<u32>)> = Vec::with_capacity(k.vectors.len());
            for v in &k.vectors {
                let diff: Vec<Vec<i32>> = v[1..].iter().map(|x| vec![i32::from(*x) - i32::from(v[0])]).collect();
                let d = setup.model.deltas(&diff);
                let row: Vec<_> = d
                    .iter()
                    .enumerate()
                    .filter(|(_, x)| x[0] != 0)
                    .map(|(m, x)| (variation_region(&setup, m), x[0]))
                    .collect();
                pending.push((v[0], if row.is_empty() { None } else { Some(b.add_deltas(row)) }));
            }
            if b.is_empty() {
                let vals: Vec<VarVal> = pending.iter().map(|(d, _)| VarVal { default: *d, device: None }).collect();
                (Some(build_var_gpos(&k, &vals)?.gpos), None)
            } else {
                let (store, remap) = b.build();
                let vals: Vec<VarVal> = pending
                    .iter()
                    .map(|(d, id)| VarVal {
                        default: *d,
                        device: id
                            .and_then(|id| remap.get(id))
                            .map(|vi| (vi.delta_set_outer_index, vi.delta_set_inner_index)),
                    })
                    .collect();
                let mut gdef = Gdef::default();
                gdef.item_var_store.set(store);
                (
                    Some(build_var_gpos(&k, &vals)?.gpos),
                    Some(dump_table(&gdef).map_err(|e| build_err(format!("GDEF: {e}")))?),
                )
            }
        }
    };

    // ---- names, fvar, STAT ------------------------------------------------------------------
    let default_style = var
        .instances
        .iter()
        .find(|i| f64::from(i.weight) == setup.range.default)
        .map(|i| i.name.trim().to_string())
        .filter(|n| !n.is_empty());
    let rn = resolve_names_as(font, default_style.as_deref());
    let axis = &var.axes[0];
    let mut names = Names { entries: Vec::new() };
    let axis_label = if axis.name.trim().is_empty() { "Weight" } else { axis.name.trim() };
    let axis_name_id = names.id(axis_label);
    let ps_family: String = rn.typographic_family.as_deref().unwrap_or(&rn.family).split_whitespace().collect();

    let mut instances: Vec<(f32, String)> = Vec::new();
    for inst in &var.instances {
        let w = inst.weight as f64;
        if !(setup.range.min..=setup.range.max).contains(&w) {
            return Err(build_err(format!(
                "instance `{}` (weight {w}) lies outside the master range {}..={}",
                inst.name, setup.range.min, setup.range.max
            )));
        }
        let label = inst.name.trim();
        if label.is_empty() || instances.iter().any(|(x, _)| *x == inst.weight) {
            continue;
        }
        instances.push((inst.weight, label.to_string()));
    }
    let mut records: Vec<InstanceRecord> = Vec::new();
    let mut stat_values: Vec<(f32, u16)> = Vec::new();
    let mut used_ps: Vec<String> = Vec::new();
    // The italic font's named instances say "Bold Italic"; its STAT weight values stay "Bold" (the
    // italic is a separate `ital` value).
    let italic = font.style.italic;
    for (w, label) in &instances {
        let stat_id = names.id(label);
        let full = if italic { italic_style_name(label) } else { label.clone() };
        let sub_id = names.id(&full);
        let mut ps = sanitize_ps_name(&format!("{ps_family}-{}", full.split_whitespace().collect::<String>()));
        while used_ps.contains(&ps) {
            ps.push('_');
        }
        used_ps.push(ps.clone());
        let ps_id = names.id(&ps);
        records.push(InstanceRecord {
            subfamily_name_id: NameId::new(sub_id),
            flags: 0,
            coordinates: vec![Fixed::from_f64(*w as f64)],
            post_script_name_id: Some(NameId::new(ps_id)),
        });
        stat_values.push((*w, stat_id));
    }
    let fvar = Fvar::new(AxisInstanceArrays::new(
        vec![VariationAxisRecord::new(
            Tag::new(b"wght"),
            Fixed::from_f64(setup.range.min),
            Fixed::from_f64(setup.range.default),
            Fixed::from_f64(setup.range.max),
            0,
            NameId::new(axis_name_id),
        )],
        records,
    ));
    let fvar_bytes = dump_table(&fvar).map_err(|e| build_err(format!("fvar: {e}")))?;

    // STAT: the "Regular" value (weight 400, else the default) is elidable; the fallback name is "Regular".
    let elide_weight = stat_values
        .iter()
        .find(|(w, id)| *w == 400.0 || names.entries.iter().any(|(i, t)| i == id && t.eq_ignore_ascii_case("regular")))
        .map(|(w, _)| *w)
        .or_else(|| stat_values.iter().find(|(w, _)| *w as f64 == setup.range.default).map(|(w, _)| *w));
    let fallback_id = names.id("Regular");
    let axis_values: Vec<AxisValue> = stat_values
        .iter()
        .map(|(w, id)| {
            let flags = if Some(*w) == elide_weight {
                AxisValueTableFlags::ELIDABLE_AXIS_VALUE_NAME
            } else {
                AxisValueTableFlags::empty()
            };
            AxisValue::format_1(0, flags, NameId::new(*id), Fixed::from_f64(*w as f64))
        })
        .collect();
    let mut stat_axes = vec![AxisRecord::new(Tag::new(b"wght"), NameId::new(axis_name_id), 0)];
    let mut axis_values = axis_values;
    if var.stat_ital {
        // The upright / italic pair: `ital` 0 ("Roman", elidable) is linked to 1 ("Italic"); the italic
        // font carries value 1. There is no `ital` axis in fvar (two fonts, not one variable font).
        let ital_axis_id = names.id("Italic");
        stat_axes.push(AxisRecord::new(Tag::new(b"ital"), NameId::new(ital_axis_id), 1));
        axis_values.push(if italic {
            AxisValue::format_1(1, AxisValueTableFlags::empty(), NameId::new(ital_axis_id), Fixed::from_f64(1.0))
        } else {
            let roman = names.id("Roman");
            AxisValue::format_3(
                1,
                AxisValueTableFlags::ELIDABLE_AXIS_VALUE_NAME,
                NameId::new(roman),
                Fixed::from_f64(0.0),
                Fixed::from_f64(1.0),
            )
        });
    }
    let stat = Stat::new(stat_axes, axis_values, NameId::new(fallback_id));
    let stat_bytes = dump_table(&stat).map_err(|e| build_err(format!("STAT: {e}")))?;

    // ---- shared tables + assembly -------------------------------------------------------------
    // The extent of every master's points, the family's control boxes and the font's own ascent and
    // descent: the static instances carry exactly this (`QuadMasters::win_extent`), so the line box is
    // the same in every weight and in the variable font.
    let win = quads.win_extent(font);
    let extras = Extras { gpos: gpos_bytes, names: names.entries, win_extent: Some(win), style: default_style };
    let mut tables = common_tables_extra(font, Flavor::TrueType, &bounds, &extras)?;
    for (tag, data) in &mut tables {
        if tag == b"head" {
            set_loca_format(data, loca_format == LocaFormat::Long);
        }
    }
    let maxp = Maxp {
        num_glyphs: n_glyphs as u16,
        max_points: Some(clamp_u16(max_points)),
        max_contours: Some(clamp_u16(max_contours)),
        max_composite_points: Some(0),
        max_composite_contours: Some(0),
        max_zones: Some(1),
        max_twilight_points: Some(0),
        max_storage: Some(0),
        max_function_defs: Some(0),
        max_instruction_defs: Some(0),
        max_stack_elements: Some(1),
        max_size_of_instructions: Some(PREP.len() as u16),
        max_component_elements: Some(0),
        max_component_depth: Some(0),
    };
    let gasp = Gasp::new(
        1,
        1,
        vec![GaspRange::new(
            0xFFFF,
            GaspRangeBehavior::GASP_GRIDFIT
                | GaspRangeBehavior::GASP_DOGRAY
                | GaspRangeBehavior::GASP_SYMMETRIC_GRIDFIT
                | GaspRangeBehavior::GASP_SYMMETRIC_SMOOTHING,
        )],
    );
    tables.push((*b"maxp", dump_table(&maxp).map_err(|e| build_err(format!("maxp: {e}")))?));
    tables.push((*b"gasp", dump_table(&gasp).map_err(|e| build_err(format!("gasp: {e}")))?));
    tables.push((*b"prep", PREP.to_vec()));
    tables.push((*b"glyf", glyf_bytes));
    tables.push((*b"loca", loca_bytes));
    tables.push((*b"fvar", fvar_bytes));
    tables.push((*b"gvar", gvar_bytes));
    tables.push((*b"STAT", stat_bytes));
    if let Some(a) = avar_table(var, &setup)? {
        tables.push((*b"avar", a));
    }
    if let Some(mv) = mvar_table(font, var, &setup)? {
        tables.push((*b"MVAR", mv));
    }
    if let Some(h) = hvar_bytes {
        tables.push((*b"HVAR", h));
    }
    if let Some(g) = gdef_bytes {
        tables.push((*b"GDEF", g));
    }
    let tables: Vec<Table> = tables;
    Ok((assemble(tables, Flavor::TrueType), win))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Four cubic arcs: the same segments at every radius.
    fn circle(cx: f64, cy: f64, r: f64) -> BezPath {
        let k = 0.552_284_749_8 * r;
        let mut p = BezPath::new();
        p.move_to((cx - r, cy));
        p.curve_to((cx - r, cy + k), (cx - k, cy + r), (cx, cy + r));
        p.curve_to((cx + k, cy + r), (cx + r, cy + k), (cx + r, cy));
        p.curve_to((cx + r, cy - k), (cx + k, cy - r), (cx, cy - r));
        p.curve_to((cx - k, cy - r), (cx - r, cy - k), (cx - r, cy));
        p.close_path();
        p
    }

    #[test]
    fn point_counts_are_equal_across_masters() {
        // Three weights of an "o": a thin, a regular and a very heavy ring, plus straight edges.
        let ring = |ro: f64, ri: f64| {
            let mut p = circle(300.0, 250.0, ro);
            p.extend(circle(300.0, 250.0, ri).reverse_subpaths());
            p
        };
        let thin = ring(240.0, 220.0);
        let regular = ring(250.0, 190.0);
        let heavy = ring(290.0, 60.0);
        let paths = [&regular, &thin, &heavy];
        let out = convert_compatible(&paths, &["default", "thin", "heavy"], 0.5, "o").unwrap();
        assert_eq!(out.len(), 3);
        for m in &out[1..] {
            assert_eq!(m.len(), out[0].len());
            for (a, b) in m.iter().zip(&out[0]) {
                assert_eq!(a.len(), b.len());
                assert!(a.iter().zip(b).all(|(p, q)| p.on == q.on));
            }
        }
        // Nothing was dropped and every curve got at least one off-curve point.
        assert!(out[0].iter().all(|c| c.iter().any(|p| !p.on)));
    }

    #[test]
    fn cubic_split_matches_the_worst_master() {
        // A flat-ish cubic needs 1 quad; a strongly curved one in another master forces more.
        let mut flat = BezPath::new();
        flat.move_to((0.0, 0.0));
        flat.curve_to((100.0, 5.0), (200.0, 5.0), (300.0, 0.0));
        flat.line_to((300.0, -100.0));
        flat.line_to((0.0, -100.0));
        flat.close_path();
        let mut bent = BezPath::new();
        bent.move_to((0.0, 0.0));
        bent.curve_to((0.0, 400.0), (300.0, 400.0), (300.0, 0.0));
        bent.line_to((300.0, -100.0));
        bent.line_to((0.0, -100.0));
        bent.close_path();
        let one = convert_compatible(&[&flat], &["d"], 0.5, "x").unwrap();
        let both = convert_compatible(&[&flat, &bent], &["d", "b"], 0.5, "x").unwrap();
        assert!(both[0][0].len() > one[0][0].len(), "{} vs {}", both[0][0].len(), one[0][0].len());
        assert_eq!(both[0][0].len(), both[1][0].len());
    }

    #[test]
    fn structure_mismatch_is_reported() {
        let a = circle(0.0, 0.0, 100.0);
        let mut b = BezPath::new();
        b.move_to((0.0, 0.0));
        b.line_to((100.0, 0.0));
        b.line_to((100.0, 100.0));
        b.close_path();
        let e = convert_compatible(&[&a, &b], &["d", "bold"], 0.5, "o").unwrap_err().to_string();
        assert!(e.contains("bold") && e.contains("`o`"), "{e}");
    }

    #[test]
    fn conversion_stays_within_tolerance() {
        let c = circle(0.0, 0.0, 400.0);
        let out = convert_compatible(&[&c], &["d"], 0.5, "o").unwrap();
        let back = crate::truetype::points_to_path(&out[0][0]);
        let mut poly: Vec<Point> = Vec::new();
        kurbo::flatten(back.iter(), 0.02, |el| {
            if let PathEl::MoveTo(p) | PathEl::LineTo(p) = el {
                poly.push(p);
            }
        });
        let err = (0..360)
            .map(|d| {
                let a = (d as f64).to_radians();
                dist_to_polyline(Point::new(400.0 * a.cos(), 400.0 * a.sin()), &poly)
            })
            .fold(0.0f64, f64::max);
        assert!(err < 1.6, "{err}");
    }

    #[test]
    fn needs_variation_data() {
        let font = Font {
            names: myfonty_model::FontNames::default(),
            style: myfonty_model::StyleConfig::default(),
            metrics: myfonty_model::FontMetrics {
                units_per_em: 1000,
                ascent: 800,
                descent: 200,
                line_gap: 0,
                cap_height: 700,
                x_height: 500,
                underline_position: -100,
                underline_thickness: 50,
            },
            glyphs: vec![],
            timestamp: 0,
            kerning: vec![],
            variation: None,
        };
        let e = build_variable_ttf(&font, 0.5).unwrap_err().to_string();
        assert!(e.contains("variation"), "{e}");
    }
}
