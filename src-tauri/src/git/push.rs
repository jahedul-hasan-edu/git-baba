//! Push from src/main/git/GitService.ts: the commits and files a push sends, the push itself,
//! and the local facts a rule rejection is explained with (pushRuleAnalysis.ts).

use super::history::{app, assert_oid, assert_revision, R};
use super::parsers::{parse_log, parse_name_status, CommitInfo, NameStatus, LOG_FORMAT};
use super::runner::{run_git_output, RunOpts};
use super::service::GitService;
use crate::js;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value};
use std::time::Duration;

pub const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
const NETWORK_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const SAFE_DIFF: [&str; 3] = ["--no-ext-diff", "--no-textconv", "--no-color"];

/// `isValidRemoteName`.
pub fn is_valid_remote_name(name: &str) -> bool {
    static RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$").unwrap());
    RE.is_match(name) && !name.ends_with(".lock")
}

fn invalid_remote() -> super::history::HistoryError {
    app("invalid-remote", "Invalid Remote", "Invalid remote name.")
}

/// `validateRemoteUrl`: Err(reason) for URLs git must not be handed.
pub fn validate_remote_url(url: &str) -> Result<(), String> {
    let u = js::trim(url);
    if u.is_empty() {
        return Err("Remote URL is required".into());
    }
    if u.encode_utf16().count() > 2048 {
        return Err("Remote URL is too long".into());
    }
    if u.starts_with('-') {
        return Err("Remote URL may not start with \"-\"".into());
    }
    if u.chars().any(|c| c <= '\u{1f}' || c == '\u{7f}') {
        return Err("Remote URL may not contain control characters".into());
    }
    static HELPER: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[a-zA-Z0-9+.-]+::").unwrap());
    if HELPER.is_match(u) {
        return Err("Remote helper URLs (such as ext::) are not allowed".into());
    }
    let Some(parsed) = super::remote_url::parse_remote_url(u, &["github.com"]) else {
        return Err("Remote URL is not valid".into());
    };
    if u.chars().any(js::is_js_space) && parsed.protocol != "local" {
        return Err("Remote URL may not contain spaces".into());
    }
    if parsed.protocol == "unknown" {
        return Err("Only https://, ssh://, git@host:path and local paths are supported".into());
    }
    if parsed.has_embedded_credentials {
        return Err("Remote URLs must not contain credentials. The app asks for authentication separately for each operation.".into());
    }
    Ok(())
}

pub struct CommitMeta {
    pub author_name: String,
    pub author_email: String,
    /// `--date=raw`: seconds and zone, as git takes it back in GIT_AUTHOR_DATE.
    pub author_date: String,
    pub subject: String,
    /// The full message, ending in exactly one newline.
    pub message: String,
    pub signed: bool,
}

impl GitService {
    /// `log({ range, limit })`.
    pub async fn log_range(&self, range: &str, limit: u32) -> R<Vec<CommitInfo>> {
        if !self.has_head().await {
            return Ok(vec![]);
        }
        static DOTS: Lazy<Regex> = Lazy::new(|| Regex::new(r"\.\.\.?").unwrap());
        assert_revision(&DOTS.replace(range, "_"))?;
        let format = format!("--format={LOG_FORMAT}");
        let n = format!("-n{limit}");
        Ok(parse_log(
            &self.out(&["log", &format, &n, range, "--"]).await?,
        ))
    }

    pub async fn name_status(&self, from: &str, to: &str) -> R<Vec<NameStatus>> {
        assert_revision(from)?;
        assert_revision(to)?;
        let range = format!("{from}..{to}");
        let mut args = vec!["diff"];
        args.extend(SAFE_DIFF);
        args.extend(["--name-status", "-M", "-z", &range, "--"]);
        Ok(parse_name_status(&self.out(&args).await?))
    }

    /// Commits reachable from `oid` that no remote-tracking branch of `remote` contains yet.
    pub async fn commits_not_on_remote(
        &self,
        oid: &str,
        remote: &str,
        limit: u32,
    ) -> R<Vec<CommitInfo>> {
        assert_oid(oid)?;
        if !is_valid_remote_name(remote) {
            return Err(invalid_remote());
        }
        let format = format!("--format={LOG_FORMAT}");
        let n = format!("-n{limit}");
        let remotes = format!("--remotes={remote}");
        Ok(parse_log(
            &self
                .out(&["log", &format, &n, oid, "--not", &remotes, "--"])
                .await?,
        ))
    }

