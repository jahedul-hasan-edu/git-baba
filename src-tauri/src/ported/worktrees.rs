//! Git worktrees of the open repository (src/main/ipc/worktreeHandlers.ts). Paths sent back by the
//! window are only acted on when they are one of the repository's own worktrees.

use super::common::{
    as_boolean, as_branch_name, as_confirmed, as_line, as_object, git_repo, log_operation,
    Friendly, Outcome, StrOpts,
};
use super::Env;
use crate::git::history::HistoryError;
use crate::git::worktrees::{same, Worktrees};
use crate::stores::repos;
use serde_json::{json, Value};

macro_rules! try_out {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(f) => return Outcome::Err(f),
        }
    };
}

macro_rules! try_wt {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(HistoryError::App(f)) => return Outcome::Err(f),
            Err(HistoryError::Git(e)) => return Outcome::Git(e),
        }
    };
}

fn line(v: Option<&Value>, name: &str, max: usize) -> Result<String, Friendly> {
    as_line(
        v,
        name,
        StrOpts {
            max,
            ..Default::default()
        },
    )
}

/// `withRepoIds`: each worktree with the id of the repository open at that folder, if any.
fn with_repo_ids(env: &Env, list: Vec<Value>) -> Value {
    let all = repos::list(&env.user_data);
    Value::Array(
        list.into_iter()
            .map(|mut w| {
                let p = repos::normalize(w["path"].as_str().unwrap_or(""));
                if let Some(r) = all.iter().find(|r| {
                    r["path"].as_str().map(repos::normalize).as_deref() == Some(p.as_str())
                }) {
                    w["repoId"] = r["id"].clone();
                }
                w
            })
            .collect(),
    )
}

pub(super) fn trees(
    env: &Env,
    payload: &Value,
) -> Result<
    (
        super::common::Repo,
        Worktrees,
        serde_json::Map<String, Value>,
    ),
    Friendly,
> {
    let p = as_object(payload)?;
    let (repo, _) = git_repo(&env.user_data, p.get("repoId"))?;
    let t = Worktrees::new(&repo.path);
    Ok((repo, t, p.clone()))
}

pub async fn list(payload: &Value, env: &Env) -> Outcome {
    let (_, t, _) = try_out!(trees(env, payload));
    Outcome::Ok(with_repo_ids(env, try_wt!(t.list(true).await)))
}

pub async fn add(payload: &Value, env: &Env) -> Outcome {
    let (repo, t, p) = try_out!(trees(env, payload));
    let dir = crate::js::trim(&try_out!(line(p.get("path"), "Folder", 1024))).to_string();
    let create = try_out!(as_boolean(p.get("create"), "create"));
    let branch = try_out!(as_branch_name(p.get("branch"), "branch"));
    let base = if p.get("base").is_some_and(crate::ported::github::truthy) {
        Some(crate::js::trim(&try_out!(line(p.get("base"), "Starting point", 255))).to_string())
    } else {
        None
    };
    let added = try_wt!(t.add(&dir, &branch, create, base.as_deref()).await);
    log_operation(
        env,
        Some(&repo.id),
        repo.name.as_deref(),
        "Add worktree",
        "SUCCESS",
        format!("{branch} → {}", added["path"].as_str().unwrap_or("")),
    );
    Outcome::Ok(with_repo_ids(env, vec![added])[0].clone())
}

pub async fn remove(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    try_out!(as_confirmed(p.get("confirmed")));
    let (repo, t, p) = try_out!(trees(env, payload));
    let target = try_wt!(
        t.get(&try_out!(line(p.get("path"), "Worktree", 1024)))
            .await
    );
    let path = target["path"].as_str().unwrap_or("").to_string();
    try_wt!(t.remove(&path, p.get("force") == Some(&json!(true))).await);
    // A worktree that was also open as a repository leaves the sidebar with its folder.
    if let Some(open) = repos::find_by_path(&env.user_data, &path) {
        if !std::path::Path::new(&path).exists() {
            repos::remove(&env.user_data, open["id"].as_str().unwrap_or(""));
        }
    }
    log_operation(
        env,
        Some(&repo.id),
        repo.name.as_deref(),
        "Remove worktree",
        "SUCCESS",
        path,
    );
    Outcome::Ok(with_repo_ids(env, try_wt!(t.list(true).await)))
}

