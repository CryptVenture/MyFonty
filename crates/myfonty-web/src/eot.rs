//! Embedded OpenType (EOT) version 0x00020001, uncompressed and unencrypted
//! (<https://www.w3.org/Submission/EOT/>). Read by IE 6-11 and legacy Edge; TrueType outlines
//! only, as those engines cannot embed CFF fonts.

use myfonty_model::{Error, Result};

use crate::sfnt_reader::{SFNT_CFF, Sfnt, be16, be32, err};

const VERSION: u32 = 0x0002_0001;
const MAGIC: u16 = 0x504C;
const DEFAULT_CHARSET: u8 = 1;

const NAME_FAMILY: u16 = 1;
const NAME_STYLE: u16 = 2;
const NAME_FULL: u16 = 4;
const NAME_VERSION: u16 = 5;

/// Everything the EOT header copies out of the sfnt.
struct Header {
    panose: [u8; 10],
    italic: bool,
    weight: u32,
    fs_type: u16,
    unicode_range: [u32; 4],
    code_page_range: [u32; 2],
    checksum_adjustment: u32,
}

/// Wrap a TrueType font in an EOT container (`FontData` is the unmodified sfnt).
pub fn eot(ttf: &[u8]) -> Result<Vec<u8>> {
    let font = Sfnt::parse(ttf)?;
    if font.flavor == SFNT_CFF || !font.is_truetype_outlines() {
        return Err(Error::Build("EOT requires TrueType (glyf) outlines; CFF fonts cannot be embedded in EOT".into()));
    }
    let h = read_header(&font)?;
    let names = font.table(b"name");
    let strings = [NAME_FAMILY, NAME_STYLE, NAME_VERSION, NAME_FULL]
        .map(|id| names.map(|n| name_utf16(n, id)).unwrap_or_default());

    let mut out = Vec::with_capacity(ttf.len() + 256);
    put32(&mut out, 0); // EOTSize, patched below
    put32(&mut out, u32::try_from(ttf.len()).map_err(|_| Error::Build("font larger than 4 GiB".into()))?);
    put32(&mut out, VERSION);
    put32(&mut out, 0); // Flags: no TTEMBED_TTCOMPRESSED, no XOR encryption
    out.extend_from_slice(&h.panose);
    out.push(DEFAULT_CHARSET);
    out.push(u8::from(h.italic));
    put32(&mut out, h.weight);
    put16(&mut out, h.fs_type);
    put16(&mut out, MAGIC);
    for v in h.unicode_range.iter().chain(&h.code_page_range) {
        put32(&mut out, *v);
    }
    put32(&mut out, h.checksum_adjustment);
    for _ in 0..4 {
        put32(&mut out, 0); // Reserved1..4
    }
    put16(&mut out, 0); // Padding1
    for s in &strings {
        put_string(&mut out, s);
        put16(&mut out, 0); // Padding2..4 (after family/style/version) and Padding5 (after full name)
    }
    put16(&mut out, 0); // RootStringSize: empty (font usable from any URL)
    out.extend_from_slice(ttf);

    let total = u32::try_from(out.len()).map_err(|_| Error::Build("EOT larger than 4 GiB".into()))?;
    out[0..4].copy_from_slice(&total.to_le_bytes());
    Ok(out)
}

fn read_header(font: &Sfnt<'_>) -> Result<Header> {
    let head = font.table(b"head").ok_or_else(|| err("missing `head` table"))?;
    let checksum_adjustment = be32(head, 8).ok_or_else(|| err("`head` truncated"))?;
    let mac_style = be16(head, 44).unwrap_or(0);

    let mut h = Header {
        panose: [0; 10],
        italic: mac_style & 2 != 0,
        weight: if mac_style & 1 != 0 { 700 } else { 400 },
        fs_type: 0,
        unicode_range: [0; 4],
        code_page_range: [0; 2],
        checksum_adjustment,
    };
    if let Some(os2) = font.table(b"OS/2") {
        let version = be16(os2, 0).unwrap_or(0);
        if os2.len() < 68 {
            return Err(err("`OS/2` table truncated"));
        }
        h.weight = u32::from(be16(os2, 4).unwrap_or(400));
        h.fs_type = be16(os2, 8).unwrap_or(0);
        h.panose.copy_from_slice(&os2[32..42]);
        for (i, v) in h.unicode_range.iter_mut().enumerate() {
            *v = be32(os2, 42 + 4 * i).unwrap_or(0);
        }
        h.italic = be16(os2, 62).unwrap_or(0) & 1 != 0;
        if version >= 1 {
            for (i, v) in h.code_page_range.iter_mut().enumerate() {
                *v = be32(os2, 78 + 4 * i).unwrap_or(0);
            }
        }
    }
    Ok(h)
}

