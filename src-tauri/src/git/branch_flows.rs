//! Git commands of the branch review flows (GitService.ts: safe switching, merge prediction,
//! squash / replay merges, remote branch checks and deletion).

use super::branches::is_valid_branch_name;
use super::history::{app, assert_oid, assert_revision, sanitize_repo_path, HistoryError, R};
use super::push::{is_valid_remote_name, validate_remote_url};
use super::runner::RunOpts;
use super::service::GitService;
use crate::js;
use std::time::Duration;

const NETWORK_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const LONG_LOCAL_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// A worktree of the repository as `Worktrees.list` reports what the merge needs of it.
pub struct WorktreeEntry {
    pub path: String,
    pub branch: Option<String>,
    pub prunable: bool,
}

fn invalid_remote() -> HistoryError {
    app("invalid-remote", "Invalid Remote", "Invalid remote name.")
}

fn invalid_branch() -> HistoryError {
    app("invalid-branch", "Invalid Branch", "Invalid branch name.")
}

fn check_transport(transport_url: Option<&str>) -> R<()> {
    if let Some(t) = transport_url {
        if let Err(reason) = validate_remote_url(t) {
            return Err(app("invalid-url", "Invalid Remote URL", reason));
        }
    }
    Ok(())
}

/// Paths after the first line (merge-tree's tree id), each once, in order.
fn conflicted_paths(out: &str) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for l in out
        .split('\n')
        .skip(1)
        .map(js::trim)
        .filter(|l| !l.is_empty())
    {
        if !seen.iter().any(|s| s == l) {
            seen.push(l.to_string());
        }
    }
    seen
}

impl GitService {
    /// `setRemote`: points `name` at `url` (adds the remote when it does not exist).
    pub async fn set_remote(&self, name: &str, url: &str) -> R<()> {
        if !is_valid_remote_name(name) {
            return Err(app(
                "invalid-remote",
                "Invalid Remote Name",
                format!("\"{name}\" is not a valid remote name."),
            ));
        }
        if let Err(reason) = validate_remote_url(url) {
            return Err(app("invalid-url", "Invalid Remote URL", reason));
        }
        let existing = self.remotes().await?.iter().any(|r| r.name == name);
        let verb = if existing { "set-url" } else { "add" };
        self.git(&["remote", verb, "--", name, url], RunOpts::default())
            .await?;
        Ok(())
    }

    async fn ok_codes(
        &self,
        args: &[&str],
        codes: Vec<i32>,
    ) -> Result<(String, i32), super::runner::GitError> {
        self.git_full(
            args,
            RunOpts {
                ok_exit_codes: codes,
                ..Default::default()
            },
        )
        .await
    }

    /// True when the operation stopped with conflicts; any other failure is returned.
    async fn conflicts_or(&self, args: &[&str], opts: RunOpts) -> R<bool> {
        match self.git(args, opts).await {
            Ok(_) => Ok(false),
            Err(e) => {
                if !self.status().await?.status.conflicted.is_empty() {
                    Ok(true)
                } else {
                    Err(e.into())
                }
            }
        }
    }

    /// Index of a stash entry by its commit id; None when it no longer exists.
    pub async fn stash_index_of(&self, oid: &str) -> R<Option<usize>> {
        assert_oid(oid)?;
        let (out, _) = self
            .ok_codes(&["stash", "list", "--format=%H"], vec![1])
            .await?;
        Ok(out.split('\n').map(js::trim).position(|l| l == oid))
    }

    /// Tracked changes as a stash-like commit, without touching files, index or refs.
    pub async fn snapshot_tracked_changes(&self) -> R<Option<String>> {
        let oid = self.out(&["stash", "create"]).await?;
        let oid = js::trim(&oid);
        Ok((!oid.is_empty()).then(|| oid.to_string()))
    }

    /// Which tracked files would conflict if `snapshot` (made on `base`) were applied to `target`.
    /// None when this git cannot predict merges.
    pub async fn predict_apply_conflicts(
        &self,
        base: &str,
        target: &str,
        snapshot: &str,
    ) -> R<Option<Vec<String>>> {
        for r in [base, target, snapshot] {
            assert_revision(r)?;
        }
        let mb = format!("--merge-base={base}");
        let args = [
            "merge-tree",
            "--write-tree",
            "--name-only",
            "--no-messages",
            &mb,
            target,
            snapshot,
        ];
        Ok(match self.ok_codes(&args, vec![1]).await {
            Ok((_, 0)) => Some(vec![]),
            Ok((out, _)) => Some(conflicted_paths(&out)),
            Err(_) => None,
        })
    }

