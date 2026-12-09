//! Minimal, bounds-checked sfnt table-directory reader shared by the WOFF, WOFF2 and EOT
//! encoders. Malformed input is always reported as an `Err`, never a panic.

use myfonty_model::{Error, Result};

/// sfnt version for TrueType outlines.
pub const SFNT_TRUETYPE: u32 = 0x0001_0000;
/// sfnt version `OTTO` (CFF outlines).
pub const SFNT_CFF: u32 = u32::from_be_bytes(*b"OTTO");
/// sfnt version `true` (legacy Apple TrueType).
pub const SFNT_TRUE: u32 = u32::from_be_bytes(*b"true");

/// Largest table count accepted (the directory field is a `u16`; real fonts have < 64).
const MAX_TABLES: usize = 4096;

pub fn err(msg: impl Into<String>) -> Error {
    Error::Build(format!("invalid sfnt: {}", msg.into()))
}

/// One directory record plus a borrowed view of the table bytes.
#[derive(Debug, Clone, Copy)]
pub struct Table<'a> {
    pub tag: [u8; 4],
    pub checksum: u32,
    pub data: &'a [u8],
}

/// A parsed sfnt: flavor and tables sorted by tag (the order required by the sfnt spec).
#[derive(Debug)]
pub struct Sfnt<'a> {
    pub flavor: u32,
    pub tables: Vec<Table<'a>>,
}

impl<'a> Sfnt<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Self> {
        let flavor = be32(data, 0).ok_or_else(|| err("shorter than the 12-byte header"))?;
        if !matches!(flavor, SFNT_TRUETYPE | SFNT_CFF | SFNT_TRUE) {
            return Err(err(format!("unsupported sfnt version 0x{flavor:08X} (collections are not supported)")));
        }
        let num_tables = usize::from(be16(data, 4).ok_or_else(|| err("truncated header"))?);
        if num_tables == 0 || num_tables > MAX_TABLES {
            return Err(err(format!("implausible table count {num_tables}")));
        }
        let mut tables = Vec::with_capacity(num_tables);
        for i in 0..num_tables {
            let rec = 12 + 16 * i;
            let truncated = || err("truncated table directory");
            let mut tag = [0u8; 4];
            tag.copy_from_slice(data.get(rec..rec + 4).ok_or_else(truncated)?);
            let checksum = be32(data, rec + 4).ok_or_else(truncated)?;
            let offset = be32(data, rec + 8).ok_or_else(truncated)? as usize;
            let length = be32(data, rec + 12).ok_or_else(truncated)? as usize;
            let end = offset.checked_add(length).ok_or_else(|| err("table range overflows"))?;
            let body = data.get(offset..end).ok_or_else(|| {
                err(format!("table `{}` ({offset}..{end}) extends beyond the {} byte file", tag_str(&tag), data.len()))
            })?;
            tables.push(Table { tag, checksum, data: body });
        }
        tables.sort_by_key(|t| t.tag);
        if let Some(w) = tables.windows(2).find(|w| w[0].tag == w[1].tag) {
            return Err(err(format!("duplicate table `{}`", tag_str(&w[0].tag))));
        }
        Ok(Self { flavor, tables })
    }

    pub fn table(&self, tag: &[u8; 4]) -> Option<&'a [u8]> {
        self.tables.binary_search_by_key(tag, |t| t.tag).ok().map(|i| self.tables[i].data)
    }

    pub fn is_truetype_outlines(&self) -> bool {
        self.table(b"glyf").is_some()
    }

    /// `head.fontRevision` split into a WOFF-style `(major, minor)` pair; `(0, 0)` without `head`.
    pub fn version_pair(&self) -> (u16, u16) {
        let rev = self.table(b"head").and_then(|h| be32(h, 4)).unwrap_or(0);
        let major = (rev >> 16) as u16;
        let frac = rev & 0xFFFF;
        (major, ((u64::from(frac) * 1000 + 0x8000) >> 16) as u16)
    }

    /// Size of the sfnt reconstructed from this directory (header, directory, padded tables).
    pub fn total_sfnt_size(&self) -> usize {
        12 + 16 * self.tables.len() + self.tables.iter().map(|t| pad4(t.data.len())).sum::<usize>()
    }
}

