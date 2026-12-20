//! Port of src/main/git/parsers.ts: parsers for git's machine-readable output.
//!
//! Behaviour is matched to the original, quirks included, and checked by replaying every call
//! the test suite made to the original (cases/units/parsers.jsonl, `npm run record:units`).
//! Fields the original leaves `undefined` are `Option`s skipped when absent; numbers that come
//! from JS `Number()` are f64 and serialize like `JSON.stringify` (NaN → null).

use crate::js::{self, serialize_js_number, JS_DOT, JS_SPACE_CLASS};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

fn re(pattern: &str) -> Regex {
    Regex::new(
        &pattern
            .replace("{DOT}", JS_DOT)
            .replace("{WS}", JS_SPACE_CLASS),
    )
    .expect("valid regex")
}

fn is_none_or_false(v: &Option<bool>) -> bool {
    !matches!(v, Some(true))
}

fn ser_opt_num<S: serde::Serializer>(v: &Option<f64>, s: S) -> Result<S::Ok, S::Error> {
    match v {
        Some(n) => serialize_js_number(n, s),
        None => s.serialize_none(),
    }
}

// ---------------------------------------------------------------------------
// git status --porcelain=v2 --branch -z
// ---------------------------------------------------------------------------

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orig_path: Option<String>,
    pub kind: &'static str,
    pub area: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conflict_code: Option<String>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RepoStatus {
    pub branch: Option<String>,
    pub detached: bool,
    pub head_oid: Option<String>,
    pub upstream: Option<String>,
    #[serde(skip_serializing_if = "is_none_or_false")]
    pub upstream_gone: Option<bool>,
    #[serde(serialize_with = "serialize_js_number")]
    pub ahead: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub behind: f64,
    pub staged: Vec<FileChange>,
    pub unstaged: Vec<FileChange>,
    pub untracked: Vec<FileChange>,
    pub conflicted: Vec<FileChange>,
}

fn kind_from_code(c: Option<char>) -> &'static str {
    match c {
        Some('A') => "added",
        Some('D') => "deleted",
        Some('R') => "renamed",
        Some('C') => "copied",
        Some('T') => "typechange",
        _ => "modified",
    }
}

/// Splits `count` space-separated fields off the front; the remainder (a path) may contain spaces.
fn split_fields(entry: &str, count: usize) -> Vec<String> {
    let mut fields = Vec::new();
    let mut rest = entry;
    for _ in 0..count {
        match rest.find(' ') {
            None => {
                fields.push(rest.to_string());
                rest = "";
                break;
            }
            Some(idx) => {
                fields.push(rest[..idx].to_string());
                rest = &rest[idx + 1..];
            }
        }
    }
    fields.push(rest.to_string());
    fields
}

static AB_RE: Lazy<Regex> = Lazy::new(|| re(r"^\+([0-9]+) -([0-9]+)$"));

pub fn parse_status_v2(output: &str) -> RepoStatus {
    let mut s = RepoStatus {
        branch: None,
        detached: false,
        head_oid: None,
        upstream: None,
        upstream_gone: None,
        ahead: 0.0,
        behind: 0.0,
        staged: vec![],
        unstaged: vec![],
        untracked: vec![],
        conflicted: vec![],
    };
    let mut saw_ab = false;
    let entries: Vec<&str> = output.split('\0').collect();
    let mut i = 0;
    while i < entries.len() {
        let entry = entries[i];
        if entry.is_empty() {
            i += 1;
            continue;
        }
        if let Some(rest) = entry.strip_prefix("# ") {
            let mut parts = rest.split(' ');
            let key = parts.next().unwrap_or("");
            let value = parts.collect::<Vec<_>>().join(" ");
            match key {
                "branch.oid" => s.head_oid = (value != "(initial)").then_some(value),
                "branch.head" => {
                    if value == "(detached)" {
                        s.detached = true;
                    } else {
                        s.branch = Some(value);
                    }
                }
                "branch.upstream" => s.upstream = Some(value),
                "branch.ab" => {
                    saw_ab = true;
                    if let Some(m) = AB_RE.captures(&value) {
                        s.ahead = js::number(&m[1]);
                        s.behind = js::number(&m[2]);
                    }
                }
                _ => {}
            }
            i += 1;
            continue;
        }
        let change = |path: Option<String>,
                      orig: Option<String>,
                      c: Option<char>,
                      area: &'static str| FileChange {
            path,
            orig_path: orig,
            kind: kind_from_code(c),
            area,
            conflict_code: None,
        };
        match entry.chars().next() {
            Some('1') => {
                let f = split_fields(entry, 8);
                let xy: Vec<char> = f[1].chars().collect();
                let p = f.get(8).cloned();
                if xy.first() != Some(&'.') {
                    s.staged
                        .push(change(p.clone(), None, xy.first().copied(), "staged"));
                }
                if xy.get(1) != Some(&'.') {
                    s.unstaged
                        .push(change(p, None, xy.get(1).copied(), "unstaged"));
                }
            }
            Some('2') => {
                let f = split_fields(entry, 9);
                let xy: Vec<char> = f[1].chars().collect();
                let p = f.get(9).cloned();
                i += 1;
                let orig = entries.get(i).map(|s| s.to_string());
                if xy.first() != Some(&'.') {
                    s.staged.push(change(
                        p.clone(),
                        orig.clone(),
                        xy.first().copied(),
                        "staged",
                    ));
                }
                if xy.get(1) != Some(&'.') {
                    s.unstaged
                        .push(change(p, orig, xy.get(1).copied(), "unstaged"));
                }
            }
            Some('u') => {
                let f = split_fields(entry, 10);
                s.conflicted.push(FileChange {
                    path: f.get(10).cloned(),
                    orig_path: None,
                    kind: "conflicted",
                    area: "conflicted",
                    conflict_code: Some(f[1].clone()),
                });
            }
            Some('?') => s.untracked.push(FileChange {
                path: Some(entry.chars().skip(2).collect()),
                orig_path: None,
                kind: "untracked",
                area: "untracked",
                conflict_code: None,
            }),
            _ => {}
        }
        i += 1;
    }
    if s.upstream.as_deref().is_some_and(|u| !u.is_empty()) && !saw_ab {
        s.upstream_gone = Some(true);
    }
    s
}