    /// `predictMergeConflicts(ours, theirs, allowUnrelated)`.
    pub async fn predict_merge_conflicts(
        &self,
        ours: &str,
        theirs: &str,
        allow_unrelated: bool,
    ) -> R<Option<Vec<String>>> {
        assert_revision(ours)?;
        assert_revision(theirs)?;
        let mut args = vec!["merge-tree", "--write-tree", "--name-only", "--no-messages"];
        if allow_unrelated {
            args.push("--allow-unrelated-histories");
        }
        args.extend([ours, theirs]);
        Ok(match self.ok_codes(&args, vec![1]).await {
            Ok((_, 0)) => Some(vec![]),
            Ok((out, _)) => Some(conflicted_paths(&out)),
            Err(_) => None,
        })
    }

    /// Which of `paths` exist in the tree of `rev`.
    pub async fn paths_in_tree(&self, rev: &str, paths: &[String]) -> R<Vec<String>> {
        assert_revision(rev)?;
        let mut found = Vec::new();
        let safe: Vec<String> = paths
            .iter()
            .map(|p| sanitize_repo_path(p))
            .collect::<R<_>>()?;
        for chunk in safe.chunks(200) {
            let mut args = vec!["ls-tree", "-r", "--name-only", rev, "--"];
            args.extend(chunk.iter().map(String::as_str));
            for l in self
                .out(&args)
                .await?
                .split('\n')
                .map(js::trim)
                .filter(|l| !l.is_empty())
            {
                if !found.iter().any(|f: &String| f == l) {
                    found.push(l.to_string());
                }
            }
        }
        Ok(found)
    }

