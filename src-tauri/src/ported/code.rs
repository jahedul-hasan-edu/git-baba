//! Diff, worktree, branch-comparison and code-browser reads (src/main/ipc/handlers.ts,
//! historyHandlers.ts, extraHandlers.ts). Checks run in the original's order: where the
//! original writes `graphGit(p).method(check(x))`, the repository is looked up first.

use super::common::{
    as_enum, as_object, as_string, as_string_array, git, truthy, Outcome, StrOpts,
};
use super::history::{as_ref, finish};
use super::Env;
use serde_json::Value;

macro_rules! try_out {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(f) => return Outcome::Err(f),
        }
    };
}

fn path_arg(v: Option<&Value>) -> Result<String, super::common::Friendly> {
    as_string(
        v,
        "path",
        StrOpts {
            trim: false,
            ..Default::default()
        },
    )
}

pub async fn diff_file(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    let area = try_out!(as_enum(
        p.get("area"),
        "area",
        &["staged", "unstaged", "untracked", "conflicted"]
    ));
    let path = try_out!(path_arg(p.get("path")));
    finish(g.diff_file(&path, &area).await)
}

pub async fn worktrees(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    Outcome::Ok(serde_json::to_value(g.worktrees().await).expect("serializable"))
}

pub async fn branch_changes(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    let branch = try_out!(as_ref(p.get("branch"), "branch"));
    let base = if truthy(p.get("base")) {
        Some(try_out!(as_ref(p.get("base"), "base branch")))
    } else {
        None
    };
    finish(g.branch_changes(&branch, base.as_deref()).await)
}

pub async fn merge_forecast(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    let branch = try_out!(as_ref(p.get("branch"), "branch"));
    let base = try_out!(as_ref(p.get("base"), "base branch"));
    finish(g.merge_forecast(&branch, &base).await)
}

pub async fn info(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    let r = if truthy(p.get("ref")) {
        Some(try_out!(as_ref(p.get("ref"), "branch")))
    } else {
        None
    };
    finish(g.code_info(r.as_deref()).await)
}

pub async fn tree(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let empty = Value::String(String::new());
    let raw = match p.get("path") {
        None | Some(Value::Null) => Some(&empty),
        v => v,
    };
    let dir = try_out!(as_string(
        raw,
        "path",
        StrOpts {
            min: 0,
            max: 4096,
            trim: false,
            ..Default::default()
        }
    ));
    if p.get("local") == Some(&Value::Bool(true)) {
        // The working-folder listing (sorted with localeCompare) is not ported yet.
        return Outcome::Fallback;
    }
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    let r = try_out!(as_ref(p.get("ref"), "branch"));
    finish(g.code_tree(&r, &dir).await)
}

pub async fn last_commits(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    let r = try_out!(as_ref(p.get("ref"), "branch"));
    let paths = try_out!(as_string_array(p.get("paths"), "paths", 200));
    finish(g.code_last_commits(&r, &paths).await)
}

pub async fn file(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let file = try_out!(path_arg(p.get("path")));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    if p.get("local") == Some(&Value::Bool(true)) {
        return finish(g.local_file(&file).await);
    }
    let r = try_out!(as_ref(p.get("ref"), "branch"));
    finish(g.code_file(&r, &file).await)
}

pub async fn search(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let query = try_out!(as_string(
        p.get("query"),
        "search",
        StrOpts {
            min: 2,
            max: 200,
            ..Default::default()
        }
    ));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    if p.get("local") == Some(&Value::Bool(true)) {
        return finish(g.local_search(&query).await);
    }
    let r = try_out!(as_ref(p.get("ref"), "branch"));
    finish(g.code_search(&r, &query).await)
}

pub async fn bytes(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let r = if p.get("ref") == Some(&Value::Null) || p.get("local") == Some(&Value::Bool(true)) {
        None
    } else {
        Some(try_out!(as_string(
            p.get("ref"),
            "ref",
            StrOpts {
                max: 255,
                ..Default::default()
            }
        )))
    };
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    let path = try_out!(path_arg(p.get("path")));
    finish(g.file_bytes(r.as_deref(), &path).await)
}

pub async fn file_history(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    let r = if truthy(p.get("ref")) {
        Some(try_out!(as_ref(p.get("ref"), "branch")))
    } else {
        None
    };
    let path = try_out!(path_arg(p.get("path")));
    finish(g.file_history(r.as_deref(), &path).await)
}
