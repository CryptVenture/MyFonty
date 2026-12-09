//! Which font files an install picks, and how they are read safely.
//!
//! Everything here is portable and free of OS calls: [`gather`] reads candidate files (regular
//! files only, never through a symlink, at most [`MAX_FONT_BYTES`]), [`select`] applies the
//! format / variable / duplicate rules, and [`registry_value_names`] makes the Windows registry
//! value names. They are unit-tested without touching a real font folder.

use std::io::Read;
use std::path::{Path, PathBuf};

use crate::BuildReport;
use myfonty_model::{Diagnostic, Error, Format, Result};
use read_fonts::tables::name::NameId;
use read_fonts::{FontRef, TableProvider};
use serde::{Deserialize, Serialize};

/// Largest font file an install will read (same cap as the desktop `read_font_bytes`).
pub const MAX_FONT_BYTES: u64 = 64 * 1024 * 1024;

/// Outline flavour of a font file, decided from the sfnt header (not from the file extension).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Flavor {
    /// `glyf` outlines: Windows calls the registry entry `(TrueType)`.
    TrueType,
    /// `CFF ` / `CFF2` outlines (`OTTO`): registry entry `(OpenType)`.
    OpenType,
}

impl Flavor {
    /// Suffix of the Windows registry value name.
    pub fn registry_suffix(self) -> &'static str {
        match self {
            Flavor::TrueType => "TrueType",
            Flavor::OpenType => "OpenType",
        }
    }
}

/// What an install needs to know about a font, read from its `name` / `fvar` tables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontInfo {
    /// Typographic family (name ID 16) when present, else the family (ID 1).
    pub family: String,
    /// Typographic subfamily (ID 17) when present, else the subfamily (ID 2).
    pub style: String,
    /// Full font name (ID 4); falls back to `family style`.
    pub full_name: String,
    /// Font version as text, e.g. `1.010` (from `Version 1.010;...`, ID 5).
    pub version: String,
    /// True when the font has an `fvar` table.
    pub variable: bool,
    pub flavor: Flavor,
}

fn name_string(font: &FontRef, ids: &[NameId]) -> Option<String> {
    let name = font.name().ok()?;
    let data = name.string_data();
    let records = name.name_record();
    for id in ids {
        // Windows (3) / Unicode (0) records are UTF-16 and never lossy; any other platform as fallback.
        let pick = |want: fn(u16) -> bool| {
            records
                .iter()
                .filter(|r| r.name_id() == *id && want(r.platform_id()))
                .find_map(|r| r.string(data).ok().map(|s| s.to_string()))
        };
        if let Some(s) = pick(|p| p == 3 || p == 0).or_else(|| pick(|_| true)).filter(|s| !s.trim().is_empty()) {
            return Some(s.trim().to_string());
        }
    }
    None
}

/// `Version 1.010;MyFonty` -> `1.010`.
pub(crate) fn version_text(raw: &str) -> String {
    let s = raw.trim();
    let s = s.strip_prefix("Version").or_else(|| s.strip_prefix("version")).unwrap_or(s).trim();
    s.split(';').next().unwrap_or(s).trim().to_string()
}

/// Read the names and flavour of an sfnt. `Err` carries a short reason.
pub fn read_info(bytes: &[u8]) -> std::result::Result<FontInfo, String> {
    let flavor = match bytes.get(..4) {
        Some(b"OTTO") => Flavor::OpenType,
        Some([0, 1, 0, 0]) | Some(b"true") => Flavor::TrueType,
        _ => return Err("not a TrueType/OpenType font".into()),
    };
    let font = FontRef::new(bytes).map_err(|e| format!("font does not parse: {e}"))?;
    let family = name_string(&font, &[NameId::TYPOGRAPHIC_FAMILY_NAME, NameId::FAMILY_NAME])
        .ok_or("the font has no family name")?;
    let style = name_string(&font, &[NameId::TYPOGRAPHIC_SUBFAMILY_NAME, NameId::SUBFAMILY_NAME])
        .unwrap_or_else(|| "Regular".into());
    let full_name =
        name_string(&font, &[NameId::FULL_NAME]).unwrap_or_else(|| format!("{family} {style}").trim().to_string());
    let version = name_string(&font, &[NameId::VERSION_STRING]).map(|v| version_text(&v)).unwrap_or_default();
    Ok(FontInfo { family, style, full_name, version, variable: font.fvar().is_ok(), flavor })
}

