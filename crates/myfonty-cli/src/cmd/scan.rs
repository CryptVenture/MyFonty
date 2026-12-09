use std::fmt::Write as _;
use std::path::Path;

use myfonty_core::{Diagnostic, ItalicScan, Mapping, MasterScan, ScanEntry, ScanResult};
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
    /// The weight folders of a multi-weight project (absent for single-style projects).
    #[serde(skip_serializing_if = "<[MasterScan]>::is_empty")]
    pub weights: &'a [MasterScan],
    /// Italic coverage (only when the project makes an italic companion).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<&'a ItalicScan>,
}

fn entry_json(e: &ScanEntry) -> EntryJson {
    EntryJson {
        file: e.file.display().to_string(),
        stem: e.stem.clone(),
        mapping: MappingJson::from_mapping(&e.mapping),
        glyph_name: e.glyph_name.clone(),
    }
}

pub fn to_json<'a>(r: &'a ScanResult, weights: &'a [MasterScan], italic: Option<&'a ItalicScan>) -> ScanJson<'a> {
    ScanJson { entries: r.entries.iter().map(entry_json).collect(), diagnostics: &r.diagnostics, weights, italic }
}

/// How much of the italic is drawn and which glyphs are synthesized.
pub fn italic_summary(s: &ItalicScan) -> String {
    let mut o = format!("italic: {} of {} glyph(s) drawn, {} synthesized", s.drawn, s.total, s.synthesized);
    if s.dir.is_none() {
        o.push_str(" (no italic folder: every glyph is slanted from the upright)");
    } else if !s.fallback.is_empty() {
        let shown: Vec<&str> = s.fallback.iter().take(12).map(String::as_str).collect();
        o.push_str(&format!(
            "\n  synthesized: {}{}",
            shown.join(", "),
            if s.fallback.len() > shown.len() { ", ..." } else { "" }
        ));
    }
    if !s.extra.is_empty() {
        o.push_str(&format!("\n  ignored (not in the upright folder): {}", s.extra.join(", ")));
    }
    o
}

/// Table of the weight folders: how many glyph files each has and which base glyphs it lacks.
pub fn weights_table(weights: &[MasterScan]) -> String {
    let mut s = String::from("\nWEIGHT FOLDERS\n");
    let w = weights.iter().map(|m| m.name.chars().count()).max().unwrap_or(0).max(4);
    for m in weights {
        let source = if m.base {
            "base".to_string()
        } else if m.synthetic {
            "synthesized from the base".to_string()
        } else {
            let mut t = format!("{} file(s)", m.files);
            if !m.missing.is_empty() {
                let shown: Vec<&str> = m.missing.iter().take(8).map(String::as_str).collect();
                let more = m.missing.len().saturating_sub(shown.len());
                t.push_str(&format!(", missing {}: {}", m.missing.len(), shown.join(" ")));
                if more > 0 {
                    t.push_str(&format!(" (+{more} more)"));
                }
            }
            if !m.extra.is_empty() {
                t.push_str(&format!(", {} not in the base (ignored)", m.extra.len()));
            }
            t
        };
        let dir = m.dir.as_ref().map(|d| format!("  {}", d.display())).unwrap_or_default();
        let _ = writeln!(s, "{:<w$}  {:>4}  {source}{dir}", m.name, m.weight);
    }
    s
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
    let weights = myfonty_core::scan_weights(&config)?;
    let italic = (config.italic.enabled || config.italic.dir.is_some())
        .then(|| myfonty_core::scan_italic(&config))
        .transpose()?;
    if args.json {
        print_json(&to_json(&result, &weights, italic.as_ref()))?;
    } else {
        print_out(&table(&result, &config.input.dir))?;
        if !weights.is_empty() {
            print_out(&weights_table(&weights))?;
        }
    }
    ui.diagnostics_strict(&result.diagnostics, config.strict);
    for m in &weights {
        ui.diagnostics_strict(&m.diagnostics, config.strict);
    }
    if let Some(s) = &italic {
        ui.diagnostics_strict(&s.diagnostics, config.strict);
        ui.log(italic_summary(s));
    }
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
        let v = serde_json::to_value(to_json(&r, &[], None)).unwrap();
        assert!(v.get("weights").is_none());
        assert_eq!(v["entries"][0]["mapping"], serde_json::json!({"kind":"codepoint","codepoint":65,"text":"A"}));
        assert_eq!(v["entries"][1]["mapping"]["kind"], "ligature");
        assert_eq!(v["entries"][2]["mapping"]["base"]["codepoint"], 97);
        assert_eq!(v["entries"][3]["mapping"]["kind"], "unmapped");
        assert_eq!(v["diagnostics"][0]["code"], "MF013");
        assert_eq!(v["diagnostics"][0]["severity"], "warning");
    }

    #[test]
    fn weight_folder_table_and_json() {
        let ms = vec![
            MasterScan {
                name: "Light".into(),
                weight: 300,
                base: false,
                dir: None,
                synthetic: true,
                files: 0,
                missing: vec![],
                extra: vec![],
                diagnostics: vec![],
            },
            MasterScan {
                name: "Regular".into(),
                weight: 400,
                base: true,
                dir: Some("regular".into()),
                synthetic: false,
                files: 3,
                missing: vec![],
                extra: vec![],
                diagnostics: vec![],
            },
            MasterScan {
                name: "Bold".into(),
                weight: 700,
                base: false,
                dir: Some("bold".into()),
                synthetic: false,
                files: 2,
                missing: vec!["B".into()],
                extra: vec!["D".into()],
                diagnostics: vec![],
            },
        ];
        let t = weights_table(&ms);
        assert!(t.contains("WEIGHT FOLDERS"));
        assert!(t.contains("synthesized from the base"));
        assert!(t.contains("2 file(s), missing 1: B, 1 not in the base (ignored)"), "{t}");
        let r = sample();
        let v = serde_json::to_value(to_json(&r, &ms, None)).unwrap();
        assert_eq!(v["weights"][2]["missing"], serde_json::json!(["B"]));
        assert_eq!(v["weights"][0]["synthetic"], true);
    }
}
