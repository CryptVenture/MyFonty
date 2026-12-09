//! Build-time metadata review: advice about the name-table fields a font ships with.
//!
//! [`metadata_advice`] is pure (no I/O) and cheap, so the desktop calls it on every edit and
//! [`crate::build`] appends the same diagnostics to its report. They are `Warning` or `Info`, so a
//! build never fails because of them unless `strict` is on (warnings are then promoted like any
//! other). Codes `MF050`..`MF059` are listed in docs/PROJECT-FILE.md.

use myfonty_model::{BumpKind, Config, Diagnostic, FontNames};

use crate::version::is_font_version;

/// `MF050` family is still the default `MyFont` (or empty).
pub const MF050: &str = "MF050";
/// `MF051` copyright notice is empty.
pub const MF051: &str = "MF051";
/// `MF052` neither a license nor a license URL is set.
pub const MF052: &str = "MF052";
/// `MF053` vendor ID is the `NONE` placeholder or not four printable ASCII characters.
pub const MF053: &str = "MF053";
/// `MF054` version is not of the form `Major.Minor`.
pub const MF054: &str = "MF054";
/// `MF055` designer is empty (info).
pub const MF055: &str = "MF055";
/// `MF056` a URL field is not an `http(s)` URL (info).
pub const MF056: &str = "MF056";
/// `MF057` PostScript name has characters PostScript does not allow, or is too long.
pub const MF057: &str = "MF057";
/// `MF058` family or style name is longer than 31 characters (info).
pub const MF058: &str = "MF058";
/// `MF059` a version bump is configured but the version cannot be bumped.
pub const MF059: &str = "MF059";

/// Longest family / style name old Windows (GDI `LF_FACESIZE`) keeps without truncating.
const LEGACY_NAME_MAX: usize = 31;
/// Longest PostScript name the OpenType spec allows.
const POSTSCRIPT_NAME_MAX: usize = 63;

/// Review the metadata of `cfg`. Returns one diagnostic per finding, in code order, minus the
/// codes the project chose to `ignore`.
pub fn metadata_advice(cfg: &Config) -> Vec<Diagnostic> {
    crate::suppress(cfg, review(cfg))
}

fn review(cfg: &Config) -> Vec<Diagnostic> {
    let n = &cfg.names;
    let mut out = Vec::new();

    let family = n.family.trim();
    if family.is_empty() || family == FontNames::default().family {
        out.push(Diagnostic::warning(
            MF050,
            if family.is_empty() {
                "names.family is empty; give the font a name"
            } else {
                "names.family is still the default \"MyFont\"; give the font its own name"
            },
        ));
    }
    if n.copyright.trim().is_empty() {
        out.push(Diagnostic::warning(
            MF051,
            "names.copyright is empty; add a copyright notice such as \"Copyright (c) 2026 Your Name\"",
        ));
    }
    if n.license.trim().is_empty() && n.license_url.trim().is_empty() {
        out.push(Diagnostic::warning(
            MF052,
            "neither names.license nor names.license_url is set; say how the font may be used",
        ));
    }
    if let Some(why) = vendor_id_problem(&n.vendor_id) {
        out.push(Diagnostic::warning(MF053, format!("names.vendor_id {why}; use your own four-character code")));
    }
    if !is_font_version(&n.version) {
        out.push(Diagnostic::warning(
            MF054,
            format!(
                "names.version `{}` is not of the form Major.Minor (for example 1.000, without a \"Version\" prefix)",
                n.version
            ),
        ));
    }
    if n.designer.trim().is_empty() {
        out.push(Diagnostic::info(MF055, "names.designer is empty; credit the designer"));
    }
    for (field, value) in [
        ("names.designer_url", &n.designer_url),
        ("names.vendor_url", &n.vendor_url),
        ("names.license_url", &n.license_url),
    ] {
        if !value.trim().is_empty() && !is_http_url(value) {
            out.push(Diagnostic::info(MF056, format!("{field} `{}` is not an http:// or https:// URL", value.trim())));
        }
    }
    let postscript = n.postscript_name.as_deref().map(str::trim).filter(|p| !p.is_empty());
    if let Some(ps) = postscript
        && let Some(why) = postscript_name_problem(ps)
    {
        out.push(Diagnostic::warning(MF057, format!("names.postscript_name `{ps}` {why}; MyFonty will clean it up")));
    }
    for (field, value) in [("names.family", &n.family), ("names.subfamily", &n.subfamily)] {
        let len = value.trim().chars().count();
        if len > LEGACY_NAME_MAX {
            out.push(Diagnostic::info(
                MF058,
                format!("{field} is {len} characters; older Windows programs cut family and style names at {LEGACY_NAME_MAX}"),
            ));
        }
    }
    if cfg.output.bump_version != BumpKind::None && !is_font_version(&n.version) {
        out.push(Diagnostic::warning(
            MF059,
            format!(
                "output.bump_version is set but names.version `{}` is not Major.Minor, so it will not be bumped",
                n.version
            ),
        ));
    }
    out
}

