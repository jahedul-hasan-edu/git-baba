//! Port of `app:info` (src/main/ipc/handlers.ts).

use super::Env;
use serde_json::{json, Value};

/// Node's `process.platform` for this OS.
pub fn node_platform() -> &'static str {
    match std::env::consts::OS {
        "windows" => "win32",
        "macos" => "darwin",
        other => other,
    }
}

async fn git_version() -> Option<String> {
    let mut cmd = tokio::process::Command::new("git");
    cmd.arg("--version").stdin(std::process::Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let out = cmd.output().await.ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub async fn app_info(env: &Env) -> Value {
    json!({
        "version": env.version,
        "platform": node_platform(),
        "gitVersion": git_version().await,
        "encryptionAvailable": env.encryption_available,
    })
}
