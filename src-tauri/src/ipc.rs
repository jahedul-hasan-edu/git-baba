//! The front door: the single IPC entry point, `invoke(channel, payload)`.
//!
//! Writes take the repository's lock here (locks.rs), so write handlers do not lock.

use crate::ported::{self, Env};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value};

// Kept in sync with CHANNEL_PATTERN in src/shared/api.ts.
static CHANNEL_PATTERN: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"^(app|dialog|repo|git|commit|push|pull|conflict|pr|github|ssh|history|shell|accounts|create|clone|graph|session|gh|code|notify|providers|term):[A-Za-z]+$")
        .expect("valid channel pattern")
});

pub struct Backend {
    pub env: Env,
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
    // Writes to one repository run one at a time.
    let _lock = crate::locks::acquire(&channel, &payload).await;
    if let Some(res) = ported::dispatch(&channel, &payload, &state.env).await {
        return Ok(res);
    }
    Ok(json!({ "ok": false, "error": {
        "code": "backend-unavailable", "title": "Backend Not Available",
        "message": "This request is not supported.", "reasons": [], "actions": []
    }}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_pattern_allows_only_known_groups() {
        assert!(CHANNEL_PATTERN.is_match("repo:list"));
        assert!(!CHANNEL_PATTERN.is_match("evil:run"));
        assert!(!CHANNEL_PATTERN.is_match("repo:list;rm"));
    }
}
