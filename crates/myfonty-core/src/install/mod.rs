//! Install built fonts for the current user (and take them away again). See docs/INSTALL.md.
//!
//! One implementation serves the CLI and the desktop app. The destination is always computed here
//! from the [`Platform`]; callers can only choose *which* fonts (a build, a folder or font files) and
//! a few options. Nothing needs administrator rights.
//!
//! Flow of [`install`]: gather candidates (regular files only, never through links, at most 64 MiB)
//! -> [`select`](select::select) (static TTF by default, one file per style) -> validate (refuse on
//! errors, `MF133`) -> look for an existing install. If one differs and `overwrite` is not set the
//! result is [`InstallOutcome::AlreadyInstalled`] and nothing is written; if everything is identical
//! it is [`InstallOutcome::UpToDate`]. Otherwise files are staged as temp files next to their
//! destination and renamed into place, an install record is written, and the OS is told.

mod platform;
mod select;
#[cfg(windows)]
mod windows;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use myfonty_model::{Config, Diagnostic, Error, Format, Result, Severity};
use serde::{Deserialize, Serialize};

pub use platform::{Dirs, Platform, PlatformKind, Registration, SystemPlatform, sanitize_component};
pub use select::{
    Candidate, Choice, Flavor, FontInfo, InstallSource, MAX_FONT_BYTES, gather, registry_value_names, select,
};

/// Diagnostic codes of the install feature.
pub const MF130: &str = "MF130";
pub const MF131: &str = "MF131";
pub const MF133: &str = "MF133";
pub const MF134: &str = "MF134";
pub const MF135: &str = "MF135";
pub const MF137: &str = "MF137";
pub const MF138: &str = "MF138";

#[derive(Debug, Clone, Default)]
pub struct InstallOptions {
    /// `None`: TTF, or OTF for a style without TTF. `Some(f)`: exactly that format.
    pub format: Option<Format>,
    /// Install the variable font instead of the static fonts.
    pub variable: bool,
    /// Replace an installed copy that differs. Without it [`install`] returns
    /// [`InstallOutcome::AlreadyInstalled`] and writes nothing.
    pub overwrite: bool,
    /// Copy-only mode: put the fonts in this folder, with no registration, `fc-cache` or registry.
    pub dest: Option<PathBuf>,
    /// Diagnostic codes to silence (info and warnings), like `Config::ignore`.
    pub ignore: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstalledFile {
    pub file_name: String,
    pub path: PathBuf,
    pub source: PathBuf,
    pub family: String,
    pub style: String,
    pub full_name: String,
    pub version: String,
    pub variable: bool,
    pub format: Format,
    pub size: u64,
    pub sha256: String,
    /// A different file of this name was there and has been replaced.
    pub replaced: bool,
    /// An identical file was already there; nothing was written.
    pub unchanged: bool,
    /// Windows: the registry value name (`Family Light (TrueType)`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registry_value: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstallReport {
    pub platform: PlatformKind,
    /// True with `dest`: files were only copied.
    pub copy_only: bool,
    /// The (first) folder the fonts went to.
    pub destination: PathBuf,
    pub files: Vec<InstalledFile>,
    /// What to tell the user next (restart apps, Font Book, ...).
    pub hint: String,
    pub diagnostics: Vec<Diagnostic>,
}

/// An already installed file that an install would touch.
#[derive(Debug, Clone, Serialize)]
pub struct Existing {
    pub path: PathBuf,
    pub file_name: String,
    /// Byte-identical to the new font (nothing to replace).
    pub same_content: bool,
    /// MyFonty installed it (it is in the install record).
    pub managed: bool,
    /// Left over from an earlier install of this family and not part of this one: it would be removed.
    pub stale: bool,
    pub installed_version: Option<String>,
    pub new_version: Option<String>,
}

/// What [`install`] found when an installed copy differs from the new fonts.
#[derive(Debug, Clone, Serialize)]
pub struct Conflict {
    pub family: String,
    pub destination: PathBuf,
    pub files: Vec<Existing>,
    /// One sentence for prompts and logs, e.g. `installed version 1.000, new version 1.010`.
    pub summary: String,
}

impl Conflict {
    /// The warning to show when the user did not confirm the replacement (`MF138`).
    pub fn not_replaced(&self) -> Diagnostic {
        Diagnostic::warning(
            MF138,
            format!(
                "{} is already installed ({}); not replaced because it was not confirmed (use --yes to replace)",
                self.family, self.summary
            ),
        )
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum InstallOutcome {
    /// Installed (new, or replaced with confirmation).
    Installed(InstallReport),
    /// Everything was already installed and identical: nothing written, nothing to ask.
    UpToDate(InstallReport),
    /// A different copy is installed; call again with `overwrite` to replace it. Nothing was written.
    AlreadyInstalled(Conflict),
}

/// One font recorded in the install record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedFile {
    pub file_name: String,
    pub sha256: String,
    pub full_name: String,
    pub version: String,
    pub registry_value: String,
    pub flavor: Flavor,
}

/// `installed/<family>.json`: exactly what was installed, so an uninstall removes only that.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallRecord {
    pub format_version: u32,
    pub family: String,
    pub platform: PlatformKind,
    pub destination: PathBuf,
    pub files: Vec<RecordedFile>,
}

struct Layout<'a> {
    platform: &'a dyn Platform,
    dest: Option<&'a Path>,
}

