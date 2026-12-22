//! Value scrubbing for log fields. Key-based redaction lives in `ghost_core::redact`; this catches
//! secrets that show up inside free-form strings.

use ghost_core::redact::REDACTED;

fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~' | '+' | '/' | '=')
}

/// Replaces the token after each marker with `[redacted]`.
fn scrub_after(s: &str, marker: &str, min_len: usize, case_insensitive: bool) -> String {
    let hay = if case_insensitive { s.to_ascii_lowercase() } else { s.to_owned() };
    let needle = if case_insensitive { marker.to_ascii_lowercase() } else { marker.to_owned() };
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while let Some(rel) = hay[i..].find(&needle) {
        let start = i + rel;
        let tok_start = start + needle.len();
        let tok_len: usize = s[tok_start..].chars().take_while(|c| is_token_char(*c)).map(char::len_utf8).sum();
        out.push_str(&s[i..tok_start]);
        if tok_len >= min_len {
            out.push_str(REDACTED);
            i = tok_start + tok_len;
        } else {
            i = tok_start;
        }
    }
    out.push_str(&s[i..]);
    out
}

/// Redacts everything after `Authorization: ` up to the end of the header value.
fn scrub_auth_header(s: &str) -> String {
    const MARKER: &str = "authorization: ";
    let lower = s.to_ascii_lowercase();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while let Some(rel) = lower[i..].find(MARKER) {
        let val_start = i + rel + MARKER.len();
        let val_len: usize = s[val_start..]
            .chars()
            .take_while(|c| !matches!(c, '\n' | '\r' | '"' | '\'' | ','))
            .map(char::len_utf8)
            .sum();
        out.push_str(&s[i..val_start]);
        if val_len > 0 {
            out.push_str(REDACTED);
        }
        i = val_start + val_len;
    }
    out.push_str(&s[i..]);
    out
}

/// Redacts `Authorization:` header values, bearer tokens and `sk-` style API keys inside a string.
#[must_use]
pub fn scrub_str(s: &str) -> String {
    let s = scrub_auth_header(s);
    let s = scrub_after(&s, "bearer ", 8, true);
    let s = scrub_after(&s, "basic ", 8, true);
    scrub_after(&s, "sk-", 16, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bearer_and_keys_are_scrubbed() {
        assert_eq!(scrub_str("calling with Bearer abcdef123456 now"), "calling with Bearer [redacted] now");
        assert_eq!(scrub_str("key=sk-abcdefghijklmnop1234 ok"), "key=sk-[redacted] ok");
        assert_eq!(scrub_str("Authorization: Basic dXNlcjpwYXNz"), "Authorization: [redacted]");
    }

    #[test]
    fn short_or_unrelated_text_is_left_alone() {
        for s in ["bearer of bad news", "sk-short", "task-run finished", "plain text", ""] {
            assert_eq!(scrub_str(s), s);
        }
    }

    #[test]
    fn multiple_secrets_in_one_string() {
        let out = scrub_str("a Bearer tok_1234567890 b Bearer tok_abcdefghij c");
        assert_eq!(out, "a Bearer [redacted] b Bearer [redacted] c");
    }
}
