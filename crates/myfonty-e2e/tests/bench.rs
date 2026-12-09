//! Quick, Criterion-free performance guard. Ignored by default:
//!
//! ```text
//! cargo test -p myfonty-e2e --release --test bench -- --ignored --nocapture
//! ```
//!
//! The wall-clock budget can be raised for slow machines with `MYFONTY_BENCH_BUDGET_SECS`.

use std::time::{Duration, Instant};

use myfonty_core::Format;
use myfonty_e2e::check::*;
use myfonty_e2e::fixtures::{self, Kind, Spec};
use myfonty_e2e::harness::*;

const GLYPHS: u32 = 500;

fn write_many(dir: &std::path::Path) {
    for i in 0..GLYPHS {
        // CJK Unified Ideographs block: 500 distinct, always-valid codepoints.
        let cp = 0x4E00 + i;
        let kind = match i % 4 {
            0 => Kind::Rect,
            1 => Kind::Ellipse,
            2 => Kind::Ring,
            _ => Kind::Triangle,
        };
        let spec = Spec { kind, w: 30.0 + (i % 17) as f32, h: 40.0 + (i % 23) as f32, below: (i % 3) as f32 };
        std::fs::write(dir.join(format!("U+{cp:04X}.svg")), fixtures::svg_for(spec, fixtures::Layout::Tight, false))
            .unwrap();
    }
}

#[test]
#[ignore = "benchmark: run explicitly (see module docs)"]
fn build_500_glyphs_in_reasonable_time() {
    let project = Project::empty();
    write_many(&project.input);
    let mut cfg = project.config("dist");
    cfg.output.formats = [Format::Ttf, Format::Otf, Format::Woff, Format::Woff2].into();

    let budget = std::env::var("MYFONTY_BENCH_BUDGET_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .map(Duration::from_secs)
        .unwrap_or(Duration::from_secs(30));
    let start = Instant::now();
    let report = build(&cfg);
    let elapsed = start.elapsed();
    eprintln!("built {} glyphs in {elapsed:.2?} (budget {budget:?})", report.glyph_count);
    for a in &report.artifacts {
        eprintln!("  {:<28} {:>9} bytes", a.file_name, a.size);
    }
    assert!(elapsed < budget, "build took {elapsed:?}, budget {budget:?}");
    assert!(report.glyph_count >= GLYPHS as usize);

    let ttf = read_artifact(&report, Format::Ttf);
    let f = Sfnt::parse(&ttf);
    assert!(f.gid(char::from_u32(0x4E00).unwrap()).is_some());
    assert!(f.gid(char::from_u32(0x4E00 + GLYPHS - 1).unwrap()).is_some());
    // A second build must be at least as fast as the budget too (no pathological caching bugs).
    let again = Instant::now();
    build(&project.config("dist2"));
    assert!(again.elapsed() < budget);
}