impl Layout<'_> {
    fn font_dir(&self, family: &str) -> Result<PathBuf> {
        match self.dest {
            Some(d) => Ok(d.to_path_buf()),
            None => self.platform.font_dir(family),
        }
    }
    fn record_path(&self, family: &str) -> Result<PathBuf> {
        let digest = myfonty_web::sha256_hex(family.to_lowercase().as_bytes());
        let slug = format!("{}-{}", sanitize_component(family), &digest[..8]);
        Ok(match self.dest {
            Some(d) => d.join(format!(".myfonty-installed-{slug}.json")),
            None => self.platform.record_dir()?.join(format!("{slug}.json")),
        })
    }
    fn registers(&self) -> bool {
        self.dest.is_none()
    }
    fn load_record(&self, family: &str) -> Result<Option<InstallRecord>> {
        let p = self.record_path(family)?;
        let bytes = match std::fs::read(&p) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(Error::io(&p, e)),
        };
        let rec: InstallRecord = serde_json::from_slice(&bytes)
            .map_err(|e| Error::Build(format!("the install record {} is damaged: {e}", p.display())))?;
        // The record sits in a user-writable folder: trust nothing in it. It must describe this
        // family's own folder and plain font file names, or an uninstall could delete anything.
        let dir = self.font_dir(family)?;
        let bad = rec.destination != dir
            || rec.files.iter().any(|f| !select::is_plain_file_name(&f.file_name) || !is_font_name(&f.file_name));
        if bad {
            return Err(Error::Build(format!(
                "the install record {} does not match {}; delete the record file to forget it",
                p.display(),
                dir.display()
            )));
        }
        Ok(Some(rec))
    }
    fn save_record(&self, rec: &InstallRecord) -> Result<()> {
        let p = self.record_path(&rec.family)?;
        let json = serde_json::to_vec_pretty(rec).map_err(|e| Error::Build(e.to_string()))?;
        let dir = p.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(dir).map_err(|e| Error::io(dir, e))?;
        crate::write_atomic(&p, &json)
    }
}

fn is_font_name(n: &str) -> bool {
    let l = n.to_ascii_lowercase();
    l.ends_with(".ttf") || l.ends_with(".otf")
}

fn silence(ignore: &[String], diags: Vec<Diagnostic>) -> Vec<Diagnostic> {
    crate::suppress(&Config { ignore: ignore.to_vec(), ..Config::default() }, diags)
}

/// Map an I/O error to `MF134` when it looks like "in use / not allowed", else a plain I/O error.
fn io_error(action: &str, path: &Path, e: std::io::Error) -> Error {
    let denied = e.kind() == std::io::ErrorKind::PermissionDenied || matches!(e.raw_os_error(), Some(5 | 32 | 33));
    if denied {
        Error::Diagnostics(vec![
            Diagnostic::error(
                MF134,
                format!(
                    "cannot {action} `{}`: {e}. If the font is in use, close the programs that use it (or sign out and in) and try again",
                    path.display()
                ),
            )
            .with_file(path),
        ])
    } else {
        Error::io(path, e)
    }
}