/// A font file that was read and may be installed.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub path: PathBuf,
    /// Plain file name (no separators): the name it gets in the destination folder.
    pub file_name: String,
    /// From the extension: `Ttf` or `Otf`.
    pub format: Format,
    pub info: FontInfo,
    pub bytes: Vec<u8>,
    pub sha256: String,
}

/// Where the fonts to install come from.
#[derive(Debug, Clone, Copy)]
pub enum InstallSource<'a> {
    /// Every `.ttf` / `.otf` that is a regular file directly in this folder.
    Dir(&'a Path),
    /// These font files (each must be a `.ttf` / `.otf` regular file).
    Files(&'a [PathBuf]),
    /// The font artifacts of a build, read from its output folder (so older files left in that
    /// folder by earlier builds are not picked up).
    Report(&'a BuildReport),
}

fn format_of(name: &str) -> Option<Format> {
    let ext = Path::new(name).extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "ttf" => Some(Format::Ttf),
        "otf" => Some(Format::Otf),
        _ => None,
    }
}

/// A file name that cannot escape the folder it is joined to.
pub(crate) fn is_plain_file_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':', '\0'])
        && !name.chars().any(char::is_control)
}

fn refused(path: &Path, why: impl std::fmt::Display) -> Error {
    Error::Diagnostics(vec![
        Diagnostic::error("MF133", format!("refusing to install `{}`: {why}", path.display())).with_file(path),
    ])
}

/// Read one font file with every safety check: not a symlink, a regular file, at most 64 MiB, a
/// readable sfnt with names.
fn load(path: &Path) -> Result<Candidate> {
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| is_plain_file_name(n))
        .ok_or_else(|| refused(path, "the file name is not usable"))?
        .to_string();
    let format = format_of(&file_name).ok_or_else(|| refused(path, "only .ttf and .otf files can be installed"))?;
    let meta = std::fs::symlink_metadata(path).map_err(|e| Error::io(path, e))?;
    if meta.file_type().is_symlink() {
        return Err(refused(path, "it is a symbolic link (links are never followed)"));
    }
    if !meta.is_file() {
        return Err(refused(path, "it is not a regular file"));
    }
    if meta.len() > MAX_FONT_BYTES {
        return Err(refused(path, format!("it is larger than {} MiB", MAX_FONT_BYTES >> 20)));
    }
    let mut bytes = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0));
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_FONT_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| Error::io(path, e))?;
    if bytes.len() as u64 > MAX_FONT_BYTES {
        return Err(refused(path, format!("it is larger than {} MiB", MAX_FONT_BYTES >> 20)));
    }
    let info = read_info(&bytes).map_err(|why| refused(path, why))?;
    let sha256 = myfonty_web::sha256_hex(&bytes);
    Ok(Candidate { path: path.to_path_buf(), file_name, format, info, bytes, sha256 })
}

/// Read every candidate font of a source, sorted by file name.
pub fn gather(source: InstallSource) -> Result<Vec<Candidate>> {
    let mut paths: Vec<PathBuf> = Vec::new();
    match source {
        InstallSource::Dir(dir) => {
            let rd = std::fs::read_dir(dir).map_err(|e| Error::io(dir, e))?;
            for entry in rd {
                let entry = entry.map_err(|e| Error::io(dir, e))?;
                let name = entry.file_name().to_string_lossy().into_owned();
                // Hidden files (our own temp files, macOS `._` forks) and non-fonts are not candidates.
                if name.starts_with('.') || format_of(&name).is_none() {
                    continue;
                }
                // Links and sub-folders named like a font are skipped here; naming one explicitly refuses it.
                if entry.file_type().is_ok_and(|t| t.is_file()) {
                    paths.push(entry.path());
                }
            }
        }
        InstallSource::Files(files) => paths.extend(files.iter().cloned()),
        InstallSource::Report(rep) => {
            for a in &rep.artifacts {
                if matches!(a.format, Some(Format::Ttf | Format::Otf)) {
                    if !is_plain_file_name(&a.file_name) {
                        return Err(refused(Path::new(&a.file_name), "the file name is not usable"));
                    }
                    paths.push(rep.output_dir.join(&a.file_name));
                }
            }
        }
    }
    paths.sort();
    paths.dedup();
    paths.iter().map(|p| load(p)).collect()
}

