//! Folders chosen in a native dialog (`ctx.registerPick` / `consumePick`, src/main/context.ts): the
//! window refers to them by id only. While the sidecar still has handlers that consume them, each
//! pick is registered there too, under the same id.

use super::common::{as_id, Friendly};
use super::Env;
use once_cell::sync::Lazy;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

struct Pick {
    path: String,
    purpose: String,
    expires: Instant,
}

static PICKS: Lazy<Mutex<HashMap<String, Pick>>> = Lazy::new(Default::default);
const TTL: Duration = Duration::from_secs(30 * 60);

/// `ctx.registerPick(path, purpose)`: the selection id.
pub(super) async fn register(env: &Env, path: &str, purpose: &str) -> String {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    let mut b = [0u8; 12];
    let _ = getrandom::getrandom(&mut b);
    let id = URL_SAFE_NO_PAD.encode(b);
    PICKS.lock().unwrap().insert(
        id.clone(),
        Pick {
            path: path.to_string(),
            purpose: purpose.to_string(),
            expires: Instant::now() + TTL,
        },
    );
    if env.bridge.is_some() {
        let _ = super::auth::ask(
            env,
            json!({ "op": "registerPick", "id": id, "path": path, "purpose": purpose }),
        )
        .await;
    }
    id
}

/// `ctx.consumePick(selectionId, purposes)`: the folder, once.
pub(super) fn consume(selection: Option<&Value>, purposes: &[&str]) -> Result<String, Friendly> {
    let id = as_id(selection, "selectionId")?;
    let pick = PICKS.lock().unwrap().remove(&id);
    match pick {
        Some(p) if p.expires >= Instant::now() && purposes.contains(&p.purpose.as_str()) => {
            Ok(p.path)
        }
        _ => Err(super::github::err(
            "selection-expired",
            "Folder Selection Expired",
            "Please choose the folder again.",
            vec![],
        )),
    }
}
