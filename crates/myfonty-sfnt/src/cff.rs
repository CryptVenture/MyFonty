//! CFF1 (Compact Font Format) table writer with Type 2 charstrings.
//!
//! [`encode_cff`] turns a [`Font`] into the bytes of an OpenType `CFF ` table:
//!
//! ```text
//! Header | Name INDEX | Top DICT INDEX | String INDEX | Global Subr INDEX
//!        | charset | CharStrings INDEX | Private DICT
//! ```
//!
//! Design notes (see also `docs/FORMATS.md`):
//!
//! * **Contour direction.** The model delivers outlines in the TrueType
//!   convention (outer contours clockwise in a y-up system). PostScript/CFF
//!   expects outer contours counter-clockwise, so every contour is reversed
//!   (same start point, segment order and curve control points reversed). The
//!   filled shape is identical under both fill rules we care about.
//! * **Implicit closing.** CFF contours are closed implicitly by the next
//!   `moveto` / `endchar`; a final `lineto` back to the start point is dropped.
//! * **Precision.** Coordinates are rounded to integers (absolute positions are
//!   rounded, not deltas, so there is no drift). Quadratics are raised to cubics
//!   with the exact 2/3 rule before rounding.
//! * **Widths.** `defaultWidthX` / `nominalWidthX` are chosen to minimise the
//!   encoded size of all glyph widths.
//! * **Not implemented (by design):** hinting, `BlueValues`, subroutines,
//!   `flex`, `rcurveline`/`rlinecurve` and CID-keyed fonts. Output is valid but
//!   unhinted, which renderers handle through auto-hinting/greyscale AA.
//! * **Offsets.** Top DICT offsets are written as fixed-size 5-byte integers
//!   so the Top DICT length does not depend on the offsets it contains, which
//!   makes layout a single pass.

mod std_strings;

use std::collections::HashMap;

use kurbo::{CubicBez, PathEl, Point, Shape};
use myfonty_model::{Error, Font, Glyph, Result};

use crate::common::resolve_names;

use std_strings::STANDARD_STRINGS;

type Pt = (i32, i32);

/// Largest absolute coordinate accepted; guarantees every delta fits an `i16`.
const MAX_COORD: f64 = 16383.0;
/// Type 2 argument stack depth.
const STACK_LIMIT: usize = 48;
/// First SID after the standard strings.
const FIRST_CUSTOM_SID: usize = 391;

// ---------------------------------------------------------------------------
// Public entry point
// ---------------------------------------------------------------------------

/// Encode the whole font as a CFF1 table.
pub fn encode_cff(font: &Font) -> Result<Vec<u8>> {
    if font.glyphs.is_empty() {
        return Err(Error::Build("CFF: font has no glyphs".into()));
    }
    if font.glyphs.len() > usize::from(u16::MAX) {
        return Err(Error::Build(format!("CFF: too many glyphs ({})", font.glyphs.len())));
    }

    // 1. Geometry.
    let mut glyph_contours = Vec::with_capacity(font.glyphs.len());
    let mut bbox: Option<[f64; 4]> = None;
    for g in &font.glyphs {
        let contours = contours_of(&g.outline, true, &g.name)?;
        if let Some(b) = contours_bbox(&contours) {
            bbox = Some(match bbox {
                None => b,
                Some(o) => [o[0].min(b[0]), o[1].min(b[1]), o[2].max(b[2]), o[3].max(b[3])],
            });
        }
        glyph_contours.push(contours);
    }
    let bbox = bbox
        .map_or([0, 0, 0, 0], |b| [b[0].floor() as i32, b[1].floor() as i32, b[2].ceil() as i32, b[3].ceil() as i32]);

    // 2. Charstrings.
    let widths: Vec<u16> = font.glyphs.iter().map(|g| g.advance).collect();
    let (default_width, nominal_width) = choose_widths(&widths);
    let mut charstrings = Vec::with_capacity(font.glyphs.len());
    for (g, contours) in font.glyphs.iter().zip(&glyph_contours) {
        let w = i32::from(g.advance);
        let width_arg = (w != default_width).then_some(w - nominal_width);
        charstrings.push(charstring(contours, width_arg));
    }
    let charstrings_index = write_index(&charstrings)?;

    // 3. Strings and names.
    let mut strings = Strings::new();
    let names = resolve_names(font);
    let ps_name = names.postscript_name.clone();
    let top = TopDictInput {
        version: names.version_string.trim_start_matches("Version").trim().to_string(),
        notice: font.names.copyright.clone(),
        full_name: names.full_name.clone(),
        family_name: names.typographic_family.clone().unwrap_or_else(|| names.family.clone()),
        weight: weight_name(font.style.weight),
        bbox,
        italic_angle: f64::from(font.style.italic_angle),
        upem: font.metrics.units_per_em,
    };
    let top_sids = top.intern(&mut strings)?;
    let glyph_sids: Vec<u16> =
        font.glyphs.iter().skip(1).map(|g| strings.sid(&clean_glyph_name(g))).collect::<Result<_>>()?;

    let charset = write_charset(&glyph_sids);
    let string_index = write_index(&strings.custom.iter().map(|s| s.as_bytes().to_vec()).collect::<Vec<_>>())?;
    let name_index = write_index(&[ps_name.into_bytes()])?;
    let gsubr_index = write_index(&[])?;
    let private = private_dict(default_width, nominal_width);

    // 4. Layout. Top DICT size is independent of the offsets (5-byte ints).
    let header = [1u8, 0, 4, 4];
    let top_placeholder = top.encode(&top_sids, 0, 0, 0, private.len());
    let top_index_len = write_index(std::slice::from_ref(&top_placeholder))?.len();
    let charset_off = header.len() + name_index.len() + top_index_len + string_index.len() + gsubr_index.len();
    let charstrings_off = charset_off + charset.len();
    let private_off = charstrings_off + charstrings_index.len();
    let to_i32 = |v: usize| i32::try_from(v).map_err(|_| Error::Build("CFF: table too large".into()));
    let top_dict =
        top.encode(&top_sids, to_i32(charset_off)?, to_i32(charstrings_off)?, to_i32(private_off)?, private.len());
    let top_index = write_index(&[top_dict])?;
    debug_assert_eq!(top_index.len(), top_index_len);

    let mut out = Vec::with_capacity(private_off + private.len());
    out.extend_from_slice(&header);
    out.extend_from_slice(&name_index);
    out.extend_from_slice(&top_index);
    out.extend_from_slice(&string_index);
    out.extend_from_slice(&gsubr_index);
    out.extend_from_slice(&charset);
    out.extend_from_slice(&charstrings_index);
    out.extend_from_slice(&private);
    Ok(out)
}

