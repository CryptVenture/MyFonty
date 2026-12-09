//! Font version strings (`Major.Minor`, e.g. `1.000`) and the "bump after a successful build"
//! scheme. See docs/PROJECT-FILE.md ("Version bump").
//!
//! The three digits after the dot are read as a two-digit *minor* and a one-digit *patch*:
//! `1.234` is major 1, minor 23, patch 4.
//!
//! | kind    | effect                              | `1.234` becomes |
//! |---------|-------------------------------------|-----------------|
//! | `patch` | +0.001                              | `1.235`         |
//! | `minor` | +0.010, patch reset to 0            | `1.240`         |
//! | `major` | +1.000, minor and patch reset to 0  | `2.000`         |
//!
//! Overflow carries upwards (`1.999` + patch = `2.000`, `1.990` + minor = `2.000`).

use myfonty_model::{BumpKind, Config, Error, Result};

use crate::BuildReport;

/// Largest major number accepted (`head.fontRevision` is a signed 16.16 number; stay well inside).
const MAX_MAJOR: u32 = 32_767;

/// `(major, thousandths)` of a `Major.Minor` version, or an error saying what is wrong.
/// The minor part may have 1 to 3 digits and is read as a decimal fraction (`1.5` is `1.500`).
pub fn parse_font_version(s: &str) -> Result<(u32, u32)> {
    let bad =
        |why: &str| Error::Config(format!("font version `{s}` is not of the form Major.Minor, e.g. 1.000 ({why})"));
    let s = s.trim();
    let (major, minor) = s.split_once('.').ok_or_else(|| bad("missing the dot"))?;
    let digits = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    if !digits(major) || !digits(minor) {
        return Err(bad("only digits are allowed on both sides of the dot"));
    }
    if minor.len() > 3 {
        return Err(bad("at most 3 digits after the dot"));
    }
    let major: u32 = major.parse().ok().filter(|m| *m <= MAX_MAJOR).ok_or_else(|| bad("major is too large"))?;
    let thousandths: u32 = format!("{minor:0<3}").parse().map_err(|_| bad("minor is not a number"))?;
    Ok((major, thousandths))
}

/// True when `s` is a valid `Major.Minor` font version.
pub fn is_font_version(s: &str) -> bool {
    parse_font_version(s).is_ok()
}

/// Increase `version` as described in the module documentation. `BumpKind::None` returns the
/// version unchanged (not even validated); every other kind returns it normalised to three digits.
pub fn bump_version(version: &str, kind: BumpKind) -> Result<String> {
    if kind == BumpKind::None {
        return Ok(version.to_string());
    }
    let (major, frac) = parse_font_version(version)?;
    let total = major * 1000 + frac;
    let next = match kind {
        BumpKind::None => total,
        BumpKind::Patch => total + 1,
        BumpKind::Minor => (total / 10 + 1) * 10,
        BumpKind::Major => (major + 1) * 1000,
    };
    if next / 1000 > MAX_MAJOR {
        return Err(Error::Config(format!(
            "cannot bump version `{version}`: the major number would exceed {MAX_MAJOR}"
        )));
    }
    Ok(format!("{}.{:03}", next / 1000, next % 1000))
}

/// Apply `cfg.output.bump_version` after a **successful** build: the version that was built
/// (`report.version`) is increased, written into `cfg.names.version` and returned. Returns `None`
/// when no bump is configured or the version cannot be bumped (see `MF059`).
///
/// Front ends call this; [`crate::build`] never writes project files. Never call it for a failed build.
pub fn apply_version_bump(cfg: &mut Config, report: &BuildReport) -> Option<String> {
    bump_config(cfg, &report.version)
}

fn bump_config(cfg: &mut Config, built_version: &str) -> Option<String> {
    if cfg.output.bump_version == BumpKind::None {
        return None;
    }
    let next = bump_version(built_version, cfg.output.bump_version).ok()?;
    cfg.names.version = next.clone();
    Some(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(v: &str, k: BumpKind) -> String {
        bump_version(v, k).unwrap()
    }

    #[test]
    fn parses_major_minor() {
        assert_eq!(parse_font_version("1.000").unwrap(), (1, 0));
        assert_eq!(parse_font_version(" 2.5 ").unwrap(), (2, 500));
        assert_eq!(parse_font_version("0.01").unwrap(), (0, 10));
        assert_eq!(parse_font_version("12.345").unwrap(), (12, 345));
        for bad in
            ["", "1", "1.", ".5", "v1.000", "Version 1.000", "1.0.1", "1.0000", "a.b", "1.-1", "99999.0", "1,000"]
        {
            assert!(parse_font_version(bad).is_err(), "{bad:?} should be rejected");
        }
        assert!(is_font_version("1.000") && !is_font_version("1"));
    }

    #[test]
    fn patch_minor_major() {
        assert_eq!(b("1.000", BumpKind::Patch), "1.001");
        assert_eq!(b("1.234", BumpKind::Patch), "1.235");
        assert_eq!(b("1.239", BumpKind::Patch), "1.240");
        assert_eq!(b("1.999", BumpKind::Patch), "2.000");
        assert_eq!(b("1.000", BumpKind::Minor), "1.010");
        assert_eq!(b("1.234", BumpKind::Minor), "1.240");
        assert_eq!(b("1.990", BumpKind::Minor), "2.000");
        assert_eq!(b("1.999", BumpKind::Minor), "2.000");
        assert_eq!(b("1.234", BumpKind::Major), "2.000");
        assert_eq!(b("0.001", BumpKind::Major), "1.000");
    }

    #[test]
    fn short_minor_is_a_decimal_fraction_and_output_has_three_digits() {
        assert_eq!(b("1.5", BumpKind::Patch), "1.501");
        assert_eq!(b("1.0", BumpKind::Minor), "1.010");
        assert_eq!(b("2.1", BumpKind::Major), "3.000");
    }

    #[test]
    fn none_returns_the_input_untouched() {
        assert_eq!(b("whatever", BumpKind::None), "whatever");
        assert_eq!(b("1.0", BumpKind::None), "1.0");
    }

    #[test]
    fn errors_are_clear_and_overflow_is_refused() {
        let e = bump_version("one", BumpKind::Patch).unwrap_err().to_string();
        assert!(e.contains("Major.Minor") && e.contains("one"), "{e}");
        assert!(bump_version("32767.999", BumpKind::Patch).is_err());
        assert!(bump_version("32767.000", BumpKind::Major).is_err());
        assert_eq!(b("32766.999", BumpKind::Patch), "32767.000");
    }

    #[test]
    fn apply_bumps_the_built_version_into_the_config() {
        let mut cfg = Config::default();
        assert_eq!(bump_config(&mut cfg, "1.000"), None, "default is no bump");
        assert_eq!(cfg.names.version, "1.000");
        cfg.output.bump_version = BumpKind::Patch;
        assert_eq!(bump_config(&mut cfg, "1.000").as_deref(), Some("1.001"));
        assert_eq!(cfg.names.version, "1.001");
        cfg.names.version = "garbage".into();
        assert_eq!(bump_config(&mut cfg, "garbage"), None, "unbumpable versions are left alone");
        assert_eq!(cfg.names.version, "garbage");
    }
}
