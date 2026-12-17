//! Port of the read side of src/main/git/GitService.ts, one method at a time.

use super::parsers::{self, BranchInfo, CommitInfo, RepoStatus, StashEntry};
use super::remote_url::parse_remote_url;
use super::runner::{run_git, GitError, RunOpts};
use crate::js;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use tokio::sync::OnceCell;

pub struct GitService {
    root: PathBuf,
    run_hooks: bool,
    git_dir: OnceCell<PathBuf>,
    /// GIT_AUTHOR_* / GIT_COMMITTER_* for runs that create commits, when git has no identity of its own.
    identity_env: Vec<(String, String)>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    #[serde(flatten)]
    pub status: RepoStatus,
    pub operation: Option<&'static str>,
    pub last_fetch_at: Option<String>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct GitIdentity {
    pub name: Option<String>,
    pub email: Option<String>,
    pub signing_key: Option<String>,
    pub gpg_format: Option<String>,
    pub commit_gpg_sign: bool,
}

impl GitService {
    pub fn new(root: impl Into<PathBuf>, run_hooks: bool) -> Self {
        GitService {
            root: root.into(),
            run_hooks,
            git_dir: OnceCell::new(),
            identity_env: vec![],
        }
    }

    /// Commits made by this service (merge, squash, rebase) use this name and email. Nothing is
    /// written to the git config; a run that sets these itself keeps its own.
    pub fn with_identity(mut self, name: &str, email: &str) -> Self {
        self.identity_env = ["AUTHOR", "COMMITTER"]
            .iter()
            .flat_map(|w| {
                [
                    (format!("GIT_{w}_NAME"), name.to_string()),
                    (format!("GIT_{w}_EMAIL"), email.to_string()),
                ]
            })
            .collect();
        self
    }

    fn add_identity(&self, opts: &mut RunOpts) {
        for (k, v) in &self.identity_env {
            if !opts.env.iter().any(|(e, _)| e == k) {
                opts.env.push((k.clone(), v.clone()));
            }
        }
    }

    pub(crate) async fn git_full(
        &self,
        args: &[&str],
        mut opts: RunOpts,
    ) -> Result<(String, i32), GitError> {
        opts.run_hooks = self.run_hooks;
        self.add_identity(&mut opts);
        super::runner::run_git_full(&self.root, args, opts).await
    }

    pub(crate) fn runs_hooks(&self) -> bool {
        self.run_hooks
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) async fn git(&self, args: &[&str], mut opts: RunOpts) -> Result<String, GitError> {
        opts.run_hooks = self.run_hooks;
        self.add_identity(&mut opts);
        run_git(&self.root, args, opts).await
    }

    pub(crate) async fn out(&self, args: &[&str]) -> Result<String, GitError> {
        self.git(args, RunOpts::default()).await
    }

    pub async fn status(&self) -> Result<Status, GitError> {
        let opts = RunOpts {
            env: vec![("GIT_OPTIONAL_LOCKS".into(), "0".into())],
            ..Default::default()
        };
        let out = self
            .git(
                &[
                    "status",
                    "--porcelain=v2",
                    "--branch",
                    "-z",
                    "--untracked-files=all",
                ],
                opts,
            )
            .await?;
        let (operation, last_fetch_at) =
            tokio::join!(self.operation_in_progress(), self.last_fetch_at());
        Ok(Status {
            status: parsers::parse_status_v2(&out),
            operation: operation?,
            last_fetch_at,
        })
    }

    /// When this repository last fetched (FETCH_HEAD's mtime, as JS `toISOString`); None if never.
    pub async fn last_fetch_at(&self) -> Option<String> {
        let dir = self.git_dir().await.ok()?;
        let modified = tokio::fs::metadata(dir.join("FETCH_HEAD"))
            .await
            .ok()?
            .modified()
            .ok()?;
        Some(iso_millis(modified))
    }

    pub async fn operation_in_progress(&self) -> Result<Option<&'static str>, GitError> {
        let dir = self.git_dir().await?;
        let exists = |p: &str| dir.join(p).exists();
        Ok(if exists("rebase-merge") || exists("rebase-apply") {
            Some("rebase")
        } else if exists("MERGE_HEAD") {
            Some("merge")
        } else if exists("CHERRY_PICK_HEAD") {
            Some("cherry-pick")
        } else if exists("REVERT_HEAD") {
            Some("revert")
        } else {
            None
        })
    }