// ---------------------------------------------------------------------------
// Names
// ---------------------------------------------------------------------------

fn ascii_clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            ' '..='~' => out.push(c),
            '\u{a9}' => out.push_str("(c)"),
            '\u{ae}' => out.push_str("(R)"),
            '\u{2122}' => out.push_str("(TM)"),
            _ => out.push('?'),
        }
    }
    out
}

fn clean_glyph_name(g: &Glyph) -> String {
    let n: String =
        g.name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '_' { c } else { '_' }).collect();
    if n.is_empty() { "_".into() } else { n }
}

fn weight_name(weight: u16) -> String {
    match weight {
        0..=149 => "Thin",
        150..=249 => "ExtraLight",
        250..=349 => "Light",
        350..=449 => "Regular",
        450..=549 => "Medium",
        550..=649 => "Semibold",
        650..=749 => "Bold",
        750..=849 => "ExtraBold",
        _ => "Black",
    }
    .to_string()
}

/// String INDEX builder with standard-string (SID < 391) reuse.
struct Strings {
    standard: HashMap<&'static str, u16>,
    custom: Vec<String>,
    custom_ids: HashMap<String, u16>,
}

impl Strings {
    fn new() -> Self {
        Self {
            standard: STANDARD_STRINGS.iter().enumerate().map(|(i, s)| (*s, i as u16)).collect(),
            custom: Vec::new(),
            custom_ids: HashMap::new(),
        }
    }

    fn sid(&mut self, s: &str) -> Result<u16> {
        if let Some(&sid) = self.standard.get(s) {
            return Ok(sid);
        }
        if let Some(&sid) = self.custom_ids.get(s) {
            return Ok(sid);
        }
        let sid = u16::try_from(FIRST_CUSTOM_SID + self.custom.len())
            .ok()
            .filter(|v| *v < u16::MAX)
            .ok_or_else(|| Error::Build("CFF: too many strings".into()))?;
        self.custom.push(s.to_string());
        self.custom_ids.insert(s.to_string(), sid);
        Ok(sid)
    }
}

// ---------------------------------------------------------------------------
// Top DICT / Private DICT
// ---------------------------------------------------------------------------

struct TopDictInput {
    version: String,
    notice: String,
    full_name: String,
    family_name: String,
    weight: String,
    bbox: [i32; 4],
    italic_angle: f64,
    upem: u16,
}

/// SIDs of the Top DICT strings (`None` = omitted because empty).
struct TopSids {
    version: Option<u16>,
    notice: Option<u16>,
    full_name: Option<u16>,
    family_name: Option<u16>,
    weight: Option<u16>,
}

impl TopDictInput {
    fn intern(&self, strings: &mut Strings) -> Result<TopSids> {
        let mut one = |s: &str| -> Result<Option<u16>> {
            let s = ascii_clean(s);
            let s = s.trim();
            if s.is_empty() { Ok(None) } else { strings.sid(s).map(Some) }
        };
        Ok(TopSids {
            version: one(&self.version)?,
            notice: one(&self.notice)?,
            full_name: one(&self.full_name)?,
            family_name: one(&self.family_name)?,
            weight: one(&self.weight)?,
        })
    }

    fn encode(&self, sids: &TopSids, charset: i32, charstrings: i32, private_off: i32, private_len: usize) -> Vec<u8> {
        let mut d = Vec::new();
        let sid_entry = |d: &mut Vec<u8>, sid: Option<u16>, op: u16| {
            if let Some(s) = sid {
                dict_int(d, i32::from(s));
                dict_op(d, op);
            }
        };
        sid_entry(&mut d, sids.version, OP_VERSION);
        sid_entry(&mut d, sids.notice, OP_NOTICE);
        sid_entry(&mut d, sids.full_name, OP_FULLNAME);
        sid_entry(&mut d, sids.family_name, OP_FAMILYNAME);
        sid_entry(&mut d, sids.weight, OP_WEIGHT);
        if self.italic_angle != 0.0 && self.italic_angle.is_finite() {
            dict_real(&mut d, self.italic_angle);
            dict_op(&mut d, OP_ITALIC_ANGLE);
        }
        if self.upem != 1000 && self.upem != 0 {
            let s = 1.0 / f64::from(self.upem);
            for v in [s, 0.0, 0.0, s, 0.0, 0.0] {
                dict_real(&mut d, v);
            }
            dict_op(&mut d, OP_FONT_MATRIX);
        }
        for v in self.bbox {
            dict_int(&mut d, v);
        }
        dict_op(&mut d, OP_FONT_BBOX);
        dict_int5(&mut d, charset);
        dict_op(&mut d, OP_CHARSET);
        dict_int5(&mut d, charstrings);
        dict_op(&mut d, OP_CHARSTRINGS);
        dict_int5(&mut d, i32::try_from(private_len).unwrap_or(i32::MAX));
        dict_int5(&mut d, private_off);
        dict_op(&mut d, OP_PRIVATE);
        d
    }
}

const OP_VERSION: u16 = 0;
const OP_NOTICE: u16 = 1;
const OP_FULLNAME: u16 = 2;
const OP_FAMILYNAME: u16 = 3;
const OP_WEIGHT: u16 = 4;
const OP_FONT_BBOX: u16 = 5;
const OP_CHARSET: u16 = 15;
const OP_CHARSTRINGS: u16 = 17;
const OP_PRIVATE: u16 = 18;
const OP_DEFAULT_WIDTH_X: u16 = 20;
const OP_NOMINAL_WIDTH_X: u16 = 21;
const OP_ITALIC_ANGLE: u16 = 0x0c02;
const OP_FONT_MATRIX: u16 = 0x0c07;

