//! WOFF 2.0 (<https://www.w3.org/TR/WOFF2/>): Brotli-compressed table stream with the
//! `glyf`/`loca` and `hmtx` transforms. CFF-flavoured fonts carry their tables untransformed.

use std::borrow::Cow;

use brotli::enc::{BrotliEncoderParams, backward_references::BrotliEncoderMode};
use myfonty_model::{Error, Result};

use crate::sfnt_reader::{Sfnt, be16, err, pad4};
use crate::woff2_glyf::{transform_glyf, transform_hmtx, write_base128};

const SIGNATURE: &[u8; 4] = b"wOF2";
const HEADER_LEN: usize = 48;

/// Registry of tags with a 6-bit code in the directory flags byte (WOFF2 §5.1). Index 63 means
/// "arbitrary tag follows".
const KNOWN_TAGS: [&[u8; 4]; 63] = [
    b"cmap", b"head", b"hhea", b"hmtx", b"maxp", b"name", b"OS/2", b"post", b"cvt ", b"fpgm", b"glyf", b"loca",
    b"prep", b"CFF ", b"VORG", b"EBDT", b"EBLC", b"gasp", b"hdmx", b"kern", b"LTSH", b"PCLT", b"VDMX", b"vhea",
    b"vmtx", b"BASE", b"GDEF", b"GPOS", b"GSUB", b"EBSC", b"JSTF", b"MATH", b"CBDT", b"CBLC", b"COLR", b"CPAL",
    b"SVG ", b"sbix", b"acnt", b"avar", b"bdat", b"bloc", b"bsln", b"cvar", b"fdsc", b"feat", b"fmtx", b"fvar",
    b"gvar", b"hsty", b"just", b"lcar", b"mort", b"morx", b"opbd", b"prop", b"trak", b"Zapf", b"Silf", b"Glat",
    b"Gloc", b"Feat", b"Sill",
];

/// `head` field offsets (byte positions in the table).
const HEAD_FLAGS: usize = 16;
const HEAD_INDEX_TO_LOC: usize = 50;
/// `head.flags` bit 11: "font data is lossless as a result of lossless transformation/compression".
const HEAD_FLAG_LOSSLESS: u16 = 1 << 11;

struct Entry<'a> {
    tag: [u8; 4],
    orig_len: usize,
    /// Transform version stored in the flags byte (6..7).
    version: u8,
    /// `Some(len)` when the directory entry carries a `transformLength`.
    transform_len: Option<usize>,
    payload: Cow<'a, [u8]>,
}

/// Convert a TrueType- or CFF-flavoured sfnt into a WOFF2 file.
///
/// TrueType fonts get the `glyf`/`loca` transform (and `hmtx` when its left side bearings are
/// redundant); the output decodes to a font with identical glyph data, metrics and tables.
/// A `DSIG` table is dropped: any signature is invalidated by re-encoding (as the reference
/// encoder does).
pub fn woff2(sfnt: &[u8]) -> Result<Vec<u8>> {
    let font = Sfnt::parse(sfnt)?;
    let mut entries = build_entries(&font)?;
    order_for_woff2(&mut entries);

    let mut stream = Vec::with_capacity(entries.iter().map(|e| e.payload.len()).sum());
    for e in &entries {
        stream.extend_from_slice(&e.payload);
    }
    let compressed = brotli_font(&stream)?;

    let mut dir = Vec::new();
    for e in &entries {
        let index = KNOWN_TAGS.iter().position(|t| **t == e.tag).map_or(63u8, |i| i as u8);
        dir.push(index | (e.version << 6));
        if index == 63 {
            dir.extend_from_slice(&e.tag);
        }
        write_base128(&mut dir, to_u32(e.orig_len)?);
        if let Some(len) = e.transform_len {
            write_base128(&mut dir, to_u32(len)?);
        }
    }

    let sfnt_size = 12 + 16 * entries.len() + entries.iter().map(|e| pad4(e.orig_len)).sum::<usize>();
    let total = pad4(HEADER_LEN + dir.len() + compressed.len());
    let (major, minor) = font.version_pair();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(SIGNATURE);
    out.extend_from_slice(&font.flavor.to_be_bytes());
    out.extend_from_slice(&to_u32(total)?.to_be_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes()); // reserved
    out.extend_from_slice(&to_u32(sfnt_size)?.to_be_bytes());
    out.extend_from_slice(&to_u32(compressed.len())?.to_be_bytes());
    out.extend_from_slice(&major.to_be_bytes());
    out.extend_from_slice(&minor.to_be_bytes());
    out.extend_from_slice(&[0u8; 20]); // metaOffset/Length/OrigLength, privOffset/Length
    out.extend_from_slice(&dir);
    out.extend_from_slice(&compressed);
    out.resize(total, 0);
    Ok(out)
}

