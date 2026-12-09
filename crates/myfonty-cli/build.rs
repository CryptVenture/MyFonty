//! Embeds build info (target triple, profile, optional git hash) for `myfonty --version`.
use std::process::Command;

fn main() {
    let target = std::env::var("TARGET").unwrap_or_else(|_| "unknown".into());
    let profile = std::env::var("PROFILE").unwrap_or_else(|_| "unknown".into());
    let git = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "nogit".into());
    println!("cargo:rustc-env=MYFONTY_TARGET={target}");
    println!("cargo:rustc-env=MYFONTY_PROFILE={profile}");
    println!("cargo:rustc-env=MYFONTY_GIT={git}");
    println!("cargo:rerun-if-changed=build.rs");
}
