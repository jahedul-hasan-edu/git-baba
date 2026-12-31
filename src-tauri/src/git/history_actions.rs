//! History actions (GitService.ts: cherry-pick, revert, reset, rebase, checkout, tag, worktree,
//! remote link) and repairing unpushed commits (removing a file from them, and its undo).

use super::branches::is_valid_branch_name;
use super::history::{app, assert_oid, sanitize_repo_path, HistoryError, R};
use super::parsers::{parse_graph_log, GraphCommit, GRAPH_FORMAT};
use super::push::is_valid_remote_name;
use super::runner::{run_git_full, RunOpts};
use super::service::GitService;
use crate::js;
use serde_json::{json, Value};

/// `toISOString()` with `-`, `:`, `.`, `T` and `Z` removed, first 14 characters: yyyyMMddHHmmss (UTC).
fn stamp() -> String {
    js::iso_now()
        .chars()
        .filter(|c| !matches!(c, '-' | ':' | '.' | 'T' | 'Z'))
        .take(14)
        .collect()
}

fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn short(h: &str) -> &str {
    &h[..h.len().min(8)]
}

/// The working tree counts the previews show.
fn working(st: &super::parsers::RepoStatus) -> Value {
    json!({
        "staged": st.staged.len(), "unstaged": st.unstaged.len(),
        "untracked": st.untracked.len(), "conflicted": st.conflicted.len(),
    })
}

fn conflicted_paths(st: &super::parsers::RepoStatus) -> Vec<String> {
    st.conflicted
        .iter()
        .filter_map(|c| c.path.clone())
        .collect()
}

impl GitService {
    /// Exit code of a run whose `ok_exit_codes` are not failures.
    async fn exit_code(&self, args: &[&str], ok: Vec<i32>) -> R<i32> {
        let opts = RunOpts {
            ok_exit_codes: ok,
            run_hooks: self.runs_hooks(),
            ..Default::default()
        };
        Ok(run_git_full(self.root(), args, opts).await?.1)
    }

    async fn require_no_operation(&self) -> R<()> {
        if let Some(op) = self.operation_in_progress().await? {
            let mut f = crate::ported::common::Friendly {
                code: "operation-in-progress",
                title: "Finish the Current Operation".into(),
                message: format!(
                    "A {op} is in progress. Continue or abort it in the Conflicts tab first."
                ),
                ..Default::default()
            };
            f.actions = vec!["resolve-conflicts"];
            return Err(HistoryError::App(f));
        }
        Ok(())
    }

    /// Commits in a range (newest first), for previews.
    async fn commits_in(&self, args: &[&str], max: u32) -> R<Vec<GraphCommit>> {
        let format = format!("--format={GRAPH_FORMAT}");
        let count = format!("--max-count={max}");
        let mut all = vec!["log", "--decorate=short", &format, &count];
        all.extend_from_slice(args);
        all.push("--");
        Ok(parse_graph_log(&self.out(&all).await?))
    }

    /// Commits that exist on no remote-tracking branch (never pushed).
    async fn unpushed_among(&self, hashes: &[String]) -> std::collections::HashSet<String> {
        if hashes.is_empty() {
            return Default::default();
        }
        let mut args = vec!["rev-list", "--max-count=2000"];
        args.extend(hashes.iter().map(String::as_str));
        args.extend(["--not", "--remotes", "--"]);
        let out = self.out(&args).await.unwrap_or_default();
        out.split('\n')
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect()
    }

    /// Cherry-pick or revert: `{ outcome, previousOid, newOid, conflicted, message }`.
    async fn apply_commit(&self, args: Vec<String>, stopped: &str, done: &str) -> R<Value> {
        self.require_no_operation().await?;
        let before = self.try_rev_parse("HEAD").await;
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        if let Err(err) = self.git(&refs, RunOpts::default()).await {
            let st = self.status().await?.status;
            if !st.conflicted.is_empty() {
                return Ok(json!({
                    "outcome": "conflicts", "previousOid": before, "newOid": self.try_rev_parse("HEAD").await,
                    "conflicted": conflicted_paths(&st),
                    "message": format!("{stopped} stopped on {} conflicted file(s).", st.conflicted.len()),
                }));
            }
            return Err(HistoryError::Git(err));
        }
        Ok(json!({
            "outcome": "done", "previousOid": before, "newOid": self.try_rev_parse("HEAD").await,
            "conflicted": [], "message": done,
        }))
    }