// ---------------------------------------------------------------------------
// Unified diff
// ---------------------------------------------------------------------------

/// Undo git's C-style quoting of unusual paths: "a/tab\there".
/// Works on UTF-16 code units like the original, so a lone surrogate becomes U+FFFD.
pub fn unquote_git_path(p: &str) -> String {
    if !(p.starts_with('"') && p.ends_with('"')) || p.encode_utf16().count() < 2 {
        // JS: a one-character '"' both starts and ends with '"'; slice(1, -1) is then "".
        if p == "\"" {
            return String::new();
        }
        return p.to_string();
    }
    let units: Vec<u16> = p.encode_utf16().collect();
    let inner = &units[1..units.len() - 1];
    let mut bytes: Vec<u8> = Vec::new();
    let push_unit = |bytes: &mut Vec<u8>, u: u16| {
        let s = char::from_u32(u as u32)
            .map(String::from)
            .unwrap_or_else(|| "\u{FFFD}".into());
        bytes.extend_from_slice(s.as_bytes());
    };
    let mut i = 0;
    while i < inner.len() {
        let ch = inner[i];
        if ch != b'\\' as u16 {
            push_unit(&mut bytes, ch);
            i += 1;
            continue;
        }
        i += 1;
        let Some(&next) = inner.get(i) else { break };
        if (b'0' as u16..=b'7' as u16).contains(&next) {
            let end = (i + 3).min(inner.len());
            let oct = String::from_utf16_lossy(&inner[i..end]);
            bytes.push(js::parse_int(&oct, 8) as u32 as u8);
            i += 2;
        } else {
            let mapped = match next {
                0x6E => Some(10), // n
                0x74 => Some(9),  // t
                0x72 => Some(13), // r
                0x22 => Some(34), // "
                0x5C => Some(92), // \
                0x61 => Some(7),  // a
                0x62 => Some(8),  // b
                0x66 => Some(12), // f
                0x76 => Some(11), // v
                _ => None,
            };
            bytes.push(mapped.unwrap_or(next as u8));
        }
        i += 1;
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn strip_prefix(p: &str) -> Option<String> {
    let unq = unquote_git_path(js::trim(p));
    if unq == "/dev/null" {
        return None;
    }
    Some(
        match unq.strip_prefix("a/").or_else(|| unq.strip_prefix("b/")) {
            Some(r) => r.to_string(),
            None => unq,
        },
    )
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub content: String,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "ser_opt_num"
    )]
    pub old_line: Option<f64>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "ser_opt_num"
    )]
    pub new_line: Option<f64>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DiffHunk {
    pub header: String,
    #[serde(serialize_with = "serialize_js_number")]
    pub old_start: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub old_lines: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub new_start: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub new_lines: f64,
    pub lines: Vec<DiffLine>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FileDiff {
    pub old_path: String,
    pub new_path: String,
    pub status: &'static str,
    pub binary: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_mode: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "ser_opt_num"
    )]
    pub similarity: Option<f64>,
    pub hunks: Vec<DiffHunk>,
    #[serde(serialize_with = "serialize_js_number")]
    pub additions: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub deletions: f64,
    #[serde(skip_serializing_if = "is_none_or_false")]
    pub truncated: Option<bool>,
}