    pub async fn git_dir(&self) -> Result<&Path, GitError> {
        self.git_dir
            .get_or_try_init(|| async {
                let out = self.out(&["rev-parse", "--absolute-git-dir"]).await?;
                Ok(PathBuf::from(out.trim()))
            })
            .await
            .map(PathBuf::as_path)
    }

    pub async fn has_head(&self) -> bool {
        self.out(&["rev-parse", "--verify", "--quiet", "HEAD"])
            .await
            .is_ok()
    }

    pub async fn get_config(&self, key: &str) -> Option<String> {
        let out = self.out(&["config", "--get", key]).await.ok()?;
        let v = crate::js::trim(&out);
        (!v.is_empty()).then(|| v.to_string())
    }

    pub async fn identity(&self) -> GitIdentity {
        let (name, email, signing_key, gpg_format, sign) = tokio::join!(
            self.get_config("user.name"),
            self.get_config("user.email"),
            self.get_config("user.signingkey"),
            self.get_config("gpg.format"),
            self.get_config("commit.gpgsign"),
        );
        GitIdentity {
            name,
            email,
            signing_key,
            gpg_format,
            commit_gpg_sign: sign.as_deref() == Some("true"),
        }
    }

    pub async fn branches(&self) -> Result<Vec<BranchInfo>, GitError> {
        if !self.has_head().await {
            let status = self.status().await?;
            return Ok(match status.status.branch {
                Some(b) if !b.is_empty() => vec![BranchInfo {
                    name: b,
                    current: true,
                    remote: false,
                    upstream: None,
                    upstream_gone: None,
                    ahead: None,
                    behind: None,
                    oid: Some(String::new()),
                    subject: "(no commits yet)".into(),
                    date: None,
                }],
                _ => vec![],
            });
        }
        let format = format!("--format={}", parsers::BRANCH_FORMAT);
        let out = self
            .out(&[
                "for-each-ref",
                "--sort=-committerdate",
                &format,
                "refs/heads",
                "refs/remotes",
            ])
            .await?;
        Ok(parsers::parse_branches(&out))
    }

    pub async fn log(&self, limit: u32) -> Result<Vec<CommitInfo>, GitError> {
        if !self.has_head().await {
            return Ok(vec![]);
        }
        let format = format!("--format={}", parsers::LOG_FORMAT);
        let n = format!("-n{limit}");
        Ok(parsers::parse_log(
            &self.out(&["log", &format, &n, "--"]).await?,
        ))
    }

    pub async fn stash_list(&self) -> Result<Vec<StashEntry>, GitError> {
        if !self.has_head().await {
            return Ok(vec![]);
        }
        Ok(parsers::parse_stash_list(
            &self.out(&["stash", "list", "--format=%gd%x1f%s"]).await?,
        ))
    }

    pub async fn remotes(&self) -> Result<Vec<RemoteInfo>, GitError> {
        static LINE: Lazy<Regex> = Lazy::new(|| {
            Regex::new(&format!(
                r"^([^{WS}]+)\t({DOT}+) \((fetch|push)\)$",
                WS = js::JS_SPACE_CLASS,
                DOT = js::JS_DOT
            ))
            .unwrap()
        });
        let out = self.out(&["remote", "-v"]).await?;
        let mut list: Vec<RemoteInfo> = Vec::new();
        for line in out.split('\n') {
            let Some(m) = LINE.captures(js::trim(line)) else {
                continue;
            };
            let (name, url, kind) = (&m[1], &m[2], &m[3]);
            let parsed = parse_remote_url(url, &["github.com"])
                .ok_or_else(|| GitError::unexpected("URI malformed"))?;
            let i = match list.iter().position(|r| r.name == name) {
                Some(i) => i,
                None => {
                    list.push(RemoteInfo {
                        name: name.to_string(),
                        fetch_url: url.to_string(),
                        push_url: url.to_string(),
                        protocol: parsed.protocol,
                        is_git_hub: parsed.is_git_hub,
                        has_embedded_credentials: parsed.has_embedded_credentials,
                    });
                    list.len() - 1
                }
            };
            let e = &mut list[i];
            if kind == "fetch" {
                e.fetch_url = url.to_string();
            } else {
                e.push_url = url.to_string();
            }
            e.has_embedded_credentials =
                e.has_embedded_credentials || parsed.has_embedded_credentials;
        }
        Ok(list)
    }