    pub async fn history_cherry_pick(
        &self,
        hash: &str,
        no_commit: bool,
        mainline: Option<u8>,
    ) -> R<Value> {
        assert_oid(hash)?;
        let mut args = vec!["cherry-pick".to_string()];
        if no_commit {
            args.push("--no-commit".into());
        }
        if let Some(m) = mainline {
            args.extend(["-m".into(), m.to_string()]);
        }
        args.push(hash.into());
        let done = if no_commit {
            "Changes applied and staged — review and commit them in Changes."
        } else {
            "Commit copied onto the current branch."
        };
        self.apply_commit(args, "Cherry-pick", done).await
    }

    pub async fn history_revert(
        &self,
        hash: &str,
        no_commit: bool,
        mainline: Option<u8>,
    ) -> R<Value> {
        assert_oid(hash)?;
        let mut args = vec!["revert".to_string(), "--no-edit".into()];
        if no_commit {
            args.push("--no-commit".into());
        }
        if let Some(m) = mainline {
            args.extend(["-m".into(), m.to_string()]);
        }
        args.push(hash.into());
        let done = if no_commit {
            "Reverse changes staged — review and commit them."
        } else {
            "A new commit undoing that commit was created."
        };
        self.apply_commit(args, "Revert", done).await
    }

    /// What resetting the current branch to `hash` would do, for every mode.
    pub async fn reset_preview(&self, hash: &str) -> R<Value> {
        assert_oid(hash)?;
        let full = self.status().await?;
        let st = &full.status;
        let Some(head) = st.head_oid.clone().filter(|h| !h.is_empty()) else {
            return Err(app(
                "no-head",
                "Nothing to Reset",
                "This repository has no commits yet.",
            ));
        };
        let not_hash = format!("^{hash}");
        let not_head = format!("^{head}");
        let leaving = self.commits_in(&[&head, &not_hash], 200).await?;
        let arriving = self.commits_in(&[hash, &not_head], 50).await?;
        let hashes: Vec<String> = leaving.iter().filter_map(|c| c.hash.clone()).collect();
        let unpushed = self.unpushed_among(&hashes).await;
        let unpushed: Vec<&String> = hashes.iter().filter(|h| unpushed.contains(*h)).collect();
        Ok(json!({
            "branch": st.branch, "detached": st.detached, "headOid": head, "target": hash,
            "isAncestor": self.is_ancestor(hash, &head).await?,
            "leaving": leaving, "arriving": arriving, "unpushed": unpushed,
            "upstream": st.upstream, "working": working(st), "operation": full.operation,
        }))
    }

    /// Moves the current branch to `hash`. The old tip is saved under refs/gitbaba/backups/, and
    /// for a hard reset uncommitted changes too (as a stash commit), so every reset can be undone.
    pub async fn history_reset(&self, hash: &str, mode: &str, expected_head: &str) -> R<Value> {
        assert_oid(hash)?;
        assert_oid(expected_head)?;
        self.require_no_operation().await?;
        let head = self.try_rev_parse("HEAD").await;
        if head.as_deref() != Some(expected_head) {
            return Err(app(
                "stale",
                "The Branch Moved",
                "HEAD changed since you opened the reset preview. Review it again.",
            ));
        }
        let head = head.unwrap_or_default();
        let backup = format!("refs/gitbaba/backups/reset-{}", stamp());
        self.git(
            &["update-ref", "-m", "Git Baba: before reset", &backup, &head],
            RunOpts::default(),
        )
        .await?;
        let mut wip_ref: Option<String> = None;
        if mode == "hard" {
            let wip = self
                .out(&[
                    "stash",
                    "create",
                    "Git Baba: uncommitted changes before hard reset",
                ])
                .await
                .unwrap_or_default();
            let wip = js::trim(&wip);
            if !wip.is_empty() {
                let r = format!("{backup}-wip");
                self.git(
                    &[
                        "update-ref",
                        "-m",
                        "Git Baba: uncommitted changes before reset",
                        &r,
                        wip,
                    ],
                    RunOpts::default(),
                )
                .await?;
                wip_ref = Some(r);
            }
        }
        let flag = format!("--{mode}");
        self.git(&["reset", &flag, "-q", hash], RunOpts::default())
            .await?;
        let kept = if mode == "hard" {
            self.status().await?.status.untracked.len()
        } else {
            0
        };
        Ok(json!({
            "previousOid": head, "newOid": hash, "mode": mode, "backupRef": backup,
            "wipRef": wip_ref, "untrackedKept": kept,
        }))
    }

