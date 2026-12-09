//! Small text helpers shared by the SVG, CSS, HTML and manifest generators.

use std::fmt::Write;

/// Escape for HTML text and double- or single-quoted attribute values.
pub fn html(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            '\0' => {}
            c => o.push(c),
        }
    }
    o
}

/// Is `c` allowed in an XML 1.0 document at all?
pub fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}')
}

/// Escape for a double-quoted XML attribute value. Characters XML 1.0 cannot represent are
/// dropped; whitespace controls become numeric references so they survive attribute normalisation.
pub fn xml_attr(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&apos;"),
            '\t' | '\n' | '\r' => {
                let _ = write!(o, "&#{};", c as u32);
            }
            c if is_xml_char(c) => o.push(c),
            _ => {}
        }
    }
    o
}

/// Escape for XML element text.
pub fn xml_text(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            c if is_xml_char(c) => o.push(c),
            _ => {}
        }
    }
    o
}

/// The inside of a double-quoted CSS string. Also safe inside an HTML `<style>` element
/// (`<` is escaped so `</style>` cannot terminate the block).
pub fn css_string(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '"' | '\\' => {
                o.push('\\');
                o.push(c);
            }
            '<' | '>' | '&' | '\0'..='\u{1F}' | '\u{7F}' => {
                let _ = write!(o, "\\{:X} ", c as u32);
            }
            c => o.push(c),
        }
    }
    o
}

/// Percent-encode a URL path segment (keeps RFC 3986 unreserved characters and `/`).
pub fn url_path(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            o.push(b as char);
        } else {
            let _ = write!(o, "%{b:02X}");
        }
    }
    o
}

/// Lowercase `[a-z0-9-]` slug usable as a CSS class name (never empty, never starts with a digit).
pub fn slug(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            o.push(c.to_ascii_lowercase());
        } else if !o.ends_with('-') && !o.is_empty() {
            o.push('-');
        }
    }
    let o = o.trim_end_matches('-').to_string();
    match o.chars().next() {
        None => "myfonty".into(),
        Some(c) if c.is_ascii_digit() => format!("font-{o}"),
        _ => o,
    }
}

/// Standard base64 with padding.
pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |a, (i, &b)| a | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                o.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                o.push('=');
            }
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_escapes_everything_dangerous() {
        assert_eq!(html("<b>\"x\" & 'y'</b>"), "&lt;b&gt;&quot;x&quot; &amp; &#39;y&#39;&lt;/b&gt;");
        assert_eq!(html("a\0b"), "ab");
    }

    #[test]
    fn xml_attr_escapes_and_filters() {
        assert_eq!(xml_attr("a&b<c>\"d'\t\n\r"), "a&amp;b&lt;c&gt;&quot;d&apos;&#9;&#10;&#13;");
        assert_eq!(xml_attr("x\u{1}y\u{FFFE}z"), "xyz");
        assert_eq!(xml_text("1 < 2 & 3"), "1 &lt; 2 &amp; 3");
    }

    #[test]
    fn css_string_cannot_break_out() {
        assert_eq!(css_string("a\"b\\c"), "a\\\"b\\\\c");
        assert_eq!(css_string("</style>"), "\\3C /style\\3E ");
        assert_eq!(css_string("line\nbreak"), "line\\A break");
    }

    #[test]
    fn urls_and_slugs() {
        assert_eq!(url_path("My Font+1.woff2"), "My%20Font%2B1.woff2");
        assert_eq!(url_path("sub/é.ttf"), "sub/%C3%A9.ttf");
        assert_eq!(slug("My Fönt  Pro!"), "my-f-nt-pro");
        assert_eq!(slug("123"), "font-123");
        assert_eq!(slug("***"), "myfonty");
    }

    #[test]
    fn base64_matches_rfc4648_vectors() {
        for (i, o) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(i.as_bytes()), o);
        }
    }
}
