//! The licence catalog: the single source of truth for licence names, the short texts that go into
//! the font's `name` table (IDs 13 and 14), how a free-text licence is recognised, and the full
//! licence texts shipped in a distribution package (see docs/PACKAGING.md).
//!
//! Three consumers share it: [`LicenseChoice::Auto`](myfonty_model::LicenseChoice) in the package,
//! the package's licence file, and the desktop app's licence drop-down ([`license_options`]).
//! The full texts are the canonical files, unmodified, in `src/licenses/` (sources and SHA-256
//! hashes are listed in docs/PACKAGING.md); only the copyright lines of the OFL and MIT texts are
//! filled in from `names.copyright`.

use myfonty_model::{FontNames, LicenseChoice};
use serde::Serialize;

const OFL_TEXT: &str = include_str!("licenses/OFL-1.1.txt");
const APACHE_TEXT: &str = include_str!("licenses/Apache-2.0.txt");
const MIT_TEXT: &str = include_str!("licenses/MIT.txt");
const CC0_TEXT: &str = include_str!("licenses/CC0-1.0.txt");
const CC_BY_TEXT: &str = include_str!("licenses/CC-BY-4.0.txt");

/// First line of the OFL licence notice; everything before it in the official file is the
/// copyright-holder template that [`full_text`] replaces with `names.copyright`.
const OFL_BODY_MARKER: &str = "This Font Software is licensed under";
const OFL_PLACEHOLDER: &str = "Copyright (c) <dates>, <Copyright Holder> (<URL|email>)";
const MIT_PLACEHOLDER_LINE: &str = "Copyright (c) <year> <copyright holders>";

/// How a catalog entry is turned into the licence file of a package.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Text {
    /// SIL OFL 1.1: copyright header from `names.copyright`, then the official text.
    Ofl,
    /// Shipped unchanged.
    Verbatim(&'static str),
    /// MIT: the official text with its copyright line from `names.copyright`.
    Mit,
    /// `names.copyright` followed by `names.license` / `names.license_url` (no standard text exists).
    Statement,
    /// Nothing can be written.
    None,
}

struct Entry {
    id: &'static str,
    label: &'static str,
    spdx: Option<&'static str>,
    license: &'static str,
    license_url: &'static str,
    choice: Option<LicenseChoice>,
    recommended: bool,
    note: &'static str,
    text: Text,
    /// Phrases (lower-case words) that name this licence inside `names.license`.
    names: &'static [&'static str],
    /// URL prefixes (lower-case, without scheme and `www.`) of this licence's pages.
    urls: &'static [&'static str],
    /// Major version the licence text is for; a phrase followed by another version does not match
    /// (`Apache License 1.1` is not Apache 2.0).
    major: Option<&'static str>,
}