    /// Puts the branch back where it was before a reset done here (and restores saved changes).
    pub async fn undo_reset(&self, previous: &str, mode: &str, wip_ref: Option<&str>) -> R<()> {
        assert_oid(previous)?;
        self.require_no_operation().await?;
        let wip_ok = regex::Regex::new(r"^refs/gitbaba/backups/reset-\d{14}-wip$").unwrap();
        if let Some(w) = wip_ref.filter(|w| !w.is_empty()) {
            if !wip_ok.is_match(w) {
                return Err(app(
                    "invalid-revision",
                    "Invalid Backup",
                    "That backup reference is not one Git Baba created.",
                ));
            }
        }
        if mode == "hard" {
            self.git(&["reset", "--hard", "-q", previous], RunOpts::default())
                .await?;
            if let Some(w) = wip_ref.filter(|w| !w.is_empty()) {
                if self.try_rev_parse(w).await.is_some()
                    && self
                        .git(&["stash", "apply", "--index", w], RunOpts::default())
                        .await
                        .is_err()
                {
                    self.git(&["stash", "apply", w], RunOpts::default()).await?;
                }
            }
        } else {
            // Soft only moved the branch. Mixed also reset what is staged, and keep the files that
            // differ too: moving only the branch back would leave the undone commits staged in reverse.
            let flag = match mode {
                "mixed" => "--mixed",
                "keep" => "--keep",
                _ => "--soft",
            };
            self.git(&["reset", flag, "-q", previous], RunOpts::default())
                .await?;
        }
        Ok(())
    }

    pub async fn rebase_preview(&self, onto: &str) -> R<Value> {
        assert_oid(onto)?;
        let st = self.status().await?.status;
        let Some(head) = st.head_oid.clone().filter(|h| !h.is_empty()) else {
            return Err(app(
                "no-head",
                "Nothing to Rebase",
                "This repository has no commits yet.",
            ));
        };
        let not_onto = format!("^{onto}");
        let replay = self
            .commits_in(&[&head, &not_onto, "--no-merges"], 200)
            .await?;
        let merges = self
            .out(&["rev-list", "--count", "--merges", &head, &not_onto, "--"])
            .await?;
        let merges = js::number(js::trim(&merges));
        let merges = if merges.is_finite() && merges != 0.0 {
            merges
        } else {
            0.0
        };
        // `Number(x) || 0` is a whole count: serialize it like JS (0, not 0.0).
        let merges = if merges.fract() == 0.0 {
            json!(merges as i64)
        } else {
            json!(merges)
        };
        let hashes: Vec<String> = replay.iter().filter_map(|c| c.hash.clone()).collect();
        let unpushed = self.unpushed_among(&hashes).await;
        let published = hashes.iter().filter(|h| !unpushed.contains(*h)).count();
        Ok(json!({
            "branch": st.branch, "detached": st.detached, "headOid": head, "onto": onto,
            "replay": replay, "mergesDropped": merges, "publishedCount": published,
            "fastForward": self.is_ancestor(&head, onto).await?,
            "upToDate": self.is_ancestor(onto, &head).await?,
            "working": working(&st),
        }))
    }

    pub async fn history_rebase(&self, onto: &str, expected_head: &str) -> R<Value> {
        assert_oid(onto)?;
        assert_oid(expected_head)?;
        self.require_no_operation().await?;
        let before = self.try_rev_parse("HEAD").await;
        if before.as_deref() != Some(expected_head) {
            return Err(app(
                "stale",
                "The Branch Moved",
                "HEAD changed since you opened the rebase preview. Review it again.",
            ));
        }
        let st = self.status().await?.status;
        if !st.staged.is_empty() || !st.unstaged.is_empty() {
            return Err(app(
                "local-changes",
                "Uncommitted Changes",
                "Commit or stash your changes before rebasing.",
            ));
        }
        let backup = format!("refs/gitbaba/backups/rebase-{}", stamp());
        let b = before.clone().unwrap_or_default();
        self.git(
            &["update-ref", "-m", "Git Baba: before rebase", &backup, &b],
            RunOpts::default(),
        )
        .await?;
        if self.rebase_onto(onto).await? {
            let st = self.status().await?.status;
            return Ok(json!({
                "outcome": "conflicts", "previousOid": before, "newOid": null,
                "conflicted": conflicted_paths(&st),
                "message": "The rebase stopped on a conflict. Resolve it, then continue (or abort to go back).",
            }));
        }
        Ok(json!({
            "outcome": "done", "previousOid": before, "newOid": self.try_rev_parse("HEAD").await,
            "conflicted": [], "message": "Your commits were replayed on top of the chosen commit.",
        }))
    }