/// Best available localisation of a name record as UTF-16 code units: Windows Unicode (English
/// first), then any Windows/Unicode platform entry, then Mac Roman (ASCII range) as a fallback.
fn name_utf16(table: &[u8], name_id: u16) -> Vec<u16> {
    let count = usize::from(be16(table, 2).unwrap_or(0));
    let storage = usize::from(be16(table, 4).unwrap_or(0));
    let mut best: Option<(u8, Vec<u16>)> = None;
    for i in 0..count {
        let r = 6 + 12 * i;
        let (Some(platform), Some(encoding), Some(lang), Some(id), Some(len), Some(off)) = (
            be16(table, r),
            be16(table, r + 2),
            be16(table, r + 4),
            be16(table, r + 6),
            be16(table, r + 8),
            be16(table, r + 10),
        ) else {
            break;
        };
        if id != name_id {
            continue;
        }
        let Some(raw) = table.get(storage + usize::from(off)..storage + usize::from(off) + usize::from(len)) else {
            continue;
        };
        let (rank, units): (u8, Vec<u16>) = match (platform, encoding) {
            (3, 1 | 10) => (if lang == 0x0409 { 0 } else { 1 }, utf16_be(raw)),
            (0, _) => (2, utf16_be(raw)),
            (1, 0) => (3, raw.iter().map(|&b| if b < 0x80 { u16::from(b) } else { 0xFFFD }).collect()),
            _ => continue,
        };
        if best.as_ref().is_none_or(|(r, _)| rank < *r) {
            best = Some((rank, units));
        }
    }
    let mut units = best.map(|b| b.1).unwrap_or_default();
    units.truncate(usize::from(u16::MAX) / 2);
    units
}

/// UTF-16BE bytes to code units (a trailing odd byte is ignored).
fn utf16_be(raw: &[u8]) -> Vec<u16> {
    (0..raw.len() / 2).map(|i| u16::from_be_bytes([raw[2 * i], raw[2 * i + 1]])).collect()
}

fn put_string(out: &mut Vec<u8>, units: &[u16]) {
    put16(out, (units.len() * 2) as u16);
    for u in units {
        out.extend_from_slice(&u.to_le_bytes());
    }
}

