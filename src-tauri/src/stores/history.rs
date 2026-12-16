//! The local, non-sensitive log of operations (HistoryStore.ts): newest first, at most 1000
//! entries, every summary redacted. Rust is its only writer; the sidecar forwards its entries
//! (`history.add` host calls) instead of keeping its own copy.

use once_cell::sync::Lazy;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MAX_ENTRIES: usize = 1000;

/// One writer at a time; the file is the only copy (read for every change, so nothing goes stale).
static LOCK: Lazy<Mutex<()>> = Lazy::new(Default::default);

fn file(user_data: &Path) -> PathBuf {
    user_data.join("history.json")
}

/// `readJson(file, {})`, `entries` when it is an array.
fn load(path: &Path) -> Vec<Value> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.get("entries").and_then(Value::as_array).cloned())
        .unwrap_or_default()
}

/// `writeJson`: a temporary file renamed over the old one, owner-only on Unix.
pub fn write_json(path: &Path, value: &Value) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = PathBuf::from(format!("{}.{}.tmp", path.display(), std::process::id()));
    let text = serde_json::to_string_pretty(value).unwrap_or_else(|_| "null".into());
    std::fs::write(&tmp, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, path)
}

fn with<T>(user_data: &Path, f: impl FnOnce(&mut Vec<Value>, &Path) -> T) -> T {
    let path = file(user_data);
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut entries = load(&path);
    f(&mut entries, &path)
}

fn save(entries: &[Value], path: &Path) {
    let _ = write_json(path, &json!({ "entries": entries }));
}

fn random_id() -> String {
    let mut b = [0u8; 8];
    let _ = getrandom::getrandom(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The first 500 UTF-16 units of the redacted summary.
fn clean_summary(summary: &str) -> String {
    let red = crate::redact::redact_secrets(summary, &[]);
    let units: Vec<u16> = red.encode_utf16().take(500).collect();
    String::from_utf16_lossy(&units)
}

/// `add(repoName, operation, status, summary)`.
pub fn add(
    user_data: &Path,
    repo_name: Option<&str>,
    operation: &str,
    status: &str,
    summary: &str,
) -> Value {
    let entry = json!({
        "id": random_id(),
        "at": crate::js::iso_now(),
        "repoName": repo_name,
        "operation": operation,
        "status": status,
        "summary": clean_summary(summary),
    });
    insert(user_data, entry.clone());
    entry
}

/// An entry made by the sidecar (already shaped like `add`'s; its summary is redacted again).
pub fn insert(user_data: &Path, mut entry: Value) {
    if let Some(s) = entry.get("summary").and_then(Value::as_str) {
        entry["summary"] = json!(clean_summary(s));
    }
    with(user_data, |entries, path| {
        entries.insert(0, entry);
        entries.truncate(MAX_ENTRIES);
        save(entries, path);
    });
}

/// `list(limit = 500)`.
pub fn list(user_data: &Path) -> Vec<Value> {
    with(user_data, |entries, _| {
        entries.iter().take(500).cloned().collect()
    })
}

/// `clear()`.
pub fn clear(user_data: &Path) {
    with(user_data, |entries, path| {
        entries.clear();
        save(entries, path);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_newest_first_and_redacts() {
        let dir = std::env::temp_dir().join(format!("gb-hist-{}", random_id()));
        add(&dir, Some("r"), "One", "SUCCESS", "first");
        add(
            &dir,
            None,
            "Two",
            "FAILED",
            "https://user:hunter2secret@example.com/x",
        );
        let l = list(&dir);
        assert_eq!(l[0]["operation"], "Two");
        assert!(!l[0]["summary"].as_str().unwrap().contains("hunter2secret"));
        assert_eq!(load(&file(&dir)).len(), 2);
        clear(&dir);
        assert!(list(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