    pub async fn checkout_commit(&self, hash: &str) -> R<()> {
        assert_oid(hash)?;
        self.require_no_operation().await?;
        self.git(&["switch", "--detach", hash], RunOpts::default())
            .await?;
        Ok(())
    }

    pub async fn create_tag_at(&self, hash: &str, name: &str, message: Option<&str>) -> R<()> {
        assert_oid(hash)?;
        let full = format!("refs/tags/{name}");
        let ok = self
            .exit_code(&["check-ref-format", &full], vec![1])
            .await?
            == 0;
        if !ok || name.starts_with('-') {
            return Err(app(
                "invalid-tag",
                "Invalid Tag Name",
                format!("\"{name}\" is not a valid tag name."),
            ));
        }
        if self.try_rev_parse(&full).await.is_some() {
            return Err(app(
                "tag-exists",
                "Tag Already Exists",
                format!("A tag named {name} already exists."),
            ));
        }
        match message.map(js::trim).filter(|m| !m.is_empty()) {
            Some(m) => {
                self.git(&["tag", "-a", name, "-m", m, hash], RunOpts::default())
                    .await?
            }
            None => self.git(&["tag", name, hash], RunOpts::default()).await?,
        };
        Ok(())
    }

    pub async fn add_worktree(&self, dir: &str, hash: &str, new_branch: Option<&str>) -> R<Value> {
        assert_oid(hash)?;
        if let Some(b) = new_branch {
            let ok = self
                .exit_code(&["check-ref-format", "--branch", b], vec![128, 1])
                .await?
                == 0;
            if !ok || b.starts_with('-') {
                return Err(app(
                    "invalid-branch",
                    "Invalid Branch Name",
                    format!("\"{b}\" is not a valid branch name."),
                ));
            }
            self.git(
                &["worktree", "add", "-b", b, "--", dir, hash],
                RunOpts::default(),
            )
            .await?;
        } else {
            self.git(
                &["worktree", "add", "--detach", "--", dir, hash],
                RunOpts::default(),
            )
            .await?;
        }
        Ok(json!({ "path": dir }))
    }

    /// The commit's page on its GitHub-style remote, and whether the remote already has it.
    pub async fn remote_commit_url(&self, hash: &str) -> R<Value> {
        assert_oid(hash)?;
        let remotes = self.remotes().await?;
        let Some(r) = remotes
            .iter()
            .find(|x| x.name == "origin")
            .or(remotes.first())
        else {
            return Ok(json!({ "url": null, "remote": null, "onRemote": false }));
        };
        let on = self
            .out(&["branch", "-r", "--contains", hash])
            .await
            .unwrap_or_default();
        let on_remote = !js::trim(&on).is_empty();
        let parsed = super::remote_url::parse_remote_url(&r.fetch_url, &["github.com"]);
        let part = |v: Option<String>| v.filter(|s| !s.is_empty());
        match parsed.map(|p| (part(p.host), part(p.owner), part(p.repo))) {
            Some((Some(h), Some(o), Some(rp))) => Ok(json!({
                "url": format!("https://{h}/{o}/{rp}/commit/{hash}"), "remote": r.name, "onRemote": on_remote,
            })),
            _ => Ok(json!({ "url": null, "remote": r.name, "onRemote": on_remote })),
        }
    }

    // ---------------------------------------------------------------- unpushed commits

    /// Mode and blob of a path in a commit's tree, or None when absent.
    pub async fn tree_entry(&self, oid: &str, rel: &str) -> R<Option<(String, String)>> {
        assert_oid(oid)?;
        let p = sanitize_repo_path(rel)?;
        let out = self.out(&["ls-tree", "-z", oid, "--", &p]).await?;
        let suffix = format!("\t{p}");
        let Some(rec) = out.split('\0').find(|r| r.ends_with(&suffix)) else {
            return Ok(None);
        };
        let meta: Vec<&str> = rec.split('\t').next().unwrap_or("").split(' ').collect();
        Ok(Some((
            meta.first().unwrap_or(&"").to_string(),
            meta.get(2).unwrap_or(&"").to_string(),
        )))
    }

    async fn tree_of(&self, oid: &str) -> R<String> {
        assert_oid(oid)?;
        let arg = format!("{oid}^{{tree}}");
        Ok(js::trim(&self.out(&["rev-parse", &arg]).await?).to_string())
    }

