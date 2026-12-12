//! `ConfirmationRegistry` (src/main/security/ConfirmationRegistry.ts) for the channels whose
//! review and confirm halves both run here: one-time ids that bind a confirm to what was reviewed.
//! The original keeps its own registry for the channels it still answers, so a review and its
//! confirm must answer from the same side (ipc.rs keeps such pairs together).

use super::common::Friendly;
use base64::Engine;
use once_cell::sync::Lazy;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const TTL: Duration = Duration::from_secs(15 * 60);

struct Pending {
    kind: &'static str,
    repo_id: String,
    data: Value,
    expires_at: Instant,
}

static PENDING: Lazy<Mutex<HashMap<String, Pending>>> = Lazy::new(Default::default);

pub fn create(kind: &'static str, repo_id: &str, data: Value) -> String {
    let mut map = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    map.retain(|_, p| p.expires_at >= now);
    // Only one outstanding confirmation per repo+kind: a newer review invalidates older ones.
    map.retain(|_, p| !(p.kind == kind && p.repo_id == repo_id));
    let mut bytes = [0u8; 18];
    getrandom::getrandom(&mut bytes).expect("the OS random source is available");
    let id = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    map.insert(
        id.clone(),
        Pending {
            kind,
            repo_id: repo_id.to_string(),
            data,
            expires_at: now + TTL,
        },
    );
    id
}

/// Returns the reviewed data and invalidates the id.
pub fn consume(id: &str, kind: &str, repo_id: &str) -> Result<Value, Friendly> {
    let mut map = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    match map.remove(id) {
        Some(p) if p.kind == kind && p.repo_id == repo_id && p.expires_at >= Instant::now() => {
            Ok(p.data)
        }
        _ => Err(Friendly {
            code: "confirmation-expired",
            title: "Please Review Again".into(),
            message:
                "This confirmation has expired or was already used. Review the operation again."
                    .into(),
            ..Default::default()
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_time_and_bound_to_repo_and_kind() {
        let a = create("commit", "repoAAAA01", Value::from(1));
        assert!(consume(&a, "commit", "repoBBBB01").is_err(), "other repo");
        let b = create("commit", "repoAAAA01", Value::from(2));
        assert!(consume(&b, "push", "repoAAAA01").is_err(), "other kind");
        let c = create("commit", "repoAAAA01", Value::from(3));
        let d = create("commit", "repoAAAA01", Value::from(4));
        assert!(
            consume(&c, "commit", "repoAAAA01").is_err(),
            "replaced by a newer review"
        );
        assert_eq!(consume(&d, "commit", "repoAAAA01").unwrap(), Value::from(4));
        assert!(consume(&d, "commit", "repoAAAA01").is_err(), "used once");
    }
}