fn private_dict(default_width: i32, nominal_width: i32) -> Vec<u8> {
    let mut d = Vec::new();
    // Defaults are 0; omit zeros.
    if default_width != 0 {
        dict_int(&mut d, default_width);
        dict_op(&mut d, OP_DEFAULT_WIDTH_X);
    }
    if nominal_width != 0 {
        dict_int(&mut d, nominal_width);
        dict_op(&mut d, OP_NOMINAL_WIDTH_X);
    }
    d
}

fn dict_op(out: &mut Vec<u8>, op: u16) {
    if op >= 0x0c00 {
        out.push(12);
        out.push((op & 0xff) as u8);
    } else {
        out.push(op as u8);
    }
}

/// Minimal-size DICT integer operand.
fn dict_int(out: &mut Vec<u8>, v: i32) {
    match v {
        -107..=107 => out.push((v + 139) as u8),
        108..=1131 => {
            let w = v - 108;
            out.push((w >> 8) as u8 + 247);
            out.push((w & 0xff) as u8);
        }
        -1131..=-108 => {
            let w = -v - 108;
            out.push((w >> 8) as u8 + 251);
            out.push((w & 0xff) as u8);
        }
        -32768..=32767 => {
            out.push(28);
            out.extend_from_slice(&(v as i16).to_be_bytes());
        }
        _ => dict_int5(out, v),
    }
}

/// Fixed-size (5 byte) DICT integer operand, used for offsets.
fn dict_int5(out: &mut Vec<u8>, v: i32) {
    out.push(29);
    out.extend_from_slice(&v.to_be_bytes());
}

/// DICT real number operand (BCD nibbles).
fn dict_real(out: &mut Vec<u8>, v: f64) {
    let s = format!("{v:e}");
    let mut nibbles: Vec<u8> = Vec::with_capacity(s.len() + 2);
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '0'..='9' => nibbles.push(c as u8 - b'0'),
            '.' => nibbles.push(0xa),
            'e' | 'E' => {
                if chars.peek() == Some(&'-') {
                    chars.next();
                    nibbles.push(0xc);
                } else {
                    nibbles.push(0xb);
                }
            }
            '-' => nibbles.push(0xe),
            _ => {}
        }
    }
    nibbles.push(0xf);
    if nibbles.len() % 2 == 1 {
        nibbles.push(0xf);
    }
    out.push(30);
    out.extend(nibbles.chunks(2).map(|p| (p[0] << 4) | p[1]));
}

// ---------------------------------------------------------------------------
// INDEX and charset
// ---------------------------------------------------------------------------

/// Serialise a CFF INDEX with the smallest offset size that fits.
fn write_index(items: &[Vec<u8>]) -> Result<Vec<u8>> {
    if items.is_empty() {
        return Ok(vec![0, 0]);
    }
    let count = u16::try_from(items.len()).map_err(|_| Error::Build("CFF: INDEX has too many entries".into()))?;
    let total: usize = items.iter().map(Vec::len).sum();
    let last = total + 1;
    let off_size: usize = match last {
        0..=0xff => 1,
        0x100..=0xffff => 2,
        0x1_0000..=0xff_ffff => 3,
        _ if u32::try_from(last).is_ok() => 4,
        _ => return Err(Error::Build("CFF: INDEX too large".into())),
    };
    let mut out = Vec::with_capacity(3 + (items.len() + 1) * off_size + total);
    out.extend_from_slice(&count.to_be_bytes());
    out.push(off_size as u8);
    let mut off = 1usize;
    let push_off = |out: &mut Vec<u8>, v: usize| out.extend_from_slice(&(v as u32).to_be_bytes()[4 - off_size..]);
    push_off(&mut out, off);
    for it in items {
        off += it.len();
        push_off(&mut out, off);
    }
    for it in items {
        out.extend_from_slice(it);
    }
    Ok(out)
}

