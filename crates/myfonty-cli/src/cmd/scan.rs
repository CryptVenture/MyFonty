use std::fmt::Write as _;
use std::path::Path;

use myfonty_core::{Diagnostic, Mapping, ScanEntry, ScanResult};
use serde::Serialize;

use super::{print_json, print_out};
use crate::cli::ScanArgs;
use crate::error::CliError;
use crate::overrides::{self, Resolved};
use crate::ui::{self, Ui};

/// Stable JSON shape of one mapping. (`Mapping` in core is not `Serialize`; this is the
/// documented wire format, see docs/CLI.md.)
#[derive(Debug, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum MappingJson {
    Notdef,
    Codepoint { codepoint: u32, text: String },
    Ligature { codepoints: Vec<u32>, text: String },
    Alternate { base: Box<MappingJson>, tag: String },
    Unmapped,
}

impl MappingJson {
    pub fn from_mapping(m: &Mapping) -> Self {
        match m {
            Mapping::NotDef => MappingJson::Notdef,
            Mapping::Codepoint(c) => MappingJson::Codepoint { codepoint: *c as u32, text: c.to_string() },
            Mapping::Ligature(cs) => {
                MappingJson::Ligature { codepoints: cs.iter().map(|c| *c as u32).collect(), text: cs.iter().collect() }
            }
            Mapping::Alternate { base, tag } => {
                MappingJson::Alternate { base: Box::new(Self::from_mapping(base)), tag: tag.clone() }
            }
            #[allow(unreachable_patterns)]
            _ => MappingJson::Unmapped,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct EntryJson {
    pub file: String,
    pub stem: String,
    pub mapping: MappingJson,
    pub glyph_name: String,
}

#[derive(Debug, Serialize)]
pub struct ScanJson<'a> {
    pub entries: Vec<EntryJson>,
    pub diagnostics: &'a [Diagnostic],
}

fn entry_json(e: &ScanEntry) -> EntryJson {
    EntryJson {
        file: e.file.display().to_string(),
        stem: e.stem.clone(),
        mapping: MappingJson::from_mapping(&e.mapping),
        glyph_name: e.glyph_name.clone(),
    }
}

pub fn to_json(r: &ScanResult) -> ScanJson<'_> {
    ScanJson { entries: r.entries.iter().map(entry_json).collect(), diagnostics: &r.diagnostics }
}

fn ucode(c: char) -> String {
    format!("U+{:04X}", c as u32)
}

/// Human description of a mapping, e.g. `U+0041 'A'`, `liga U+0066 U+0069 "fi"`.
pub fn describe(m: &Mapping) -> String {
    match m {
        Mapping::NotDef => ".notdef".into(),
        Mapping::Codepoint(c) if c.is_control() || c.is_whitespace() => ucode(*c),
        Mapping::Codepoint(c) => format!("{} '{c}'", ucode(*c)),
        Mapping::Ligature(cs) => {
            let codes: Vec<_> = cs.iter().map(|c| ucode(*c)).collect();
            let text: String = cs.iter().collect();
            format!("liga {} \"{text}\"", codes.join(" "))
        }
        Mapping::Alternate { base, tag } => format!("{} .{tag}", describe(base)),
        #[allow(unreachable_patterns)]
        _ => "(unmapped)".into(),
    }
}

fn is_unmapped(m: &Mapping) -> bool {
    !matches!(m, Mapping::NotDef | Mapping::Codepoint(_) | Mapping::Ligature(_) | Mapping::Alternate { .. })
}

fn shown(file: &Path, root: &Path) -> String {
    file.strip_prefix(root).unwrap_or(file).display().to_string()
}

/// Render the aligned table (header + one row per file).
pub fn table(r: &ScanResult, root: &Path) -> String {
    let rows: Vec<[String; 3]> =
        r.entries.iter().map(|e| [shown(&e.file, root), describe(&e.mapping), e.glyph_name.clone()]).collect();
    let head = ["FILE", "MAPPING", "GLYPH"];
    let mut w = head.map(str::len);
    for row in &rows {
        for (i, c) in row.iter().enumerate() {
            w[i] = w[i].max(c.chars().count());
        }
    }
    let mut s = String::new();
    let mut line = |cells: &[String; 3]| {
        let _ = writeln!(s, "{:<w0$}  {:<w1$}  {}", cells[0], cells[1], cells[2], w0 = w[0], w1 = w[1]);
    };
    line(&head.map(String::from));
    for row in &rows {
        line(row);
    }
    s
}

pub fn run(args: ScanArgs, ui: &Ui) -> Result<(), CliError> {
    let Resolved { config, .. } = overrides::resolve(args.dir.as_deref(), args.config.as_deref(), &args.cfg)?;
    let result = myfonty_core::scan(&config)?;
    if args.json {
        print_json(&to_json(&result))?;
    } else {
        print_out(&table(&result, &config.input.dir))?;
    }
    ui.diagnostics_strict(&result.diagnostics, config.strict);
    let unmapped = result.entries.iter().filter(|e| is_unmapped(&e.mapping)).count();
    let ligatures = result.entries.iter().filter(|e| matches!(e.mapping, Mapping::Ligature(_))).count();
    ui.log(format!(
        "{} file(s): {} mapped, {} ligature(s), {} unmapped",
        result.entries.len(),
        result.entries.len() - unmapped,
        ligatures,
        unmapped
    ));
    if ui::is_failure(&result.diagnostics, config.strict) {
        return Err(CliError::Failed);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn entry(name: &str, m: Mapping, g: &str) -> ScanEntry {
        ScanEntry {
            file: PathBuf::from("/in").join(name),
            stem: name.trim_end_matches(".svg").into(),
            mapping: m,
            glyph_name: g.into(),
        }
    }

    fn sample() -> ScanResult {
        ScanResult {
            entries: vec![
                entry("A.svg", Mapping::Codepoint('A'), "A"),
                entry("f_i.svg", Mapping::Ligature(vec!['f', 'i']), "f_i"),
                entry(
                    "a.alt.svg",
                    Mapping::Alternate { base: Box::new(Mapping::Codepoint('a')), tag: "alt".into() },
                    "a.alt",
                ),
                entry("logo.svg", Mapping::Unmapped, "logo"),
                entry(".notdef.svg", Mapping::NotDef, ".notdef"),
            ],
            diagnostics: vec![Diagnostic::warning("MF013", "logo is unmapped").with_file("/in/logo.svg")],
        }
    }

    #[test]
    fn table_is_aligned_and_relative() {
        let t = table(&sample(), Path::new("/in"));
        let lines: Vec<_> = t.lines().collect();
        assert_eq!(lines.len(), 6);
        assert!(lines[0].starts_with("FILE"));
        assert!(lines[1].contains("U+0041 'A'"));
        assert!(lines[2].contains("liga U+0066 U+0069 \"fi\""));
        assert!(lines[3].contains("U+0061 'a' .alt"));
        assert!(lines[4].contains("(unmapped)"));
        assert!(!t.contains("/in/"));
        // columns line up
        let col = lines[1].find("U+").unwrap();
        assert_eq!(lines[0].find("MAPPING").unwrap(), col);
    }

    #[test]
    fn json_schema() {
        let r = sample();
        let v = serde_json::to_value(to_json(&r)).unwrap();
        assert_eq!(v["entries"][0]["mapping"], serde_json::json!({"kind":"codepoint","codepoint":65,"text":"A"}));
        assert_eq!(v["entries"][1]["mapping"]["kind"], "ligature");
        assert_eq!(v["entries"][2]["mapping"]["base"]["codepoint"], 97);
        assert_eq!(v["entries"][3]["mapping"]["kind"], "unmapped");
        assert_eq!(v["diagnostics"][0]["code"], "MF013");
        assert_eq!(v["diagnostics"][0]["severity"], "warning");
    }
}
