//! The one place text becomes a JSON string: the editor's module and the site's files write by hand.

/// `s` as a JSON string, quotes included. `<` is escaped too, so the text can sit in a page.
pub fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '<' => o.push_str("\\u003c"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

#[cfg(test)]
mod tests {
    #[test]
    fn quotes_slashes_and_controls_are_escaped() {
        assert_eq!(super::json_str("a\"b\\<\n"), r#""a\"b\\\u003c\u000a""#);
    }
}
