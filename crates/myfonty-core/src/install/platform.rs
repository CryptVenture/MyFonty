//! The per-OS layer of an install: where files go and how the OS is told about them.
//!
//! All decisions (folders, record location) are pure functions of [`PlatformKind`] and [`Dirs`], so
//! they are tested on any host. The OS calls sit behind the small [`Platform`] trait: Linux runs
//! `fc-cache`, macOS needs nothing, Windows writes the per-user registry (see `windows.rs`).

use std::path::{Path, PathBuf};

use myfonty_model::{Diagnostic, Error, Result};
use serde::{Deserialize, Serialize};

use super::select::Flavor;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlatformKind {
    #[serde(rename = "macos")]
    MacOs,
    Windows,
    Linux,
    /// Any other Unix: handled like Linux (XDG folders).
    Other,
}

impl PlatformKind {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "linux") {
            Self::Linux
        } else {
            Self::Other
        }
    }

    /// Short name for messages.
    pub fn label(self) -> &'static str {
        match self {
            Self::MacOs => "macOS",
            Self::Windows => "Windows",
            Self::Linux => "Linux",
            Self::Other => "this system",
        }
    }

    /// "Mac", "PC" or "computer", for "Install on this ...".
    pub fn computer(self) -> &'static str {
        match self {
            Self::MacOs => "Mac",
            Self::Windows => "PC",
            _ => "computer",
        }
    }

    /// The file manager's name.
    pub fn file_manager(self) -> &'static str {
        match self {
            Self::MacOs => "Finder",
            Self::Windows => "File Explorer",
            _ => "Files",
        }
    }

    /// What to tell the user after a successful install.
    pub fn hint(self) -> &'static str {
        match self {
            Self::MacOs => {
                "Restart apps that were already open so they notice the new font. Font Book lists it under \"User\"."
            }
            Self::Windows => "Restart apps that were already open so they notice the new font.",
            _ => "Restart apps that were already open so they notice the new font; some need a log-out.",
        }
    }
}

/// The user folders the layout is derived from (filled from the environment, or from a sandbox in tests).
#[derive(Debug, Clone, Default)]
pub struct Dirs {
    pub home: Option<PathBuf>,
    pub xdg_data_home: Option<PathBuf>,
    pub local_app_data: Option<PathBuf>,
}

impl Dirs {
    pub fn from_env() -> Self {
        let var = |k: &str| std::env::var_os(k).map(PathBuf::from).filter(|p| p.is_absolute());
        let home = var("HOME").or_else(|| var("USERPROFILE"));
        Self { home, xdg_data_home: var("XDG_DATA_HOME"), local_app_data: var("LOCALAPPDATA") }
    }

    /// All folders below one root, for tests (never the real home).
    pub fn sandbox(root: &Path) -> Self {
        Self {
            home: Some(root.to_path_buf()),
            xdg_data_home: Some(root.join("xdg")),
            local_app_data: Some(root.join("LocalAppData")),
        }
    }
}

/// A folder name for a family: letters, digits, space, `-`, `_`, `.`; everything else `_`.
pub fn sanitize_component(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_alphanumeric() || " -_.".contains(c) { c } else { '_' }).collect();
    let t = t.trim().trim_start_matches('.').trim_end_matches('.').trim();
    if t.is_empty() { "Unnamed".into() } else { t.chars().take(100).collect() }
}

fn need(p: &Option<PathBuf>, what: &str) -> Result<PathBuf> {
    p.clone()
        .ok_or_else(|| Error::Build(format!("cannot find your {what}; use --dest DIR to copy the fonts somewhere")))
}

/// Folder the fonts of `family` are copied to.
pub fn font_dir(kind: PlatformKind, d: &Dirs, family: &str) -> Result<PathBuf> {
    Ok(match kind {
        PlatformKind::MacOs => need(&d.home, "home folder")?.join("Library").join("Fonts"),
        PlatformKind::Windows => {
            need(&d.local_app_data, "%LOCALAPPDATA% folder")?.join("Microsoft").join("Windows").join("Fonts")
        }
        PlatformKind::Linux | PlatformKind::Other => {
            linux_data_home(d)?.join("fonts").join("MyFonty").join(sanitize_component(family))
        }
    })
}

fn linux_data_home(d: &Dirs) -> Result<PathBuf> {
    match &d.xdg_data_home {
        Some(x) => Ok(x.clone()),
        None => Ok(need(&d.home, "home folder")?.join(".local").join("share")),
    }
}

/// Folder holding the install records (app data, never the shared font folder).
pub fn record_dir(kind: PlatformKind, d: &Dirs) -> Result<PathBuf> {
    Ok(match kind {
        PlatformKind::MacOs => {
            need(&d.home, "home folder")?.join("Library").join("Application Support").join("MyFonty").join("installed")
        }
        PlatformKind::Windows => need(&d.local_app_data, "%LOCALAPPDATA% folder")?.join("MyFonty").join("installed"),
        _ => linux_data_home(d)?.join("MyFonty").join("installed"),
    })
}

/// One installed file as the OS layer sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registration {
    pub path: PathBuf,
    /// Windows registry value name, e.g. `Family Light (TrueType)`.
    pub value_name: String,
    pub flavor: Flavor,
}

