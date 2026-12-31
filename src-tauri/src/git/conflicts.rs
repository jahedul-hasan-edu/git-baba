//! Conflict resolution (GitService.ts "Conflicts" and "Conflict snapshots"; shared/conflicts.ts):
//! reading a conflicted file, writing or taking a side, marking resolved, undoing that from a
//! saved snapshot, and continuing or aborting the operation.

use super::history::{app, resolve_inside_repo, sanitize_repo_path, HistoryError, R};
use super::parsers::looks_binary;
use super::runner::{run_git_full, RunOpts};
use super::service::GitService;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Map, Value};

// JS `.` stops at line terminators.
static START: Lazy<Regex> = Lazy::new(|| Regex::new(r"^<{7}(?: [^\n\r  ]*)?$").unwrap());
static BASE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\|{7}(?: [^\n\r  ]*)?$").unwrap());
static SEP: Lazy<Regex> = Lazy::new(|| Regex::new(r"^={7}$").unwrap());
static END: Lazy<Regex> = Lazy::new(|| Regex::new(r"^>{7}(?: [^\n\r  ]*)?$").unwrap());

fn strip_eol(line: &str) -> &str {
    line.strip_suffix("\r\n")
        .or_else(|| line.strip_suffix('\n'))
        .unwrap_or(line)
}

