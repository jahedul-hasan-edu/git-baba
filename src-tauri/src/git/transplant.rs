//! Transplant (src/main/git/GitService.ts): bring only a branch's own commits, or chosen parts of
//! its changes, onto another branch — into a new branch made from the target, or directly onto the
//! local target (whose old tip is backed up first).

use super::branches::is_valid_branch_name;
use super::history::{
    app, assert_oid, assert_revision, sanitize_repo_path, HistoryError, EMPTY_TREE, R,
};
use super::parsers::{parse_graph_log, GRAPH_FORMAT};
use super::partial_patch::{build_partial_patch, Pick};
use super::runner::RunOpts;
use super::service::GitService;
use crate::js;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};

const SAFE_DIFF: [&str; 3] = ["--no-ext-diff", "--no-textconv", "--no-color"];

/// One file of a `transplantPick` selection: whole, or some hunks (and lines of them).
pub struct PickFile {
    pub path: String,
    pub old_path: Option<String>,
    pub hunks: Option<Vec<(usize, Option<Vec<usize>>)>>,
}

pub struct Transplant {
    pub target: String,
    pub into_new_branch: bool,
    pub new_branch: Option<String>,
    pub expected_target: String,
    pub return_to_current: bool,
}

fn count(out: &str) -> f64 {
    let n = js::number(js::trim(out));
    if n.is_nan() || n == 0.0 {
        0.0
    } else {
        n
    }
}

/// `new Date().toISOString().replace(/[-:.TZ]/g, '').slice(0, 14)`.
fn stamp() -> String {
    let iso = super::service::iso_millis(std::time::SystemTime::now());
    iso.chars()
        .filter(|c| !matches!(c, '-' | ':' | '.' | 'T' | 'Z'))
        .take(14)
        .collect()
}

impl GitService {
    /// What `source` adds on top of `base`, and how it would land on `target`.
    pub async fn transplant_preview(&self, source: &str, base: &str, target: &str) -> R<Value> {
        for r in [source, base, target] {
            assert_revision(r)?;
        }
        let source_oid = self.try_rev_parse(&format!("{source}^{{commit}}")).await;
        let base_oid = self.try_rev_parse(&format!("{base}^{{commit}}")).await;
        let target_oid = self.try_rev_parse(&format!("{target}^{{commit}}")).await;
        let (Some(s), Some(b), Some(t)) =
            (source_oid.clone(), base_oid.clone(), target_oid.clone())
        else {
            let missing = if source_oid.is_none() {
                source
            } else if base_oid.is_none() {
                base
            } else {
                target
            };
            return Err(app(
                "invalid-revision",
                "Branch Not Found",
                format!("{missing} does not exist."),
            ));
        };
        let not_base = format!("^{b}");
        let format = format!("--format={GRAPH_FORMAT}");
        let own = parse_graph_log(
            &self
                .out(&[
                    "log",
                    "--reverse",
                    "--no-merges",
                    "--decorate=short",
                    &format,
                    "--max-count=500",
                    &s,
                    &not_base,
                    "--",
                ])
                .await?,
        );
        let merges = count(
            &self
                .out(&["rev-list", "--count", "--merges", &s, &not_base, "--"])
                .await?,
        );
        // "git cherry": '-' marks a commit whose change is already in the target.
        let cherry = self.out(&["cherry", &t, &s, &b]).await.unwrap_or_default();
        let in_target: HashSet<String> = cherry
            .split('\n')
            .filter_map(|l| l.strip_prefix("- "))
            .map(|l| js::trim(l).to_string())
            .collect();
        let mut files_of: HashMap<String, Vec<String>> = HashMap::new();
        if !own.is_empty() {
            let out = self
                .out(&[
                    "log",
                    "--no-merges",
                    "--format=%x1e%H",
                    "--name-only",
                    &s,
                    &not_base,
                    "--",
                ])
                .await?;
            for rec in out.split('\u{1e}').filter(|r| !r.is_empty()) {
                let mut parts = rec.split('\n').map(js::trim).filter(|x| !x.is_empty());
                if let Some(h) = parts.next() {
                    files_of.insert(h.to_string(), parts.map(str::to_string).collect());
                }
            }
        }
        let not_target = format!("^{t}");
        let left_behind = count(
            &self
                .out(&["rev-list", "--count", &b, &not_target, "--"])
                .await?,
        );
        let st = self.status().await?;
        // The source's last name part (`origin/feature/x` → x), and the target's.
        let stripped = regex::Regex::new(r"^[^/]+/(.*/.*)$").unwrap();
        let src_name = match stripped.captures(source) {
            Some(c) => c[1].to_string(),
            None => source.to_string(),
        };
        let leaf = src_name.rsplit('/').next().unwrap_or("changes");
        let tleaf = target.rsplit('/').next().unwrap_or("target");
        let mut all_files: BTreeSet<String> = BTreeSet::new();
        let commits: Vec<Value> = own
            .iter()
            .map(|c| {
                let h = c.hash.clone().unwrap_or_default();
                let files = files_of.get(&h).cloned().unwrap_or_default();
                all_files.extend(files.iter().cloned());
                let mut v = serde_json::to_value(c).unwrap_or(Value::Null);
                v["alreadyInTarget"] = json!(in_target.contains(&h));
                v["files"] = json!(files);
                v
            })
            .collect();
        let rs = &st.status;
        Ok(json!({
            "source": source, "base": base, "target": target,
            "sourceOid": s, "targetOid": t,
            "commits": commits,
            "mergesSkipped": merges,
            "leftBehind": left_behind,
            "files": all_files.into_iter().collect::<Vec<_>>(),
            "suggestedBranch": format!("{leaf}-to-{tleaf}"),
            "currentBranch": rs.branch,
            "dirty": rs.staged.len() + rs.unstaged.len() + rs.conflicted.len(),
            "operation": st.operation,
        }))
    }