    /// `dropPathFromCommits`: removes every change to `rel` from the unpushed commits by recreating
    /// them with the file as it was before them. Authors, dates and messages are kept; commits that
    /// become empty are dropped; the old history stays under a backup ref. The working copy of the
    /// file is not touched.
    pub async fn drop_path_from_commits(
        &self,
        rel: &str,
        branch: &str,
        commits: &[(String, Vec<String>)],
    ) -> R<Value> {
        let p = sanitize_repo_path(rel)?;
        if !is_valid_branch_name(branch) {
            return Err(app(
                "invalid-branch",
                "Invalid Branch",
                "Invalid branch name.",
            ));
        }
        let old_head = self.rev_parse(&format!("refs/heads/{branch}")).await?;
        if commits.last().map(|c| c.0.as_str()) != Some(old_head.as_str()) {
            return Err(app(
                "changed-since-review",
                "Branch Changed",
                format!("{branch} changed since the check. Review the push again."),
            ));
        }
        let tmp_index = self.git_dir().await?.join("gitbaba-rewrite-index");
        let index_env = vec![(
            "GIT_INDEX_FILE".to_string(),
            tmp_index.to_string_lossy().into_owned(),
        )];
        let with_env = |extra: Vec<(String, String)>, input: Option<String>| RunOpts {
            env: [index_env.clone(), extra].concat(),
            input,
            ..Default::default()
        };
        let mut map: std::collections::HashMap<String, String> = Default::default();
        let (mut rewritten, mut dropped) = (0u32, 0u32);
        let result: R<()> = async {
            for (hash, parents) in commits {
                for x in parents {
                    assert_oid(x)?;
                }
                let new_parents: Vec<String> = parents
                    .iter()
                    .map(|x| map.get(x).cloned().unwrap_or_else(|| x.clone()))
                    .collect();
                // The file before these commits = its version in the (rewritten) first parent.
                let base = match new_parents.first() {
                    Some(np) => self.tree_entry(np, &p).await?,
                    None => None,
                };
                self.git(&["read-tree", hash], with_env(vec![], None))
                    .await?;
                match &base {
                    Some((mode, blob)) => {
                        let info = format!("{mode},{blob},{p}");
                        self.git(
                            &["update-index", "--add", "--cacheinfo", &info],
                            with_env(vec![], None),
                        )
                        .await?;
                    }
                    None => {
                        self.git(
                            &["update-index", "--force-remove", "--", &p],
                            with_env(vec![], None),
                        )
                        .await?;
                    }
                }
                let tree =
                    js::trim(&self.git(&["write-tree"], with_env(vec![], None)).await?).to_string();
                if new_parents.len() <= 1 {
                    if let Some(np) = new_parents.first() {
                        if tree == self.tree_of(np).await? {
                            // Only this file changed in the commit: drop the now-empty commit.
                            map.insert(hash.clone(), np.clone());
                            dropped += 1;
                            continue;
                        }
                    }
                }
                if tree == self.tree_of(hash).await? && new_parents == *parents {
                    map.insert(hash.clone(), hash.clone()); // untouched, parents unchanged
                    continue;
                }
                let meta = self.commit_meta(hash).await?;
                let mut args = vec!["commit-tree".to_string(), "--no-gpg-sign".into(), tree];
                for np in &new_parents {
                    args.extend(["-p".to_string(), np.clone()]);
                }
                let refs: Vec<&str> = args.iter().map(String::as_str).collect();
                let author = vec![
                    ("GIT_AUTHOR_NAME".to_string(), meta.author_name.clone()),
                    ("GIT_AUTHOR_EMAIL".to_string(), meta.author_email.clone()),
                    ("GIT_AUTHOR_DATE".to_string(), meta.author_date.clone()),
                ];
                let out = self
                    .git(&refs, with_env(author, Some(meta.message.clone())))
                    .await?;
                map.insert(hash.clone(), js::trim(&out).to_string());
                rewritten += 1;
            }
            Ok(())
        }
        .await;
        let _ = tokio::fs::remove_file(&tmp_index).await;
        result?;
        let new_head = map.get(&old_head).cloned().unwrap_or_default();
        assert_oid(&new_head)?;
        let clean: String = {
            let re = regex::Regex::new(r"[^A-Za-z0-9._-]+").unwrap();
            re.replace_all(branch, "-").into_owned()
        };
        let backup = format!("refs/gitbaba/backup/{clean}/{}", now_ms());
        self.git(
            &[
                "update-ref",
                "-m",
                "Git Baba: backup before removing a file from unpushed commits",
                &backup,
                &old_head,
            ],
            RunOpts::default(),
        )
        .await?;
        let message = format!("Git Baba: removed {p} from unpushed commits");
        let head_ref = format!("refs/heads/{branch}");
        self.git(
            &[
                "update-ref",
                "-m",
                &message,
                &head_ref,
                &new_head,
                &old_head,
            ],
            RunOpts::default(),
        )
        .await?;
        // Only this path's index entry follows the new HEAD; every other staged change is kept.
        self.git(&["reset", "-q", &new_head, "--", &p], RunOpts::default())
            .await?;
        Ok(
            json!({ "oldHead": old_head, "newHead": new_head, "rewritten": rewritten, "dropped": dropped, "backupRef": backup }),
        )
    }

