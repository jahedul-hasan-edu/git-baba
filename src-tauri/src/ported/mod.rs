//! Channels ported to Rust. Each one is switched on only after `npm run gate` replays every
//! case recorded from the original (src/main) and they all match.
//! To add a unit: write the handler, add its channel to `CHANNELS` and `dispatch`, add inputs to
//! cases/inputs.jsonl, run `npm run record`, then `npm run gate`.

mod app_info;
pub mod common;
mod git_read;
mod history;

use common::Outcome;
use serde_json::{json, Value};
use std::path::PathBuf;

/// What a ported handler may read from the running app.
#[derive(Clone, Debug)]
pub struct Env {
    pub version: String,
    /// Whether secrets can be stored (an OS-keychain key is present).
    pub encryption_available: bool,
    /// The app's data folder (repositories.json and friends).
    pub user_data: PathBuf,
}

/// Every channel Rust answers. Anything else goes to the Node sidecar.
pub const CHANNELS: &[&str] = &[
    "app:info",
    "git:status",
    "git:identity",
    "git:branches",
    "git:log",
    "git:stashList",
    "git:remotes",
    "git:branchOrigins",
    "graph:refs",
    "graph:tips",
    "graph:recentTags",
    "graph:authors",
    "graph:log",
    "graph:decorate",
    "graph:commit",
    "graph:compare",
    "graph:fileAt",
    "graph:blame",
];

/// Runs a ported channel. `None` = not ported, or the port hands this call to the original.
/// Returns the same `Result` envelope as src/main/ipc/register.ts.
pub async fn dispatch(channel: &str, payload: &Value, env: &Env) -> Option<Value> {
    let outcome = match channel {
        "app:info" => Outcome::Ok(app_info::app_info(env).await),
        "git:status" => git_read::status(payload, env).await,
        "git:identity" => git_read::identity(payload, env).await,
        "git:branches" => git_read::branches(payload, env).await,
        "git:log" => git_read::log(payload, env).await,
        "git:remotes" => git_read::remotes(payload, env).await,
        "git:branchOrigins" => git_read::branch_origins(payload, env).await,
        "graph:refs" => git_read::graph_refs(payload, env).await,
        "graph:tips" => git_read::graph_tips(payload, env).await,
        "graph:recentTags" => git_read::graph_recent_tags(payload, env).await,
        "graph:authors" => git_read::graph_authors(payload, env).await,
        "graph:log" => history::log(payload, env).await,
        "graph:decorate" => history::decorate(payload, env).await,
        "graph:commit" => history::commit(payload, env).await,
        "graph:compare" => history::compare(payload, env).await,
        "graph:fileAt" => history::file_at(payload, env).await,
        "graph:blame" => history::blame(payload, env).await,
        "git:stashList" => git_read::stash_list(payload, env).await,
        _ => return None,
    };
    match outcome {
        Outcome::Ok(data) => Some(json!({ "ok": true, "data": data })),
        Outcome::Err(e) => Some(json!({ "ok": false, "error": e.to_json() })),
        Outcome::Git(e) => Some(json!({
            "ok": false,
            "error": crate::git::errors::friendly_from_git_error(
                &crate::git::errors::operation_name(channel),
                &e
            )
        })),
        Outcome::Fallback => None,
    }
}