fn to_u32(n: usize) -> Result<u32> {
    u32::try_from(n).map_err(|_| Error::Build("WOFF2 field exceeds 4 GiB".into()))
}

fn build_entries<'a>(font: &Sfnt<'a>) -> Result<Vec<Entry<'a>>> {
    let glyf = font.table(b"glyf");
    let loca = font.table(b"loca");
    if glyf.is_some() != loca.is_some() {
        return Err(err("`glyf` and `loca` must either both be present or both be absent"));
    }

    // Decide the glyf/loca (+ hmtx) transforms up front; they feed each other.
    let mut glyf_payload: Option<(Vec<u8>, u16)> = None; // (transformed glyf, indexFormat)
    let mut hmtx_payload: Option<Vec<u8>> = None;
    if let (Some(glyf), Some(loca)) = (glyf, loca) {
        let head = font.table(b"head").ok_or_else(|| err("TrueType font without `head`"))?;
        let maxp = font.table(b"maxp").ok_or_else(|| err("TrueType font without `maxp`"))?;
        let num_glyphs = usize::from(be16(maxp, 4).ok_or_else(|| err("`maxp` truncated"))?);
        let src_format = be16(head, HEAD_INDEX_TO_LOC).ok_or_else(|| err("`head` truncated"))?;
        if src_format > 1 {
            return Err(err(format!("invalid head.indexToLocFormat {src_format}")));
        }
        let t = transform_glyf(glyf, loca, num_glyphs, src_format)?;
        if let (Some(hmtx), Some(hhea)) = (font.table(b"hmtx"), font.table(b"hhea")) {
            let num_h_metrics = usize::from(be16(hhea, 34).ok_or_else(|| err("`hhea` truncated"))?);
            hmtx_payload = transform_hmtx(hmtx, num_h_metrics, &t.x_mins);
        }
        glyf_payload = Some((t.data, t.index_format));
    }

    let mut entries = Vec::with_capacity(font.tables.len());
    for table in font.tables.iter().filter(|t| &t.tag != b"DSIG") {
        let orig_len = table.data.len();
        let (version, transform_len, payload): (u8, Option<usize>, Cow<'a, [u8]>) = match &table.tag {
            b"glyf" => match &glyf_payload {
                Some((data, _)) => (0, Some(data.len()), Cow::Owned(data.clone())),
                None => (3, None, Cow::Borrowed(table.data)),
            },
            b"loca" if glyf_payload.is_some() => (0, Some(0), Cow::Borrowed(&[][..])),
            b"loca" => (3, None, Cow::Borrowed(table.data)),
            b"hmtx" if hmtx_payload.is_some() => {
                let data = hmtx_payload.clone().unwrap_or_default();
                (1, Some(data.len()), Cow::Owned(data))
            }
            b"head" if glyf_payload.is_some() => {
                let mut head = table.data.to_vec();
                patch_head(&mut head, glyf_payload.as_ref().map_or(0, |g| g.1))?;
                (0, None, Cow::Owned(head))
            }
            b"head" => {
                let mut head = table.data.to_vec();
                set_lossless_flag(&mut head)?;
                (0, None, Cow::Owned(head))
            }
            _ => (0, None, Cow::Borrowed(table.data)),
        };
        entries.push(Entry { tag: table.tag, orig_len, version, transform_len, payload });
    }
    Ok(entries)
}

fn set_lossless_flag(head: &mut [u8]) -> Result<()> {
    let flags = be16(head, HEAD_FLAGS).ok_or_else(|| err("`head` truncated"))?;
    head[HEAD_FLAGS..HEAD_FLAGS + 2].copy_from_slice(&(flags | HEAD_FLAG_LOSSLESS).to_be_bytes());
    Ok(())
}

