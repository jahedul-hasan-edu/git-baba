//! Transplant channels (src/main/ipc/handlers.ts `git:transplant*`).

use super::common::{
    as_confirmed, as_enum, as_int, as_object, as_string, as_string_array, git_repo,
    record_operation, Friendly, Outcome, StrOpts,
};
use super::Env;
use crate::git::history::HistoryError;
use crate::git::service::GitService;
use crate::git::transplant::{PickFile, Transplant};
use crate::git::worktrees::{same, Worktrees};
use serde_json::Value;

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

fn s(v: Option<&Value>, name: &str, max: usize) -> Result<String, Friendly> {
    as_string(
        v,
        name,
        StrOpts {
            max,
            ..Default::default()
        },
    )
}

/// `gitForTarget`: applying straight onto a branch checked out in another worktree runs in that folder.
async fn git_for_target(repo_path: &str, g: GitService, into: &str, target: &str) -> GitService {
    if into != "target" {
        return g;
    }
    if let Ok(st) = g.status().await {
        if st.status.branch.as_deref() == Some(target) {
            return g;
        }
    }
    let list = Worktrees::new(repo_path)
        .list(false)
        .await
        .unwrap_or_default();
    match list.iter().find(|w| {
        w["branch"].as_str() == Some(target)
            && w["prunable"] != Value::Bool(true)
            && !same(w["path"].as_str().unwrap_or(""), repo_path)
    }) {
        Some(h) => GitService::new(h["path"].as_str().unwrap_or(""), false),
        None => g,
    }
}

fn js_str(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        None => "undefined".into(),
        Some(v) => crate::ported::github::js_string(v),
    }
}

fn opts(p: &serde_json::Map<String, Value>) -> Result<Transplant, Friendly> {
    let into = as_enum(p.get("into"), "into", &["new-branch", "target"])?;
    Ok(Transplant {
        target: s(p.get("target"), "target", 255)?,
        into_new_branch: into == "new-branch",
        new_branch: match p.get("newBranch") {
            None => None,
            v => Some(s(v, "branch", 200)?),
        },
        expected_target: s(p.get("expectedTarget"), "target commit", 64)?,
        return_to_current: p.get("returnToCurrent") == Some(&Value::Bool(true)),
    })
}

fn summary(r: &Value, what: String) -> String {
    let backup = r["backupRef"]
        .as_str()
        .map(|b| format!(" · backup {b}"))
        .unwrap_or_default();
    format!("{what} → {}{backup}", r["branch"].as_str().unwrap_or(""))
}

pub async fn preview(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (_, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let source = try_out!(s(p.get("source"), "source", 255));
    let base = try_out!(s(p.get("base"), "base", 255));
    let target = try_out!(s(p.get("target"), "target", 255));
    Outcome::Ok(try_git!(
        g.transplant_preview(&source, &base, &target).await
    ))
}

pub async fn transplant(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    try_out!(as_confirmed(p.get("confirmed")));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    try_out!(as_enum(p.get("into"), "into", &["new-branch", "target"]));
    let tg = git_for_target(
        &repo.path,
        g,
        &js_str(p.get("into")),
        &js_str(p.get("target")),
    )
    .await;
    let o = try_out!(opts(p));
    let commits = try_out!(as_string_array(p.get("commits"), "commits", 500));
    let r = try_git!(tg.transplant(&o, &commits).await);
    let status = if r["outcome"] == "done" {
        "SUCCESS"
    } else {
        "WARNING"
    };
    let n = r["applied"].as_i64().unwrap_or(0);
    record_operation(
        env,
        &repo,
        "Transplant commits",
        status,
        summary(&r, format!("{n} commit(s)")),
    );
    Outcome::Ok(r)
}

pub async fn pick(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    try_out!(as_confirmed(p.get("confirmed")));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let list = match p.get("selection").and_then(Value::as_array) {
        Some(a) if !a.is_empty() && a.len() <= 5000 => a,
        _ => return Outcome::Err(Friendly::invalid("Invalid selection")),
    };
    let mut selection = Vec::with_capacity(list.len());
    for x in list {
        let o = try_out!(x
            .as_object()
            .ok_or_else(|| Friendly::invalid("selection must be an object")));
        let path = try_out!(as_string(
            o.get("path"),
            "path",
            StrOpts {
                max: 4096,
                trim: false,
                ..Default::default()
            }
        ));
        let old_path = match o.get("oldPath") {
            None => None,
            v => Some(try_out!(as_string(
                v,
                "path",
                StrOpts {
                    max: 4096,
                    trim: false,
                    ..Default::default()
                }
            ))),
        };
        let hunks = match o.get("hunks") {
            None => None,
            Some(h) => {
                let items = h
                    .as_array()
                    .map(|a| &a[..a.len().min(10_000)])
                    .unwrap_or(&[]);
                let mut out = Vec::with_capacity(items.len());
                for hh in items {
                    let ho = try_out!(hh
                        .as_object()
                        .ok_or_else(|| Friendly::invalid("hunk must be an object")));
                    let n = try_out!(as_int(ho.get("hunk"), "hunk", 0, 100_000)) as usize;
                    let lines = match ho.get("lines") {
                        None => None,
                        Some(v) => {
                            let ls = v
                                .as_array()
                                .map(|a| &a[..a.len().min(200_000)])
                                .unwrap_or(&[]);
                            let mut l = Vec::with_capacity(ls.len());
                            for x in ls {
                                l.push(try_out!(as_int(Some(x), "line", 0, 10_000_000)) as usize);
                            }
                            Some(l)
                        }
                    };
                    out.push((n, lines));
                }
                Some(out)
            }
        };
        selection.push(PickFile {
            path,
            old_path,
            hunks,
        });
    }
    let tg = git_for_target(
        &repo.path,
        g,
        &js_str(p.get("into")),
        &js_str(p.get("target")),
    )
    .await;
    let source = try_out!(s(p.get("source"), "source", 255));
    let base = try_out!(s(p.get("base"), "base", 255));
    let o = try_out!(opts(p));
    let message = try_out!(s(p.get("message"), "message", 5000));
    let r = try_git!(
        tg.transplant_pick(&o, &source, &base, &message, &selection)
            .await
    );
    let status = if r["outcome"] == "done" {
        "SUCCESS"
    } else {
        "WARNING"
    };
    record_operation(
        env,
        &repo,
        "Pick changes",
        status,
        summary(&r, format!("{} file(s)", selection.len())),
    );
    Outcome::Ok(r)
}
