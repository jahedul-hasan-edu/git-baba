//! GitHub Apps registered at account level (src/main/accounts/AppRegistry.ts and the `gh:apps*`,
//! `gh:admin*App`, `gh:acctCredentials` and `accounts:appKeyHandle` handlers). Rust owns
//! github-apps.json and the Apps' encrypted keys; the sidecar reloads the list when it changes.

use super::common::{
    as_confirmed, as_id, as_object, as_string, log_operation, record_operation, unexpected,
    Friendly, Outcome, StrOpts,
};
use super::github::{err, repo_ctx, DEFAULT_API_BASE};
use super::github_ops::as_numeric_id;
use super::Env;
use crate::github::client::{GitHubClient, RequestOptions};
use crate::github::service::{create_app_jwt, parse_private_key, private_key_fingerprint};
use rsa::RsaPrivateKey;
use serde_json::{json, Value};

macro_rules! tri {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(e) => return Outcome::Err(e),
        }
    };
}

macro_rules! tri_ctx {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(o) => return o,
        }
    };
}

// ------------------------------------------------------------------ the registry

fn file(env: &Env) -> std::path::PathBuf {
    env.user_data.join("github-apps.json")
}

fn key_file(env: &Env, id: &str) -> std::path::PathBuf {
    env.user_data
        .join("secrets-tauri")
        .join("apps")
        .join(format!("{id}.bin"))
}

fn raw(env: &Env) -> Vec<Value> {
    std::fs::read_to_string(file(env))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
}

fn save(env: &Env, apps: &[Value]) {
    let _ = crate::stores::history::write_json(&file(env), &json!(apps));
}

/// `list()`: each App with whether its key is on this computer.
pub(super) fn list(env: &Env) -> Vec<Value> {
    raw(env)
        .into_iter()
        .map(|mut a| {
            let id = a["id"].as_str().unwrap_or("").to_string();
            a["hasKey"] = json!(!id.is_empty() && key_file(env, &id).exists());
            a
        })
        .collect()
}

fn get(env: &Env, id: &str) -> Option<Value> {
    list(env).into_iter().find(|a| a["id"].as_str() == Some(id))
}

/// `getKey(id)`: the App's private key.
pub(super) fn app_key(env: &Env, id: &str) -> Option<String> {
    let key = env.secrets_key.as_deref()?;
    crate::secrets::decrypt(key, &std::fs::read(key_file(env, id)).ok()?)
}

/// `upsert(app, pem)`: adds or refreshes the App and stores its key encrypted.
fn upsert(env: &Env, mut app: Value, pem: &str) -> Result<Value, Friendly> {
    let Some(key) = env
        .secrets_key
        .as_deref()
        .filter(|_| env.encryption_available)
    else {
        return Err(unexpected(
            "gh:appsAdd",
            "Secure storage is not available on this system; the App key cannot be saved.",
        ));
    };
    let mut apps = raw(env);
    let existing = apps
        .iter()
        .find(|a| a["appId"] == app["appId"] && a["apiBase"] == app["apiBase"])
        .cloned();
    let id = existing
        .as_ref()
        .and_then(|e| e["id"].as_str().map(str::to_string))
        .unwrap_or_else(|| {
            use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
            let mut b = [0u8; 12];
            let _ = getrandom::getrandom(&mut b);
            URL_SAFE_NO_PAD.encode(b)
        });
    app["id"] = json!(id);
    app["addedAt"] = existing
        .as_ref()
        .map(|e| e["addedAt"].clone())
        .unwrap_or_else(|| json!(crate::js::iso_now()));
    app["hasKey"] = json!(true);
    apps.retain(|a| a["id"].as_str() != Some(id.as_str()));
    apps.push(app.clone());
    let kf = key_file(env, &id);
    if let Some(d) = kf.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let sealed = crate::secrets::encrypt(key, pem)
        .ok_or_else(|| unexpected("gh:appsAdd", "the App key could not be encrypted"))?;
    std::fs::write(&kf, sealed).map_err(|e| unexpected("gh:appsAdd", &e.to_string()))?;
    save(env, &apps);
    Ok(app)
}

fn remove(env: &Env, id: &str) {
    let mut apps = raw(env);
    apps.retain(|a| a["id"].as_str() != Some(id));
    let _ = std::fs::remove_file(key_file(env, id));
    save(env, &apps);
}

