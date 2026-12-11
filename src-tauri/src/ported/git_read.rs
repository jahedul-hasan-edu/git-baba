//! Read-only git channels from src/main/ipc/handlers.ts: status, identity, branches, log, stash list.
//! A git failure becomes a friendly error (git/errors.rs), as in the original.

use super::common::{as_int, as_object, git, Outcome};
use super::Env;
use serde_json::Value;

fn to_value<T: serde::Serialize>(v: T) -> Value {
    serde_json::to_value(v).expect("serializable")
}

macro_rules! try_out {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(f) => return Outcome::Err(f),
        }
    };
}

macro_rules! git_ok {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(e) => return Outcome::Git(e),
        }
    };
}

pub async fn status(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    Outcome::Ok(to_value(git_ok!(g.status().await)))
}

pub async fn identity(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    Outcome::Ok(to_value(g.identity().await))
}

pub async fn branches(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    Outcome::Ok(to_value(git_ok!(g.branches().await)))
}

pub async fn log(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    // Validated before the repository is looked up, as in the original.
    let limit = match p.get("limit") {
        None => 200,
        Some(v) => try_out!(as_int(Some(v), "limit", 1, 2000)),
    };
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    Outcome::Ok(to_value(git_ok!(g.log(limit as u32).await)))
}

pub async fn stash_list(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    Outcome::Ok(to_value(git_ok!(g.stash_list().await)))
}

/// `git:remotes`: URLs are redacted (a remote may carry credentials).
pub async fn remotes(payload: &Value, env: &Env) -> Outcome {
    use crate::redact::redact_secrets;
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    let mut list = git_ok!(g.remotes().await);
    for r in &mut list {
        r.fetch_url = redact_secrets(&r.fetch_url, &[]);
        r.push_url = redact_secrets(&r.push_url, &[]);
    }
    Outcome::Ok(to_value(list))
}

pub async fn branch_origins(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    Outcome::Ok(to_value(git_ok!(g.branch_origins().await)))
}

// ---------------- graph:* (src/main/ipc/extraHandlers.ts) ----------------

pub async fn graph_refs(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    Outcome::Ok(to_value(git_ok!(g.graph_refs().await)))
}

pub async fn graph_tips(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    Outcome::Ok(to_value(git_ok!(g.ref_tips().await)))
}

pub async fn graph_recent_tags(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    let limit = match p.get("limit") {
        None => 15,
        Some(v) => try_out!(as_int(Some(v), "limit", 1, 100)),
    };
    Outcome::Ok(to_value(git_ok!(g.recent_tags(limit).await)))
}

pub async fn graph_authors(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    Outcome::Ok(to_value(git_ok!(g.graph_authors().await)))
}
