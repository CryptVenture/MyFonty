//! Wire types that exist only because a core type is not `Serialize`
//! (`ScanResult`, `Error`). Everything else crosses the boundary as the model type.

use myfonty_core::{Diagnostic, Error, ItalicScan, Mapping, MasterScan, ScanEntry, ScanResult};
use serde::Serialize;

/// Flattened [`Mapping`] so the UI never has to understand a recursive enum.
#[derive(Debug, Serialize, PartialEq)]
pub struct MappingView {
    /// `notdef` | `codepoint` | `ligature` | `alternate` | `unmapped`
    pub kind: &'static str,
    /// Scalar values (`char as u32`). For alternates, the base's values.
    pub codepoints: Vec<u32>,
    /// Alternate feature tag (`ss01`, `alt`, ...).
    pub tag: Option<String>,
    /// For alternates: the base's kind (`codepoint` | `ligature` | ...).
    pub base_kind: Option<&'static str>,
}

impl MappingView {
    fn leaf(kind: &'static str, codepoints: Vec<u32>) -> Self {
        Self { kind, codepoints, tag: None, base_kind: None }
    }
}

impl From<&Mapping> for MappingView {
    fn from(m: &Mapping) -> Self {
        match m {
            Mapping::NotDef => Self::leaf("notdef", vec![]),
            Mapping::Codepoint(c) => Self::leaf("codepoint", vec![*c as u32]),
            Mapping::Ligature(cs) => Self::leaf("ligature", cs.iter().map(|c| *c as u32).collect()),
            Mapping::Unmapped => Self::leaf("unmapped", vec![]),
            Mapping::Alternate { base, tag } => {
                let b = MappingView::from(base.as_ref());
                Self { kind: "alternate", codepoints: b.codepoints, tag: Some(tag.clone()), base_kind: Some(b.kind) }
            }
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ScanEntryView {
    pub file: String,
    pub stem: String,
    pub glyph_name: String,
    pub mapping: MappingView,
}

impl From<&ScanEntry> for ScanEntryView {
    fn from(e: &ScanEntry) -> Self {
        Self {
            file: e.file.to_string_lossy().into_owned(),
            stem: e.stem.clone(),
            glyph_name: e.glyph_name.clone(),
            mapping: (&e.mapping).into(),
        }
    }
}

/// One weight of a multi-weight project and how complete its folder is (the file table shows it).
#[derive(Debug, Serialize, PartialEq)]
pub struct MasterView {
    pub name: String,
    pub weight: u16,
    /// The base master (`input.dir`).
    pub base: bool,
    /// Folder of a drawn weight; `None` for synthesized ones.
    pub dir: Option<String>,
    pub synthetic: bool,
    pub files: usize,
    /// Stems the base folder has and this one lacks.
    pub missing: Vec<String>,
    /// Stems this folder has that the base lacks.
    pub extra: Vec<String>,
    pub diagnostics: Vec<Diagnostic>,
}

impl From<MasterScan> for MasterView {
    fn from(m: MasterScan) -> Self {
        Self {
            name: m.name,
            weight: m.weight,
            base: m.base,
            dir: m.dir.map(|d| d.to_string_lossy().into_owned()),
            synthetic: m.synthetic,
            files: m.files,
            missing: m.missing,
            extra: m.extra,
            diagnostics: m.diagnostics,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ScanView {
    pub entries: Vec<ScanEntryView>,
    pub diagnostics: Vec<Diagnostic>,
    /// Weight folders sorted by weight (base included); empty for a single-style project.
    pub masters: Vec<MasterView>,
    /// Which glyphs the italic folder draws and which are synthesized (absent unless the project
    /// has an italic companion or an italic folder).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<ItalicScan>,
}

impl From<ScanResult> for ScanView {
    fn from(r: ScanResult) -> Self {
        Self {
            entries: r.entries.iter().map(Into::into).collect(),
            diagnostics: r.diagnostics,
            masters: Vec::new(),
            italic: None,
        }
    }
}

impl ScanView {
    pub fn with_masters(mut self, masters: Vec<MasterScan>) -> Self {
        self.masters = masters.into_iter().map(Into::into).collect();
        self
    }

    pub fn with_italic(mut self, italic: Option<ItalicScan>) -> Self {
        self.italic = italic;
        self
    }
}

/// Error as the UI receives it (the promise rejects with this object).
#[derive(Debug, Serialize)]
pub struct UiError {
    /// `io` | `config` | `svg` | `build` | `not-implemented` | `diagnostics` | `busy` | `other`
    pub kind: &'static str,
    pub message: String,
    pub diagnostics: Vec<Diagnostic>,
}

impl UiError {
    pub fn new(kind: &'static str, message: impl Into<String>) -> Self {
        Self { kind, message: message.into(), diagnostics: Vec::new() }
    }
}

impl From<Error> for UiError {
    fn from(e: Error) -> Self {
        let message = e.to_string();
        match e {
            Error::Io { .. } => Self::new("io", message),
            Error::Config(_) => Self::new("config", message),
            Error::Svg { .. } => Self::new("svg", message),
            Error::Build(_) => Self::new("build", message),
            Error::NotImplemented(_) => Self::new("not-implemented", message),
            Error::Diagnostics(diagnostics) => Self { kind: "diagnostics", message, diagnostics },
            // The model enum may grow; never fail to compile the UI because of it.
            #[allow(unreachable_patterns)]
            _ => Self::new("other", message),
        }
    }
}

pub type UiResult<T> = Result<T, UiError>;

#[cfg(test)]
mod tests {
    use super::*;
    use myfonty_core::Diagnostic;

    #[test]
    fn mapping_views_flatten_alternates() {
        let m = Mapping::Alternate { base: Box::new(Mapping::Codepoint('g')), tag: "ss01".into() };
        let v = MappingView::from(&m);
        assert_eq!(v.kind, "alternate");
        assert_eq!(v.codepoints, vec![0x67]);
        assert_eq!(v.tag.as_deref(), Some("ss01"));
        assert_eq!(v.base_kind, Some("codepoint"));
        assert_eq!(MappingView::from(&Mapping::Ligature(vec!['f', 'i'])).codepoints, vec![0x66, 0x69]);
        assert_eq!(MappingView::from(&Mapping::Unmapped).kind, "unmapped");
    }

    #[test]
    fn scan_view_carries_weight_folder_coverage() {
        let base = ScanView::from(ScanResult::default());
        assert!(base.masters.is_empty());
        let m = MasterScan {
            name: "Bold".into(),
            weight: 700,
            base: false,
            dir: Some("/x/Bold".into()),
            synthetic: false,
            files: 2,
            missing: vec!["B".into()],
            extra: vec![],
            diagnostics: vec![],
        };
        let v = base.with_masters(vec![m]);
        let json = serde_json::to_value(&v).unwrap();
        assert_eq!(json["masters"][0]["missing"][0], "B");
        assert_eq!(json["masters"][0]["dir"], "/x/Bold");
    }

    #[test]
    fn scan_view_carries_italic_coverage_only_when_there_is_one() {
        let none = serde_json::to_value(ScanView::from(ScanResult::default())).unwrap();
        assert!(none.get("italic").is_none());
        let s = ItalicScan {
            enabled: true,
            angle: 12.0,
            dir: Some("/x/Italic".into()),
            files: 2,
            drawn: 1,
            synthesized: 1,
            total: 2,
            fallback: vec!["B".into()],
            extra: vec![],
            diagnostics: vec![],
        };
        let json = serde_json::to_value(ScanView::from(ScanResult::default()).with_italic(Some(s))).unwrap();
        assert_eq!(json["italic"]["drawn"], 1);
        assert_eq!(json["italic"]["fallback"][0], "B");
    }

    #[test]
    fn errors_keep_their_kind_and_diagnostics() {
        let e: UiError = Error::NotImplemented("import::scan").into();
        assert_eq!(e.kind, "not-implemented");
        assert!(e.message.contains("import::scan"));
        let e: UiError = Error::Diagnostics(vec![Diagnostic::error("MF011", "dup")]).into();
        assert_eq!(e.kind, "diagnostics");
        assert_eq!(e.diagnostics.len(), 1);
        let json = serde_json::to_value(UiError::new("io", "x")).unwrap();
        assert_eq!(json["kind"], "io");
    }
}
