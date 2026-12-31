//! The Conflicts view (handlers.ts "conflicts"): read, edit, take a side, mark resolved, undo,
//! and continue (a reviewed commit) or abort the operation. Locks are taken in locks.rs.

use super::commit::{build_preview, verify_review};
use super::common::{
    as_boolean, as_confirmed, as_enum, as_object, as_string, git_repo, record_operation, Friendly,
    Outcome, StrOpts,
};
use super::github::err;
use super::Env;
use crate::git::conflicts::Resolution;
use crate::git::history::{resolve_inside_repo, HistoryError};
use crate::git::service::GitService;
use crate::git::staging::back_up;
use serde_json::{json, Map, Value};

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

const SIDES: [&str; 2] = ["ours", "theirs"];

fn file_path(p: &Map<String, Value>) -> Result<String, Friendly> {
    as_string(
        p.get("path"),
        "path",
        StrOpts {
            trim: false,
            ..Default::default()
        },
    )
}

/// `toFriendlyError(err, op).message`.
fn message_of(e: HistoryError) -> String {
    match e {
        HistoryError::App(f) => f.message,
        HistoryError::Git(e) => crate::git::errors::friendly_from_git_error("Resolve conflict", &e)
            ["message"]
            .as_str()
            .unwrap_or("")
            .to_string(),
    }
}

