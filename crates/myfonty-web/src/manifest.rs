//! Machine-readable build manifest (`myfonty.json`).
//!
//! Layout is stable: struct field order is the key order, artifacts are sorted by file name and
//! glyphs keep glyph-id order, so identical builds produce byte-identical manifests.

use std::collections::BTreeSet;

use myfonty_model::*;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::weights::{WeightSummary, weight_summaries};

/// Version of the manifest layout. Bump when keys change incompatibly.
pub const SCHEMA_VERSION: u32 = 1;

/// Lowercase hex SHA-256 of `bytes`. Core uses this to fill [`Artifact::sha256`].
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Serialize)]
struct Manifest<'a> {
    schema: u32,
    tool: Tool,
    font: FontInfo<'a>,
    metrics: &'a MetricsOut,
    glyph_count: usize,
    encoded_glyph_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    kerning: Option<KerningOut>,
    /// Variation axes of a multi-weight family (`wght`); absent for single-style fonts.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    axes: Vec<AxisOut<'a>>,
    /// Every named weight (masters, base and `[[instances]]`), sorted by weight; absent for
    /// single-style fonts.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    weights: Vec<WeightSummary>,
    glyphs: Vec<GlyphOut<'a>>,
    artifacts: Vec<ArtifactOut<'a>>,
}

#[derive(Serialize)]
struct AxisOut<'a> {
    tag: &'a str,
    name: &'a str,
    min: f32,
    default: f32,
    max: f32,
}

#[derive(Serialize)]
struct KerningOut {
    pairs: usize,
}

#[derive(Serialize)]
struct Tool {
    name: &'static str,
    version: &'static str,
}

#[derive(Serialize)]
struct FontInfo<'a> {
    family: &'a str,
    style: String,
    version: &'a str,
    weight: u16,
    width: u16,
    italic: bool,
    italic_angle: f32,
    #[serde(skip_serializing_if = "str::is_empty")]
    designer: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    license: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    license_url: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    copyright: &'a str,
}

#[derive(Serialize)]
struct MetricsOut {
    units_per_em: u16,
    ascent: i16,
    descent: i16,
    line_gap: i16,
    cap_height: i16,
    x_height: i16,
    underline_position: i16,
    underline_thickness: i16,
}

#[derive(Serialize)]
struct GlyphOut<'a> {
    id: usize,
    name: &'a str,
    codepoints: Vec<u32>,
    advance: u16,
    generated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    ligature: Option<Vec<u32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    feature: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    alternate_of: Option<&'a str>,
}

#[derive(Serialize)]
struct ArtifactOut<'a> {
    file_name: &'a str,
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    format: Option<Format>,
    mime: &'static str,
    size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    sha256: Option<&'a str>,
    /// Static instance (style) name, for fonts of a multi-weight family.
    #[serde(skip_serializing_if = "Option::is_none")]
    instance: Option<&'a str>,
    /// True for the variable font and its WOFF / WOFF2 conversions.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    variable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    weight: Option<u16>,
    /// True for the files of the italic companion (static italics and the italic variable font).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    italic: bool,
}

fn kind_and_mime(a: &Artifact) -> (&'static str, &'static str) {
    if let Some(f) = a.format {
        return ("font", f.mime());
    }
    let lower = a.file_name.to_ascii_lowercase();
    let ext = lower.rsplit_once('.').map_or("", |(_, e)| e);
    match ext {
        "css" => ("stylesheet", "text/css"),
        "html" | "htm" => ("specimen", "text/html"),
        "json" => ("manifest", "application/json"),
        _ => ("other", "application/octet-stream"),
    }
}

