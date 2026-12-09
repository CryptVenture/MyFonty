//! Developer tool: import a folder with synthesized masters and write one static TTF per instance.
//!
//! `cargo run --release -p myfonty-import --example weights_demo -- <svg dir> <out dir> Light:300 Bold:700 [key=value ...]`
//! Keys: `corners=round|bevel|miter`, `contrast=0.2`, `keep=false`, `respace=false`, `strength=1.2`.

use myfonty_import::{import, instance_font};
use myfonty_model::{Config, CornerStyle, MasterConfig, NullSink};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (dir, out) = (&args[0], &args[1]);
    let mut cfg = Config::default();
    cfg.input.dir = dir.into();
    cfg.names.family = "WeightDemo".into();
    cfg.output.timestamp = Some(1_700_000_000);
    for a in &args[2..] {
        if let Some((k, v)) = a.split_once('=') {
            match k {
                "corners" => {
                    cfg.synthesis.corners = match v {
                        "round" => CornerStyle::Round,
                        "bevel" => CornerStyle::Bevel,
                        _ => CornerStyle::Miter,
                    }
                }
                "contrast" => cfg.synthesis.contrast = Some(v.parse().unwrap()),
                "keep" => cfg.synthesis.keep_heights = v == "true",
                "respace" => cfg.synthesis.respace = v == "true",
                "strength" => cfg.synthesis.strength = v.parse().unwrap(),
                "weight" => cfg.style.weight = v.parse().unwrap(),
                _ => panic!("unknown key {k}"),
            }
        } else {
            let mut it = a.split(':');
            let name = it.next().unwrap().to_string();
            let weight: u16 = it.next().unwrap().parse().unwrap();
            let dir = it.next().map(std::path::PathBuf::from);
            cfg.masters.push(MasterConfig { name, weight, dir, grow: None });
        }
    }
    let t = std::time::Instant::now();
    let r = import(&cfg, &NullSink).unwrap();
    eprintln!("import: {:?}", t.elapsed());
    for d in &r.diagnostics {
        if d.code.starts_with("MF07") || d.severity != myfonty_model::Severity::Info {
            eprintln!("{:?} {} {} {}", d.severity, d.code, d.glyph.as_deref().unwrap_or(""), d.message);
        }
    }
    std::fs::create_dir_all(out).unwrap();
    let var = r.font.variation.as_ref().expect("variation");
    for inst in &var.instances {
        let f = instance_font(&r.font, &inst.name, inst.weight).unwrap();
        let bytes = myfonty_sfnt::build_ttf_with_tolerance(&f, 0.5).unwrap();
        let path = format!("{out}/{}-{}.ttf", f.names.family, inst.name);
        std::fs::write(&path, bytes).unwrap();
        eprintln!("wrote {path}");
    }
}
