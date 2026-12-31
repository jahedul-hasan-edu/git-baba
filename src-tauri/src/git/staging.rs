//! Staging writes from src/main/git/GitService.ts. Callers hold the repository's lock
//! (taken at the front door, see locks.rs).

use super::history::{sanitize_repo_path, R};
use super::runner::RunOpts;
use super::service::GitService;

impl GitService {
    pub async fn stage(&self, paths: &[String]) -> R<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let clean = paths
            .iter()
            .map(|p| sanitize_repo_path(p))
            .collect::<R<Vec<_>>>()?;
        let mut args = vec!["add", "--"];
        args.extend(clean.iter().map(String::as_str));
        self.git(&args, RunOpts::default()).await?;
        Ok(())
    }

    pub async fn stage_all(&self) -> R<()> {
        self.git(&["add", "--all"], RunOpts::default()).await?;
        Ok(())
    }

    pub async fn unstage(&self, paths: &[String]) -> R<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let clean = paths
            .iter()
            .map(|p| sanitize_repo_path(p))
            .collect::<R<Vec<_>>>()?;
        let mut args = if self.has_head().await {
            vec!["restore", "--staged", "--"]
        } else {
            vec!["rm", "--cached", "-r", "-q", "--"]
        };
        args.extend(clean.iter().map(String::as_str));
        self.git(&args, RunOpts::default()).await?;
        Ok(())
    }

    pub async fn unstage_all(&self) -> R<()> {
        let args: &[&str] = if self.has_head().await {
            &["restore", "--staged", "--", "."]
        } else {
            &["rm", "--cached", "-r", "-q", "--", "."]
        };
        self.git(args, RunOpts::default()).await?;
        Ok(())
    }
}

use super::history::{app, resolve_inside_repo, HistoryError};
use super::partial_patch::{build_partial_patch, Pick};
use crate::ported::common::Friendly;
use std::collections::HashMap;
use std::path::Path;

const SAFE_DIFF: [&str; 3] = ["--no-ext-diff", "--no-textconv", "--no-color"];

fn io_err(e: std::io::Error) -> super::history::HistoryError {
    super::history::HistoryError::Git(super::runner::GitError::unexpected(e.to_string()))
}

/// Copies a file of the working copy to `backup_dir`, before it is `done` ("discarded", "deleted").
/// False when there is no file to copy; an error when there is one and the copy failed.
pub fn back_up(root: &Path, parts: &[String], backup_dir: &Path, done: &str) -> R<bool> {
    let join = |dir: &Path| parts.iter().fold(dir.to_path_buf(), |a, s| a.join(s));
    let src = join(root);
    let copy = || -> std::io::Result<bool> {
        match std::fs::metadata(&src) {
            Ok(m) if m.is_file() => {}
            Ok(_) => return Ok(false),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            // Its folder was replaced by a file.
            Err(_) if src.parent().is_some_and(|d| !d.is_dir()) => return Ok(false),
            Err(e) => return Err(e),
        }
        let dest = join(backup_dir);
        if let Some(dir) = dest.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::copy(&src, &dest)?;
        Ok(true)
    };
    copy().map_err(|e| {
        let mut f = Friendly {
            code: "backup-failed",
            title: "Backup Failed".into(),
            message: format!(
                "{} could not be copied to the app's data folder, so nothing was {done}.",
                parts.join("/")
            ),
            ..Default::default()
        };
        f.extra.insert("technical".into(), e.to_string().into());
        HistoryError::App(f)
    })
}

