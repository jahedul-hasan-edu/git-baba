//! Port of src/main/git/remoteUrl.ts (parseRemoteUrl) and src/main/git/sshConfig.ts
//! (SSH host aliases from ~/.ssh/config).

use crate::js::{self, JS_DOT, JS_SPACE_CLASS};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;
use std::sync::Mutex;
use std::time::SystemTime;

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ParsedRemote {
    pub protocol: &'static str,
    pub host: Option<String>,
    pub owner: Option<String>,
    pub repo: Option<String>,
    pub is_git_hub: bool,
    pub has_embedded_credentials: bool,
    pub http_prefix: Option<String>,
}

impl ParsedRemote {
    fn base() -> Self {
        ParsedRemote {
            protocol: "unknown",
            host: None,
            owner: None,
            repo: None,
            is_git_hub: false,
            has_embedded_credentials: false,
            http_prefix: None,
        }
    }
}

// ----------------------------------------------------------------- ~/.ssh/config

#[derive(Debug, Clone)]
struct HostBlock {
    patterns: Vec<String>,
    host_name: Option<String>,
}

fn parse_ssh_config(text: &str) -> Vec<HostBlock> {
    static KV: Lazy<Regex> = Lazy::new(|| {
        Regex::new(&format!(r"^([^{JS_SPACE_CLASS}=]+)[{JS_SPACE_CLASS}]*(?:=[{JS_SPACE_CLASS}]*|[{JS_SPACE_CLASS}]+)({JS_DOT}*)$")).unwrap()
    });
    static COMMENT: Lazy<Regex> = Lazy::new(|| Regex::new(&format!("#{JS_DOT}*$")).unwrap());
    let mut blocks: Vec<HostBlock> = Vec::new();
    let mut current: Option<usize> = None;
    for raw in text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)) {
        let line = COMMENT.replace(raw, "");
        let line = js::trim(&line);
        if line.is_empty() {
            continue;
        }
        let Some(m) = KV.captures(line) else { continue };
        let key = m[1].to_lowercase();
        let v = js::trim(&m[2]);
        let value = if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
            &v[1..v.len() - 1]
        } else {
            v
        };
        match key.as_str() {
            "host" => {
                blocks.push(HostBlock {
                    patterns: value
                        .split(js::is_js_space)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect(),
                    host_name: None,
                });
                current = Some(blocks.len() - 1);
            }
            "match" => current = None,
            "hostname" => {
                if let Some(i) = current {
                    if blocks[i].host_name.is_none() {
                        blocks[i].host_name = Some(value.to_string());
                    }
                }
            }
            _ => {}
        }
    }
    blocks
}

fn glob_match(pattern: &str, value: &str) -> bool {
    let mut re = String::from("(?i)^");
    for c in pattern.chars() {
        match c {
            '*' => re.push_str(&format!("{JS_DOT}*")),
            '?' => re.push_str(JS_DOT),
            c => re.push_str(&regex::escape(&c.to_string())),
        }
    }
    re.push('$');
    Regex::new(&re).map(|r| r.is_match(value)).unwrap_or(false)
}

fn block_matches(b: &HostBlock, host: &str) -> bool {
    let mut hit = false;
    for p in &b.patterns {
        if let Some(neg) = p.strip_prefix('!') {
            if glob_match(neg, host) {
                return false;
            }
        } else if glob_match(p, host) {
            hit = true;
        }
    }
    hit
}

fn resolve_from_blocks(blocks: &[HostBlock], host: &str) -> String {
    for b in blocks {
        if let Some(hn) = &b.host_name {
            if block_matches(b, host) {
                return hn.replace("%h", host).to_lowercase();
            }
        }
    }
    host.to_string()
}

/// The parsed config and the modification time it was read at.
type SshConfigCache = Option<(SystemTime, Vec<HostBlock>)>;

fn load_blocks() -> Vec<HostBlock> {
    static CACHE: Lazy<Mutex<SshConfigCache>> = Lazy::new(|| Mutex::new(None));
    let Some(home) = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }) else {
        return vec![];
    };
    let file = std::path::Path::new(&home).join(".ssh").join("config");
    let Ok(mtime) = std::fs::metadata(&file).and_then(|m| m.modified()) else {
        return vec![];
    };
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((t, blocks)) = cache.as_ref() {
        if *t == mtime {
            return blocks.clone();
        }
    }
    let Ok(text) = std::fs::read_to_string(&file) else {
        return vec![];
    };
    let blocks = parse_ssh_config(&text);
    *cache = Some((mtime, blocks.clone()));
    blocks
}

/// The real host name behind an SSH alias (unchanged when there is no alias).
pub fn resolve_ssh_host(host: &str) -> String {
    static GH_ALIAS: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"(?i)^github\.com[-_][a-z0-9._-]+$").unwrap());
    let real = resolve_from_blocks(&load_blocks(), host);
    if real != host {
        return real;
    }
    if GH_ALIAS.is_match(host) {
        return "github.com".into();
    }
    host.to_string()
}

// ----------------------------------------------------------------- parseRemoteUrl