/// `registeredKey(rawId)`.
fn registered_key(env: &Env, raw_id: Option<&Value>) -> Result<(Value, RsaPrivateKey), Friendly> {
    let id = as_id(raw_id, "app")?;
    let Some(app) = get(env, &id) else {
        return Err(err(
            "not-found",
            "App Not Found",
            "This GitHub App is no longer registered.",
            vec![],
        ));
    };
    let Some(pem) = app_key(env, &id) else {
        return Err(err(
            "auth-input",
            "App Key Unavailable",
            "The private key of this App could not be read (secure storage unavailable). Register the App again.",
            vec![],
        ));
    };
    Ok((app, parse_private_key(&pem)?))
}

// ------------------------------------------------------------------ the App API (services/account.ts)

fn jwt_client(
    env: &Env,
    api_base: &str,
    app_id: &str,
    key: &RsaPrivateKey,
) -> Result<GitHubClient, Friendly> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let jwt = create_app_jwt(app_id, key, now)?;
    GitHubClient::new(api_base, &jwt, env.github_ca.as_deref())
}

fn opts(action: &str) -> RequestOptions<'_> {
    RequestOptions {
        action: Some(action),
        ..Default::default()
    }
}

/// `appDetails`.
async fn app_details(
    env: &Env,
    api_base: &str,
    app_id: &str,
    key: &RsaPrivateKey,
) -> Result<Value, Friendly> {
    let c = jwt_client(env, api_base, app_id, key)?;
    let a = c.get("/app", opts("verify the GitHub App")).await?;
    if super::github::js_string(&a["id"]) != app_id {
        return Err(err(
            "app-mismatch",
            "Wrong Key",
            "This private key belongs to a different GitHub App.",
            vec![],
        ));
    }
    let or = |v: &Value, d: Value| if v.is_null() { d } else { v.clone() };
    Ok(json!({
        "name": a["name"], "slug": a["slug"], "owner": a["owner"]["login"].as_str().unwrap_or(""),
        "htmlUrl": a["html_url"], "permissions": or(&a["permissions"], json!({})), "events": or(&a["events"], json!([])),
    }))
}

/// `repoInstallation`: { id, account } or null when the App is not installed there.
async fn repo_installation(
    env: &Env,
    api_base: &str,
    app_id: &str,
    key: &RsaPrivateKey,
    owner: &str,
    repo: &str,
) -> Result<Value, Friendly> {
    let c = jwt_client(env, api_base, app_id, key)?;
    let path = format!(
        "/repos/{}/{}/installation",
        super::github::encode_uri_component(owner),
        super::github::encode_uri_component(repo)
    );
    let res = c
        .rest(
            "GET",
            &path,
            RequestOptions {
                allow_status: vec![404],
                action: Some("check the installation"),
                ..Default::default()
            },
        )
        .await?;
    Ok(if res.status == 404 {
        Value::Null
    } else {
        json!({ "id": res.data["id"], "account": res.data["account"]["login"].as_str().unwrap_or("") })
    })
}

// ------------------------------------------------------------------ channels

pub async fn apps_list(_payload: &Value, env: &Env) -> Outcome {
    Outcome::Ok(json!(list(env)))
}

