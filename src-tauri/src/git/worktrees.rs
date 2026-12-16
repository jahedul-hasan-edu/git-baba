//! Git worktrees of a repository (src/main/git/worktrees.ts): the list with each one's changes
//! and drift (how far it is behind its upstream and the branch it follows), add, remove, lock,
//! prune, the followed branch, and bringing a worktree up to date.

use super::branches::is_valid_branch_name;
use super::history::{app, HistoryError, R};
use super::runner::{run_git, GitError, RunOpts};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// `parseWorktreeList`: `git worktree list --porcelain` as records (without status details).
pub fn parse_worktree_list(out: &str) -> Vec<Map<String, Value>> {
    let mut list: Vec<Map<String, Value>> = vec![];
    for raw in out.split('\n') {
        let line = crate::js::trim_end(raw.strip_suffix('\r').unwrap_or(raw));
        if let Some(p) = line.strip_prefix("worktree ") {
            let m = json!({ "path": p, "branch": null, "head": "", "bare": false, "locked": false, "prunable": false });
            list.push(m.as_object().cloned().unwrap_or_default());
            continue;
        }
        let Some(cur) = list.last_mut() else { continue };
        if let Some(h) = line.strip_prefix("HEAD ") {
            cur.insert("head".into(), json!(h));
        } else if let Some(b) = line.strip_prefix("branch ") {
            cur.insert(
                "branch".into(),
                json!(b.strip_prefix("refs/heads/").unwrap_or(b)),
            );
        } else if line == "bare" {
            cur.insert("bare".into(), json!(true));
        } else if line == "locked" || line.starts_with("locked ") {
            cur.insert("locked".into(), json!(true));
            if line.len() > 7 {
                cur.insert("lockReason".into(), json!(&line[7..]));
            }
        } else if line == "prunable" || line.starts_with("prunable ") {
            cur.insert("prunable".into(), json!(true));
        }
    }
    list
}

/// `path.resolve(p)` without trailing separators, case-folded on Windows and macOS.
fn norm(p: &str) -> String {
    crate::stores::repos::normalize(p)
}

pub fn same(a: &str, b: &str) -> bool {
    norm(a) == norm(b)
}

fn s<'a>(m: &'a Map<String, Value>, k: &str) -> &'a str {
    m.get(k).and_then(Value::as_str).unwrap_or("")
}

fn b(m: &Map<String, Value>, k: &str) -> bool {
    m.get(k) == Some(&json!(true))
}

pub struct Worktrees {
    root: PathBuf,
}

struct Ctx {
    remotes: Vec<String>,
    default_branch: Option<String>,
}