fn split_owner_repo(p: &str) -> (Option<String>, Option<String>) {
    let p = p.trim_start_matches('/').trim_end_matches('/');
    let p = p.strip_suffix(".git").unwrap_or(p);
    let parts: Vec<&str> = p.split('/').collect();
    if parts.len() < 2 {
        return (None, None);
    }
    let nonempty = |s: &str| (!s.is_empty()).then(|| s.to_string());
    (
        nonempty(parts[parts.len() - 2]),
        nonempty(parts[parts.len() - 1]),
    )
}

/// `decodeURIComponent`; `None` where it would throw a URIError.
fn decode_uri_component(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// `None` where the original throws (a malformed %-escape in the path).
pub fn parse_remote_url(url: &str, github_hosts: &[&str]) -> Option<ParsedRemote> {
    static SCHEME: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[a-zA-Z][a-zA-Z0-9+.-]*://").unwrap());
    static WIN_DRIVE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[a-zA-Z]:[\\/]").unwrap());
    static SCP_LIKE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(&format!(
            r"^(?:([A-Za-z0-9._-]+)@)?([A-Za-z0-9.-]+):({JS_DOT}+)$"
        ))
        .unwrap()
    });
    let trimmed = js::trim(url);
    let base = ParsedRemote::base();
    let is_gh = |h: &str| github_hosts.contains(&h);

    if SCHEME.is_match(trimmed) {
        let Ok(u) = url::Url::parse(trimmed) else {
            return Some(base);
        };
        let scheme = u.scheme().to_lowercase();
        let host = u.host_str().unwrap_or("").to_lowercase();
        let (owner, repo) = split_owner_repo(&decode_uri_component(u.path())?);
        if scheme == "https" || scheme == "http" {
            let host_port = match u.port() {
                Some(p) => format!("{}:{p}", u.host_str().unwrap_or("")),
                None => u.host_str().unwrap_or("").to_string(),
            };
            return Some(ParsedRemote {
                protocol: if scheme == "https" { "https" } else { "http" },
                is_git_hub: is_gh(&host),
                host: Some(host),
                owner,
                repo,
                has_embedded_credentials: !u.username().is_empty()
                    || u.password().is_some_and(|p| !p.is_empty()),
                http_prefix: Some(format!("{scheme}://{host_port}/")),
            });
        }
        if scheme == "ssh" || scheme == "git+ssh" {
            let real = resolve_ssh_host(&host);
            return Some(ParsedRemote {
                protocol: "ssh",
                is_git_hub: is_gh(&real),
                host: Some(real),
                owner,
                repo,
                ..base
            });
        }
        if scheme == "file" {
            return Some(ParsedRemote {
                protocol: "local",
                ..base
            });
        }
        return Some(ParsedRemote {
            host: Some(host),
            ..base
        });
    }

    if WIN_DRIVE.is_match(trimmed)
        || trimmed.starts_with('/')
        || trimmed.starts_with("\\\\")
        || trimmed.starts_with("./")
        || trimmed.starts_with("../")
    {
        return Some(ParsedRemote {
            protocol: "local",
            ..base
        });
    }

    if let Some(m) = SCP_LIKE.captures(trimmed) {
        // The original's (?!\/\/) lookahead: the path may not start with "//".
        if !m[3].starts_with("//") {
            let host = resolve_ssh_host(&m[2].to_lowercase());
            let (owner, repo) = split_owner_repo(&m[3]);
            return Some(ParsedRemote {
                protocol: "ssh",
                is_git_hub: is_gh(&host),
                host: Some(host),
                owner,
                repo,
                ..base
            });
        }
    }
    Some(base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_remotes() {
        let gh = ["github.com"];
        let p = parse_remote_url("https://github.com/octo/repo.git", &gh).unwrap();
        assert_eq!(
            (
                p.protocol,
                p.owner.as_deref(),
                p.repo.as_deref(),
                p.is_git_hub
            ),
            ("https", Some("octo"), Some("repo"), true)
        );
        assert_eq!(p.http_prefix.as_deref(), Some("https://github.com/"));
        let p = parse_remote_url("https://u:p@example.com:8443/a/b", &gh).unwrap();
        assert!(p.has_embedded_credentials);
        assert_eq!(p.http_prefix.as_deref(), Some("https://example.com:8443/"));
        assert_eq!(parse_remote_url("C:\\repo", &gh).unwrap().protocol, "local");
        assert_eq!(
            parse_remote_url("git@example.org:team/x.git", &gh)
                .unwrap()
                .protocol,
            "ssh"
        );
    }

    #[test]
    fn ssh_config_aliases() {
        let blocks = parse_ssh_config(
            "Host work-gh\n  HostName GitHub.com\nHost *.corp !bad.corp\n  HostName %h.example\n",
        );
        assert_eq!(resolve_from_blocks(&blocks, "work-gh"), "github.com");
        assert_eq!(resolve_from_blocks(&blocks, "a.corp"), "a.corp.example");
        assert_eq!(resolve_from_blocks(&blocks, "bad.corp"), "bad.corp");
    }
}