    pub async fn parent_of(&self, oid: &str) -> R<Option<String>> {
        assert_oid(oid)?;
        let first = format!("{oid}^1");
        Ok(self
            .out(&["rev-parse", "--verify", "--quiet", &first])
            .await
            .ok()
            .map(|o| js::trim(&o).to_string())
            .filter(|s| !s.is_empty()))
    }

    /// Unpushed commits, oldest first, with their parents.
    pub async fn unpushed_commits(&self, oid: &str, remote: &str) -> R<Vec<(String, Vec<String>)>> {
        assert_oid(oid)?;
        if !is_valid_remote_name(remote) {
            return Err(invalid_remote());
        }
        let remotes = format!("--remotes={remote}");
        let out = self
            .out(&[
                "rev-list",
                "--reverse",
                "--topo-order",
                "--parents",
                oid,
                "--not",
                &remotes,
            ])
            .await?;
        Ok(out
            .split('\n')
            .map(js::trim)
            .filter(|l| !l.is_empty())
            .map(|l| {
                let mut it = l.split(' ').map(str::to_string);
                (it.next().unwrap_or_default(), it.collect())
            })
            .collect())
    }

    pub async fn commit_meta(&self, oid: &str) -> R<CommitMeta> {
        assert_oid(oid)?;
        let out = self
            .out(&[
                "log",
                "-1",
                "--format=%an%x00%ae%x00%ad%x00%s%x00%B",
                "--date=raw",
                oid,
                "--",
            ])
            .await?;
        let mut f = out.split('\0');
        let author_name = f.next().unwrap_or("").to_string();
        let author_email = f.next().unwrap_or("").to_string();
        let author_date = f.next().unwrap_or("").to_string();
        let subject = f.next().unwrap_or("").to_string();
        let rest = f.collect::<Vec<_>>().join("\0");
        let message = format!("{}\n", rest.trim_end_matches('\n'));
        let message = if rest.ends_with('\n') { message } else { rest };
        let raw = self.out(&["cat-file", "commit", oid]).await?;
        let header = raw.split("\n\n").next().unwrap_or("");
        static SIG: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?m)^gpgsig(-sha256)? ").unwrap());
        Ok(CommitMeta {
            author_name,
            author_email,
            author_date,
            subject,
            message,
            signed: SIG.is_match(header),
        })
    }

    /// Files changed between `base` (or everything, when None) and `head`, with blob sizes.
    pub async fn changed_paths_with_size(
        &self,
        base: Option<&str>,
        head: &str,
    ) -> R<Vec<(String, Option<f64>)>> {
        assert_oid(head)?;
        let changes: Vec<String> = match base {
            Some(b) => self
                .name_status(b, head)
                .await?
                .into_iter()
                .filter_map(|c| c.path)
                .collect(),
            None => self
                .out(&["ls-tree", "-r", "--name-only", head])
                .await?
                .split('\n')
                .filter(|p| !p.is_empty())
                .map(str::to_string)
                .collect(),
        };
        if changes.is_empty() {
            return Ok(vec![]);
        }
        let out = self.out(&["ls-tree", "-r", "-l", "-z", head]).await?;
        let mut sizes = std::collections::HashMap::new();
        for rec in out.split('\0').filter(|r| !r.is_empty()) {
            let mut it = rec.splitn(2, '\t');
            let (meta, file) = (it.next().unwrap_or(""), it.next().unwrap_or(""));
            let size = js::number(
                js::trim(meta)
                    .split(js::is_js_space)
                    .filter(|s| !s.is_empty())
                    .nth(3)
                    .unwrap_or(""),
            );
            if !size.is_nan() {
                sizes.insert(file.to_string(), size);
            }
        }
        Ok(changes
            .into_iter()
            .map(|p| (p.clone(), sizes.get(&p).copied()))
            .collect())
    }

    /// `push(remote, oid, remoteBranch, auth, { setUpstreamFor, transportUrl })`: what git said.
    #[allow(clippy::too_many_arguments)]
    pub async fn push(
        &self,
        remote: &str,
        oid: &str,
        remote_branch: &str,
        auth_env: Vec<(String, String)>,
        secrets: Vec<String>,
        set_upstream_for: Option<&str>,
        transport_url: Option<&str>,
    ) -> R<String> {
        use super::branches::is_valid_branch_name;
        if !is_valid_remote_name(remote) {
            return Err(invalid_remote());
        }
        if !is_valid_branch_name(remote_branch) {
            return Err(app(
                "invalid-branch",
                "Invalid Branch",
                "Invalid branch name.",
            ));
        }
        assert_oid(oid)?;
        if let Some(t) = transport_url {
            if let Err(reason) = validate_remote_url(t) {
                return Err(app("invalid-url", "Invalid Remote URL", reason));
            }
        }
        let refspec = format!("{oid}:refs/heads/{remote_branch}");
        let target = transport_url.unwrap_or(remote);
        let opts = RunOpts {
            env: auth_env,
            secrets,
            timeout: Some(NETWORK_TIMEOUT),
            run_hooks: self.runs_hooks(),
            ..Default::default()
        };
        let (stdout, stderr) = run_git_output(
            self.root(),
            &["push", "--porcelain", "--progress", "--", target, &refspec],
            opts,
        )
        .await?;
        // The remote-tracking ref without another round-trip (needed when pushing by URL).
        let tracking = format!("refs/remotes/{remote}/{remote_branch}");
        self.git(&["update-ref", &tracking, oid], RunOpts::default())
            .await?;
        if let Some(b) = set_upstream_for.filter(|b| is_valid_branch_name(b)) {
            let up = format!("--set-upstream-to={remote}/{remote_branch}");
            self.git(&["branch", &up, "--", b], RunOpts::default())
                .await?;
        }
        static PROGRESS: Lazy<Regex> = Lazy::new(|| {
            js::regex(
                r"^(?:remote: )?(?:[A-Za-z][A-Za-z ]+:\s+\d{1,3}% \(|(?:Enumerating|Counting|Compressing|Writing) objects|Delta compression|Total \d+ )",
                "",
            )
        });
        static LINES: Lazy<Regex> = Lazy::new(|| Regex::new(r"[\r\n]+").unwrap());
        let kept: Vec<&str> = LINES
            .split(&stderr)
            .filter(|l| !js::trim(l).is_empty() && !PROGRESS.is_match(js::trim(l)))
            .collect();
        Ok(js::trim(&format!("{stdout}\n{}", kept.join("\n"))).to_string())
    }
}

