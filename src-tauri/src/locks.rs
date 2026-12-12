//! Per-repository write lock: the original's `ctx.withLock(repo.id, …)` (src/main/context.ts),
//! taken at the front door so writes answered by Rust and writes still answered by the sidecar
//! never overlap on one repository. Calls queue in arrival order (tokio's Mutex is fair).

use once_cell::sync::Lazy;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

/// Every channel whose original handler runs under `ctx.withLock`. Checked against the
/// handlers' source by `locked_channels_match_the_original`.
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
    use super::LOCKED;
    use regex::Regex;

    /// Re-derives the list from src/main/ipc/*.ts: a handler is locked when its body calls withLock.
    #[test]
    fn locked_channels_match_the_original() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/main/ipc");
        let head = Regex::new(r"(?m)^    '([a-z]+:[A-Za-z]+)': async").unwrap();
        let mut found = Vec::new();
        for entry in std::fs::read_dir(&dir).expect("src/main/ipc") {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "ts") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let heads: Vec<(String, usize)> = head
                .captures_iter(&text)
                .map(|c| (c[1].to_string(), c.get(0).unwrap().start()))
                .collect();
            for (k, (channel, start)) in heads.iter().enumerate() {
                let end = heads.get(k + 1).map_or(text.len(), |h| h.1);
                if text[*start..end].contains("withLock(") {
                    found.push(channel.clone());
                }
            }
        }
        found.sort();
        let mut ours: Vec<String> = LOCKED.iter().map(|s| s.to_string()).collect();
        ours.sort();
        assert_eq!(
            ours, found,
            "update locks::LOCKED to match the original's withLock handlers"
        );
    }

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