/// Serialise the build manifest as pretty-printed JSON (with trailing newline).
pub fn manifest(font: &Font, artifacts: &[Artifact]) -> Result<String> {
    let m = &font.metrics;
    let metrics = MetricsOut {
        units_per_em: m.units_per_em,
        ascent: m.ascent,
        descent: m.descent,
        line_gap: m.line_gap,
        cap_height: m.cap_height,
        x_height: m.x_height,
        underline_position: m.underline_position,
        underline_thickness: m.underline_thickness,
    };
    let encoded: BTreeSet<char> = font.cmap().into_iter().map(|(c, _)| c).collect();
    let glyphs = font
        .glyphs
        .iter()
        .enumerate()
        .map(|(id, g)| GlyphOut {
            id,
            name: &g.name,
            codepoints: g.codepoints.iter().map(|c| *c as u32).collect(),
            advance: g.advance,
            generated: g.kind == GlyphKind::Generated,
            ligature: g.ligature.as_ref().map(|l| l.iter().map(|c| *c as u32).collect()),
            feature: g.feature.as_deref(),
            alternate_of: g.alternate_of.as_deref(),
        })
        .collect();
    let mut sorted: Vec<&Artifact> = artifacts.iter().collect();
    sorted.sort_by(|a, b| a.file_name.cmp(&b.file_name));
    let artifacts = sorted
        .into_iter()
        .map(|a| {
            let (kind, mime) = kind_and_mime(a);
            ArtifactOut {
                file_name: &a.file_name,
                kind,
                format: a.format,
                mime,
                size: a.size,
                sha256: artifact_sha(a),
                instance: a.instance.as_deref(),
                variable: a.variable,
                weight: a.weight,
                italic: a.italic,
            }
        })
        .collect();

    let doc = Manifest {
        schema: SCHEMA_VERSION,
        tool: Tool { name: "myfonty", version: env!("CARGO_PKG_VERSION") },
        font: FontInfo {
            family: &font.names.family,
            style: font.subfamily(),
            version: &font.names.version,
            weight: font.style.weight,
            width: font.style.width,
            italic: font.style.italic,
            italic_angle: font.style.italic_angle,
            designer: &font.names.designer,
            license: &font.names.license,
            license_url: &font.names.license_url,
            copyright: &font.names.copyright,
        },
        metrics: &metrics,
        glyph_count: font.glyphs.len(),
        encoded_glyph_count: encoded.len(),
        kerning: Some(crate::svgfont::kerning_pair_count(font)).filter(|n| *n > 0).map(|pairs| KerningOut { pairs }),
        axes: font
            .variation
            .iter()
            .flat_map(|v| &v.axes)
            .map(|a| AxisOut { tag: &a.tag, name: &a.name, min: a.min, default: a.default, max: a.max })
            .collect(),
        weights: weight_summaries(font),
        glyphs,
        artifacts,
    };
    let mut json = serde_json::to_string_pretty(&doc).map_err(|e| Error::Build(format!("manifest: {e}")))?;
    json.push('\n');
    Ok(json)
}

