use std::fmt::Write as _;
use std::path::Path;

use read_fonts::tables::name::NameId;
use read_fonts::{FontRef, TableProvider};
use serde::Serialize;

use super::{human_size, print_json, print_out};
use crate::cli::InfoArgs;
use crate::error::CliError;
use crate::ui::Ui;

#[derive(Debug, Serialize, Default)]
pub struct TableInfo {
    pub tag: String,
    pub length: u32,
}

#[derive(Debug, Serialize, Default)]
pub struct NamesInfo {
    pub family: Option<String>,
    pub subfamily: Option<String>,
    pub full_name: Option<String>,
    pub postscript_name: Option<String>,
    pub version: Option<String>,
    pub copyright: Option<String>,
    pub trademark: Option<String>,
    pub designer: Option<String>,
    pub license: Option<String>,
    pub license_url: Option<String>,
}

#[derive(Debug, Serialize, Default)]
pub struct MetricsInfo {
    pub units_per_em: Option<u16>,
    pub ascent: Option<i16>,
    pub descent: Option<i16>,
    pub line_gap: Option<i16>,
    pub cap_height: Option<i16>,
    pub x_height: Option<i16>,
    pub weight_class: Option<u16>,
    pub width_class: Option<u16>,
    pub italic_angle: Option<f64>,
}

#[derive(Debug, Serialize, Default)]
pub struct AxisInfo {
    pub tag: String,
    pub min: f64,
    pub default: f64,
    pub max: f64,
}

#[derive(Debug, Serialize, Default)]
pub struct InstanceInfo {
    pub name: Option<String>,
    /// Axis values in axis order.
    pub coordinates: Vec<f64>,
}

/// `fvar` summary of a variable font.
#[derive(Debug, Serialize, Default)]
pub struct VariationInfo {
    pub axes: Vec<AxisInfo>,
    pub instances: Vec<InstanceInfo>,
}