/// `hasConflictMarkers`: at least one well-formed <<<<<<< … ======= … >>>>>>> block.
pub fn has_conflict_markers(text: &str) -> bool {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut i = 0;
    while i < lines.len() {
        if !START.is_match(strip_eol(lines[i])) {
            i += 1;
            continue;
        }
        let mut phase = 0; // 0 ours, 1 base, 2 theirs
        for l in &lines[i + 1..] {
            let l = strip_eol(l);
            if phase == 0 && BASE.is_match(l) {
                phase = 1;
                continue;
            }
            if phase < 2 && SEP.is_match(l) {
                phase = 2;
                continue;
            }
            if phase == 2 && END.is_match(l) {
                return true;
            }
            if START.is_match(l) {
                break;
            }
        }
        i += 1;
    }
    false
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

pub fn explain_conflict_code(code: &str, op: Option<&str>) -> String {
    let rebase = op == Some("rebase");
    let local = if rebase {
        "the branch you are rebasing onto"
    } else {
        "your current branch"
    };
    let incoming = if rebase {
        "your commit being replayed"
    } else {
        "the incoming branch"
    };
    match code {
        "UU" => format!("Both {local} and {incoming} changed the same lines of this file."),
        "AA" => "This file was added on both sides with different content.".into(),
        "DU" => format!(
            "{} deleted this file, but {incoming} modified it.",
            capitalize(local)
        ),
        "UD" => format!(
            "{} deleted this file, but {local} modified it.",
            capitalize(incoming)
        ),
        "AU" => format!(
            "{} added this file and {incoming} changed it in an incompatible way.",
            capitalize(local)
        ),
        "UA" => format!(
            "{} added this file and {local} changed it in an incompatible way.",
            capitalize(incoming)
        ),
        "DD" => "Both sides deleted (or renamed) this file differently.".into(),
        _ => "Git could not combine the changes to this file automatically.".into(),
    }
}

fn not_conflicted(what: &str) -> HistoryError {
    app(
        "not-conflicted",
        "File Is Not Conflicted",
        format!("Only conflicted files can be {what} here."),
    )
}

/// What a conflicted file is about to be replaced with.
pub enum Resolution<'a> {
    Text(&'a str),
    /// "ours" or "theirs", as Git has it.
    Side(&'a str),
}

impl GitService {
    fn full_path(&self, p: &str) -> R<std::path::PathBuf> {
        let parts = resolve_inside_repo(p)?;
        Ok(parts
            .iter()
            .fold(self.root().to_path_buf(), |acc, s| acc.join(s)))
    }

    /// The conflict code of `p` when it is unmerged.
    async fn conflict_entry(&self, p: &str) -> R<Option<String>> {
        let st = self.status().await?.status;
        Ok(st
            .conflicted
            .iter()
            .find(|c| c.path.as_deref() == Some(p))
            .map(|c| c.conflict_code.clone().unwrap_or_default()))
    }

    pub async fn conflict_file(&self, rel: &str) -> R<Value> {
        let p = sanitize_repo_path(rel)?;
        let status = self.status().await?;
        let code = status
            .status
            .conflicted
            .iter()
            .find(|c| c.path.as_deref() == Some(p.as_str()))
            .and_then(|c| c.conflict_code.clone())
            .unwrap_or_default();
        let op = status.operation;
        let mut not_utf8 = false;
        let (content, binary) = match tokio::fs::read(self.full_path(&p)?).await {
            Ok(buf) if looks_binary(&buf) => (String::new(), true),
            Ok(buf) => {
                not_utf8 = std::str::from_utf8(&buf).is_err();
                (String::from_utf8_lossy(&buf).into_owned(), false)
            }
            Err(_) => (String::new(), false),
        };
        let rebase = op == Some("rebase");
        let mut file = json!({
            "path": p, "hasMarkers": !binary && has_conflict_markers(&content), "content": content,
            "binary": binary, "conflictCode": code, "explanation": explain_conflict_code(&code, op),
            "oursLabel": if rebase { "Current (upstream you are rebasing onto)" } else { "Current (your branch)" },
            "theirsLabel": if rebase { "Incoming (your commit being replayed)" } else { "Incoming (remote/other branch)" },
        });
        // The text has lost letters: good enough to show, never to save.
        if not_utf8 {
            file["notUtf8"] = json!(true);
        }
        Ok(file)
    }

    /// Whether `with` would replace a change another program made to a conflicted file, which was shown as
    /// `original`. False when saving is refused anyway: the file is not conflicted, or not UTF-8.
    pub async fn replaces_outside_change(
        &self,
        rel: &str,
        original: &str,
        with: Resolution<'_>,
    ) -> R<bool> {
        let p = sanitize_repo_path(rel)?;
        let Ok(now) = tokio::fs::read(self.full_path(&p)?).await else {
            return Ok(false);
        };
        let lines = |s: &str| s.replace("\r\n", "\n");
        let text = lines(&String::from_utf8_lossy(&now));
        let as_shown = text == lines(original);
        let markers = has_conflict_markers(&text);
        // Usually nothing changed, and Git isn't needed to see that.
        let unchanged = match with {
            Resolution::Text(new) => {
                as_shown || text == lines(new) || std::str::from_utf8(&now).is_err()
            }
            Resolution::Side(_) => as_shown && markers,
        };
        if unchanged {
            return Ok(false);
        }
        let stages = self.conflict_stages(&p).await?;
        let Resolution::Side(side) = with else {
            return Ok(!stages.is_empty());
        };
        // A whole side is taken without showing the text, so only what Git left there may go unasked: its
        // markers or one of the sides. Anything else was written by another program, even before it was read.
        let hash = self.out(&["hash-object", "--", &p]).await.ok();
        let hash = hash.as_deref().map(crate::js::trim);
        let is = |stage: i64| {
            stages
                .iter()
                .any(|s| s["stage"] == stage && hash.is_some() && s["oid"].as_str() == hash)
        };
        let taken = if side == "ours" { 2 } else { 3 };
        let from_git = is(2) || is(3) || markers;
        Ok(!stages.is_empty() && !is(taken) && !(from_git && (as_shown || looks_binary(&now))))
    }

    /// Writes resolved content for a conflicted file. Never stages it. Refuses a file that is not UTF-8:
    /// its text was shown with the unreadable letters replaced, and saving would replace them in the file.
    pub async fn write_resolution(&self, rel: &str, content: &str) -> R<()> {
        let p = sanitize_repo_path(rel)?;
        if self.conflict_entry(&p).await?.is_none() {
            return Err(not_conflicted("edited"));
        }
        let full = self.full_path(&p)?;
        if tokio::fs::read(&full)
            .await
            .is_ok_and(|b| std::str::from_utf8(&b).is_err())
        {
            return Err(app(
                "not-utf8",
                "Not UTF-8 Text",
                format!("{p} is not UTF-8 text, so saving it here would damage it. Keep one side, or resolve it in your editor and stage it."),
            ));
        }
        tokio::fs::write(full, content)
            .await
            .map_err(|e| HistoryError::Git(super::runner::GitError::unexpected(e.to_string())))
    }

    /// Resolves a whole file by taking one side (binary and delete/modify conflicts too).
    pub async fn take_side(&self, rel: &str, side: &str) -> R<()> {
        let p = sanitize_repo_path(rel)?;
        let Some(code) = self.conflict_entry(&p).await? else {
            return Err(not_conflicted("resolved"));
        };
        let code = if code.is_empty() {
            "UU".to_string()
        } else {
            code
        };
        let b = code.as_bytes();
        let deleted = if side == "ours" {
            b.first() == Some(&b'D')
        } else {
            b.get(1) == Some(&b'D')
        };
        if deleted {
            let _ = tokio::fs::remove_file(self.full_path(&p)?).await;
            return Ok(());
        }
        let flag = if side == "ours" { "--ours" } else { "--theirs" };
        self.git(&["checkout", flag, "--", &p], RunOpts::default())
            .await?;
        Ok(())
    }

    pub async fn mark_resolved(&self, rel: &str) -> R<()> {
        let p = sanitize_repo_path(rel)?;
        match tokio::fs::read(self.full_path(&p)?).await {
            Ok(buf) => {
                if !looks_binary(&buf) && has_conflict_markers(&String::from_utf8_lossy(&buf)) {
                    return Err(app(
                        "markers-remain",
                        "Conflict Markers Remain",
                        format!("{p} still contains conflict markers (<<<<<<< ======= >>>>>>>). Resolve every block before marking it resolved."),
                    ));
                }
                self.git(&["add", "--", &p], RunOpts::default()).await?;
            }
            Err(_) => {
                self.git(&["rm", "--quiet", "--", &p], RunOpts::default())
                    .await?;
            }
        }
        Ok(())
    }

    // ------------------------------------------------ snapshots (undo for accept / mark resolved)

    async fn snapshot_file(&self) -> R<std::path::PathBuf> {
        Ok(self.git_dir().await?.join("gitbaba-conflicts.json"))
    }

    async fn head_or_null(&self) -> R<Value> {
        Ok(if self.has_head().await {
            json!(self.rev_parse("HEAD").await?)
        } else {
            Value::Null
        })
    }

    /// Saved original conflict states, valid only while HEAD is unchanged.
    pub async fn read_conflict_snapshots(&self) -> Map<String, Value> {
        let read = async {
            let raw: Value = serde_json::from_slice(
                &tokio::fs::read(self.snapshot_file().await.ok()?)
                    .await
                    .ok()?,
            )
            .ok()?;
            let head = self.head_or_null().await.ok()?;
            Some(if raw["head"] == head {
                raw["files"].as_object().cloned().unwrap_or_default()
            } else {
                Map::new()
            })
        };
        read.await.unwrap_or_default()
    }

    async fn write_conflict_snapshots(&self, files: Map<String, Value>) -> R<()> {
        let file = self.snapshot_file().await?;
        if files.is_empty() {
            let _ = tokio::fs::remove_file(&file).await;
            return Ok(());
        }
        let head = self.head_or_null().await?;
        let text = json!({ "head": head, "files": files }).to_string();
        tokio::fs::write(&file, text)
            .await
            .map_err(|e| HistoryError::Git(super::runner::GitError::unexpected(e.to_string())))
    }

    /// The versions of a conflicted file in the index: 1 before both, 2 ours, 3 theirs. None when it isn't.
    async fn conflict_stages(&self, p: &str) -> R<Vec<Value>> {
        let out = self.out(&["ls-files", "-u", "-z", "--", p]).await?;
        Ok(out
            .split('\0')
            .filter(|l| !l.is_empty())
            .filter_map(|l| {
                let (meta, file) = l.split_once('\t').unwrap_or((l, ""));
                let m: Vec<&str> = meta.split(' ').collect();
                (file == p).then(|| {
                    let stage = crate::js::number(m.get(2).unwrap_or(&""));
                    json!({ "mode": m.first(), "oid": m.get(1), "stage": stage as i64 })
                })
            })
            .collect())
    }

    /// Saves a file's three index stages and its working copy (as objects) before the first change.
    pub async fn snapshot_conflict(&self, rel: &str) -> R<()> {
        let p = sanitize_repo_path(rel)?;
        let mut snaps = self.read_conflict_snapshots().await;
        if snaps.contains_key(&p) {
            return Ok(());
        }
        let stages = self.conflict_stages(&p).await?;
        if stages.is_empty() {
            return Ok(());
        }
        let working = if self.full_path(&p)?.exists() {
            match self.out(&["hash-object", "-w", "--", &p]).await {
                Ok(o) => json!(crate::js::trim(&o)),
                Err(_) => Value::Null,
            }
        } else {
            Value::Null
        };
        snaps.insert(p, json!({ "stages": stages, "working": working }));
        self.write_conflict_snapshots(snaps).await
    }

    /// Puts a file back into its original conflicted state.
    pub async fn restore_conflict(&self, rel: &str) -> R<()> {
        let p = sanitize_repo_path(rel)?;
        let snaps = self.read_conflict_snapshots().await;
        let Some(s) = snaps.get(&p) else {
            return Err(app(
                "no-snapshot",
                "Nothing to Undo",
                format!("There is no saved conflict state for {p}. It may have been resolved before this version of Git Baba, or the operation moved on."),
            ));
        };
        let zero = "0".repeat(40);
        let stages = s["stages"].as_array().cloned().unwrap_or_default();
        let set_index = |lines: Vec<String>| {
            let input = format!("{}\n", lines.join("\n"));
            async move {
                self.git(
                    &["update-index", "--index-info"],
                    RunOpts {
                        input: Some(input),
                        ..Default::default()
                    },
                )
                .await
            }
        };
        if let Some(working) = s["working"].as_str() {
            let mode = stages
                .iter()
                .find(|x| x["stage"] == 2)
                .or(stages.last())
                .and_then(|x| x["mode"].as_str())
                .unwrap_or("")
                .to_string();
            set_index(vec![
                format!("0 {zero}\t{p}"),
                format!("{mode} {working} 0\t{p}"),
            ])
            .await?;
            self.git(&["checkout-index", "-f", "--", &p], RunOpts::default())
                .await?;
        } else {
            let _ = tokio::fs::remove_file(self.full_path(&p)?).await;
        }
        let mut lines = vec![format!("0 {zero}\t{p}")];
        for st in &stages {
            lines.push(format!(
                "{} {} {}\t{p}",
                st["mode"].as_str().unwrap_or(""),
                st["oid"].as_str().unwrap_or(""),
                st["stage"]
            ));
        }
        set_index(lines).await?;
        Ok(())
    }

    /// Whether the file differs from how it looked when the conflict happened.
    pub async fn conflict_changed(&self, rel: &str, snap: &Value) -> R<bool> {
        let p = sanitize_repo_path(rel)?;
        if !self.full_path(&p)?.exists() {
            return Ok(!snap["working"].is_null());
        }
        let now = self.out(&["hash-object", "--", &p]).await?;
        Ok(snap["working"].as_str() != Some(crate::js::trim(&now)))
    }

    /// Branch names behind "current" and "incoming" for the operation in progress.
    pub async fn conflict_sides(&self) -> R<Value> {
        let op = self.operation_in_progress().await?;
        let git_dir = self.git_dir().await?.to_path_buf();
        let read = |f: &str| {
            std::fs::read_to_string(git_dir.join(f))
                .ok()
                .map(|s| crate::js::trim(&s).to_string())
        };
        let st = self.status().await?.status;
        let branch = st.branch.clone().unwrap_or_else(|| "HEAD".into());
        let head = json!(st.head_oid);
        match op {
            Some("merge") => {
                let msg = read("MERGE_MSG").unwrap_or_default();
                static A: Lazy<Regex> = Lazy::new(|| {
                    Regex::new(r"Merge (?:remote-tracking )?branch '([^']+)'").unwrap()
                });
                static B: Lazy<Regex> =
                    Lazy::new(|| Regex::new(r"Merge commit '([^']+)'").unwrap());
                let named = A
                    .captures(&msg)
                    .or_else(|| B.captures(&msg))
                    .map(|c| c[1].to_string());
                let merge_head =
                    read("MERGE_HEAD").map(|m| m.split('\n').next().unwrap_or("").to_string());
                let incoming = match named {
                    Some(n) => n,
                    None => self
                        .name_of(merge_head.as_deref())
                        .await?
                        .unwrap_or_else(|| "the other branch".into()),
                };
                Ok(
                    json!({ "operation": op, "current": branch, "currentRef": head, "incoming": incoming, "incomingRef": merge_head }),
                )
            }
            Some("rebase") => {
                let dir = if read("rebase-merge/onto").is_some_and(|s| !s.is_empty()) {
                    "rebase-merge"
                } else {
                    "rebase-apply"
                };
                let onto = read(&format!("{dir}/onto"));
                let head_name = read(&format!("{dir}/head-name")).unwrap_or_default();
                let head_name = head_name
                    .strip_prefix("refs/heads/")
                    .unwrap_or(&head_name)
                    .to_string();
                let current = self
                    .name_of(onto.as_deref())
                    .await?
                    .unwrap_or_else(|| "the new base".into());
                let incoming = if head_name.is_empty() {
                    "your commit being replayed".to_string()
                } else {
                    format!("your commits from {head_name}")
                };
                Ok(
                    json!({ "operation": op, "current": current, "currentRef": onto, "incoming": incoming, "incomingRef": read("REBASE_HEAD") }),
                )
            }
            Some(o @ ("cherry-pick" | "revert")) => {
                let h = read(if o == "cherry-pick" {
                    "CHERRY_PICK_HEAD"
                } else {
                    "REVERT_HEAD"
                });
                let name = self
                    .name_of(h.as_deref())
                    .await?
                    .unwrap_or_else(|| "the picked commit".into());
                let prefix = if o == "revert" { "revert of " } else { "" };
                Ok(
                    json!({ "operation": op, "current": branch, "currentRef": head, "incoming": format!("{prefix}{name}"), "incomingRef": h }),
                )
            }
            _ => Ok(
                json!({ "operation": null, "current": branch, "currentRef": head, "incoming": "stashed changes", "incomingRef": null }),
            ),
        }
    }

    /// `nameOf`: a branch-ish name for a commit, or its short id.
    async fn name_of(&self, oid: Option<&str>) -> R<Option<String>> {
        static OID: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[0-9a-f]{40}$").unwrap());
        let Some(oid) = oid.filter(|o| OID.is_match(o)) else {
            return Ok(None);
        };
        let opts = RunOpts {
            ok_exit_codes: vec![128],
            run_hooks: self.runs_hooks(),
            ..Default::default()
        };
        let (out, code) = run_git_full(
            self.root(),
            &[
                "name-rev",
                "--name-only",
                "--no-undefined",
                "--exclude=refs/tags/*",
                oid,
            ],
            opts,
        )
        .await?;
        static TAIL: Lazy<Regex> = Lazy::new(|| Regex::new(r"[~^]\d*$").unwrap());
        let n = if code == 0 {
            let t = crate::js::trim(&out);
            TAIL.replace(t.strip_prefix("remotes/").unwrap_or(t), "")
                .into_owned()
        } else {
            String::new()
        };
        Ok(Some(if n.is_empty() {
            oid[..8].to_string()
        } else {
            n
        }))
    }

    /// Finishes the operation (creates commits: callers hold a commit confirmation).
    pub async fn continue_operation(&self, signing: &str) -> R<()> {
        let op = self.operation_in_progress().await?;
        let st = self.status().await?.status;
        if !st.conflicted.is_empty() {
            let mut f = crate::ported::common::Friendly {
                code: "unresolved",
                title: "Unresolved Conflicts Remain".into(),
                message: format!(
                    "{} file(s) are still conflicted. Resolve and mark them before continuing.",
                    st.conflicted.len()
                ),
                ..Default::default()
            };
            f.actions = vec!["resolve-conflicts"];
            return Err(HistoryError::App(f));
        }
        let mut args: Vec<&str> = if signing == "none" {
            vec!["-c", "commit.gpgSign=false"]
        } else {
            let format = match signing {
                "gpg" => "gpg.format=openpgp",
                "ssh" => "gpg.format=ssh",
                _ => "gpg.format=x509",
            };
            vec!["-c", "commit.gpgSign=true", "-c", format]
        };
        match op {
            Some("merge") => args.extend(["commit", "--no-edit"]),
            Some("rebase") => args.extend(["-c", "core.editor=true", "rebase", "--continue"]),
            Some("cherry-pick") => args.extend(["cherry-pick", "--continue"]),
            Some("revert") => args.extend(["revert", "--continue"]),
            _ => {
                return Err(app(
                    "no-operation",
                    "Nothing to Continue",
                    "No merge or rebase is in progress.",
                ))
            }
        }
        self.git(&args, RunOpts::default()).await?;
        Ok(())
    }

    pub async fn abort_operation(&self) -> R<()> {
        let args: [&str; 2] = match self.operation_in_progress().await? {
            Some("merge") => ["merge", "--abort"],
            Some("rebase") => ["rebase", "--abort"],
            Some("cherry-pick") => ["cherry-pick", "--abort"],
            Some("revert") => ["revert", "--abort"],
            _ => {
                return Err(app(
                    "no-operation",
                    "Nothing to Abort",
                    "No merge or rebase is in progress.",
                ))
            }
        };
        self.git(&args, RunOpts::default()).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_markers() {
        assert!(has_conflict_markers(
            "a\n<<<<<<< HEAD\nx\n=======\ny\n>>>>>>> b\n"
        ));
        assert!(has_conflict_markers(
            "<<<<<<<\r\nx\r\n||||||| base\r\nz\r\n=======\r\ny\r\n>>>>>>>"
        ));
        assert!(!has_conflict_markers("<<<<<<< HEAD\nx\n=======\ny\n"));
        assert!(!has_conflict_markers("<<<<<<< a\n<<<<<<< b\n=======\n"));
        assert!(has_conflict_markers(
            "<<<<<<< a\n<<<<<<< b\n=======\n>>>>>>> c\n"
        ));
        assert!(!has_conflict_markers(
            "<<<<<<<< too long\n=======\n>>>>>>>\n"
        ));
    }
}
