//! GitHub App keys and installation tokens (src/main/ipc/handlers.ts `github:*`): private keys are
//! held in the vault for minutes and only referred to by handle; tokens are listed masked.

use super::common::{
    as_confirmed, as_enum, as_int, as_object, as_optional_string, as_string, log_operation,
    unexpected, Friendly, Outcome, StrOpts,
};
use super::github::{err, DEFAULT_API_BASE};
use super::github_ops::as_numeric_id;
use super::github_pr_write::as_github_name;
use super::tokens;
use super::Env;
use crate::github::service::{mask_token, parse_private_key, private_key_fingerprint, Service};
use rsa::RsaPrivateKey;
use serde_json::{json, Map, Value};
use std::path::Path;

macro_rules! tri {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(e) => return Outcome::Err(e),
        }
    };
}

type Obj = Map<String, Value>;

const KEY_TTL_MS: u64 = 15 * 60_000;

fn handle_of(p: &Obj) -> Result<String, Friendly> {
    as_string(
        p.get("handle"),
        "handle",
        StrOpts {
            max: 64,
            ..Default::default()
        },
    )
}

fn base_name(p: &str) -> String {
    Path::new(p)
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn dir_name(p: &str) -> String {
    Path::new(p)
        .parent()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `path.resolve(p)`.
fn resolved(p: &str) -> String {
    std::path::absolute(p)
        .map(|x| x.to_string_lossy().into_owned())
        .unwrap_or_else(|_| p.to_string())
}

/// The loaded key, as the window sees it: a handle and the key's fingerprint.
async fn hold_key(env: &Env, pem: &str, key: &RsaPrivateKey) -> (String, String) {
    let (handle, _) = tokens::vault_put(env, "private-key", pem, KEY_TTL_MS, None).await;
    (handle, private_key_fingerprint(key))
}

/// `loadPem(raw)`: a .pem read into the vault for one use (never stored).
pub(super) async fn load_pem(env: &Env, raw: &str) -> Result<Value, Friendly> {
    let file = resolved(raw);
    let ext_ok = regex::Regex::new(r"(?i)\.(pem|key)$").unwrap();
    if !ext_ok.is_match(&file) {
        return Err(err(
            "invalid-private-key",
            "Not a Private Key",
            "Choose the App’s private key file (.pem).",
            vec![],
        ));
    }
    let Ok(meta) = std::fs::metadata(&file) else {
        return Err(err(
            "invalid-private-key",
            "Key File Not Found",
            format!(
                "{} is no longer in {}. Choose the key again in Security & Access.",
                base_name(&file),
                dir_name(&file)
            ),
            vec!["open-settings"],
        ));
    };
    if !meta.is_file() || meta.len() > 16_384 {
        return Err(err(
            "invalid-private-key",
            "Invalid Private Key",
            "That file is not a GitHub App private key.",
            vec![],
        ));
    }
    let pem = String::from_utf8_lossy(&std::fs::read(&file).unwrap_or_default()).into_owned();
    let key = parse_private_key(&pem)?;
    let (handle, fingerprint) = hold_key(env, &pem, &key).await;
    Ok(
        json!({ "handle": handle, "fingerprint": fingerprint, "fileName": base_name(&file), "folder": dir_name(&file) }),
    )
}

/// `loadKey(p)`: the key from the repository's saved copy, a vault handle (not consumed), or pasted.
async fn load_key(env: &Env, p: &Obj) -> Result<RsaPrivateKey, Friendly> {
    if p.get("useSavedKey") == Some(&json!(true)) {
        let repo = super::common::repo(&env.user_data, p.get("repoId"))?;
        if !super::common::truthy(repo.settings.get("allowSavedCredentials")) {
            return Err(err(
                "auth-input",
                "Saved Key Unavailable",
                "Saved credentials are disabled for this repository.",
                vec![],
            ));
        }
        let pem = super::repo_secrets::github_app_key(env, &repo.id).filter(|s| !s.is_empty());
        let Some(pem) = pem else {
            return Err(err(
                "auth-input",
                "No Saved Key",
                "No GitHub App private key is saved for this repository.",
                vec![],
            ));
        };
        let g = &repo.settings["githubApp"];
        if g.is_object() {
            let owner = as_github_name(p.get("owner").unwrap_or(&Value::Null), "Owner")?;
            let name = as_github_name(p.get("repo").unwrap_or(&Value::Null), "Repository")?;
            if owner.to_lowercase() != g["owner"].as_str().unwrap_or("").to_lowercase()
                || name.to_lowercase() != g["repo"].as_str().unwrap_or("").to_lowercase()
            {
                return Err(err(
                    "repo-mismatch",
                    "Repository Mismatch",
                    "The saved key can only generate tokens for the repository it is saved for.",
                    vec![],
                ));
            }
        }
        return parse_private_key(&pem);
    }
    let handle_re = regex::Regex::new(r"^[A-Za-z0-9_-]+$").unwrap();
    let handle = as_optional_string(
        p.get("keyHandle"),
        "keyHandle",
        StrOpts {
            max: 64,
            pattern: Some(&handle_re),
            ..Default::default()
        },
    )?;
    if let Some(h) = handle.filter(|h| !h.is_empty()) {
        // Not consumed: the token page may validate, then generate, with the same loaded key.
        let Some(pem) = tokens::vault_get(env, &h, "private-key").await else {
            return Err(err(
                "key-expired",
                "Private Key Expired",
                "The loaded private key was cleared from memory. Load the .pem file again.",
                vec!["review-auth"],
            ));
        };
        return parse_private_key(&pem);
    }
    let pem = as_string(
        p.get("privateKey"),
        "Private key",
        StrOpts {
            max: 16_384,
            trim: false,
            ..Default::default()
        },
    )?;
    parse_private_key(&pem)
}

/// `apiBaseFrom(p)`.
fn api_base_from(p: &Obj) -> Result<String, Friendly> {
    let raw = as_optional_string(
        p.get("apiBaseUrl"),
        "API URL",
        StrOpts {
            max: 300,
            ..Default::default()
        },
    )?;
    match raw.filter(|s| !s.is_empty()) {
        Some(r) => super::repos::validate_api_base_url(&r),
        None => Ok(DEFAULT_API_BASE.to_string()),
    }
}

fn service(env: &Env, api_base: &str) -> Service {
    Service::new(api_base, env.github_ca.as_deref())
}

fn optional_name(p: &Obj, key: &str, name: &str) -> Result<Option<String>, Friendly> {
    if super::common::truthy(p.get(key)) {
        Ok(Some(as_github_name(
            p.get(key).unwrap_or(&Value::Null),
            name,
        )?))
    } else {
        Ok(None)
    }
}

// ------------------------------------------------------------------ keys

pub async fn load_key_file(_payload: &Value, env: &Env) -> Outcome {
    let o = json!({
        "title": "Select GitHub App private key (.pem)",
        "properties": ["openFile", "dontAddToRecent"],
        "filters": [{ "name": "PEM private key", "extensions": ["pem", "key"] }],
    });
    let res = match env.host_call("dialog.open", &[o]).await {
        Ok(r) => r,
        Err(e) => return Outcome::Err(unexpected("github:loadKeyFile", &e)),
    };
    let Some(file) = res["filePaths"][0]
        .as_str()
        .filter(|f| !f.is_empty() && res["canceled"] != json!(true))
        .map(str::to_string)
    else {
        return Outcome::Ok(Value::Null);
    };
    let size = match std::fs::metadata(&file) {
        Ok(m) => m.len(),
        Err(e) => return Outcome::Err(unexpected("github:loadKeyFile", &e.to_string())),
    };
    if size > 16_384 {
        return Outcome::Err(err(
            "invalid-private-key",
            "Invalid Private Key",
            "That file is too large to be a GitHub App private key.",
            vec![],
        ));
    }
    let pem = String::from_utf8_lossy(&std::fs::read(&file).unwrap_or_default()).into_owned();
    let key = tri!(parse_private_key(&pem));
    let (handle, fingerprint) = hold_key(env, &pem, &key).await;
    Outcome::Ok(
        json!({ "handle": handle, "fingerprint": fingerprint, "fileName": base_name(&file), "folder": dir_name(&file) }),
    )
}

pub async fn pick_key_folder(_payload: &Value, env: &Env) -> Outcome {
    let o = json!({ "title": "Folder with GitHub App private keys (.pem)", "properties": ["openDirectory", "dontAddToRecent"] });
    let res = match env.host_call("dialog.open", &[o]).await {
        Ok(r) => r,
        Err(e) => return Outcome::Err(unexpected("github:pickKeyFolder", &e)),
    };
    Outcome::Ok(match res["filePaths"][0].as_str() {
        Some(f) if !f.is_empty() && res["canceled"] != json!(true) => json!(f),
        _ => Value::Null,
    })
}

pub async fn list_key_folder(payload: &Value, _env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let folder = resolved(&tri!(as_string(
        p.get("folder"),
        "folder",
        StrOpts {
            max: 1024,
            ..Default::default()
        }
    )));
    let none = json!({ "exists": false, "files": [] });
    let names: Vec<String> = match std::fs::metadata(&folder) {
        Ok(m) if m.is_dir() => match std::fs::read_dir(&folder) {
            Ok(rd) => rd
                .filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect(),
            Err(_) => return Outcome::Ok(none),
        },
        _ => return Outcome::Ok(none),
    };
    let pem = regex::Regex::new(r"(?i)\.pem$").unwrap();
    let mut files: Vec<(String, String)> = names
        .into_iter()
        .filter(|n| pem.is_match(n))
        .map(|n| {
            let full = Path::new(&folder).join(&n).to_string_lossy().into_owned();
            (n, full)
        })
        .filter(|(_, full)| std::fs::metadata(full).is_ok_and(|m| m.is_file() && m.len() <= 16_384))
        .collect();
    files.sort_by(|a, b| crate::js::locale_compare(&a.0, &b.0));
    let files: Vec<Value> = files
        .into_iter()
        .map(|(n, f)| json!({ "fileName": n, "path": f }))
        .collect();
    Outcome::Ok(json!({ "exists": true, "files": files }))
}

pub async fn load_key_path(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let raw = tri!(as_string(
        p.get("path"),
        "path",
        StrOpts {
            max: 1024,
            ..Default::default()
        }
    ));
    load_pem(env, &raw).await.into()
}

pub async fn put_key(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let pem = tri!(as_string(
        p.get("privateKey"),
        "Private key",
        StrOpts {
            max: 16_384,
            trim: false,
            ..Default::default()
        }
    ));
    let key = tri!(parse_private_key(&pem));
    let (handle, fingerprint) = hold_key(env, &pem, &key).await;
    Outcome::Ok(json!({ "handle": handle, "fingerprint": fingerprint, "fileName": "Pasted key" }))
}

pub async fn discard_key(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let h = tri!(handle_of(p));
    tokens::vault_delete(env, &h, true).await;
    Outcome::Done
}

pub async fn detect_app(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let key = tri!(load_key(env, p).await);
    let api_base = tri!(api_base_from(p));
    let gh = service(env, &api_base);
    let mut app_id = if super::common::truthy(p.get("appId")) {
        Some(tri!(as_numeric_id(p.get("appId"), "App ID")))
    } else {
        None
    };
    let mut source = "app-id";
    if app_id.is_none() {
        // GitHub names downloaded keys "<app-slug>.<yyyy-mm-dd>.private-key.pem"; the App's public page gives its ID.
        let file_name = tri!(as_optional_string(
            p.get("fileName"),
            "fileName",
            StrOpts {
                max: 255,
                ..Default::default()
            }
        ))
        .unwrap_or_default();
        let dated = regex::Regex::new(r"(?i)\.\d{4}-\d{2}-\d{2}\.private-key\.(pem|key)$").unwrap();
        let ext = regex::Regex::new(r"(?i)\.(pem|key)$").unwrap();
        let slug = ext
            .replace(&dated.replace(&file_name, ""), "")
            .to_lowercase();
        let slug_ok = regex::Regex::new(r"^[a-z0-9][a-z0-9-]{0,99}$").unwrap();
        if slug_ok.is_match(&slug) {
            // Public Apps answer anyone; a private App only its owner, so the accounts' sign-ins are tried next.
            let mut tokens_to_try: Vec<Option<String>> = vec![None];
            for a in super::accounts::all(env) {
                if a["apiBaseUrl"].as_str().unwrap_or(DEFAULT_API_BASE) != api_base {
                    continue;
                }
                if let Some(t) = a["id"]
                    .as_str()
                    .and_then(|id| super::github::saved_token(env, id))
                {
                    tokens_to_try.push(Some(t));
                }
            }
            let Ok(client) = crate::github::client::http(env.github_ca.as_deref()) else {
                return Outcome::Err(unexpected("github:detectApp", "no HTTP client"));
            };
            for t in tokens_to_try {
                let mut req = client
                    .get(format!(
                        "{api_base}/apps/{}",
                        super::github::encode_uri_component(&slug)
                    ))
                    .header("Accept", "application/vnd.github+json")
                    .header("User-Agent", "git-baba");
                if let Some(t) = &t {
                    req = req.header("Authorization", format!("Bearer {t}"));
                }
                let Ok(res) = req.send().await else { continue };
                if !res.status().is_success() {
                    continue;
                }
                let data: Value = serde_json::from_str(&res.text().await.unwrap_or_default())
                    .unwrap_or(Value::Null);
                if super::common::truthy(data.get("id")) {
                    app_id = Some(super::github::js_string(&data["id"]));
                    source = "file-name";
                    break;
                }
            }
        }
    }
    let Some(app_id) = app_id else {
        return Outcome::Err(err(
            "app-id-needed",
            "App ID Needed",
            "The App could not be recognised from the file name. Enter its App ID.",
            vec![],
        ));
    };
    // Proves the key belongs to that App.
    let app = tri!(gh.authenticate_app(&app_id, &key).await);
    let owner = tri!(optional_name(p, "owner", "Owner"));
    let name = tri!(optional_name(p, "repo", "Repository"));
    if let (Some(o), Some(r)) = (owner, name) {
        if let Ok(inst) = gh.repo_installation(&app_id, &key, &o, &r).await {
            return Outcome::Ok(json!({
                "appId": app_id, "appName": app["name"], "appSlug": app["slug"], "source": source,
                "installationId": inst["id"], "installationAccount": inst["account"],
            }));
        }
    }
    Outcome::Ok(
        json!({ "appId": app_id, "appName": app["name"], "appSlug": app["slug"], "source": source }),
    )
}

pub async fn validate_app(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let app_id = tri!(as_numeric_id(p.get("appId"), "App ID"));
    let key = tri!(load_key(env, p).await);
    let gh = service(env, &tri!(api_base_from(p)));
    let app = tri!(gh.authenticate_app(&app_id, &key).await);
    let owner = tri!(optional_name(p, "owner", "Owner"));
    let name = tri!(optional_name(p, "repo", "Repository"));
    if let (Some(o), Some(r)) = (owner, name) {
        let inst = tri!(gh.repo_installation(&app_id, &key, &o, &r).await);
        return Outcome::Ok(json!({
            "appName": app["name"], "appSlug": app["slug"], "installationId": inst["id"],
            "installationAccount": inst["account"], "permissions": inst["permissions"],
        }));
    }
    Outcome::Ok(json!({ "appName": app["name"], "appSlug": app["slug"] }))
}

// ------------------------------------------------------------------ tokens

/// `presetPermissions(preset)`.
fn preset_permissions(preset: &str) -> Value {
    match preset {
        "contents-read" => json!({ "contents": "read" }),
        "contents-write" => json!({ "contents": "write" }),
        "pull-requests-write" => json!({ "pull_requests": "write", "contents": "read" }),
        _ => json!({ "pull_requests": "write", "contents": "write" }),
    }
}

pub async fn generate_token(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let app_id = tri!(as_numeric_id(p.get("appId"), "App ID"));
    let owner = tri!(as_github_name(
        p.get("owner").unwrap_or(&Value::Null),
        "Owner"
    ));
    let name = tri!(as_github_name(
        p.get("repo").unwrap_or(&Value::Null),
        "Repository"
    ));
    let installation = match p.get("installationId") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.is_empty() => None,
        v => Some(tri!(as_numeric_id(v, "Installation ID"))),
    };
    let preset = tri!(as_enum(
        p.get("preset"),
        "permissions",
        &[
            "contents-read",
            "contents-write",
            "pull-requests-write",
            "push-and-pull-requests"
        ]
    ));
    let clear_after = tri!(as_int(
        p.get("clearAfterSeconds"),
        "clearAfterSeconds",
        15,
        3600
    ));
    let key = tri!(load_key(env, p).await);
    let api_base = tri!(api_base_from(p));
    let gh = service(env, &api_base);
    let tok = tri!(
        gh.installation_token(
            &app_id,
            &key,
            &owner,
            &name,
            installation,
            Some(preset_permissions(&preset))
        )
        .await
    );
    // The token lives only in memory; when the timer fires it is dropped and revoked.
    let (handle, clears_at) = tokens::vault_put(
        env,
        "installation-token",
        &tok.token,
        clear_after as u64 * 1000,
        Some(&api_base),
    )
    .await;
    let source = if super::common::truthy(p.get("repoId")) {
        "dialog"
    } else {
        "token-page"
    };
    tokens::track(
        env,
        &tok.token,
        json!({
            "source": source, "apiBase": api_base, "appId": app_id, "repositories": tok.repositories,
            "permissions": tok.permissions, "expiresAt": tok.expires_at, "vaultHandle": handle,
        }),
    )
    .await;
    let perms: Vec<String> = tok
        .permissions
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, v)| format!("{k}:{}", super::github::js_string(v)))
        .collect();
    log_operation(
        env,
        None,
        None,
        "Generate App token",
        "SUCCESS",
        format!("App {app_id} for {owner}/{name} ({})", perms.join(", ")),
    );
    Outcome::Ok(json!({
        "handle": handle,
        "maskedToken": mask_token(&tok.token),
        "expiresAt": tok.expires_at,
        "clearsAt": crate::js::iso_from_millis(clears_at),
        "installationId": tok.installation_id,
        "permissions": tok.permissions,
        "repositories": tok.repositories,
    }))
}

