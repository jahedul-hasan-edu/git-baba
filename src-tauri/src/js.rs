//! JavaScript string semantics the original relies on, reproduced exactly so ported code
//! returns byte-identical results: `\s` / `trim`, `Number()`, `parseInt`, UTF-16 `slice`,
//! `localeCompare(…, { sensitivity: 'base' })`, and JSON's handling of NaN.

use serde::Serializer;
use std::cmp::Ordering;

/// ECMAScript WhiteSpace + LineTerminator (what `\s` and `String.prototype.trim` use).
pub fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// The same set as a regex character class body, for patterns that use `\s` / `\S`.
pub const JS_SPACE_CLASS: &str = r"\t\n\x0B\x0C\r    -     　﻿";

/// What `.` matches in a JS regex without the `s` flag.
pub const JS_DOT: &str = r"[^\n\r  ]";

pub fn trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

pub fn trim_end(s: &str) -> &str {
    s.trim_end_matches(is_js_space)
}

pub fn trim_start(s: &str) -> &str {
    s.trim_start_matches(is_js_space)
}

/// `Number(s)` for strings.
pub fn number(s: &str) -> f64 {
    let t = trim(s);
    if t.is_empty() {
        return 0.0;
    }
    let radix = |p: &str, r: u32| -> f64 {
        if p.is_empty() {
            return f64::NAN;
        }
        p.chars()
            .try_fold(0f64, |acc, c| {
                c.to_digit(r).map(|d| acc * r as f64 + d as f64)
            })
            .unwrap_or(f64::NAN)
    };
    match t.get(..2) {
        Some("0x") | Some("0X") => return radix(&t[2..], 16),
        Some("0o") | Some("0O") => return radix(&t[2..], 8),
        Some("0b") | Some("0B") => return radix(&t[2..], 2),
        _ => {}
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    // StrDecimalLiteral: digits with an optional fraction and exponent; no "inf"/"nan" words.
    let body = t.strip_prefix(['+', '-']).unwrap_or(t);
    let ok = !body.is_empty()
        && body
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-'))
        && body
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit() || c == '.');
    if !ok {
        return f64::NAN;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// `parseInt(s, radix)`: leading whitespace, an optional sign, then the longest run of digits.
pub fn parse_int(s: &str, radix: u32) -> f64 {
    let t = trim_start(s);
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let mut v = 0f64;
    let mut any = false;
    for c in t.chars() {
        match c.to_digit(radix) {
            Some(d) => {
                v = v * radix as f64 + d as f64;
                any = true;
            }
            None => break,
        }
    }
    if !any {
        f64::NAN
    } else if neg {
        -v
    } else {
        v
    }
}

/// `s.slice(0, n)` where n counts UTF-16 code units. A split surrogate pair becomes U+FFFD.
pub fn slice_utf16(s: &str, n: usize) -> String {
    let mut used = 0;
    let mut out = String::new();
    for c in s.chars() {
        let w = c.len_utf16();
        if used + w > n {
            if used < n {
                out.push('\u{FFFD}');
            }
            break;
        }
        used += w;
        out.push(c);
    }
    out
}

/// `JSON.stringify` of a number: NaN and ±Infinity become null.
pub fn serialize_js_number<S: Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
    if !v.is_finite() {
        s.serialize_none()
    } else if v.fract() == 0.0 && v.abs() < 9_007_199_254_740_992.0 {
        s.serialize_i64(*v as i64)
    } else {
        s.serialize_f64(*v)
    }
}

/// Primary collation weight in ICU's root order (what `localeCompare` with
/// `sensitivity: 'base'` compares): spaces, punctuation and symbols, digits, then letters with
/// case and accents ignored, then everything else by code point.
fn collation_key(c: char) -> (u8, u32) {
    const PUNCT: &str = "\t\n\u{0B}\u{0C}\r _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
    if let Some(i) = PUNCT.find(c) {
        return (0, i as u32);
    }
    if c.is_ascii_digit() {
        return (1, c as u32);
    }
    let base = fold_accent(c.to_lowercase().next().unwrap_or(c));
    if base.is_ascii_lowercase() {
        return (2, base as u32);
    }
    (3, base as u32)
}

fn fold_accent(c: char) -> char {
    match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
        'ĥ' | 'ħ' => 'h',
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => 'i',
        'ĵ' => 'j',
        'ķ' => 'k',
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => 'l',
        'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
        'ŕ' | 'ŗ' | 'ř' => 'r',
        'ś' | 'ŝ' | 'ş' | 'š' => 's',
        'ţ' | 'ť' | 'ŧ' => 't',
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'ŵ' => 'w',
        'ý' | 'ÿ' | 'ŷ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    }
}

/// `a.localeCompare(b, undefined, { sensitivity: 'base' })`.
pub fn locale_compare_base(a: &str, b: &str) -> Ordering {
    let ka = a.chars().map(collation_key);
    let kb = b.chars().map(collation_key);
    ka.cmp(kb)
}

/// `new Date().toISOString()`: UTC, milliseconds, "Z".
pub fn iso_now() -> String {
    let d = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    iso_from_millis(d.as_millis() as i64)
}

pub fn iso_from_millis(ms: i64) -> String {
    let (days, rem) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
    // Civil date from days since 1970-01-01 (H. Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3_600_000,
        rem / 60_000 % 60,
        rem / 1000 % 60,
        rem % 1000
    )
}

