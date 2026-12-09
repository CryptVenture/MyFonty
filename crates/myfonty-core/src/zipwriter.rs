//! A tiny, deterministic ZIP writer for the distribution package (see docs/PACKAGING.md).
//!
//! Why not the `zip` crate: this needs exactly one thing (write a handful of files, byte for byte
//! the same every time) and the crate's default build pulls in encryption, bzip2, zstd, xz, time
//! and random-number dependencies. This writer is ~150 lines on top of `flate2` (already a
//! dependency of the workspace) and produces plain ZIP 2.0 archives: UTF-8 names, no extra
//! fields, no comments, no data descriptors, no ZIP64, Unix permissions in the external
//! attributes. Entries are written sorted by name; directory entries are added for every
//! parent folder.

use std::collections::BTreeMap;
use std::io::Write;

use flate2::Compression;
use flate2::Crc;
use flate2::write::DeflateEncoder;
use myfonty_model::{Error, Result};

/// How an entry's bytes are stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Method {
    /// Deflate (falls back to stored when that would not be smaller).
    Deflate,
    /// Stored: for data that is already compressed.
    Store,
}

/// A file inside the archive. `name` uses `/` and has no leading slash.
pub(crate) struct File {
    pub name: String,
    pub data: Vec<u8>,
    pub method: Method,
}

/// MS-DOS date and time fields of every entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DosTime {
    pub date: u16,
    pub time: u16,
}

impl DosTime {
    /// 1980-01-01 00:00:00, the earliest time ZIP can express.
    pub const EPOCH: DosTime = DosTime { date: (1 << 5) | 1, time: 0 };

    /// From Unix seconds (UTC), clamped to ZIP's range 1980-01-01 .. 2107-12-31 23:59:58.
    pub fn from_unix(secs: i64) -> DosTime {
        let secs = secs.clamp(315_532_800, 4_354_819_198);
        let days = secs.div_euclid(86_400);
        let rem = secs.rem_euclid(86_400);
        let (y, m, d) = civil_from_days(days);
        DosTime {
            date: (((y - 1980) as u16) << 9) | ((m as u16) << 5) | d as u16,
            time: (((rem / 3600) as u16) << 11) | ((((rem % 3600) / 60) as u16) << 5) | ((rem % 60 / 2) as u16),
        }
    }
}

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian (H. Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

const FILE_MODE: u32 = 0o100_644;
const DIR_MODE: u32 = 0o040_755;
/// Version needed / made by: 2.0 (deflate and folders).
const VERSION: u16 = 20;
/// Bit 11: names are UTF-8.
const UTF8: u16 = 0x0800;

struct Packed {
    name: String,
    crc: u32,
    method: u16,
    csize: u32,
    size: u32,
    mode: u32,
    offset: u32,
}

fn too_big() -> Error {
    Error::Build("the package is too large for a ZIP file (4 GiB or 65535 entries)".into())
}

fn u32_of(n: usize) -> Result<u32> {
    u32::try_from(n).map_err(|_| too_big())
}

fn pack(f: &File) -> Result<(u32, u16, Vec<u8>)> {
    let mut crc = Crc::new();
    crc.update(&f.data);
    if f.method == Method::Deflate && !f.data.is_empty() {
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::best());
        enc.write_all(&f.data).map_err(|e| Error::Build(format!("deflate: {e}")))?;
        let body = enc.finish().map_err(|e| Error::Build(format!("deflate: {e}")))?;
        if body.len() < f.data.len() {
            return Ok((crc.sum(), 8, body));
        }
    }
    Ok((crc.sum(), 0, f.data.clone()))
}

fn put16(o: &mut Vec<u8>, v: u16) {
    o.extend_from_slice(&v.to_le_bytes());
}
fn put32(o: &mut Vec<u8>, v: u32) {
    o.extend_from_slice(&v.to_le_bytes());
}

