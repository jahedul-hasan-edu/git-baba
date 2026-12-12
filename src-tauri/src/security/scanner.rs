//! `SecurityScanner` (src/main/security/SecurityScanner.ts) on diffs as JSON (the `FileDiff`
//! shape the previews return). Heuristics only: flags what a person should look at.

use super::rules::{CONTENT_RULES, LOCK_OR_MIN, PATH_RULES};
use crate::js;
use once_cell::sync::Lazy;
use serde_json::{json, Value};

pub const DISCLAIMER: &str = "This is an automated, pattern-based review. It can miss malicious code and can flag harmless code. It does not guarantee that the incoming changes are safe — review them yourself before continuing.";

/// A compiled JS pattern; lookarounds need fancy-regex.
pub enum Pattern {
    Plain(regex::Regex),
    Fancy(fancy_regex::Regex),
}

impl Pattern {
    pub fn new((src, flags): (&str, &str)) -> Self {
        if ["(?=", "(?!", "(?<=", "(?<!"]
            .iter()
            .any(|l| src.contains(l))
        {
            let text = js::regex_source(src, flags).replace(r"(?-u:\b)", r"\b");
            Pattern::Fancy(
                fancy_regex::Regex::new(&text).unwrap_or_else(|e| panic!("pattern {src}: {e}")),
            )
        } else {
            Pattern::Plain(js::regex(src, flags))
        }
    }

    pub fn test(&self, s: &str) -> bool {
        match self {
            Pattern::Plain(r) => r.is_match(s),
            Pattern::Fancy(r) => r.is_match(s).unwrap_or(false),
        }
    }
}

/// A content rule's pattern, then its alsoRequires, onlyPaths and skipPaths.
type ContentPatterns = (Pattern, Option<Pattern>, Option<Pattern>, Option<Pattern>);

struct Compiled {
    path: Vec<Pattern>,
    content: Vec<ContentPatterns>,
    lock_or_min: Pattern,
    long_ok: Pattern,
    image: Pattern,
}

static C: Lazy<Compiled> = Lazy::new(|| Compiled {
    path: PATH_RULES.iter().map(|r| Pattern::new(r.pattern)).collect(),
    content: CONTENT_RULES
        .iter()
        .map(|r| {
            (
                Pattern::new(r.pattern),
                r.also_requires.map(Pattern::new),
                r.only_paths.map(Pattern::new),
                r.skip_paths.map(Pattern::new),
            )
        })
        .collect(),
    lock_or_min: Pattern::new(LOCK_OR_MIN),
    long_ok: Pattern::new((r"\.(svg|json|csv|tsv|snap|lock|txt|md|pem)$", "i")),
    image: Pattern::new((r"\.(png|jpe?g|gif|webp|bmp|ico|avif|tiff?)$", "i")),
});

fn severity_rank(s: &str) -> u8 {
    match s {
        "high" => 3,
        "medium" => 2,
        "low" => 1,
        _ => 0,
    }
}

const MAX_EXCERPT: usize = 160;
const LONG_LINE: usize = 1500;

/// A trimmed, shortened and redacted copy of a line (incoming code may hold real secrets).
fn excerpt(line: &str) -> String {
    let t = js::trim(line);
    let short = if t.encode_utf16().count() > MAX_EXCERPT {
        format!("{}…", js::slice_utf16(t, MAX_EXCERPT))
    } else {
        t.to_string()
    };
    crate::redact::redact_secrets(&short, &[])
}

/// One finding per file and rule; repeats only count.
#[derive(Default)]
struct Collector {
    list: Vec<Value>,
}