pub async fn lock(payload: &Value, env: &Env) -> Outcome {
    let (_, t, p) = try_out!(trees(env, payload));
    let reason = if p.get("reason").is_some_and(crate::ported::github::truthy) {
        Some(try_out!(line(p.get("reason"), "Reason", 200)))
    } else {
        None
    };
    let path = try_out!(line(p.get("path"), "Worktree", 1024));
    let on = try_out!(as_boolean(p.get("lock"), "lock"));
    try_wt!(t.lock(&path, on, reason.as_deref()).await);
    Outcome::Ok(with_repo_ids(env, try_wt!(t.list(true).await)))
}

pub async fn prune(payload: &Value, env: &Env) -> Outcome {
    let (repo, t, _) = try_out!(trees(env, payload));
    let n = try_wt!(t.prune().await);
    // Worktrees of this repository that were open in the app and whose folders are gone leave the sidebar too.
    for r in repos::list(&env.user_data) {
        if r["worktreeParent"].as_str() == Some(repo.id.as_str())
            && !std::path::Path::new(r["path"].as_str().unwrap_or("")).exists()
        {
            repos::remove(&env.user_data, r["id"].as_str().unwrap_or(""));
        }
    }
    log_operation(
        env,
        Some(&repo.id),
        repo.name.as_deref(),
        "Prune worktrees",
        "SUCCESS",
        format!("{n} stale worktree(s)"),
    );
    Outcome::Ok(with_repo_ids(env, try_wt!(t.list(true).await)))
}

pub async fn sync(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    try_out!(as_confirmed(p.get("confirmed")));
    let (repo, t, p) = try_out!(trees(env, payload));
    let source = if p.get("source") == Some(&json!("upstream")) {
        "upstream"
    } else {
        "base"
    };
    let mode = if p.get("mode") == Some(&json!("rebase")) {
        "rebase"
    } else {
        "merge"
    };
    let on_conflict = if p.get("onConflict") == Some(&json!("keep")) {
        "keep"
    } else {
        "abort"
    };
    let target = try_wt!(
        t.get(&try_out!(line(p.get("path"), "Worktree", 1024)))
            .await
    );
    let path = target["path"].as_str().unwrap_or("").to_string();
    let r = try_wt!(t.sync(&path, source, mode, on_conflict).await);
    let status = if r["status"] == json!("conflict") {
        "WARNING"
    } else {
        "SUCCESS"
    };
    log_operation(
        env,
        Some(&repo.id),
        repo.name.as_deref(),
        &format!("Sync worktree ({source}, {mode})"),
        status,
        format!("{path}: {}", r["message"].as_str().unwrap_or("")),
    );
    Outcome::Ok(r)
}

pub async fn set_base(payload: &Value, env: &Env) -> Outcome {
    let (_, t, p) = try_out!(trees(env, payload));
    let base = match p.get("base") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.is_empty() => None,
        v => Some(try_out!(line(v, "Base branch", 255))),
    };
    let path = try_out!(line(p.get("path"), "Worktree", 1024));
    try_wt!(t.set_base(&path, base.as_deref()).await);
    Outcome::Ok(with_repo_ids(env, try_wt!(t.list(true).await)))
}

/// `parentOf(repoId)`: the main repository a deleted worktree (open in the app) belonged to.
fn parent_of(env: &Env, repo_id: Option<&Value>) -> Result<(Value, Value), Friendly> {
    let rec = super::common::repo(&env.user_data, repo_id)?;
    let full = repos::get(&env.user_data, &rec.id).unwrap_or(Value::Null);
    let parent = full["worktreeParent"]
        .as_str()
        .and_then(|id| repos::get(&env.user_data, id));
    match parent {
        Some(pr) if std::path::Path::new(pr["path"].as_str().unwrap_or("")).exists() => Ok((full, pr)),
        _ => Err(Friendly {
            code: "no-main-repo",
            title: "Main Repository Not Found".into(),
            message: format!("Git Baba does not know which repository {} was a worktree of. Remove it from Git Baba instead.", rec.name.as_deref().unwrap_or("")),
            ..Default::default()
        }),
    }
}