fn token_cleared() -> Friendly {
    err(
        "token-cleared",
        "Token Cleared",
        "The token was cleared from memory. Generate a new one.",
        vec![],
    )
}

pub async fn reveal_token(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let h = tri!(handle_of(p));
    match tokens::vault_get(env, &h, "installation-token").await {
        Some(token) => Outcome::Ok(json!({ "token": token })),
        None => Outcome::Err(token_cleared()),
    }
}

pub async fn copy_token(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let h = tri!(handle_of(p));
    let seconds = tri!(as_int(
        p.get("clearClipboardAfterSeconds"),
        "clearClipboardAfterSeconds",
        5,
        600
    ));
    let Some(token) = tokens::vault_get(env, &h, "installation-token").await else {
        return Outcome::Err(token_cleared());
    };
    if let Err(e) = env.host_call("clipboard.writeText", &[json!(token)]).await {
        return Outcome::Err(unexpected("github:copyToken", &e));
    }
    let env = env.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(seconds as u64)).await;
        // Only clear what is still our token (not something the user copied since).
        if let Ok(current) = env.host_call("clipboard.readText", &[]).await {
            if current.as_str() == Some(token.as_str()) {
                let _ = env.host_call("clipboard.writeText", &[json!("")]).await;
            }
        }
    });
    Outcome::Done
}

