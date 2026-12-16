//! `EphemeralVault` (src/main/security/EphemeralVault.ts) for when the original is not running:
//! short-lived values the renderer refers to by an opaque handle. While the original runs, its
//! vault holds them (the sign-ins that redeem handles are still there).

use base64::Engine;
use once_cell::sync::Lazy;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

struct Entry {
    kind: String,
    value: String,
    expires: Instant,
    /// `onExpire`: revoke the installation token at this API when the entry is dropped.
    revoke_at: Option<String>,
}

static ENTRIES: Lazy<Mutex<HashMap<String, Entry>>> = Lazy::new(Default::default);

/// `put(kind, value, ttl)`: a fresh handle (18 random bytes, base64url).
pub fn put(kind: &str, value: &str, ttl: Duration) -> String {
    let mut b = [0u8; 18];
    let _ = getrandom::getrandom(&mut b);
    let handle = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b);
    let mut m = ENTRIES.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    m.retain(|_, e| e.expires > now);
    m.insert(
        handle.clone(),
        Entry {
            kind: kind.into(),
            value: value.into(),
            expires: now + ttl,
            revoke_at: None,
        },
    );
    handle
}

/// `get(handle, kind)`: the value while it has not expired.
pub fn get(handle: &str, kind: &str) -> Option<String> {
    let m = ENTRIES.lock().unwrap_or_else(|e| e.into_inner());
    m.get(handle)
        .filter(|e| e.kind == kind && e.expires > Instant::now())
        .map(|e| e.value.clone())
}

/// `take(handle, kind)`: read once, then drop without the expiry hook.
pub fn take(handle: &str, kind: &str) -> Option<String> {
    let mut m = ENTRIES.lock().unwrap_or_else(|e| e.into_inner());
    let ok = m
        .get(handle)
        .is_some_and(|e| e.kind == kind && e.expires > Instant::now());
    ok.then(|| m.remove(handle).map(|e| e.value)).flatten()
}

/// `delete(handle, fire)`: drops the entry; with `fire`, an installation token is revoked.
pub fn delete(handle: &str, fire: bool) -> Option<(String, String)> {
    let e = ENTRIES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(handle)?;
    if fire {
        e.revoke_at.map(|api| (api, e.value))
    } else {
        None
    }
}

/// `put(kind, value, ttl, { onExpire: revoke })`: the handle, and when it expires (ms since epoch).
pub fn put_revocable(kind: &str, value: &str, ttl: Duration, api_base: &str) -> (String, i64) {
    let handle = put(kind, value, ttl);
    if let Some(e) = ENTRIES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_mut(&handle)
    {
        e.revoke_at = Some(api_base.to_string());
    }
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
        + ttl.as_millis() as i64;
    (handle, at)
}

#[cfg(test)]
mod tests {
    #[test]
    fn put_then_get() {
        let h = super::put("ssh-key-path", "/k", std::time::Duration::from_secs(60));
        assert_eq!(h.len(), 24);
        assert_eq!(super::get(&h, "ssh-key-path").as_deref(), Some("/k"));
        assert_eq!(super::get(&h, "private-key"), None);
    }
}