const CATALOG: &[Entry] = &[
    Entry {
        id: "ofl",
        label: "SIL Open Font License 1.1 (the usual choice for free fonts)",
        spdx: Some("OFL-1.1"),
        license: "This Font Software is licensed under the SIL Open Font License, Version 1.1. This license is available with a FAQ at: https://openfontlicense.org",
        license_url: "https://openfontlicense.org",
        choice: Some(LicenseChoice::Ofl),
        recommended: true,
        note: "Free to use, study, share and modify; the font may not be sold by itself. Made for fonts.",
        text: Text::Ofl,
        names: &["ofl", "open font license", "open font licence", "sil"],
        urls: &["scripts.sil.org/ofl", "openfontlicense.org", "opensource.org/licenses/ofl-1.1"],
        major: Some("1"),
    },
    Entry {
        id: "apache-2.0",
        label: "Apache License 2.0",
        spdx: Some("Apache-2.0"),
        license: "Licensed under the Apache License, Version 2.0. You may obtain a copy of the License at https://www.apache.org/licenses/LICENSE-2.0",
        license_url: "https://www.apache.org/licenses/LICENSE-2.0",
        choice: Some(LicenseChoice::Apache2),
        recommended: false,
        note: "Permissive, with a patent grant. Used by many Google fonts.",
        text: Text::Verbatim(APACHE_TEXT),
        names: &["apache"],
        urls: &["apache.org/licenses/license-2.0"],
        major: Some("2"),
    },
    Entry {
        id: "mit",
        label: "MIT License",
        spdx: Some("MIT"),
        license: "Licensed under the MIT License. https://opensource.org/license/mit",
        license_url: "https://opensource.org/license/mit",
        choice: Some(LicenseChoice::Mit),
        recommended: false,
        note: "Very short and permissive: keep the copyright notice and the licence text with copies.",
        text: Text::Mit,
        names: &["mit"],
        urls: &["opensource.org/licenses/mit", "opensource.org/license/mit"],
        major: None,
    },
    Entry {
        id: "cc0",
        label: "CC0 1.0 / public domain",
        spdx: Some("CC0-1.0"),
        license: "To the extent possible under law, the designer has waived all copyright and related or neighboring rights to this font (CC0 1.0 Universal Public Domain Dedication).",
        license_url: "https://creativecommons.org/publicdomain/zero/1.0/",
        choice: Some(LicenseChoice::Cc0),
        recommended: false,
        note: "Gives up all rights: anyone may do anything with the font, with no conditions.",
        text: Text::Verbatim(CC0_TEXT),
        names: &["cc0", "cc 0", "creative commons zero"],
        urls: &["creativecommons.org/publicdomain/zero/1.0"],
        major: Some("1"),
    },
    Entry {
        id: "cc-by-4.0",
        label: "Creative Commons Attribution 4.0 (CC BY 4.0)",
        spdx: Some("CC-BY-4.0"),
        license: "This font is licensed under the Creative Commons Attribution 4.0 International License (CC BY 4.0).",
        license_url: "https://creativecommons.org/licenses/by/4.0/",
        choice: None,
        recommended: false,
        note: "Anyone may use and change the font if they credit you. Creative Commons does not recommend it for software; the full text is packaged only while the licence is recognised from the metadata (`Auto`).",
        text: Text::Verbatim(CC_BY_TEXT),
        names: &["cc by", "creative commons attribution"],
        urls: &["creativecommons.org/licenses/by/4.0"],
        major: Some("4"),
    },
    Entry {
        id: "proprietary",
        label: "All rights reserved / proprietary / commercial (custom terms)",
        spdx: None,
        license: "All rights reserved. This font is proprietary; using it requires a licence from the copyright holder.",
        license_url: "",
        choice: None,
        recommended: false,
        note: "For fonts that are sold or shared under your own terms. The package gets a short licence file with your copyright line; add your real agreement with `package.extra` or `package.license_file`.",
        text: Text::Statement,
        names: &["all rights reserved", "proprietary", "commercial license", "commercial licence", "eula"],
        urls: &[],
        major: None,
    },
    Entry {
        id: "custom",
        label: "Custom (write my own text)",
        spdx: None,
        license: "",
        license_url: "",
        choice: None,
        recommended: false,
        note: "Choosing this changes nothing: write your own licence text and URL in the fields below.",
        text: Text::None,
        names: &[],
        urls: &[],
        major: None,
    },
];

/// One licence of the catalog, as the desktop drop-down and `myfonty licenses` show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LicenseOption {
    /// Stable identifier (`ofl`, `apache-2.0`, `mit`, `cc0`, `cc-by-4.0`, `proprietary`, `custom`).
    pub id: String,
    /// Plain-language name.
    pub label: String,
    /// SPDX identifier, when the licence has one.
    pub spdx: Option<String>,
    /// The value of `names.license` (name ID 13) for this licence; empty for `custom`.
    pub license: String,
    /// The value of `names.license_url` (name ID 14); empty when the licence has no canonical page.
    pub license_url: String,
    /// The `package.license` setting that writes this licence's full text, if there is one.
    pub choice: Option<LicenseChoice>,
    /// True for the licence MyFonty suggests for free fonts.
    pub recommended: bool,
    /// True when the full licence text is shipped (so the package can contain it).
    pub packaged_text: bool,
    /// One-sentence explanation for the UI.
    pub note: String,
}