/// The OS-specific part. Implementations must never need administrator rights.
pub trait Platform {
    fn kind(&self) -> PlatformKind;
    fn font_dir(&self, family: &str) -> Result<PathBuf>;
    fn record_dir(&self) -> Result<PathBuf>;
    /// Make the OS notice freshly copied files. Returns notes (`MF132`) for the user.
    fn register(&self, files: &[Registration]) -> Result<Vec<Diagnostic>>;
    /// Undo [`Platform::register`] (before files are replaced or removed).
    fn unregister(&self, files: &[Registration]) -> Result<Vec<Diagnostic>>;
}

/// The real thing for the machine we run on. With [`SystemPlatform::sandboxed`] the folders come
/// from a test root and no external effect (`fc-cache`, registry) happens.
#[derive(Debug, Clone)]
pub struct SystemPlatform {
    kind: PlatformKind,
    dirs: Dirs,
    sandbox: bool,
}

impl SystemPlatform {
    pub fn new() -> Self {
        Self { kind: PlatformKind::current(), dirs: Dirs::from_env(), sandbox: false }
    }

    /// Pretend to be `kind` with every folder below `root` and no OS side effects (tests).
    pub fn sandboxed(kind: PlatformKind, root: &Path) -> Self {
        Self { kind, dirs: Dirs::sandbox(root), sandbox: true }
    }
}

impl Default for SystemPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl Platform for SystemPlatform {
    fn kind(&self) -> PlatformKind {
        self.kind
    }
    fn font_dir(&self, family: &str) -> Result<PathBuf> {
        font_dir(self.kind, &self.dirs, family)
    }
    fn record_dir(&self) -> Result<PathBuf> {
        record_dir(self.kind, &self.dirs)
    }

    fn register(&self, files: &[Registration]) -> Result<Vec<Diagnostic>> {
        if self.sandbox {
            return Ok(Vec::new());
        }
        match self.kind {
            #[cfg(windows)]
            PlatformKind::Windows => super::windows::register(files),
            PlatformKind::Linux | PlatformKind::Other => Ok(fc_cache(files)),
            _ => Ok(Vec::new()),
        }
    }

    fn unregister(&self, files: &[Registration]) -> Result<Vec<Diagnostic>> {
        if self.sandbox {
            return Ok(Vec::new());
        }
        match self.kind {
            #[cfg(windows)]
            PlatformKind::Windows => super::windows::unregister(files),
            PlatformKind::Linux | PlatformKind::Other => Ok(fc_cache(files)),
            _ => Ok(Vec::new()),
        }
    }
}

/// `fc-cache -f <family folder>`; a missing or failing `fc-cache` is only a note.
fn fc_cache(files: &[Registration]) -> Vec<Diagnostic> {
    let mut dirs: Vec<&Path> = files.iter().filter_map(|f| f.path.parent()).collect();
    dirs.sort();
    dirs.dedup();
    let mut notes = Vec::new();
    for dir in dirs {
        let note = |why: String| {
            Diagnostic::info(
                "MF132",
                format!("{why}; the font may need a log-out or an application restart before it appears"),
            )
        };
        match std::process::Command::new("fc-cache").arg("-f").arg(dir).output() {
            Ok(o) if o.status.success() => {}
            Ok(o) => notes.push(note(format!("`fc-cache` failed ({})", o.status))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                notes.push(note("`fc-cache` is not installed".into()));
            }
            Err(e) => notes.push(note(format!("could not run `fc-cache`: {e}"))),
        }
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirs() -> Dirs {
        Dirs {
            home: Some("/home/u".into()),
            xdg_data_home: None,
            local_app_data: Some(PathBuf::from("C:/Users/u/AppData/Local")),
        }
    }

    #[test]
    fn per_user_folders() {
        let d = dirs();
        assert_eq!(font_dir(PlatformKind::MacOs, &d, "F").unwrap(), PathBuf::from("/home/u/Library/Fonts"));
        assert_eq!(
            font_dir(PlatformKind::Linux, &d, "My Family").unwrap(),
            PathBuf::from("/home/u/.local/share/fonts/MyFonty/My Family")
        );
        assert_eq!(
            font_dir(PlatformKind::Windows, &d, "F").unwrap(),
            PathBuf::from("C:/Users/u/AppData/Local/Microsoft/Windows/Fonts")
        );
        let x = Dirs { xdg_data_home: Some("/x".into()), ..d.clone() };
        assert_eq!(font_dir(PlatformKind::Linux, &x, "F").unwrap(), PathBuf::from("/x/fonts/MyFonty/F"));
        assert_eq!(
            record_dir(PlatformKind::MacOs, &d).unwrap(),
            PathBuf::from("/home/u/Library/Application Support/MyFonty/installed")
        );
        assert_eq!(record_dir(PlatformKind::Linux, &x).unwrap(), PathBuf::from("/x/MyFonty/installed"));
        assert!(font_dir(PlatformKind::MacOs, &Dirs::default(), "F").is_err());
    }

    #[test]
    fn family_folder_names_are_safe() {
        assert_eq!(sanitize_component("../../etc"), "_.._etc");
        for bad in ["../x", "a/b", "..", "", "C:\\x"] {
            let s = sanitize_component(bad);
            assert!(!s.contains(['/', '\\', ':']) && !s.starts_with('.') && !s.is_empty(), "{bad} -> {s}");
        }
        assert_eq!(sanitize_component("Hand Drawn-1"), "Hand Drawn-1");
    }
}