fn put16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn put32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sfnt_reader::testutil::*;

    fn name_table(records: &[(u16, u16, u16, u16, &[u8])]) -> Vec<u8> {
        let mut strings = Vec::new();
        let mut recs = Vec::new();
        for (p, e, l, id, s) in records {
            recs.extend_from_slice(
                &[
                    p.to_be_bytes(),
                    e.to_be_bytes(),
                    l.to_be_bytes(),
                    id.to_be_bytes(),
                    (s.len() as u16).to_be_bytes(),
                    (strings.len() as u16).to_be_bytes(),
                ]
                .concat(),
            );
            strings.extend_from_slice(s);
        }
        let mut t = vec![0, 0];
        t.extend_from_slice(&(records.len() as u16).to_be_bytes());
        t.extend_from_slice(&((6 + 12 * records.len()) as u16).to_be_bytes());
        t.extend(recs);
        t.extend(strings);
        t
    }

    fn utf16be(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_be_bytes).collect()
    }

    fn os2(weight: u16, italic: bool) -> Vec<u8> {
        let mut t = vec![0u8; 96];
        t[0..2].copy_from_slice(&4u16.to_be_bytes());
        t[4..6].copy_from_slice(&weight.to_be_bytes());
        t[8..10].copy_from_slice(&0x0008u16.to_be_bytes());
        t[32..42].copy_from_slice(&[2, 0, 5, 3, 0, 0, 0, 0, 0, 0]);
        for i in 0..4u32 {
            t[42 + 4 * i as usize..46 + 4 * i as usize].copy_from_slice(&(0xA000_0000 + i).to_be_bytes());
        }
        t[62..64].copy_from_slice(&u16::from(italic).to_be_bytes());
        t[78..82].copy_from_slice(&0x2000_0001u32.to_be_bytes());
        t[82..86].copy_from_slice(&0x0000_0002u32.to_be_bytes());
        t
    }

    fn font_with(extra: Vec<([u8; 4], Vec<u8>)>) -> Vec<u8> {
        let base = sample_font(true, true);
        let mut tables: Vec<([u8; 4], Vec<u8>)> =
            crate::sfnt_reader::Sfnt::parse(&base).unwrap().tables.iter().map(|t| (t.tag, t.data.to_vec())).collect();
        tables.extend(extra);
        assemble(0x0001_0000, tables)
    }

    fn le32(d: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(d[at..at + 4].try_into().unwrap())
    }
    fn le16(d: &[u8], at: usize) -> u16 {
        u16::from_le_bytes(d[at..at + 2].try_into().unwrap())
    }

    #[test]
    fn header_layout_and_strings() {
        let name = name_table(&[
            (1, 0, 0, 1, b"MacFam"),
            (3, 1, 0x409, 1, &utf16be("My Fönt")),
            (3, 1, 0x407, 1, &utf16be("Andere")),
            (3, 1, 0x409, 2, &utf16be("Bold Italic")),
            (3, 1, 0x409, 4, &utf16be("My Fönt Bold Italic")),
            (3, 1, 0x409, 5, &utf16be("Version 1.000")),
        ]);
        let ttf = font_with(vec![(*b"OS/2", os2(700, true)), (*b"name", name)]);
        let e = eot(&ttf).unwrap();

        assert_eq!(le32(&e, 0) as usize, e.len(), "EOTSize");
        assert_eq!(le32(&e, 4) as usize, ttf.len(), "FontDataSize");
        assert_eq!(le32(&e, 8), 0x0002_0001);
        assert_eq!(le32(&e, 12), 0, "Flags");
        assert_eq!(&e[16..26], &[2, 0, 5, 3, 0, 0, 0, 0, 0, 0], "PANOSE");
        assert_eq!(e[26], 1, "charset");
        assert_eq!(e[27], 1, "italic");
        assert_eq!(le32(&e, 28), 700, "weight");
        assert_eq!(le16(&e, 32), 8, "fsType");
        assert_eq!(le16(&e, 34), 0x504C, "magic");
        assert_eq!(le32(&e, 36), 0xA000_0000, "UnicodeRange1");
        assert_eq!(le32(&e, 48), 0xA000_0003, "UnicodeRange4");
        assert_eq!(le32(&e, 52), 0x2000_0001, "CodePageRange1");
        assert_eq!(le32(&e, 56), 2, "CodePageRange2");
        assert_eq!(le32(&e, 60), 0, "CheckSumAdjustment (zero in the fixture head)");
        assert_eq!(&e[64..80], &[0u8; 16], "Reserved1-4");
        assert_eq!(le16(&e, 80), 0, "Padding1");

        // Walk the variable part: [size][utf16le] padding, x4, then RootString.
        let mut p = 82;
        let mut got = Vec::new();
        for _ in 0..4 {
            let n = usize::from(le16(&e, p));
            let units: Vec<u16> = e[p + 2..p + 2 + n].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            got.push(String::from_utf16(&units).unwrap());
            p += 2 + n;
            assert_eq!(le16(&e, p), 0, "padding");
            p += 2;
        }
        assert_eq!(got, ["My Fönt", "Bold Italic", "Version 1.000", "My Fönt Bold Italic"]);
        // After Padding5 comes RootStringSize, which we left empty. (Padding5 was consumed above.)
        assert_eq!(le16(&e, p), 0, "RootStringSize");
        p += 2;
        assert_eq!(&e[p..], &ttf[..], "FontData is the unmodified font");
    }

    #[test]
    fn works_without_os2_and_name() {
        let ttf = sample_font(false, true);
        let e = eot(&ttf).unwrap();
        assert_eq!(le32(&e, 28), 400);
        assert_eq!(e[27], 0);
        assert_eq!(le32(&e, 0) as usize, e.len());
        // fixed header (82 bytes) + 4 x (size=0 + padding) + RootStringSize
        assert_eq!(e.len(), 82 + 4 * 4 + 2 + ttf.len());
    }

    #[test]
    fn mac_roman_fallback_when_no_windows_name() {
        let name = name_table(&[(1, 0, 0, 1, b"OnlyMac")]);
        let e = eot(&font_with(vec![(*b"name", name)])).unwrap();
        let n = usize::from(le16(&e, 82));
        assert_eq!(&e[84..84 + n], "OnlyMac".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>());
    }

    #[test]
    fn rejects_cff_and_garbage() {
        let cff = assemble(SFNT_CFF, vec![(*b"CFF ", vec![0; 10]), (*b"head", vec![0; 54])]);
        assert!(eot(&cff).is_err());
        assert!(eot(&[]).is_err());
        assert!(eot(b"hello world, definitely not a font").is_err());
        let full =
            font_with(vec![(*b"OS/2", os2(400, false)), (*b"name", name_table(&[(3, 1, 0x409, 1, &utf16be("A"))]))]);
        for cut in (0..full.len()).step_by(11) {
            let _ = eot(&full[..cut]);
        }
    }

    #[test]
    fn corrupt_name_table_does_not_panic() {
        let mut name = name_table(&[(3, 1, 0x409, 1, &utf16be("Family"))]);
        name[10..12].copy_from_slice(&[0xFF, 0xFF]); // length beyond table
        assert!(eot(&font_with(vec![(*b"name", name)])).is_ok());
        let name = vec![0, 0, 0xFF, 0xFF, 0xFF, 0xFF]; // absurd count, no records
        assert!(eot(&font_with(vec![(*b"name", name)])).is_ok());
    }
}
