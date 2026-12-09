//! WOFF 1.0 (<https://www.w3.org/TR/WOFF/>): every sfnt table zlib-compressed when that is
//! actually smaller, otherwise stored verbatim (`compLength == origLength`).

use std::io::Write;

use flate2::{Compression, write::ZlibEncoder};
use myfonty_model::{Error, Result};

use crate::sfnt_reader::{Sfnt, pad4, push_padded};

const SIGNATURE: &[u8; 4] = b"wOFF";
const HEADER_LEN: usize = 44;
const DIR_ENTRY_LEN: usize = 20;

/// Convert a TrueType- or CFF-flavoured sfnt into a WOFF 1.0 file.
///
/// The sfnt flavor, table checksums and `head.checkSumAdjustment` are preserved, so the
/// decoded font is byte-identical (table for table) to the input.
pub fn woff(sfnt: &[u8]) -> Result<Vec<u8>> {
    let font = Sfnt::parse(sfnt)?;

    // Compress (or keep) each table; `font.tables` is already sorted by tag as WOFF requires.
    let mut blocks: Vec<std::borrow::Cow<'_, [u8]>> = Vec::with_capacity(font.tables.len());
    for table in &font.tables {
        blocks.push(compress_table(table.data)?);
    }

    let dir_end = HEADER_LEN + DIR_ENTRY_LEN * font.tables.len();
    let data_len: usize = blocks.iter().map(|b| pad4(b.len())).sum();
    let total = dir_end + data_len;
    let length = u32::try_from(total).map_err(|_| Error::Build("WOFF output exceeds 4 GiB".into()))?;
    let (major, minor) = font.version_pair();

    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(SIGNATURE);
    out.extend_from_slice(&font.flavor.to_be_bytes());
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(&(font.tables.len() as u16).to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes()); // reserved
    out.extend_from_slice(&(font.total_sfnt_size() as u32).to_be_bytes());
    out.extend_from_slice(&major.to_be_bytes());
    out.extend_from_slice(&minor.to_be_bytes());
    out.extend_from_slice(&[0u8; 20]); // metaOffset/Length/OrigLength, privOffset/Length
    debug_assert_eq!(out.len(), HEADER_LEN);

    let mut offset = dir_end;
    for (table, block) in font.tables.iter().zip(&blocks) {
        out.extend_from_slice(&table.tag);
        out.extend_from_slice(&(offset as u32).to_be_bytes());
        out.extend_from_slice(&(block.len() as u32).to_be_bytes());
        out.extend_from_slice(&(table.data.len() as u32).to_be_bytes());
        out.extend_from_slice(&table.checksum.to_be_bytes());
        offset += pad4(block.len());
    }
    for block in &blocks {
        push_padded(&mut out, block);
    }
    debug_assert_eq!(out.len(), total);
    Ok(out)
}

fn compress_table(data: &[u8]) -> Result<std::borrow::Cow<'_, [u8]>> {
    let mut enc = ZlibEncoder::new(Vec::with_capacity(data.len() / 2 + 16), Compression::best());
    enc.write_all(data).map_err(|e| Error::Build(format!("zlib: {e}")))?;
    let packed = enc.finish().map_err(|e| Error::Build(format!("zlib: {e}")))?;
    Ok(if packed.len() < data.len() { packed.into() } else { data.into() })
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;
    use crate::sfnt_reader::{be16, be32, testutil::*};

    /// Minimal reference WOFF decoder used to verify round trips.
    pub(crate) fn decode(woff: &[u8]) -> Vec<u8> {
        assert_eq!(&woff[0..4], b"wOFF");
        assert_eq!(be32(woff, 8).unwrap() as usize, woff.len(), "length field");
        let flavor = be32(woff, 4).unwrap();
        let n = be16(woff, 12).unwrap() as usize;
        assert_eq!(be16(woff, 14).unwrap(), 0, "reserved");
        let mut tables = Vec::new();
        let mut prev_tag: Option<[u8; 4]> = None;
        for i in 0..n {
            let r = HEADER_LEN + 20 * i;
            let tag: [u8; 4] = woff[r..r + 4].try_into().unwrap();
            if let Some(p) = prev_tag {
                assert!(p < tag, "directory sorted by tag");
            }
            prev_tag = Some(tag);
            let off = be32(woff, r + 4).unwrap() as usize;
            let comp = be32(woff, r + 8).unwrap() as usize;
            let orig = be32(woff, r + 12).unwrap() as usize;
            assert_eq!(off % 4, 0, "table data 4-byte aligned");
            assert!(comp <= orig);
            let raw = &woff[off..off + comp];
            let data = if comp < orig {
                let mut v = Vec::new();
                flate2::read::ZlibDecoder::new(raw).read_to_end(&mut v).unwrap();
                v
            } else {
                raw.to_vec()
            };
            assert_eq!(data.len(), orig);
            assert_eq!(checksum(&data), be32(woff, r + 16).unwrap(), "checksum copied");
            tables.push((tag, data));
        }
        assemble(flavor, tables)
    }

    #[test]
    fn roundtrip_truetype_is_lossless() {
        let sfnt = sample_font(true, true);
        let w = woff(&sfnt).unwrap();
        assert_eq!(w.len() % 4, 0);
        assert_eq!(decode(&w), sfnt);
        assert_eq!(be32(&w, 16).unwrap() as usize, sfnt.len(), "totalSfntSize");
        assert_eq!((be16(&w, 20).unwrap(), be16(&w, 22).unwrap()), (1, 500), "version from head.fontRevision");
    }

    #[test]
    fn roundtrip_short_loca() {
        let sfnt = sample_font(false, false);
        assert_eq!(decode(&woff(&sfnt).unwrap()), sfnt);
    }

    #[test]
    fn preserves_cff_flavor_and_stores_incompressible_tables_raw() {
        // Pseudo-random bytes do not compress, so they must be stored with compLength == origLength.
        let mut x = 0x1234_5678u32;
        let noise: Vec<u8> = (0..400)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (x >> 8) as u8
            })
            .collect();
        let sfnt = assemble(
            crate::sfnt_reader::SFNT_CFF,
            vec![(*b"CFF ", noise.clone()), (*b"head", vec![0u8; 54]), (*b"zero", vec![0u8; 1000])],
        );
        let w = woff(&sfnt).unwrap();
        assert_eq!(&w[4..8], b"OTTO");
        assert_eq!(decode(&w), sfnt);
        let entry = |tag: &[u8; 4]| {
            (0..3)
                .map(|i| HEADER_LEN + 20 * i)
                .find(|&r| &w[r..r + 4] == tag)
                .map(|r| (be32(&w, r + 8).unwrap(), be32(&w, r + 12).unwrap()))
                .unwrap()
        };
        assert_eq!(entry(b"CFF "), (400, 400));
        let (c, o) = entry(b"zero");
        assert!(c < o);
    }

    #[test]
    fn is_smaller_than_input_for_real_content() {
        let sfnt = sample_font(true, true);
        assert!(woff(&sfnt).unwrap().len() < sfnt.len());
    }

    #[test]
    fn malformed_input_is_an_error() {
        assert!(woff(&[]).is_err());
        assert!(woff(b"not a font at all").is_err());
        let full = sample_font(true, true);
        for cut in (0..full.len()).step_by(7) {
            let _ = woff(&full[..cut]);
        }
    }
}
