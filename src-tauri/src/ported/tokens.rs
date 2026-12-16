//! The installation-token list (src/main/security/TokenRegistry.ts) and the in-memory vault
//! (EphemeralVault.ts). While the sidecar runs, both are its own (its sign-in resolver records
//! tokens there too), so these ask it; without it (the gate) Rust keeps them.

use super::auth::ask;
use super::vault;
use super::Env;
use once_cell::sync::Lazy;
use serde_json::{json, Map, Value};
use std::sync::Mutex;
use std::time::Duration;

const MAX_ENTRIES: usize = 200;

struct Entry {
    /// The public record (`InstallationTokenRecord`).
    rec: Map<String, Value>,
    token: Option<String>,
    api_base: String,
    vault_handle: Option<String>,
}

static ENTRIES: Lazy<Mutex<Vec<Entry>>> = Lazy::new(Default::default);

/// `TokenRegistry.keyOf`.
fn key_of(token: &str) -> String {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use sha2::Digest;
    let d = URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(token.as_bytes()));
    d.chars().take(24).collect()
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn iso(ms: i64) -> String {
    crate::js::iso_from_millis(ms)
}

fn status(e: &Entry) -> &str {
    e.rec["status"].as_str().unwrap_or("")
}

/// `refresh(e)`: an active token past its expiry is expired.
fn refresh(e: &mut Entry) {
    let st = status(e).to_string();
    let expires = e.rec["expiresAt"]
        .as_str()
        .and_then(super::repos::parse_iso_millis);
    if (st == "active" || st == "revoke-failed") && expires.is_some_and(|x| x <= now_ms()) {
        e.rec.insert("status".into(), json!("expired"));
        e.token = None;
        e.vault_handle = None;
    }
}

fn apply_result(e: &mut Entry, revoked: bool) {
    if revoked {
        e.rec.insert("status".into(), json!("revoked"));
        e.rec.insert("revokedAt".into(), json!(iso(now_ms())));
        e.rec.insert("lastError".into(), Value::Null);
        e.token = None;
        e.vault_handle = None;
    } else {
        e.rec.insert("status".into(), json!("revoke-failed"));
        e.rec.insert(
            "lastError".into(),
            json!("GitHub could not be reached to revoke the token."),
        );
    }
}

// ------------------------------------------------------------------ the list

/// `tokens.track(token, meta)`: meta as the original's ({ source, apiBase, appId, repositories,
/// permissions, expiresAt, vaultHandle, purpose }).
pub(super) async fn track(env: &Env, token: &str, meta: Value) {
    if env.bridge.is_some() {
        let mut req = meta.clone();
        req["op"] = json!("tokenTrack");
        req["token"] = json!(token);
        let _ = ask(env, req).await;
        return;
    }
    let id = key_of(token);
    let mut list = ENTRIES.lock().unwrap();
    if let Some(e) = list.iter_mut().find(|e| e.rec["id"] == json!(id)) {
        if let Some(p) = meta["purpose"].as_str().filter(|s| !s.is_empty()) {
            let used = e.rec.entry("usedFor").or_insert(json!([]));
            if let Some(a) = used.as_array_mut() {
                if !a.iter().any(|x| x == p) {
                    a.push(json!(p));
                }
            }
        }
        if let Some(h) = meta["vaultHandle"].as_str() {
            e.vault_handle = Some(h.to_string());
        }
        return;
    }
    let or = |k: &str, d: Value| match &meta[k] {
        Value::Null => d,
        v => v.clone(),
    };
    let purpose = meta["purpose"].as_str().filter(|s| !s.is_empty());
    let rec = json!({
        "id": id,
        "masked": crate::github::service::mask_token(token),
        "source": meta["source"],
        "appId": or("appId", Value::Null),
        "repositories": or("repositories", json!([])),
        "permissions": or("permissions", json!({})),
        "createdAt": iso(now_ms()),
        "expiresAt": or("expiresAt", json!(iso(now_ms() + 60 * 60_000))),
        "status": "active",
        "revokedAt": null,
        "lastError": null,
        "usedFor": purpose.map_or(json!([]), |p| json!([p])),
    });
    list.push(Entry {
        rec: rec.as_object().cloned().unwrap_or_default(),
        token: Some(token.to_string()),
        api_base: meta["apiBase"].as_str().unwrap_or("").to_string(),
        vault_handle: meta["vaultHandle"].as_str().map(str::to_string),
    });
    if list.len() > MAX_ENTRIES {
        let mut finished: Vec<(String, String)> = list
            .iter()
            .filter(|e| matches!(status(e), "revoked" | "expired"))
            .map(|e| {
                (
                    e.rec["createdAt"].as_str().unwrap_or("").to_string(),
                    e.rec["id"].as_str().unwrap_or("").to_string(),
                )
            })
            .collect();
        finished.sort();
        for (_, fid) in finished {
            if list.len() <= MAX_ENTRIES {
                break;
            }
            list.retain(|e| e.rec["id"] != json!(fid));
        }
    }
}

/// `tokens.setResult(token, revoked)`.
pub(super) async fn set_result(env: &Env, token: &str, revoked: bool) {
    if env.bridge.is_some() {
        let _ = ask(
            env,
            json!({ "op": "tokenResult", "token": token, "revoked": revoked }),
        )
        .await;
        return;
    }
    let id = key_of(token);
    if let Some(e) = ENTRIES
        .lock()
        .unwrap()
        .iter_mut()
        .find(|e| e.rec["id"] == json!(id))
    {
        apply_result(e, revoked);
    }
}