fn option_of(e: &Entry) -> LicenseOption {
    LicenseOption {
        id: e.id.into(),
        label: e.label.into(),
        spdx: e.spdx.map(Into::into),
        license: e.license.into(),
        license_url: e.license_url.into(),
        choice: e.choice,
        recommended: e.recommended,
        packaged_text: !matches!(e.text, Text::None),
        note: e.note.into(),
    }
}

/// Every licence of the catalog in display order (`custom` last).
pub fn license_options() -> Vec<LicenseOption> {
    CATALOG.iter().map(option_of).collect()
}

/// The catalog entry named by a `package.license` choice.
fn entry_of_choice(choice: LicenseChoice) -> Option<&'static Entry> {
    CATALOG.iter().find(|e| e.choice == Some(choice))
}

fn entry_by_id(id: &str) -> Option<&'static Entry> {
    CATALOG.iter().find(|e| e.id == id)
}

// ---- recognition -------------------------------------------------------------------------------------

/// Lower-case alphanumeric words: `"Apache-2.0, see..."` becomes `apache 2 0 see`.
fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
}

/// Index just past the first occurrence of the phrase `needle` in `hay`, searching from `from`.
fn find_phrase(hay: &[String], needle: &[&str], from: usize) -> Option<usize> {
    (from..hay.len().checked_sub(needle.len().saturating_sub(1))?)
        .find(|&i| needle.iter().enumerate().all(|(k, w)| hay[i + k] == *w))
        .map(|i| i + needle.len())
}

/// Words that turn `cc by` into another Creative Commons licence (`CC BY-SA`).
const CC_BY_SUFFIXES: [&str; 7] = ["sa", "nc", "nd", "sharealike", "noncommercial", "noderivatives", "noderivs"];

fn text_matches(e: &Entry, hay: &[String]) -> bool {
    e.names.iter().any(|phrase| {
        let needle: Vec<&str> = phrase.split(' ').collect();
        let mut from = 0;
        while let Some(end) = find_phrase(hay, &needle, from) {
            from = end;
            let next = hay.get(end).map(String::as_str);
            if e.id == "cc-by-4.0" && next.is_some_and(|w| CC_BY_SUFFIXES.contains(&w)) {
                continue;
            }
            // The first number after the name is the version; another version is another licence.
            let version = hay.iter().skip(end).take(4).find(|w| w.chars().all(|c| c.is_ascii_digit()));
            if let (Some(want), Some(got)) = (e.major, version)
                && want != got
            {
                continue;
            }
            return true;
        }
        false
    })
}

/// `https://www.Apache.org/licenses/LICENSE-2.0.txt?x#y` becomes `apache.org/licenses/license-2.0.txt`.
fn normalize_url(url: &str) -> String {
    let u = url.trim().to_lowercase();
    let u = u.split(['?', '#']).next().unwrap_or("");
    let u = u.strip_prefix("https://").or_else(|| u.strip_prefix("http://")).unwrap_or(u);
    u.strip_prefix("www.").unwrap_or(u).trim_end_matches('/').to_string()
}

fn single<'a>(mut hits: impl Iterator<Item = &'a Entry>) -> Option<&'a Entry> {
    let first = hits.next()?;
    hits.next().is_none().then_some(first)
}

fn recognize_entry(license: &str, url: &str) -> Option<&'static Entry> {
    let hay = words(license);
    // Two different licences named together ("Apache or MIT") are not one catalog entry.
    let by_text = single(CATALOG.iter().filter(|e| text_matches(e, &hay)));
    let url = normalize_url(url);
    let by_url = (!url.is_empty())
        .then(|| single(CATALOG.iter().filter(|e| e.urls.iter().any(|p| url.starts_with(p)))))
        .flatten();
    match (by_text, by_url) {
        (Some(a), Some(b)) => (a.id == b.id).then_some(a),
        (Some(a), None) | (None, Some(a)) => Some(a),
        (None, None) => None,
    }
}

