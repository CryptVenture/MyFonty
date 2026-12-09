//! WOFF2 table transforms (<https://www.w3.org/TR/WOFF2/#transforms>):
//!
//! * `glyf`/`loca` transform version 0: the glyph outlines are split into seven homogeneous
//!   streams (contour counts, point counts, flags, triplet-coded coordinates, composite data,
//!   bounding boxes, instructions) and `loca` is dropped (rebuilt by the decoder).
//! * `hmtx` transform version 1: left side bearings that equal the glyph `xMin` are omitted.

use myfonty_model::{Error, Result};

use crate::sfnt_reader::{be16, be32, bei16};

fn bad(msg: impl Into<String>) -> Error {
    Error::Build(format!("cannot WOFF2-transform glyf: {}", msg.into()))
}

/// Result of the `glyf`/`loca` transform.
#[derive(Debug)]
pub struct GlyfTransform {
    /// The transformed `glyf` table (the transformed `loca` is empty).
    pub data: Vec<u8>,
    /// `indexFormat` stored in the stream (0 = short loca, 1 = long loca).
    pub index_format: u16,
    /// Per-glyph `xMin` as the decoder will reconstruct it (0 for empty glyphs); used by `hmtx`.
    pub x_mins: Vec<i16>,
}

// ---------- variable-length integer encodings ----------

/// `255UInt16` (WOFF2 §6.1.2).
pub fn write_255u16(out: &mut Vec<u8>, v: u16) {
    match v {
        0..=252 => out.push(v as u8),
        253..=505 => out.extend_from_slice(&[255, (v - 253) as u8]),
        506..=761 => out.extend_from_slice(&[254, (v - 506) as u8]),
        _ => {
            out.push(253);
            out.extend_from_slice(&v.to_be_bytes());
        }
    }
}

/// `UIntBase128` (WOFF2 §6.1.1).
pub fn write_base128(out: &mut Vec<u8>, v: u32) {
    let mut groups = [0u8; 5];
    let mut n = 0;
    let mut rest = v;
    loop {
        groups[n] = (rest & 0x7F) as u8;
        n += 1;
        rest >>= 7;
        if rest == 0 {
            break;
        }
    }
    for i in (0..n).rev() {
        out.push(groups[i] | if i > 0 { 0x80 } else { 0 });
    }
}

/// Append the triplet encoding (WOFF2 §5.2) of one point delta; returns the flag byte.
pub fn write_triplet(data: &mut Vec<u8>, dx: i32, dy: i32, on_curve: bool) -> u8 {
    let (ax, ay) = (dx.unsigned_abs(), dy.unsigned_abs());
    let on = if on_curve { 0u32 } else { 128 };
    let xs = u32::from(dx >= 0);
    let ys = u32::from(dy >= 0);
    let xy = xs + 2 * ys;
    let flag;
    if dx == 0 && ay < 1280 {
        flag = on + ((ay & 0xF00) >> 7) + ys;
        data.push((ay & 0xFF) as u8);
    } else if dy == 0 && ax < 1280 {
        flag = on + 10 + ((ax & 0xF00) >> 7) + xs;
        data.push((ax & 0xFF) as u8);
    } else if ax >= 1 && ay >= 1 && ax < 65 && ay < 65 {
        flag = on + 20 + ((ax - 1) & 0x30) + (((ay - 1) & 0x30) >> 2) + xy;
        data.push(((((ax - 1) & 0xF) << 4) | ((ay - 1) & 0xF)) as u8);
    } else if ax >= 1 && ay >= 1 && ax < 769 && ay < 769 {
        flag = on + 84 + 12 * (((ax - 1) & 0x300) >> 8) + (((ay - 1) & 0x300) >> 6) + xy;
        data.push(((ax - 1) & 0xFF) as u8);
        data.push(((ay - 1) & 0xFF) as u8);
    } else if ax < 4096 && ay < 4096 {
        flag = on + 120 + xy;
        data.push((ax >> 4) as u8);
        data.push((((ax & 0xF) << 4) | (ay >> 8)) as u8);
        data.push((ay & 0xFF) as u8);
    } else {
        flag = on + 124 + xy;
        data.push((ax >> 8) as u8);
        data.push((ax & 0xFF) as u8);
        data.push((ay >> 8) as u8);
        data.push((ay & 0xFF) as u8);
    }
    flag as u8
}

