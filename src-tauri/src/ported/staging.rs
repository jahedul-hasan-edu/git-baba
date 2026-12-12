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