pub async fn revoke_token(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let h = tri!(handle_of(p));
    let Some(token) = tokens::vault_take(env, &h, "installation-token").await else {
        return Outcome::Ok(json!({ "revoked": false }));
    };
    let revoked = service(env, DEFAULT_API_BASE)
        .revoke_with_retry(&token)
        .await;
    tokens::set_result(env, &token, revoked).await;
    log_operation(
        env,
        None,
        None,
        "Revoke App token",
        if revoked { "SUCCESS" } else { "WARNING" },
        if revoked {
            "Installation token revoked".into()
        } else {
            "Token removed from memory; revocation request failed".into()
        },
    );
    Outcome::Ok(json!({ "revoked": revoked }))
}

pub async fn discard_token(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let h = tri!(handle_of(p));
    // Dropping the handle also revokes the token (the vault's expiry hook).
    tokens::vault_delete(env, &h, true).await;
    Outcome::Done
}

pub async fn token_list(_payload: &Value, env: &Env) -> Outcome {
    Outcome::Ok(tokens::list(env).await)
}

pub async fn token_revoke(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    tri!(as_confirmed(p.get("confirmed")));
    let id_re = regex::Regex::new(r"^[A-Za-z0-9_-]+$").unwrap();
    let id = tri!(as_string(
        p.get("id"),
        "token id",
        StrOpts {
            max: 64,
            pattern: Some(&id_re),
            ..Default::default()
        }
    ));
    let Some(r) = tokens::revocable(env, &id).await else {
        return Outcome::Err(err(
            "token-not-active",
            "Nothing to Revoke",
            "This token is already revoked or expired.",
            vec![],
        ));
    };
    // Drop the copy held for copy/reveal without the expiry hook (revoked here).
    if let Some(vh) = r["vaultHandle"].as_str() {
        tokens::vault_delete(env, vh, false).await;
    }
    let ok = service(env, r["apiBase"].as_str().unwrap_or(DEFAULT_API_BASE))
        .revoke_with_retry(r["token"].as_str().unwrap_or(""))
        .await;
    tokens::record(env, &id, ok).await;
    log_operation(
        env,
        None,
        None,
        "Revoke installation token",
        if ok { "SUCCESS" } else { "FAILED" },
        if ok {
            "Revoked from the token page".into()
        } else {
            "GitHub could not be reached; the token expires within 1 hour".into()
        },
    );
    let list = tokens::list(env).await;
    match list
        .as_array()
        .into_iter()
        .flatten()
        .find(|t| t["id"].as_str() == Some(id.as_str()))
    {
        Some(rec) => Outcome::Ok(rec.clone()),
        None => Outcome::Err(err(
            "token-not-found",
            "Token Not Found",
            "The token is no longer listed.",
            vec![],
        )),
    }
}