// ---------- glyf parsing ----------

struct Cursor<'a> {
    d: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(d: &'a [u8], pos: usize) -> Self {
        Self { d, pos }
    }
    fn u8(&mut self) -> Result<u8> {
        let b = *self.d.get(self.pos).ok_or_else(|| bad("truncated glyph"))?;
        self.pos += 1;
        Ok(b)
    }
    fn u16(&mut self) -> Result<u16> {
        let v = be16(self.d, self.pos).ok_or_else(|| bad("truncated glyph"))?;
        self.pos += 2;
        Ok(v)
    }
    fn i16(&mut self) -> Result<i16> {
        self.u16().map(|v| v as i16)
    }
    fn bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        let s = self
            .d
            .get(self.pos..self.pos.checked_add(n).ok_or_else(|| bad("truncated glyph"))?)
            .ok_or_else(|| bad("truncated glyph"))?;
        self.pos += n;
        Ok(s)
    }
}

#[derive(Default)]
struct Streams {
    n_contour: Vec<u8>,
    n_points: Vec<u8>,
    flags: Vec<u8>,
    glyph: Vec<u8>,
    composite: Vec<u8>,
    bbox_bits: Vec<u8>,
    bbox: Vec<u8>,
    instructions: Vec<u8>,
    overlap_bits: Vec<u8>,
    any_overlap: bool,
}

const ARG_WORDS: u16 = 0x0001;
const HAVE_SCALE: u16 = 0x0008;
const MORE: u16 = 0x0020;
const HAVE_XY_SCALE: u16 = 0x0040;
const HAVE_2X2: u16 = 0x0080;
const HAVE_INSTR: u16 = 0x0100;

/// Number of glyph/loca entries; returns offsets of each glyph in `glyf`.
fn glyph_ranges(glyf: &[u8], loca: &[u8], num_glyphs: usize, short: bool) -> Result<Vec<(usize, usize)>> {
    let entry = if short { 2 } else { 4 };
    if loca.len() < (num_glyphs + 1) * entry {
        return Err(bad(format!(
            "loca has {} bytes, need {} for {num_glyphs} glyphs",
            loca.len(),
            (num_glyphs + 1) * entry
        )));
    }
    let off = |i: usize| -> usize {
        if short { usize::from(be16(loca, i * 2).unwrap_or(0)) * 2 } else { be32(loca, i * 4).unwrap_or(0) as usize }
    };
    let mut v = Vec::with_capacity(num_glyphs);
    for g in 0..num_glyphs {
        let (s, e) = (off(g), off(g + 1));
        if e < s || e > glyf.len() {
            return Err(bad(format!(
                "loca entry for glyph {g} is out of order or beyond glyf ({s}..{e}, glyf is {})",
                glyf.len()
            )));
        }
        v.push((s, e));
    }
    Ok(v)
}