static DIFF_GIT_RE: Lazy<Regex> =
    Lazy::new(|| re(r#"^diff --git (?:"?a/)({DOT}+?)"? (?:"?b/)({DOT}+?)"?$"#));
static HUNK_RE: Lazy<Regex> =
    Lazy::new(|| re(r"^@@ -([0-9]+)(?:,([0-9]+))? \+([0-9]+)(?:,([0-9]+))? @@({DOT}*)$"));

pub fn parse_unified_diff(text: &str, max_lines_per_file: Option<f64>) -> Vec<FileDiff> {
    let max_lines = max_lines_per_file.unwrap_or(20_000.0);
    let mut files: Vec<FileDiff> = Vec::new();
    let lines: Vec<&str> = text.split('\n').collect();
    let mut file: Option<(FileDiff, f64)> = None;
    let mut in_hunk = false;
    let (mut old_no, mut new_no, mut rem_old, mut rem_new) = (0f64, 0f64, 0f64, 0f64);

    let finish = |file: &mut Option<(FileDiff, f64)>, files: &mut Vec<FileDiff>| {
        if let Some((f, _)) = file.take() {
            files.push(f);
        }
    };

    for idx in 0..lines.len() {
        let mut line = lines[idx];
        if line.ends_with('\r')
            && !line.starts_with('+')
            && !line.starts_with('-')
            && !line.starts_with(' ')
        {
            line = &line[..line.len() - 1];
        }

        if line.starts_with("diff --git ") {
            finish(&mut file, &mut files);
            in_hunk = false;
            let (a, b) = match DIFF_GIT_RE.captures(line) {
                Some(m) => (m[1].to_string(), m[2].to_string()),
                None => (String::new(), String::new()),
            };
            file = Some((
                FileDiff {
                    old_path: a,
                    new_path: b,
                    status: "modified",
                    binary: false,
                    old_mode: None,
                    new_mode: None,
                    similarity: None,
                    hunks: vec![],
                    additions: 0.0,
                    deletions: 0.0,
                    truncated: None,
                },
                0.0,
            ));
            continue;
        }
        let Some((f, line_count)) = file.as_mut() else {
            continue;
        };

        let content_start = matches!(line.chars().next(), Some(' ' | '+' | '-' | '\\'));
        if !in_hunk || !content_start {
            if let Some(r) = line.strip_prefix("new file mode ") {
                f.status = "added";
                f.new_mode = Some(js::trim(r).to_string());
                continue;
            }
            if let Some(r) = line.strip_prefix("deleted file mode ") {
                f.status = "deleted";
                f.old_mode = Some(js::trim(r).to_string());
                continue;
            }
            if let Some(r) = line.strip_prefix("old mode ") {
                f.old_mode = Some(js::trim(r).to_string());
                continue;
            }
            if let Some(r) = line.strip_prefix("new mode ") {
                f.new_mode = Some(js::trim(r).to_string());
                continue;
            }
            if let Some(r) = line.strip_prefix("similarity index ") {
                f.similarity = Some(js::parse_int(r, 10));
                continue;
            }
            if let Some(r) = line.strip_prefix("rename from ") {
                f.status = "renamed";
                f.old_path = unquote_git_path(r);
                continue;
            }
            if let Some(r) = line.strip_prefix("rename to ") {
                f.status = "renamed";
                f.new_path = unquote_git_path(r);
                continue;
            }
            if let Some(r) = line.strip_prefix("copy from ") {
                f.status = "copied";
                f.old_path = unquote_git_path(r);
                continue;
            }
            if let Some(r) = line.strip_prefix("copy to ") {
                f.status = "copied";
                f.new_path = unquote_git_path(r);
                continue;
            }
            if line.starts_with("Binary files ") || line == "GIT binary patch" {
                f.binary = true;
                continue;
            }
            if let Some(r) = line.strip_prefix("--- ") {
                match strip_prefix(r) {
                    None => f.status = "added",
                    Some(p) => f.old_path = p,
                }
                continue;
            }
            if let Some(r) = line.strip_prefix("+++ ") {
                match strip_prefix(r) {
                    None => f.status = "deleted",
                    Some(p) => f.new_path = p,
                }
                continue;
            }
        }

        if let Some(hm) = HUNK_RE.captures(line) {
            let num = |i: usize, default: f64| {
                hm.get(i).map(|m| js::number(m.as_str())).unwrap_or(default)
            };
            let h = DiffHunk {
                header: line.to_string(),
                old_start: num(1, 0.0),
                old_lines: num(2, 1.0),
                new_start: num(3, 0.0),
                new_lines: num(4, 1.0),
                lines: vec![],
            };
            old_no = h.old_start;
            new_no = h.new_start;
            rem_old = h.old_lines;
            rem_new = h.new_lines;
            f.hunks.push(h);
            in_hunk = true;
            continue;
        }

        if in_hunk {
            let content = {
                let c: String = line.chars().skip(1).collect();
                c.strip_suffix('\r').map(str::to_string).unwrap_or(c)
            };
            let under_cap = |n: &mut f64| {
                let ok = *n < max_lines;
                *n += 1.0;
                ok
            };
            let h = f.hunks.last_mut().expect("in a hunk");
            if line.starts_with('+') {
                f.additions += 1.0;
                if under_cap(line_count) {
                    h.lines.push(DiffLine {
                        kind: "add",
                        content,
                        old_line: None,
                        new_line: Some(new_no),
                    });
                } else {
                    f.truncated = Some(true);
                }
                new_no += 1.0;
                rem_new -= 1.0;
            } else if line.starts_with('-') {
                f.deletions += 1.0;
                if under_cap(line_count) {
                    h.lines.push(DiffLine {
                        kind: "del",
                        content,
                        old_line: Some(old_no),
                        new_line: None,
                    });
                } else {
                    f.truncated = Some(true);
                }
                old_no += 1.0;
                rem_old -= 1.0;
            } else if line.starts_with(' ') {
                if under_cap(line_count) {
                    h.lines.push(DiffLine {
                        kind: "context",
                        content,
                        old_line: Some(old_no),
                        new_line: Some(new_no),
                    });
                } else {
                    f.truncated = Some(true);
                }
                old_no += 1.0;
                new_no += 1.0;
                rem_old -= 1.0;
                rem_new -= 1.0;
            } else if line.starts_with('\\') {
                h.lines.push(DiffLine {
                    kind: "meta",
                    content: line.to_string(),
                    old_line: None,
                    new_line: None,
                });
            }
            // Hunk fully consumed: following lines are headers again.
            if rem_old <= 0.0
                && rem_new <= 0.0
                && !lines.get(idx + 1).copied().unwrap_or("").starts_with('\\')
            {
                in_hunk = false;
            }
        }
    }
    finish(&mut file, &mut files);
    for f in &mut files {
        if f.status == "modified"
            && f.old_path != f.new_path
            && !f.old_path.is_empty()
            && !f.new_path.is_empty()
        {
            f.status = "renamed";
        }
    }
    files
}

/// Builds a diff for an untracked file (everything added) without invoking git.
pub fn synthesize_added_diff(path: &str, content: &str, binary: bool) -> FileDiff {
    let mut diff = FileDiff {
        old_path: path.to_string(),
        new_path: path.to_string(),
        status: "added",
        binary,
        old_mode: None,
        new_mode: None,
        similarity: None,
        hunks: vec![],
        additions: 0.0,
        deletions: 0.0,
        truncated: None,
    };
    if binary || content.is_empty() {
        return diff;
    }
    let mut lines: Vec<&str> = content.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    let n = lines.len() as f64;
    let hunk = DiffHunk {
        header: format!("@@ -0,0 +1,{} @@", lines.len()),
        old_start: 0.0,
        old_lines: 0.0,
        new_start: 1.0,
        new_lines: n,
        lines: lines
            .iter()
            .enumerate()
            .map(|(i, l)| DiffLine {
                kind: "add",
                content: l.strip_suffix('\r').unwrap_or(l).to_string(),
                old_line: None,
                new_line: Some(i as f64 + 1.0),
            })
            .collect(),
    };
    diff.hunks.push(hunk);
    diff.additions = n;
    diff
}

pub fn looks_binary(buf: &[u8]) -> bool {
    buf.iter().take(8000).any(|&b| b == 0)
}

// ---------------------------------------------------------------------------
// log / branches / stash
// ---------------------------------------------------------------------------

pub const LOG_FORMAT: &str = "%H%x1f%h%x1f%an%x1f%ae%x1f%aI%x1f%s%x1e";
/// hash, short hash, parents, author, email, date, subject, ref decorations
pub const GRAPH_FIELDS: &str = "%H%x1f%h%x1f%P%x1f%an%x1f%ae%x1f%aI%x1f%s%x1f%D";
pub const GRAPH_FORMAT: &str = "%H%x1f%h%x1f%P%x1f%an%x1f%ae%x1f%aI%x1f%s%x1f%D%x1e";
pub const BRANCH_FORMAT: &str = "%(refname)%1f%(HEAD)%1f%(objectname)%1f%(upstream:short)%1f%(upstream:track,nobracket)%1f%(contents:subject)%1f%(committerdate:iso-strict)%1e";

/// `output.split('\x1e').map(trimStart).filter(Boolean)`, each split on '\x1f'.
fn records(output: &str) -> impl Iterator<Item = Vec<String>> + '_ {
    output
        .split('\u{1e}')
        .map(js::trim_start)
        .filter(|r| !r.is_empty())
        .map(|r| r.split('\u{1f}').map(str::to_string).collect())
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GraphCommit {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_hash: Option<String>,
    pub parents: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    pub subject: String,
    pub refs: Vec<String>,
}

pub fn parse_graph_log(output: &str) -> Vec<GraphCommit> {
    records(output)
        .map(|f| {
            let g = |i: usize| f.get(i).cloned();
            GraphCommit {
                hash: g(0),
                short_hash: g(1),
                parents: g(2)
                    .unwrap_or_default()
                    .split(' ')
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect(),
                author: g(3),
                email: g(4),
                date: g(5),
                subject: g(6).unwrap_or_default(),
                refs: g(7)
                    .unwrap_or_default()
                    .split(',')
                    .map(|x| js::trim(x).to_string())
                    .filter(|x| !x.is_empty())
                    .collect(),
            }
        })
        .collect()
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CommitStatFile {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    pub status: &'static str,
    #[serde(serialize_with = "serialize_js_number")]
    pub additions: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub deletions: f64,
    pub binary: bool,
}

static NUMSTAT_RE: Lazy<Regex> = Lazy::new(|| re(r"^(-|[0-9]+)\t(-|[0-9]+)\t({DOT}*)$"));

/// Combines `diff --numstat -z` and `diff --name-status -z` output into per-file stats.
pub fn merge_numstat(numstat: &str, name_status: &str) -> Vec<CommitStatFile> {
    // Keys are Option: the original can key its Map by `undefined` on truncated input.
    let mut counts: HashMap<Option<String>, (f64, f64, bool)> = HashMap::new();
    let n: Vec<&str> = numstat.split('\0').collect();
    let mut i = 0;
    while i < n.len() {
        let rec = n[i];
        if !rec.is_empty() {
            if let Some(m) = NUMSTAT_RE.captures(rec) {
                let mut p = Some(m[3].to_string());
                if m[3].is_empty() {
                    // rename/copy: "add\tdel\t\0old\0new"
                    i += 2;
                    p = n.get(i).map(|s| s.to_string());
                }
                let num = |s: &str| if s == "-" { 0.0 } else { js::number(s) };
                counts.insert(p, (num(&m[1]), num(&m[2]), &m[1] == "-"));
            }
        }
        i += 1;
    }
    let parts: Vec<&str> = name_status.split('\0').filter(|x| !x.is_empty()).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < parts.len() {
        let code = parts[i];
        let c0 = code.chars().next();
        let status = match c0 {
            Some('A') => "added",
            Some('D') => "deleted",
            Some('M') => "modified",
            Some('R') => "renamed",
            Some('C') => "copied",
            Some('T') => "typechange",
            _ => "modified",
        };
        let mut old_path = None;
        if matches!(c0, Some('R' | 'C')) {
            i += 1;
            old_path = parts.get(i).map(|s| s.to_string());
        }
        i += 1;
        let p = parts.get(i).map(|s| s.to_string());
        let (additions, deletions, binary) = counts.get(&p).copied().unwrap_or((0.0, 0.0, false));
        out.push(CommitStatFile {
            path: p,
            old_path: old_path.filter(|s| !s.is_empty()),
            status,
            additions,
            deletions,
            binary,
        });
        i += 1;
    }
    out
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CommitInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    pub subject: String,
}

pub fn parse_log(output: &str) -> Vec<CommitInfo> {
    records(output)
        .map(|f| {
            let g = |i: usize| f.get(i).cloned();
            CommitInfo {
                hash: g(0),
                short_hash: g(1),
                author: g(2),
                email: g(3),
                date: g(4),
                subject: g(5).unwrap_or_default(),
            }
        })
        .collect()
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BranchInfo {
    pub name: String,
    pub current: bool,
    pub remote: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upstream: Option<String>,
    #[serde(skip_serializing_if = "is_none_or_false")]
    pub upstream_gone: Option<bool>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "ser_opt_num"
    )]
    pub ahead: Option<f64>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "ser_opt_num"
    )]
    pub behind: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oid: Option<String>,
    pub subject: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
}

