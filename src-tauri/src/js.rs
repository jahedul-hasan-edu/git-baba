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
    }
}