/// Transform `glyf` (and implicitly `loca`) per WOFF2 transform version 0.
pub fn transform_glyf(glyf: &[u8], loca: &[u8], num_glyphs: usize, src_index_format: u16) -> Result<GlyfTransform> {
    if num_glyphs > 0xFFFF {
        return Err(bad("more than 65535 glyphs"));
    }
    let ranges = glyph_ranges(glyf, loca, num_glyphs, src_index_format == 0)?;
    let mut s = Streams::default();
    let mut x_mins = Vec::with_capacity(num_glyphs);
    s.bbox_bits = vec![0; 4 * num_glyphs.div_ceil(32)];
    s.overlap_bits = vec![0; num_glyphs.div_ceil(8)];

    for (gid, &(start, end)) in ranges.iter().enumerate() {
        let g = &glyf[start..end];
        let mut c = Cursor::new(g, 0);
        if g.is_empty() {
            s.n_contour.extend_from_slice(&0i16.to_be_bytes());
            x_mins.push(0);
            continue;
        }
        let n = c.i16().map_err(|_| bad(format!("glyph {gid} shorter than its 10-byte header")))?;
        let bbox = [c.i16()?, c.i16()?, c.i16()?, c.i16()?];
        match n {
            0 => {
                // Header-only glyph: indistinguishable from an empty glyph once decoded.
                s.n_contour.extend_from_slice(&0i16.to_be_bytes());
                x_mins.push(0);
            }
            1.. => {
                simple_glyph(&mut s, &mut c, gid, n as usize, bbox)?;
                x_mins.push(bbox[0]);
            }
            -1 => {
                composite_glyph(&mut s, &mut c, gid, bbox)?;
                x_mins.push(bbox[0]);
            }
            _ => return Err(bad(format!("glyph {gid} has invalid contour count {n}"))),
        }
    }

    // The decoder rebuilds `loca` in this format and checks the result against the stored
    // `loca` origLength, so it must be the source format.
    let index_format = u16::from(src_index_format != 0);

    let mut out = Vec::new();
    let option_flags: u16 = u16::from(s.any_overlap);
    out.extend_from_slice(&0u16.to_be_bytes()); // reserved
    out.extend_from_slice(&option_flags.to_be_bytes());
    out.extend_from_slice(&(num_glyphs as u16).to_be_bytes());
    out.extend_from_slice(&index_format.to_be_bytes());
    let bbox_stream_len = s.bbox_bits.len() + s.bbox.len();
    for len in [
        s.n_contour.len(),
        s.n_points.len(),
        s.flags.len(),
        s.glyph.len(),
        s.composite.len(),
        bbox_stream_len,
        s.instructions.len(),
    ] {
        out.extend_from_slice(&u32::try_from(len).map_err(|_| bad("stream larger than 4 GiB"))?.to_be_bytes());
    }
    for part in [&s.n_contour, &s.n_points, &s.flags, &s.glyph, &s.composite, &s.bbox_bits, &s.bbox, &s.instructions] {
        out.extend_from_slice(part);
    }
    if s.any_overlap {
        out.extend_from_slice(&s.overlap_bits);
    }
    Ok(GlyfTransform { data: out, index_format, x_mins })
}

fn simple_glyph(s: &mut Streams, c: &mut Cursor<'_>, gid: usize, n_contours: usize, bbox: [i16; 4]) -> Result<()> {
    let mut end_pts = Vec::with_capacity(n_contours);
    for _ in 0..n_contours {
        end_pts.push(usize::from(c.u16()?));
    }
    let mut prev_end: i64 = -1;
    for &e in &end_pts {
        if (e as i64) < prev_end {
            return Err(bad(format!("glyph {gid}: endPtsOfContours not ascending")));
        }
        prev_end = e as i64;
    }
    let n_points = prev_end as usize + 1;
    let instr_len = usize::from(c.u16()?);
    let instructions = c.bytes(instr_len)?;

    let mut flags = Vec::with_capacity(n_points);
    while flags.len() < n_points {
        let f = c.u8()?;
        flags.push(f);
        if f & 0x08 != 0 {
            let repeat = c.u8()?;
            for _ in 0..repeat {
                if flags.len() < n_points {
                    flags.push(f);
                } else {
                    return Err(bad(format!("glyph {gid}: flag repeat overruns the point count")));
                }
            }
        }
    }
    let mut xs = Vec::with_capacity(n_points);
    let mut cur = 0i32;
    for &f in &flags {
        let d = if f & 0x02 != 0 {
            let v = i32::from(c.u8()?);
            if f & 0x10 != 0 { v } else { -v }
        } else if f & 0x10 != 0 {
            0
        } else {
            i32::from(c.i16()?)
        };
        cur += d;
        xs.push(cur);
    }
    let mut ys = Vec::with_capacity(n_points);
    cur = 0;
    for &f in &flags {
        let d = if f & 0x04 != 0 {
            let v = i32::from(c.u8()?);
            if f & 0x20 != 0 { v } else { -v }
        } else if f & 0x20 != 0 {
            0
        } else {
            i32::from(c.i16()?)
        };
        cur += d;
        ys.push(cur);
    }
    if xs.iter().chain(&ys).any(|v| i16::try_from(*v).is_err()) {
        return Err(bad(format!("glyph {gid}: coordinate outside the 16-bit range")));
    }

    s.n_contour.extend_from_slice(&(n_contours as i16).to_be_bytes());
    let mut last = -1i64;
    for &e in &end_pts {
        write_255u16(&mut s.n_points, (e as i64 - last) as u16);
        last = e as i64;
    }
    let (mut px, mut py) = (0i32, 0i32);
    for i in 0..n_points {
        let flag = write_triplet(&mut s.glyph, xs[i] - px, ys[i] - py, flags[i] & 1 != 0);
        s.flags.push(flag);
        (px, py) = (xs[i], ys[i]);
    }
    write_255u16(&mut s.glyph, instr_len as u16);
    s.instructions.extend_from_slice(instructions);

    if flags.first().is_some_and(|f| f & 0x40 != 0) {
        s.any_overlap = true;
        s.overlap_bits[gid / 8] |= 0x80 >> (gid % 8);
    }
    let computed = if n_points == 0 {
        [0; 4]
    } else {
        let min = |v: &[i32]| v.iter().copied().min().unwrap_or(0) as i16;
        let max = |v: &[i32]| v.iter().copied().max().unwrap_or(0) as i16;
        [min(&xs), min(&ys), max(&xs), max(&ys)]
    };
    if computed != bbox {
        set_explicit_bbox(s, gid, bbox);
    }
    Ok(())
}