/// `holderOf`: the live folder (other than `except`) that has `branch` checked out.
async fn holder_of(
    t: &Worktrees,
    branch: &str,
    except: &str,
) -> Result<Option<Value>, HistoryError> {
    Ok(t.list(false).await?.into_iter().find(|w| {
        w["branch"].as_str() == Some(branch)
            && w["prunable"] != json!(true)
            && !same(w["path"].as_str().unwrap_or(""), except)
    }))
}

pub async fn restore_info(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (rec, parent) = try_out!(parent_of(env, p.get("repoId")));
    let t = Worktrees::new(parent["path"].as_str().unwrap_or(""));
    let branch = try_out!(as_branch_name(p.get("branch"), "branch"));
    let rec_path = rec["path"].as_str().unwrap_or("").to_string();
    let Some(h) = try_wt!(holder_of(&t, &branch, &rec_path).await) else {
        return Outcome::Ok(json!({ "holder": null }));
    };
    let hpath = h["path"].as_str().unwrap_or("").to_string();
    let changes = match crate::git::service::GitService::new(&hpath, false)
        .status()
        .await
    {
        Ok(st) => {
            let s = &st.status;
            let paths: Vec<Vec<Option<String>>> =
                [&s.staged, &s.unstaged, &s.untracked, &s.conflicted]
                    .iter()
                    .map(|l| l.iter().map(|f| f.path.clone()).collect())
                    .collect();
            crate::git::parsers::count_changes(&paths)
        }
        Err(_) => 0,
    };
    let hp = std::path::Path::new(&hpath);
    let prev = crate::git::runner::run_git(
        hp,
        &["rev-parse", "--abbrev-ref", "@{-1}"],
        Default::default(),
    )
    .await
    .map(|o| crate::js::trim(&o).to_string())
    .unwrap_or_default();
    let all: Vec<String> = crate::git::runner::run_git(
        hp,
        &["for-each-ref", "--format=%(refname:short)", "refs/heads"],
        Default::default(),
    )
    .await
    .map(|o| {
        o.split('\n')
            .map(|x| crate::js::trim(x).to_string())
            .filter(|x| !x.is_empty())
            .collect()
    })
    .unwrap_or_default();
    let busy: Vec<String> = try_wt!(t.list(false).await)
        .iter()
        .filter(|w| w["prunable"] != json!(true))
        .filter_map(|w| w["branch"].as_str().map(str::to_string))
        .collect();
    let branches: Vec<String> = all.into_iter().filter(|b| !busy.contains(b)).collect();
    let name = std::path::Path::new(&hpath)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut holder = json!({
        "path": hpath,
        "name": name,
        "main": h["main"],
        "changes": changes,
        "previous": if !prev.is_empty() && prev != branch && branches.contains(&prev) { json!(prev) } else { Value::Null },
        "branches": branches,
    });
    if let Some(r) = repos::find_by_path(&env.user_data, &hpath) {
        holder["repoId"] = r["id"].clone();
    }
    Outcome::Ok(json!({ "holder": holder }))
}

/// `git:worktreeOpen`: a worktree opened as its own repository, carrying over the repository's settings.
pub async fn open(payload: &Value, env: &Env) -> Outcome {
    let (repo, t, p) = try_out!(trees(env, payload));
    let target = try_wt!(
        t.get(&try_out!(line(p.get("path"), "Worktree", 1024)))
            .await
    );
    if target["prunable"] == json!(true) {
        return Outcome::Err(super::common::unexpected(
            "git:worktreeOpen",
            "This worktree folder no longer exists.",
        ));
    }
    let tpath = target["path"].as_str().unwrap_or("").to_string();
    let existed = repos::find_by_path(&env.user_data, &tpath);
    let real = super::common::real_path(&tpath).unwrap_or(tpath);
    let rec = match &existed {
        Some(r) => r.clone(),
        None => repos::add(&env.user_data, &real),
    };
    let rid = rec["id"].as_str().unwrap_or("").to_string();
    if rid != repo.id {
        repos::set_worktree_parent(&env.user_data, &rid, Some(&repo.id), None);
    }
    if existed.is_none() {
        let s = repos::get(&env.user_data, &repo.id)
            .map(|r| r["settings"].clone())
            .unwrap_or(Value::Null);
        let keys = [
            "accountId",
            "remoteAuth",
            "commitSigning",
            "actionAuth",
            "signIn",
            "githubApp",
            "sshKeyPath",
            "apiBaseUrl",
            "runHooks",
        ];
        let patch: Vec<(&str, Option<Value>)> = keys
            .iter()
            .map(|k| (*k, s.get(*k).filter(|v| !v.is_null()).cloned()))
            .collect();
        repos::update_settings(&env.user_data, &rid, &patch);
    }
    let latest = repos::get(&env.user_data, &rid).unwrap_or(rec);
    Outcome::Ok(super::repos::summarize(env, &latest).await)
}

