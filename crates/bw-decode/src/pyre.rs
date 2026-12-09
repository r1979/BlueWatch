//! The parts of Python `re` that 2.1's name rules depend on, for hand-written matchers
//! (ADR-029). Each rule in `classify` names the 2.1 pattern it implements.
//!
//! - `$` (no MULTILINE) matches at the end or just before a final `\n`. None of the ported
//!   patterns can consume a `\n` (`.` does not), so "match up to `$`" is "match all of
//!   [`before_end`]".
//! - IGNORECASE compares a text character with a pattern letter through Python's simple
//!   lower-case mapping plus its extra equivalences; for ASCII pattern letters that adds `İ`/`ı`
//!   for `i`, `K` (Kelvin) for `k` and `ſ` for `s` ([`ci_char`]).
//! - `\b` sits between a word and a non-word character, where a word character is `_` or one for
//!   which `str.isalnum()` is true ([`is_word`]); `\d` is any Unicode decimal digit.

use crate::py::is_decimal;
use crate::tables::ALNUM_RANGES;

/// The text a pattern ending in `$` must match in full.
pub(crate) fn before_end(s: &str) -> &str {
    s.strip_suffix('\n').unwrap_or(s)
}

/// `.` matches any character but `\n`.
pub(crate) fn dots(s: &str) -> bool {
    !s.contains('\n')
}

/// IGNORECASE equality of a text character with an ASCII pattern character.
pub(crate) fn ci_char(c: char, pattern: char) -> bool {
    let p = pattern.to_ascii_lowercase();
    c.to_ascii_lowercase() == p
        || match p {
            'i' => matches!(c, '\u{130}' | '\u{131}'),
            'k' => c == '\u{212A}',
            's' => c == '\u{17F}',
            _ => false,
        }
}

/// The rest of `s` after an IGNORECASE match of `prefix` at its start.
pub(crate) fn ci_strip_prefix<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let mut rest = s.chars();
    for p in prefix.chars() {
        if !ci_char(rest.next()?, p) {
            return None;
        }
    }
    Some(rest.as_str())
}

/// IGNORECASE equality of the whole of `s` with `literal`.
pub(crate) fn ci_eq(s: &str, literal: &str) -> bool {
    ci_strip_prefix(s, literal).is_some_and(str::is_empty)
}

/// Every suffix of `s`, longest first (the start positions `re.search` tries).
pub(crate) fn suffixes(s: &str) -> impl Iterator<Item = &str> {
    s.char_indices()
        .map(|(i, _)| s.get(i..).unwrap_or_default())
}

/// IGNORECASE search for `literal` anywhere in `s`.
pub(crate) fn ci_contains(s: &str, literal: &str) -> bool {
    suffixes(s).any(|rest| ci_strip_prefix(rest, literal).is_some())
}

/// A `\w` character: `_`, or one where Python `str.isalnum()` is true.
pub(crate) fn is_word(c: char) -> bool {
    let c = u32::from(c);
    c == u32::from('_')
        || ALNUM_RANGES
            .binary_search_by(|&(lo, hi)| {
                if hi < c {
                    core::cmp::Ordering::Less
                } else if lo > c {
                    core::cmp::Ordering::Greater
                } else {
                    core::cmp::Ordering::Equal
                }
            })
            .is_ok()
}

/// Splits off the longest run (at most `max` characters) of characters that satisfy `class` and
/// returns its length in characters and the rest. Greedy, as a Python quantifier.
pub(crate) fn take_while(s: &str, max: usize, class: impl Fn(char) -> bool) -> (usize, &str) {
    let mut n = 0_usize;
    let mut rest = s;
    let mut chars = s.chars();
    while n < max {
        match chars.next() {
            Some(c) if class(c) => {
                n = n.saturating_add(1);
                rest = chars.as_str();
            }
            _ => break,
        }
    }
    (n, rest)
}

/// `s` is exactly `count` characters of `class`.
pub(crate) fn all_of(s: &str, count: usize, class: impl Fn(char) -> bool) -> bool {
    let (n, rest) = take_while(s, count, class);
    n == count && rest.is_empty()
}

/// `[0-9a-f]`.
pub(crate) fn is_lower_hex(c: char) -> bool {
    matches!(c, '0'..='9' | 'a'..='f')
}

/// `[0-9A-Fa-f]`, which is also `[0-9a-f]` under IGNORECASE.
pub(crate) fn is_hex(c: char) -> bool {
    c.is_ascii_hexdigit()
}

/// `[0-9A-F]`.
pub(crate) fn is_upper_hex(c: char) -> bool {
    matches!(c, '0'..='9' | 'A'..='F')
}

/// `\d`.
pub(crate) fn is_digit(c: char) -> bool {
    is_decimal(c)
}

#[cfg(test)]
mod tests {
    use super::{before_end, ci_contains, ci_eq, ci_strip_prefix, is_word, take_while};

    // Expected values are Python 3.12 `re` results on the same strings.

    #[test]
    fn ignorecase_follows_python() {
        assert!(ci_eq("PIGV\u{130}S\u{131}ON", "pigvision"));
        assert!(ci_eq("\u{17F}parrow", "sparrow"));
        assert!(ci_eq("\u{212A}", "k"));
        assert!(!ci_eq("\u{FB02}ock", "flock"));
        assert!(!ci_eq("flock", "flocks"));
        assert_eq!(ci_strip_prefix("AXON body", "axon "), Some("body"));
        assert!(ci_contains("my FLOCK cam", "flock"));
    }

    #[test]
    fn word_characters_follow_str_isalnum() {
        for c in [
            'a', '_', '\u{E9}', '\u{663}', '\u{B2}', '\u{4E00}', '\u{2160}',
        ] {
            assert!(is_word(c), "{c:?}");
        }
        // Combining marks and circled letters are Alphabetic in Rust but not `isalnum` in Python.
        for c in [' ', '-', ',', '\u{301}', '\u{24B6}', '\u{345}'] {
            assert!(!is_word(c), "{c:?}");
        }
    }

    #[test]
    fn dollar_and_quantifiers() {
        assert_eq!(before_end("x\n"), "x");
        assert_eq!(before_end("x\n\n"), "x\n");
        assert_eq!(take_while("12ab", 1, |c| c.is_ascii_digit()), (1, "2ab"));
        assert_eq!(take_while("12ab", 9, |c| c.is_ascii_digit()), (2, "ab"));
    }
}
