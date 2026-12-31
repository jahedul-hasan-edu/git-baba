//! git:stage, git:unstage, git:stageAll, git:unstageAll (src/main/ipc/handlers.ts).
//! The original checks `paths` inside its lock, after the repository lookup; so does this.

use super::common::{as_object, as_string_array, git, Outcome};
use super::Env;
use crate::git::history::HistoryError;
use serde_json::Value;

macro_rules! try_out {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(f) => return Outcome::Err(f),
        }
    };
}

/// The handlers return nothing (`undefined`): the result carries no `data`.
fn done(r: Result<(), HistoryError>) -> Outcome {
    match r {
        Ok(()) => Outcome::Done,
        Err(HistoryError::App(f)) => Outcome::Err(f),
        Err(HistoryError::Git(e)) => Outcome::Git(e),
    }
}

pub async fn stage(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    let paths = try_out!(as_string_array(p.get("paths"), "paths", 5000));
    done(g.stage(&paths).await)
}

pub async fn unstage(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    let paths = try_out!(as_string_array(p.get("paths"), "paths", 5000));
    done(g.unstage(&paths).await)
}

pub async fn stage_all(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    done(g.stage_all().await)
}

pub async fn unstage_all(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    done(g.unstage_all().await)
}

use super::common::{
    as_confirmed, as_enum, as_int, as_string, backup_stamp, git_repo, record_operation, Friendly,
    StrOpts,
};
use serde_json::json;

/// A write's answer, or the Outcome for its error.
fn answer<T>(r: Result<T, HistoryError>) -> Result<T, Outcome> {
    match r {
        Ok(v) => Ok(v),
        Err(HistoryError::App(f)) => Err(Outcome::Err(f)),
        Err(HistoryError::Git(e)) => Err(Outcome::Git(e)),
    }
}

/// Where the copies of the files one action removes go.
pub fn backup_dir(env: &Env, repo_id: &str) -> std::path::PathBuf {
    env.user_data
        .join("discard-backups")
        .join(repo_id)
        .join(backup_stamp())
}

pub async fn discard(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    try_out!(as_confirmed(p.get("confirmed")));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let paths = try_out!(as_string_array(p.get("paths"), "paths", 5000));
    if paths.is_empty() {
        return Outcome::Err(Friendly::invalid("No files selected"));
    }
    let backup_dir = backup_dir(env, &repo.id);
    let backed_up = match answer(g.discard(&paths, &backup_dir).await) {
        Ok(n) => n,
        Err(o) => return o,
    };
    record_operation(
        env,
        &repo,
        "Discard changes",
        "SUCCESS",
        format!("{} file(s) discarded; {} backed up", paths.len(), backed_up),
    );
    Outcome::Ok(
        json!({ "backedUp": backed_up as i64, "backupDir": backup_dir.display().to_string() }),
    )
}

pub async fn apply_selection(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let action = try_out!(as_enum(
        p.get("action"),
        "action",
        &["stage", "unstage", "discard"]
    ));
    if action == "discard" {
        try_out!(as_confirmed(p.get("confirmed")));
    }
    let list = match p.get("selection").and_then(Value::as_array) {
        Some(a) if !a.is_empty() && a.len() <= 2000 => a,
        _ => return Outcome::Err(Friendly::invalid("Invalid selection")),
    };
    let mut selection = Vec::with_capacity(list.len());
    for x in list {
        let o = try_out!(x
            .as_object()
            .ok_or_else(|| Friendly::invalid("selection must be an object")));
        let hunk = try_out!(as_int(o.get("hunk"), "hunk", 0, 100_000)) as usize;
        let lines = match o.get("lines") {
            None => None,
            Some(v) => {
                let items = v
                    .as_array()
                    .map(|a| &a[..a.len().min(200_000)])
                    .unwrap_or(&[]);
                let mut out = Vec::with_capacity(items.len());
                for n in items {
                    out.push(try_out!(as_int(Some(n), "line", 0, 10_000_000)) as usize);
                }
                Some(out)
            }
        };
        selection.push((hunk, lines));
    }
    let file = try_out!(as_string(
        p.get("path"),
        "path",
        StrOpts {
            trim: false,
            ..Default::default()
        }
    ));
    let backup_file = (action == "discard").then(|| {
        env.user_data
            .join("discard-backups")
            .join(&repo.id)
            .join(format!("{}-partial.patch", backup_stamp()))
    });
    let lines = match answer(
        g.apply_selection(&file, &action, &selection, backup_file.as_deref())
            .await,
    ) {
        Ok(n) => n,
        Err(o) => return o,
    };
    if action == "discard" {
        let saved = backup_file
            .as_ref()
            .map(|f| f.display().to_string())
            .unwrap_or_default();
        record_operation(
            env,
            &repo,
            "Discard lines",
            "SUCCESS",
            format!("{lines} line(s) of {file}; patch saved to {saved}"),
        );
    }
    Outcome::Ok(
        json!({ "lines": lines, "backupFile": backup_file.map(|f| f.display().to_string()) }),
    )
}

use super::common::{as_boolean, as_line, truthy};

pub async fn stash_push(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let message = if truthy(p.get("message")) {
        try_out!(as_line(
            p.get("message"),
            "message",
            StrOpts {
                max: 200,
                ..Default::default()
            }
        ))
    } else {
        String::new()
    };
    let untracked = try_out!(as_boolean(p.get("includeUntracked"), "includeUntracked"));
    if let Err(o) = answer(g.stash_push(&message, untracked).await) {
        return o;
    }
    let summary = if message.is_empty() {
        "Changes stashed".to_string()
    } else {
        message
    };
    record_operation(env, &repo, "Stash", "SUCCESS", summary);
    Outcome::Done
}

pub async fn stash_apply(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let index = try_out!(as_int(p.get("index"), "index", 0, 10_000));
    let pop = try_out!(as_boolean(p.get("pop"), "pop"));
    if let Err(o) = answer(g.stash_apply(index, pop).await) {
        return o;
    }
    let op = if pop { "Stash pop" } else { "Stash apply" };
    record_operation(env, &repo, op, "SUCCESS", format!("stash@{{{index}}}"));
    Outcome::Done
}

pub async fn stash_drop(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    try_out!(as_confirmed(p.get("confirmed")));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let index = try_out!(as_int(p.get("index"), "index", 0, 10_000));
    if let Err(o) = answer(g.stash_drop(index).await) {
        return o;
    }
    record_operation(
        env,
        &repo,
        "Stash drop",
        "SUCCESS",
        format!("stash@{{{index}}}"),
    );
    Outcome::Done
}
