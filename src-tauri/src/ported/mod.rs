//! Channels ported to Rust. Each one is switched on only after `npm run gate` replays every
//! case recorded from the original (src/main) and they all match.
//! To add a unit: write `async fn` here, add its channel to `CHANNELS`, record cases, run the gate.

mod app_info;

use serde_json::Value;

/// What a ported handler may read from the running app.
#[derive(Clone, Debug)]
pub struct Env {
    pub version: String,
    /// Whether secrets can be stored (an OS-keychain key is present).
    pub encryption_available: bool,
}

/// Every channel Rust answers. Anything else goes to the Node sidecar.
pub const CHANNELS: &[&str] = &["app:info"];

/// Runs a ported channel. `None` = not ported (the caller falls back to the original).
/// Returns the same `Result` envelope as src/main/ipc/register.ts.
pub async fn dispatch(channel: &str, payload: &Value, env: &Env) -> Option<Value> {
    let _ = payload;
    let res = match channel {
        "app:info" => Ok(app_info::app_info(env).await),
        _ => return None,
    };
    Some(match res {
        Ok(data) => serde_json::json!({ "ok": true, "data": data }),
        Err::<Value, Value>(error) => serde_json::json!({ "ok": false, "error": error }),
    })
}
