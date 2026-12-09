//! Install / uninstall the fonts of the last build for the current user.
//!
//! The webview never names a path. The source is the `BuildReport` of the most recent successful
//! build of this session (kept server-side in `AppState`), and its fonts must live in an output
//! folder the trust registry knows (the same check as `read_font_bytes`). The destination is
//! computed by `myfonty-core` from the OS; `overwrite` is a plain flag. All logic is in core.

use myfonty_core::{
    BuildReport, Error, Format, InstallOptions, InstallOutcome, InstallSource, InstallStatus, PlatformKind,
    SystemPlatform, UninstallReport,
};
use serde::Serialize;
use tauri::State;

use crate::dto::{UiError, UiResult};
use crate::project::Trust;
use crate::{AppState, BuildGuard, blocking};

/// What the UI needs to word the button and the hints for this OS.
#[derive(Debug, Serialize, PartialEq)]
pub struct PlatformInfo {
    /// `macos` | `windows` | `linux` | `other`
    pub platform: PlatformKind,
    pub label: &'static str,
    /// `Mac` | `PC` | `computer`, for "Install on this ...".
    pub computer: &'static str,
    pub file_manager: &'static str,
    pub hint: &'static str,
}

impl From<PlatformKind> for PlatformInfo {
    fn from(k: PlatformKind) -> Self {
        Self { platform: k, label: k.label(), computer: k.computer(), file_manager: k.file_manager(), hint: k.hint() }
    }
}

/// `None` (core's default: TTF, OTF where a style has no TTF), `ttf` or `otf`. Nothing else is installable.
pub fn parse_format(s: Option<&str>) -> Result<Option<Format>, Error> {
    match s.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        None | Some("") => Ok(None),
        Some("ttf") => Ok(Some(Format::Ttf)),
        Some("otf") => Ok(Some(Format::Otf)),
        Some(other) => Err(Error::Config(format!("`{other}` cannot be installed; choose ttf or otf"))),
    }
}

/// Every font file of the report must sit inside a folder a build of this session wrote to
/// (symlinks and `..` resolved), exactly as for reading a font back.
pub fn authorize_report(trust: &Trust, report: &BuildReport) -> Result<(), Error> {
    for a in report.artifacts.iter().filter(|a| matches!(a.format, Some(Format::Ttf | Format::Otf))) {
        trust.authorize_font(&report.output_dir.join(&a.file_name))?;
    }
    Ok(())
}

fn no_build() -> UiError {
    UiError::new("config", "Build the font first; then it can be installed.")
}

fn last_report(state: &AppState) -> UiResult<BuildReport> {
    state.last_build().clone().ok_or_else(no_build)
}

/// Installing is something the user asked for in the UI, so the folder core installed to may be shown
/// in the file manager afterwards (the folder comes from core, never from the webview).
fn trust_destination(state: &AppState, dir: &std::path::Path) {
    state.trust().trust_reveal_dir(dir);
}

#[tauri::command]
pub fn platform_info() -> PlatformInfo {
    PlatformKind::current().into()
}

/// Install the last build for this user. `format` is `"ttf"`, `"otf"` or absent. Returns core's
/// outcome (`installed` | `up-to-date` | `already-installed` + conflict); with `overwrite` false
/// nothing is replaced.
#[tauri::command]
pub async fn install_fonts(
    state: State<'_, AppState>,
    format: Option<String>,
    variable: bool,
    overwrite: bool,
) -> UiResult<InstallOutcome> {
    let format = parse_format(format.as_deref())?;
    let _guard = BuildGuard::acquire(&state.building)
        .ok_or_else(|| UiError::new("busy", "Wait for the build to finish before installing."))?;
    let report = last_report(&state)?;
    authorize_report(&state.trust(), &report)?;
    let outcome = blocking(move || {
        let opts = InstallOptions { format, variable, overwrite, dest: None, ignore: Vec::new() };
        myfonty_core::install(&SystemPlatform::new(), InstallSource::Report(&report), &opts)
    })
    .await?;
    if let InstallOutcome::Installed(r) | InstallOutcome::UpToDate(r) = &outcome {
        trust_destination(&state, &r.destination);
    }
    Ok(outcome)
}

