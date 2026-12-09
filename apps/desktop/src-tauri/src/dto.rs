//! Wire types that exist only because a core type is not `Serialize`
//! (`ScanResult`, `Error`). Everything else crosses the boundary as the model type.

use myfonty_core::{Diagnostic, Error, Mapping, ScanEntry, ScanResult};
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

#[derive(Debug, Serialize)]
pub struct ScanView {
    pub entries: Vec<ScanEntryView>,
    pub diagnostics: Vec<Diagnostic>,
}

impl From<ScanResult> for ScanView {
    fn from(r: ScanResult) -> Self {
        Self { entries: r.entries.iter().map(Into::into).collect(), diagnostics: r.diagnostics }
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