/// Encode the charset for glyphs `1..` (glyph 0 is implicit), choosing the
/// smallest of formats 0, 1 and 2.
fn write_charset(sids: &[u16]) -> Vec<u8> {
    // Build ranges (first, n_left) of consecutive SIDs.
    let mut ranges: Vec<(u16, u16)> = Vec::new();
    for &s in sids {
        match ranges.last_mut() {
            Some((first, left)) if u32::from(*first) + u32::from(*left) + 1 == u32::from(s) && *left < u16::MAX => {
                *left += 1
            }
            _ => ranges.push((s, 0)),
        }
    }
    let size0 = 1 + 2 * sids.len();
    // Format 1 needs nLeft <= 255: split longer ranges.
    let mut ranges1: Vec<(u16, u8)> = Vec::new();
    for &(first, left) in &ranges {
        let mut start = u32::from(first);
        let mut remaining = u32::from(left) + 1;
        while remaining > 0 {
            let n = remaining.min(256);
            ranges1.push((start as u16, (n - 1) as u8));
            start += n;
            remaining -= n;
        }
    }
    let size1 = 1 + 3 * ranges1.len();
    let size2 = 1 + 4 * ranges.len();
    let mut out = Vec::new();
    if size0 <= size1 && size0 <= size2 {
        out.push(0);
        for s in sids {
            out.extend_from_slice(&s.to_be_bytes());
        }
    } else if size1 <= size2 {
        out.push(1);
        for (first, left) in ranges1 {
            out.extend_from_slice(&first.to_be_bytes());
            out.push(left);
        }
    } else {
        out.push(2);
        for (first, left) in ranges {
            out.extend_from_slice(&first.to_be_bytes());
            out.extend_from_slice(&left.to_be_bytes());
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Width selection
// ---------------------------------------------------------------------------

/// Encoded size in bytes of a Type 2 / DICT integer.
fn int_len(v: i32) -> usize {
    match v {
        -107..=107 => 1,
        -1131..=1131 => 2,
        _ => 3,
    }
}

/// Choose `(defaultWidthX, nominalWidthX)` minimising the encoded width bytes.
fn choose_widths(widths: &[u16]) -> (i32, i32) {
    let mut freq: HashMap<u16, usize> = HashMap::new();
    for &w in widths {
        *freq.entry(w).or_default() += 1;
    }
    let mut by_freq: Vec<(u16, usize)> = freq.into_iter().collect();
    by_freq.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let top: Vec<i32> = by_freq.iter().take(8).map(|(w, _)| i32::from(*w)).collect();

    let mut best: Option<(usize, i32, i32)> = None;
    for &d in &top {
        let mut others: Vec<i32> = widths.iter().map(|w| i32::from(*w)).filter(|w| *w != d).collect();
        others.sort_unstable();
        let mut nominals = top.clone();
        nominals.push(d);
        if let (Some(&lo), Some(&hi)) = (others.first(), others.last()) {
            nominals.push(others[others.len() / 2]);
            nominals.push(lo);
            nominals.push(hi);
            nominals.push((lo + hi) / 2);
        }
        nominals.sort_unstable();
        nominals.dedup();
        for n in nominals {
            let cost: usize = others.iter().map(|w| int_len(w - n)).sum::<usize>() + int_len(d) + int_len(n);
            if best.is_none_or(|(c, bd, bn)| (cost, d, n) < (c, bd, bn)) {
                best = Some((cost, d, n));
            }
        }
    }
    best.map_or((0, 0), |(_, d, n)| (d, n))
}

// ---------------------------------------------------------------------------
// Geometry: outline -> integer contours
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Seg {
    Line(Pt),
    Curve(Pt, Pt, Pt),
}

impl Seg {
    fn end(self) -> Pt {
        match self {
            Seg::Line(p) | Seg::Curve(_, _, p) => p,
        }
    }
}

/// A closed contour: `start`, then segments; the closing line back to `start` is implicit.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Contour {
    start: Pt,
    segs: Vec<Seg>,
}

fn round_pt(p: Point, glyph: &str) -> Result<Pt> {
    if !p.x.is_finite() || !p.y.is_finite() || p.x.abs() > MAX_COORD || p.y.abs() > MAX_COORD {
        return Err(Error::Build(format!(
            "glyph `{glyph}`: coordinate ({}, {}) is out of range for CFF (|v| <= {MAX_COORD})",
            p.x, p.y
        )));
    }
    Ok((p.x.round() as i32, p.y.round() as i32))
}

struct Sub {
    start: Pt,
    start_f: Point,
    cur_f: Point,
    segs: Vec<Seg>,
}

/// Convert a path to integer contours; `reverse` flips the direction of each.
fn contours_of(path: &kurbo::BezPath, reverse: bool, glyph: &str) -> Result<Vec<Contour>> {
    let mut out = Vec::new();
    let mut sub: Option<Sub> = None;
    let mut last_start: Option<Point> = None;
    for el in path.elements() {
        if matches!(el, PathEl::LineTo(_) | PathEl::QuadTo(..) | PathEl::CurveTo(..)) && sub.is_none() {
            // Drawing after ClosePath continues from the previous subpath start.
            if let Some(p) = last_start {
                sub = Some(Sub { start: round_pt(p, glyph)?, start_f: p, cur_f: p, segs: Vec::new() });
            } else {
                continue;
            }
        }
        match *el {
            PathEl::MoveTo(p) => {
                finish(sub.take(), reverse, &mut out);
                last_start = Some(p);
                sub = Some(Sub { start: round_pt(p, glyph)?, start_f: p, cur_f: p, segs: Vec::new() });
            }
            PathEl::LineTo(p) => {
                if let Some(s) = sub.as_mut() {
                    s.segs.push(Seg::Line(round_pt(p, glyph)?));
                    s.cur_f = p;
                }
            }
            PathEl::QuadTo(c, p) => {
                if let Some(s) = sub.as_mut() {
                    let p0 = s.cur_f;
                    let c1 = p0 + (c - p0) * (2.0 / 3.0);
                    let c2 = p + (c - p) * (2.0 / 3.0);
                    s.segs.push(Seg::Curve(round_pt(c1, glyph)?, round_pt(c2, glyph)?, round_pt(p, glyph)?));
                    s.cur_f = p;
                }
            }
            PathEl::CurveTo(a, b, p) => {
                if let Some(s) = sub.as_mut() {
                    s.segs.push(Seg::Curve(round_pt(a, glyph)?, round_pt(b, glyph)?, round_pt(p, glyph)?));
                    s.cur_f = p;
                }
            }
            PathEl::ClosePath => {
                if let Some(s) = sub.take() {
                    last_start = Some(s.start_f);
                    finish(Some(s), reverse, &mut out);
                }
            }
        }
    }
    finish(sub.take(), reverse, &mut out);
    Ok(out)
}

fn finish(sub: Option<Sub>, reverse: bool, out: &mut Vec<Contour>) {
    let Some(mut s) = sub else { return };
    // Make the closing line explicit so the contour is a closed loop.
    let end = s.segs.last().map_or(s.start, |g| g.end());
    if end != s.start {
        s.segs.push(Seg::Line(s.start));
    }
    let mut segs = if reverse { reversed(s.start, &s.segs) } else { s.segs };

    // Remove zero-length segments.
    let mut cleaned = Vec::with_capacity(segs.len());
    let mut cur = s.start;
    for g in segs.drain(..) {
        let degenerate = match g {
            Seg::Line(p) => p == cur,
            Seg::Curve(a, b, p) => a == cur && b == cur && p == cur,
        };
        if !degenerate {
            cur = g.end();
            cleaned.push(g);
        }
    }
    // The implicit close replaces a trailing lineto to the start point.
    if matches!(cleaned.last(), Some(Seg::Line(p)) if *p == s.start) {
        cleaned.pop();
    }
    // A single remaining line has no area.
    if cleaned.is_empty() || (cleaned.len() == 1 && matches!(cleaned[0], Seg::Line(_))) {
        return;
    }
    out.push(Contour { start: s.start, segs: cleaned });
}

/// Reverse a closed loop (`start` .. `start`) keeping the same start point.
fn reversed(start: Pt, segs: &[Seg]) -> Vec<Seg> {
    let mut out = Vec::with_capacity(segs.len());
    for i in (0..segs.len()).rev() {
        let from = if i == 0 { start } else { segs[i - 1].end() };
        out.push(match segs[i] {
            Seg::Line(_) => Seg::Line(from),
            Seg::Curve(a, b, _) => Seg::Curve(b, a, from),
        });
    }
    out
}

fn pt_f(p: Pt) -> Point {
    Point::new(f64::from(p.0), f64::from(p.1))
}

/// Tight bounding box `[x0, y0, x1, y1]` of the encoded geometry.
fn contours_bbox(contours: &[Contour]) -> Option<[f64; 4]> {
    let mut bb: Option<[f64; 4]> = None;
    let mut add = |x0: f64, y0: f64, x1: f64, y1: f64| {
        bb = Some(match bb {
            None => [x0, y0, x1, y1],
            Some(b) => [b[0].min(x0), b[1].min(y0), b[2].max(x1), b[3].max(y1)],
        });
    };
    for c in contours {
        add(f64::from(c.start.0), f64::from(c.start.1), f64::from(c.start.0), f64::from(c.start.1));
        let mut cur = c.start;
        for g in &c.segs {
            match *g {
                Seg::Line(p) => add(f64::from(p.0), f64::from(p.1), f64::from(p.0), f64::from(p.1)),
                Seg::Curve(a, b, p) => {
                    let r = CubicBez::new(pt_f(cur), pt_f(a), pt_f(b), pt_f(p)).bounding_box();
                    add(r.x0, r.y0, r.x1, r.y1);
                }
            }
            cur = g.end();
        }
    }
    bb
}

// ---------------------------------------------------------------------------
// Type 2 charstrings
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Rlineto,
    Hlineto,
    Vlineto,
    Rrcurveto,
    Endchar,
    Rmoveto,
    Hmoveto,
    Vmoveto,
    Vhcurveto,
    Hvcurveto,
    Vvcurveto,
    Hhcurveto,
}

impl Op {
    fn code(self) -> u8 {
        match self {
            Op::Rlineto => 5,
            Op::Hlineto => 6,
            Op::Vlineto => 7,
            Op::Rrcurveto => 8,
            Op::Endchar => 14,
            Op::Rmoveto => 21,
            Op::Hmoveto => 22,
            Op::Vmoveto => 4,
            Op::Vhcurveto => 30,
            Op::Hvcurveto => 31,
            Op::Vvcurveto => 26,
            Op::Hhcurveto => 27,
        }
    }
}

/// Append a Type 2 integer operand.
fn cs_num(out: &mut Vec<u8>, v: i32) {
    match v {
        -107..=107 => out.push((v + 139) as u8),
        108..=1131 => {
            let w = v - 108;
            out.push((w >> 8) as u8 + 247);
            out.push((w & 0xff) as u8);
        }
        -1131..=-108 => {
            let w = -v - 108;
            out.push((w >> 8) as u8 + 251);
            out.push((w & 0xff) as u8);
        }
        _ => {
            // shortint; coordinates are limited so that deltas always fit an i16.
            out.push(28);
            out.extend_from_slice(&(v.clamp(-32768, 32767) as i16).to_be_bytes());
        }
    }
}

fn cs_emit(out: &mut Vec<u8>, args: &[i32], op: Op) {
    debug_assert!(args.len() <= STACK_LIMIT);
    for &a in args {
        cs_num(out, a);
    }
    out.push(op.code());
}

/// Build the Type 2 charstring of one glyph. `width` is the (already nominal-relative)
/// width argument, or `None` when the glyph uses `defaultWidthX`.
fn charstring(contours: &[Contour], width: Option<i32>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut width = width;
    let mut cur: Pt = (0, 0);
    for c in contours {
        let (dx, dy) = (c.start.0 - cur.0, c.start.1 - cur.1);
        let mut args: Vec<i32> = width.take().into_iter().collect();
        if dy == 0 {
            args.push(dx);
            cs_emit(&mut out, &args, Op::Hmoveto);
        } else if dx == 0 {
            args.push(dy);
            cs_emit(&mut out, &args, Op::Vmoveto);
        } else {
            args.extend([dx, dy]);
            cs_emit(&mut out, &args, Op::Rmoveto);
        }
        cur = c.start;

        let mut i = 0;
        while i < c.segs.len() {
            if matches!(c.segs[i], Seg::Line(_)) {
                let mut deltas = Vec::new();
                while let Some(Seg::Line(p)) = c.segs.get(i) {
                    deltas.push((p.0 - cur.0, p.1 - cur.1));
                    cur = *p;
                    i += 1;
                }
                emit_lines(&mut out, &deltas);
            } else {
                let mut curves: Vec<[i32; 6]> = Vec::new();
                while let Some(Seg::Curve(a, b, p)) = c.segs.get(i) {
                    curves.push([a.0 - cur.0, a.1 - cur.1, b.0 - a.0, b.1 - a.1, p.0 - b.0, p.1 - b.1]);
                    cur = *p;
                    i += 1;
                }
                emit_curves(&mut out, &curves);
            }
        }
    }
    if let Some(w) = width {
        cs_num(&mut out, w);
    }
    out.push(Op::Endchar.code());
    out
}

/// Emit a run of `lineto`s using `hlineto`/`vlineto` alternation where possible.
fn emit_lines(out: &mut Vec<u8>, d: &[Pt]) {
    let mut i = 0;
    while i < d.len() {
        let (dx, dy) = d[i];
        if dx == 0 || dy == 0 {
            let start_h = dy == 0;
            let mut horiz = start_h;
            let mut args = Vec::new();
            let mut j = i;
            while j < d.len() && args.len() < STACK_LIMIT {
                let (x, y) = d[j];
                if horiz && y == 0 {
                    args.push(x);
                } else if !horiz && x == 0 {
                    args.push(y);
                } else {
                    break;
                }
                horiz = !horiz;
                j += 1;
            }
            cs_emit(out, &args, if start_h { Op::Hlineto } else { Op::Vlineto });
            i = j;
        } else {
            let mut args = Vec::new();
            let mut j = i;
            while j < d.len() && args.len() + 2 <= STACK_LIMIT && d[j].0 != 0 && d[j].1 != 0 {
                args.extend([d[j].0, d[j].1]);
                j += 1;
            }
            cs_emit(out, &args, Op::Rlineto);
            i = j;
        }
    }
}

/// Emit a run of curves (deltas `[dx1 dy1 dx2 dy2 dx3 dy3]`) using the most compact
/// of `hhcurveto`, `vvcurveto`, `hvcurveto`, `vhcurveto` and `rrcurveto`.
fn emit_curves(out: &mut Vec<u8>, cv: &[[i32; 6]]) {
    let plain_hh = |c: &[i32; 6]| c[1] == 0 && c[5] == 0;
    let plain_vv = |c: &[i32; 6]| c[0] == 0 && c[4] == 0;
    let mut i = 0;
    while i < cv.len() {
        let [dx1, dy1, _, _, dx3, dy3] = cv[i];
        let mut args: Vec<i32> = Vec::new();
        let mut j = i;
        let op;
        if plain_hh(&cv[i]) || (dy1 != 0 && dx1 != 0 && dy3 == 0) {
            // hhcurveto: [dy1?] {dx1 dx2 dy2 dx3}+
            op = Op::Hhcurveto;
            if dy1 != 0 {
                args.push(dy1);
            }
            let c = cv[j];
            args.extend([c[0], c[2], c[3], c[4]]);
            j += 1;
            while j < cv.len() && plain_hh(&cv[j]) && args.len() + 4 <= STACK_LIMIT {
                let c = cv[j];
                args.extend([c[0], c[2], c[3], c[4]]);
                j += 1;
            }
        } else if plain_vv(&cv[i]) || (dy1 != 0 && dx1 != 0 && dx3 == 0) {
            // vvcurveto: [dx1?] {dy1 dx2 dy2 dy3}+
            op = Op::Vvcurveto;
            if dx1 != 0 {
                args.push(dx1);
            }
            let c = cv[j];
            args.extend([c[1], c[2], c[3], c[5]]);
            j += 1;
            while j < cv.len() && plain_vv(&cv[j]) && args.len() + 4 <= STACK_LIMIT {
                let c = cv[j];
                args.extend([c[1], c[2], c[3], c[5]]);
                j += 1;
            }
        } else if dy1 == 0 || dx1 == 0 {
            // hvcurveto / vhcurveto: alternating tangent directions.
            let start_h = dy1 == 0;
            op = if start_h { Op::Hvcurveto } else { Op::Vhcurveto };
            let mut h = start_h;
            while j < cv.len() {
                let c = cv[j];
                let start_ok = if h { c[1] == 0 } else { c[0] == 0 };
                if !start_ok || (j > i && (plain_hh(&c) || plain_vv(&c))) {
                    break;
                }
                let end_plain = if h { c[4] == 0 } else { c[5] == 0 };
                let base: [i32; 4] = if h { [c[0], c[2], c[3], c[5]] } else { [c[1], c[2], c[3], c[4]] };
                if end_plain {
                    if args.len() + 4 > STACK_LIMIT {
                        break;
                    }
                    args.extend(base);
                    j += 1;
                    h = !h;
                } else {
                    if args.len() + 5 > STACK_LIMIT {
                        break;
                    }
                    args.extend(base);
                    args.push(if h { c[4] } else { c[5] });
                    j += 1;
                    break;
                }
            }
        } else {
            op = Op::Rrcurveto;
            while j < cv.len() && args.len() + 6 <= STACK_LIMIT {
                let c = cv[j];
                let general = c[0] != 0 && c[1] != 0 && c[4] != 0 && c[5] != 0;
                if j > i && !general {
                    break;
                }
                args.extend(c);
                j += 1;
            }
        }
        debug_assert!(j > i);
        cs_emit(out, &args, op);
        i = j;
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
pub(crate) mod roundtrip_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::BezPath;

    #[test]
    fn standard_string_table_is_complete() {
        assert_eq!(STANDARD_STRINGS.len(), FIRST_CUSTOM_SID);
        assert_eq!(STANDARD_STRINGS[0], ".notdef");
        assert_eq!(STANDARD_STRINGS[34], "A");
        assert_eq!(STANDARD_STRINGS[390], "Semibold");
    }

    fn num(v: i32) -> Vec<u8> {
        let mut o = Vec::new();
        cs_num(&mut o, v);
        o
    }

    #[test]
    fn charstring_number_encoding() {
        assert_eq!(num(0), [139]);
        assert_eq!(num(107), [246]);
        assert_eq!(num(-107), [32]);
        assert_eq!(num(108), [247, 0]);
        assert_eq!(num(1131), [250, 255]);
        assert_eq!(num(-108), [251, 0]);
        assert_eq!(num(-1131), [254, 255]);
        assert_eq!(num(1132), [28, 0x04, 0x6c]);
        assert_eq!(num(-1132), [28, 0xfb, 0x94]);
        assert_eq!(num(32767), [28, 0x7f, 0xff]);
        assert_eq!(num(-32768), [28, 0x80, 0x00]);
    }

    #[test]
    fn dict_number_encoding() {
        let mut o = Vec::new();
        dict_int(&mut o, 100000);
        assert_eq!(o, [29, 0, 1, 0x86, 0xa0]);
        o.clear();
        dict_int(&mut o, -5);
        assert_eq!(o, [134]);
        o.clear();
        dict_int5(&mut o, 7);
        assert_eq!(o, [29, 0, 0, 0, 7]);
    }

    #[test]
    fn dict_real_encoding() {
        let mut o = Vec::new();
        dict_real(&mut o, 0.001);
        // 1e-3 => 1 c 3 f
        assert_eq!(o, [30, 0x1c, 0x3f]);
        o.clear();
        dict_real(&mut o, -2.5);
        // -2.5e0 => e 2 a 5 b 0 f f
        assert_eq!(o, [30, 0xe2, 0xa5, 0xb0, 0xff]);
        o.clear();
        dict_real(&mut o, 0.0);
        assert_eq!(o, [30, 0x0b, 0x0f]);
    }

    #[test]
    fn index_encoding() {
        assert_eq!(write_index(&[]).unwrap(), [0, 0]);
        assert_eq!(write_index(&[b"ab".to_vec(), b"c".to_vec()]).unwrap(), [0, 2, 1, 1, 3, 4, b'a', b'b', b'c']);
        // Large payload forces a 2-byte offset size.
        let idx = write_index(&[vec![0u8; 300]]).unwrap();
        assert_eq!(&idx[..7], &[0, 1, 2, 0, 1, 0x01, 0x2d]);
        assert_eq!(idx.len(), 7 + 300);
        // 3-byte offsets.
        let idx = write_index(&[vec![0u8; 70_000]]).unwrap();
        assert_eq!(idx[2], 3);
    }

    #[test]
    fn charset_format_selection() {
        // Consecutive SIDs: a range format wins.
        let sids: Vec<u16> = (34..60).collect();
        let cs = write_charset(&sids);
        assert_eq!(cs, [1, 0, 34, 25]);
        // 300 consecutive: format 2 (1 range of 4 bytes) beats format 1 (2 ranges).
        let sids: Vec<u16> = (391..691).collect();
        let cs = write_charset(&sids);
        assert_eq!(cs[0], 2);
        assert_eq!(cs.len(), 5);
        // Scattered SIDs: format 0.
        let cs = write_charset(&[40, 50, 60]);
        assert_eq!(cs, [0, 0, 40, 0, 50, 0, 60]);
        // Only .notdef.
        assert_eq!(write_charset(&[]), [0]);
    }

    #[test]
    fn width_selection_prefers_common_width() {
        let mut w = vec![500u16; 50];
        w.extend([520, 480, 610, 700]);
        let (d, n) = choose_widths(&w);
        assert_eq!(d, 500);
        // The spread (220) exceeds one byte's range (214): at most one width needs two bytes.
        let long = [520, 480, 610, 700].iter().filter(|x| int_len(**x - n) > 1).count();
        assert!(long <= 1, "nominal {n}");
        assert_eq!(choose_widths(&[]), (0, 0));
        assert_eq!(choose_widths(&[600]), (600, 600));
    }

    fn contour(start: Pt, segs: Vec<Seg>) -> Contour {
        Contour { start, segs }
    }

    #[test]
    fn square_uses_hv_lineto_and_default_width() {
        // Three lines; closing line implicit. Starting at (0,0) from origin => hmoveto 0.
        let c = contour((0, 0), vec![Seg::Line((100, 0)), Seg::Line((100, 100)), Seg::Line((0, 100))]);
        let cs = charstring(&[c], None);
        let mut e = Vec::new();
        cs_emit(&mut e, &[0], Op::Hmoveto);
        cs_emit(&mut e, &[100, 100, -100], Op::Hlineto);
        e.push(14);
        assert_eq!(cs, e);
    }

    #[test]
    fn width_goes_on_first_moveto_or_endchar() {
        let c = contour((10, 20), vec![Seg::Line((110, 20)), Seg::Line((110, 120))]);
        let cs = charstring(&[c], Some(-30));
        let mut e = Vec::new();
        cs_emit(&mut e, &[-30, 10, 20], Op::Rmoveto);
        cs_emit(&mut e, &[100, 100], Op::Hlineto);
        e.push(14);
        assert_eq!(cs, e);
        // Empty glyph with explicit width.
        assert_eq!(charstring(&[], Some(5)), [num(5), vec![14]].concat());
        // Empty glyph at default width is a bare endchar.
        assert_eq!(charstring(&[], None), [14]);
    }

    #[test]
    fn second_moveto_is_relative_to_last_point_not_start() {
        let a = contour((0, 0), vec![Seg::Line((100, 0)), Seg::Line((100, 100))]);
        let b = contour((300, 300), vec![Seg::Line((400, 300)), Seg::Line((400, 400))]);
        let cs = charstring(&[a, b], None);
        let mut e = Vec::new();
        cs_emit(&mut e, &[0], Op::Hmoveto);
        cs_emit(&mut e, &[100, 100], Op::Hlineto);
        // current point is (100,100) (implicit close does not move it)
        cs_emit(&mut e, &[200, 200], Op::Rmoveto);
        cs_emit(&mut e, &[100, 100], Op::Hlineto);
        e.push(14);
        assert_eq!(cs, e);
    }

    #[test]
    fn line_operator_selection() {
        let mut o = Vec::new();
        emit_lines(&mut o, &[(5, 7), (3, 9)]);
        let mut e = Vec::new();
        cs_emit(&mut e, &[5, 7, 3, 9], Op::Rlineto);
        assert_eq!(o, e);

        o.clear();
        emit_lines(&mut o, &[(5, 0), (0, 4), (3, 0), (0, -2)]);
        e.clear();
        cs_emit(&mut e, &[5, 4, 3, -2], Op::Hlineto);
        assert_eq!(o, e);

        o.clear();
        emit_lines(&mut o, &[(0, 5), (4, 0), (0, 3)]);
        e.clear();
        cs_emit(&mut e, &[5, 4, 3], Op::Vlineto);
        assert_eq!(o, e);

        // Two horizontals in a row cannot alternate: two operators.
        o.clear();
        emit_lines(&mut o, &[(5, 0), (6, 0)]);
        e.clear();
        cs_emit(&mut e, &[5], Op::Hlineto);
        cs_emit(&mut e, &[6], Op::Hlineto);
        assert_eq!(o, e);
    }

    #[test]
    fn stack_limit_is_respected() {
        let lines: Vec<Pt> = (0..100).map(|i| (i + 1, i + 2)).collect();
        let mut o = Vec::new();
        emit_lines(&mut o, &lines);
        // 200 args at 48 per operator => 5 operators of rlineto.
        assert!(o.iter().filter(|b| **b == 5).count() >= 5);
        let curves: Vec<[i32; 6]> = (0..40).map(|i| [i + 1, i + 2, 3, 4, 5, 6]).collect();
        o.clear();
        emit_curves(&mut o, &curves);
        // 8 curves per rrcurveto => 5 operators.
        assert_eq!(o.iter().filter(|b| **b == 8).count(), 5);
    }

    #[test]
    fn curve_operator_selection() {
        let mut o = Vec::new();
        let mut e = Vec::new();
        // hhcurveto: dy1 = dy3 = 0
        emit_curves(&mut o, &[[10, 0, 20, 30, 40, 0]]);
        cs_emit(&mut e, &[10, 20, 30, 40], Op::Hhcurveto);
        assert_eq!(o, e);
        // hhcurveto with leading dy1
        o.clear();
        e.clear();
        emit_curves(&mut o, &[[10, 5, 20, 30, 40, 0]]);
        cs_emit(&mut e, &[5, 10, 20, 30, 40], Op::Hhcurveto);
        assert_eq!(o, e);
        // vvcurveto
        o.clear();
        e.clear();
        emit_curves(&mut o, &[[0, 10, 20, 30, 0, 40]]);
        cs_emit(&mut e, &[10, 20, 30, 40], Op::Vvcurveto);
        assert_eq!(o, e);
        // vvcurveto with leading dx1
        o.clear();
        e.clear();
        emit_curves(&mut o, &[[7, 10, 20, 30, 0, 40]]);
        cs_emit(&mut e, &[7, 10, 20, 30, 40], Op::Vvcurveto);
        assert_eq!(o, e);
        // hvcurveto then vhcurveto chain: (dx1 0)(dx2 dy2)(0 dy3) then (0 dy)(dx dy)(dx 0)
        o.clear();
        e.clear();
        emit_curves(&mut o, &[[10, 0, 20, 30, 0, 40], [0, 11, 21, 31, 41, 0]]);
        cs_emit(&mut e, &[10, 20, 30, 40, 11, 21, 31, 41], Op::Hvcurveto);
        assert_eq!(o, e);
        // vhcurveto start
        o.clear();
        e.clear();
        emit_curves(&mut o, &[[0, 10, 20, 30, 40, 0]]);
        cs_emit(&mut e, &[10, 20, 30, 40], Op::Vhcurveto);
        assert_eq!(o, e);
        // hvcurveto with trailing extra (end not axis aligned)
        o.clear();
        e.clear();
        emit_curves(&mut o, &[[10, 0, 20, 30, 5, 40]]);
        cs_emit(&mut e, &[10, 20, 30, 40, 5], Op::Hvcurveto);
        assert_eq!(o, e);
        // General curve
        o.clear();
        e.clear();
        emit_curves(&mut o, &[[1, 2, 3, 4, 5, 6]]);
        cs_emit(&mut e, &[1, 2, 3, 4, 5, 6], Op::Rrcurveto);
        assert_eq!(o, e);
    }

    #[test]
    fn closing_line_is_dropped_and_direction_reversed() {
        // Clockwise square (y-up) as an explicitly closed path.
        let mut p = BezPath::new();
        p.move_to((0.0, 0.0));
        p.line_to((0.0, 100.0));
        p.line_to((100.0, 100.0));
        p.line_to((100.0, 0.0));
        p.line_to((0.0, 0.0));
        p.close_path();
        let fwd = contours_of(&p, false, "t").unwrap();
        assert_eq!(fwd[0].segs, vec![Seg::Line((0, 100)), Seg::Line((100, 100)), Seg::Line((100, 0))]);
        let rev = contours_of(&p, true, "t").unwrap();
        assert_eq!(rev[0].start, (0, 0));
        assert_eq!(rev[0].segs, vec![Seg::Line((100, 0)), Seg::Line((100, 100)), Seg::Line((0, 100))]);
        assert!(signed_area(&rev[0]) > 0.0, "outer contour must be counter-clockwise");
        assert!(signed_area(&fwd[0]) < 0.0);
    }

    pub(super) fn signed_area(c: &Contour) -> f64 {
        let mut pts = vec![pt_f(c.start)];
        pts.extend(c.segs.iter().map(|g| pt_f(g.end())));
        let mut a = 0.0;
        for i in 0..pts.len() {
            let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
            a += p.x * q.y - q.x * p.y;
        }
        a / 2.0
    }

    #[test]
    fn quadratic_is_raised_to_cubic() {
        let mut p = BezPath::new();
        p.move_to((0.0, 0.0));
        p.quad_to((300.0, 300.0), (600.0, 0.0));
        p.close_path();
        let c = contours_of(&p, false, "t").unwrap();
        assert_eq!(c[0].segs, vec![Seg::Curve((200, 200), (400, 200), (600, 0))]);
    }

    #[test]
    fn degenerate_contours_are_dropped() {
        let mut p = BezPath::new();
        p.move_to((0.0, 0.0));
        p.line_to((50.0, 50.0));
        p.close_path();
        p.move_to((10.0, 10.0));
        p.close_path();
        assert!(contours_of(&p, true, "t").unwrap().is_empty());
    }

    #[test]
    fn out_of_range_coordinates_are_errors() {
        let mut p = BezPath::new();
        p.move_to((0.0, 0.0));
        p.line_to((1.0e6, 0.0));
        p.line_to((0.0, 10.0));
        p.close_path();
        assert!(contours_of(&p, true, "big").is_err());
        let mut p = BezPath::new();
        p.move_to((f64::NAN, 0.0));
        p.line_to((1.0, 0.0));
        assert!(contours_of(&p, true, "nan").is_err());
    }

    #[test]
    fn ascii_clean_transliterates() {
        assert_eq!(ascii_clean("\u{a9} 2026 \u{e9}"), "(c) 2026 ?");
    }

    pub(super) fn test_font(upem: u16) -> Font {
        use myfonty_model::{FontMetrics, FontNames, GlyphKind, StyleConfig};
        let notdef = Glyph {
            name: ".notdef".into(),
            codepoints: vec![],
            ligature: None,
            feature: None,
            alternate_of: None,
            outline: BezPath::new(),
            advance: 500,
            kind: GlyphKind::Generated,
            source: None,
        };
        Font {
            kerning: Vec::new(),
            variation: None,
            names: FontNames::default(),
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
            glyphs: vec![notdef],
            timestamp: 0,
        }
    }

    #[test]
    fn encode_cff_structure_for_notdef_only_font() {
        let f = test_font(1000);
        let cff = encode_cff(&f).unwrap();
        assert_eq!(&cff[..4], &[1, 0, 4, 4]);
        // Name INDEX directly after the header: one entry "MyFont-Regular".
        assert_eq!(&cff[4..7], &[0, 1, 1]);
        assert!(cff.windows(14).any(|w| w == b"MyFont-Regular"));
    }

    #[test]
    fn font_matrix_only_for_non_1000_upem() {
        let one = encode_cff(&test_font(1000)).unwrap();
        let two = encode_cff(&test_font(2048)).unwrap();
        // FontMatrix operator is 12 7; only present when upem != 1000.
        let has_matrix = |b: &[u8]| b.windows(2).any(|w| w == [12, 7]);
        assert!(!has_matrix(&one));
        assert!(has_matrix(&two));
    }
}