    /// Where each branch was started from: Git's reflog note where it exists, else the nearest
    /// other branch in its history.
    pub async fn branch_origins(&self) -> Result<BTreeMap<String, BranchOrigin>, GitError> {
        let all = self.branches().await?;
        if !self.has_head().await {
            return Ok(BTreeMap::new());
        }
        let locals: HashSet<String> = all
            .iter()
            .filter(|b| !b.remote)
            .map(|b| b.name.clone())
            .collect();
        let mut result = BTreeMap::new();
        for b in all.iter().filter(|b| !b.name.ends_with("/HEAD")) {
            let r = format!(
                "{}/{}",
                if b.remote {
                    "refs/remotes"
                } else {
                    "refs/heads"
                },
                b.name
            );
            if !b.remote {
                let Ok(out) = self
                    .out(&["reflog", "show", "--format=%gs", &r, "--"])
                    .await
                else {
                    continue;
                };
                let lines: Vec<&str> = out.split('\n').filter(|l| !l.is_empty()).collect();
                if let Some(from) = lines.last().and_then(|l| parsers::parse_reflog_origin(l)) {
                    if from != b.name {
                        result.insert(
                            b.name.clone(),
                            BranchOrigin {
                                from,
                                source: "reflog",
                            },
                        );
                        continue;
                    }
                }
            }
            let opts = RunOpts {
                max_buffer: Some(16 * 1024 * 1024),
                ..Default::default()
            };
            let args = [
                "log",
                "--first-parent",
                "--simplify-by-decoration",
                "--decorate-refs=refs/heads",
                "--decorate-refs=refs/remotes",
                "--format=%D",
                &r,
                "--",
            ];
            let Ok(out) = self.git(&args, opts).await else {
                continue;
            };
            let decorations: Vec<String> = out
                .split('\n')
                .filter(|l| !js::trim(l).is_empty())
                .map(str::to_string)
                .collect();
            if let Some(Some(from)) = parsers::infer_origin(&b.name, &decorations, &locals) {
                if !from.is_empty() {
                    result.insert(
                        b.name.clone(),
                        BranchOrigin {
                            from,
                            source: "inferred",
                        },
                    );
                }
            }
        }
        Ok(result)
    }

    pub async fn graph_refs(&self) -> Result<GraphRefs, GitError> {
        if !self.has_head().await {
            return Ok(GraphRefs {
                current: self.status().await?.status.branch,
                branches: vec![],
                remotes: vec![],
                tags: vec![],
            });
        }
        let out = self
            .out(&[
                "for-each-ref",
                "--sort=-committerdate",
                "--format=%(refname)",
                "refs/heads",
                "refs/remotes",
                "refs/tags",
            ])
            .await?;
        let refs: Vec<&str> = out.split('\n').filter(|r| !r.is_empty()).collect();
        let current = self.status().await?.status.branch;
        let pick = |prefix: &str, skip_head: bool| -> Vec<String> {
            refs.iter()
                .filter(|r| r.starts_with(prefix) && !(skip_head && r.ends_with("/HEAD")))
                .map(|r| r[prefix.len()..].to_string())
                .collect()
        };
        Ok(GraphRefs {
            current,
            branches: pick("refs/heads/", false),
            remotes: pick("refs/remotes/", true),
            tags: pick("refs/tags/", false),
        })
    }

    /// Where HEAD and every branch, remote branch and tag point.
    pub async fn ref_tips(&self) -> Result<String, GitError> {
        if !self.has_head().await {
            return Ok(String::new());
        }
        let (head, refs) = tokio::join!(
            self.out(&["rev-parse", "HEAD"]),
            self.out(&[
                "for-each-ref",
                "--format=%(objectname) %(refname)",
                "refs/heads",
                "refs/remotes",
                "refs/tags"
            ]),
        );
        Ok(format!("{}\n{}", js::trim(&head?), refs?))
    }