impl Collector {
    fn add(&mut self, f: Value) {
        if let Some(e) = self
            .list
            .iter_mut()
            .find(|e| e["file"] == f["file"] && e["ruleId"] == f["ruleId"])
        {
            e["occurrences"] = json!(e["occurrences"].as_u64().unwrap_or(1) + 1);
            return;
        }
        let mut f = f;
        f["occurrences"] = json!(1);
        self.list.push(f);
    }
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

/// Path-based checks: file type, location, permission changes.
pub fn scan_path(diff: &Value) -> Vec<Value> {
    let mut c = Collector::default();
    let deleted = s(diff, "status") == "deleted";
    let p = if deleted {
        s(diff, "oldPath")
    } else {
        s(diff, "newPath")
    };
    for (rule, pat) in PATH_RULES.iter().zip(&C.path) {
        if pat.test(p) {
            let reason = format!(
                "{}{}",
                rule.reason,
                if deleted { " (file deleted)" } else { "" }
            );
            c.add(json!({ "file": p, "ruleId": rule.id, "severity": rule.severity, "title": rule.title, "reason": reason }));
        }
    }
    let (old, new) = (s(diff, "oldPath"), s(diff, "newPath"));
    if s(diff, "status") == "renamed" && old != new {
        for (rule, pat) in PATH_RULES.iter().zip(&C.path) {
            if pat.test(old) && !pat.test(new) {
                c.add(json!({
                    "file": p,
                    "ruleId": format!("{}-renamed-away", rule.id),
                    "severity": "medium",
                    "title": format!("{} (renamed)", rule.title),
                    "reason": format!("Renamed from {old}."),
                }));
            }
        }
    }
    let new_mode = diff["newMode"].as_str();
    if new_mode == Some("100755") && diff["oldMode"].as_str() != Some("100755") {
        c.add(json!({ "file": p, "ruleId": "became-executable", "severity": "medium", "title": "File marked executable", "reason": "The file gained the executable permission bit." }));
    }
    if new_mode == Some("120000") {
        c.add(json!({ "file": p, "ruleId": "symlink", "severity": "medium", "title": "Symbolic link", "reason": "Symlinks can point outside the repository (e.g. to your home directory)." }));
    }
    if new_mode == Some("160000") {
        c.add(json!({ "file": p, "ruleId": "submodule", "severity": "medium", "title": "Submodule commit changed", "reason": "The pinned commit of a submodule changed; its contents are not shown here." }));
    }
    let executable = PATH_RULES
        .iter()
        .zip(&C.path)
        .any(|(r, pat)| r.id == "executable-binary" && pat.test(p));
    if diff["binary"] == json!(true) && !deleted && !executable {
        let image = C.image.test(p);
        c.add(json!({
            "file": p,
            "ruleId": "binary-file",
            "severity": if image { "info" } else { "medium" },
            "title": if image { "Binary image" } else { "Binary file" },
            "reason": if image { "Image content cannot be reviewed as text." } else { "Binary content cannot be reviewed as source code." },
        }));
    }
    c.list
}

/// Content checks on lines that would arrive in your working tree.
pub fn scan_lines(file: &str, lines: &[(String, Option<Value>)]) -> Vec<Value> {
    let mut c = Collector::default();
    let skip_long = C.lock_or_min.test(file) || C.long_ok.test(file);
    for (content, line) in lines {
        for (rule, (pat, also, only, skip)) in CONTENT_RULES.iter().zip(&C.content) {
            if only.as_ref().is_some_and(|o| !o.test(file))
                || skip.as_ref().is_some_and(|k| k.test(file))
            {
                continue;
            }
            if !pat.test(content) || also.as_ref().is_some_and(|a| !a.test(content)) {
                continue;
            }
            let mut f = json!({ "file": file, "ruleId": rule.id, "severity": rule.severity, "title": rule.title, "reason": rule.reason, "excerpt": excerpt(content) });
            if let Some(l) = line {
                f["line"] = l.clone();
            }
            c.add(f);
        }
        let len = content.encode_utf16().count();
        if !skip_long && len > LONG_LINE {
            let mut f = json!({
                "file": file,
                "ruleId": "very-long-line",
                "severity": "medium",
                "title": "Very long line (minified or obfuscated)",
                "reason": format!("A {len}-character line cannot be meaningfully reviewed."),
            });
            if let Some(l) = line {
                f["line"] = l.clone();
            }
            c.add(f);
        }
    }
    c.list
}

/// A whole file's content (e.g. a new untracked file).
pub fn scan_file(file: &str, content: &str) -> Vec<Value> {
    let mut out =
        scan_path(&json!({ "newPath": file, "oldPath": file, "status": "added", "binary": false }));
    let lines: Vec<(String, Option<Value>)> = content
        .split('\n')
        .enumerate()
        .map(|(i, l)| (l.to_string(), Some(json!(i + 1))))
        .collect();
    out.extend(scan_lines(file, &lines));
    out
}

/// A parsed diff: only added lines matter, since they are what arrives on your machine.
pub fn scan_diff(diff: &Value) -> Vec<Value> {
    let p = if s(diff, "status") == "deleted" {
        s(diff, "oldPath")
    } else {
        s(diff, "newPath")
    };
    let added: Vec<(String, Option<Value>)> = diff["hunks"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|h| h["lines"].as_array().into_iter().flatten())
        .filter(|l| l["type"] == "add")
        .map(|l| {
            (
                s(l, "content").to_string(),
                l.get("newLine").filter(|v| !v.is_null()).cloned(),
            )
        })
        .collect();
    let mut findings = scan_path(diff);
    findings.extend(scan_lines(p, &added));
    if diff["truncated"] == json!(true) {
        findings.push(json!({
            "file": p,
            "ruleId": "partially-scanned",
            "severity": "medium",
            "title": "File only partially scanned",
            "reason": "The change is too large to scan completely. Review it manually.",
            "occurrences": 1,
        }));
    }
    findings
}

pub fn generate_security_report(findings: &[Value], scanned_files: usize, partial: bool) -> Value {
    let mut sorted = findings.to_vec();
    sorted.sort_by(|a, b| {
        severity_rank(s(b, "severity"))
            .cmp(&severity_rank(s(a, "severity")))
            .then_with(|| js::locale_compare(s(a, "file"), s(b, "file")))
    });
    let max = sorted
        .iter()
        .map(|f| severity_rank(s(f, "severity")))
        .max()
        .unwrap_or(0);
    let status = if max == 3 {
        "REVIEW_REQUIRED"
    } else if max == 2 || partial {
        "REVIEW_RECOMMENDED"
    } else {
        "NO_ISSUES_DETECTED"
    };
    let mut flagged: Vec<&str> = Vec::new();
    for f in sorted
        .iter()
        .filter(|f| severity_rank(s(f, "severity")) >= 2)
    {
        if !flagged.contains(&s(f, "file")) {
            flagged.push(s(f, "file"));
        }
    }
    let headline = match status {
        "REVIEW_REQUIRED" => format!(
            "Potentially suspicious changes detected in {} file(s).",
            flagged.len()
        ),
        "REVIEW_RECOMMENDED" => format!(
            "Changes to sensitive files detected in {} file(s).",
            flagged.len()
        ),
        _ => "No suspicious patterns were detected by the automated checks.".to_string(),
    };
    json!({
        "status": status,
        "headline": headline,
        "findings": sorted,
        "flaggedFiles": flagged,
        "scannedFiles": scanned_files,
        "partial": partial,
        "disclaimer": DISCLAIMER,
    })
}

/// Recorded calls of the original class (cases/units/securityScanner.jsonl), replayed by the gate.
pub const FUNCTIONS: &[&str] = &[
    "scanPath",
    "scanLines",
    "scanFile",
    "scanDiff",
    "generateSecurityReport",
];

pub fn replay(name: &str, args: &[Value]) -> Result<Option<Value>, String> {
    let arg = |i: usize| args.get(i).cloned().unwrap_or(Value::Null);
    let text = |i: usize| -> Result<String, String> {
        arg(i)
            .as_str()
            .map(str::to_string)
            .ok_or(format!("{name}: argument {i}"))
    };
    Ok(Some(match name {
        "scanPath" => json!(scan_path(&arg(0))),
        "scanLines" => {
            let lines: Vec<(String, Option<Value>)> = arg(1)
                .as_array()
                .into_iter()
                .flatten()
                .map(|l| {
                    (
                        s(l, "content").to_string(),
                        l.get("line").filter(|v| !v.is_null()).cloned(),
                    )
                })
                .collect();
            json!(scan_lines(&text(0)?, &lines))
        }
        "scanFile" => json!(scan_file(&text(0)?, &text(1)?)),
        "scanDiff" => json!(scan_diff(&arg(0))),
        "generateSecurityReport" => {
            let findings: Vec<Value> = arg(0).as_array().cloned().unwrap_or_default();
            let scanned = arg(1).as_u64().unwrap_or(0) as usize;
            generate_security_report(&findings, scanned, arg(2) == json!(true))
        }
        _ => return Err(format!("{name}: not ported")),
    }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn lookahead_rules() {
        let ids = |line: &str| {
            super::scan_lines("a.js", &[(line.to_string(), None)])
                .iter()
                .map(|f| f["ruleId"].as_str().unwrap_or("").to_string())
                .collect::<Vec<_>>()
        };
        assert!(ids("x\u{200B}y").contains(&"zero-width".to_string()));
        assert!(!ids("xy\u{200B}").contains(&"zero-width".to_string()));
        assert!(ids("fetch('http://8.8.8.8/x')").contains(&"raw-ip-url".to_string()));
        assert!(!ids("fetch('http://127.0.0.1/x')").contains(&"raw-ip-url".to_string()));
    }
}