pub async fn get(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (_, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let file = try_out!(file_path(p));
    Outcome::Ok(try_git!(g.conflict_file(&file).await))
}

fn whole_text(p: &Map<String, Value>, field: &str) -> Result<String, Friendly> {
    as_string(
        p.get(field),
        field,
        StrOpts {
            min: 0,
            max: 20 * 1024 * 1024,
            trim: false,
            ..Default::default()
        },
    )
}

/// Before a conflicted file is replaced: stops when another program changed it after it was shown as
/// `original`, unless that was agreed to. Then their version is copied first, to the folder this returns.
/// The page always sends `original`; the recorded answers are from before it existed.
async fn keep_outside_change(
    p: &Map<String, Value>,
    env: &Env,
    repo_id: &str,
    g: &GitService,
    file: &str,
    with: Resolution<'_>,
) -> Result<Option<std::path::PathBuf>, HistoryError> {
    if p.get("original").is_none() {
        return Ok(None);
    }
    let original = whole_text(p, "original").map_err(HistoryError::App)?;
    if !g.replaces_outside_change(file, &original, with).await? {
        return Ok(None);
    }
    if as_confirmed(p.get("confirmed")).is_err() {
        return Err(HistoryError::App(err(
            "file-changed",
            "File Changed",
            format!("{file} was changed outside Git Baba, so it was not saved."),
            vec![],
        )));
    }
    let dir = super::staging::backup_dir(env, repo_id);
    back_up(g.root(), &resolve_inside_repo(file)?, &dir, "saved")?;
    Ok(Some(dir))
}

fn saved(replaced: Option<std::path::PathBuf>) -> Outcome {
    match replaced {
        Some(dir) => Outcome::Ok(json!({ "backupDir": dir.display().to_string() })),
        None => Outcome::Done,
    }
}

pub async fn write(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let content = try_out!(whole_text(p, "content"));
    let file = try_out!(file_path(p));
    let with = Resolution::Text(&content);
    let replaced = try_git!(keep_outside_change(p, env, &repo.id, &g, &file, with).await);
    try_git!(g.snapshot_conflict(&file).await);
    try_git!(g.write_resolution(&file, &content).await);
    saved(replaced)
}

pub async fn take_side(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let side = try_out!(as_enum(p.get("side"), "side", &SIDES));
    let file = try_out!(file_path(p));
    let with = Resolution::Side(&side);
    let replaced = try_git!(keep_outside_change(p, env, &repo.id, &g, &file, with).await);
    try_git!(g.snapshot_conflict(&file).await);
    try_git!(g.take_side(&file, &side).await);
    saved(replaced)
}

pub async fn mark_resolved(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (_, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let file = try_out!(file_path(p));
    try_git!(g.snapshot_conflict(&file).await);
    try_git!(g.mark_resolved(&file).await);
    Outcome::Done
}

pub async fn overview(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (_, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let mut sides = try_git!(g.conflict_sides().await);
    let st = try_git!(g.status().await.map_err(HistoryError::Git)).status;
    let snaps = g.read_conflict_snapshots().await;
    let mut files = Vec::new();
    for c in &st.conflicted {
        let path = c.path.clone().unwrap_or_default();
        let snap = snaps.get(&path);
        let has_markers = match g.conflict_file(&path).await {
            Ok(f) => f["hasMarkers"] == true,
            Err(_) => false,
        };
        let changed = match snap {
            Some(s) => try_git!(g.conflict_changed(&path, s).await),
            None => false,
        };
        files.push(json!({
            "path": path, "state": "conflicted", "conflictCode": c.conflict_code, "changed": changed,
            "hasMarkers": has_markers, "canUndo": snap.is_some(),
        }));
    }
    // Files resolved in this session (a snapshot exists, no longer unmerged).
    let unmerged: std::collections::HashSet<&str> = st
        .conflicted
        .iter()
        .filter_map(|c| c.path.as_deref())
        .collect();
    let mut keys: Vec<&String> = snaps.keys().collect();
    keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    for k in keys {
        if !unmerged.contains(k.as_str()) {
            files.push(json!({
                "path": k, "state": "resolved", "conflictCode": null, "changed": true,
                "hasMarkers": false, "canUndo": true,
            }));
        }
    }
    sides["files"] = json!(files);
    Outcome::Ok(sides)
}

pub async fn take_side_all(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    try_out!(as_confirmed(p.get("confirmed")));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let side = try_out!(as_enum(p.get("side"), "side", &SIDES));
    let mark = try_out!(as_boolean(p.get("markResolved"), "markResolved"));
    let st = try_git!(g.status().await.map_err(HistoryError::Git)).status;
    let (mut changed, mut resolved, mut skipped) = (Vec::new(), Vec::new(), Vec::new());
    for c in &st.conflicted {
        let path = c.path.clone().unwrap_or_default();
        let step = async {
            g.snapshot_conflict(&path).await?;
            g.take_side(&path, &side).await?;
            changed.push(path.clone());
            if mark {
                g.mark_resolved(&path).await?;
                resolved.push(path.clone());
            }
            Ok::<(), HistoryError>(())
        };
        if let Err(e) = step.await {
            skipped.push(json!({ "path": path, "reason": message_of(e) }));
        }
    }
    let sides = try_git!(g.conflict_sides().await);
    let whose = if side == "theirs" {
        format!("incoming ({})", sides["incoming"].as_str().unwrap_or(""))
    } else {
        format!("current ({})", sides["current"].as_str().unwrap_or(""))
    };
    let mut summary = format!("Accepted {whose} for {} file(s)", changed.len());
    if mark {
        summary += &format!(", {} marked resolved", resolved.len());
    }
    if !skipped.is_empty() {
        summary += &format!(", {} skipped", skipped.len());
    }
    let status = if skipped.is_empty() {
        "SUCCESS"
    } else {
        "WARNING"
    };
    record_operation(env, &repo, "Resolve conflicts", status, summary);
    Outcome::Ok(json!({ "changed": changed, "resolved": resolved, "skipped": skipped }))
}

pub async fn mark_all_resolved(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (_, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let st = try_git!(g.status().await.map_err(HistoryError::Git)).status;
    let (mut resolved, mut remaining) = (Vec::new(), Vec::new());
    for c in &st.conflicted {
        let path = c.path.clone().unwrap_or_default();
        let ok = async {
            g.snapshot_conflict(&path).await?;
            g.mark_resolved(&path).await
        };
        match ok.await {
            Ok(()) => resolved.push(path),
            Err(_) => remaining.push(path), // still has conflict markers
        }
    }
    Outcome::Ok(json!({ "resolved": resolved, "remaining": remaining }))
}

pub async fn undo(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let file = try_out!(file_path(p));
    try_git!(g.restore_conflict(&file).await);
    record_operation(
        env,
        &repo,
        "Undo conflict resolution",
        "SUCCESS",
        format!("{file} is conflicted again"),
    );
    Outcome::Done
}

pub async fn prepare_continue(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let status = try_git!(g.status().await.map_err(HistoryError::Git));
    if status.operation.is_none() {
        return Outcome::Err(Friendly {
            code: "no-operation",
            title: "Nothing to Continue".into(),
            message: "No merge or rebase is in progress.".into(),
            ..Default::default()
        });
    }
    let n = status.status.conflicted.len();
    if n > 0 {
        let mut f = Friendly {
            code: "unresolved",
            title: "Unresolved Conflicts Remain".into(),
            message: format!("{n} file(s) still have conflicts."),
            ..Default::default()
        };
        f.actions = vec!["resolve-conflicts"];
        return Outcome::Err(f);
    }
    build_preview(env, &repo, &g, "continue").await
}

pub async fn continue_(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    // Finishing creates the merge commit: without a git name / email, the repository's account.
    let g = match super::branch_flows::merge_identity(env, &repo, &g).await {
        Some((n, e)) => g.with_identity(&n, &e),
        None => g,
    };
    let signing = try_out!(as_enum(
        p.get("signing"),
        "signing",
        &["none", "gpg", "ssh", "x509"]
    ));
    if let Err(o) = verify_review(&repo, &g, "continue", p.get("confirmationId"), &signing).await {
        return o;
    }
    let op = try_git!(g.operation_in_progress().await.map_err(HistoryError::Git));
    try_git!(g.continue_operation(&signing).await);
    try_git!(g.clear_conflict_snapshots().await);
    record_operation(
        env,
        &repo,
        &format!("Continue {}", op.unwrap_or("operation")),
        "SUCCESS",
        "Conflicts resolved and operation completed".to_string(),
    );
    Outcome::Done
}

pub async fn abort(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    try_out!(as_confirmed(p.get("confirmed")));
    let (repo, g): (_, GitService) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let op = try_git!(g.operation_in_progress().await.map_err(HistoryError::Git));
    try_git!(g.abort_operation().await);
    try_git!(g.clear_conflict_snapshots().await);
    record_operation(
        env,
        &repo,
        &format!("Abort {}", op.unwrap_or("operation")),
        "CANCELLED",
        "Repository restored to the state before the operation".to_string(),
    );
    Outcome::Done
}