fn set_explicit_bbox(s: &mut Streams, gid: usize, bbox: [i16; 4]) {
    s.bbox_bits[gid / 8] |= 0x80 >> (gid % 8);
    for v in bbox {
        s.bbox.extend_from_slice(&v.to_be_bytes());
    }
}

fn composite_glyph(s: &mut Streams, c: &mut Cursor<'_>, gid: usize, bbox: [i16; 4]) -> Result<()> {
    let start = c.pos;
    let mut have_instr = false;
    loop {
        let flags = c.u16()?;
        c.u16()?; // component glyph index
        c.bytes(if flags & ARG_WORDS != 0 { 4 } else { 2 })?;
        if flags & HAVE_SCALE != 0 {
            c.bytes(2)?;
        } else if flags & HAVE_XY_SCALE != 0 {
            c.bytes(4)?;
        } else if flags & HAVE_2X2 != 0 {
            c.bytes(8)?;
        }
        have_instr |= flags & HAVE_INSTR != 0;
        if flags & MORE == 0 {
            break;
        }
    }
    s.n_contour.extend_from_slice(&(-1i16).to_be_bytes());
    s.composite.extend_from_slice(&c.d[start..c.pos]);
    if have_instr {
        let len = usize::from(c.u16()?);
        let instr = c.bytes(len)?;
        write_255u16(&mut s.glyph, len as u16);
        s.instructions.extend_from_slice(instr);
    }
    set_explicit_bbox(s, gid, bbox);
    Ok(())
}

// ---------- hmtx ----------