pub async fn token_revoke_all(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    tri!(as_confirmed(p.get("confirmed")));
    let (mut revoked, mut failed) = (0, 0);
    for id in tokens::active_ids(env).await {
        let Some(r) = tokens::revocable(env, &id).await else {
            continue;
        };
        if let Some(vh) = r["vaultHandle"].as_str() {
            tokens::vault_delete(env, vh, false).await;
        }
        let ok = service(env, r["apiBase"].as_str().unwrap_or(DEFAULT_API_BASE))
            .revoke_with_retry(r["token"].as_str().unwrap_or(""))
            .await;
        tokens::record(env, &id, ok).await;
        if ok {
            revoked += 1;
        } else {
            failed += 1;
        }
    }
    log_operation(
        env,
        None,
        None,
        "Revoke all installation tokens",
        if failed > 0 { "WARNING" } else { "SUCCESS" },
        format!(
            "{revoked} revoked{}",
            if failed > 0 {
                format!(", {failed} could not be revoked (expire within 1 hour)")
            } else {
                String::new()
            }
        ),
    );
    Outcome::Ok(json!({ "revoked": revoked, "failed": failed, "tokens": tokens::list(env).await }))
}

pub async fn token_clear_finished(_payload: &Value, env: &Env) -> Outcome {
    tokens::clear_finished(env).await;
    Outcome::Ok(tokens::list(env).await)
}