impl Worktrees {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Worktrees { root: root.into() }
    }

    async fn git_in(&self, args: &[&str], cwd: &Path) -> Result<String, GitError> {
        run_git(
            cwd,
            args,
            RunOpts {
                timeout: Some(Duration::from_secs(60)),
                ..Default::default()
            },
        )
        .await
    }

    async fn git(&self, args: &[&str]) -> Result<String, GitError> {
        self.git_in(args, &self.root.clone()).await
    }

    /// Every worktree; with `drift`, also how far each one is behind its upstream and base.
    pub async fn list(&self, with_drift: bool) -> R<Vec<Value>> {
        let out = self.git(&["worktree", "list", "--porcelain"]).await?;
        let raw = parse_worktree_list(&out);
        let ctx = if with_drift {
            let remotes = self.remotes().await;
            let default_branch = self.default_branch(&remotes).await;
            Some(Ctx {
                remotes,
                default_branch,
            })
        } else {
            None
        };
        let root = self.root.to_string_lossy().into_owned();
        let mut all = vec![];
        for (i, w) in raw.into_iter().enumerate() {
            let path = s(&w, "path").to_string();
            let exists = !b(&w, "bare") && Path::new(&path).exists();
            let mut m = w.clone();
            let mut changes = Value::Null;
            let (mut subject, mut date) = (None, None);
            if exists && !b(&w, "prunable") {
                let p = Path::new(&path);
                let st = self
                    .git_in(
                        &["status", "--porcelain=v1", "-z", "--untracked-files=normal"],
                        p,
                    )
                    .await
                    .ok();
                let head = s(&w, "head").to_string();
                let log = if head.is_empty() {
                    None
                } else {
                    self.git_in(&["log", "-1", "--format=%s%x00%cI", &head], p)
                        .await
                        .ok()
                };
                static ENTRY: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[ MADRCU?!]{2} ").unwrap());
                if let Some(st) = st {
                    changes = json!(st.split('\0').filter(|e| ENTRY.is_match(e)).count());
                }
                if let Some(log) = log {
                    let t = crate::js::trim(&log).to_string();
                    let mut parts = t.split('\0');
                    subject = parts.next().map(str::to_string);
                    date = parts.next().map(str::to_string);
                }
            }
            let drift = match (&ctx, w.get("branch").and_then(Value::as_str)) {
                (Some(c), Some(br)) if exists && !b(&w, "prunable") => {
                    self.drift_with(br, c).await.ok()
                }
                _ => None,
            };
            m.insert(
                "prunable".into(),
                json!(b(&w, "prunable") || (!b(&w, "bare") && !exists)),
            );
            m.insert("main".into(), json!(i == 0));
            m.insert("current".into(), json!(same(&path, &root)));
            m.insert("changes".into(), changes);
            if let Some(x) = subject {
                m.insert("subject".into(), json!(x));
            }
            if let Some(x) = date {
                m.insert("date".into(), json!(x));
            }
            if let Some(d) = drift {
                m.insert("drift".into(), d);
            }
            all.push(Value::Object(m));
        }
        Ok(all)
    }

    /// Finds a worktree of this repository by path (only those paths are ever acted on).
    pub async fn get(&self, p: &str) -> R<Value> {
        self.list(false)
            .await?
            .into_iter()
            .find(|x| same(x["path"].as_str().unwrap_or(""), p))
            .ok_or_else(|| {
                app(
                    "worktree-not-found",
                    "Worktree Not Found",
                    format!("{p} is not a worktree of this repository."),
                )
            })
    }

    /// Adds a worktree at `dir` with `branch` checked out: an existing local branch, or a new one from `base`.
    pub async fn add(&self, dir: &str, branch: &str, create: bool, base: Option<&str>) -> R<Value> {
        if !Path::new(dir).is_absolute() {
            return Err(app(
                "invalid-path",
                "Invalid Folder",
                "Choose a full folder path for the worktree.",
            ));
        }
        if !is_valid_branch_name(branch) {
            return Err(app(
                "invalid-branch",
                "Invalid Branch Name",
                format!("\"{branch}\" is not a valid branch name."),
            ));
        }
        if let Some(bs) = base.filter(|b| !b.is_empty()) {
            if bs.starts_with('-') || bs.chars().any(crate::js::is_js_space) {
                return Err(app(
                    "invalid-ref",
                    "Invalid Starting Point",
                    format!("\"{bs}\" is not a valid branch or commit."),
                ));
            }
        }
        if std::fs::read_dir(dir)
            .map(|mut d| d.next().is_some())
            .unwrap_or(false)
        {
            return Err(app(
                "folder-not-empty",
                "Folder Not Empty",
                format!(
                    "{dir} already exists and is not empty. Choose a new folder for the worktree."
                ),
            ));
        }
        let base = base.filter(|b| !b.is_empty());
        let mut args = vec!["worktree", "add"];
        if create {
            args.extend(["-b", branch, "--", dir]);
            if let Some(bs) = base {
                args.push(bs);
            }
        } else {
            args.extend(["--", dir, branch]);
        }
        self.git(&args).await?;
        if let (true, Some(bs)) = (create, base) {
            let name = strip_remote(bs, &self.remotes().await);
            if name != branch && is_valid_branch_name(&name) {
                let _ = self
                    .git(&["config", &format!("branch.{branch}.gbBase"), &name])
                    .await;
            }
        }
        self.get(dir).await
    }

    pub async fn remove(&self, p: &str, force: bool) -> R<()> {
        let w = self.get(p).await?;
        if w["main"] == json!(true) {
            return Err(app(
                "main-worktree",
                "Main Worktree",
                "The main working tree cannot be removed — it is the repository itself.",
            ));
        }
        if w["current"] == json!(true) {
            return Err(app(
                "current-worktree",
                "Worktree Is Open",
                "Switch this window to another worktree before removing this one.",
            ));
        }
        if w["locked"] == json!(true) {
            let why = w["lockReason"]
                .as_str()
                .filter(|r| !r.is_empty())
                .map(|r| format!(" (locked: {r})"))
                .unwrap_or_default();
            return Err(app(
                "worktree-locked",
                "Worktree Is Locked",
                format!("Unlock it first{why}."),
            ));
        }
        if w["prunable"] == json!(true) {
            self.git(&["worktree", "prune"]).await?;
            return Ok(());
        }
        let path = w["path"].as_str().unwrap_or("").to_string();
        let mut args = vec!["worktree", "remove"];
        if force {
            args.push("--force");
        }
        args.extend(["--", &path]);
        self.git(&args).await?;
        Ok(())
    }

    pub async fn lock(&self, p: &str, lock: bool, reason: Option<&str>) -> R<()> {
        let w = self.get(p).await?;
        if w["main"] == json!(true) {
            return Err(app(
                "main-worktree",
                "Main Worktree",
                "The main working tree cannot be locked.",
            ));
        }
        let path = w["path"].as_str().unwrap_or("").to_string();
        let args: Vec<&str> = if lock {
            let mut a = vec!["worktree", "lock"];
            if let Some(r) = reason.filter(|r| !r.is_empty()) {
                a.extend(["--reason", r]);
            }
            a.extend(["--", &path]);
            a
        } else {
            vec!["worktree", "unlock", "--", &path]
        };
        self.git(&args).await?;
        Ok(())
    }

    pub async fn prune(&self) -> R<usize> {
        let before = self
            .list(false)
            .await?
            .iter()
            .filter(|w| w["prunable"] == json!(true))
            .count();
        self.git(&["worktree", "prune"]).await?;
        Ok(before)
    }

    // ---------- drift ----------

    /// Remote names, longest first (so "origin-2/x" is not read as "origin").
    async fn remotes(&self) -> Vec<String> {
        let out = self.git(&["remote"]).await.unwrap_or_default();
        let mut r: Vec<String> = out
            .split('\n')
            .map(|x| crate::js::trim(x).to_string())
            .filter(|x| !x.is_empty())
            .collect();
        r.sort_by_key(|x| std::cmp::Reverse(x.encode_utf16().count()));
        r
    }

    async fn exists(&self, r: &str) -> bool {
        self.git(&[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{r}^{{commit}}"),
        ])
        .await
        .map(|o| !crate::js::trim(&o).is_empty())
        .unwrap_or(false)
    }

    /// The default branch name (origin/HEAD), else main/master/develop when present.
    async fn default_branch(&self, remotes: &[String]) -> Option<String> {
        let head = self
            .git(&[
                "symbolic-ref",
                "--quiet",
                "--short",
                "refs/remotes/origin/HEAD",
            ])
            .await
            .unwrap_or_default();
        let h = crate::js::trim(&head);
        if !h.is_empty() {
            return Some(strip_remote(h, remotes));
        }
        for br in ["main", "master", "develop"] {
            if self.exists(br).await || self.exists(&format!("origin/{br}")).await {
                return Some(br.to_string());
            }
        }
        None
    }

    /// Of the local branch and its remote copies, the newest one (the remote copy when they diverged).
    async fn freshest(&self, name: &str, remotes: &[String]) -> Option<String> {
        let mut cands = vec![];
        if self.exists(name).await {
            cands.push(name.to_string());
        }
        let ordered: Vec<String> = if remotes.iter().any(|r| r == "origin") {
            std::iter::once("origin".to_string())
                .chain(remotes.iter().filter(|r| *r != "origin").cloned())
                .collect()
        } else {
            remotes.to_vec()
        };
        for r in ordered {
            let c = format!("{r}/{name}");
            if self.exists(&c).await {
                cands.push(c);
            }
        }
        let mut best = cands.first()?.clone();
        for c in cands.iter().skip(1) {
            // `c` contains `best`, or they diverged (the remote copy wins): `c` is newer.
            let newer = self
                .git(&["merge-base", "--is-ancestor", &best, c])
                .await
                .is_ok()
                || self
                    .git(&["merge-base", "--is-ancestor", c, &best])
                    .await
                    .is_err();
            if newer {
                best = c.clone();
            }
        }
        Some(best)
    }

    async fn line(&self, branch: &str, name: &str, r: &str) -> Value {
        let counts = self
            .git(&[
                "rev-list",
                "--left-right",
                "--count",
                &format!("{branch}...{r}"),
            ])
            .await
            .ok();
        let text = counts
            .map(|c| crate::js::trim(&c).to_string())
            .unwrap_or_else(|| "0 0".into());
        let nums: Vec<i64> = text
            .split_whitespace()
            .map(crate::js::number)
            .map(|n| if n.is_finite() { n as i64 } else { 0 })
            .collect();
        let (ahead, behind) = (
            nums.first().copied().unwrap_or(0),
            nums.get(1).copied().unwrap_or(0),
        );
        let mut authors: Vec<Value> = vec![];
        let mut latest = None;
        if behind > 0 {
            let log = self
                .git(&[
                    "log",
                    "--no-merges",
                    "-n",
                    "200",
                    "--format=%an%x00%s%x00%cI",
                    &format!("{branch}..{r}"),
                ])
                .await
                .unwrap_or_default();
            let rows: Vec<Vec<String>> = log
                .split('\n')
                .map(|l| l.strip_suffix('\r').unwrap_or(l))
                .filter(|l| !l.is_empty())
                .map(|l| l.split('\0').map(str::to_string).collect())
                .collect();
            let mut counts: Vec<(String, i64)> = vec![];
            for row in &rows {
                let a = row.first().cloned().unwrap_or_default();
                match counts.iter_mut().find(|(n, _)| *n == a) {
                    Some(e) => e.1 += 1,
                    None => counts.push((a, 1)),
                }
            }
            counts.sort_by_key(|x| std::cmp::Reverse(x.1));
            authors = counts
                .into_iter()
                .take(4)
                .map(|(n, c)| json!({ "name": n, "count": c }))
                .collect();
            if let Some(first) = rows.first() {
                let g = |i: usize| first.get(i).map(|x| json!(x)).unwrap_or(Value::Null);
                latest = Some(json!({ "author": g(0), "subject": g(1), "date": g(2) }));
            }
        }
        let mut v =
            json!({ "name": name, "ref": r, "ahead": ahead, "behind": behind, "authors": authors });
        if let Some(l) = latest {
            v["latest"] = l;
        }
        v
    }

    async fn drift_with(&self, branch: &str, ctx: &Ctx) -> R<Value> {
        let mut drift = json!({ "baseChosen": false });
        let up = self
            .git(&[
                "rev-parse",
                "--abbrev-ref",
                "--symbolic-full-name",
                &format!("{branch}@{{upstream}}"),
            ])
            .await
            .unwrap_or_default();
        let up_ref = crate::js::trim(&up).to_string();
        if !up_ref.is_empty() {
            drift["upstream"] = self.line(branch, &up_ref, &up_ref).await;
        }
        let chosen = self
            .git(&["config", "--get", &format!("branch.{branch}.gbBase")])
            .await
            .unwrap_or_default();
        let chosen = crate::js::trim(&chosen).to_string();
        let base_name = if chosen.is_empty() {
            ctx.default_branch.clone()
        } else {
            Some(chosen.clone())
        };
        drift["baseChosen"] = json!(!chosen.is_empty());
        if let Some(bn) = base_name.filter(|n| n != branch) {
            if let Some(r) = self.freshest(&bn, &ctx.remotes).await {
                if r != up_ref {
                    drift["base"] = self.line(branch, &bn, &r).await;
                }
            }
        }
        Ok(drift)
    }

    pub async fn drift(&self, branch: &str) -> R<Value> {
        let remotes = self.remotes().await;
        let default_branch = self.default_branch(&remotes).await;
        self.drift_with(
            branch,
            &Ctx {
                remotes,
                default_branch,
            },
        )
        .await
    }

    /// Remembers which branch `branch` follows (None forgets it, so the default branch is used).
    pub async fn set_base(&self, p: &str, base: Option<&str>) -> R<()> {
        let w = self.get(p).await?;
        let Some(branch) = w["branch"].as_str().map(str::to_string) else {
            return Err(app(
                "detached",
                "No Branch",
                "This worktree is on a detached commit; check out a branch first.",
            ));
        };
        let key = format!("branch.{branch}.gbBase");
        let Some(base) = base else {
            let _ = self.git(&["config", "--unset", &key]).await;
            return Ok(());
        };
        let name = strip_remote(crate::js::trim(base), &self.remotes().await);
        if !is_valid_branch_name(&name) {
            return Err(app(
                "invalid-branch",
                "Invalid Branch Name",
                format!("\"{base}\" is not a valid branch name."),
            ));
        }
        if name == branch {
            return Err(app(
                "same-branch",
                "Same Branch",
                "A branch cannot follow itself.",
            ));
        }
        self.git(&["config", &key, &name]).await?;
        Ok(())
    }

    /// Brings the newest commits of the worktree's upstream or base into it (see the original).
    pub async fn sync(&self, p: &str, source: &str, mode: &str, on_conflict: &str) -> R<Value> {
        let w = self.get(p).await?;
        let wpath = w["path"].as_str().unwrap_or("").to_string();
        let res = |status: &str, message: String, extra: Value| {
            let mut v = json!({ "path": wpath, "branch": w["branch"], "status": status, "commits": 0, "conflicts": [], "kept": false, "message": message });
            if let Some(e) = extra.as_object() {
                for (k, x) in e {
                    v[k] = x.clone();
                }
            }
            v
        };
        if w["prunable"] == json!(true) {
            return Ok(res(
                "skipped",
                "The worktree folder is missing.".into(),
                json!({}),
            ));
        }
        let Some(branch) = w["branch"].as_str().map(str::to_string) else {
            return Ok(res(
                "skipped",
                "Detached commit — nothing to follow.".into(),
                json!({}),
            ));
        };
        let wp = PathBuf::from(&wpath);
        let git_dir = self.git_in(&["rev-parse", "--git-dir"], &wp).await?;
        let abs = wp.join(crate::js::trim(&git_dir));
        if [
            "MERGE_HEAD",
            "rebase-merge",
            "rebase-apply",
            "CHERRY_PICK_HEAD",
            "REVERT_HEAD",
        ]
        .iter()
        .any(|f| abs.join(f).exists())
        {
            return Ok(res(
                "skipped",
                "Another merge or rebase is in progress there — finish it first.".into(),
                json!({}),
            ));
        }
        let drift = self.drift(&branch).await?;
        let line = if source == "upstream" {
            &drift["upstream"]
        } else {
            &drift["base"]
        };
        if !line.is_object() {
            let m = if source == "upstream" {
                "This branch has no remote branch to follow."
            } else {
                "This branch does not follow another branch."
            };
            return Ok(res("skipped", m.into(), json!({})));
        }
        let line_ref = line["ref"].as_str().unwrap_or("").to_string();
        let behind = line["behind"].as_i64().unwrap_or(0);
        if behind == 0 {
            return Ok(res(
                "up-to-date",
                format!("Already has everything from {line_ref}."),
                json!({}),
            ));
        }
        let before = crate::js::trim(&self.git_in(&["rev-parse", "HEAD"], &wp).await?).to_string();
        let ff = line["ahead"].as_i64().unwrap_or(0) == 0;
        let args: Vec<&str> = if ff {
            vec!["merge", "--ff-only", "--autostash", &line_ref]
        } else if mode == "rebase" {
            vec!["rebase", "--autostash", &line_ref]
        } else {
            vec!["merge", "--no-edit", "--autostash", &line_ref]
        };
        let unmerged = |out: String| -> Vec<String> {
            out.split('\n')
                .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
                .filter(|l| !l.is_empty())
                .collect()
        };
        if let Err(e) = self.git_in(&args, &wp).await {
            let conflicts = unmerged(
                self.git_in(&["diff", "--name-only", "--diff-filter=U"], &wp)
                    .await
                    .unwrap_or_default(),
            );
            if conflicts.is_empty() {
                return Err(HistoryError::Git(e));
            }
            let n = conflicts.len();
            let files = if n == 1 { "" } else { "s" };
            if on_conflict == "abort" {
                let abort = if !ff && mode == "rebase" {
                    ["rebase", "--abort"]
                } else {
                    ["merge", "--abort"]
                };
                let _ = self.git_in(&abort, &wp).await;
                return Ok(res(
                    "conflict",
                    format!("{n} file{files} conflict with {line_ref} — nothing was changed."),
                    json!({ "conflicts": conflicts }),
                ));
            }
            return Ok(res(
                "conflict",
                format!("{n} file{files} need resolving in this worktree."),
                json!({ "conflicts": conflicts, "kept": true }),
            ));
        }
        let after = crate::js::trim(&self.git_in(&["rev-parse", "HEAD"], &wp).await?).to_string();
        let n = self
            .git_in(
                &["rev-list", "--count", &format!("{before}..{line_ref}")],
                &wp,
            )
            .await
            .ok();
        let counted = n
            .map(|x| crate::js::number(crate::js::trim(&x)))
            .filter(|x| x.is_finite() && *x != 0.0)
            .map(|x| x as i64)
            .unwrap_or(behind);
        let commits = counted.min(behind);
        let conflicts = unmerged(
            self.git_in(&["diff", "--name-only", "--diff-filter=U"], &wp)
                .await
                .unwrap_or_default(),
        );
        if !conflicts.is_empty() {
            let n = conflicts.len();
            return Ok(res("conflict", format!("Updated, but your uncommitted changes clash in {n} file(s) — resolve them there."), json!({ "commits": commits, "conflicts": conflicts, "kept": true })));
        }
        let verb = if ff {
            "Fast-forwarded"
        } else if mode == "rebase" {
            "Rebased onto"
        } else {
            "Merged"
        };
        let plural = if commits == 1 { "" } else { "s" };
        Ok(res(
            if after == before {
                "up-to-date"
            } else {
                "synced"
            },
            format!("{verb} {commits} commit{plural} from {line_ref}."),
            json!({ "commits": commits }),
        ))
    }
}

/// "origin/develop" → "develop" when it names a remote branch; otherwise unchanged.
fn strip_remote(r: &str, remotes: &[String]) -> String {
    remotes
        .iter()
        .find(|x| r.starts_with(&format!("{x}/")))
        .map(|x| r[x.len() + 1..].to_string())
        .unwrap_or_else(|| r.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_list() {
        let l = parse_worktree_list("worktree C:/a\nHEAD abc\nbranch refs/heads/main\n\nworktree C:/b\nHEAD def\ndetached\nlocked why not\nprunable gitdir file points to non-existent location\n");
        assert_eq!(l[0]["branch"], "main");
        assert_eq!(l[1]["branch"], Value::Null);
        assert_eq!(l[1]["lockReason"], "why not");
        assert_eq!(l[1]["prunable"], true);
        assert_eq!(strip_remote("origin/dev", &["origin".into()]), "dev");
    }
}