/// Transform `hmtx` (version 1) when the left side bearings are predictable from `glyf`.
/// Returns `None` when nothing can be omitted or the table is not in the canonical shape.
pub fn transform_hmtx(hmtx: &[u8], num_h_metrics: usize, x_mins: &[i16]) -> Option<Vec<u8>> {
    let num_glyphs = x_mins.len();
    if num_h_metrics == 0 || num_h_metrics > num_glyphs {
        return None;
    }
    if hmtx.len() != num_h_metrics * 4 + (num_glyphs - num_h_metrics) * 2 {
        return None;
    }
    let advance = |i: usize| be16(hmtx, i * 4).unwrap_or(0);
    let lsb_prop = |i: usize| bei16(hmtx, i * 4 + 2).unwrap_or(0);
    let lsb_mono = |i: usize| bei16(hmtx, num_h_metrics * 4 + (i - num_h_metrics) * 2).unwrap_or(0);

    let prop_ok = (0..num_h_metrics).all(|i| lsb_prop(i) == x_mins[i]);
    let mono_ok = (num_h_metrics..num_glyphs).all(|i| lsb_mono(i) == x_mins[i]);
    let flags = u8::from(prop_ok) | (u8::from(mono_ok && num_glyphs > num_h_metrics) << 1);
    if flags == 0 {
        return None;
    }
    let mut out = vec![flags];
    for i in 0..num_h_metrics {
        out.extend_from_slice(&advance(i).to_be_bytes());
    }
    if !prop_ok {
        for i in 0..num_h_metrics {
            out.extend_from_slice(&lsb_prop(i).to_be_bytes());
        }
    }
    if flags & 2 == 0 {
        for i in num_h_metrics..num_glyphs {
            out.extend_from_slice(&lsb_mono(i).to_be_bytes());
        }
    }
    Some(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::sfnt_reader::{Sfnt, testutil::*};

    // ----- reference decoder (mirrors the WOFF2 spec / reference implementation) -----

    pub fn read_255u16(d: &[u8], p: &mut usize) -> u16 {
        let b = d[*p];
        *p += 1;
        match b {
            253 => {
                let v = u16::from_be_bytes([d[*p], d[*p + 1]]);
                *p += 2;
                v
            }
            255 => {
                let v = 253 + u16::from(d[*p]);
                *p += 1;
                v
            }
            254 => {
                let v = 506 + u16::from(d[*p]);
                *p += 1;
                v
            }
            _ => u16::from(b),
        }
    }

    fn with_sign(flag: u8, v: i32) -> i32 {
        if flag & 1 != 0 { v } else { -v }
    }

    /// Returns `(dx, dy, on_curve, bytes consumed)`.
    pub fn decode_triplet(flag: u8, d: &[u8]) -> (i32, i32, bool, usize) {
        let on = flag >> 7 == 0;
        let f = flag & 0x7F;
        let b = |i: usize| i32::from(d[i]);
        let (dx, dy, n) = if f < 10 {
            (0, with_sign(f, ((i32::from(f) & 14) << 7) + b(0)), 1)
        } else if f < 20 {
            (with_sign(f, (((i32::from(f) - 10) & 14) << 7) + b(0)), 0, 1)
        } else if f < 84 {
            let b0 = i32::from(f) - 20;
            (with_sign(f, 1 + (b0 & 0x30) + (b(0) >> 4)), with_sign(f >> 1, 1 + ((b0 & 0x0C) << 2) + (b(0) & 0x0F)), 1)
        } else if f < 120 {
            let b0 = i32::from(f) - 84;
            (with_sign(f, 1 + ((b0 / 12) << 8) + b(0)), with_sign(f >> 1, 1 + (((b0 % 12) >> 2) << 8) + b(1)), 2)
        } else if f < 124 {
            (with_sign(f, (b(0) << 4) + (b(1) >> 4)), with_sign(f >> 1, ((b(1) & 0x0F) << 8) + b(2)), 3)
        } else {
            (with_sign(f, (b(0) << 8) + b(1)), with_sign(f >> 1, (b(2) << 8) + b(3)), 4)
        };
        (dx, dy, on, n)
    }

    /// Reconstruct `(glyf, loca)` from a transformed glyf stream (long loca output).
    pub fn reconstruct(t: &[u8]) -> (Vec<u8>, Vec<u32>) {
        let u32at = |o: usize| u32::from_be_bytes(t[o..o + 4].try_into().unwrap()) as usize;
        let option_flags = u16::from_be_bytes([t[2], t[3]]);
        let num_glyphs = usize::from(u16::from_be_bytes([t[4], t[5]]));
        let sizes: Vec<usize> = (0..7).map(|i| u32at(8 + 4 * i)).collect();
        let mut off = 36;
        let mut slice = |n: usize| {
            let s = &t[off..off + n];
            off += n;
            s
        };
        let n_contour = slice(sizes[0]);
        let n_points = slice(sizes[1]);
        let flags = slice(sizes[2]);
        let glyph = slice(sizes[3]);
        let composite = slice(sizes[4]);
        let bbox_all = slice(sizes[5]);
        let instr = slice(sizes[6]);
        let overlap = if option_flags & 1 != 0 { slice(num_glyphs.div_ceil(8)) } else { &[][..] };
        let bbox_bits_len = 4 * num_glyphs.div_ceil(32);
        let (bbox_bits, bbox) = bbox_all.split_at(bbox_bits_len);

        let (mut np, mut fp, mut gp, mut cp, mut bp, mut ip) = (0, 0, 0, 0, 0, 0);
        let mut glyf = Vec::new();
        let mut loca = vec![0u32];
        for g in 0..num_glyphs {
            let n = i16::from_be_bytes([n_contour[g * 2], n_contour[g * 2 + 1]]);
            let has_bbox = bbox_bits[g / 8] & (0x80 >> (g % 8)) != 0;
            let mut rec = Vec::new();
            if n > 0 {
                let mut ends = Vec::new();
                let mut total = 0usize;
                for _ in 0..n {
                    total += usize::from(read_255u16(n_points, &mut np));
                    ends.push((total - 1) as u16);
                }
                let (mut x, mut y) = (0i32, 0i32);
                let mut pts = Vec::new();
                for _ in 0..total {
                    let (dx, dy, on, used) = decode_triplet(flags[fp], &glyph[gp..]);
                    fp += 1;
                    gp += used;
                    x += dx;
                    y += dy;
                    pts.push((x, y, on));
                }
                let ilen = usize::from(read_255u16(glyph, &mut gp));
                let ins = &instr[ip..ip + ilen];
                ip += ilen;
                let bb = if has_bbox {
                    let v: Vec<i16> =
                        (0..4).map(|k| i16::from_be_bytes([bbox[bp + 2 * k], bbox[bp + 2 * k + 1]])).collect();
                    bp += 8;
                    v
                } else {
                    vec![
                        pts.iter().map(|p| p.0).min().unwrap() as i16,
                        pts.iter().map(|p| p.1).min().unwrap() as i16,
                        pts.iter().map(|p| p.0).max().unwrap() as i16,
                        pts.iter().map(|p| p.1).max().unwrap() as i16,
                    ]
                };
                rec.extend_from_slice(&n.to_be_bytes());
                for v in bb {
                    rec.extend_from_slice(&v.to_be_bytes());
                }
                for e in ends {
                    rec.extend_from_slice(&e.to_be_bytes());
                }
                rec.extend_from_slice(&(ilen as u16).to_be_bytes());
                rec.extend_from_slice(ins);
                let ov = !overlap.is_empty() && overlap[g / 8] & (0x80 >> (g % 8)) != 0;
                // Long-form flags, always 16-bit deltas.
                for (i, p) in pts.iter().enumerate() {
                    rec.push(u8::from(p.2) | if i == 0 && ov { 0x40 } else { 0 });
                }
                let mut prev = 0;
                for p in &pts {
                    rec.extend_from_slice(&((p.0 - prev) as i16).to_be_bytes());
                    prev = p.0;
                }
                prev = 0;
                for p in &pts {
                    rec.extend_from_slice(&((p.1 - prev) as i16).to_be_bytes());
                    prev = p.1;
                }
            } else if n == -1 {
                let start = cp;
                let mut have_instr = false;
                loop {
                    let fl = u16::from_be_bytes([composite[cp], composite[cp + 1]]);
                    cp += 4 + if fl & ARG_WORDS != 0 { 4 } else { 2 };
                    cp += if fl & HAVE_SCALE != 0 {
                        2
                    } else if fl & HAVE_XY_SCALE != 0 {
                        4
                    } else if fl & HAVE_2X2 != 0 {
                        8
                    } else {
                        0
                    };
                    have_instr |= fl & HAVE_INSTR != 0;
                    if fl & MORE == 0 {
                        break;
                    }
                }
                assert!(has_bbox, "composite glyphs always carry a bbox");
                rec.extend_from_slice(&n.to_be_bytes());
                rec.extend_from_slice(&bbox[bp..bp + 8]);
                bp += 8;
                rec.extend_from_slice(&composite[start..cp]);
                if have_instr {
                    let ilen = usize::from(read_255u16(glyph, &mut gp));
                    rec.extend_from_slice(&(ilen as u16).to_be_bytes());
                    rec.extend_from_slice(&instr[ip..ip + ilen]);
                    ip += ilen;
                }
            } else {
                assert!(!has_bbox);
            }
            while rec.len() % 4 != 0 {
                rec.push(0);
            }
            glyf.extend_from_slice(&rec);
            loca.push(glyf.len() as u32);
        }
        assert_eq!(
            (np, fp, gp, cp, bp, ip),
            (n_points.len(), flags.len(), glyph.len(), composite.len(), bbox.len(), instr.len()),
            "all streams fully consumed"
        );
        (glyf, loca)
    }

    #[test]
    fn base128_and_255u16_encodings() {
        let mut b = Vec::new();
        write_base128(&mut b, 0);
        write_base128(&mut b, 63);
        write_base128(&mut b, 128);
        write_base128(&mut b, 0x1234_5678);
        write_base128(&mut b, u32::MAX);
        assert_eq!(b, [0, 63, 0x81, 0, 0x81, 0x91, 0xD1, 0xAC, 0x78, 0x8F, 0xFF, 0xFF, 0xFF, 0x7F]);
        for v in [0u16, 1, 252, 253, 300, 505, 506, 761, 762, 1000, 65535] {
            let mut o = Vec::new();
            write_255u16(&mut o, v);
            let mut p = 0;
            assert_eq!(read_255u16(&o, &mut p), v, "value {v}");
            assert_eq!(p, o.len());
        }
    }

    #[test]
    fn triplets_roundtrip_exhaustively_around_boundaries() {
        let mags: Vec<i32> = [
            0, 1, 2, 15, 16, 17, 63, 64, 65, 255, 256, 257, 767, 768, 769, 1023, 1279, 1280, 1281, 4095, 4096, 4097,
            30000, 65535,
        ]
        .into_iter()
        .collect();
        for &ax in &mags {
            for &ay in &mags {
                for (sx, sy) in [(1, 1), (-1, 1), (1, -1), (-1, -1)] {
                    for on in [true, false] {
                        let (dx, dy) = (ax * sx, ay * sy);
                        let mut d = Vec::new();
                        let flag = write_triplet(&mut d, dx, dy, on);
                        let (rx, ry, ron, used) = decode_triplet(flag, &d);
                        assert_eq!((rx, ry, ron, used), (dx, dy, on, d.len()), "dx={dx} dy={dy} on={on} flag={flag}");
                    }
                }
            }
        }
    }

    fn tables_of(font: &[u8]) -> (Vec<u8>, Vec<u8>, usize) {
        let s = Sfnt::parse(font).unwrap();
        let n = usize::from(be16(s.table(b"maxp").unwrap(), 4).unwrap());
        (s.table(b"glyf").unwrap().to_vec(), s.table(b"loca").unwrap().to_vec(), n)
    }

    #[test]
    fn glyf_transform_roundtrips_to_identical_outlines() {
        for long in [true, false] {
            let font = sample_font(long, true);
            let (glyf, loca, n) = tables_of(&font);
            let t = transform_glyf(&glyf, &loca, n, u16::from(long)).unwrap();
            let (rebuilt, offsets) = reconstruct(&t.data);
            let ranges = glyph_ranges(&glyf, &loca, n, !long).unwrap();
            assert_eq!(offsets.len(), n + 1);
            for (g, &(s, e)) in ranges.iter().enumerate() {
                // The fixture glyphs use long-form flags / 16-bit deltas, same as the reconstruction.
                assert_eq!(
                    &rebuilt[offsets[g] as usize..offsets[g + 1] as usize],
                    &glyf[s..e],
                    "glyph {g} (long_loca={long})"
                );
            }
            assert!(t.data.len() < glyf.len(), "transform must shrink the long-form fixture");
            assert_eq!(t.x_mins.len(), n);
            assert_eq!(t.x_mins[2], 0);
        }
    }

    #[test]
    fn overlap_flag_is_preserved_through_the_bitmap() {
        let g = glyph_bytes(&simple(vec![vec![(0, 0, true), (100, 0, true), (100, 100, true)]]));
        let mut g2 = g.clone();
        // First point flag lives right after the instruction length; set OVERLAP_SIMPLE (0x40).
        let flag_at = 10 + 2 + 2;
        g2[flag_at] |= 0x40;
        let font = truetype(
            &[glyph_bytes(&simple(vec![vec![(0, 0, true), (9, 9, true), (0, 9, true)]])), g2.clone()],
            true,
            true,
            vec![],
        );
        let (glyf, loca, n) = tables_of(&font);
        let t = transform_glyf(&glyf, &loca, n, 1).unwrap();
        assert_eq!(u16::from_be_bytes([t.data[2], t.data[3]]) & 1, 1);
        let (rebuilt, offs) = reconstruct(&t.data);
        assert_eq!(rebuilt[offs[1] as usize + flag_at] & 0x40, 0x40);
        assert_eq!(rebuilt[offs[0] as usize + flag_at] & 0x40, 0);
    }

    #[test]
    fn index_format_matches_the_source_loca() {
        let font = sample_font(false, true);
        let (glyf, loca, n) = tables_of(&font);
        assert_eq!(transform_glyf(&glyf, &loca, n, 0).unwrap().index_format, 0);
        let (glyf, loca, n) = tables_of(&sample_font(true, true));
        assert_eq!(transform_glyf(&glyf, &loca, n, 1).unwrap().index_format, 1);
    }

    #[test]
    fn malformed_glyf_is_an_error_not_a_panic() {
        let font = sample_font(true, true);
        let (glyf, loca, n) = tables_of(&font);
        // Loca too short.
        assert!(transform_glyf(&glyf, &loca[..8], n, 1).is_err());
        // Truncated glyf data (loca now points past the end).
        assert!(transform_glyf(&glyf[..20], &loca, n, 1).is_err());
        // Corrupt every byte in turn: must never panic.
        for i in 0..glyf.len() {
            let mut g = glyf.clone();
            g[i] ^= 0xFF;
            let _ = transform_glyf(&g, &loca, n, 1);
        }
        // Truncations.
        for cut in 0..glyf.len() {
            let _ = transform_glyf(&glyf[..cut], &loca, n, 1);
        }
    }

    #[test]
    fn hmtx_transform_drops_predictable_lsb() {
        let font = sample_font(true, true);
        let s = Sfnt::parse(&font).unwrap();
        let (glyf, loca, n) = tables_of(&font);
        let t = transform_glyf(&glyf, &loca, n, 1).unwrap();
        let hmtx = s.table(b"hmtx").unwrap();
        let out = transform_hmtx(hmtx, n, &t.x_mins).expect("transformable");
        assert_eq!(out[0], 1, "only the proportional lsb array is omitted");
        assert_eq!(out.len(), 1 + 2 * n);
        // With mismatching lsb the transform is not worthwhile.
        let font2 = sample_font(true, false);
        let s2 = Sfnt::parse(&font2).unwrap();
        assert!(transform_hmtx(s2.table(b"hmtx").unwrap(), n, &t.x_mins).is_none());
        // Non-canonical sizes are left alone.
        assert!(transform_hmtx(&hmtx[..hmtx.len() - 1], n, &t.x_mins).is_none());
        assert!(transform_hmtx(hmtx, 0, &t.x_mins).is_none());
    }

    #[test]
    fn hmtx_transform_with_monospace_tail() {
        // 2 metrics, 4 glyphs: tail lsb array (2 entries) equal to xMin -> flag bit 1.
        let hmtx = [0u8, 100, 0, 5, 0, 100, 0, 6, 0, 7, 0, 8];
        let out = transform_hmtx(&hmtx, 2, &[5, 6, 7, 8]).unwrap();
        assert_eq!(out, [3, 0, 100, 0, 100]);
        let out = transform_hmtx(&hmtx, 2, &[5, 0, 7, 8]).unwrap();
        assert_eq!(out[0], 2);
        assert_eq!(out, [2, 0, 100, 0, 100, 0, 5, 0, 6]);
    }
}