/// The id of the catalog licence that `names.license` / `names.license_url` name, or `None`
/// (shown as "Custom"). Recognition is by whole words and URL prefixes, case-insensitively; it is
/// the same code `package.license = "auto"` uses.
pub fn recognize_license(license: &str, license_url: &str) -> Option<String> {
    recognize_entry(license, license_url).map(|e| e.id.to_string())
}

// ---- package texts -----------------------------------------------------------------------------------

/// What [`resolve`] decided for `package.license`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Resolved {
    /// Catalog id, or `None` for a verbatim `names.license` text.
    pub id: Option<&'static str>,
    pub label: String,
    pub spdx: Option<&'static str>,
    pub url: String,
    /// The licence file; `None` when there is nothing to write.
    pub text: Option<String>,
    /// The copyright line was missing and a placeholder was written.
    pub placeholder: bool,
}

/// `names.license` of this length or more is taken to be a full licence text in `Auto` mode.
const LONG_TEXT: usize = 200;

/// Decide which licence file the package gets. `License::None` and an unrecognised short
/// `names.license` give `text: None`.
pub(crate) fn resolve(choice: LicenseChoice, names: &FontNames) -> Resolved {
    let entry = match choice {
        LicenseChoice::None => None,
        LicenseChoice::Auto => recognize_entry(&names.license, &names.license_url),
        c => entry_of_choice(c),
    };
    if let Some(e) = entry {
        let (text, placeholder) = full_text(e, names);
        let url =
            if e.license_url.is_empty() { names.license_url.trim().to_string() } else { e.license_url.to_string() };
        return Resolved { id: Some(e.id), label: e.label.into(), spdx: e.spdx, url, text, placeholder };
    }
    let own = names.license.trim();
    if choice == LicenseChoice::Auto && own.chars().count() >= LONG_TEXT {
        return Resolved {
            id: None,
            label: "Custom licence (text from names.license)".into(),
            spdx: None,
            url: names.license_url.trim().into(),
            text: Some(format!("{own}\n")),
            placeholder: false,
        };
    }
    Resolved {
        id: None,
        label: "No licence file".into(),
        spdx: None,
        url: String::new(),
        text: None,
        placeholder: false,
    }
}

fn full_text(e: &Entry, names: &FontNames) -> (Option<String>, bool) {
    let copyright = names.copyright.trim();
    let line = |placeholder: &str| {
        if copyright.is_empty() { (placeholder.to_string(), true) } else { (copyright.to_string(), false) }
    };
    match e.text {
        Text::Ofl => {
            let (header, ph) = line(OFL_PLACEHOLDER);
            let body = OFL_TEXT.find(OFL_BODY_MARKER).map_or(OFL_TEXT, |i| &OFL_TEXT[i..]);
            (Some(format!("{header}\n\n{body}")), ph)
        }
        Text::Mit => {
            let (header, ph) = line(MIT_PLACEHOLDER_LINE);
            (Some(MIT_TEXT.replacen(MIT_PLACEHOLDER_LINE, &header, 1)), ph)
        }
        Text::Verbatim(t) => (Some(t.to_string()), false),
        Text::Statement => {
            let (header, ph) = line("Copyright (c) <year> <copyright holder>");
            let own = names.license.trim();
            let mut s = format!("{header}\n\n{}\n", if own.is_empty() { e.license } else { own });
            if !names.license_url.trim().is_empty() {
                s.push_str(&format!("\n{}\n", names.license_url.trim()));
            }
            (Some(s), ph)
        }
        Text::None => (None, false),
    }
}