    /// Untracked files recorded in a stash (its third parent).
    pub async fn stash_untracked_paths(&self, oid: &str) -> R<Vec<String>> {
        assert_oid(oid)?;
        let third = format!("{oid}^3");
        let (out, code) = self
            .ok_codes(&["rev-parse", "--verify", "--quiet", &third], vec![1])
            .await?;
        let third = js::trim(&out);
        if code != 0 || third.is_empty() {
            return Ok(vec![]);
        }
        Ok(self
            .out(&["ls-tree", "-r", "--name-only", third])
            .await?
            .split('\n')
            .map(js::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect())
    }

    /// Creates a local branch tracking a remote branch and switches to it.
    pub async fn switch_to_new_tracking(&self, local: &str, remote_ref: &str) -> R<()> {
        if !is_valid_branch_name(local) {
            return Err(app(
                "invalid-branch",
                "Invalid Branch Name",
                format!("\"{local}\" is not a valid branch name."),
            ));
        }
        assert_revision(remote_ref)?;
        self.out(&["switch", "--track", "-c", local, remote_ref])
            .await?;
        Ok(())
    }

    /// Unstages everything; files stay exactly as they are.
    pub async fn unstage_all_keep_files(&self) -> R<()> {
        self.out(&["reset", "-q"]).await?;
        Ok(())
    }

    /// Removes exactly these untracked (not ignored) files.
    pub async fn clean_untracked(&self, paths: &[String]) -> R<()> {
        let safe: Vec<String> = paths
            .iter()
            .map(|p| sanitize_repo_path(p).map(|s| format!(":(literal){s}")))
            .collect::<R<_>>()?;
        for chunk in safe.chunks(200) {
            let mut args = vec!["clean", "-f", "-q", "--"];
            args.extend(chunk.iter().map(String::as_str));
            self.out(&args).await?;
        }
        Ok(())
    }

    pub async fn reset_hard_head(&self) -> R<()> {
        self.out(&["reset", "--hard", "-q", "HEAD"]).await?;
        Ok(())
    }

    /// Drops the saved original conflict states (gitbaba-conflicts.json).
    pub async fn clear_conflict_snapshots(&self) -> R<()> {
        let file = self.git_dir().await?.join("gitbaba-conflicts.json");
        let _ = std::fs::remove_file(file);
        Ok(())
    }

    /// `merge(oid, { message, allowUnrelated, prefer })`: true on conflicts.
    pub async fn merge_preferring(
        &self,
        oid: &str,
        message: Option<&str>,
        allow_unrelated: bool,
        prefer: Option<&str>,
    ) -> R<bool> {
        assert_oid(oid)?;
        let mut args = vec!["merge", "--no-edit", "--ff"];
        if allow_unrelated {
            args.push("--allow-unrelated-histories");
        }
        if let Some(p) = prefer {
            args.extend(["-X", p]);
        }
        if let Some(m) = message {
            args.extend(["-m", m]);
        }
        args.push(oid);
        self.conflicts_or(
            &args,
            RunOpts {
                timeout: Some(LONG_LOCAL_TIMEOUT),
                ..Default::default()
            },
        )
        .await
    }

    /// Squash and merge: all of `oid`'s changes as one new commit. True on conflicts.
    pub async fn squash_merge(
        &self,
        oid: &str,
        message: &str,
        allow_unrelated: bool,
        prefer: Option<&str>,
    ) -> R<bool> {
        assert_oid(oid)?;
        let mut args = vec!["merge", "--squash"];
        if allow_unrelated {
            args.push("--allow-unrelated-histories");
        }
        if let Some(p) = prefer {
            args.extend(["-X", p]);
        }
        args.push(oid);
        if self
            .conflicts_or(
                &args,
                RunOpts {
                    timeout: Some(LONG_LOCAL_TIMEOUT),
                    ..Default::default()
                },
            )
            .await?
        {
            return Ok(true);
        }
        // Nothing staged: the target already had every change.
        if js::trim(&self.out(&["diff", "--cached", "--name-only"]).await?).is_empty() {
            return Ok(false);
        }
        let opts = RunOpts {
            input: Some(message.to_string()),
            timeout: Some(Duration::from_secs(5 * 60)),
            ..Default::default()
        };
        self.git(&["commit", "--file=-", "--cleanup=whitespace"], opts)
            .await?;
        Ok(false)
    }

    /// Rebase and merge: replays `base..oid` (merges skipped) onto the current branch. True on conflicts.
    pub async fn replay_commits(&self, base: &str, oid: &str, prefer: Option<&str>) -> R<bool> {
        assert_oid(base)?;
        assert_oid(oid)?;
        let range = format!("{base}..{oid}");
        let out = self
            .out(&["rev-list", "--reverse", "--no-merges", &range])
            .await?;
        let list: Vec<&str> = out.split('\n').filter(|l| !l.is_empty()).collect();
        if list.is_empty() {
            return Ok(false);
        }
        let mut args = vec!["cherry-pick", "--allow-empty", "--keep-redundant-commits"];
        if let Some(p) = prefer {
            args.extend(["-X", p]);
        }
        args.extend(list);
        self.conflicts_or(
            &args,
            RunOpts {
                timeout: Some(LONG_LOCAL_TIMEOUT),
                ..Default::default()
            },
        )
        .await
    }

    /// Moves a branch that is not checked out to `new_oid`, only if it still points to `expected_old`.
    pub async fn update_branch_ref(
        &self,
        branch: &str,
        new_oid: &str,
        expected_old: &str,
    ) -> R<()> {
        if !is_valid_branch_name(branch) {
            return Err(app(
                "invalid-branch",
                "Invalid Branch Name",
                format!("\"{branch}\" is not a valid branch name."),
            ));
        }
        assert_oid(new_oid)?;
        assert_oid(expected_old)?;
        let r = format!("refs/heads/{branch}");
        self.out(&[
            "update-ref",
            "-m",
            "Git Baba: fast-forward to remote",
            &r,
            new_oid,
            expected_old,
        ])
        .await?;
        Ok(())
    }

    /// Where the remote (not the tracking ref) has a branch; None when it does not exist.
    pub async fn ls_remote_branch(
        &self,
        remote: &str,
        branch: &str,
        auth_env: Vec<(String, String)>,
        secrets: Vec<String>,
        transport_url: Option<&str>,
    ) -> R<Option<String>> {
        if !is_valid_remote_name(remote) {
            return Err(invalid_remote());
        }
        if !is_valid_branch_name(branch) {
            return Err(invalid_branch());
        }
        check_transport(transport_url)?;
        let r = format!("refs/heads/{branch}");
        let opts = RunOpts {
            env: auth_env,
            secrets,
            timeout: Some(NETWORK_TIMEOUT),
            ..Default::default()
        };
        let out = self
            .git(
                &[
                    "ls-remote",
                    "--heads",
                    "--",
                    transport_url.unwrap_or(remote),
                    &r,
                ],
                opts,
            )
            .await?;
        let tail = format!("\trefs/heads/{branch}");
        Ok(out
            .split('\n')
            .find(|l| js::trim(l).ends_with(&tail))
            .map(|l| js::trim(l.split('\t').next().unwrap_or("")).to_string()))
    }

    /// Deletes refs/heads/<branch> on the remote and drops the tracking ref.
    pub async fn delete_remote_branch(
        &self,
        remote: &str,
        branch: &str,
        auth_env: Vec<(String, String)>,
        secrets: Vec<String>,
        transport_url: Option<&str>,
    ) -> R<()> {
        if !is_valid_remote_name(remote) {
            return Err(invalid_remote());
        }
        if !is_valid_branch_name(branch) {
            return Err(invalid_branch());
        }
        check_transport(transport_url)?;
        let spec = format!(":refs/heads/{branch}");
        let opts = RunOpts {
            env: auth_env,
            secrets,
            timeout: Some(NETWORK_TIMEOUT),
            ..Default::default()
        };
        self.git(
            &[
                "push",
                "--porcelain",
                "--",
                transport_url.unwrap_or(remote),
                &spec,
            ],
            opts,
        )
        .await?;
        self.drop_tracking_ref(remote, branch).await;
        Ok(())
    }

    /// Removes a stale remote-tracking ref; never fails.
    pub async fn drop_tracking_ref(&self, remote: &str, branch: &str) {
        if !is_valid_remote_name(remote) || !is_valid_branch_name(branch) {
            return;
        }
        let r = format!("refs/remotes/{remote}/{branch}");
        let _ = self.ok_codes(&["update-ref", "-d", &r], vec![1]).await;
    }

    /// The remote's default branch as last fetched (refs/remotes/<remote>/HEAD).
    pub async fn remote_default_branch(&self, remote: &str) -> R<Option<String>> {
        if !is_valid_remote_name(remote) {
            return Ok(None);
        }
        let r = format!("refs/remotes/{remote}/HEAD");
        let (out, code) = self
            .ok_codes(&["symbolic-ref", "--quiet", "--short", &r], vec![1, 128])
            .await?;
        let v = if code == 0 { js::trim(&out) } else { "" };
        Ok(v.strip_prefix(&format!("{remote}/")).map(str::to_string))
    }

    /// Commits reachable from `rev` that no other branch, tag or remote ref (except `excluding`) has.
    pub async fn unique_commit_count(&self, rev: &str, excluding: &[String]) -> R<u64> {
        assert_revision(rev)?;
        for r in excluding {
            assert_revision(r)?;
        }
        let ex: Vec<String> = excluding.iter().map(|r| format!("--exclude={r}")).collect();
        let mut args = vec!["rev-list", "--count", rev, "--not"];
        args.extend(ex.iter().map(String::as_str));
        args.push("--all");
        // `Number(out) || 0`
        let n = js::number(js::trim(&self.out(&args).await?));
        Ok(if n.is_finite() && n > 0.0 {
            n as u64
        } else {
            0
        })
    }

    /// The repository's worktrees: path, branch, and whether git could prune it (folder gone).
    pub async fn worktree_entries(&self) -> Vec<WorktreeEntry> {
        let out = self
            .out(&["worktree", "list", "--porcelain"])
            .await
            .unwrap_or_default();
        out.split("\n\n")
            .map(js::trim)
            .filter(|b| !b.is_empty())
            .map(|b| {
                let lines: Vec<&str> = b.split('\n').collect();
                let get = |k: &str| {
                    lines
                        .iter()
                        .find_map(|l| l.strip_prefix(&format!("{k} ")).map(str::to_string))
                };
                let has = |k: &str| {
                    lines
                        .iter()
                        .any(|l| *l == k || l.starts_with(&format!("{k} ")))
                };
                let path = get("worktree").unwrap_or_default();
                let bare = has("bare");
                let exists = std::path::Path::new(&path).exists();
                WorktreeEntry {
                    branch: get("branch").map(|b| {
                        b.strip_prefix("refs/heads/")
                            .map(str::to_string)
                            .unwrap_or(b)
                    }),
                    prunable: has("prunable") || (!bare && !exists),
                    path,
                }
            })
            .collect()
    }
}
