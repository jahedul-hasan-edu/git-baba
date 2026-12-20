//! Per-repository write lock, taken at the front door so writes never overlap on one repository.
//! Calls queue in arrival order (tokio's Mutex is fair).

use once_cell::sync::Lazy;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

/// Every channel that writes to a repository.
pub const LOCKED: &[&str] = &[
    "code:deleteFile",
    "code:writeFile",
    "commit:execute",
    "conflict:abort",
    "conflict:continue",
    "conflict:markAllResolved",
    "conflict:markResolved",
    "conflict:takeSide",
    "conflict:takeSideAll",
    "conflict:undo",
    "conflict:write",
    "gh:prCli",
    "git:applySelection",
    "git:createBranch",
    "git:deleteBranch",
    "git:deleteExecute",
    "git:discard",
    "git:fastForwardBranch",
    "git:fetch",
    "git:mergeExecute",
    "git:publishExecute",
    "git:renameBranch",
    "git:stage",
    "git:stageAll",
    "git:stashApply",
    "git:stashDrop",
    "git:stashPush",
    "git:switchBranch",
    "git:switchExecute",
    "git:switchFinish",
    "git:switchUndo",
    "git:transplant",
    "git:transplantPick",
    "git:unstage",
    "git:unstageAll",
    "git:worktreeAdd",
    "git:worktreeRemove",
    "git:worktreeRestore",
    "git:worktreeSync",
    "history:addWorktree",
    "history:checkout",
    "history:cherryPick",
    "history:createTag",
    "history:rebase",
    "history:reset",
    "history:revert",
    "history:undoReset",
    "pull:execute",
    "pull:prepare",
    "push:dropFile",
    "push:execute",
    "push:undoDropFile",
];

static LOCKS: Lazy<Mutex<HashMap<String, Arc<AsyncMutex<()>>>>> = Lazy::new(Default::default);

/// Waits for the repository named by `payload.repoId` when `channel` writes; None otherwise
/// (or when the payload names no repository: the handler rejects it without touching git).
pub async fn acquire(channel: &str, payload: &Value) -> Option<OwnedMutexGuard<()>> {
    if !LOCKED.contains(&channel) {
        return None;
    }
    let id = crate::js::trim(payload.get("repoId")?.as_str()?).to_string();
    let lock = {
        let mut map = LOCKS.lock().unwrap_or_else(|e| e.into_inner());
        map.entry(id).or_default().clone()
    };
    Some(lock.lock_owned().await)
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn writes_to_one_repo_queue() {
        let p = serde_json::json!({ "repoId": "lockTestRepo1" });
        let g = super::acquire("git:stage", &p).await.expect("locked");
        let waiting = tokio::spawn(async move {
            super::acquire(
                "git:unstage",
                &serde_json::json!({ "repoId": " lockTestRepo1 " }),
            )
            .await
            .is_some()
        });
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(!waiting.is_finished(), "second write must wait");
        drop(g);
        assert!(waiting.await.unwrap());
        assert!(
            super::acquire("git:status", &p).await.is_none(),
            "reads never wait"
        );
    }
}