/// `a.localeCompare(b)` (default sensitivity): base letters, then accents, then case, with
/// lowercase first as ICU orders them.
pub fn locale_compare(a: &str, b: &str) -> Ordering {
    locale_compare_base(a, b)
        .then_with(|| {
            let accents = |s: &str| {
                s.chars()
                    .map(|c| {
                        let l = c.to_lowercase().next().unwrap_or(c);
                        fold_accent(l) != l
                    })
                    .collect::<Vec<_>>()
            };
            accents(a).cmp(&accents(b))
        })
        .then_with(|| {
            let upper = |s: &str| s.chars().map(char::is_uppercase).collect::<Vec<_>>();
            upper(a).cmp(&upper(b))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_matches_js() {
        assert_eq!(number(""), 0.0);
        assert_eq!(number(" 12 "), 12.0);
        assert_eq!(number("0x10"), 16.0);
        assert!(number("12a").is_nan());
        assert!(number("inf").is_nan());
        assert_eq!(number("1e3"), 1000.0);
    }

    #[test]
    fn parse_int_matches_js() {
        assert_eq!(parse_int("90%", 10), 90.0);
        assert!(parse_int("x", 10).is_nan());
        assert_eq!(parse_int("1a", 8), 1.0);
    }

    #[test]
    fn utf16_slice() {
        assert_eq!(slice_utf16("ab😀c", 3), "ab\u{FFFD}");
        assert_eq!(slice_utf16("ab😀c", 4), "ab😀");
    }

    #[test]
    fn collation_order() {
        assert_eq!(locale_compare_base("a", "B"), Ordering::Less);
        assert_eq!(locale_compare_base("A", "a"), Ordering::Equal);
        assert_eq!(locale_compare_base("_x", "-x"), Ordering::Less);
        assert_eq!(locale_compare_base("10", "9"), Ordering::Less);
        assert_eq!(locale_compare_base("é", "e"), Ordering::Equal);
        assert_eq!(locale_compare("a", "A"), Ordering::Less);
        assert_eq!(iso_from_millis(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(
            iso_from_millis(1_709_251_199_999),
            "2024-02-29T23:59:59.999Z"
        );
        assert_eq!(locale_compare("e", "é"), Ordering::Less);
        assert_eq!(locale_compare("b", "A"), Ordering::Greater);
    }
}

/// A JS regex source as a Rust regex with JS's meaning for `.`, `\s`, `\S`, `\d`, `\D`, `\w`, `\W`
/// and `\b` (ASCII digits and words, JS whitespace), inside and outside character classes.
/// `flags`: any of "i" and "m" ("g" only changes how the caller iterates).
pub fn regex(src: &str, flags: &str) -> regex::Regex {
    let out = regex_source(src, flags);
    regex::Regex::new(&out).unwrap_or_else(|e| panic!("pattern {src}: {e}"))
}

/// The Rust pattern text for a JS regex source (see `regex`).
pub fn regex_source(src: &str, flags: &str) -> String {
    let mut out = String::new();
    if flags.contains('i') || flags.contains('m') {
        out.push_str("(?");
        if flags.contains('i') {
            out.push('i');
        }
        if flags.contains('m') {
            out.push('m');
        }
        out.push(')');
    }
    let mut chars = src.chars().peekable();
    let mut in_class = false;
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                let Some(n) = chars.next() else {
                    out.push('\\');
                    break;
                };
                let piece = match (n, in_class) {
                    ('s', false) => format!("[{JS_SPACE_CLASS}]"),
                    ('s', true) => JS_SPACE_CLASS.to_string(),
                    ('S', false) => format!("[^{JS_SPACE_CLASS}]"),
                    ('d', false) => "[0-9]".into(),
                    ('d', true) => "0-9".into(),
                    ('D', false) => "[^0-9]".into(),
                    ('w', false) => "[A-Za-z0-9_]".into(),
                    ('w', true) => "A-Za-z0-9_".into(),
                    ('W', false) => "[^A-Za-z0-9_]".into(),
                    ('b', false) => r"(?-u:\b)".into(),
                    ('u', _) => {
                        let hex: String = chars.by_ref().take(4).collect();
                        format!("\\x{{{hex}}}")
                    }
                    (n, _) => format!("\\{n}"),
                };
                out.push_str(&piece);
            }
            '[' if !in_class => {
                in_class = true;
                out.push('[');
                if chars.peek() == Some(&'^') {
                    out.push(chars.next().unwrap());
                }
                // A leading ']' is a literal in JS too.
            }
            ']' if in_class => {
                in_class = false;
                out.push(']');
            }
            '[' if in_class => out.push_str(r"\["),
            '.' if !in_class => out.push_str(JS_DOT),
            '-' if in_class => out.push('-'),
            '&' | '~' if in_class => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod regex_tests {
    #[test]
    fn js_classes() {
        let r = super::regex(r"for (refs\/heads\/[^\s.]+(?:\.[^\s.]+)*)", "");
        assert_eq!(
            &r.captures("for refs/heads/a.b. x").unwrap()[1],
            "refs/heads/a.b"
        );
        assert!(super::regex(r"\b[0-9a-f]{4}\b", "").is_match("x abcd y"));
        assert!(!super::regex(r"^\d$", "").is_match("٣"));
        assert!(super::regex(r"secret", "i").is_match("SECRET"));
        assert!(super::regex(r"[\u200B-\u200D]", "").is_match("a\u{200C}b"));
    }
}