impl GitService {
    /// Discards working-tree changes; a copy of every affected file goes to `backup_dir` first.
    /// Nothing is discarded when one of them can't be copied.
    pub async fn discard(&self, paths: &[String], backup_dir: &Path) -> R<f64> {
        let clean = paths
            .iter()
            .map(|p| sanitize_repo_path(p))
            .collect::<R<Vec<_>>>()?;
        let status = self.status().await?;
        let untracked: std::collections::HashSet<&str> = status
            .status
            .untracked
            .iter()
            .filter_map(|f| f.path.as_deref())
            .collect();
        let tracked: Vec<&str> = clean
            .iter()
            .map(String::as_str)
            .filter(|p| !untracked.contains(p))
            .collect();
        let removed: Vec<&str> = clean
            .iter()
            .map(String::as_str)
            .filter(|p| untracked.contains(p))
            .collect();
        let mut backed_up = 0.0;
        for p in &clean {
            let parts = resolve_inside_repo(p)?;
            if back_up(self.root(), &parts, backup_dir, "discarded")? {
                backed_up += 1.0;
            }
        }
        if !tracked.is_empty() {
            let mut args = vec!["restore", "--worktree", "--"];
            args.extend(tracked);
            self.git(&args, RunOpts::default()).await?;
        }
        for p in removed {
            let full = resolve_inside_repo(p)?
                .iter()
                .fold(self.root().to_path_buf(), |a, s| a.join(s));
            match std::fs::remove_file(&full) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(io_err(e)),
                _ => {}
            }
        }
        Ok(backed_up)
    }

    /// Stages, unstages or discards only some hunks / lines of one file. Returns the changed-line count.
    pub async fn apply_selection(
        &self,
        rel: &str,
        action: &str,
        selection: &[(usize, Option<Vec<usize>>)],
        backup_file: Option<&Path>,
    ) -> R<usize> {
        let p = sanitize_repo_path(rel)?;
        let cached = action == "unstage";
        let mut args = vec!["diff"];
        args.extend(SAFE_DIFF);
        args.extend(["--no-renames", "-U3"]);
        if cached {
            args.push("--cached");
        }
        args.extend(["--", p.as_str()]);
        let raw = self.out(&args).await?;
        if crate::js::trim(&raw).is_empty() {
            let area = if cached { "staged" } else { "unstaged" };
            return Err(app(
                "stale",
                "Nothing to Apply",
                format!("{p} has no {area} changes any more. Refresh and try again."),
            ));
        }
        if raw
            .split('\n')
            .any(|l| l.starts_with("Binary files ") || l.starts_with("GIT binary patch"))
        {
            return Err(app(
                "binary",
                "Binary File",
                "Parts of a binary file cannot be staged separately — stage the whole file.",
            ));
        }
        let mut sel = HashMap::new();
        for (hunk, lines) in selection {
            let pick = match lines {
                Some(l) => Pick::Lines(l.iter().copied().collect()),
                None => Pick::All,
            };
            sel.insert(*hunk, pick);
        }
        let reverse = action != "stage";
        let Some(patch) = build_partial_patch(&raw, &sel, reverse) else {
            return Err(app(
                "empty-selection",
                "Nothing Selected",
                "Select at least one changed line.",
            ));
        };
        // /^[+-](?![+-]{2} )/: a changed line, not a "--- " / "+++ " header.
        let count = patch
            .split('\n')
            .filter(|l| {
                let b = l.as_bytes();
                matches!(b.first(), Some(b'+' | b'-'))
                    && !(b.len() >= 4
                        && matches!(b[1], b'+' | b'-')
                        && matches!(b[2], b'+' | b'-')
                        && b[3] == b' ')
            })
            .count();
        if action == "discard" {
            if let Some(file) = backup_file {
                if let Some(dir) = file.parent() {
                    std::fs::create_dir_all(dir).map_err(io_err)?;
                }
                std::fs::write(file, &patch).map_err(io_err)?;
            }
        }
        let mut args = vec!["apply", "--recount", "--whitespace=nowarn"];
        if action != "discard" {
            args.push("--cached");
        }
        if reverse {
            args.push("-R");
        }
        args.push("-");
        self.git(
            &args,
            RunOpts {
                input: Some(patch),
                ..Default::default()
            },
        )
        .await?;
        Ok(count)
    }
}

impl GitService {
    pub async fn stash_push(&self, message: &str, include_untracked: bool) -> R<()> {
        let mut args = vec!["stash", "push"];
        if include_untracked {
            args.push("--include-untracked");
        }
        if !message.is_empty() {
            args.extend(["-m", message]);
        }
        self.git(&args, RunOpts::default()).await?;
        Ok(())
    }

    pub async fn stash_apply(&self, index: i64, pop: bool) -> R<()> {
        let at = format!("stash@{{{index}}}");
        self.git(
            &["stash", if pop { "pop" } else { "apply" }, &at],
            RunOpts::default(),
        )
        .await?;
        Ok(())
    }

    pub async fn stash_drop(&self, index: i64) -> R<()> {
        let at = format!("stash@{{{index}}}");
        self.git(&["stash", "drop", &at], RunOpts::default())
            .await?;
        Ok(())
    }
}
