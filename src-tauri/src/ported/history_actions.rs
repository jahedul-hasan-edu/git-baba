//! Commit-graph actions (src/main/ipc/historyHandlers.ts) and repairing unpushed commits
//! (handlers.ts `push:dropFilePreview`, `push:dropFile`, `push:undoDropFile`, `push:recheck`).
//! Everything that rewrites history or creates commits needs an explicit confirmation. The patch
//! to the clipboard / to a file and the worktree folder picker stay with the original (host).

use super::common::{
    as_confirmed, as_enum, as_object, as_optional_string, as_string, git_repo, record_operation,
    Friendly, Outcome, StrOpts,
};
use super::Env;
use crate::git::history::HistoryError;
use crate::git::history_actions::short_hash as short;
use serde_json::{json, Value};

macro_rules! try_out {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(f) => return Outcome::Err(f),
        }
    };
}

macro_rules! try_git {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(HistoryError::App(f)) => return Outcome::Err(f),
            Err(HistoryError::Git(e)) => return Outcome::Git(e),
        }
    };
}

const RESET_MODES: [&str; 4] = ["soft", "mixed", "keep", "hard"];

fn err(code: &'static str, title: &str, message: &str) -> Outcome {
    Outcome::Err(Friendly {
        code,
        title: title.into(),
        message: message.into(),
        ..Default::default()
    })
}

/// `asHash(v, name)`: a full commit id (SHA-1 or SHA-256).
fn as_hash(v: Option<&Value>, name: &str) -> Result<String, Friendly> {
    let re = regex::Regex::new(r"^[0-9a-f]{40}([0-9a-f]{24})?$").unwrap();
    as_string(
        v,
        name,
        StrOpts {
            max: 64,
            pattern: Some(&re),
            ..Default::default()
        },
    )
}

/// `mainline(v)`: 1 or 2, else none.
fn mainline(v: Option<&Value>) -> Option<u8> {
    match v.and_then(Value::as_f64) {
        Some(1.0) => Some(1),
        Some(2.0) => Some(2),
        _ => None,
    }
}

fn status_of(r: &Value) -> &'static str {
    if r["outcome"] == "done" {
        "SUCCESS"
    } else {
        "WARNING"
    }
}

pub async fn cherry_pick(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    try_out!(as_confirmed(p.get("confirmed")));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let hash = try_out!(as_hash(p.get("hash"), "commit"));
    let r = try_git!(
        g.history_cherry_pick(
            &hash,
            p.get("noCommit") == Some(&json!(true)),
            mainline(p.get("mainline"))
        )
        .await
    );
    record_operation(
        env,
        &repo,
        "Cherry-pick",
        status_of(&r),
        format!("{} — {}", short(&hash), r["message"].as_str().unwrap_or("")),
    );
    Outcome::Ok(r)
}

pub async fn revert(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    try_out!(as_confirmed(p.get("confirmed")));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let hash = try_out!(as_hash(p.get("hash"), "commit"));
    let r = try_git!(
        g.history_revert(
            &hash,
            p.get("noCommit") == Some(&json!(true)),
            mainline(p.get("mainline"))
        )
        .await
    );
    record_operation(
        env,
        &repo,
        "Revert",
        status_of(&r),
        format!("{} — {}", short(&hash), r["message"].as_str().unwrap_or("")),
    );
    Outcome::Ok(r)
}