fn artifact_sha(a: &Artifact) -> Option<&str> {
    a.sha256.as_deref()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testfont;

    #[test]
    fn italic_artifacts_are_flagged_and_upright_ones_are_not() {
        let mut font = testfont::weighted_font();
        font.style.italic = false;
        let arts = testfont::with_italics(testfont::weighted_artifacts(&[Format::Ttf], true, true));
        let v: serde_json::Value = serde_json::from_str(&manifest(&font, &arts).unwrap()).unwrap();
        let list = v["artifacts"].as_array().unwrap();
        let italic: Vec<&str> =
            list.iter().filter(|a| a["italic"] == true).map(|a| a["file_name"].as_str().unwrap()).collect();
        assert!(
            italic.contains(&"TestSans-Italic-VF.ttf") && italic.contains(&"TestSans-BoldItalic.ttf"),
            "{italic:?}"
        );
        assert!(list.iter().filter(|a| a["italic"] != true).all(|a| a.get("italic").is_none()));
        assert!(list.iter().any(|a| a["file_name"] == "TestSans-VF.ttf" && a.get("italic").is_none()));
    }

    #[test]
    fn sha256_known_vectors() {
        assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn manifest_structure_and_ordering() {
        let font = testfont::font();
        let mut arts = testfont::artifacts(&[Format::Woff2, Format::Ttf]);
        arts.push(Artifact { file_name: "TestSans-BoldItalic.css".into(), size: 12, ..Default::default() });
        let json = manifest(&font, &arts).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["schema"], 1);
        assert_eq!(v["tool"]["name"], "myfonty");
        assert_eq!(v["tool"]["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(v["font"]["family"], "Test Sans");
        assert_eq!(v["font"]["style"], "Bold Italic");
        assert_eq!(v["metrics"]["units_per_em"], 1000);
        assert_eq!(v["glyph_count"], 8);
        assert_eq!(v["encoded_glyph_count"], 7);
        assert_eq!(v["glyphs"][2]["name"], "A");
        assert_eq!(v["glyphs"][2]["codepoints"], serde_json::json!([65]));
        assert_eq!(v["glyphs"][6]["ligature"], serde_json::json!([102, 105]));
        assert_eq!(v["glyphs"][7]["feature"], "ss01");
        assert!(v["glyphs"][2].get("ligature").is_none());
        let names: Vec<_> =
            v["artifacts"].as_array().unwrap().iter().map(|a| a["file_name"].as_str().unwrap()).collect();
        assert_eq!(names, ["TestSans-BoldItalic.css", "TestSans-BoldItalic.ttf", "TestSans-BoldItalic.woff2"]);
        assert_eq!(v["artifacts"][0]["kind"], "stylesheet");
        assert_eq!(v["artifacts"][2]["mime"], "font/woff2");
        assert_eq!(v["artifacts"][2]["format"], "woff2");
        assert!(v["artifacts"][0].get("format").is_none());
    }

    #[test]
    fn manifest_reports_kerning_pair_count() {
        let mut font = testfont::font();
        let v: serde_json::Value = serde_json::from_str(&manifest(&font, &[]).unwrap()).unwrap();
        assert!(v.get("kerning").is_none());
        font.kerning = vec![
            KernPair { left: "A".into(), right: "B".into(), value: -80 },
            KernPair { left: "B".into(), right: "A".into(), value: -10 },
            KernPair { left: "ghost".into(), right: "A".into(), value: -10 },
        ];
        let v: serde_json::Value = serde_json::from_str(&manifest(&font, &[]).unwrap()).unwrap();
        assert_eq!(v["kerning"]["pairs"], 2);
    }

    #[test]
    fn sha256_is_listed_when_recorded() {
        let font = testfont::font();
        let mut arts = testfont::artifacts(&[Format::Woff2]);
        arts[0].sha256 = Some(sha256_hex(b"abc"));
        let v: serde_json::Value = serde_json::from_str(&manifest(&font, &arts).unwrap()).unwrap();
        assert_eq!(v["artifacts"][0]["sha256"], "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let v: serde_json::Value =
            serde_json::from_str(&manifest(&font, &testfont::artifacts(&[Format::Woff2])).unwrap()).unwrap();
        assert!(v["artifacts"][0].get("sha256").is_none());
    }

    #[test]
    fn manifest_is_deterministic_and_input_order_independent() {
        let font = testfont::font();
        let a = testfont::artifacts(&[Format::Ttf, Format::Woff]);
        let mut b = a.clone();
        b.reverse();
        assert_eq!(manifest(&font, &a).unwrap(), manifest(&font, &b).unwrap());
        assert!(manifest(&font, &a).unwrap().ends_with("}\n"));
    }

    #[test]
    fn multi_weight_manifest_lists_axes_weights_and_artifact_metadata() {
        let font = testfont::weighted_font();
        let arts = testfont::weighted_artifacts(&[Format::Ttf], true, true);
        let v: serde_json::Value = serde_json::from_str(&manifest(&font, &arts).unwrap()).unwrap();
        assert_eq!(v["axes"][0]["tag"], "wght");
        assert_eq!(v["axes"][0]["min"], 300.0);
        assert_eq!(v["axes"][0]["default"], 400.0);
        assert_eq!(v["axes"][0]["max"], 700.0);
        let w: Vec<_> = v["weights"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| (w["name"].as_str().unwrap(), w["weight"].as_u64().unwrap(), w["synthetic"].as_bool().unwrap()))
            .collect();
        assert_eq!(w, [("Light", 300, true), ("Regular", 400, false), ("Medium", 500, false), ("Bold", 700, false)]);
        let a =
            |name: &str| v["artifacts"].as_array().unwrap().iter().find(|a| a["file_name"] == name).unwrap().clone();
        assert_eq!(a("TestSans-VF.ttf")["variable"], true);
        assert!(a("TestSans-VF.ttf").get("instance").is_none() && a("TestSans-VF.ttf").get("weight").is_none());
        assert_eq!(a("TestSans-Bold.ttf")["instance"], "Bold");
        assert_eq!(a("TestSans-Bold.ttf")["weight"], 700);
        assert!(a("TestSans-Bold.ttf").get("variable").is_none());
    }

    #[test]
    fn single_style_manifest_has_no_weight_keys() {
        let v: serde_json::Value =
            serde_json::from_str(&manifest(&testfont::font(), &testfont::artifacts(&[Format::Ttf])).unwrap()).unwrap();
        for k in ["axes", "weights"] {
            assert!(v.get(k).is_none());
        }
        for k in ["instance", "variable", "weight"] {
            assert!(v["artifacts"][0].get(k).is_none());
        }
    }
}