    /// Checks shared by both transplants, then the branch to apply on (switched to), the branch
    /// that was checked out before, and the backup of the target's old tip.
    async fn transplant_start(
        &self,
        o: &Transplant,
    ) -> R<(String, Option<String>, Option<String>, String)> {
        let st = self.status().await?;
        if let Some(op) = st.operation {
            return Err(HistoryError::App(crate::ported::common::Friendly {
                code: "operation-in-progress",
                title: "Finish the Current Operation".into(),
                message: format!("A {op} is in progress. Continue or abort it first."),
                actions: vec!["resolve-conflicts"],
                ..Default::default()
            }));
        }
        let rs = &st.status;
        Ok((String::new(), rs.branch.clone(), None, {
            let dirty = rs.staged.len() + rs.unstaged.len() + rs.conflicted.len();
            if dirty > 0 {
                return Err(app(
                    "local-changes",
                    "Uncommitted Changes",
                    "Commit or stash your changes first — the transplant needs to switch branches.",
                ));
            }
            let target_oid = self
                .try_rev_parse(&format!("{}^{{commit}}", o.target))
                .await;
            if target_oid.as_deref() != Some(o.expected_target.as_str()) {
                return Err(app(
                    "stale",
                    "The Target Moved",
                    format!("{} changed since the preview. Review it again.", o.target),
                ));
            }
            target_oid.unwrap_or_default()
        }))
    }

    /// Switches to where the changes go: a new branch from the target, or the target (backed up).
    async fn transplant_switch(
        &self,
        o: &Transplant,
        from: Option<&str>,
        target_oid: &str,
    ) -> R<(String, Option<String>)> {
        if o.into_new_branch {
            let branch = js::trim(o.new_branch.as_deref().unwrap_or("")).to_string();
            if !is_valid_branch_name(&branch) {
                return Err(app(
                    "invalid-branch",
                    "Invalid Branch Name",
                    format!("\"{branch}\" is not a valid branch name."),
                ));
            }
            if self
                .try_rev_parse(&format!("refs/heads/{branch}"))
                .await
                .is_some()
            {
                return Err(app(
                    "branch-exists",
                    "Branch Exists",
                    format!("A branch named {branch} already exists."),
                ));
            }
            self.out(&["switch", "-c", &branch, "--no-track", target_oid])
                .await?;
            Ok((branch, None))
        } else {
            let branch = o.target.clone();
            if !is_valid_branch_name(&branch)
                || self
                    .try_rev_parse(&format!("refs/heads/{branch}"))
                    .await
                    .is_none()
            {
                return Err(app(
                    "invalid-branch",
                    "Local Branch Needed",
                    format!("Apply directly only onto a local branch. {branch} is not one — use “new branch” instead."),
                ));
            }
            let backup = format!("refs/gitbaba/backups/transplant-{}", stamp());
            self.out(&[
                "update-ref",
                "-m",
                "Git Baba: before transplant",
                &backup,
                target_oid,
            ])
            .await?;
            if from != Some(branch.as_str()) {
                self.out(&["switch", &branch]).await?;
            }
            Ok((branch, Some(backup)))
        }
    }