/// `None` when the vendor ID is a usable four-character code.
fn vendor_id_problem(id: &str) -> Option<String> {
    let t = id.trim_end();
    if t.is_empty() || t.eq_ignore_ascii_case("NONE") {
        return Some("is the placeholder `NONE`".into());
    }
    let printable = |c: char| ('\u{20}'..='\u{7e}').contains(&c);
    if id.chars().count() != 4 || !id.chars().all(printable) {
        return Some(format!("`{id}` is not exactly four printable ASCII characters"));
    }
    None
}

/// `http://host...` or `https://host...` with no whitespace.
fn is_http_url(s: &str) -> bool {
    let s = s.trim();
    let lower = s.to_ascii_lowercase();
    let rest = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://"));
    rest.is_some_and(|r| !r.is_empty() && !r.starts_with('/') && !s.chars().any(char::is_whitespace))
}

/// PostScript names: 1..=63 printable ASCII characters, none of `[](){}<>/%` and no spaces.
fn postscript_name_problem(name: &str) -> Option<String> {
    let illegal: Vec<char> = {
        let mut v: Vec<char> =
            name.chars().filter(|c| !('\u{21}'..='\u{7e}').contains(c) || "[](){}<>/%".contains(*c)).collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    if !illegal.is_empty() {
        let shown: String = illegal
            .iter()
            .map(|c| if c.is_whitespace() { "space".to_string() } else { format!("`{c}`") })
            .collect::<Vec<_>>()
            .join(", ");
        return Some(format!("contains characters that are not allowed ({shown})"));
    }
    (name.len() > POSTSCRIPT_NAME_MAX).then(|| format!("is longer than {POSTSCRIPT_NAME_MAX} characters"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use myfonty_model::Severity;

    /// A config that triggers no advice at all.
    fn clean() -> Config {
        let mut c = Config::default();
        let n = &mut c.names;
        n.family = "Acme Sans".into();
        n.copyright = "Copyright (c) 2026 Acme".into();
        n.license = "SIL Open Font License 1.1".into();
        n.license_url = "https://openfontlicense.org".into();
        n.designer = "A. Designer".into();
        n.vendor_id = "ACME".into();
        c
    }

    fn codes(c: &Config) -> Vec<String> {
        metadata_advice(c).into_iter().map(|d| d.code).collect()
    }

    fn only(c: &Config, code: &str) -> Diagnostic {
        let d: Vec<_> = metadata_advice(c).into_iter().filter(|d| d.code == code).collect();
        assert_eq!(d.len(), 1, "{code}: {d:?}");
        d.into_iter().next().unwrap()
    }

    #[test]
    fn clean_metadata_has_no_advice() {
        assert_eq!(codes(&clean()), Vec::<String>::new());
    }

    #[test]
    fn default_config_reports_the_expected_set() {
        let d = metadata_advice(&Config::default());
        assert_eq!(d.iter().map(|d| d.code.as_str()).collect::<Vec<_>>(), [MF050, MF051, MF052, MF053, MF055]);
        assert!(d.iter().all(|d| d.glyph.is_none() && d.file.is_none()));
    }

    #[test]
    fn mf050_default_or_empty_family() {
        let mut c = clean();
        c.names.family = "MyFont".into();
        assert_eq!(only(&c, MF050).severity, Severity::Warning);
        c.names.family = "  ".into();
        assert!(only(&c, MF050).message.contains("empty"));
        c.names.family = "My Font".into();
        assert!(codes(&c).is_empty(), "only the exact default placeholder is flagged");
    }

    #[test]
    fn mf051_copyright() {
        let mut c = clean();
        c.names.copyright = "  ".into();
        assert_eq!(only(&c, MF051).severity, Severity::Warning);
    }

    #[test]
    fn mf052_needs_both_license_fields_empty() {
        let mut c = clean();
        c.names.license.clear();
        assert!(codes(&c).is_empty(), "license_url alone is enough");
        c.names.license_url.clear();
        assert_eq!(only(&c, MF052).severity, Severity::Warning);
        c.names.license = "MIT".into();
        assert!(codes(&c).is_empty(), "license text alone is enough");
    }

    #[test]
    fn mf053_vendor_id() {
        let mut c = clean();
        for (id, flagged) in [
            ("NONE", true),
            ("none", true),
            ("", true),
            ("ABC", true),
            ("ABCDE", true),
            ("AB\u{e9}D", true),
            ("AB D", false),
            ("ACME", false),
            ("a1_%", false),
        ] {
            c.names.vendor_id = id.into();
            assert_eq!(codes(&c).contains(&MF053.to_string()), flagged, "{id:?}");
        }
        c.names.vendor_id = "NONE".into();
        assert!(only(&c, MF053).message.contains("placeholder"));
        c.names.vendor_id = "ABC".into();
        assert!(only(&c, MF053).message.contains("four"));
    }

    #[test]
    fn mf054_version_form() {
        let mut c = clean();
        for (v, flagged) in [
            ("1.000", false),
            ("0.1", false),
            ("12.34", false),
            ("1", true),
            ("v1.0", true),
            ("Version 1.000", true),
            ("1.0.1", true),
            ("", true),
            ("1.0000", true),
        ] {
            c.names.version = v.into();
            assert_eq!(codes(&c).contains(&MF054.to_string()), flagged, "{v:?}");
        }
        c.names.version = "1".into();
        assert_eq!(only(&c, MF054).severity, Severity::Warning);
    }

    #[test]
    fn mf055_designer_is_info() {
        let mut c = clean();
        c.names.designer = " ".into();
        assert_eq!(only(&c, MF055).severity, Severity::Info);
    }

    #[test]
    fn mf056_urls_are_info_and_only_when_set() {
        let mut c = clean();
        c.names.designer_url = "https://acme.example/me".into();
        c.names.vendor_url = "HTTP://ACME.EXAMPLE".into();
        assert!(codes(&c).is_empty());
        c.names.designer_url = "acme.example".into();
        c.names.vendor_url = "ftp://acme.example".into();
        c.names.license_url = "https://".into();
        let d: Vec<_> = metadata_advice(&c).into_iter().filter(|d| d.code == MF056).collect();
        assert_eq!(d.len(), 3);
        assert!(d.iter().all(|d| d.severity == Severity::Info));
        assert!(
            d[0].message.contains("designer_url")
                && d[1].message.contains("vendor_url")
                && d[2].message.contains("license_url")
        );
        c.names.license_url = "https://a b.example".into();
        assert!(codes(&c).contains(&MF056.to_string()), "whitespace is not a URL");
        c.names.designer_url.clear();
        c.names.vendor_url.clear();
        c.names.license_url.clear();
        c.names.license = "MIT".into();
        assert!(codes(&c).is_empty(), "empty URLs are not flagged");
    }

    #[test]
    fn mf057_postscript_name() {
        let mut c = clean();
        c.names.postscript_name = None;
        assert!(codes(&c).is_empty(), "a derived PostScript name is always fine");
        for (ps, flagged) in [
            ("Acme-Regular", false),
            ("Acme Sans", true),
            ("Acme/Regular", true),
            ("Acme(1)", true),
            ("Acm\u{e9}", true),
            ("", false),
            (&"A".repeat(63), false),
            (&"A".repeat(64), true),
        ] {
            c.names.postscript_name = Some(ps.into());
            assert_eq!(codes(&c).contains(&MF057.to_string()), flagged, "{ps:?}");
        }
        c.names.postscript_name = Some("Acme Sans/1".into());
        let m = only(&c, MF057).message;
        assert!(m.contains("space") && m.contains("`/`"), "{m}");
        assert_eq!(only(&c, MF057).severity, Severity::Warning);
    }

    #[test]
    fn mf058_long_names_are_info() {
        let mut c = clean();
        c.names.family = "F".repeat(31);
        assert!(codes(&c).is_empty());
        c.names.family = "F".repeat(32);
        let d = only(&c, MF058);
        assert_eq!(d.severity, Severity::Info);
        assert!(d.message.contains("names.family") && d.message.contains("32"));
        c.names.subfamily = "S".repeat(40);
        assert_eq!(metadata_advice(&c).iter().filter(|d| d.code == MF058).count(), 2);
        // characters, not bytes
        c.names.family = "\u{e9}".repeat(31);
        c.names.subfamily.clear();
        assert!(codes(&c).is_empty());
    }

    #[test]
    fn mf059_unbumpable_version() {
        let mut c = clean();
        c.names.version = "one".into();
        assert!(!codes(&c).contains(&MF059.to_string()), "nothing to bump, nothing to warn");
        c.output.bump_version = BumpKind::Patch;
        assert_eq!(only(&c, MF059).severity, Severity::Warning);
        c.names.version = "1.000".into();
        assert!(codes(&c).is_empty());
    }

    #[test]
    fn advice_order_follows_the_codes() {
        let mut c = Config::default();
        c.names.version = "x".into();
        c.names.postscript_name = Some("a b".into());
        c.output.bump_version = BumpKind::Minor;
        let got = codes(&c);
        let mut sorted = got.clone();
        sorted.sort();
        assert_eq!(got, sorted);
    }
}