/// Flag the font as transformed and keep `indexToLocFormat` equal to the stored `indexFormat`.
fn patch_head(head: &mut [u8], index_format: u16) -> Result<()> {
    set_lossless_flag(head)?;
    head.get_mut(HEAD_INDEX_TO_LOC..HEAD_INDEX_TO_LOC + 2)
        .ok_or_else(|| err("`head` truncated"))?
        .copy_from_slice(&index_format.to_be_bytes());
    Ok(())
}

/// Ascending tag order, except that a transformed `loca` must directly follow `glyf`.
fn order_for_woff2(entries: &mut Vec<Entry<'_>>) {
    entries.sort_by_key(|e| e.tag);
    if let (Some(g), Some(l)) =
        (entries.iter().position(|e| &e.tag == b"glyf"), entries.iter().position(|e| &e.tag == b"loca"))
    {
        let loca = entries.remove(l);
        let g = if l < g { g - 1 } else { g };
        entries.insert(g + 1, loca);
    }
}

fn brotli_font(data: &[u8]) -> Result<Vec<u8>> {
    let params = BrotliEncoderParams {
        quality: 11,
        lgwin: 22,
        mode: BrotliEncoderMode::BROTLI_MODE_FONT,
        size_hint: data.len(),
        ..Default::default()
    };
    let mut out = Vec::with_capacity(data.len() / 2 + 64);
    let mut input = data;
    brotli::BrotliCompress(&mut input, &mut out, &params).map_err(|e| Error::Build(format!("brotli: {e}")))?;
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::sfnt_reader::{be32, testutil::*};
    use crate::woff2_glyf::tests::reconstruct;

    pub struct Decoded {
        pub flavor: u32,
        pub entries: Vec<(Vec<u8>, u8, usize, Option<usize>)>, // (tag, version, origLen, transformLen)
        pub stream: Vec<u8>,
        pub total_sfnt_size: u32,
    }

    fn read_base128(d: &[u8], p: &mut usize) -> u32 {
        let mut v = 0u32;
        for i in 0..5 {
            let b = d[*p];
            *p += 1;
            assert!(!(i == 0 && b == 0x80), "no leading zeros");
            v = (v << 7) | u32::from(b & 0x7F);
            if b & 0x80 == 0 {
                return v;
            }
        }
        panic!("base128 too long");
    }

    pub fn parse(w: &[u8]) -> Decoded {
        assert_eq!(&w[0..4], b"wOF2");
        assert_eq!(be32(w, 8).unwrap() as usize, w.len());
        assert_eq!(w.len() % 4, 0);
        let n = usize::from(be16(w, 12).unwrap());
        assert_eq!(be16(w, 14).unwrap(), 0);
        let comp_len = be32(w, 20).unwrap() as usize;
        let mut p = HEADER_LEN;
        let mut entries = Vec::new();
        for _ in 0..n {
            let fl = w[p];
            p += 1;
            let idx = usize::from(fl & 63);
            let tag: Vec<u8> = if idx == 63 {
                p += 4;
                w[p - 4..p].to_vec()
            } else {
                KNOWN_TAGS[idx].to_vec()
            };
            let version = fl >> 6;
            let orig = read_base128(w, &mut p) as usize;
            let transformed = if tag == b"glyf" || tag == b"loca" { version == 0 } else { version != 0 };
            let tl = transformed.then(|| read_base128(w, &mut p) as usize);
            entries.push((tag, version, orig, tl));
        }
        let mut stream = Vec::new();
        brotli::BrotliDecompress(&mut &w[p..p + comp_len], &mut stream).expect("valid brotli stream");
        assert!(w[p + comp_len..].iter().all(|&b| b == 0), "only zero padding after the stream");
        Decoded { flavor: be32(w, 4).unwrap(), entries, stream, total_sfnt_size: be32(w, 16).unwrap() }
    }

    /// Decode back to `(tag, data)` tables using the reference reconstruction logic.
    pub fn decode_tables(w: &[u8]) -> Vec<([u8; 4], Vec<u8>)> {
        let d = parse(w);
        let mut off = 0;
        let mut raw: Vec<([u8; 4], u8, usize, Vec<u8>)> = Vec::new();
        for (tag, version, orig, tl) in &d.entries {
            let len = tl.unwrap_or(*orig);
            raw.push((tag.clone().try_into().unwrap(), *version, *orig, d.stream[off..off + len].to_vec()));
            off += len;
        }
        assert_eq!(off, d.stream.len(), "stream is exactly the concatenated tables");
        let gi = raw.iter().position(|r| &r.0 == b"glyf");
        if let Some(gi) = gi {
            assert_eq!(&raw[gi + 1].0, b"loca", "loca directly follows glyf");
        }
        let mut out = Vec::new();
        let mut x_mins = None;
        for r in &raw {
            match (&r.0, r.1) {
                (b"glyf", 0) => {
                    let (glyf, loca) = reconstruct(&r.3);
                    let long = u16::from_be_bytes([r.3[6], r.3[7]]) == 1;
                    let loca_bytes: Vec<u8> = loca
                        .iter()
                        .flat_map(
                            |&o| if long { o.to_be_bytes().to_vec() } else { ((o / 2) as u16).to_be_bytes().to_vec() },
                        )
                        .collect();
                    // x_mins from glyph headers
                    let mins: Vec<i16> = loca
                        .windows(2)
                        .map(|w| {
                            if w[1] == w[0] {
                                0
                            } else {
                                i16::from_be_bytes([glyf[w[0] as usize + 2], glyf[w[0] as usize + 3]])
                            }
                        })
                        .collect();
                    x_mins = Some(mins);
                    out.push((*b"glyf", glyf));
                    out.push((*b"loca", loca_bytes));
                }
                (b"loca", 0) => assert!(r.3.is_empty()),
                (b"hmtx", 1) => {
                    let flags = r.3[0];
                    let hhea = raw.iter().find(|t| &t.0 == b"hhea").unwrap();
                    let nh = usize::from(be16(&hhea.3, 34).unwrap());
                    let mins = x_mins.clone().expect("glyf decoded before hmtx (dir order: glyf < hmtx)");
                    let mut p = 1;
                    let adv: Vec<u16> = (0..nh).map(|i| be16(&r.3, p + 2 * i).unwrap()).collect();
                    p += 2 * nh;
                    let mut lsb: Vec<i16> = Vec::new();
                    if flags & 1 == 0 {
                        for i in 0..nh {
                            lsb.push(be16(&r.3, p + 2 * i).unwrap() as i16);
                        }
                        p += 2 * nh;
                    } else {
                        lsb.extend(&mins[..nh]);
                    }
                    if flags & 2 == 0 {
                        for i in 0..mins.len() - nh {
                            lsb.push(be16(&r.3, p + 2 * i).unwrap() as i16);
                        }
                    } else {
                        lsb.extend(&mins[nh..]);
                    }
                    let mut hm = Vec::new();
                    for (i, l) in lsb.iter().enumerate() {
                        if i < nh {
                            hm.extend_from_slice(&adv[i].to_be_bytes());
                        }
                        hm.extend_from_slice(&l.to_be_bytes());
                    }
                    out.push((*b"hmtx", hm));
                }
                (tag, _) => out.push((*tag, r.3.clone())),
            }
        }
        out
    }

    fn norm(mut t: Vec<([u8; 4], Vec<u8>)>) -> Vec<([u8; 4], Vec<u8>)> {
        t.sort_by_key(|x| x.0);
        for (tag, data) in &mut t {
            if tag == b"head" {
                data[16] &= !0x08; // bit 11 of flags (lossless marker)
                data[50..52].copy_from_slice(&[0, 0]); // indexToLocFormat may legitimately change
            }
        }
        t
    }

    fn source_tables(sfnt: &[u8]) -> Vec<([u8; 4], Vec<u8>)> {
        Sfnt::parse(sfnt).unwrap().tables.iter().map(|t| (t.tag, t.data.to_vec())).collect()
    }

    #[test]
    fn roundtrip_truetype_with_transforms() {
        for (long, lsb) in [(true, true), (false, true), (true, false), (false, false)] {
            let sfnt = sample_font(long, lsb);
            let w = woff2(&sfnt).unwrap();
            let d = parse(&w);
            assert_eq!(d.flavor, 0x0001_0000);
            let glyf = d.entries.iter().find(|e| e.0 == b"glyf").unwrap();
            assert_eq!(glyf.1, 0, "glyf uses transform version 0");
            let hm = d.entries.iter().find(|e| e.0 == b"hmtx").unwrap();
            assert_eq!(hm.1, u8::from(lsb), "hmtx transformed only when lsb == xMin");
            // Compare table by table. Glyph records may be re-padded but the fixture is aligned.
            let mut got = decode_tables(&w);
            let mut want = source_tables(&sfnt);
            // loca/glyf compare after normalising loca format differences.
            let want_glyf = want.iter().find(|t| &t.0 == b"glyf").unwrap().1.clone();
            let got_glyf = got.iter().find(|t| &t.0 == b"glyf").unwrap().1.clone();
            assert_eq!(got_glyf, want_glyf);
            got.retain(|t| &t.0 != b"loca");
            want.retain(|t| &t.0 != b"loca");
            assert_eq!(norm(got), norm(want), "long={long} lsb_matches={lsb}");
            assert!(w.len() < woff_len(&sfnt), "woff2 should beat woff");
        }
    }

    fn woff_len(sfnt: &[u8]) -> usize {
        crate::woff::woff(sfnt).unwrap().len()
    }

    #[test]
    fn head_is_patched_for_transform() {
        let sfnt = sample_font(false, true);
        let w = woff2(&sfnt).unwrap();
        let tables = decode_tables(&w);
        let head = &tables.iter().find(|t| &t.0 == b"head").unwrap().1;
        assert_eq!(be16(head, HEAD_FLAGS).unwrap() & HEAD_FLAG_LOSSLESS, HEAD_FLAG_LOSSLESS);
    }

    #[test]
    fn cff_flavoured_input_has_no_transforms() {
        let mut head = vec![0u8; 54];
        head[18..20].copy_from_slice(&1000u16.to_be_bytes());
        let sfnt = assemble(
            crate::sfnt_reader::SFNT_CFF,
            vec![
                (*b"CFF ", (0..=255u8).cycle().take(900).collect()),
                (*b"head", head),
                (*b"cmap", vec![7; 40]),
                (*b"Zzzz", vec![1, 2, 3]),
            ],
        );
        let w = woff2(&sfnt).unwrap();
        let d = parse(&w);
        assert_eq!(d.flavor, crate::sfnt_reader::SFNT_CFF);
        assert!(d.entries.iter().all(|e| e.3.is_none()), "no transformLength anywhere");
        assert!(d.entries.iter().any(|e| e.0 == b"Zzzz" && e.1 == 0), "unknown tag stored with the 63 escape");
        let got = norm(decode_tables(&w));
        assert_eq!(got, norm(source_tables(&sfnt)));
    }

    #[test]
    fn directory_flags_use_known_tag_indexes() {
        let sfnt = sample_font(true, true);
        let w = woff2(&sfnt).unwrap();
        let first = w[HEADER_LEN];
        assert_eq!(usize::from(first & 63), 8, "first table is `cvt ` => index 8");
        assert_eq!(KNOWN_TAGS[10], b"glyf");
        assert_eq!(KNOWN_TAGS[11], b"loca");
        assert_eq!(KNOWN_TAGS.len(), 63);
    }

    #[test]
    fn total_sfnt_size_field_matches_source() {
        let sfnt = sample_font(true, true);
        assert_eq!(parse(&woff2(&sfnt).unwrap()).total_sfnt_size as usize, sfnt.len());
    }

    #[test]
    fn dsig_is_dropped_and_sfnt_size_adjusted() {
        let mut tables = source_tables(&sample_font(true, true));
        tables.push((*b"DSIG", vec![9; 100]));
        let sfnt = assemble(0x0001_0000, tables);
        let d = parse(&woff2(&sfnt).unwrap());
        assert!(d.entries.iter().all(|e| e.0 != b"DSIG"));
        assert_eq!(d.total_sfnt_size as usize, sample_font(true, true).len(), "size of the font without DSIG");
    }

    #[test]
    fn glyf_without_loca_is_rejected() {
        let tables: Vec<_> = source_tables(&sample_font(true, true)).into_iter().filter(|t| &t.0 != b"loca").collect();
        assert!(woff2(&assemble(0x0001_0000, tables)).is_err());
    }

    #[test]
    fn malformed_input_is_an_error_not_a_panic() {
        assert!(woff2(&[]).is_err());
        assert!(woff2(b"OTTO").is_err());
        let full = sample_font(true, true);
        for cut in (0..full.len()).step_by(5) {
            let _ = woff2(&full[..cut]);
        }
        for i in (0..full.len()).step_by(3) {
            let mut m = full.clone();
            m[i] = m[i].wrapping_add(0x55);
            let _ = woff2(&m);
        }
    }
}
