//! The front door: the single IPC entry point, mirroring the Electron preload's
//! `invoke(channel, payload)`. Ported channels run in Rust; everything else falls back to
//! the original backend in the Node sidecar, so the app works at every step of the port.
//!
//! Kill switch: GB_FORCE_SIDECAR="app:info,repo:list" (or "*") sends those channels back to
//! the original without a rebuild. GB_FALLBACK_JOURNAL=<file> appends every channel that fell
//! back, one per line: the port is finished when that file stays empty.
//!
//! Writes take the repository's lock here (locks.rs), so ported write handlers do not lock.

use crate::ported::{self, Env};
use crate::sidecar::{unavailable, Sidecar};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value};
use std::io::Write;
use std::sync::Arc;

// Kept in sync with CHANNEL_PATTERN in src/shared/api.ts and src/preload/preload.ts.
static CHANNEL_PATTERN: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"^(app|dialog|repo|git|commit|push|pull|conflict|pr|github|ssh|history|shell|accounts|create|clone|graph|session|gh|code|notify|providers|term):[A-Za-z]+$")
        .expect("valid channel pattern")
});

static FORCED: Lazy<Vec<String>> = Lazy::new(|| {
    std::env::var("GB_FORCE_SIDECAR")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
});

pub struct Backend {
    pub env: Env,
    /// The original backend; None when it could not start.
    pub sidecar: Option<Arc<Sidecar>>,
}

/// Channels that share a one-time review id (ported/confirm.rs): a review and its confirm must be
/// answered by the same side, so forcing one of them forces the whole group.
const TOGETHER: &[&[&str]] = &[
    &["commit:prepare", "commit:execute"],
    &["push:prepare", "push:execute"],
    &["pull:prepare", "pull:execute", "pull:cancel"],
    &["git:switchPreview", "git:switchExecute"],
    &["git:mergePreview", "git:mergeExecute"],
    &["git:publishPreview", "git:publishExecute"],
    &["git:deletePreview", "git:deleteExecute"],
    // One notification center: its channels share the poller and the file.
    &[
        "notify:feed",
        "notify:page",
        "notify:markAllRead",
        "notify:clear",
        "notify:refresh",
        "notify:setPrefs",
    ],
];

fn forced(channel: &str, list: &[String]) -> bool {
    let group = TOGETHER
        .iter()
        .find(|g| g.contains(&channel))
        .copied()
        .unwrap_or(&[]);
    list.iter()
        .any(|f| f == "*" || f == channel || group.contains(&f.as_str()))
}

pub fn rust_owns(channel: &str) -> bool {
    ported::CHANNELS.contains(&channel) && !forced(channel, &FORCED)
}

#[cfg(test)]
mod together_tests {
    #[test]
    fn forcing_a_review_forces_its_confirm() {
        let list = vec!["commit:prepare".to_string()];
        assert!(super::forced("commit:execute", &list));
        assert!(super::forced("commit:prepare", &list));
        assert!(!super::forced("git:stage", &list));
        for group in super::TOGETHER {
            for c in *group {
                assert!(
                    crate::ported::CHANNELS.contains(c),
                    "{c} is grouped but not ported"
                );
            }
        }
    }
}

fn journal(channel: &str) {
    if let Ok(path) = std::env::var("GB_FALLBACK_JOURNAL") {
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            // One write per line, so concurrent calls never interleave.
            let _ = f.write_all(format!("{channel}\n").as_bytes());
        }
    }
}

#[tauri::command]
pub async fn ipc_invoke(
    state: tauri::State<'_, Backend>,
    channel: String,
    payload: Option<Value>,
) -> Result<Value, ()> {
    if !CHANNEL_PATTERN.is_match(&channel) {
        return Ok(json!({ "ok": false, "error": {
            "code": "forbidden", "title": "Request Blocked", "message": "Blocked IPC channel", "reasons": [], "actions": []
        }}));
    }
    let payload = payload.unwrap_or(Value::Null);
    // Writes to one repository run one at a time, whichever side answers them.
    let _lock = crate::locks::acquire(&channel, &payload).await;
    if rust_owns(&channel) {
        if let Some(res) = ported::dispatch(&channel, &payload, &state.env).await {
            return Ok(res);
        }
    }
    journal(&channel);
    Ok(match &state.sidecar {
        Some(sc) => sc.call(&channel, payload).await,
        None => unavailable("The background service could not start. Set GB_SIDECAR_RUNTIME and GB_SIDECAR_ENTRY, or reinstall Git Baba."),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_pattern_matches_preload() {
        assert!(CHANNEL_PATTERN.is_match("repo:list"));
        assert!(!CHANNEL_PATTERN.is_match("evil:run"));
        assert!(!CHANNEL_PATTERN.is_match("repo:list;rm"));
    }

    #[test]
    fn rust_owns_only_ported_channels() {
        assert!(rust_owns("app:info"));
        assert!(!rust_owns("repo:unknownChannel"));
    }
}