pub async fn apps_add(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let app_id = tri!(as_numeric_id(p.get("appId"), "App ID"));
    let https = regex::Regex::new(r"^https://[^\s]+$").unwrap();
    let api_base = if super::common::truthy(p.get("apiBaseUrl")) {
        let s = tri!(as_string(
            p.get("apiBaseUrl"),
            "API URL",
            StrOpts {
                max: 300,
                pattern: Some(&https),
                ..Default::default()
            }
        ));
        s.strip_suffix('/').map(str::to_string).unwrap_or(s)
    } else {
        super::accounts::active_api_base(env).unwrap_or_else(|| DEFAULT_API_BASE.to_string())
    };
    let pem = if super::common::truthy(p.get("keyHandle")) {
        let h = tri!(as_string(
            p.get("keyHandle"),
            "keyHandle",
            StrOpts {
                max: 64,
                ..Default::default()
            }
        ));
        super::tokens::vault_take(env, &h, "private-key").await
    } else if super::common::truthy(p.get("privateKey")) {
        Some(tri!(as_string(
            p.get("privateKey"),
            "Private key",
            StrOpts {
                max: 16_384,
                trim: false,
                ..Default::default()
            }
        )))
    } else {
        None
    };
    let Some(pem) = pem.filter(|s| !s.is_empty()) else {
        return Outcome::Err(err(
            "auth-input",
            "Private Key Required",
            "Load or paste the App private key (.pem).",
            vec![],
        ));
    };
    let key = tri!(parse_private_key(&pem));
    let d = tri!(app_details(env, &api_base, &app_id, &key).await);
    let mut app = json!({ "appId": app_id, "apiBase": api_base });
    for (k, v) in d.as_object().into_iter().flatten() {
        app[k] = v.clone();
    }
    let rec = tri!(upsert(env, app, &pem));
    log_operation(
        env,
        None,
        None,
        "Register GitHub App",
        "SUCCESS",
        format!("{} ({app_id})", super::github::js_string(&d["name"])),
    );
    Outcome::Ok(rec)
}

pub async fn apps_remove(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    tri!(as_confirmed(p.get("confirmed")));
    let id = tri!(as_id(p.get("id"), "app"));
    let mut unlinked = 0;
    for r in crate::stores::repos::list(&env.user_data) {
        if r["settings"]["githubApp"]["registryId"].as_str() == Some(id.as_str()) {
            let rid = r["id"].as_str().unwrap_or("");
            crate::stores::repos::update_settings(&env.user_data, rid, &[("githubApp", None)]);
            unlinked += 1;
        }
    }
    let name = get(env, &id)
        .and_then(|a| a["name"].as_str().map(str::to_string))
        .unwrap_or_else(|| id.clone());
    remove(env, &id);
    log_operation(
        env,
        None,
        None,
        "Remove GitHub App",
        "SUCCESS",
        format!(
            "{name}; unlinked from {unlinked} repositor{}",
            if unlinked == 1 { "y" } else { "ies" }
        ),
    );
    Outcome::Ok(json!({ "unlinked": unlinked }))
}

pub async fn apps_installations(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let (app, key) = tri!(registered_key(env, p.get("id")));
    let api = app["apiBase"].as_str().unwrap_or(DEFAULT_API_BASE);
    let app_id = super::github::js_string(&app["appId"]);
    let c = tri!(jwt_client(env, api, &app_id, &key));
    let (items, _) = tri!(
        c.paginate(
            "/app/installations",
            vec![],
            200,
            Some("list installations")
        )
        .await
    );
    let out: Vec<Value> = items
        .iter()
        .map(|i| {
            let account_type = if i["target_type"].is_null() {
                i["account"]["type"].as_str().unwrap_or("").to_string()
            } else {
                super::github::js_string(&i["target_type"])
            };
            json!({
                "id": i["id"],
                "account": i["account"]["login"].as_str().unwrap_or(""),
                "accountType": account_type,
                "repositorySelection": if i["repository_selection"] == json!("all") { "all" } else { "selected" },
                "repositories": null,
                "htmlUrl": i["html_url"],
                "suspended": super::common::truthy(i.get("suspended_at")),
                "createdAt": if i["created_at"].is_null() { Value::Null } else { i["created_at"].clone() },
            })
        })
        .collect();
    Outcome::Ok(json!(out))
}

pub async fn apps_installation_repos(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let (app, key) = tri!(registered_key(env, p.get("id")));
    let installation = tri!(super::github::as_num(
        p.get("installationId"),
        "installation"
    ));
    let api = app["apiBase"]
        .as_str()
        .unwrap_or(DEFAULT_API_BASE)
        .to_string();
    let app_id = super::github::js_string(&app["appId"]);
    let c = tri!(jwt_client(env, &api, &app_id, &key));
    let tok = tri!(
        c.rest(
            "POST",
            &format!("/app/installations/{installation}/access_tokens"),
            RequestOptions {
                body: Some(json!({ "permissions": { "metadata": "read" } })),
                action: Some("read the installation"),
                ..Default::default()
            },
        )
        .await
    );
    let token = super::github::js_string(&tok.data["token"]);
    let tc = tri!(GitHubClient::new(&api, &token, env.github_ca.as_deref()));
    let res = tc
        .paginate_key(
            "/installation/repositories",
            vec![],
            500,
            Some("list installation repositories"),
            Some("repositories"),
        )
        .await;
    let _ = tc
        .rest("DELETE", "/installation/token", opts("revoke the token"))
        .await;
    let (items, _) = tri!(res);
    Outcome::Ok(json!(items
        .iter()
        .map(|r| r["full_name"].clone())
        .collect::<Vec<_>>()))
}