static REF_PREFIX_RE: Lazy<Regex> = Lazy::new(|| re(r"^refs/(heads|remotes)/"));
static AHEAD_RE: Lazy<Regex> = Lazy::new(|| re(r"ahead ([0-9]+)"));
static BEHIND_RE: Lazy<Regex> = Lazy::new(|| re(r"behind ([0-9]+)"));

pub fn parse_branches(output: &str) -> Vec<BranchInfo> {
    let mut result = Vec::new();
    for rec in output.split('\u{1e}') {
        let r = js::trim_start(rec);
        if r.is_empty() {
            continue;
        }
        let f: Vec<&str> = r.split('\u{1f}').collect();
        let g = |i: usize| f.get(i).copied();
        let reference = f[0];
        if reference.ends_with("/HEAD") {
            continue;
        }
        let upstream = g(3).filter(|u| !u.is_empty());
        let track = g(4).unwrap_or("");
        result.push(BranchInfo {
            name: REF_PREFIX_RE.replace(reference, "").into_owned(),
            current: g(1) == Some("*"),
            remote: reference.starts_with("refs/remotes/"),
            upstream: upstream.map(str::to_string),
            upstream_gone: (upstream.is_some() && g(4) == Some("gone")).then_some(true),
            ahead: AHEAD_RE.captures(track).map(|m| js::number(&m[1])),
            behind: BEHIND_RE.captures(track).map(|m| js::number(&m[1])),
            oid: g(2).map(str::to_string),
            subject: g(5).unwrap_or("").to_string(),
            date: g(6).filter(|d| !d.is_empty()).map(str::to_string),
        });
    }
    result
}