fn read_regular(path: &Path) -> Result<Option<Vec<u8>>> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io_error("inspect", path, e)),
        Ok(m) if !m.is_file() || m.len() > MAX_FONT_BYTES => Err(Error::Diagnostics(vec![
            Diagnostic::error(
                MF134,
                format!("`{}` already exists and is not a regular font file; it was left alone", path.display()),
            )
            .with_file(path),
        ])),
        Ok(_) => std::fs::read(path).map(Some).map_err(|e| io_error("read", path, e)),
    }
}

struct Planned {
    cand: Candidate,
    dir: PathBuf,
    path: PathBuf,
    value: String,
    old: Option<(String, Option<String>)>, // (sha256, version) of the file already there
    managed: bool,
}

impl Planned {
    fn unchanged(&self) -> bool {
        self.old.as_ref().is_some_and(|(sha, _)| *sha == self.cand.sha256)
    }
    fn reg(&self) -> Registration {
        Registration { path: self.path.clone(), value_name: self.value.clone(), flavor: self.cand.info.flavor }
    }
}

/// Install fonts for the current user. See the module docs and docs/INSTALL.md.
pub fn install(platform: &dyn Platform, source: InstallSource, opts: &InstallOptions) -> Result<InstallOutcome> {
    let layout = Layout { platform, dest: opts.dest.as_deref() };
    let chosen = select(gather(source)?, &Choice { format: opts.format, variable: opts.variable })?;

    // Refuse fonts that fail structural validation; keep warnings.
    let mut diags: Vec<Diagnostic> = Vec::new();
    let mut bad = Vec::new();
    for c in &chosen {
        for d in myfonty_sfnt::validate(&c.bytes) {
            if d.severity == Severity::Error {
                bad.push(
                    Diagnostic::error(MF133, format!("refusing to install `{}`: {}", c.file_name, d.message))
                        .with_file(&c.path),
                );
            } else {
                diags.push(d.with_file(&c.path));
            }
        }
    }
    if !bad.is_empty() {
        return Err(Error::Diagnostics(bad));
    }

    // Plan every file: destination, registry name, what is there now.
    let values =
        registry_value_names(&chosen.iter().map(|c| (c.info.full_name.as_str(), c.info.flavor)).collect::<Vec<_>>());
    let mut records: BTreeMap<String, Option<InstallRecord>> = BTreeMap::new();
    let mut plans: Vec<Planned> = Vec::new();
    for (cand, value) in chosen.into_iter().zip(values) {
        let family = cand.info.family.clone();
        let dir = layout.font_dir(&family)?;
        if !records.contains_key(&family) {
            records.insert(family.clone(), layout.load_record(&family)?);
        }
        let path = dir.join(&cand.file_name);
        if plans.iter().any(|p| p.path == path) {
            return Err(Error::Config(format!("two fonts would both be installed as `{}`", path.display())));
        }
        let old = read_regular(&path)?.map(|b| {
            let version = select::read_info(&b).ok().map(|i| i.version);
            (myfonty_web::sha256_hex(&b), version)
        });
        let managed = records[&family].as_ref().is_some_and(|r| r.files.iter().any(|f| f.file_name == cand.file_name));
        plans.push(Planned { cand, dir, path, value, old, managed });
    }

    // Files an earlier install of the same family put there that this one does not include.
    let mut stale: Vec<(String, PathBuf, RecordedFile)> = Vec::new();
    for (family, rec) in &records {
        for f in rec.iter().flat_map(|r| &r.files) {
            let path = layout.font_dir(family)?.join(&f.file_name);
            if !plans.iter().any(|p| p.path == path) && std::fs::symlink_metadata(&path).is_ok() {
                stale.push((family.clone(), path, f.clone()));
            }
        }
    }

    let differs = plans.iter().any(|p| p.old.is_some() && !p.unchanged()) || !stale.is_empty();
    if differs && !opts.overwrite {
        let mut files: Vec<Existing> = plans
            .iter()
            .filter(|p| p.old.is_some())
            .map(|p| Existing {
                path: p.path.clone(),
                file_name: p.cand.file_name.clone(),
                same_content: p.unchanged(),
                managed: p.managed,
                stale: false,
                installed_version: p.old.as_ref().and_then(|o| o.1.clone()).filter(|v| !v.is_empty()),
                new_version: Some(p.cand.info.version.clone()).filter(|v| !v.is_empty()),
            })
            .collect();
        files.extend(stale.iter().map(|(_, path, f)| Existing {
            path: path.clone(),
            file_name: f.file_name.clone(),
            same_content: false,
            managed: true,
            stale: true,
            installed_version: Some(f.version.clone()).filter(|v| !v.is_empty()),
            new_version: None,
        }));
        let family = plans.first().map(|p| p.cand.info.family.clone()).unwrap_or_default();
        let destination = plans.first().map(|p| p.dir.clone()).unwrap_or_default();
        let summary = conflict_summary(&files);
        return Ok(InstallOutcome::AlreadyInstalled(Conflict { family, destination, files, summary }));
    }

    let replaced_any = differs;
    let all_same = !plans.is_empty() && plans.iter().all(Planned::unchanged) && stale.is_empty();
    let files_of = |plans: &[Planned], replaced: bool| -> Vec<InstalledFile> {
        plans
            .iter()
            .map(|p| InstalledFile {
                file_name: p.cand.file_name.clone(),
                path: p.path.clone(),
                source: p.cand.path.clone(),
                family: p.cand.info.family.clone(),
                style: p.cand.info.style.clone(),
                full_name: p.cand.info.full_name.clone(),
                version: p.cand.info.version.clone(),
                variable: p.cand.info.variable,
                format: p.cand.format,
                size: p.cand.bytes.len() as u64,
                sha256: p.cand.sha256.clone(),
                replaced: replaced && p.old.is_some() && !p.unchanged(),
                unchanged: p.unchanged(),
                registry_value: (layout.registers() && platform.kind() == PlatformKind::Windows)
                    .then(|| p.value.clone()),
            })
            .collect()
    };
    let report = |plans: &[Planned], replaced: bool, mut diags: Vec<Diagnostic>, headline: Diagnostic| {
        diags.insert(0, headline);
        InstallReport {
            platform: platform.kind(),
            copy_only: !layout.registers(),
            destination: plans.first().map(|p| p.dir.clone()).unwrap_or_default(),
            files: files_of(plans, replaced),
            hint: if layout.registers() { platform.kind().hint().into() } else { String::new() },
            diagnostics: silence(&opts.ignore, diags),
        }
    };
    let family_list = || {
        let mut f: Vec<&str> = plans.iter().map(|p| p.cand.info.family.as_str()).collect();
        f.dedup();
        f.join(", ")
    };
    if all_same {
        let head = Diagnostic::info(
            MF137,
            format!("{} is already installed and up to date ({} file(s))", family_list(), plans.len()),
        );
        return Ok(InstallOutcome::UpToDate(report(&plans, false, diags, head)));
    }

    // Execute. 1) let the OS let go of what is about to change (Windows).
    let mut old_regs: Vec<Registration> = Vec::new();
    for p in plans.iter().filter(|p| p.old.is_some() && !p.unchanged()) {
        old_regs.push(p.reg());
    }
    for (_, path, f) in &stale {
        old_regs.push(Registration { path: path.clone(), value_name: f.registry_value.clone(), flavor: f.flavor });
    }
    if layout.registers() && !old_regs.is_empty() {
        platform.unregister(&old_regs)?;
    }
    let restore = |layout: &Layout| {
        if layout.registers() && !old_regs.is_empty() {
            let _ = platform.register(&old_regs);
        }
    };
    // 2) stage temp files in the destination folders, 3) rename them into place.
    let mut staged: Vec<(PathBuf, PathBuf)> = Vec::new();
    let cleanup = |staged: &[(PathBuf, PathBuf)]| staged.iter().for_each(|(t, _)| drop(std::fs::remove_file(t)));
    for p in plans.iter().filter(|p| !p.unchanged()) {
        let stage = || -> std::io::Result<PathBuf> {
            std::fs::create_dir_all(&p.dir)?;
            let tmp = p.dir.join(crate::output::temp_name(&p.cand.file_name));
            let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
            let r = std::io::Write::write_all(&mut f, &p.cand.bytes).and_then(|()| f.sync_all());
            r.inspect_err(|_| drop(std::fs::remove_file(&tmp))).map(|()| tmp)
        };
        match stage() {
            Ok(t) => staged.push((t, p.path.clone())),
            Err(e) => {
                cleanup(&staged);
                restore(&layout);
                return Err(io_error("write", &p.path, e));
            }
        }
    }
    for (i, (tmp, target)) in staged.iter().enumerate() {
        if let Err(e) = std::fs::rename(tmp, target) {
            cleanup(&staged[i..]);
            restore(&layout);
            return Err(io_error("replace", target, e));
        }
    }
    // 4) remove stale files, record, register.
    for (_, path, _) in &stale {
        std::fs::remove_file(path).map_err(|e| io_error("remove", path, e))?;
    }
    for family in records.keys() {
        let group: Vec<&Planned> = plans.iter().filter(|p| &p.cand.info.family == family).collect();
        layout.save_record(&InstallRecord {
            format_version: 1,
            family: family.clone(),
            platform: platform.kind(),
            destination: layout.font_dir(family)?,
            files: group
                .iter()
                .map(|p| RecordedFile {
                    file_name: p.cand.file_name.clone(),
                    sha256: p.cand.sha256.clone(),
                    full_name: p.cand.info.full_name.clone(),
                    version: p.cand.info.version.clone(),
                    registry_value: p.value.clone(),
                    flavor: p.cand.info.flavor,
                })
                .collect(),
        })?;
    }
    if layout.registers() {
        let regs: Vec<Registration> = plans.iter().map(Planned::reg).collect();
        diags.extend(platform.register(&regs)?);
    }
    let dest = plans.first().map(|p| p.dir.display().to_string()).unwrap_or_default();
    let mut head =
        vec![Diagnostic::info(MF130, format!("installed {} font file(s) of {} to {dest}", plans.len(), family_list()))];
    if replaced_any {
        let names: Vec<&str> =
            plans.iter().filter(|p| p.old.is_some() && !p.unchanged()).map(|p| p.cand.file_name.as_str()).collect();
        head.push(Diagnostic::info(
            MF131,
            format!("replaced existing installed files (confirmed): {}", names.join(", ")),
        ));
    }
    let first = head.remove(0);
    diags.splice(0..0, head);
    Ok(InstallOutcome::Installed(report(&plans, replaced_any, diags, first)))
}

