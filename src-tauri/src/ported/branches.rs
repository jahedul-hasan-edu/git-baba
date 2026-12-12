//! git:createBranch, git:renameBranch, git:switchBranch, git:deleteBranch (src/main/ipc/handlers.ts).

use super::common::{
    as_boolean, as_branch_name, as_confirmed, as_enum, as_object, git_repo, record_operation,
    truthy, Outcome,
};
use super::Env;
use crate::git::history::HistoryError;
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

pub async fn rename(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let name = try_out!(as_branch_name(p.get("name"), "branch"));
    let new_name = try_out!(as_branch_name(p.get("newName"), "new name"));
    try_git!(g.rename_branch(&name, &new_name).await);
    record_operation(
        env,
        &repo,
        "Rename branch",
        "SUCCESS",
        format!("{name} → {new_name}"),
    );
    Outcome::Done
}

pub async fn create(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let name = try_out!(as_branch_name(p.get("name"), "branch"));
    let start = if truthy(p.get("startPoint")) {
        Some(try_out!(as_branch_name(p.get("startPoint"), "start point")))
    } else {
        None
    };
    let switch_to = try_out!(as_boolean(p.get("switchTo"), "switchTo"));
    let changes = match p.get("changes") {
        None => (if switch_to { "carry" } else { "leave" }).to_string(),
        v => try_out!(as_enum(v, "changes", &["carry", "stash", "leave"])),
    };
    let st = try_git!(g.status().await.map_err(HistoryError::from));
    let from = st.status.branch.unwrap_or_else(|| "HEAD".into());
    let stashed = try_git!(
        g.create_branch_with_changes(&name, start.as_deref(), &changes, &from)
            .await
    );
    let mut summary = name.clone();
    if let Some(s) = &start {
        summary.push_str(&format!(" from {s}"));
    }
    if let Some(m) = &stashed {
        summary.push_str(&format!("; changes stashed (\"{m}\")"));
    }
    record_operation(env, &repo, "Create branch", "SUCCESS", summary);
    Outcome::Ok(json!({ "stashed": stashed }))
}

pub async fn switch(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let name = try_out!(as_branch_name(p.get("name"), "branch"));
    try_git!(g.switch_branch(&name).await);
    record_operation(env, &repo, "Switch branch", "SUCCESS", name);
    Outcome::Done
}

pub async fn delete(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    try_out!(as_confirmed(p.get("confirmed")));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let name = try_out!(as_branch_name(p.get("name"), "branch"));
    let force = try_out!(as_boolean(p.get("force"), "force"));
    try_git!(g.delete_branch(&name, force).await);
    let op = if force {
        "Force delete branch"
    } else {
        "Delete branch"
    };
    record_operation(env, &repo, op, "SUCCESS", name);
    Outcome::Done
}