/// Remove what MyFonty installed for the families of the last build, and nothing else.
#[tauri::command]
pub async fn uninstall_fonts(state: State<'_, AppState>) -> UiResult<UninstallReport> {
    let _guard = BuildGuard::acquire(&state.building)
        .ok_or_else(|| UiError::new("busy", "Wait for the build to finish before uninstalling."))?;
    let report = last_report(&state)?;
    let readable = authorize_report(&state.trust(), &report).is_ok();
    blocking(move || {
        // The built files may be gone by now; the install record is keyed by family, so fall back to it.
        let families = if readable { myfonty_core::source_families(InstallSource::Report(&report)).ok() } else { None }
            .filter(|f| !f.is_empty())
            .unwrap_or_else(|| vec![report.family.clone()]);
        myfonty_core::uninstall(&SystemPlatform::new(), &families, None, &[])
    })
    .await
}

/// Is the family of the last build installed? `installed: false` when nothing was built yet.
#[tauri::command]
pub async fn install_status(state: State<'_, AppState>) -> UiResult<InstallStatus> {
    let Some(report) = state.last_build().clone() else {
        return Ok(not_installed(String::new()));
    };
    let status = blocking(move || myfonty_core::install_status(&SystemPlatform::new(), &report.family, None)).await?;
    if let (true, Some(dir)) = (status.installed, &status.destination) {
        trust_destination(&state, dir);
    }
    Ok(status)
}

fn not_installed(family: String) -> InstallStatus {
    InstallStatus { family, installed: false, destination: None, version: None, files: Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use myfonty_core::Artifact;

    #[test]
    fn format_strings() {
        assert_eq!(parse_format(None).unwrap(), None);
        assert_eq!(parse_format(Some("")).unwrap(), None);
        assert_eq!(parse_format(Some("ttf")).unwrap(), Some(Format::Ttf));
        assert_eq!(parse_format(Some(" OTF ")).unwrap(), Some(Format::Otf));
        for bad in ["woff", "woff2", "svg", "../x", "ttf;rm"] {
            assert!(parse_format(Some(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn platform_info_uses_core_wording() {
        let v = serde_json::to_value(PlatformInfo::from(PlatformKind::MacOs)).unwrap();
        assert_eq!(v["platform"], "macos");
        assert_eq!(v["computer"], "Mac");
        assert_eq!(v["file_manager"], "Finder");
        assert_eq!(PlatformInfo::from(PlatformKind::Windows).computer, "PC");
        assert_eq!(PlatformInfo::from(PlatformKind::Linux).file_manager, "Files");
        assert!(!PlatformInfo::from(PlatformKind::current()).hint.is_empty());
    }

    fn report(dir: &std::path::Path, files: &[(&str, Option<Format>)]) -> BuildReport {
        BuildReport {
            family: "T".into(),
            subfamily: "Regular".into(),
            version: "1.000".into(),
            new_version: None,
            glyph_count: 1,
            kerning_pairs: 0,
            output_dir: dir.to_path_buf(),
            artifacts: files
                .iter()
                .map(|(n, f)| Artifact { file_name: (*n).into(), format: *f, size: 4, ..Default::default() })
                .collect(),
            diagnostics: Vec::new(),
            weights: Vec::new(),
            italic: None,
        }
    }

    #[test]
    fn only_built_output_folders_are_installable() {
        let dir = std::env::temp_dir().join(format!("myfonty-install-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("T-Regular.ttf"), b"font").unwrap();
        let r = report(&dir, &[("T-Regular.ttf", Some(Format::Ttf)), ("T.css", None)]);

        let mut trust = Trust::default();
        assert!(authorize_report(&trust, &r).is_err(), "an unknown folder is refused");
        trust.trust_output_dir(&dir);
        assert!(authorize_report(&trust, &r).is_ok());

        // A file name that climbs out of the trusted folder is refused too.
        let bad = report(&dir, &[("../escape.ttf", Some(Format::Ttf))]);
        assert!(authorize_report(&trust, &bad).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_report_means_not_installed() {
        let s = not_installed(String::new());
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["installed"], false);
        assert_eq!(no_build().kind, "config");
    }
}