pub async fn admin_app_status(payload: &Value, env: &Env) -> Outcome {
    let c = tri_ctx!(repo_ctx(env, payload).await);
    let apps = list(env);
    let id = c.repo.settings["githubApp"]["registryId"].as_str();
    let Some(linked) = id
        .and_then(|id| apps.iter().find(|a| a["id"].as_str() == Some(id)))
        .cloned()
    else {
        return Outcome::Ok(json!({ "linked": null, "apps": apps }));
    };
    let lid = linked["id"].as_str().unwrap_or("").to_string();
    let installed = match app_key(env, &lid).and_then(|pem| parse_private_key(&pem).ok()) {
        Some(key) => repo_installation(
            env,
            linked["apiBase"].as_str().unwrap_or(DEFAULT_API_BASE),
            &super::github::js_string(&linked["appId"]),
            &key,
            &c.owner,
            &c.name,
        )
        .await
        .unwrap_or(Value::Null),
        None => Value::Null,
    };
    let mut l = linked;
    l["installed"] = installed;
    Outcome::Ok(json!({ "linked": l, "apps": apps }))
}

pub async fn admin_link_app(payload: &Value, env: &Env) -> Outcome {
    let c = tri_ctx!(repo_ctx(env, payload).await);
    let (app, key) = tri!(registered_key(env, c.p.get("registryId")));
    let app_id = super::github::js_string(&app["appId"]);
    let inst = tri!(
        repo_installation(
            env,
            app["apiBase"].as_str().unwrap_or(DEFAULT_API_BASE),
            &app_id,
            &key,
            &c.owner,
            &c.name
        )
        .await
    );
    let mut gh_app =
        json!({ "appId": app_id, "owner": c.owner, "repo": c.name, "registryId": app["id"] });
    if !inst.is_null() {
        gh_app["installationId"] = json!(super::github::js_string(&inst["id"]));
    }
    // Linking is the explicit opt-in to use the account-level key for this repository.
    crate::stores::repos::update_settings(
        &env.user_data,
        &c.repo.id,
        &[
            ("githubApp", Some(gh_app)),
            ("allowSavedCredentials", Some(json!(true))),
        ],
    );
    record_operation(
        env,
        &c.repo,
        "Link GitHub App",
        "SUCCESS",
        format!(
            "{} ({app_id}){}",
            super::github::js_string(&app["name"]),
            if inst.is_null() {
                " — not installed yet"
            } else {
                ""
            }
        ),
    );
    Outcome::Ok(
        json!({ "installed": !inst.is_null(), "installationId": if inst.is_null() { Value::Null } else { inst["id"].clone() } }),
    )
}

pub async fn admin_unlink_app(payload: &Value, env: &Env) -> Outcome {
    let c = tri_ctx!(repo_ctx(env, payload).await);
    if c.repo.settings["githubApp"]["registryId"].is_string() {
        crate::stores::repos::update_settings(&env.user_data, &c.repo.id, &[("githubApp", None)]);
    }
    record_operation(env, &c.repo, "Unlink GitHub App", "SUCCESS", String::new());
    Outcome::Done
}