/// `tokens.list()`: newest first.
pub(super) async fn list(env: &Env) -> Value {
    if env.bridge.is_some() {
        return ask(env, json!({ "op": "tokens", "action": "list" }))
            .await
            .map(|v| v["list"].clone())
            .unwrap_or(json!([]));
    }
    let mut l = ENTRIES.lock().unwrap();
    let mut out: Vec<Value> = l
        .iter_mut()
        .map(|e| {
            refresh(e);
            Value::Object(e.rec.clone())
        })
        .collect();
    out.sort_by(|a, b| {
        b["createdAt"]
            .as_str()
            .unwrap_or("")
            .cmp(a["createdAt"].as_str().unwrap_or(""))
    });
    Value::Array(out)
}

/// `tokens.revocable(id)`: { token, apiBase, vaultHandle } while there is something to revoke.
pub(super) async fn revocable(env: &Env, id: &str) -> Option<Value> {
    if env.bridge.is_some() {
        return ask(
            env,
            json!({ "op": "tokens", "action": "revocable", "id": id }),
        )
        .await
        .ok()
        .map(|v| v["r"].clone())
        .filter(|r| !r.is_null());
    }
    let mut l = ENTRIES.lock().unwrap();
    let e = l.iter_mut().find(|e| e.rec["id"] == json!(id))?;
    refresh(e);
    let token = e.token.clone()?;
    if !matches!(status(e), "active" | "revoke-failed") {
        return None;
    }
    Some(json!({ "token": token, "apiBase": e.api_base, "vaultHandle": e.vault_handle }))
}

/// `tokens.record(id, revoked)`.
pub(super) async fn record(env: &Env, id: &str, revoked: bool) {
    if env.bridge.is_some() {
        let _ = ask(
            env,
            json!({ "op": "tokens", "action": "record", "id": id, "revoked": revoked }),
        )
        .await;
        return;
    }
    if let Some(e) = ENTRIES
        .lock()
        .unwrap()
        .iter_mut()
        .find(|e| e.rec["id"] == json!(id))
    {
        apply_result(e, revoked);
    }
}

/// `tokens.activeIds()`.
pub(super) async fn active_ids(env: &Env) -> Vec<String> {
    list(env)
        .await
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| matches!(e["status"].as_str(), Some("active" | "revoke-failed")))
        .filter_map(|e| e["id"].as_str().map(str::to_string))
        .collect()
}

/// `tokens.clearFinished()`.
pub(super) async fn clear_finished(env: &Env) {
    if env.bridge.is_some() {
        let _ = ask(env, json!({ "op": "tokens", "action": "clearFinished" })).await;
        return;
    }
    let mut l = ENTRIES.lock().unwrap();
    for e in l.iter_mut() {
        refresh(e);
    }
    l.retain(|e| !matches!(status(e), "revoked" | "expired"));
}

// ------------------------------------------------------------------ the vault

/// `vault.put(kind, value, ttl, { onExpire })`: the handle and when it expires (ms). With
/// `revoke_at`, an installation token is revoked there when the entry expires or is deleted.
pub(super) async fn vault_put(
    env: &Env,
    kind: &str,
    value: &str,
    ttl_ms: u64,
    revoke_at: Option<&str>,
) -> (String, i64) {
    if env.bridge.is_some() {
        if let Ok(v) = ask(
            env,
            json!({ "op": "vault", "action": "put", "kind": kind, "value": value, "ttlMs": ttl_ms, "revokeApiBase": revoke_at }),
        )
        .await
        {
            return (
                v["handle"].as_str().unwrap_or("").to_string(),
                v["expiresAt"].as_i64().unwrap_or(0),
            );
        }
    }
    let ttl = Duration::from_millis(ttl_ms);
    let Some(api) = revoke_at else {
        let h = vault::put(kind, value, ttl);
        return (h, now_ms() + ttl_ms as i64);
    };
    let (h, at) = vault::put_revocable(kind, value, ttl, api);
    let (env2, h2) = (env.clone(), h.clone());
    tokio::spawn(async move {
        tokio::time::sleep(ttl).await;
        if let Some((api, token)) = vault::delete(&h2, true) {
            revoke(&env2, &api, &token).await;
        }
    });
    (h, at)
}

async fn revoke(env: &Env, api_base: &str, token: &str) {
    let ok = crate::github::service::Service::new(api_base, env.github_ca.as_deref())
        .revoke_with_retry(token)
        .await;
    set_result(env, token, ok).await;
}

/// `vault.get(handle, kind)`.
pub(super) async fn vault_get(env: &Env, handle: &str, kind: &str) -> Option<String> {
    if env.bridge.is_some() {
        return ask(
            env,
            json!({ "op": "vault", "action": "get", "kind": kind, "handle": handle }),
        )
        .await
        .ok()
        .and_then(|v| v["value"].as_str().map(str::to_string));
    }
    vault::get(handle, kind)
}

/// `vault.take(handle, kind)`.
pub(super) async fn vault_take(env: &Env, handle: &str, kind: &str) -> Option<String> {
    if env.bridge.is_some() {
        return ask(
            env,
            json!({ "op": "vault", "action": "take", "kind": kind, "handle": handle }),
        )
        .await
        .ok()
        .and_then(|v| v["value"].as_str().map(str::to_string));
    }
    vault::take(handle, kind)
}

/// `vault.delete(handle, fire)`: with `fire`, a held installation token is revoked.
pub(super) async fn vault_delete(env: &Env, handle: &str, fire: bool) {
    if env.bridge.is_some() {
        let _ = ask(
            env,
            json!({ "op": "vault", "action": "delete", "handle": handle, "fire": fire }),
        )
        .await;
        return;
    }
    if let Some((api, token)) = vault::delete(handle, fire) {
        let env = env.clone();
        tokio::spawn(async move { revoke(&env, &api, &token).await });
    }
}