    async fn conflicted_paths(&self) -> R<Vec<String>> {
        Ok(self
            .status()
            .await?
            .status
            .conflicted
            .iter()
            .filter_map(|f| f.path.clone())
            .collect())
    }

    /// Replays the chosen commits onto the target with cherry-pick -x.
    pub async fn transplant(&self, o: &Transplant, commits: &[String]) -> R<Value> {
        assert_revision(&o.target)?;
        assert_oid(&o.expected_target)?;
        if commits.is_empty() {
            return Err(app(
                "empty-selection",
                "Nothing Selected",
                "Choose at least one commit to bring over.",
            ));
        }
        for c in commits {
            assert_oid(c)?;
        }
        let (_, from, _, target_oid) = self.transplant_start(o).await?;
        let (branch, backup) = self
            .transplant_switch(o, from.as_deref(), &target_oid)
            .await?;
        let mut applied = 0;
        for c in commits {
            match self.out(&["cherry-pick", "-x", "--allow-empty", c]).await {
                Ok(_) => applied += 1,
                Err(e) => {
                    let conflicted = self.conflicted_paths().await?;
                    if conflicted.is_empty() {
                        return Err(HistoryError::Git(e));
                    }
                    let rest = commits.len() as i64 - applied - 1;
                    return Ok(json!({
                        "outcome": "conflicts", "branch": branch, "applied": applied, "conflicted": conflicted,
                        "newOid": self.try_rev_parse("HEAD").await, "returnedTo": null, "backupRef": backup,
                        "message": format!(
                            "Stopped at commit {} of {} on a conflict. Resolve it and continue — the rest{} must then be cherry-picked from Git History.",
                            applied + 1,
                            commits.len(),
                            if rest > 0 { format!(" ({rest} more)") } else { String::new() }
                        ),
                    }));
                }
            }
        }
        let new_oid = self.try_rev_parse("HEAD").await;
        let returned = self.return_to(o, from.as_deref(), &branch).await?;
        Ok(json!({
            "outcome": "done", "branch": branch, "applied": applied, "conflicted": [], "newOid": new_oid,
            "returnedTo": returned, "backupRef": backup,
            "message": format!("{applied} commit(s) brought onto {branch}."),
        }))
    }

    async fn return_to(
        &self,
        o: &Transplant,
        from: Option<&str>,
        branch: &str,
    ) -> R<Option<String>> {
        match from {
            Some(f) if o.return_to_current && !f.is_empty() && f != branch => {
                self.out(&["switch", f]).await?;
                Ok(Some(f.to_string()))
            }
            _ => Ok(None),
        }
    }