pub async fn reset_preview(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (_, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let hash = try_out!(as_hash(p.get("hash"), "commit"));
    Outcome::Ok(try_git!(g.reset_preview(&hash).await))
}

pub async fn reset(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    try_out!(as_confirmed(p.get("confirmed")));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let hash = try_out!(as_hash(p.get("hash"), "commit"));
    let mode = try_out!(as_enum(p.get("mode"), "mode", &RESET_MODES));
    let expected = try_out!(as_hash(p.get("expectedHead"), "expected HEAD"));
    let r = try_git!(g.history_reset(&hash, &mode, &expected).await);
    let prev = r["previousOid"].as_str().unwrap_or("");
    record_operation(
        env,
        &repo,
        &format!("Reset ({mode})"),
        "SUCCESS",
        format!(
            "{} → {} · backup {}",
            short(prev),
            short(&hash),
            r["backupRef"].as_str().unwrap_or("")
        ),
    );
    Outcome::Ok(r)
}

pub async fn undo_reset(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    try_out!(as_confirmed(p.get("confirmed")));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let prev = try_out!(as_hash(p.get("previousOid"), "previous commit"));
    let mode = try_out!(as_enum(p.get("mode"), "mode", &RESET_MODES));
    let wip = match p.get("wipRef") {
        None | Some(Value::Null) => None,
        v => Some(try_out!(as_string(
            v,
            "backup",
            StrOpts {
                max: 80,
                ..Default::default()
            }
        ))),
    };
    try_git!(g.undo_reset(&prev, &mode, wip.as_deref()).await);
    record_operation(
        env,
        &repo,
        "Undo reset",
        "SUCCESS",
        format!("Back to {}", short(&prev)),
    );
    Outcome::Done
}

pub async fn rebase_preview(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (_, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let onto = try_out!(as_hash(p.get("onto"), "onto"));
    Outcome::Ok(try_git!(g.rebase_preview(&onto).await))
}

pub async fn rebase(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    try_out!(as_confirmed(p.get("confirmed")));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let onto = try_out!(as_hash(p.get("onto"), "onto"));
    let expected = try_out!(as_hash(p.get("expectedHead"), "expected HEAD"));
    let r = try_git!(g.history_rebase(&onto, &expected).await);
    record_operation(
        env,
        &repo,
        "Rebase",
        status_of(&r),
        format!(
            "onto {} — {}",
            short(&onto),
            r["message"].as_str().unwrap_or("")
        ),
    );
    Outcome::Ok(r)
}

pub async fn checkout(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    try_out!(as_confirmed(p.get("confirmed")));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let hash = try_out!(as_hash(p.get("hash"), "commit"));
    try_git!(g.checkout_commit(&hash).await);
    record_operation(
        env,
        &repo,
        "Checkout commit",
        "SUCCESS",
        format!("Detached HEAD at {}", short(&hash)),
    );
    Outcome::Done
}

pub async fn create_tag(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let hash = try_out!(as_hash(p.get("hash"), "commit"));
    let name = try_out!(as_string(
        p.get("name"),
        "tag name",
        StrOpts {
            max: 200,
            ..Default::default()
        }
    ));
    let message = try_out!(as_optional_string(
        p.get("message"),
        "message",
        StrOpts {
            max: 5000,
            ..Default::default()
        }
    ));
    try_git!(g.create_tag_at(&hash, &name, message.as_deref()).await);
    record_operation(
        env,
        &repo,
        "Create tag",
        "SUCCESS",
        format!("{name} at {}", short(&hash)),
    );
    Outcome::Done
}

/// `path.resolve(p)`: absolute, normalized, without a trailing separator.
fn resolve(p: &str) -> String {
    let a = std::path::absolute(p)
        .map(|a| a.to_string_lossy().into_owned())
        .unwrap_or_else(|_| p.to_string());
    let seps: &[char] = if cfg!(windows) { &['\\', '/'] } else { &['/'] };
    let t = a.trim_end_matches(seps);
    // Keep a root ("C:\", "/") whole.
    if t.is_empty() || t.ends_with(':') {
        a
    } else {
        t.to_string()
    }
}

pub async fn add_worktree(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let hash = try_out!(as_hash(p.get("hash"), "commit"));
    let dir = resolve(&try_out!(as_string(
        p.get("path"),
        "folder",
        StrOpts {
            max: 1024,
            ..Default::default()
        }
    )));
    if let Ok(mut rd) = std::fs::read_dir(&dir) {
        if rd.next().is_some() {
            return err(
                "folder-not-empty",
                "Folder Not Empty",
                "Choose an empty (or new) folder for the worktree.",
            );
        }
    }
    let branch = try_out!(as_optional_string(
        p.get("branch"),
        "branch",
        StrOpts {
            max: 200,
            ..Default::default()
        }
    ));
    let r = try_git!(g.add_worktree(&dir, &hash, branch.as_deref()).await);
    let tail = match &branch {
        Some(b) => format!(" on {b}"),
        None => format!(" at {}", short(&hash)),
    };
    record_operation(
        env,
        &repo,
        "Create worktree",
        "SUCCESS",
        format!("{dir}{tail}"),
    );
    Outcome::Ok(r)
}

pub async fn remote_url(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (_, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let hash = try_out!(as_hash(p.get("hash"), "commit"));
    Outcome::Ok(try_git!(g.remote_commit_url(&hash).await))
}

// ---------------- unpushed commits ----------------

fn file_path(p: &serde_json::Map<String, Value>) -> Result<String, Friendly> {
    as_string(
        p.get("path"),
        "path",
        StrOpts {
            max: 4096,
            trim: false,
            ..Default::default()
        },
    )
}

fn detached(message: &str) -> Outcome {
    err("detached", "Not on a Branch", message)
}

pub async fn drop_file_preview(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (_, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let file = try_out!(file_path(p));
    let st = try_git!(g.status().await.map_err(HistoryError::Git)).status;
    let (Some(_), Some(head)) = (
        st.branch.as_ref(),
        st.head_oid.clone().filter(|h| !h.is_empty()),
    ) else {
        return detached("Switch to the branch you were pushing.");
    };
    let Some(remote) = try_git!(super::push::primary_remote(&g, st.upstream.as_deref())
        .await
        .map_err(HistoryError::Git))
    else {
        return err("no-remote", "No Remote Configured", "There is no remote.");
    };
    let commits = try_git!(g.unpushed_commits(&head, &remote.0).await);
    let mut touching = Vec::new();
    let mut emptied = Vec::new();
    let mut signed = 0;
    for (hash, parents) in &commits {
        let parent_entry = match parents.first() {
            Some(par) => try_git!(g.tree_entry(par, &file).await),
            None => None,
        };
        let entry = try_git!(g.tree_entry(hash, &file).await);
        if parent_entry.as_ref().map(|e| &e.1) == entry.as_ref().map(|e| &e.1) {
            continue;
        }
        let meta = try_git!(g.commit_meta(hash).await);
        if meta.signed {
            signed += 1;
        }
        let change = match (&parent_entry, &entry) {
            (None, _) => "added",
            (_, None) => "deleted",
            _ => "modified",
        };
        touching.push(json!({ "hash": hash, "shortHash": short(hash), "subject": meta.subject, "change": change }));
        let files = match parents.first() {
            Some(par) => try_git!(g.name_status(par, hash).await),
            None => Vec::new(),
        };
        if parents.len() <= 1 && files.len() == 1 && files[0].path.as_deref() == Some(file.as_str())
        {
            emptied.push(hash.clone());
        }
    }
    let base = match commits.first().and_then(|c| c.1.first()) {
        Some(par) => try_git!(g.tree_entry(par, &file).await),
        None => None,
    };
    let exists = g.root().join(&file).exists();
    Outcome::Ok(json!({
        "path": file, "commits": touching, "emptied": emptied, "totalUnpushed": commits.len(),
        "restoredTo": if base.is_some() { "remote-version" } else { "absent" },
        "workingCopyExists": exists, "signedCommits": signed,
    }))
}

pub async fn drop_file(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    try_out!(as_confirmed(p.get("confirmed")));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let file = try_out!(file_path(p));
    let full = try_git!(g.status().await.map_err(HistoryError::Git));
    let st = &full.status;
    if full.operation.is_some() || !st.conflicted.is_empty() {
        return err(
            "operation-in-progress",
            "Operation in Progress",
            "Finish or abort the current merge/rebase first.",
        );
    }
    let (Some(branch), Some(head)) = (
        st.branch.clone(),
        st.head_oid.clone().filter(|h| !h.is_empty()),
    ) else {
        return detached("Switch to the branch you were pushing.");
    };
    let Some(remote) = try_git!(super::push::primary_remote(&g, st.upstream.as_deref())
        .await
        .map_err(HistoryError::Git))
    else {
        return err("no-remote", "No Remote Configured", "There is no remote.");
    };
    let commits = try_git!(g.unpushed_commits(&head, &remote.0).await);
    if commits.is_empty() {
        return err(
            "nothing-to-push",
            "No Unpushed Commits",
            "There are no unpushed commits to change.",
        );
    }
    let mut r = try_git!(g.drop_path_from_commits(&file, &branch, &commits).await);
    record_operation(
        env,
        &repo,
        "Remove file from unpushed commits",
        "SUCCESS",
        format!(
            "{file}: {} commit(s) recreated, {} empty commit(s) dropped; backup {}",
            r["rewritten"],
            r["dropped"],
            r["backupRef"].as_str().unwrap_or("")
        ),
    );
    r["path"] = json!(file);
    Outcome::Ok(r)
}

pub async fn undo_drop_file(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let file = try_out!(file_path(p));
    let backup = try_out!(as_string(
        p.get("backupRef"),
        "backup",
        StrOpts {
            max: 300,
            ..Default::default()
        }
    ));
    let st = try_git!(g.status().await.map_err(HistoryError::Git)).status;
    let Some(branch) = st.branch else {
        return detached("Switch to the branch first.");
    };
    try_git!(g.restore_backup(&branch, &backup, &file).await);
    record_operation(
        env,
        &repo,
        "Undo remove file from commits",
        "SUCCESS",
        format!("{file}: original commits restored"),
    );
    Outcome::Done
}

pub async fn recheck(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (_, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let Some(report) = p.get("report").filter(|r| r.is_object()) else {
        return Outcome::Err(Friendly::invalid("report must be an object"));
    };
    if !report["violations"].is_array() || !report["remote"].is_string() {
        return Outcome::Err(Friendly::invalid("Invalid report"));
    }
    let st = try_git!(g.status().await.map_err(HistoryError::Git)).status;
    let Some(head) = st.head_oid.filter(|h| !h.is_empty()) else {
        return err("no-commits", "No Commits", "Nothing to check.");
    };
    Outcome::Ok(try_git!(g.recheck_report(report, &head).await))
}
