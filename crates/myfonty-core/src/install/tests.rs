//! Install flow tests on a sandbox: real files in a temp dir, a fake OS layer, never the real
//! font folders, registry or `fc-cache`.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

use super::*;
use crate::{BuildReport, NullSink, build};

/// Build a one-glyph font family into `root/out` (TTF + OTF). `version` shows up in the name table.
fn build_font(root: &Path, family: &str, version: &str) -> BuildReport {
    let svg = root.join("svg");
    fs::create_dir_all(&svg).unwrap();
    fs::write(
        svg.join("A.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 20"><rect width="10" height="20"/></svg>"#,
    )
    .unwrap();
    let mut c = Config::default();
    c.input.dir = svg;
    c.output.dir = root.join("out");
    c.output.formats = [Format::Ttf, Format::Otf].into();
    c.output.timestamp = Some(1_700_000_000);
    c.names.family = family.into();
    c.names.version = version.into();
    build(&c, &NullSink).unwrap()
}

fn sandbox(kind: PlatformKind, root: &Path) -> SystemPlatform {
    SystemPlatform::sandboxed(kind, &root.join("home"))
}

fn installed(o: InstallOutcome) -> InstallReport {
    match o {
        InstallOutcome::Installed(r) => r,
        other => panic!("expected Installed, got {other:?}"),
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> =
        fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

#[test]
fn first_install_copies_the_ttf_and_writes_a_record_outside_the_font_folder() {
    let t = tempfile::tempdir().unwrap();
    let rep = build_font(t.path(), "Inst Test", "1.000");
    let p = sandbox(PlatformKind::MacOs, t.path());
    let r = installed(install(&p, InstallSource::Report(&rep), &InstallOptions::default()).unwrap());
    assert_eq!(r.files.len(), 1, "one file per style: the TTF, not also the OTF");
    let f = &r.files[0];
    assert!(f.file_name.ends_with(".ttf") && !f.replaced && !f.unchanged && f.registry_value.is_none());
    assert_eq!(r.destination, t.path().join("home/Library/Fonts"));
    assert_eq!(fs::read(&f.path).unwrap(), fs::read(rep.output_dir.join(&f.file_name)).unwrap());
    assert_eq!(
        names(&r.destination),
        std::slice::from_ref(&f.file_name),
        "no record or temp file in the shared font folder"
    );
    assert!(r.diagnostics.iter().any(|d| d.code == "MF130"));
    let st = install_status(&p, "Inst Test", None).unwrap();
    assert!(st.installed && st.version.as_deref() == Some("1.000"));
}

#[test]
fn second_install_is_up_to_date_then_changed_fonts_ask_before_replacing() {
    let t = tempfile::tempdir().unwrap();
    let p = sandbox(PlatformKind::MacOs, t.path());
    let rep = build_font(t.path(), "Inst Test", "1.000");
    let first = installed(install(&p, InstallSource::Report(&rep), &InstallOptions::default()).unwrap());
    let path = first.files[0].path.clone();
    let before = fs::read(&path).unwrap();

    let InstallOutcome::UpToDate(r) = install(&p, InstallSource::Report(&rep), &InstallOptions::default()).unwrap()
    else {
        panic!("identical fonts must report up to date");
    };
    assert!(r.files[0].unchanged && r.diagnostics[0].code == "MF137");

    let rep2 = build_font(t.path(), "Inst Test", "1.010");
    let InstallOutcome::AlreadyInstalled(c) =
        install(&p, InstallSource::Report(&rep2), &InstallOptions::default()).unwrap()
    else {
        panic!("a different copy must be offered for replacement");
    };
    assert_eq!(fs::read(&path).unwrap(), before, "nothing is written without confirmation");
    assert!(c.summary.contains("installed version 1.000, new version 1.010"), "{}", c.summary);
    assert!(!c.files[0].same_content && c.files[0].managed);
    assert_eq!(c.not_replaced().code, "MF138");

    let opts = InstallOptions { overwrite: true, ..Default::default() };
    let r = installed(install(&p, InstallSource::Report(&rep2), &opts).unwrap());
    assert!(r.files[0].replaced);
    assert!(r.diagnostics.iter().any(|d| d.code == "MF131" && d.message.contains("confirmed")));
    assert_eq!(fs::read(&path).unwrap(), fs::read(rep2.output_dir.join(&r.files[0].file_name)).unwrap());
    assert_eq!(names(path.parent().unwrap()).len(), 1, "no temp files left");
}

#[test]
fn switching_format_removes_the_recorded_old_file_after_confirmation() {
    let t = tempfile::tempdir().unwrap();
    let p = sandbox(PlatformKind::Linux, t.path());
    let rep = build_font(t.path(), "Inst Test", "1.000");
    let r = installed(install(&p, InstallSource::Report(&rep), &InstallOptions::default()).unwrap());
    assert!(r.destination.ends_with("fonts/MyFonty/Inst Test"));
    let otf = InstallOptions { format: Some(Format::Otf), ..Default::default() };
    let InstallOutcome::AlreadyInstalled(c) = install(&p, InstallSource::Report(&rep), &otf).unwrap() else { panic!() };
    assert!(c.files.iter().any(|f| f.stale));
    let r = installed(install(&p, InstallSource::Report(&rep), &InstallOptions { overwrite: true, ..otf }).unwrap());
    assert_eq!(names(&r.destination), [r.files[0].file_name.clone()]);
    assert!(r.files[0].file_name.ends_with(".otf"));
}

#[test]
fn uninstall_removes_only_recorded_files_and_is_clear_when_nothing_is_installed() {
    let t = tempfile::tempdir().unwrap();
    let p = sandbox(PlatformKind::MacOs, t.path());
    let rep = build_font(t.path(), "Inst Test", "1.000");
    let r = installed(install(&p, InstallSource::Report(&rep), &InstallOptions::default()).unwrap());
    let other = r.destination.join("Someone Elses.ttf");
    fs::write(&other, b"not ours").unwrap();
    let u = uninstall(&p, &["Inst Test".into()], None, &[]).unwrap();
    assert_eq!(u.entries[0].removed, [r.files[0].path.clone()]);
    assert!(other.exists() && !r.files[0].path.exists());
    let again = uninstall(&p, &["Inst Test".into()], None, &[]).unwrap();
    assert!(!again.entries[0].installed && again.diagnostics[0].message.contains("not installed"));
    assert!(!install_status(&p, "Inst Test", None).unwrap().installed);
}

#[test]
fn tampered_record_cannot_delete_other_files() {
    let t = tempfile::tempdir().unwrap();
    let p = sandbox(PlatformKind::MacOs, t.path());
    let rep = build_font(t.path(), "Inst Test", "1.000");
    installed(install(&p, InstallSource::Report(&rep), &InstallOptions::default()).unwrap());
    let rec_dir = p.record_dir().unwrap();
    let rec = fs::read_dir(&rec_dir).unwrap().next().unwrap().unwrap().path();
    let text = fs::read_to_string(&rec).unwrap().replacen("\"file_name\": \"", "\"file_name\": \"../../", 1);
    fs::write(&rec, text).unwrap();
    assert!(uninstall(&p, &["Inst Test".into()], None, &[]).is_err());
}

#[test]
fn copy_only_dest_mode_has_its_own_record_and_no_registration() {
    let t = tempfile::tempdir().unwrap();
    let p = sandbox(PlatformKind::Windows, t.path());
    let rep = build_font(t.path(), "Inst Test", "1.000");
    let dest = t.path().join("dest");
    let o = InstallOptions { dest: Some(dest.clone()), ..Default::default() };
    let r = installed(install(&p, InstallSource::Report(&rep), &o).unwrap());
    assert!(r.copy_only && r.files[0].registry_value.is_none() && r.hint.is_empty());
    assert!(!t.path().join("home").exists(), "copy-only never touches the platform folders");
    assert!(matches!(install(&p, InstallSource::Report(&rep), &o).unwrap(), InstallOutcome::UpToDate(_)));
    let u = uninstall(&p, &["Inst Test".into()], Some(&dest), &[]).unwrap();
    assert_eq!(u.entries[0].removed.len(), 1);
    assert!(names(&dest).is_empty());
}

#[derive(Default)]
struct Fake {
    dir: PathBuf,
    log: RefCell<Vec<String>>,
}
impl Platform for Fake {
    fn kind(&self) -> PlatformKind {
        PlatformKind::Windows
    }
    fn font_dir(&self, _: &str) -> Result<PathBuf> {
        Ok(self.dir.join("Fonts"))
    }
    fn record_dir(&self) -> Result<PathBuf> {
        Ok(self.dir.join("rec"))
    }
    fn register(&self, f: &[Registration]) -> Result<Vec<Diagnostic>> {
        self.log.borrow_mut().extend(f.iter().map(|r| format!("register {}", r.value_name)));
        Ok(vec![])
    }
    fn unregister(&self, f: &[Registration]) -> Result<Vec<Diagnostic>> {
        self.log.borrow_mut().extend(f.iter().map(|r| format!("unregister {}", r.value_name)));
        Ok(vec![])
    }
}

#[test]
fn windows_registers_value_names_and_unregisters_before_replacing() {
    let t = tempfile::tempdir().unwrap();
    let fake = Fake { dir: t.path().join("w"), ..Default::default() };
    let rep = build_font(t.path(), "Inst Test", "1.000");
    let r = installed(install(&fake, InstallSource::Report(&rep), &InstallOptions::default()).unwrap());
    let value = r.files[0].registry_value.clone().unwrap();
    assert!(value.ends_with(" (TrueType)") && value.starts_with("Inst Test"), "{value}");
    assert_eq!(*fake.log.borrow(), [format!("register {value}")]);
    fake.log.borrow_mut().clear();
    let rep2 = build_font(t.path(), "Inst Test", "1.010");
    let o = InstallOptions { overwrite: true, ..Default::default() };
    installed(install(&fake, InstallSource::Report(&rep2), &o).unwrap());
    assert_eq!(*fake.log.borrow(), [format!("unregister {value}"), format!("register {value}")]);
    uninstall(&fake, &["Inst Test".into()], None, &[]).unwrap();
    assert_eq!(fake.log.borrow().last().unwrap(), &format!("unregister {value}"));
}

#[test]
fn refuses_unreadable_fonts_links_directories_and_oversized_files() {
    let t = tempfile::tempdir().unwrap();
    let p = sandbox(PlatformKind::MacOs, t.path());
    let rep = build_font(t.path(), "Inst Test", "1.000");
    let good =
        rep.output_dir.join(rep.artifacts.iter().find(|a| a.file_name.ends_with(".ttf")).unwrap().file_name.clone());
    let junk = t.path().join("junk.ttf");
    fs::write(&junk, b"definitely not a font").unwrap();
    let dir = t.path().join("adir.ttf");
    fs::create_dir(&dir).unwrap();
    let big = t.path().join("big.ttf");
    fs::File::create(&big).unwrap().set_len(MAX_FONT_BYTES + 1).unwrap();
    #[cfg_attr(not(unix), allow(unused_mut))] // the symlink case below is unix-only
    let mut cases = vec![junk, dir, big];
    #[cfg(unix)]
    {
        let link = t.path().join("link.ttf");
        std::os::unix::fs::symlink(&good, &link).unwrap();
        cases.push(link);
    }
    for bad in cases {
        let e =
            install(&p, InstallSource::Files(&[good.clone(), bad.clone()]), &InstallOptions::default()).unwrap_err();
        let Error::Diagnostics(d) = e else { panic!("{bad:?}: {e}") };
        assert_eq!(d[0].code, "MF133", "{bad:?}");
    }
    assert!(!t.path().join("home").exists(), "a refused install writes nothing at all");
}

#[test]
#[cfg(unix)]
fn failed_copy_is_mf134_and_leaves_no_temp_files() {
    use std::os::unix::fs::PermissionsExt;
    let t = tempfile::tempdir().unwrap();
    let rep = build_font(t.path(), "Inst Test", "1.000");
    let dest = t.path().join("ro");
    fs::create_dir(&dest).unwrap();
    fs::set_permissions(&dest, fs::Permissions::from_mode(0o555)).unwrap();
    if fs::File::create(dest.join("probe")).is_ok() {
        return; // running as root: permissions do not apply
    }
    let p = sandbox(PlatformKind::MacOs, t.path());
    let o = InstallOptions { dest: Some(dest.clone()), ..Default::default() };
    let e = install(&p, InstallSource::Report(&rep), &o).unwrap_err();
    fs::set_permissions(&dest, fs::Permissions::from_mode(0o755)).unwrap();
    let Error::Diagnostics(d) = e else { panic!("{e}") };
    assert_eq!(d[0].code, "MF134");
    assert!(names(&dest).is_empty());
}

#[test]
fn nothing_to_install_without_ttf_or_otf_is_mf136() {
    let t = tempfile::tempdir().unwrap();
    fs::write(t.path().join("a.woff2"), b"x").unwrap();
    let p = sandbox(PlatformKind::MacOs, t.path());
    let Error::Diagnostics(d) = install(&p, InstallSource::Dir(t.path()), &InstallOptions::default()).unwrap_err()
    else {
        panic!()
    };
    assert_eq!(d[0].code, "MF136");
}