    /// Brings only chosen files / hunks / lines of `source`'s own changes onto the target as ONE commit.
    pub async fn transplant_pick(
        &self,
        o: &Transplant,
        source: &str,
        base: &str,
        message: &str,
        selection: &[PickFile],
    ) -> R<Value> {
        for r in [source, base, o.target.as_str()] {
            assert_revision(r)?;
        }
        assert_oid(&o.expected_target)?;
        if selection.is_empty() {
            return Err(app(
                "empty-selection",
                "Nothing Selected",
                "Choose at least one file or line to bring over.",
            ));
        }
        if js::trim(message).is_empty() {
            return Err(app(
                "no-message",
                "Commit Message Needed",
                "Write a message for the new commit.",
            ));
        }
        let source_oid = self.try_rev_parse(&format!("{source}^{{commit}}")).await;
        let base_oid = self.try_rev_parse(&format!("{base}^{{commit}}")).await;
        let (Some(s), Some(b)) = (source_oid.clone(), base_oid) else {
            let missing = if source_oid.is_none() { source } else { base };
            return Err(app(
                "invalid-revision",
                "Branch Not Found",
                format!("{missing} does not exist."),
            ));
        };
        let from = self
            .merge_base(&b, &s)
            .await?
            .unwrap_or_else(|| EMPTY_TREE.to_string());

        // One patch from the selected parts, before touching any branch.
        let mut parts: Vec<String> = Vec::new();
        for f in selection {
            let mut paths = vec![sanitize_repo_path(&f.path)?];
            if let Some(op) = &f.old_path {
                paths.push(sanitize_repo_path(op)?);
            }
            let diff = |binary: bool| {
                let mut args: Vec<&str> = vec!["diff"];
                args.extend(SAFE_DIFF);
                args.push("--no-renames");
                args.push(if binary { "--binary" } else { "-U3" });
                args.push(&from);
                args.push(&s);
                args.push("--");
                args.extend(paths.iter().map(String::as_str));
                args.into_iter().map(str::to_string).collect::<Vec<_>>()
            };
            let a = diff(false);
            let mut raw = self
                .out(&a.iter().map(String::as_str).collect::<Vec<_>>())
                .await?;
            if js::trim(&raw).is_empty() {
                continue;
            }
            let binary = raw.split('\n').any(|l| l.starts_with("Binary files "));
            if binary || f.hunks.is_none() || f.old_path.is_some() {
                if binary {
                    let a = diff(true);
                    raw = self
                        .out(&a.iter().map(String::as_str).collect::<Vec<_>>())
                        .await?;
                }
                if !raw.ends_with('\n') {
                    raw.push('\n');
                }
                parts.push(raw);
                continue;
            }
            let mut sel: HashMap<usize, Pick> = HashMap::new();
            for (h, lines) in f.hunks.as_deref().unwrap_or(&[]) {
                sel.insert(
                    *h,
                    match lines {
                        Some(l) => Pick::Lines(l.iter().copied().collect()),
                        None => Pick::All,
                    },
                );
            }
            if let Some(p) = build_partial_patch(&raw, &sel, false) {
                parts.push(p);
            }
        }
        if parts.is_empty() {
            return Err(app(
                "empty-selection",
                "Nothing Selected",
                "The selection contains no changes.",
            ));
        }
        let patch = parts.concat();

        let (_, from0, _, target_oid) = self.transplant_start(o).await.map_err(|e| match e {
            HistoryError::App(mut f) if f.code == "local-changes" => {
                f.message =
                    "Commit or stash your changes first — this needs to switch branches.".into();
                HistoryError::App(f)
            }
            e => e,
        })?;
        let (branch, backup) = self
            .transplant_switch(o, from0.as_deref(), &target_oid)
            .await?;
        let (_, code) = self
            .git_full(
                &[
                    "apply",
                    "--index",
                    "--3way",
                    "--recount",
                    "--whitespace=nowarn",
                    "-",
                ],
                RunOpts {
                    input: Some(patch),
                    ok_exit_codes: vec![1],
                    ..Default::default()
                },
            )
            .await?;
        let now = self.status().await?;
        if code != 0 || !now.status.conflicted.is_empty() {
            return Ok(json!({
                "outcome": "conflicts", "branch": branch, "applied": 0,
                "conflicted": now.status.conflicted.iter().filter_map(|f| f.path.clone()).collect::<Vec<_>>(),
                "newOid": self.try_rev_parse("HEAD").await, "returnedTo": null, "backupRef": backup,
                "message": format!("The selected changes do not fit {} cleanly. Resolve the conflicted file(s) on {branch}, then commit them in Changes.", o.target),
            }));
        }
        if now.status.staged.is_empty() {
            return Err(app(
                "nothing-to-commit",
                "Already There",
                format!("{} already contains the selected changes.", o.target),
            ));
        }
        let note = format!("(changes picked from {source} @ {})", &s[..12.min(s.len())]);
        self.out(&["commit", "-q", "-m", js::trim(message), "-m", &note])
            .await?;
        let new_oid = self.try_rev_parse("HEAD").await;
        let returned = self.return_to(o, from0.as_deref(), &branch).await?;
        Ok(json!({
            "outcome": "done", "branch": branch, "applied": 1, "conflicted": [], "newOid": new_oid,
            "returnedTo": returned, "backupRef": backup,
            "message": format!("Selected changes from {source} committed onto {branch}."),
        }))
    }
}
