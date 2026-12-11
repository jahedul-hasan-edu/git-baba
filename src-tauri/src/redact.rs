//! Port of src/main/util/redact.ts: removes secrets from text before it leaves the git layer.

use crate::js::JS_SPACE_CLASS;
use once_cell::sync::Lazy;
use regex::Regex;

static PATTERNS: Lazy<Vec<(Regex, &'static str)>> = Lazy::new(|| {
    let ws = JS_SPACE_CLASS;
    let b = r"(?-u:\b)"; // JS \b is ASCII-only
    vec![
        // PEM private keys (any type), including partial/truncated blocks.
        (
            Regex::new(r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?(-----END [A-Z0-9 ]*PRIVATE KEY-----|$)").unwrap(),
            "[REDACTED PRIVATE KEY]",
        ),
        (Regex::new(&format!(r"{b}(gh[pousr]_[A-Za-z0-9]{{20,}}){b}")).unwrap(), "[REDACTED TOKEN]"),
        (Regex::new(&format!(r"{b}github_pat_[A-Za-z0-9_]{{20,}}{b}")).unwrap(), "[REDACTED TOKEN]"),
        (Regex::new(&format!(r"{b}v1\.[0-9a-f]{{40}}{b}")).unwrap(), "[REDACTED TOKEN]"),
        (Regex::new(&format!(r"{b}eyJ[A-Za-z0-9_-]{{8,}}\.[A-Za-z0-9_-]{{8,}}\.[A-Za-z0-9_-]{{8,}}{b}")).unwrap(), "[REDACTED JWT]"),
        (
            Regex::new(&format!(r"(?i)(authorization[{ws}]*[:=][{ws}]*)(basic|bearer|token)[{ws}]+[^{ws}'\x22]+")).unwrap(),
            "${1}${2} [REDACTED]",
        ),
        (Regex::new(&format!(r"(?i)({b}[a-z][a-z0-9+.-]*://)[^{ws}/@:]+(:[^{ws}/@]*)?@")).unwrap(), "${1}[REDACTED]@"),
        (Regex::new(&format!(r"(GIT_CONFIG_VALUE_[0-9]+=)[^{ws}]+")).unwrap(), "${1}[REDACTED]"),
    ]
});

pub fn redact_secrets(text: &str, extra: &[&str]) -> String {
    if text.is_empty() {
        return String::new();
    }
    let mut out = text.to_string();
    for s in extra {
        if s.encode_utf16().count() >= 4 {
            out = out.replace(s, "[REDACTED]");
        }
    }
    for (re, rep) in PATTERNS.iter() {
        out = re.replace_all(&out, *rep).into_owned();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::redact_secrets;

    #[test]
    fn redacts_like_the_original() {
        assert_eq!(
            redact_secrets("https://user:pw@example.com/x", &[]),
            "https://[REDACTED]@example.com/x"
        );
        assert_eq!(
            redact_secrets("Authorization: Bearer abc.def", &[]),
            "Authorization: Bearer [REDACTED]"
        );
        assert_eq!(
            redact_secrets("t=ghp_abcdefghijklmnopqrstuvwx", &[]),
            "t=[REDACTED TOKEN]"
        );
        assert_eq!(redact_secrets("plain", &[]), "plain");
    }
}