    /// Undo of `drop_path_from_commits`: the branch back on the backed-up history (files untouched).
    pub async fn restore_backup(&self, branch: &str, backup_ref: &str, rel: &str) -> R<String> {
        let ok = regex::Regex::new(r"^refs/gitbaba/backup/[A-Za-z0-9._/-]+$").unwrap();
        if !ok.is_match(backup_ref) || backup_ref.contains("..") {
            return Err(app(
                "invalid-input",
                "Invalid Backup",
                "Unknown backup reference.",
            ));
        }
        let p = sanitize_repo_path(rel)?;
        let arg = format!("{backup_ref}^{{commit}}");
        let backup = js::trim(
            &self
                .out(&["rev-parse", "--verify", "--quiet", &arg])
                .await?,
        )
        .to_string();
        let current = self.rev_parse(&format!("refs/heads/{branch}")).await?;
        let head_ref = format!("refs/heads/{branch}");
        self.git(
            &[
                "update-ref",
                "-m",
                "Git Baba: undo removing a file from unpushed commits",
                &head_ref,
                &backup,
                &current,
            ],
            RunOpts::default(),
        )
        .await?;
        self.git(&["reset", "-q", &backup, "--", &p], RunOpts::default())
            .await?;
        self.git(&["update-ref", "-d", backup_ref], RunOpts::default())
            .await?;
        Ok(backup)
    }

    /// `rangeOf` + `recheckReport`: re-validates what can be checked locally after a fix.
    pub async fn recheck_report(&self, report: &Value, head: &str) -> R<Value> {
        let remote = report["remote"].as_str().unwrap_or("");
        if !is_valid_remote_name(remote) {
            return Err(app(
                "invalid-remote",
                "Invalid Remote",
                "Invalid remote name.",
            ));
        }
        let commits = self.unpushed_commits(head, remote).await?;
        let base: Option<String> = match commits.first() {
            Some((_, parents)) => parents.first().cloned(),
            None => Some(head.to_string()),
        };
        let changed: std::collections::HashSet<String> = self
            .changed_paths_with_size(base.as_deref(), head)
            .await?
            .into_iter()
            .map(|(p, _)| p)
            .collect();
        let mut metas = Vec::new();
        for (hash, parents) in &commits {
            metas.push((parents.len(), self.commit_meta(hash).await?));
        }
        const FILE_RULES: [&str; 5] = [
            "file-size",
            "file-extension",
            "file-path",
            "path-length",
            "secret",
        ];
        let violations: Vec<Value> = report["violations"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|v| {
                let id = v["id"].as_str().unwrap_or("");
                let files = v["files"].as_array().cloned().unwrap_or_default();
                let still = |b: bool| if b { "still-present" } else { "resolved" };
                let status = if FILE_RULES.contains(&id) && !files.is_empty() {
                    still(
                        files
                            .iter()
                            .any(|f| f["path"].as_str().is_some_and(|p| changed.contains(p))),
                    )
                } else if id == "linear-history" {
                    still(metas.iter().any(|(n, _)| *n > 1))
                } else if id == "signatures" {
                    still(metas.iter().any(|(_, m)| !m.signed))
                } else {
                    "remote-only"
                };
                let mut out = v.clone();
                out["status"] = json!(status);
                out
            })
            .collect();
        let mut out = report.clone();
        out["violations"] = json!(violations);
        Ok(out)
    }
}

/// `short(h)`: the first eight characters, as summaries show a commit.
pub fn short_hash(h: &str) -> String {
    short(h).to_string()
}