/// `git:worktreeRestore`: recreates a worktree whose folder was deleted outside the app.
pub async fn restore(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    try_out!(as_confirmed(p.get("confirmed")));
    let (rec, parent) = try_out!(parent_of(env, p.get("repoId")));
    let branch = try_out!(as_branch_name(p.get("branch"), "branch"));
    let switch_to = match p.get("switchHolderTo").and_then(Value::as_str) {
        Some(s) if !s.is_empty() => Some(try_out!(as_branch_name(
            p.get("switchHolderTo"),
            "switchHolderTo"
        ))),
        _ => None,
    };
    let rec_path = rec["path"].as_str().unwrap_or("").to_string();
    let rec_name = rec["name"].as_str().unwrap_or("").to_string();
    let not_empty = std::fs::read_dir(&rec_path)
        .map(|mut d| d.next().is_some())
        .unwrap_or(false);
    if not_empty {
        return Outcome::Err(Friendly {
            code: "folder-not-empty",
            title: "Folder Already There".into(),
            message: format!("{rec_path} exists again. Refresh to open it."),
            ..Default::default()
        });
    }
    let parent_id = parent["id"].as_str().unwrap_or("").to_string();
    let parent_name = parent["name"].as_str().map(str::to_string);
    let t = Worktrees::new(parent["path"].as_str().unwrap_or(""));
    try_wt!(t.prune().await);
    let taken = try_wt!(holder_of(&t, &branch, &rec_path).await);
    if let Some(h) = taken {
        let hpath = h["path"].as_str().unwrap_or("").to_string();
        let base = std::path::Path::new(&hpath)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let Some(to) = switch_to else {
            return Outcome::Err(Friendly {
                code: "branch-in-use",
                title: "Branch Is Checked Out Elsewhere".into(),
                message: format!("{branch} is checked out in {hpath}. A branch can be checked out in one folder at a time — pick another branch, or switch that folder to a different branch first."),
                ..Default::default()
            });
        };
        let g = crate::git::service::GitService::new(&hpath, false);
        let st = try_wt!(g.status().await.map_err(HistoryError::Git));
        let s = &st.status;
        let paths: Vec<Vec<Option<String>>> = [&s.staged, &s.unstaged, &s.untracked, &s.conflicted]
            .iter()
            .map(|l| l.iter().map(|f| f.path.clone()).collect())
            .collect();
        if crate::git::parsers::count_changes(&paths) > 0 {
            return Outcome::Err(Friendly {
                code: "holder-dirty",
                title: "Uncommitted Changes".into(),
                message: format!("{base} has uncommitted changes. Commit or stash them there first, then try again."),
                ..Default::default()
            });
        }
        try_wt!(g.switch_branch(&to).await);
        let who = repos::find_by_path(&env.user_data, &hpath).unwrap_or_else(|| parent.clone());
        log_operation(
            env,
            who["id"].as_str(),
            who["name"].as_str(),
            "Switch branch",
            "SUCCESS",
            format!("{branch} → {to} (to recreate worktree {rec_name})"),
        );
    }
    try_wt!(t.add(&rec_path, &branch, false, None).await);
    let rid = rec["id"].as_str().unwrap_or("").to_string();
    repos::set_worktree_parent(&env.user_data, &rid, Some(&parent_id), Some(Some(&branch)));
    log_operation(
        env,
        Some(&parent_id),
        parent_name.as_deref(),
        "Restore worktree",
        "SUCCESS",
        format!("{rec_path} ({branch})"),
    );
    let latest = repos::get(&env.user_data, &rid).unwrap_or(rec);
    Outcome::Ok(super::repos::summarize(env, &latest).await)
}