/// Catalog entry by id, for tests and front ends.
pub fn license_option(id: &str) -> Option<LicenseOption> {
    entry_by_id(id).map(option_of)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn sha(s: &str) -> String {
        myfonty_web::sha256_hex(s.as_bytes())
    }

    #[test]
    fn ids_are_unique_and_custom_is_last() {
        let ids: Vec<_> = CATALOG.iter().map(|e| e.id).collect();
        assert_eq!(ids.iter().collect::<BTreeSet<_>>().len(), ids.len());
        assert_eq!(*ids.last().unwrap(), "custom");
        assert_eq!(CATALOG.iter().filter(|e| e.recommended).count(), 1);
        assert!(CATALOG[0].recommended && CATALOG[0].label.contains("usual choice"));
    }

    #[test]
    fn entries_are_complete_and_urls_are_https() {
        for e in CATALOG.iter().filter(|e| e.id != "custom") {
            assert!(!e.label.is_empty() && !e.license.is_empty() && !e.note.is_empty(), "{}", e.id);
            assert!(e.license_url.is_empty() || e.license_url.starts_with("https://"), "{}", e.id);
            assert_eq!(e.spdx.is_none(), matches!(e.id, "proprietary"), "{}", e.id);
        }
        // Everything with a standard text has a non-empty one.
        let n = FontNames { copyright: "Copyright (c) 2026 A".into(), ..FontNames::default() };
        for e in CATALOG {
            let (t, _) = full_text(e, &n);
            assert_eq!(t.is_some(), e.text != Text::None, "{}", e.id);
            assert!(t.is_none_or(|t| t.len() > 100), "{}", e.id);
        }
    }

    #[test]
    fn every_entry_recognises_itself_by_text_and_by_url() {
        for e in CATALOG.iter().filter(|e| e.id != "custom") {
            assert_eq!(recognize_license(e.license, "").as_deref(), Some(e.id), "text of {}", e.id);
            if !e.license_url.is_empty() {
                assert_eq!(recognize_license("", e.license_url).as_deref(), Some(e.id), "url of {}", e.id);
                assert_eq!(recognize_license(e.license, e.license_url).as_deref(), Some(e.id), "both of {}", e.id);
            }
        }
        assert_eq!(recognize_license("", ""), None);
        assert_eq!(recognize_license("anything I like", "https://example.org/terms"), None);
    }

    #[test]
    fn recognition_table() {
        let t = [
            ("SIL Open Font License, Version 1.1", "", Some("ofl")),
            ("OFL 1.1", "", Some("ofl")),
            ("this font is under the sil open font licence", "", Some("ofl")),
            ("", "http://scripts.sil.org/OFL", Some("ofl")),
            ("", "https://scripts.sil.org/OFL/", Some("ofl")),
            ("", "https://www.openfontlicense.org/open-font-license-official-text/", Some("ofl")),
            ("Apache License 2.0", "", Some("apache-2.0")),
            ("Apache-2.0", "", Some("apache-2.0")),
            ("", "http://www.apache.org/licenses/LICENSE-2.0.html", Some("apache-2.0")),
            ("MIT", "", Some("mit")),
            ("The MIT License (MIT)", "", Some("mit")),
            ("", "https://opensource.org/licenses/MIT", Some("mit")),
            ("", "https://opensource.org/license/mit/", Some("mit")),
            ("CC0", "", Some("cc0")),
            ("CC0 1.0 Universal", "", Some("cc0")),
            ("Creative Commons Zero", "", Some("cc0")),
            ("", "https://creativecommons.org/publicdomain/zero/1.0/legalcode", Some("cc0")),
            ("CC BY 4.0", "", Some("cc-by-4.0")),
            ("Creative Commons Attribution 4.0 International", "", Some("cc-by-4.0")),
            ("All rights reserved", "", Some("proprietary")),
            // not the same licence
            ("CC BY-SA 4.0", "", None),
            ("CC BY-NC 4.0", "", None),
            ("Creative Commons Attribution 3.0", "", None),
            ("Apache License 1.1", "", None),
            ("Apache or MIT", "", None),
            ("Permission is granted to permit use", "", None),
            ("", "https://creativecommons.org/licenses/by-sa/4.0/", None),
            // text and URL disagree
            ("MIT", "https://scripts.sil.org/OFL", None),
        ];
        for (text, url, want) in t {
            assert_eq!(recognize_license(text, url).as_deref(), want, "{text:?} / {url:?}");
        }
    }

    #[test]
    fn canonical_texts_are_pinned() {
        // SHA-256 of the files as published (see docs/PACKAGING.md for the sources).
        assert_eq!(sha(APACHE_TEXT), "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30");
        assert_eq!(sha(OFL_TEXT), "1d361a8f8e8ce6e68457dcd93fb56e162e6baa3bbb7e7573a290d44399f6b57e");
        assert_eq!(sha(CC0_TEXT), "a2010f343487d3f7618affe54f789f5487602331c0a8d03f49e9a7c547cf0499");
        assert_eq!(sha(CC_BY_TEXT), "9ba9550ad48438d0836ddab3da480b3b69ffa0aac7b7878b5a0039e7ab429411");
        assert_eq!(sha(MIT_TEXT), "b05785f9f18e6716bab63424b11454513b9943a222595b70411009202fc592b5");
    }

    #[test]
    fn ofl_header_is_the_users_copyright_line() {
        let n = FontNames {
            copyright: "Copyright (c) 2026 Ada Lovelace (https://example.org), with Reserved Font Name \"Ada\".".into(),
            ..FontNames::default()
        };
        let r = resolve(LicenseChoice::Ofl, &n);
        let t = r.text.unwrap();
        assert!(!r.placeholder);
        assert!(t.starts_with("Copyright (c) 2026 Ada Lovelace"));
        assert!(t.contains("\n\nThis Font Software is licensed under the SIL Open Font License, Version 1.1."));
        assert!(t.ends_with(&OFL_TEXT[OFL_TEXT.find("PERMISSION & CONDITIONS").unwrap()..]));
        // No template lines of the official file survive.
        assert!(!t.contains("<dates>") && !t.contains("<Reserved Font Name>"));
        // Without a copyright line the placeholder is marked as one.
        let r = resolve(LicenseChoice::Ofl, &FontNames::default());
        assert!(r.placeholder && r.text.unwrap().starts_with(OFL_PLACEHOLDER));
    }

    #[test]
    fn mit_gets_the_copyright_line() {
        let n = FontNames { copyright: "Copyright (c) 2026 Ada".into(), ..FontNames::default() };
        let t = resolve(LicenseChoice::Mit, &n).text.unwrap();
        assert!(t.starts_with("MIT License\n\nCopyright (c) 2026 Ada\n\nPermission is hereby granted"));
        assert!(resolve(LicenseChoice::Mit, &FontNames::default()).placeholder);
    }

    #[test]
    fn auto_follows_the_metadata_and_roundtrips_every_preset() {
        for o in license_options().iter().filter(|o| o.packaged_text) {
            let n = FontNames {
                license: o.license.clone(),
                license_url: o.license_url.clone(),
                copyright: "Copyright (c) 2026 Ada".into(),
                ..FontNames::default()
            };
            let r = resolve(LicenseChoice::Auto, &n);
            assert_eq!(r.id, Some(entry_by_id(&o.id).unwrap().id), "{}", o.id);
            assert!(r.text.is_some());
            if let Some(c) = o.choice {
                assert_eq!(resolve(c, &FontNames { copyright: n.copyright.clone(), ..FontNames::default() }).id, r.id);
            }
        }
    }

    #[test]
    fn auto_with_unknown_text() {
        let short = FontNames { license: "Free for personal use".into(), ..FontNames::default() };
        assert_eq!(resolve(LicenseChoice::Auto, &short).text, None);
        let long = FontNames { license: "Use this font for good. ".repeat(12), ..FontNames::default() };
        let r = resolve(LicenseChoice::Auto, &long);
        assert_eq!(r.id, None);
        assert_eq!(r.text.as_deref(), Some(format!("{}\n", long.license.trim()).as_str()));
        // An explicit choice never writes names.license verbatim.
        assert_eq!(resolve(LicenseChoice::None, &long).text, None);
    }
}