/// Which fonts to install.
#[derive(Debug, Clone, Default)]
pub struct Choice {
    /// `None`: prefer TTF, use OTF for a style that has no TTF. `Some(f)`: only that format.
    pub format: Option<Format>,
    /// Install the variable font(s) instead of the static fonts.
    pub variable: bool,
}

fn nothing(why: impl Into<String>) -> Error {
    Error::Diagnostics(vec![Diagnostic::error("MF136", why)])
}

/// Apply the install rules to the candidates:
///
/// * only TTF / OTF (already guaranteed by [`gather`]);
/// * static fonts by default, the variable font(s) with `variable` (never both, so a family does
///   not appear twice);
/// * one file per style: TTF preferred, or exactly the requested format.
pub fn select(cands: Vec<Candidate>, choice: &Choice) -> Result<Vec<Candidate>> {
    if cands.is_empty() {
        return Err(nothing(
            "nothing to install: no .ttf or .otf font files were found (build with --format ttf first)",
        ));
    }
    let has_variable = cands.iter().any(|c| c.info.variable);
    let pool: Vec<Candidate> = cands.into_iter().filter(|c| c.info.variable == choice.variable).collect();
    if pool.is_empty() {
        return Err(nothing(if choice.variable {
            "nothing to install: there is no variable font in this build (it needs extra weights, see docs/WEIGHTS.md)"
        } else if has_variable {
            "nothing to install: only a variable font was built; install it with --variable"
        } else {
            "nothing to install"
        }));
    }
    let mut keys: Vec<(String, String)> = pool.iter().map(|c| (c.info.family.clone(), c.info.style.clone())).collect();
    keys.sort();
    keys.dedup();
    let mut out: Vec<Candidate> = Vec::new();
    for (family, style) in keys {
        let group = || pool.iter().filter(|c| c.info.family == family && c.info.style == style);
        let wanted = match choice.format {
            Some(f) => Some(f),
            None if group().any(|c| c.format == Format::Ttf) => Some(Format::Ttf),
            None => Some(Format::Otf),
        };
        out.extend(group().filter(|c| Some(c.format) == wanted).cloned());
    }
    if out.is_empty() {
        let f = choice.format.map_or("ttf", Format::extension);
        return Err(nothing(format!("nothing to install: this build has no .{f} font (build with --format {f})")));
    }
    out.sort_by(|a, b| a.file_name.cmp(&b.file_name));
    Ok(out)
}