static REFLOG_RE: Lazy<Regex> = Lazy::new(|| re(r"^branch: Created from ({DOT}+)$"));

/// "branch: Created from main" → "main" (None for HEAD or other reflog messages).
pub fn parse_reflog_origin(oldest_subject: &str) -> Option<String> {
    let m = REFLOG_RE.captures(js::trim(oldest_subject))?;
    if &m[1] == "HEAD" {
        return None;
    }
    Some(REF_PREFIX_RE.replace(&m[1], "").into_owned())
}

const PREFERRED_BASES: [&str; 4] = ["main", "master", "develop", "dev"];
static REMOTE_NAME_RE: Lazy<Regex> = Lazy::new(|| re(r"^[^/]+/"));

/// Nearest other branch in a branch's history (see the original for the rules).
/// `None` = the original returned `null`; `Some(None)` = it returned `undefined`.
pub fn infer_origin(
    branch: &str,
    decorations: &[String],
    locals: &HashSet<String>,
) -> Option<Option<String>> {
    let short = |n: &str| -> String {
        if locals.contains(n) {
            n.to_string()
        } else {
            REMOTE_NAME_RE.replace(n, "").into_owned()
        }
    };
    for line in decorations {
        let names: Vec<String> = line
            .split(", ")
            .map(|n| js::trim(n.strip_prefix("HEAD -> ").unwrap_or(n)).to_string())
            .filter(|n| {
                !n.is_empty()
                    && n != "HEAD"
                    && !n.ends_with("/HEAD")
                    && n != branch
                    && short(n) != short(branch)
            })
            .collect();
        if names.is_empty() {
            continue;
        }
        let pool: Vec<&String> = names
            .iter()
            .filter(|n| {
                locals.contains(*n) || !names.iter().any(|o| locals.contains(o) && *o == short(n))
            })
            .collect();
        let pick = pool
            .iter()
            .find(|n| PREFERRED_BASES.contains(&short(n).as_str()))
            .or(pool.first());
        return Some(pick.map(|s| s.to_string()));
    }
    None
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct StashEntry {
    pub index: usize,
    #[serde(rename = "ref")]
    pub reference: String,
    pub message: String,
}

pub fn parse_stash_list(output: &str) -> Vec<StashEntry> {
    output
        .split('\n')
        .filter(|l| !l.is_empty())
        .enumerate()
        .map(|(index, line)| {
            let mut parts = line.split('\u{1f}');
            let reference = parts.next().unwrap_or("").to_string();
            StashEntry {
                index,
                reference,
                message: parts.collect::<Vec<_>>().join(" "),
            }
        })
        .collect()
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct NameStatus {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub status: String,
}

static RENAME_CODE_RE: Lazy<Regex> = Lazy::new(|| re(r"^[RC][0-9]*$"));

pub fn parse_name_status(output: &str) -> Vec<NameStatus> {
    let parts: Vec<&str> = output.split('\0').filter(|p| !p.is_empty()).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < parts.len() {
        let code = parts[i];
        if RENAME_CODE_RE.is_match(code) {
            let from = parts.get(i + 1).copied();
            let to = parts.get(i + 2).copied();
            i += 2;
            let verb = if code.starts_with('R') {
                "renamed"
            } else {
                "copied"
            };
            out.push(NameStatus {
                path: to.map(str::to_string),
                status: format!("{verb} from {}", from.unwrap_or("undefined")),
            });
        } else {
            i += 1;
            let status = match code.chars().next() {
                Some('A') => "added",
                Some('M') => "modified",
                Some('D') => "deleted",
                Some('T') => "type changed",
                _ => code,
            };
            out.push(NameStatus {
                path: parts.get(i).map(|s| s.to_string()),
                status: status.to_string(),
            });
        }
        i += 1;
    }
    out
}

/// Number of distinct paths across the lists (a missing path counts once, like `undefined` in a Set).
pub fn count_changes(files: &[Vec<Option<String>>]) -> usize {
    files.iter().flatten().collect::<HashSet<_>>().len()
}

// ---------------------------------------------------------------------------
// Branch labels for history (git name-rev) and the code browser (git ls-tree)
// ---------------------------------------------------------------------------

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NameRev {
    pub tip: Option<String>,
    pub merge_rev: Option<String>,
}

static MERGE_REV_RE: Lazy<Regex> = Lazy::new(|| re(r"^({DOT}*)\^[2-9][0-9]*(?:~[0-9]+)?$"));

/// Splits a `git name-rev` name such as `main~3^2~1` into its branch tip and innermost merge.
pub fn parse_name_rev(name: &str) -> NameRev {
    let n = js::trim(name);
    if n.is_empty() || n == "undefined" {
        return NameRev {
            tip: None,
            merge_rev: None,
        };
    }
    let head = n.split(['~', '^']).next().unwrap_or("");
    let head = head.strip_prefix("remotes/").unwrap_or(head);
    let tip = head.strip_prefix("tags/").unwrap_or(head);
    NameRev {
        tip: (!tip.is_empty()).then(|| tip.to_string()),
        merge_rev: MERGE_REV_RE.captures(n).map(|m| m[1].to_string()),
    }
}

static MERGE_SUBJECT_RES: Lazy<Vec<Regex>> = Lazy::new(|| {
    vec![
        re(r"^Merge pull request #[0-9]+ from [^/{WS}]+/([^{WS}]+)"),
        re(r"^Merge branch '([^']+)'"),
        re(r"^Merge remote-tracking branch '(?:[^/']+/)?([^']+)'"),
        re(r#"^Merge branch "([^"]+)""#),
    ]
});

/// Branch name from a merge commit subject (git, GitHub and GitLab default messages).
pub fn branch_from_merge_subject(subject: &str) -> Option<String> {
    MERGE_SUBJECT_RES
        .iter()
        .find_map(|p| p.captures(subject).map(|m| m[1].to_string()))
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct CodeEntry {
    pub name: String,
    pub path: String,
    #[serde(rename = "type")]
    pub kind: &'static str,
    #[serde(serialize_with = "ser_opt_num")]
    pub size: Option<f64>,
    /// Working folder only: .gitignore excludes it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ignored: bool,
}

static TRAILING_SLASHES_RE: Lazy<Regex> = Lazy::new(|| re(r"/+$"));

/// `git ls-tree -z -l` output: `<mode> <type> <object> <size>\t<name>` records.
pub fn parse_ls_tree(output: &str, dir: &str) -> Vec<CodeEntry> {
    let prefix = if dir.is_empty() {
        String::new()
    } else {
        format!("{}/", TRAILING_SLASHES_RE.replace(dir, ""))
    };
    let mut entries: Vec<CodeEntry> = output
        .split('\0')
        .filter(|r| !r.is_empty())
        .map(|rec| {
            let (head, name) = match rec.find('\t') {
                Some(t) => (&rec[..t], &rec[t + 1..]),
                // slice(0, -1) drops the last character; slice(0) keeps the whole record.
                None => {
                    let cut = rec.char_indices().last().map(|(i, _)| i).unwrap_or(0);
                    (&rec[..cut], rec)
                }
            };
            let fields: Vec<&str> = js::trim(head)
                .split(js::is_js_space)
                .filter(|s| !s.is_empty())
                .collect();
            let fields = if fields.is_empty() { vec![""] } else { fields };
            let (mode, typ, size) = (fields[0], fields.get(1).copied(), fields.get(3).copied());
            let kind = match typ {
                Some("tree") => "dir",
                Some("commit") => "submodule",
                _ if mode == "120000" => "symlink",
                _ => "file",
            };
            CodeEntry {
                name: name.to_string(),
                path: format!("{prefix}{name}"),
                kind,
                size: size.filter(|s| !s.is_empty() && *s != "-").map(js::number),
                ignored: false,
            }
        })
        .collect();
    entries.sort_by(|a, b| {
        (b.kind == "dir")
            .cmp(&(a.kind == "dir"))
            .then_with(|| js::locale_compare_base(&a.name, &b.name))
    });
    entries
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct CodeSearchHit {
    pub path: String,
    #[serde(serialize_with = "ser_opt_num")]
    pub line: Option<f64>,
    pub text: String,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct GrepResult {
    pub hits: Vec<CodeSearchHit>,
    pub truncated: bool,
}

static OID_PREFIX_RE: Lazy<Regex> = Lazy::new(|| re(r"^[0-9a-f]{40,64}:"));

/// `git grep -n -z` output against a commit: `<oid>:<path>\0<line>\0<text>`.
pub fn parse_grep(output: &str, max: f64) -> GrepResult {
    let mut hits = Vec::new();
    for l in output.split('\n') {
        if l.is_empty() {
            continue;
        }
        let parts: Vec<&str> = l.split('\0').collect();
        if parts.len() < 3 {
            continue;
        }
        let line = js::number(parts[1]);
        hits.push(CodeSearchHit {
            path: OID_PREFIX_RE.replace(parts[0], "").into_owned(),
            line: (line != 0.0 && !line.is_nan()).then_some(line),
            text: js::slice_utf16(&parts[2..].join("\0"), 400),
        });
        if hits.len() as f64 >= max {
            return GrepResult {
                hits,
                truncated: true,
            };
        }
    }
    GrepResult {
        hits,
        truncated: false,
    }
}

// ---------------------------------------------------------------------------
// Replay: call a function by its TypeScript name with recorded JSON arguments
// ---------------------------------------------------------------------------

/// Every exported function of the original, by name. The gate requires cases for each.
pub const FUNCTIONS: &[&str] = &[
    "parseStatusV2",
    "unquoteGitPath",
    "parseUnifiedDiff",
    "synthesizeAddedDiff",
    "looksBinary",
    "parseGraphLog",
    "mergeNumstat",
    "parseLog",
    "parseBranches",
    "parseReflogOrigin",
    "inferOrigin",
    "parseStashList",
    "parseNameStatus",
    "countChanges",
    "parseNameRev",
    "branchFromMergeSubject",
    "parseLsTree",
    "parseGrep",
];

fn arg_str(args: &[Value], i: usize) -> Result<&str, String> {
    args.get(i)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("argument {i} is not a string"))
}

fn to_value<T: Serialize>(v: T) -> Value {
    serde_json::to_value(v).expect("serializable")
}

/// Runs `name` on recorded arguments (tags from tests/setup/unitRecorder.ts: `__set`, `__bytes`).
/// `Ok(None)` means the original returned `undefined`.
pub fn replay(name: &str, args: &[Value]) -> Result<Option<Value>, String> {
    use base64::Engine;
    Ok(Some(match name {
        "parseStatusV2" => to_value(parse_status_v2(arg_str(args, 0)?)),
        "unquoteGitPath" => json!(unquote_git_path(arg_str(args, 0)?)),
        "parseUnifiedDiff" => {
            let max = args
                .get(1)
                .and_then(|o| o.get("maxLinesPerFile"))
                .and_then(Value::as_f64);
            to_value(parse_unified_diff(arg_str(args, 0)?, max))
        }
        "synthesizeAddedDiff" => to_value(synthesize_added_diff(
            arg_str(args, 0)?,
            arg_str(args, 1)?,
            args.get(2).and_then(Value::as_bool).unwrap_or(false),
        )),
        "looksBinary" => {
            let b64 = args
                .first()
                .and_then(|v| v.get("__bytes"))
                .and_then(Value::as_str)
                .ok_or("argument 0 is not bytes")?;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(b64)
                .map_err(|e| e.to_string())?;
            json!(looks_binary(&bytes))
        }
        "parseGraphLog" => to_value(parse_graph_log(arg_str(args, 0)?)),
        "mergeNumstat" => to_value(merge_numstat(arg_str(args, 0)?, arg_str(args, 1)?)),
        "parseLog" => to_value(parse_log(arg_str(args, 0)?)),
        "parseBranches" => to_value(parse_branches(arg_str(args, 0)?)),
        "parseReflogOrigin" => json!(parse_reflog_origin(arg_str(args, 0)?)),
        "inferOrigin" => {
            let strings = |v: Option<&Value>| -> Vec<String> {
                v.and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            };
            let decorations = strings(args.get(1));
            let locals: HashSet<String> = strings(args.get(2).and_then(|v| v.get("__set")))
                .into_iter()
                .collect();
            match infer_origin(arg_str(args, 0)?, &decorations, &locals) {
                None => Value::Null,
                Some(None) => return Ok(None),
                Some(Some(b)) => json!(b),
            }
        }
        "parseStashList" => to_value(parse_stash_list(arg_str(args, 0)?)),
        "parseNameStatus" => to_value(parse_name_status(arg_str(args, 0)?)),
        "countChanges" => {
            let lists: Vec<Vec<Option<String>>> = args
                .first()
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|l| {
                    l.as_array()
                        .into_iter()
                        .flatten()
                        .map(|f| f.get("path").and_then(Value::as_str).map(str::to_string))
                        .collect()
                })
                .collect();
            json!(count_changes(&lists))
        }
        "parseNameRev" => to_value(parse_name_rev(arg_str(args, 0)?)),
        "branchFromMergeSubject" => json!(branch_from_merge_subject(arg_str(args, 0)?)),
        "parseLsTree" => to_value(parse_ls_tree(arg_str(args, 0)?, arg_str(args, 1)?)),
        "parseGrep" => to_value(parse_grep(
            arg_str(args, 0)?,
            args.get(1).and_then(Value::as_f64).unwrap_or(f64::NAN),
        )),
        other => return Err(format!("unknown function {other}")),
    }))
}
