//! Channels ported to Rust. Each one is switched on only after `npm run gate` replays every
//! case recorded from the original (src/main) and they all match.
//! To add a unit: write the handler, add its channel to `CHANNELS` and `dispatch`, add inputs to
//! cases/inputs.jsonl, run `npm run record`, then `npm run gate`.

mod accounts;
mod app_info;
pub mod auth;
mod branch_flows;
mod branches;
mod code;
mod commit;
pub mod common;
mod confirm;
mod conflicts;
mod git_read;
mod github;
mod history;
mod history_actions;
mod pull;
mod push;
mod ssh;
mod staging;
pub mod vault;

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
    /// Where operations go for the history (`ctx.recordOperation`); the sidecar owns that log.
    /// Each message: { repoId, repoName, operation, status, summary }.
    pub op_log: Option<tokio::sync::mpsc::UnboundedSender<Value>>,
    /// Sign-ins the original still holds (auth.rs): None when there is no sidecar.
    pub bridge: Option<auth::Bridge>,
    /// The home folder for SSH keys and global git settings: None for the user's own. The gate
    /// points it at its fixtures.
    pub home: Option<PathBuf>,
    /// The master key (base64) of the sidecar's secret files: saved sign-ins. None without a keychain.
    pub secrets_key: Option<String>,
    /// Tests only: the one CA the GitHub client trusts (the gate's local stand-in), as PEM.
    /// None in the app: the system's trust store.
    pub github_ca: Option<String>,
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
    "git:diffFile",
    "history:worktrees",
    "graph:branchChanges",
    "graph:mergeForecast",
    "code:info",
    "code:tree",
    "code:lastCommits",
    "code:file",
    "code:search",
    "code:bytes",
    "code:fileHistory",
    "git:stage",
    "git:unstage",
    "git:stageAll",
    "git:unstageAll",
    "git:discard",
    "git:applySelection",
    "git:stashPush",
    "git:stashApply",
    "git:stashDrop",
    "git:createBranch",
    "git:renameBranch",
    "git:switchBranch",
    "git:deleteBranch",
    "commit:prepare",
    "commit:execute",
    "push:prepare",
    "push:execute",
    "git:fetch",
    "pull:prepare",
    "pull:execute",
    "pull:cancel",
    "git:switchPreview",
    "git:switchExecute",
    "git:switchSession",
    "git:switchFinish",
    "git:switchUndo",
    "git:mergePreview",
    "git:mergeExecute",
    "git:fastForwardBranch",
    "git:publishPreview",
    "git:publishExecute",
    "git:deletePreview",
    "git:deleteExecute",
    "ssh:listKeys",
    "ssh:matchPublicKey",
    "ssh:useForRepo",
    "ssh:generateKey",
    "ssh:testConnection",
    "ssh:signingConfig",
    "ssh:useForSigning",
    "history:cherryPick",
    "history:revert",
    "history:resetPreview",
    "history:reset",
    "history:undoReset",
    "history:rebasePreview",
    "history:rebase",
    "history:checkout",
    "history:createTag",
    "history:addWorktree",
    "history:remoteUrl",
    "push:dropFilePreview",
    "push:dropFile",
    "push:undoDropFile",
    "push:recheck",
    "conflict:get",
    "conflict:write",
    "conflict:takeSide",
    "conflict:markResolved",
    "conflict:overview",
    "conflict:takeSideAll",
    "conflict:markAllResolved",
    "conflict:undo",
    "conflict:prepareContinue",
    "conflict:continue",
    "conflict:abort",
    "gh:context",
    "gh:prChecks",
    "gh:prCommits",
    "gh:prFiles",
    "gh:prMetadata",
    "gh:repoTags",
    "gh:remoteAhead",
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
        "git:diffFile" => code::diff_file(payload, env).await,
        "history:worktrees" => code::worktrees(payload, env).await,
        "graph:branchChanges" => code::branch_changes(payload, env).await,
        "graph:mergeForecast" => code::merge_forecast(payload, env).await,
        "code:info" => code::info(payload, env).await,
        "code:tree" => code::tree(payload, env).await,
        "code:lastCommits" => code::last_commits(payload, env).await,
        "code:file" => code::file(payload, env).await,
        "code:search" => code::search(payload, env).await,
        "code:bytes" => code::bytes(payload, env).await,
        "code:fileHistory" => code::file_history(payload, env).await,
        "git:stage" => staging::stage(payload, env).await,
        "git:unstage" => staging::unstage(payload, env).await,
        "git:stageAll" => staging::stage_all(payload, env).await,
        "git:unstageAll" => staging::unstage_all(payload, env).await,
        "git:discard" => staging::discard(payload, env).await,
        "git:applySelection" => staging::apply_selection(payload, env).await,
        "git:stashPush" => staging::stash_push(payload, env).await,
        "git:stashApply" => staging::stash_apply(payload, env).await,
        "git:stashDrop" => staging::stash_drop(payload, env).await,
        "git:createBranch" => branches::create(payload, env).await,
        "git:renameBranch" => branches::rename(payload, env).await,
        "git:switchBranch" => branches::switch(payload, env).await,
        "git:deleteBranch" => branches::delete(payload, env).await,
        "commit:prepare" => commit::prepare(payload, env).await,
        "commit:execute" => commit::execute(payload, env).await,
        "push:prepare" => push::prepare(payload, env).await,
        "push:execute" => push::execute(payload, env).await,
        "git:fetch" => pull::fetch(payload, env).await,
        "pull:prepare" => pull::prepare(payload, env).await,
        "pull:execute" => pull::execute(payload, env).await,
        "pull:cancel" => pull::cancel(payload, env).await,
        "git:switchPreview" => branch_flows::switch_preview(payload, env).await,
        "git:switchExecute" => branch_flows::switch_execute(payload, env).await,
        "git:switchSession" => branch_flows::switch_session(payload, env).await,
        "git:switchFinish" => branch_flows::switch_finish(payload, env).await,
        "git:switchUndo" => branch_flows::switch_undo(payload, env).await,
        "git:mergePreview" => branch_flows::merge_preview(payload, env).await,
        "git:mergeExecute" => branch_flows::merge_execute(payload, env).await,
        "git:fastForwardBranch" => branch_flows::fast_forward_branch(payload, env).await,
        "git:publishPreview" => branch_flows::publish_preview(payload, env).await,
        "git:publishExecute" => branch_flows::publish_execute(payload, env).await,
        "git:deletePreview" => branch_flows::delete_preview(payload, env).await,
        "git:deleteExecute" => branch_flows::delete_execute(payload, env).await,
        "ssh:listKeys" => ssh::list_keys(payload, env).await,
        "ssh:matchPublicKey" => ssh::match_public_key(payload, env).await,
        "ssh:useForRepo" => ssh::use_for_repo(payload, env).await,
        "ssh:generateKey" => ssh::generate_key(payload, env).await,
        "ssh:testConnection" => ssh::test_connection(payload, env).await,
        "ssh:signingConfig" => ssh::signing_config(payload, env).await,
        "ssh:useForSigning" => ssh::use_for_signing(payload, env).await,
        "history:cherryPick" => history_actions::cherry_pick(payload, env).await,
        "history:revert" => history_actions::revert(payload, env).await,
        "history:resetPreview" => history_actions::reset_preview(payload, env).await,
        "history:reset" => history_actions::reset(payload, env).await,
        "history:undoReset" => history_actions::undo_reset(payload, env).await,
        "history:rebasePreview" => history_actions::rebase_preview(payload, env).await,
        "history:rebase" => history_actions::rebase(payload, env).await,
        "history:checkout" => history_actions::checkout(payload, env).await,
        "history:createTag" => history_actions::create_tag(payload, env).await,
        "history:addWorktree" => history_actions::add_worktree(payload, env).await,
        "history:remoteUrl" => history_actions::remote_url(payload, env).await,
        "push:dropFilePreview" => history_actions::drop_file_preview(payload, env).await,
        "push:dropFile" => history_actions::drop_file(payload, env).await,
        "push:undoDropFile" => history_actions::undo_drop_file(payload, env).await,
        "push:recheck" => history_actions::recheck(payload, env).await,
        "conflict:get" => conflicts::get(payload, env).await,
        "conflict:write" => conflicts::write(payload, env).await,
        "conflict:takeSide" => conflicts::take_side(payload, env).await,
        "conflict:markResolved" => conflicts::mark_resolved(payload, env).await,
        "conflict:overview" => conflicts::overview(payload, env).await,
        "conflict:takeSideAll" => conflicts::take_side_all(payload, env).await,
        "conflict:markAllResolved" => conflicts::mark_all_resolved(payload, env).await,
        "conflict:undo" => conflicts::undo(payload, env).await,
        "conflict:prepareContinue" => conflicts::prepare_continue(payload, env).await,
        "conflict:continue" => conflicts::continue_(payload, env).await,
        "conflict:abort" => conflicts::abort(payload, env).await,
        "gh:context" => github::context(payload, env).await,
        "gh:prChecks" => github::pr_checks(payload, env).await,
        "gh:prCommits" => github::pr_commits(payload, env).await,
        "gh:prFiles" => github::pr_files(payload, env).await,
        "gh:prMetadata" => github::pr_metadata(payload, env).await,
        "gh:repoTags" => github::repo_tags(payload, env).await,
        "gh:remoteAhead" => github::remote_ahead(payload, env).await,
        "git:stashList" => git_read::stash_list(payload, env).await,
        _ => return None,
    };
    match outcome {
        Outcome::Ok(data) => Some(json!({ "ok": true, "data": data })),
        Outcome::Done => Some(json!({ "ok": true })),
        Outcome::Err(e) => Some(json!({ "ok": false, "error": e.to_json() })),
        Outcome::Git(e) => Some(json!({
            "ok": false,
            "error": crate::git::errors::friendly_from_git_error(
                &crate::git::errors::operation_name(channel),
                &e
            )
        })),
        Outcome::Error(v) => Some(json!({ "ok": false, "error": v })),
        Outcome::Fallback => None,
    }
}