pub fn tag_str(tag: &[u8; 4]) -> String {
    tag.iter().map(|&b| if (0x20..0x7F).contains(&b) { b as char } else { '?' }).collect()
}

pub fn pad4(n: usize) -> usize {
    (n + 3) & !3
}

pub fn be16(d: &[u8], at: usize) -> Option<u16> {
    d.get(at..at.checked_add(2)?).map(|b| u16::from_be_bytes([b[0], b[1]]))
}

pub fn be32(d: &[u8], at: usize) -> Option<u32> {
    d.get(at..at.checked_add(4)?).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

pub fn bei16(d: &[u8], at: usize) -> Option<i16> {
    be16(d, at).map(|v| v as i16)
}

/// Append `bytes` then zero-pad the buffer to a 4-byte boundary.
pub fn push_padded(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(bytes);
    out.resize(pad4(out.len()), 0);
}

#[cfg(test)]
pub(crate) mod testutil {
    //! Tiny synthetic TrueType font generator shared by the unit tests (no binary fixtures).

    /// Build an sfnt from `(tag, data)` pairs (tables are padded and sorted by tag).
    pub fn assemble(flavor: u32, mut tables: Vec<([u8; 4], Vec<u8>)>) -> Vec<u8> {
        tables.sort_by_key(|t| t.0);
        let n = tables.len();
        let mut out = Vec::new();
        out.extend_from_slice(&flavor.to_be_bytes());
        out.extend_from_slice(&(n as u16).to_be_bytes());
        out.extend_from_slice(&[0; 6]);
        let mut offset = 12 + 16 * n;
        for (tag, data) in &tables {
            out.extend_from_slice(tag);
            out.extend_from_slice(&checksum(data).to_be_bytes());
            out.extend_from_slice(&(offset as u32).to_be_bytes());
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            offset += super::pad4(data.len());
        }
        for (_, data) in &tables {
            super::push_padded(&mut out, data);
        }
        out
    }

    pub fn checksum(d: &[u8]) -> u32 {
        d.chunks(4).fold(0u32, |a, c| {
            let mut w = [0u8; 4];
            w[..c.len()].copy_from_slice(c);
            a.wrapping_add(u32::from_be_bytes(w))
        })
    }

    /// Glyph spec for the generator: contours of `(x, y, on_curve)` points.
    pub struct G {
        pub contours: Vec<Vec<(i16, i16, bool)>>,
        pub instructions: Vec<u8>,
    }

    pub fn simple(contours: Vec<Vec<(i16, i16, bool)>>) -> G {
        G { contours, instructions: vec![] }
    }

    fn encode_simple(g: &G) -> Vec<u8> {
        let pts: Vec<_> = g.contours.iter().flatten().copied().collect();
        if pts.is_empty() {
            return vec![];
        }
        let (xmin, xmax) = (pts.iter().map(|p| p.0).min().unwrap_or(0), pts.iter().map(|p| p.0).max().unwrap_or(0));
        let (ymin, ymax) = (pts.iter().map(|p| p.1).min().unwrap_or(0), pts.iter().map(|p| p.1).max().unwrap_or(0));
        let mut o = Vec::new();
        o.extend_from_slice(&(g.contours.len() as i16).to_be_bytes());
        for v in [xmin, ymin, xmax, ymax] {
            o.extend_from_slice(&v.to_be_bytes());
        }
        let mut end = -1i32;
        for c in &g.contours {
            end += c.len() as i32;
            o.extend_from_slice(&(end as u16).to_be_bytes());
        }
        o.extend_from_slice(&(g.instructions.len() as u16).to_be_bytes());
        o.extend_from_slice(&g.instructions);
        // Flags: always the long form (x/y as i16 deltas), no repeats.
        for p in &pts {
            o.push(u8::from(p.2));
        }
        let mut prev = 0i16;
        for p in &pts {
            o.extend_from_slice(&p.0.wrapping_sub(prev).to_be_bytes());
            prev = p.0;
        }
        prev = 0;
        for p in &pts {
            o.extend_from_slice(&p.1.wrapping_sub(prev).to_be_bytes());
            prev = p.1;
        }
        o
    }

    /// A TrueType font with the given glyphs (glyph 0 should be `.notdef`), a cmap-less but
    /// otherwise complete table set: head hhea maxp hmtx loca glyf. `lsb_matches` controls whether
    /// hmtx left side bearings equal the glyph xMin (hmtx transform eligibility).
    pub fn truetype(glyphs: &[Vec<u8>], long_loca: bool, lsb_matches: bool, extra: Vec<([u8; 4], Vec<u8>)>) -> Vec<u8> {
        let n = glyphs.len();
        let mut glyf = Vec::new();
        let mut loca = Vec::new();
        for g in glyphs {
            if long_loca {
                loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
            } else {
                loca.extend_from_slice(&((glyf.len() / 2) as u16).to_be_bytes());
            }
            glyf.extend_from_slice(g);
            while glyf.len() % 4 != 0 {
                glyf.push(0);
            }
        }
        if long_loca {
            loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
        } else {
            loca.extend_from_slice(&((glyf.len() / 2) as u16).to_be_bytes());
        }
        let mut head = vec![0u8; 54];
        head[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
        head[4..8].copy_from_slice(&0x0001_8000u32.to_be_bytes()); // revision 1.5
        head[12..16].copy_from_slice(&0x5F0F_3CF5u32.to_be_bytes());
        head[18..20].copy_from_slice(&1000u16.to_be_bytes());
        head[50..52].copy_from_slice(&u16::from(long_loca).to_be_bytes());
        let mut hhea = vec![0u8; 36];
        hhea[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
        hhea[34..36].copy_from_slice(&(n as u16).to_be_bytes());
        let mut maxp = vec![0u8; 32];
        maxp[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
        maxp[4..6].copy_from_slice(&(n as u16).to_be_bytes());
        let mut hmtx = Vec::new();
        for g in glyphs {
            let xmin = if g.len() >= 10 { i16::from_be_bytes([g[2], g[3]]) } else { 0 };
            hmtx.extend_from_slice(&600u16.to_be_bytes());
            let lsb = if lsb_matches { xmin } else { xmin.wrapping_add(7) };
            hmtx.extend_from_slice(&lsb.to_be_bytes());
        }
        let mut tables = vec![
            (*b"head", head),
            (*b"hhea", hhea),
            (*b"maxp", maxp),
            (*b"hmtx", hmtx),
            (*b"loca", loca),
            (*b"glyf", glyf),
        ];
        tables.extend(extra);
        assemble(0x0001_0000, tables)
    }

    pub fn glyph_bytes(g: &G) -> Vec<u8> {
        encode_simple(g)
    }

    /// A deterministic mid-sized test font: `.notdef`, empty space, a triangle, a square with a
    /// hole, a curvy glyph with every delta magnitude class, and a composite.
    pub fn sample_font(long_loca: bool, lsb_matches: bool) -> Vec<u8> {
        let notdef = glyph_bytes(&simple(vec![vec![(50, 0, true), (450, 0, true), (450, 700, true), (50, 700, true)]]));
        let space = vec![];
        let tri = glyph_bytes(&G {
            contours: vec![vec![(0, 0, true), (300, 700, true), (600, 0, true)]],
            instructions: vec![0xB0, 0x01, 0x2B],
        });
        let ring = glyph_bytes(&simple(vec![
            vec![(10, 0, true), (590, 0, true), (590, 700, true), (10, 700, true)],
            vec![(110, 100, true), (110, 600, true), (490, 600, true), (490, 100, true)],
        ]));
        // Deltas spanning each triplet class: 0, <64, <768, <4096, and full 16-bit.
        let wide = glyph_bytes(&simple(vec![vec![
            (-300, -200, true),
            (-300, 40, false),
            (-250, 40, true),
            (200, 41, false),
            (900, 700, true),
            (905, -900, false),
            (3000, 1500, true),
            (3000, 1500, false),
            (-3000, 1800, true),
            (25000, -20000, true),
            (-5000, 10000, false),
        ]]));
        // Composite: component glyph 2 at (100,0) with word args, then glyph 3 with a scale, instructions.
        let mut comp = Vec::new();
        comp.extend_from_slice(&(-1i16).to_be_bytes());
        for v in [100i16, 0, 700, 700] {
            comp.extend_from_slice(&v.to_be_bytes());
        }
        comp.extend_from_slice(&(0x0001u16 | 0x0002 | 0x0020).to_be_bytes()); // words, xy, more
        comp.extend_from_slice(&2u16.to_be_bytes());
        comp.extend_from_slice(&100i16.to_be_bytes());
        comp.extend_from_slice(&0i16.to_be_bytes());
        comp.extend_from_slice(&(0x0002u16 | 0x0008 | 0x0100).to_be_bytes()); // bytes, xy, scale, instructions
        comp.extend_from_slice(&3u16.to_be_bytes());
        comp.extend_from_slice(&[10, 20]);
        comp.extend_from_slice(&0x4000u16.to_be_bytes());
        comp.extend_from_slice(&2u16.to_be_bytes());
        comp.extend_from_slice(&[0xB0, 0x00]);
        truetype(&[notdef, space, tri, ring, wide, comp], long_loca, lsb_matches, vec![(*b"cvt ", vec![1; 30])])
    }
}

#[cfg(test)]
mod tests {
    use super::testutil::*;
    use super::*;

    #[test]
    fn parses_synthetic_font() {
        let data = sample_font(true, true);
        let s = Sfnt::parse(&data).unwrap();
        assert_eq!(s.flavor, SFNT_TRUETYPE);
        let tags: Vec<_> = s.tables.iter().map(|t| tag_str(&t.tag)).collect();
        assert_eq!(tags, ["cvt ", "glyf", "head", "hhea", "hmtx", "loca", "maxp"]);
        assert!(s.table(b"glyf").is_some());
        assert!(s.table(b"CFF ").is_none());
        assert_eq!(s.version_pair(), (1, 500));
        assert_eq!(s.total_sfnt_size(), data.len());
    }

    #[test]
    fn rejects_malformed_input_without_panicking() {
        assert!(Sfnt::parse(&[]).is_err());
        assert!(Sfnt::parse(&[0, 1, 0, 0]).is_err());
        assert!(Sfnt::parse(b"wOFF\0\0\0\0\0\0\0\0\0\0\0\0").is_err());
        let mut data = sample_font(false, true);
        data.truncate(data.len() - 40);
        assert!(Sfnt::parse(&data).is_err());
        // Every truncation must be a clean error or a valid parse, never a panic.
        let full = sample_font(false, true);
        for cut in 0..full.len() {
            let _ = Sfnt::parse(&full[..cut]);
        }
    }

    #[test]
    fn rejects_duplicate_tables_and_huge_offsets() {
        let mut data = sample_font(false, true);
        // Make the second directory entry's tag equal the first.
        let first: [u8; 4] = data[12..16].try_into().unwrap();
        data[28..32].copy_from_slice(&first);
        assert!(Sfnt::parse(&data).is_err());
        let mut data = sample_font(false, true);
        data[12 + 8..12 + 12].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(Sfnt::parse(&data).is_err());
    }
}