/// `analyzeReport`: fills in the files and commits a rule is about from local data.
#[allow(clippy::too_many_arguments)]
pub async fn analyze_report(
    git: &GitService,
    report: &Value,
    branch: &str,
    remote: &str,
    remote_branch: &str,
    head: &str,
    can_rewrite: bool,
) -> R<Value> {
    let commits = git.unpushed_commits(head, remote).await?;
    let base: Option<String> = match commits.first() {
        Some((_, parents)) => parents.first().cloned(),
        None => Some(head.to_string()),
    };
    let last = &commits[commits.len().saturating_sub(200)..];
    let mut metas = Vec::new();
    for (hash, parents) in last {
        metas.push((hash.clone(), parents.len(), git.commit_meta(hash).await?));
    }
    let changed = git.changed_paths_with_size(base.as_deref(), head).await?;
    let changed_set: std::collections::HashSet<&str> =
        changed.iter().map(|(p, _)| p.as_str()).collect();
    let file =
        |p: &str, size: Value| json!({ "path": p, "commit": null, "line": null, "sizeMb": size });
    let mut violations = Vec::new();
    for v in report["violations"].as_array().into_iter().flatten() {
        let mut out = v.clone();
        let id = v["id"].as_str().unwrap_or("");
        let message = v["githubMessage"].as_str().unwrap_or("");
        let empty = |x: &Value| x.as_array().map_or(true, |a| a.is_empty());
        if [
            "file-size",
            "file-extension",
            "file-path",
            "path-length",
            "secret",
        ]
        .contains(&id)
            && empty(&out["files"])
        {
            let files: Option<Vec<Value>> = match id {
                "file-size" => {
                    let limit = js::regex(r"([\d.]+)\s*MB", "i")
                        .captures(message)
                        .map_or(100.0, |c| js::number(&c[1]));
                    Some(
                        changed
                            .iter()
                            .filter(|(_, s)| s.is_some_and(|s| s > limit * 1024.0 * 1024.0))
                            .map(|(p, s)| {
                                let mb = (s.unwrap() / 1024.0 / 1024.0 * 10.0).round() / 10.0;
                                file(p, json_num(mb))
                            })
                            .collect(),
                    )
                }
                "file-extension" => {
                    let mut exts: Vec<String> = Vec::new();
                    for m in js::regex(r"\.[A-Za-z0-9]{1,10}\b", "").find_iter(message) {
                        if !exts.iter().any(|e| e == m.as_str()) {
                            exts.push(m.as_str().to_string());
                        }
                    }
                    let exts: Vec<String> = exts.iter().map(|e| e.to_lowercase()).collect();
                    Some(
                        changed
                            .iter()
                            .filter(|(p, _)| {
                                exts.iter().any(|e| p.to_lowercase().ends_with(e.as_str()))
                            })
                            .map(|(p, _)| file(p, Value::Null))
                            .collect(),
                    )
                }
                "path-length" => {
                    let max = js::regex(r"(\d{2,4})", "")
                        .captures(message)
                        .map_or(0.0, |c| js::number(&c[1]));
                    (max != 0.0).then(|| {
                        changed
                            .iter()
                            .filter(|(p, _)| p.encode_utf16().count() as f64 > max)
                            .map(|(p, _)| file(p, Value::Null))
                            .collect()
                    })
                }
                "file-path" => {
                    let patterns: Vec<Regex> = js::regex(r#"[`'"]([^`'"]+)[`'"]"#, "")
                        .captures_iter(message)
                        .map(|c| c[1].to_string())
                        .filter(|s| s.contains('/') || s.contains('*') || s.contains('.'))
                        .map(|g| glob_to_regex(&g))
                        .collect();
                    Some(
                        changed
                            .iter()
                            .filter(|(p, _)| patterns.iter().any(|r| r.is_match(p)))
                            .map(|(p, _)| file(p, Value::Null))
                            .collect(),
                    )
                }
                _ => None,
            };
            if let Some(f) = files {
                out["files"] = Value::Array(f);
            }
        }
        // Only files the unpushed commits changed can be removed from them.
        let kept: Vec<Value> = out["files"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|f| {
                f["path"].as_str().is_some_and(|p| changed_set.contains(p))
                    || !f["commit"].is_null()
            })
            .cloned()
            .collect();
        out["files"] = Value::Array(kept);
        if empty(&out["commits"]) {
            let pick: Option<Vec<&String>> = match id {
                "linear-history" => Some(metas.iter().filter(|m| m.1 > 1).map(|m| &m.0).collect()),
                "signatures" => Some(metas.iter().filter(|m| !m.2.signed).map(|m| &m.0).collect()),
                "commit-message" | "email-pattern" => Some(metas.iter().map(|m| &m.0).collect()),
                _ => None,
            };
            if let Some(c) = pick {
                out["commits"] = json!(c);
            }
        }
        violations.push(out);
    }
    let mut r = report.clone();
    r["violations"] = Value::Array(violations);
    r["branch"] = json!(branch);
    r["remote"] = json!(remote);
    r["remoteBranch"] = json!(remote_branch);
    r["canRewrite"] = json!(can_rewrite);
    r["commits"] = Value::Array(
        metas
            .iter()
            .map(|(hash, parents, m)| {
                json!({
                    "hash": hash,
                    "shortHash": js::slice_utf16(hash, 8),
                    "subject": m.subject,
                    "author": m.author_name,
                    "email": m.author_email,
                    "isMerge": *parents > 1,
                })
            })
            .collect(),
    );
    Ok(r)
}

fn json_num(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 9e15 {
        json!(v as i64)
    } else {
        json!(v)
    }
}

/// The analysis's glob: `**` any path, `*` within one folder, anchored at the start.
fn glob_to_regex(glob: &str) -> Regex {
    let mut out = String::from("^");
    let mut chars = glob.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' if chars.peek() == Some(&'*') => {
                chars.next();
                out.push_str(&format!("{}*", js::JS_DOT));
            }
            '*' => out.push_str("[^/]*"),
            '.' | '+' | '^' | '$' | '{' | '}' | '(' | ')' | '|' | '[' | ']' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    Regex::new(&out).unwrap_or_else(|_| Regex::new("$^").unwrap())
}