#[derive(Debug, Serialize, Default)]
pub struct FontInfo {
    pub file: String,
    pub size: u64,
    /// `truetype`, `cff`, `woff`, `woff2`, ...
    pub flavor: String,
    pub glyph_count: Option<u16>,
    pub mapped_codepoints: Option<usize>,
    pub names: NamesInfo,
    pub metrics: MetricsInfo,
    pub tables: Vec<TableInfo>,
    /// Axes and named instances of a variable font (`fvar`); absent for static fonts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variation: Option<VariationInfo>,
    /// Extra note, e.g. for compressed web containers that are only summarised.
    pub note: Option<String>,
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn be16(b: &[u8], at: usize) -> Option<u16> {
    b.get(at..at + 2).map(|s| u16::from_be_bytes([s[0], s[1]]))
}

fn tag_str(t: [u8; 4]) -> String {
    t.iter().map(|&c| if c.is_ascii_graphic() || c == b' ' { c as char } else { '?' }).collect()
}

fn name(font: &FontRef, id: NameId) -> Option<String> {
    let name = font.name().ok()?;
    let data = name.string_data();
    let records = name.name_record();
    // Prefer Windows (3) / Unicode (0) records, which are UTF-16 and never lossy.
    let pick = |want: fn(u16) -> bool| {
        records
            .iter()
            .filter(|r| r.name_id() == id && want(r.platform_id()))
            .find_map(|r| r.string(data).ok().map(|s| s.to_string()))
    };
    pick(|p| p == 3 || p == 0).or_else(|| pick(|_| true)).filter(|s| !s.is_empty())
}

fn variation_info(font: &FontRef) -> Option<VariationInfo> {
    let fvar = font.fvar().ok()?;
    let arrays = fvar.axis_instance_arrays().ok()?;
    let axes = arrays
        .axes()
        .iter()
        .map(|a| AxisInfo {
            tag: tag_str(a.axis_tag().to_be_bytes()),
            min: a.min_value().to_f64(),
            default: a.default_value().to_f64(),
            max: a.max_value().to_f64(),
        })
        .collect();
    let instances = arrays
        .instances()
        .iter()
        .filter_map(Result::ok)
        .map(|i| InstanceInfo {
            name: name(font, i.subfamily_name_id),
            coordinates: i.coordinates.iter().map(|c| c.get().to_f64()).collect(),
        })
        .collect();
    Some(VariationInfo { axes, instances })
}

fn info_sfnt(path: &Path, bytes: &[u8]) -> Result<FontInfo, String> {
    let font = FontRef::new(bytes).map_err(|e| format!("not a readable TrueType/OpenType font: {e}"))?;
    let mut info = FontInfo {
        file: path.display().to_string(),
        size: bytes.len() as u64,
        flavor: if font.table_data(read_fonts::types::Tag::new(b"CFF ")).is_some()
            || font.table_data(read_fonts::types::Tag::new(b"CFF2")).is_some()
        {
            "cff".into()
        } else {
            "truetype".into()
        },
        ..Default::default()
    };
    info.tables = font
        .table_directory
        .table_records()
        .iter()
        .map(|r| TableInfo { tag: tag_str(r.tag().to_be_bytes()), length: r.length() })
        .collect();
    info.variation = variation_info(&font);
    info.glyph_count = font.maxp().ok().map(|m| m.num_glyphs());
    info.names = NamesInfo {
        family: name(&font, NameId::FAMILY_NAME),
        subfamily: name(&font, NameId::SUBFAMILY_NAME),
        full_name: name(&font, NameId::FULL_NAME),
        postscript_name: name(&font, NameId::POSTSCRIPT_NAME),
        version: name(&font, NameId::VERSION_STRING),
        copyright: name(&font, NameId::COPYRIGHT_NOTICE),
        trademark: name(&font, NameId::TRADEMARK),
        designer: name(&font, NameId::DESIGNER),
        license: name(&font, NameId::LICENSE_DESCRIPTION),
        license_url: name(&font, NameId::LICENSE_URL),
    };
    let m = &mut info.metrics;
    m.units_per_em = font.head().ok().map(|h| h.units_per_em());
    if let Ok(h) = font.hhea() {
        m.ascent = Some(h.ascender().to_i16());
        m.descent = Some(h.descender().to_i16());
        m.line_gap = Some(h.line_gap().to_i16());
    }
    if let Ok(os2) = font.os2() {
        m.weight_class = Some(os2.us_weight_class());
        m.width_class = Some(os2.us_width_class());
        m.cap_height = os2.s_cap_height();
        m.x_height = os2.sx_height();
    }
    if let Ok(post) = font.post() {
        m.italic_angle = Some(post.italic_angle().to_f64());
    }
    info.mapped_codepoints = font.cmap().ok().map(|c| {
        let mut set = std::collections::BTreeSet::new();
        for rec in c.encoding_records() {
            if let Ok(st) = rec.subtable(c.offset_data()) {
                set.extend(st.iter().map(|(cp, _gid)| cp));
            }
        }
        set.len()
    });
    Ok(info)
}

/// WOFF / WOFF2 are compressed: summarise the container header only.
fn info_web(path: &Path, bytes: &[u8]) -> Option<FontInfo> {
    let flavor = match bytes.get(..4)? {
        b"wOFF" => "woff",
        b"wOF2" => "woff2",
        _ => return None,
    };
    let sfnt_flavor = be32(bytes, 4)?;
    let num_tables = be16(bytes, 12)?;
    let mut info = FontInfo {
        file: path.display().to_string(),
        size: bytes.len() as u64,
        flavor: flavor.into(),
        note: Some(format!(
            "{} container with {} sfnt (compressed; {} tables). Run `myfonty info` on the uncompressed TTF/OTF for names and metrics.",
            flavor.to_uppercase(),
            if sfnt_flavor == 0x4F54_544F { "CFF" } else { "TrueType" },
            num_tables
        )),
        ..Default::default()
    };
    if flavor == "woff" {
        info.tables = (0..num_tables as usize)
            .filter_map(|i| {
                let at = 44 + i * 20;
                Some(TableInfo { tag: tag_str(bytes.get(at..at + 4)?.try_into().ok()?), length: be32(bytes, at + 12)? })
            })
            .collect();
    }
    Some(info)
}

pub fn read_info(path: &Path) -> Result<FontInfo, CliError> {
    let bytes = std::fs::read(path).map_err(|e| CliError::io(&path.display().to_string(), e))?;
    if let Some(i) = info_web(path, &bytes) {
        return Ok(i);
    }
    info_sfnt(path, &bytes).map_err(|m| CliError::Core(myfonty_core::Error::Build(format!("{}: {m}", path.display()))))
}

fn opt<T: std::fmt::Display>(v: &Option<T>) -> String {
    v.as_ref().map_or_else(|| "-".to_string(), ToString::to_string)
}

pub fn render(i: &FontInfo) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "File:        {} ({}, {})", i.file, human_size(i.size), i.flavor);
    if let Some(n) = &i.note {
        let _ = writeln!(s, "Note:        {n}");
    }
    let n = &i.names;
    for (label, v) in [
        ("Family", &n.family),
        ("Style", &n.subfamily),
        ("Full name", &n.full_name),
        ("PostScript", &n.postscript_name),
        ("Version", &n.version),
        ("Designer", &n.designer),
        ("Copyright", &n.copyright),
        ("Trademark", &n.trademark),
        ("License", &n.license),
        ("License URL", &n.license_url),
    ] {
        if v.is_some() {
            let _ = writeln!(s, "{:<12} {}", format!("{label}:"), opt(v));
        }
    }
    let m = &i.metrics;
    if m.units_per_em.is_some() {
        let _ = writeln!(s, "Glyphs:      {}   Mapped codepoints: {}", opt(&i.glyph_count), opt(&i.mapped_codepoints));
        let _ = writeln!(s, "Units/em:    {}", opt(&m.units_per_em));
        let _ = writeln!(
            s,
            "Ascent:      {}   Descent: {}   Line gap: {}",
            opt(&m.ascent),
            opt(&m.descent),
            opt(&m.line_gap)
        );
        let _ = writeln!(s, "Cap height:  {}   x-height: {}", opt(&m.cap_height), opt(&m.x_height));
        let _ = writeln!(
            s,
            "Weight:      {}   Width: {}   Italic angle: {}",
            opt(&m.weight_class),
            opt(&m.width_class),
            opt(&m.italic_angle)
        );
    }
    if let Some(v) = &i.variation {
        for a in &v.axes {
            let _ = writeln!(s, "Axis:        {}  {} .. {} (default {})", a.tag, a.min, a.max, a.default);
        }
        if !v.instances.is_empty() {
            let list: Vec<String> = v
                .instances
                .iter()
                .map(|n| {
                    let coords = n.coordinates.iter().map(ToString::to_string).collect::<Vec<_>>().join(",");
                    format!("{} ({coords})", n.name.as_deref().unwrap_or("?"))
                })
                .collect();
            let _ = writeln!(s, "Instances:   {}", list.join(", "));
        }
    }
    if !i.tables.is_empty() {
        let _ = writeln!(s, "Tables ({}):", i.tables.len());
        for t in &i.tables {
            let _ = writeln!(s, "  {:<5} {:>9} bytes", t.tag, t.length);
        }
    }
    s
}