    /// Most recently created tags (newest first) with the commit each one points at.
    pub async fn recent_tags(&self, limit: i64) -> Result<Vec<TagInfo>, GitError> {
        static COMMIT: Lazy<Regex> =
            Lazy::new(|| Regex::new(r"^[0-9a-f]{40}([0-9a-f]{24})?$").unwrap());
        let n = limit.clamp(1, 100);
        let fmt = [
            "%(refname:short)",
            "%(objecttype)",
            "%(objectname)",
            "%(*objectname)",
            "%(creatordate:iso-strict)",
            "%(taggername)",
            "%(contents:subject)",
        ]
        .join("%1f");
        let (count, format) = (format!("--count={n}"), format!("--format={fmt}%1e"));
        let out = self
            .out(&[
                "for-each-ref",
                "--sort=-creatordate",
                &count,
                &format,
                "refs/tags",
            ])
            .await?;
        Ok(out
            .split('\u{1e}')
            .map(js::trim_start)
            .filter(|r| !r.is_empty())
            .filter_map(|r| {
                let f: Vec<&str> = r.split('\u{1f}').collect();
                let g = |i: usize| f.get(i).copied().filter(|s| !s.is_empty());
                let annotated = f.get(1) == Some(&"tag");
                let commit = (if annotated { g(3) } else { g(2) }).or(f.get(2).copied())?;
                COMMIT.is_match(commit).then(|| TagInfo {
                    name: f[0].to_string(),
                    annotated,
                    commit: commit.to_string(),
                    date: g(4).map(str::to_string),
                    tagger: g(5).filter(|_| annotated).map(str::to_string),
                    message: g(6).filter(|_| annotated).map(str::to_string),
                })
            })
            .collect())
    }

    pub async fn graph_authors(&self) -> Result<Vec<Author>, GitError> {
        static LINE: Lazy<Regex> = Lazy::new(|| {
            Regex::new(&format!(
                r"^[{WS}]*([0-9]+)\t({DOT}*?) <({DOT}*)>$",
                WS = js::JS_SPACE_CLASS,
                DOT = js::JS_DOT
            ))
            .unwrap()
        });
        if !self.has_head().await {
            return Ok(vec![]);
        }
        let out = self
            .out(&[
                "shortlog",
                "-sne",
                "--all",
                "--no-merges",
                "--max-count=20000",
            ])
            .await?;
        Ok(out
            .split('\n')
            .filter_map(|l| LINE.captures(l))
            .map(|m| Author {
                commits: js::number(&m[1]),
                name: m[2].to_string(),
                email: m[3].to_string(),
            })
            .take(500)
            .collect())
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RemoteInfo {
    pub name: String,
    pub fetch_url: String,
    pub push_url: String,
    pub protocol: &'static str,
    pub is_git_hub: bool,
    pub has_embedded_credentials: bool,
}

#[derive(Serialize, Debug)]
pub struct BranchOrigin {
    pub from: String,
    pub source: &'static str,
}

#[derive(Serialize, Debug)]
pub struct GraphRefs {
    pub current: Option<String>,
    pub branches: Vec<String>,
    pub remotes: Vec<String>,
    pub tags: Vec<String>,
}

#[derive(Serialize, Debug)]
pub struct TagInfo {
    pub name: String,
    pub annotated: bool,
    pub commit: String,
    pub date: Option<String>,
    pub tagger: Option<String>,
    pub message: Option<String>,
}

#[derive(Serialize, Debug)]
pub struct Author {
    pub name: String,
    pub email: String,
    #[serde(serialize_with = "crate::js::serialize_js_number")]
    pub commits: f64,
}

/// `Date.prototype.toISOString`: UTC, millisecond precision.
pub(crate) fn iso_millis(t: std::time::SystemTime) -> String {
    let ms = t
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let (secs, millis) = (ms.div_euclid(1000), ms.rem_euclid(1000));
    let (days, sod) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{millis:03}Z",
        sod / 3600,
        sod % 3600 / 60,
        sod % 60
    )
}

#[cfg(test)]
mod tests {
    use super::iso_millis;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn iso_matches_js() {
        assert_eq!(iso_millis(UNIX_EPOCH), "1970-01-01T00:00:00.000Z");
        // new Date(1765472988123).toISOString()
        assert_eq!(
            iso_millis(UNIX_EPOCH + Duration::from_millis(1_765_472_988_123)),
            "2025-12-11T17:09:48.123Z"
        );
    }
}