/// Windows registry value names (`"<Full name> (TrueType)"`), unique within the install: a second
/// font with the same full name and flavour gets ` 2`, ` 3`, ... before the bracket. Case-insensitive,
/// because the registry is.
pub fn registry_value_names(fonts: &[(&str, Flavor)]) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    fonts
        .iter()
        .map(|(full, flavor)| {
            let mut n = 1;
            loop {
                let base = if n == 1 { (*full).to_string() } else { format!("{full} {n}") };
                let value = format!("{base} ({})", flavor.registry_suffix());
                if seen.insert(value.to_lowercase()) {
                    return value;
                }
                n += 1;
            }
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn cand(file: &str, family: &str, style: &str, variable: bool) -> Candidate {
        let format = format_of(file).unwrap();
        Candidate {
            path: PathBuf::from("/out").join(file),
            file_name: file.into(),
            format,
            info: FontInfo {
                family: family.into(),
                style: style.into(),
                full_name: format!("{family} {style}"),
                version: "1.000".into(),
                variable,
                flavor: if format == Format::Otf { Flavor::OpenType } else { Flavor::TrueType },
            },
            bytes: vec![],
            sha256: String::new(),
        }
    }

    fn names(v: &[Candidate]) -> Vec<&str> {
        v.iter().map(|c| c.file_name.as_str()).collect()
    }

    fn family() -> Vec<Candidate> {
        vec![
            cand("F-VF.ttf", "F", "Regular", true),
            cand("F-Light.ttf", "F", "Light", false),
            cand("F-Light.otf", "F", "Light", false),
            cand("F-Bold.ttf", "F", "Bold", false),
            cand("F-Bold.otf", "F", "Bold", false),
        ]
    }

    #[test]
    fn default_is_static_ttf_one_file_per_style() {
        let s = select(family(), &Choice::default()).unwrap();
        assert_eq!(names(&s), ["F-Bold.ttf", "F-Light.ttf"]);
    }

    #[test]
    fn otf_only_when_asked_and_never_both() {
        let s = select(family(), &Choice { format: Some(Format::Otf), variable: false }).unwrap();
        assert_eq!(names(&s), ["F-Bold.otf", "F-Light.otf"]);
    }

    #[test]
    fn auto_falls_back_to_otf_per_style() {
        let c = vec![cand("F-Light.otf", "F", "Light", false), cand("F-Bold.ttf", "F", "Bold", false)];
        assert_eq!(names(&select(c, &Choice::default()).unwrap()), ["F-Bold.ttf", "F-Light.otf"]);
    }

    #[test]
    fn variable_replaces_the_statics() {
        let s = select(family(), &Choice { format: None, variable: true }).unwrap();
        assert_eq!(names(&s), ["F-VF.ttf"]);
    }

    #[test]
    fn explicit_format_without_files_is_mf136() {
        let c = vec![cand("F-Regular.ttf", "F", "Regular", false)];
        let e = select(c, &Choice { format: Some(Format::Otf), variable: false }).unwrap_err();
        let Error::Diagnostics(d) = e else { panic!() };
        assert_eq!(d[0].code, "MF136");
        assert!(d[0].message.contains(".otf"));
    }

    #[test]
    fn variable_without_vf_and_vf_only_have_hints() {
        let one = || vec![cand("F-Regular.ttf", "F", "Regular", false)];
        let Error::Diagnostics(d) = select(one(), &Choice { format: None, variable: true }).unwrap_err() else {
            panic!()
        };
        assert!(d[0].message.contains("no variable font"));
        let vf = vec![cand("F-VF.ttf", "F", "Regular", true)];
        let Error::Diagnostics(d) = select(vf, &Choice::default()).unwrap_err() else { panic!() };
        assert!(d[0].message.contains("--variable"));
        let Error::Diagnostics(d) = select(vec![], &Choice::default()).unwrap_err() else { panic!() };
        assert_eq!(d[0].code, "MF136");
    }

    #[test]
    fn single_style_build_with_both_formats_installs_the_ttf() {
        let c = vec![cand("F-Regular.otf", "F", "Regular", false), cand("F-Regular.ttf", "F", "Regular", false)];
        assert_eq!(names(&select(c, &Choice::default()).unwrap()), ["F-Regular.ttf"]);
    }

    #[test]
    fn registry_value_names_follow_the_windows_convention_and_are_unique() {
        use Flavor::*;
        let v = registry_value_names(&[
            ("Family Light", TrueType),
            ("Family Bold", OpenType),
            ("Family Light", TrueType),
            ("family light", TrueType),
            ("Family Light", OpenType),
        ]);
        assert_eq!(
            v,
            [
                "Family Light (TrueType)",
                "Family Bold (OpenType)",
                "Family Light 2 (TrueType)",
                "family light 3 (TrueType)",
                "Family Light (OpenType)"
            ]
        );
    }

    #[test]
    fn version_text_strips_prefix_and_suffix() {
        assert_eq!(version_text("Version 1.010;MyFonty"), "1.010");
        assert_eq!(version_text("1.5"), "1.5");
        assert_eq!(version_text(" Version 2.000 "), "2.000");
    }

    #[test]
    fn plain_file_names() {
        for ok in ["a.ttf", "My Font-Bold.otf", "x.y.ttf"] {
            assert!(is_plain_file_name(ok), "{ok}");
        }
        for bad in ["", ".", "..", "a/b.ttf", "a\\b.ttf", "C:evil.ttf", "a\nb.ttf"] {
            assert!(!is_plain_file_name(bad), "{bad:?}");
        }
    }
}