/// `accounts:appKeyHandle`: a registered App's saved key loaded into the vault for the token page.
pub async fn app_key_handle(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let id = tri!(as_id(p.get("id"), "id"));
    let app = get(env, &id);
    let pem = app.as_ref().and_then(|_| app_key(env, &id));
    let (Some(app), Some(pem)) = (app, pem) else {
        return Outcome::Err(err(
            "auth-input",
            "Key Not Available",
            "This App has no saved private key on this computer. Load its .pem file instead.",
            vec![],
        ));
    };
    let fingerprint = private_key_fingerprint(&tri!(parse_private_key(&pem)));
    let (handle, _) = super::tokens::vault_put(env, "private-key", &pem, 15 * 60_000, None).await;
    let name = app["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("App {}", super::github::js_string(&app["appId"])));
    Outcome::Ok(
        json!({ "handle": handle, "fingerprint": fingerprint, "fileName": format!("{name} (saved key)") }),
    )
}

/// `gh:acctCredentials`: every credential the app holds, described (never the secrets).
pub async fn acct_credentials(_payload: &Value, env: &Env) -> Outcome {
    let repos = crate::stores::repos::list(&env.user_data);
    let tokens = super::tokens::list(env).await;
    let tl: Vec<&Value> = tokens.as_array().into_iter().flatten().collect();
    let count = |s: &str| {
        tl.iter()
            .filter(|t| t["status"].as_str() == Some(s))
            .count()
    };
    let accounts: Vec<Value> = super::accounts::all(env)
        .into_iter()
        .map(|a| {
            let id = a["id"].as_str().unwrap_or("").to_string();
            let st = super::github::session_status(env, &id);
            let api = a["apiBaseUrl"].as_str().unwrap_or(DEFAULT_API_BASE);
            let host = url::Url::parse(api)
                .ok()
                .map(|u| match u.port() {
                    Some(p) => format!("{}:{p}", u.host_str().unwrap_or("")),
                    None => u.host_str().unwrap_or("").to_string(),
                })
                .unwrap_or_default();
            json!({
                "login": a["login"], "remembered": super::github::has_secret(env, &id),
                "signedIn": st["active"], "scopes": st["scopes"],
                "host": host.strip_prefix("api.").map(str::to_string).unwrap_or(host),
            })
        })
        .collect();
    let name_of = |r: &Value| r["name"].clone();
    let repo_pats: Vec<Value> = repos
        .iter()
        .filter_map(|r| {
            let id = r["id"].as_str()?;
            let blob = super::repo_secrets::read(env, id);
            let pat = blob.get("pat").filter(|p| !p.is_null())?;
            let user = pat["username"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or("(default)");
            Some(json!({ "repo": name_of(r), "username": user }))
        })
        .collect();
    let repo_app_keys: Vec<Value> = repos
        .iter()
        .filter(|r| r["id"].as_str().is_some_and(|id| super::repo_secrets::has_app_key(env, id)))
        .map(|r| {
            let app_id = &r["settings"]["githubApp"]["appId"];
            json!({ "repo": name_of(r), "appId": if app_id.is_null() { Value::Null } else { app_id.clone() } })
        })
        .collect();
    let repo_ssh: Vec<Value> = repos
        .iter()
        .filter_map(|r| {
            let k = r["settings"]["sshKeyPath"]
                .as_str()
                .filter(|s| !s.is_empty())?;
            let file = k.rsplit(['\\', '/']).next().unwrap_or(k);
            Some(json!({ "repo": name_of(r), "keyFile": file }))
        })
        .collect();
    Outcome::Ok(json!({
        "accounts": accounts,
        "repoPats": repo_pats,
        "repoAppKeys": repo_app_keys,
        "repoSshKeys": repo_ssh,
        "apps": list(env),
        "installationTokens": { "active": count("active"), "revoked": count("revoked"), "total": tl.len() },
        "encryptionAvailable": env.encryption_available,
    }))
}

/// `repo:setupGitHubApp`: links a repository-level App (optionally validating it and saving its
/// key encrypted) to the repository its primary GitHub remote points to.
pub async fn setup_github_app(payload: &Value, env: &Env) -> Outcome {
    use super::common::{as_boolean, as_optional_string, git_repo};
    let p = tri!(as_object(payload)).clone();
    let (repo, git) = tri!(git_repo(&env.user_data, p.get("repoId")));
    let st = match git.status().await {
        Ok(s) => s,
        Err(e) => return Outcome::Git(e),
    };
    let remote = match super::push::primary_remote(&git, st.status.upstream.as_deref()).await {
        Ok(r) => r,
        Err(e) => return Outcome::Git(e),
    };
    let parsed =
        remote.and_then(|(_, url)| crate::git::remote_url::parse_remote_url(&url, &["github.com"]));
    let (owner, name, host) = match &parsed {
        Some(x) if x.is_git_hub => match (
            x.owner.clone().filter(|s| !s.is_empty()),
            x.repo.clone().filter(|s| !s.is_empty()),
        ) {
            (Some(o), Some(n)) => (o, n, x.host.clone()),
            _ => return Outcome::Err(not_github_remote()),
        },
        _ => return Outcome::Err(not_github_remote()),
    };
    let app_id = tri!(as_numeric_id(p.get("appId"), "App ID"));
    let mut installation_id = match p.get("installationId") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.is_empty() => None,
        v => Some(tri!(as_numeric_id(v, "Installation ID"))),
    };
    let save_key = tri!(as_boolean(p.get("saveKey"), "saveKey"));
    let validate = tri!(as_boolean(p.get("validate"), "validate"));
    let mut result = serde_json::Map::new();
    static HANDLE: once_cell::sync::Lazy<regex::Regex> =
        once_cell::sync::Lazy::new(|| regex::Regex::new(r"^[A-Za-z0-9_-]+$").unwrap());
    let handle = tri!(as_optional_string(
        p.get("keyHandle"),
        "keyHandle",
        StrOpts {
            max: 64,
            pattern: Some(&HANDLE),
            ..Default::default()
        }
    ));
    let mut pem = match handle {
        Some(h) => super::vault::take(&h, "private-key"),
        None if super::common::truthy(p.get("privateKey")) => Some(tri!(as_string(
            p.get("privateKey"),
            "Private key",
            StrOpts {
                max: 16_384,
                trim: false,
                ..Default::default()
            }
        ))),
        None => None,
    };
    if (validate || save_key) && pem.is_none() {
        return Outcome::Err(err(
            "auth-input",
            "Private Key Required",
            "Load or paste the private key to validate or save it.",
            vec![],
        ));
    }
    if let Some(text) = pem.take() {
        let key = tri!(parse_private_key(&text));
        if validate {
            let api_base = match repo.settings["apiBaseUrl"].as_str() {
                Some(b) => tri!(super::repos::validate_api_base_url(b)),
                None => super::github::api_base_for_host(host.as_deref()),
            };
            let gh = crate::github::service::Service::new(&api_base, env.github_ca.as_deref());
            let app = tri!(gh.authenticate_app(&app_id, &key).await);
            let inst = tri!(gh.repo_installation(&app_id, &key, &owner, &name).await);
            installation_id = inst["id"].as_str().map(str::to_string);
            result.insert("appName".into(), app["name"].clone());
            result.insert("installationId".into(), inst["id"].clone());
            result.insert("permissions".into(), inst["permissions"].clone());
        }
        if save_key {
            if !env.encryption_available {
                return Outcome::Err(err(
                    "no-encryption",
                    "Secure Storage Unavailable",
                    "No OS keychain is available, so the key cannot be saved.",
                    vec![],
                ));
            }
            crate::stores::repos::update_settings(
                &env.user_data,
                &repo.id,
                &[("allowSavedCredentials", Some(json!(true)))],
            );
            if !super::repo_secrets::save_app_key(env, &repo.id, &text) {
                return Outcome::Err(unexpected(
                    "repo:setupGitHubApp",
                    "the App key could not be saved",
                ));
            }
        }
    }
    let mut gh_app = json!({ "appId": app_id, "owner": owner, "repo": name });
    if let Some(i) = &installation_id {
        gh_app["installationId"] = json!(i);
    }
    crate::stores::repos::update_settings(&env.user_data, &repo.id, &[("githubApp", Some(gh_app))]);
    let updated = crate::stores::repos::get(&env.user_data, &repo.id).unwrap_or(Value::Null);
    record_operation(
        env,
        &repo,
        "GitHub App setup",
        "SUCCESS",
        format!(
            "App {app_id} linked to {owner}/{name}{}{}",
            installation_id
                .map(|i| format!(" (installation {i})"))
                .unwrap_or_default(),
            if save_key {
                "; key saved encrypted"
            } else {
                ""
            }
        ),
    );
    let mut out = serde_json::Map::new();
    out.insert(
        "summary".into(),
        super::repos::summarize(env, &updated).await,
    );
    out.extend(result);
    Outcome::Ok(Value::Object(out))
}

fn not_github_remote() -> Friendly {
    err(
        "not-github",
        "Not a GitHub Repository",
        "Add a GitHub remote first. The App is linked to the repository that remote points to.",
        vec![],
    )
}