pub fn run(args: InfoArgs, _ui: &Ui) -> Result<(), CliError> {
    let info = read_info(&args.font)?;
    if args.json { print_json(&info) } else { print_out(&render(&info)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_is_io_error() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(read_info(&t.path().join("x.ttf")).unwrap_err().exit_code(), 3);
    }

    #[test]
    fn garbage_is_a_build_error_not_a_panic() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("x.ttf");
        std::fs::write(&p, b"not a font at all").unwrap();
        assert_eq!(read_info(&p).unwrap_err().exit_code(), 1);
        std::fs::write(&p, b"").unwrap();
        assert_eq!(read_info(&p).unwrap_err().exit_code(), 1);
    }

    #[test]
    fn woff_header_summary() {
        let mut b = Vec::new();
        b.extend_from_slice(b"wOFF");
        b.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        b.extend_from_slice(&[0; 4]); // length
        b.extend_from_slice(&1u16.to_be_bytes()); // numTables
        b.extend_from_slice(&[0; 30]);
        // table directory entry at 44: tag, offset, compLen, origLen, checksum
        b.truncate(44);
        b.extend_from_slice(b"head");
        b.extend_from_slice(&[0; 4]);
        b.extend_from_slice(&[0; 4]);
        b.extend_from_slice(&54u32.to_be_bytes());
        b.extend_from_slice(&[0; 4]);
        let i = info_web(Path::new("a.woff"), &b).unwrap();
        assert_eq!(i.flavor, "woff");
        assert_eq!(i.tables[0].tag, "head");
        assert_eq!(i.tables[0].length, 54);
        assert!(info_web(Path::new("a.ttf"), b"\0\x01\0\0").is_none());
    }
}
