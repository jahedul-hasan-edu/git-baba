//! Saved repository credentials (src/main/repositories/SecretStore.ts): one encrypted JSON file per
//! repository, `{ pat?: { username, token }, githubAppKey? }`. Read straight from disk.

use super::Env;
use serde_json::Value;

fn dir(env: &Env) -> std::path::PathBuf {
    env.user_data.join("secrets-tauri")
}

/// `read(repoId)`: the blob, or empty when none is saved or it cannot be read.
pub(super) fn read(env: &Env, repo_id: &str) -> Value {
    let Some(key) = env.secrets_key.as_deref() else {
        return Value::Object(Default::default());
    };
    std::fs::read(dir(env).join(format!("{repo_id}.bin")))
        .ok()
        .and_then(|b| crate::secrets::decrypt(key, &b))
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| Value::Object(Default::default()))
}

/// `linkedAppKey(repoId)`: the key of the account-level App the repository is linked to.
pub(super) fn linked_app_key(env: &Env, repo_id: &str) -> Option<String> {
    let rec = crate::stores::repos::get(&env.user_data, repo_id)?;
    let id = rec["settings"]["githubApp"]["registryId"].as_str()?;
    super::gh_apps::app_key(env, id)
}

/// `getGitHubAppKey(repoId)`: the repository's own key, else its linked App's.
pub(super) fn github_app_key(env: &Env, repo_id: &str) -> Option<String> {
    read(env, repo_id)["githubAppKey"]
        .as_str()
        .map(str::to_string)
        .or_else(|| linked_app_key(env, repo_id))
}

/// `status(repoId).githubAppKey`.
pub(super) fn has_app_key(env: &Env, repo_id: &str) -> bool {
    !read(env, repo_id)["githubAppKey"].is_null() || linked_app_key(env, repo_id).is_some()
}

/// `status(repoId)`: whether a token / App key is saved.
pub(super) fn status(env: &Env, repo_id: &str) -> (bool, bool) {
    let b = read(env, repo_id);
    let t = |v: &Value| super::common::truthy(Some(v));
    (
        t(&b["pat"]),
        t(&b["githubAppKey"]) || linked_app_key(env, repo_id).is_some(),
    )
}

/// `forget(repoId, kind)`: one saved secret, or the whole file.
pub(super) fn forget(env: &Env, repo_id: &str, kind: Option<&str>) {
    let file = dir(env).join(format!("{repo_id}.bin"));
    let Some(kind) = kind else {
        let _ = std::fs::remove_file(file);
        return;
    };
    let mut b = read(env, repo_id);
    if let Some(o) = b.as_object_mut() {
        o.remove(kind);
    }
    if let Some(sealed) = env
        .secrets_key
        .as_deref()
        .and_then(|k| crate::secrets::encrypt(k, &b.to_string()))
    {
        let _ = std::fs::create_dir_all(dir(env));
        let _ = std::fs::write(file, sealed);
    }
}

/// `getPat(repoId)`: the saved user name and token.
pub(super) fn pat(env: &Env, repo_id: &str) -> Option<(String, String)> {
    let b = read(env, repo_id);
    let token = b["pat"]["token"].as_str()?.to_string();
    let user = b["pat"]["username"].as_str().unwrap_or("").to_string();
    Some((user, token))
}

/// `savePat(repoId, username, token)`: stored encrypted next to the repository's other secrets.
pub(super) fn save_pat(env: &Env, repo_id: &str, username: &str, token: &str) -> bool {
    save(
        env,
        repo_id,
        "pat",
        serde_json::json!({ "username": username, "token": token }),
    )
}

/// `saveGitHubAppKey(repoId, pem)`.
pub(super) fn save_app_key(env: &Env, repo_id: &str, pem: &str) -> bool {
    save(env, repo_id, "githubAppKey", Value::String(pem.to_string()))
}

fn save(env: &Env, repo_id: &str, kind: &str, secret: Value) -> bool {
    let mut b = read(env, repo_id);
    b[kind] = secret;
    let Some(sealed) = env
        .secrets_key
        .as_deref()
        .and_then(|k| crate::secrets::encrypt(k, &b.to_string()))
    else {
        return false;
    };
    let _ = std::fs::create_dir_all(dir(env));
    std::fs::write(dir(env).join(format!("{repo_id}.bin")), sealed).is_ok()
}