/// Serialise `files` (plus a folder entry for every parent folder) into a ZIP archive. Entries
/// are sorted by name, so the same files and time always give the same bytes.
pub(crate) fn write_zip(files: &[File], when: DosTime) -> Result<Vec<u8>> {
    // name -> file; folders are `None`.
    let mut all: BTreeMap<Vec<u8>, Option<&File>> = BTreeMap::new();
    for f in files {
        let mut at = 0;
        while let Some(i) = f.name[at..].find('/') {
            at += i + 1;
            all.entry(f.name.as_bytes()[..at].to_vec()).or_insert(None);
        }
        all.insert(f.name.as_bytes().to_vec(), Some(f));
    }
    if all.len() > usize::from(u16::MAX) {
        return Err(too_big());
    }
    let mut out = Vec::new();
    let mut packed = Vec::with_capacity(all.len());
    for (name, file) in &all {
        let name = String::from_utf8_lossy(name).into_owned();
        let (crc, method, body, size, mode) = match file {
            Some(f) => {
                let (crc, method, body) = pack(f)?;
                (crc, method, body, u32_of(f.data.len())?, FILE_MODE)
            }
            None => (0, 0, Vec::new(), 0, DIR_MODE),
        };
        let offset = u32_of(out.len())?;
        put32(&mut out, 0x0403_4b50);
        put16(&mut out, VERSION);
        put16(&mut out, UTF8);
        put16(&mut out, method);
        put16(&mut out, when.time);
        put16(&mut out, when.date);
        put32(&mut out, crc);
        put32(&mut out, u32_of(body.len())?);
        put32(&mut out, size);
        put16(&mut out, u16::try_from(name.len()).map_err(|_| too_big())?);
        put16(&mut out, 0);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&body);
        packed.push(Packed { name, crc, method, csize: u32_of(body.len())?, size, mode, offset });
    }
    let cd_start = u32_of(out.len())?;
    for p in &packed {
        put32(&mut out, 0x0201_4b50);
        put16(&mut out, (3 << 8) | VERSION); // made by Unix
        put16(&mut out, VERSION);
        put16(&mut out, UTF8);
        put16(&mut out, p.method);
        put16(&mut out, when.time);
        put16(&mut out, when.date);
        put32(&mut out, p.crc);
        put32(&mut out, p.csize);
        put32(&mut out, p.size);
        put16(&mut out, p.name.len() as u16);
        put16(&mut out, 0); // extra
        put16(&mut out, 0); // comment
        put16(&mut out, 0); // disk
        put16(&mut out, 0); // internal attributes
        put32(&mut out, (p.mode << 16) | if p.mode == DIR_MODE { 0x10 } else { 0 });
        put32(&mut out, p.offset);
        out.extend_from_slice(p.name.as_bytes());
    }
    let cd_size = u32_of(out.len())? - cd_start;
    put32(&mut out, 0x0605_4b50);
    put16(&mut out, 0);
    put16(&mut out, 0);
    put16(&mut out, packed.len() as u16);
    put16(&mut out, packed.len() as u16);
    put32(&mut out, cd_size);
    put32(&mut out, cd_start);
    put16(&mut out, 0);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::DeflateDecoder;
    use std::io::Read;

    /// Minimal reader: `(name, data, mode)` of every central-directory entry, CRC-checked.
    pub(crate) fn read_zip(z: &[u8]) -> Vec<(String, Vec<u8>, u32)> {
        let u16at = |i: usize| u16::from_le_bytes([z[i], z[i + 1]]) as usize;
        let u32at = |i: usize| u32::from_le_bytes([z[i], z[i + 1], z[i + 2], z[i + 3]]) as usize;
        let eocd = z.len() - 22;
        assert_eq!(u32at(eocd), 0x0605_4b50);
        let (n, mut at) = (u16at(eocd + 10), u32at(eocd + 16));
        let mut out = Vec::new();
        for _ in 0..n {
            assert_eq!(u32at(at), 0x0201_4b50);
            let (method, crc, csize, size) = (u16at(at + 10), u32at(at + 16), u32at(at + 20), u32at(at + 24));
            let (nl, el, cl) = (u16at(at + 28), u16at(at + 30), u16at(at + 32));
            let mode = (u32at(at + 38) >> 16) as u32;
            let off = u32at(at + 42);
            let name = String::from_utf8(z[at + 46..at + 46 + nl].to_vec()).unwrap();
            let lh = off + 30 + u16at(off + 26) + u16at(off + 28);
            let raw = &z[lh..lh + csize];
            let data = if method == 8 {
                let mut d = Vec::new();
                DeflateDecoder::new(raw).read_to_end(&mut d).unwrap();
                d
            } else {
                raw.to_vec()
            };
            assert_eq!(data.len(), size);
            let mut c = Crc::new();
            c.update(&data);
            assert_eq!(c.sum() as usize, crc, "{name}");
            out.push((name, data, mode));
            at += 46 + nl + el + cl;
        }
        out
    }

    fn f(name: &str, data: &[u8], method: Method) -> File {
        File { name: name.into(), data: data.to_vec(), method }
    }

    #[test]
    fn dos_time_known_values_and_clamping() {
        assert_eq!(DosTime::from_unix(0), DosTime::EPOCH);
        assert_eq!(DosTime::from_unix(-5), DosTime::EPOCH);
        // 2023-11-14 22:13:20 UTC
        let t = DosTime::from_unix(1_700_000_000);
        assert_eq!(t.date, ((2023 - 1980) << 9) | (11 << 5) | 14);
        assert_eq!(t.time, (22 << 11) | (13 << 5) | 10);
        // 2000-02-29 (leap day)
        assert_eq!(DosTime::from_unix(951_782_400).date, ((2000 - 1980) << 9) | (2 << 5) | 29);
        let max = DosTime::from_unix(i64::MAX);
        assert_eq!(max.date, ((2107 - 1980) << 9) | (12 << 5) | 31);
    }

    #[test]
    fn roundtrip_sorted_with_folders_and_modes() {
        let text = "hello hello hello hello hello hello ".repeat(20);
        let files = [
            f("r/web/b.woff2", &[1, 2, 3, 4], Method::Store),
            f("r/README.txt", text.as_bytes(), Method::Deflate),
            f("r/fonts/a.ttf", &[9; 500], Method::Deflate),
            f("r/empty.txt", b"", Method::Deflate),
        ];
        let z = write_zip(&files, DosTime::EPOCH).unwrap();
        let got = read_zip(&z);
        let names: Vec<_> = got.iter().map(|(n, _, _)| n.as_str()).collect();
        assert_eq!(
            names,
            ["r/", "r/README.txt", "r/empty.txt", "r/fonts/", "r/fonts/a.ttf", "r/web/", "r/web/b.woff2"]
        );
        assert_eq!(got[1].1, text.as_bytes());
        assert_eq!(got[4].1, vec![9; 500]);
        assert_eq!(got[6].1, [1, 2, 3, 4]);
        assert_eq!(got[0].2, 0o040_755);
        assert_eq!(got[1].2, 0o100_644);
        assert!(z.len() < text.len() + 500, "deflate is used");
        assert_eq!(z, write_zip(&files, DosTime::EPOCH).unwrap(), "deterministic");
        // input order does not matter
        let mut rev: Vec<File> = files.into_iter().collect();
        rev.reverse();
        assert_eq!(z, write_zip(&rev, DosTime::EPOCH).unwrap());
    }

    #[test]
    fn incompressible_data_is_stored() {
        let noise: Vec<u8> = (0..300u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        let z = write_zip(&[f("x.bin", &noise, Method::Deflate)], DosTime::EPOCH).unwrap();
        assert_eq!(read_zip(&z)[0].1, noise);
    }
}
