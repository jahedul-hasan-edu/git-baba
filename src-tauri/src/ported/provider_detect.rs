//! `detectProvider` and `providerForHost` (src/shared/providers.ts): which hosting service a
//! remote URL belongs to, and its repository home page.

use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;

struct Raw {
    host: String,
    path: String,
}

fn split_remote(url: &str) -> Option<Raw> {
    static GRC: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r"(?i)^codecommit::([a-z0-9-]+)://(?:[^@/]+@)?([A-Za-z0-9._-]+)$").unwrap()
    });
    static SCHEME: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^[a-z][a-z0-9+.-]*://").unwrap());
    static DRIVE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[a-zA-Z]:[\\/]").unwrap());
    static SCP: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"^(?:[^@]+@)?([A-Za-z0-9.-]+):(.+)$").unwrap());
    let u = crate::js::trim(url);
    if let Some(m) = GRC.captures(u) {
        return Some(Raw {
            host: format!("git-codecommit.{}.amazonaws.com", m[1].to_lowercase()),
            path: format!("v1/repos/{}", &m[2]),
        });
    }
    if SCHEME.is_match(u) {
        let p = url::Url::parse(u).ok()?;
        if p.scheme().eq_ignore_ascii_case("file") {
            return None;
        }
        let path = percent_decode(p.path())?;
        return Some(Raw {
            host: p.host_str().unwrap_or("").to_lowercase(),
            path,
        });
    }
    if DRIVE.is_match(u) || u.starts_with('/') || u.starts_with("\\\\") || u.starts_with('.') {
        return None;
    }
    let m = SCP.captures(u)?;
    // `(?!\/\/)` in the original: the path may not start with //.
    if m[2].starts_with("//") {
        return None;
    }
    Some(Raw {
        host: m[1].to_lowercase(),
        path: m[2].to_string(),
    })
}

/// `decodeURIComponent`: None (the original throws, and `splitRemote` then returns null).
fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn clean(p: &str) -> String {
    static LEAD: Lazy<Regex> = Lazy::new(|| Regex::new(r"^/+").unwrap());
    static TRAIL: Lazy<Regex> = Lazy::new(|| Regex::new(r"/+$").unwrap());
    static GIT: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)\.git$").unwrap());
    let p = LEAD.replace(p, "");
    let p = TRAIL.replace(&p, "");
    GIT.replace(&p, "").into_owned()
}

pub fn provider_for_host(host: &str, known: &HashMap<String, String>) -> String {
    static GITLAB: Lazy<Regex> = Lazy::new(|| Regex::new(r"(^|\.)gitlab\.").unwrap());
    static CC: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"^git-codecommit(-fips)?\.[a-z0-9-]+\.amazonaws\.com$").unwrap());
    static GITEA: Lazy<Regex> = Lazy::new(|| Regex::new(r"(^|\.)(gitea|forgejo)\.").unwrap());
    let h = host.to_lowercase();
    if let Some(k) = known.get(&h) {
        return k.clone();
    }
    let id = if h == "github.com" || h == "ssh.github.com" {
        "github"
    } else if h == "gitlab.com" || h == "altssh.gitlab.com" || GITLAB.is_match(&h) {
        "gitlab"
    } else if h == "bitbucket.org" || h == "altssh.bitbucket.org" {
        "bitbucket"
    } else if h == "dev.azure.com"
        || h == "ssh.dev.azure.com"
        || h.ends_with(".visualstudio.com")
        || h == "vs-ssh.visualstudio.com"
    {
        "azure"
    } else if CC.is_match(&h) {
        "codecommit"
    } else if h == "codeberg.org" || GITEA.is_match(&h) {
        "gitea"
    } else {
        "git"
    };
    id.to_string()
}

/// `encodeURIComponent`.
pub fn encode_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn detect_provider(
    url: &str,
    resolved_host: Option<&str>,
    known: &HashMap<String, String>,
) -> Value {
    let Some(raw) = split_remote(url) else {
        return Value::Null;
    };
    let host = resolved_host.unwrap_or(&raw.host).to_lowercase();
    let id = provider_for_host(&host, known);
    let path = clean(&raw.path);
    static WEB: Lazy<Regex> = Lazy::new(|| Regex::new(r"^(ssh|altssh)\.").unwrap());
    let web_host = WEB.replace(&host, "").into_owned();
    match id.as_str() {
        "azure" => {
            let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
            let at = |i: isize| -> String {
                if i < 0 {
                    return String::new();
                }
                parts
                    .get(i as usize)
                    .map(|s| s.to_string())
                    .unwrap_or_default()
            };
            let (org, project, repo);
            if host == "ssh.dev.azure.com" || host == "vs-ssh.visualstudio.com" {
                let i: isize = if parts.first() == Some(&"v3") { 1 } else { 0 };
                org = at(i);
                project = at(i + 1);
                repo = at(i + 2);
            } else if host.ends_with(".visualstudio.com") {
                org = host.split('.').next().unwrap_or("").to_string();
                let g = parts
                    .iter()
                    .position(|p| *p == "_git")
                    .map_or(-1, |g| g as isize);
                project = at(g - 1);
                repo = at(g + 1);
            } else {
                let g = parts
                    .iter()
                    .position(|p| *p == "_git")
                    .map_or(-1, |g| g as isize);
                org = at(0);
                project = if g > 1 { at(g - 1) } else { at(1) };
                let r = at(g + 1);
                repo = if g + 1 >= 0 && (g + 1) < parts.len() as isize {
                    r
                } else {
                    at(2)
                };
            }
            if org.is_empty() || project.is_empty() || repo.is_empty() {
                return json!({ "id": id, "host": host, "path": path, "web": null });
            }
            let e = encode_component;
            json!({
                "id": id, "host": host, "path": format!("{org}/{project}/{repo}"), "org": org, "project": project,
                "web": format!("https://dev.azure.com/{}/{}/_git/{}", e(&org), e(&project), e(&repo)),
            })
        }
        "codecommit" => {
            static REGION: Lazy<Regex> = Lazy::new(|| {
                Regex::new(r"^git-codecommit(?:-fips)?\.([a-z0-9-]+)\.amazonaws\.com$").unwrap()
            });
            let region = REGION
                .captures(&host)
                .map(|m| m[1].to_string())
                .unwrap_or_default();
            let name = path.strip_prefix("v1/repos/").unwrap_or(&path).to_string();
            let web = if region.is_empty() {
                Value::Null
            } else {
                json!(format!(
                    "https://{region}.console.aws.amazon.com/codesuite/codecommit/repositories/{}/browse?region={region}",
                    encode_component(&name)
                ))
            };
            json!({ "id": id, "host": host, "path": name, "region": region, "web": web })
        }
        "git" => json!({ "id": id, "host": host, "path": path, "web": null }),
        _ => {
            let web = if path.is_empty() {
                Value::Null
            } else {
                json!(format!("https://{web_host}/{path}"))
            };
            json!({ "id": id, "host": web_host, "path": path, "web": web })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_common_hosts() {
        let k = HashMap::new();
        let g = detect_provider("git@github.com:o/r.git", None, &k);
        assert_eq!(g["web"], "https://github.com/o/r");
        let a = detect_provider("https://dev.azure.com/org/proj/_git/repo", None, &k);
        assert_eq!(a["path"], "org/proj/repo");
        assert_eq!(detect_provider("C:\\x", None, &k), Value::Null);
        let c = detect_provider("codecommit::us-east-1://myrepo", None, &k);
        assert_eq!(c["region"], "us-east-1");
    }
}
