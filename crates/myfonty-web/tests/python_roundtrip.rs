//! Cross-checks the WOFF / WOFF2 / EOT encoders against fontTools (an independent decoder).
//!
//! Opt-in: set `MYFONTY_PYTHON` to a python that can `import fontTools, brotli`, e.g.
//!
//! ```text
//! python3 -m venv /tmp/venv && /tmp/venv/bin/pip install fonttools brotli
//! MYFONTY_PYTHON=/tmp/venv/bin/python cargo test -p myfonty-web --test python_roundtrip -- --nocapture
//! ```
//!
//! `MYFONTY_TEST_FONTS` may additionally hold a `:`-separated list of real `.ttf`/`.otf` paths
//! (never committed to the repo). Without the variable the test is skipped.

use std::path::{Path, PathBuf};
use std::process::Command;

const SCRIPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/py/verify_web.py");

fn python() -> Option<String> {
    let py = std::env::var("MYFONTY_PYTHON").ok().filter(|p| !p.is_empty())?;
    let ok = Command::new(&py)
        .args(["-I", "-c", "import fontTools, brotli"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !ok {
        eprintln!("skipping: `{py}` cannot import fontTools and brotli");
        return None;
    }
    Some(py)
}

fn run(py: &str, args: &[&str]) {
    let out = Command::new(py).arg("-I").arg(SCRIPT).args(args).output().expect("spawn python");
    let text = String::from_utf8_lossy(&out.stdout);
    if !text.trim().is_empty() {
        eprintln!("{}", text.trim());
    }
    assert!(
        out.status.success(),
        "python verification failed for {args:?}:\n{text}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn convert_and_verify(py: &str, src: &Path, work: &Path) {
    let bytes = std::fs::read(src).expect("read source font");
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("font");
    let is_cff = bytes.starts_with(b"OTTO");
    let woff = myfonty_web::woff(&bytes).expect("woff");
    let woff2 = myfonty_web::woff2(&bytes).expect("woff2");
    let woff_path = work.join(format!("{stem}.woff"));
    let woff2_path = work.join(format!("{stem}.woff2"));
    std::fs::write(&woff_path, &woff).unwrap();
    std::fs::write(&woff2_path, &woff2).unwrap();
    let mut args: Vec<PathBuf> = vec!["verify".into(), src.into(), woff_path, woff2_path];
    if !is_cff {
        let eot_path = work.join(format!("{stem}.eot"));
        std::fs::write(&eot_path, myfonty_web::eot(&bytes).expect("eot")).unwrap();
        args.push(eot_path);
    } else {
        assert!(myfonty_web::eot(&bytes).is_err(), "EOT must refuse CFF input");
    }
    let args: Vec<&str> = args.iter().map(|p| p.to_str().unwrap()).collect();
    run(py, &args);
}

#[test]
fn fonts_decode_identically_with_fonttools() {
    let Some(py) = python() else {
        eprintln!("skipping: set MYFONTY_PYTHON to a python with fontTools + brotli to run this test");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let synth = dir.path().join("gen");
    let out = dir.path().join("out");
    std::fs::create_dir_all(&synth).unwrap();
    std::fs::create_dir_all(&out).unwrap();
    run(&py, &["gen", synth.to_str().unwrap()]);

    let mut sources: Vec<PathBuf> = std::fs::read_dir(&synth).unwrap().map(|e| e.unwrap().path()).collect();
    sources.sort();
    if let Ok(extra) = std::env::var("MYFONTY_TEST_FONTS") {
        sources.extend(extra.split(':').filter(|s| !s.is_empty()).map(PathBuf::from));
    }
    assert!(sources.len() >= 5);
    for src in &sources {
        // Real fonts may share a stem; keep outputs apart.
        let work = out.join(format!("{}", sources.iter().position(|s| s == src).unwrap()));
        std::fs::create_dir_all(&work).unwrap();
        convert_and_verify(&py, src, &work);
    }
}