fn conflict_summary(files: &[Existing]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let differing: Vec<&Existing> = files.iter().filter(|f| !f.same_content && !f.stale).collect();
    let pair = |f: &&Existing| f.installed_version.clone().zip(f.new_version.clone());
    if let Some((old, new)) = differing.iter().find_map(pair) {
        if old == new {
            parts.push(format!("same version {old}, but the content differs"));
        } else {
            parts.push(format!("installed version {old}, new version {new}"));
        }
    } else if !differing.is_empty() {
        parts.push("the installed copy differs from the new one".into());
    }
    let same = files.iter().filter(|f| f.same_content).count();
    if same > 0 {
        parts.push(format!("{same} file(s) are identical"));
    }
    let stale = files.iter().filter(|f| f.stale).count();
    if stale > 0 {
        parts.push(format!("{stale} older file(s) of this family would be removed"));
    }
    parts.join("; ")
}

/// What was removed by [`uninstall`], per family.
#[derive(Debug, Clone, Serialize)]
pub struct UninstallEntry {
    pub family: String,
    /// False when MyFonty has no install record for the family (nothing was touched).
    pub installed: bool,
    pub removed: Vec<PathBuf>,
    /// Recorded files that were already gone.
    pub missing: Vec<PathBuf>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UninstallReport {
    pub platform: PlatformKind,
    pub entries: Vec<UninstallEntry>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Remove what [`install`] installed for these families, and nothing else. A family that was never
/// installed is reported (`installed: false`), not an error.
pub fn uninstall(
    platform: &dyn Platform,
    families: &[String],
    dest: Option<&Path>,
    ignore: &[String],
) -> Result<UninstallReport> {
    let layout = Layout { platform, dest };
    let mut entries = Vec::new();
    let mut diags = Vec::new();
    for family in families {
        let Some(rec) = layout.load_record(family)? else {
            diags.push(Diagnostic::info(MF135, format!("{family} is not installed by MyFonty; nothing to remove")));
            entries.push(UninstallEntry { family: family.clone(), installed: false, removed: vec![], missing: vec![] });
            continue;
        };
        let dir = layout.font_dir(&rec.family)?;
        let present: Vec<&RecordedFile> =
            rec.files.iter().filter(|f| std::fs::symlink_metadata(dir.join(&f.file_name)).is_ok()).collect();
        if layout.registers() {
            let regs: Vec<Registration> = rec
                .files
                .iter()
                .map(|f| Registration {
                    path: dir.join(&f.file_name),
                    value_name: f.registry_value.clone(),
                    flavor: f.flavor,
                })
                .collect();
            diags.extend(platform.unregister(&regs)?);
        }
        let mut removed = Vec::new();
        let mut missing = Vec::new();
        for f in &rec.files {
            let path = dir.join(&f.file_name);
            if present.iter().any(|p| p.file_name == f.file_name) {
                std::fs::remove_file(&path).map_err(|e| io_error("remove", &path, e))?;
                removed.push(path);
            } else {
                missing.push(path);
            }
        }
        let rp = layout.record_path(&rec.family)?;
        std::fs::remove_file(&rp).map_err(|e| Error::io(&rp, e))?;
        if layout.registers() && matches!(platform.kind(), PlatformKind::Linux | PlatformKind::Other) {
            let _ = std::fs::remove_dir(&dir); // only succeeds when empty: it is our own family folder
        }
        diags.push(Diagnostic::info(
            MF135,
            format!("uninstalled {} font file(s) of {family} from {}", removed.len(), dir.display()),
        ));
        entries.push(UninstallEntry { family: family.clone(), installed: true, removed, missing });
    }
    Ok(UninstallReport { platform: platform.kind(), entries, diagnostics: silence(ignore, diags) })
}

/// The families of the fonts in a source (for `uninstall DIR` and the status query).
pub fn source_families(source: InstallSource) -> Result<Vec<String>> {
    let mut f: Vec<String> = gather(source)?.into_iter().map(|c| c.info.family).collect();
    f.sort();
    f.dedup();
    Ok(f)
}

/// Is a family installed (according to the install record)?
#[derive(Debug, Clone, Serialize)]
pub struct InstallStatus {
    pub family: String,
    pub installed: bool,
    pub destination: Option<PathBuf>,
    /// Version of the installed fonts (first recorded file).
    pub version: Option<String>,
    pub files: Vec<PathBuf>,
}

pub fn install_status(platform: &dyn Platform, family: &str, dest: Option<&Path>) -> Result<InstallStatus> {
    let layout = Layout { platform, dest };
    let rec = layout.load_record(family)?;
    let dir = layout.font_dir(family).ok();
    let files: Vec<PathBuf> = rec
        .iter()
        .flat_map(|r| r.files.iter().map(|f| r.destination.join(&f.file_name)))
        .filter(|p| p.is_file())
        .collect();
    Ok(InstallStatus {
        family: family.to_string(),
        installed: !files.is_empty(),
        destination: rec.as_ref().map(|r| r.destination.clone()).or(dir).filter(|_| rec.is_some()),
        version: rec.as_ref().and_then(|r| r.files.first()).map(|f| f.version.clone()).filter(|v| !v.is_empty()),
        files,
    })
}

#[cfg(test)]
mod tests;
