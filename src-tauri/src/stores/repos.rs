//! The repositories the user added (RepoStore.ts): repositories.json, `{ version: 1, repos }`.
//! Both Rust and the sidecar write it; each change reads the file, changes it and writes it back
//! atomically, and the sidecar reloads the file when it sees it changed.

use once_cell::sync::Lazy;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static LOCK: Lazy<Mutex<()>> = Lazy::new(Default::default);

fn file(user_data: &Path) -> PathBuf {
    user_data.join("repositories.json")
}

/// `DEFAULT_SETTINGS`, overlaid by the stored settings.
fn with_defaults(r: &Value) -> Value {
    let mut r = r.clone();
    let mut s = json!({ "runHooks": false, "allowSystemCredentials": false, "allowSavedCredentials": false })
        .as_object()
        .cloned()
        .unwrap_or_default();
    if let Some(stored) = r["settings"].as_object() {
        for (k, v) in stored {
            s.insert(k.clone(), v.clone());
        }
    }
    if r.is_object() {
        r["settings"] = Value::Object(s);
    }
    r
}

fn load(path: &Path) -> Vec<Value> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.get("repos").and_then(Value::as_array).cloned())
        .unwrap_or_default()
        .iter()
        .map(with_defaults)
        .collect()
}

/// Reads, lets `f` change the list, and writes it back when `f` says it changed.
fn change<T>(user_data: &Path, f: impl FnOnce(&mut Vec<Value>) -> (T, bool)) -> T {
    let path = file(user_data);
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut repos = load(&path);
    let (out, changed) = f(&mut repos);
    if changed {
        let _ = super::history::write_json(&path, &json!({ "version": 1, "repos": repos }));
    }
    out
}

pub fn list(user_data: &Path) -> Vec<Value> {
    load(&file(user_data))
}

pub fn get(user_data: &Path, id: &str) -> Option<Value> {
    list(user_data)
        .into_iter()
        .find(|r| r["id"].as_str() == Some(id))
}

/// `normalizeForCompare`: `path.resolve`, case-folded on Windows and macOS.
pub fn normalize(p: &str) -> String {
    let a = std::path::absolute(p)
        .map(|a| a.to_string_lossy().into_owned())
        .unwrap_or_else(|_| p.to_string());
    let seps: &[char] = if cfg!(windows) { &['\\', '/'] } else { &['/'] };
    let a = if cfg!(windows) {
        a.replace('/', "\\")
    } else {
        a
    };
    let t = a.trim_end_matches(seps);
    let r = if t.is_empty() || t.ends_with(':') {
        a.clone()
    } else {
        t.to_string()
    };
    if cfg!(any(windows, target_os = "macos")) {
        r.to_lowercase()
    } else {
        r
    }
}

pub fn find_by_path(user_data: &Path, p: &str) -> Option<Value> {
    let n = normalize(p);
    list(user_data)
        .into_iter()
        .find(|r| r["path"].as_str().map(normalize).as_deref() == Some(n.as_str()))
}

fn random_id() -> String {
    use base64::Engine;
    let mut b = [0u8; 12];
    let _ = getrandom::getrandom(&mut b);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

/// `add(path)`: the existing record for that folder, or a new one.
pub fn add(user_data: &Path, repo_path: &str) -> Value {
    change(user_data, |repos| {
        let n = normalize(repo_path);
        if let Some(r) = repos
            .iter()
            .find(|r| r["path"].as_str().map(normalize).as_deref() == Some(n.as_str()))
        {
            return (r.clone(), false);
        }
        let name = Path::new(repo_path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let rec = json!({
            "id": random_id(),
            "name": name,
            "path": repo_path,
            "addedAt": crate::js::iso_now(),
            "settings": { "runHooks": false, "allowSystemCredentials": false, "allowSavedCredentials": false },
        });
        repos.push(rec.clone());
        (rec, true)
    })
}

pub fn remove(user_data: &Path, id: &str) -> bool {
    change(user_data, |repos| {
        let before = repos.len();
        repos.retain(|r| r["id"].as_str() != Some(id));
        let gone = repos.len() != before;
        (gone, gone)
    })
}

/// Applies `f` to one record; None when there is no such repository.
pub fn update(
    user_data: &Path,
    id: &str,
    f: impl FnOnce(&mut Map<String, Value>) -> bool,
) -> Option<Value> {
    change(user_data, |repos| {
        match repos
            .iter_mut()
            .find(|r| r["id"].as_str() == Some(id))
            .and_then(Value::as_object_mut)
        {
            Some(r) => {
                let changed = f(r);
                (Some(Value::Object(r.clone())), changed)
            }
            None => (None, false),
        }
    })
}

/// `updateSettings(id, patch)`: a None value removes the setting.
pub fn update_settings(
    user_data: &Path,
    id: &str,
    patch: &[(&str, Option<Value>)],
) -> Option<Value> {
    update(user_data, id, |r| {
        let s = r.entry("settings").or_insert_with(|| json!({}));
        if let Some(s) = s.as_object_mut() {
            for (k, v) in patch {
                match v {
                    Some(v) => {
                        s.insert((*k).to_string(), v.clone());
                    }
                    None => {
                        s.remove(*k);
                    }
                }
            }
        }
        true
    })
}

/// `setWorktreeParent(id, parentId, branch)`: `branch` None = leave as is, Some(None) = forget it.
pub fn set_worktree_parent(
    user_data: &Path,
    id: &str,
    parent: Option<&str>,
    branch: Option<Option<&str>>,
) {
    update(user_data, id, |r| {
        let same_branch = match branch {
            None => true,
            Some(b) => r.get("worktreeBranch").and_then(Value::as_str) == b,
        };
        if r.get("worktreeParent").and_then(Value::as_str) == parent && same_branch {
            return false;
        }
        match parent {
            Some(p) => {
                r.insert("worktreeParent".into(), json!(p));
            }
            None => {
                r.remove("worktreeParent");
            }
        }
        match branch {
            Some(Some(b)) if !b.is_empty() => {
                r.insert("worktreeBranch".into(), json!(b));
            }
            Some(_) => {
                r.remove("worktreeBranch");
            }
            None => {}
        }
        true
    });
}

pub fn set_last_operation(user_data: &Path, id: &str, operation: &str, status: &str) {
    update(user_data, id, |r| {
        r.insert(
            "lastOperation".into(),
            json!({ "operation": operation, "status": status, "at": crate::js::iso_now() }),
        );
        true
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_finds_and_changes_records() {
        let dir = std::env::temp_dir().join(format!("gb-repos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let p = dir.join("one").to_string_lossy().into_owned();
        let a = add(&dir, &p);
        assert_eq!(add(&dir, &p)["id"], a["id"]);
        let id = a["id"].as_str().unwrap();
        assert_eq!(find_by_path(&dir, &format!("{p}/")).unwrap()["id"], a["id"]);
        update_settings(
            &dir,
            id,
            &[("accountId", Some(json!("x"))), ("runHooks", None)],
        );
        let r = get(&dir, id).unwrap();
        assert_eq!(r["settings"]["accountId"], "x");
        assert_eq!(r["settings"]["runHooks"], false);
        set_worktree_parent(&dir, id, Some("p"), Some(Some("dev")));
        assert_eq!(get(&dir, id).unwrap()["worktreeBranch"], "dev");
        assert!(remove(&dir, id));
        assert!(list(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
