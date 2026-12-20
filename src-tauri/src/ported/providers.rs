//! Sign-ins for providers other than GitHub (handlers.ts `providers:*`, providers/ConnectionStore.ts,
//! providers/verify.ts): GitLab, Bitbucket, Azure DevOps and Gitea. Who, on which host; the token is
//! encrypted with the app's key, one file per connection, and only ever sent to that same host.

use super::common::{
    as_confirmed, as_enum, as_id, as_object, as_string, log_operation, Friendly, Outcome, StrOpts,
};
use super::Env;
use base64::Engine;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value};
use std::path::PathBuf;

macro_rules! try_out {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(f) => return Outcome::Err(f),
        }
    };
}

fn app_err(code: &'static str, title: &str, message: impl Into<String>) -> Friendly {
    Friendly {
        code,
        title: title.into(),
        message: message.into(),
        ..Default::default()
    }
}

/// (name, default host, Git username with the token) of the providers that connect in the app.
fn info(provider: &str) -> (&'static str, Option<&'static str>, Option<&'static str>) {
    match provider {
        "gitlab" => ("GitLab", Some("gitlab.com"), Some("oauth2")),
        "bitbucket" => ("Bitbucket", Some("bitbucket.org"), None),
        "azure" => ("Azure DevOps", Some("dev.azure.com"), Some("pat")),
        "gitea" => ("Gitea / Forgejo", Some("codeberg.org"), None),
        "codecommit" => ("AWS CodeCommit", None, None),
        "github" => ("GitHub", Some("github.com"), None),
        _ => ("Any Git server", None, None),
    }
}

pub(super) fn name(provider: &str) -> &'static str {
    info(provider).0
}

/// The username Git uses with a token on this provider ("" when it needs a real one).
pub(super) fn git_username(provider: &str) -> &'static str {
    info(provider).2.unwrap_or("")
}

/// `hostMap()`: hosts of the connections, so self-hosted servers are recognised.
pub(super) fn host_map(env: &Env) -> std::collections::HashMap<String, String> {
    all(env)
        .iter()
        .filter_map(|c| {
            Some((
                c["host"].as_str()?.to_string(),
                c["provider"].as_str()?.to_string(),
            ))
        })
        .collect()
}

// ------------------------------------------------------------------ the store

fn list_file(env: &Env) -> PathBuf {
    env.user_data.join("provider-connections.json")
}

fn secret_file(env: &Env, id: &str) -> PathBuf {
    env.user_data
        .join("secrets-tauri")
        .join("providers")
        .join(format!("{id}.bin"))
}

static ID: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9_-]{8,64}$").unwrap());

/// The saved connections (only remembered ones are written to the file).
fn load(env: &Env) -> Vec<Value> {
    std::fs::read_to_string(list_file(env))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter(|c| c["id"].as_str().is_some_and(|i| ID.is_match(i)))
        .collect()
}

/// `all()`: connections whose token is still available (remembered ones).
pub(super) fn all(env: &Env) -> Vec<Value> {
    load(env)
        .into_iter()
        .filter(|c| c["remembered"] == json!(true))
        .collect()
}

fn persist(env: &Env, list: &[Value]) {
    let remembered: Vec<&Value> = list
        .iter()
        .filter(|c| c["remembered"] == json!(true))
        .collect();
    let path = list_file(env);
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(
        &path,
        serde_json::to_string_pretty(&remembered).unwrap_or_else(|_| "[]".into()),
    );
}

pub(super) fn token(env: &Env, id: &str) -> Option<String> {
    let key = env.secrets_key.as_deref()?;
    crate::secrets::decrypt(key, &std::fs::read(secret_file(env, id)).ok()?)
}

fn random_id() -> String {
    let mut b = [0u8; 12];
    let _ = getrandom::getrandom(&mut b);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

// ------------------------------------------------------------------ checking a token

static HOST: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"^[a-z0-9]([a-z0-9-]*[a-z0-9])?(\.[a-z0-9]([a-z0-9-]*[a-z0-9])?)*(:\d{1,5})?$")
        .unwrap()
});

/// `asHost`: a bare host name, optionally with a port.
fn as_host(v: &str) -> Result<String, Friendly> {
    let low = crate::js::trim(v).to_lowercase();
    let h = low
        .strip_prefix("https://")
        .or_else(|| low.strip_prefix("http://"))
        .unwrap_or(&low)
        .trim_end_matches('/')
        .to_string();
    if !HOST.is_match(&h) || h.len() > 253 {
        return Err(app_err(
            "invalid-host",
            "Invalid Server Address",
            format!("\"{v}\" is not a server address. Use something like gitlab.example.com."),
        ));
    }
    Ok(h)
}

/// `getJson`: status and JSON body (null when the answer is not JSON); redirects are not followed.
async fn get_json(
    env: &Env,
    url: &str,
    headers: &[(&str, String)],
) -> Result<(u16, Value), Friendly> {
    let unreachable = |technical: String| {
        let host = url::Url::parse(url)
            .ok()
            .and_then(|u| {
                u.host_str().map(|h| match u.port() {
                    Some(p) => format!("{h}:{p}"),
                    None => h.to_string(),
                })
            })
            .unwrap_or_default();
        let mut f = app_err(
            "connection-unreachable",
            "Server Not Reachable",
            format!("Could not reach {host}. Check the address and your network."),
        );
        f.extra.insert("technical".into(), json!(technical));
        f
    };
    let http = crate::github::client::http(env.github_ca.as_deref()).map_err(unreachable)?;
    let mut req = http
        .get(url)
        .header("Accept", "application/json")
        .header("User-Agent", "GitBaba")
        .timeout(std::time::Duration::from_secs(15));
    for (k, v) in headers {
        req = req.header(*k, v);
    }
    let res = req.send().await.map_err(|e| unreachable(e.to_string()))?;
    let status = res.status().as_u16();
    let text = res.text().await.unwrap_or_default();
    Ok((status, serde_json::from_str(&text).unwrap_or(Value::Null)))
}

fn refused(host: &str, what: &str) -> Friendly {
    app_err("connection-refused", "Sign-in Refused", format!("{host} did not accept this {what}. Check that it is correct, not expired, and has the scopes listed."))
}

fn basic(u: &str, p: &str) -> String {
    format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("{u}:{p}"))
    )
}

fn nonempty(v: &Value) -> Option<Value> {
    v.as_str().filter(|s| !s.is_empty()).map(|s| json!(s))
}

/// `verifyConnection`: who the token belongs to (only the host the user typed is asked).
async fn verify(
    env: &Env,
    provider: &str,
    host: &str,
    token: &str,
    username: Option<&str>,
    email: Option<&str>,
    org: Option<&str>,
) -> Result<(Value, Value), Friendly> {
    match provider {
        "gitlab" => {
            let (st, b) = get_json(env, &format!("https://{host}/api/v4/user"), &[("PRIVATE-TOKEN", token.to_string())]).await?;
            if st != 200 || !crate::ported::github::truthy(&b["username"]) {
                return Err(refused(host, "personal access token"));
            }
            Ok((b["username"].clone(), b.get("name").filter(|v| !v.is_null()).cloned().unwrap_or(Value::Null)))
        }
        "gitea" => {
            let (st, b) = get_json(env, &format!("https://{host}/api/v1/user"), &[("Authorization", format!("token {token}"))]).await?;
            if st != 200 || !crate::ported::github::truthy(&b["login"]) {
                return Err(refused(host, "access token"));
            }
            Ok((b["login"].clone(), nonempty(&b["full_name"]).unwrap_or(Value::Null)))
        }
        "bitbucket" => {
            let Some(user) = username else {
                return Err(app_err("connection-input", "Username Needed", "Enter your Bitbucket username (Git uses it with the token)."));
            };
            let who = email.filter(|e| !e.is_empty()).unwrap_or(user);
            let (st, b) = get_json(env, "https://api.bitbucket.org/2.0/user", &[("Authorization", basic(who, token))]).await?;
            if st != 200 || b.is_null() {
                return Err(refused("Bitbucket", "username and API token"));
            }
            Ok((b.get("username").filter(|v| !v.is_null()).cloned().unwrap_or(json!(user)), b.get("display_name").filter(|v| !v.is_null()).cloned().unwrap_or(Value::Null)))
        }
        "azure" => {
            let Some(org) = org else {
                return Err(app_err("connection-input", "Organization Needed", "Enter the Azure DevOps organization the token belongs to (the part after dev.azure.com/)."));
            };
            let url = format!("https://dev.azure.com/{}/_apis/connectionData", crate::ported::github::encode_uri_component(org));
            let (st, b) = get_json(env, &url, &[("Authorization", basic("", token))]).await?;
            let u = &b["authenticatedUser"];
            let display = u["providerDisplayName"].as_str().unwrap_or("");
            static ANON: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)anonymous").unwrap());
            if st != 200 || !u.is_object() || display.is_empty() || ANON.is_match(display) {
                return Err(refused(&format!("Azure DevOps ({org})"), "personal access token"));
            }
            let account = u["properties"]["Account"]["$value"].as_str().map(|s| json!(s)).unwrap_or(json!(display));
            Ok((account, json!(display)))
        }
        _ => Err(app_err("connection-unsupported", "No Sign-in For This Provider", "This provider signs in through SSH or your system Git setup; there is nothing to connect.")),
    }
}

// ------------------------------------------------------------------ channels

pub async fn connections(_payload: &Value, env: &Env) -> Outcome {
    Outcome::Ok(Value::Array(all(env)))
}

pub async fn connect(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let provider = try_out!(as_enum(
        p.get("provider"),
        "provider",
        &["gitlab", "bitbucket", "azure", "gitea"]
    ));
    let (name, default_host, git_username) = info(&provider);
    let host = match provider.as_str() {
        "bitbucket" => "bitbucket.org".to_string(),
        "azure" => "dev.azure.com".to_string(),
        _ => {
            let typed = if p.get("host").is_some_and(crate::ported::github::truthy) {
                try_out!(as_string(
                    p.get("host"),
                    "server",
                    StrOpts {
                        max: 260,
                        ..Default::default()
                    }
                ))
            } else {
                default_host.unwrap_or("").to_string()
            };
            try_out!(as_host(&typed))
        }
    };
    let token = try_out!(as_string(
        p.get("token"),
        "token",
        StrOpts {
            max: 1024,
            ..Default::default()
        }
    ));
    if token.chars().any(char::is_whitespace) {
        return Outcome::Err(app_err(
            "connection-input",
            "Invalid Token",
            "The token contains spaces or line breaks.",
        ));
    }
    let opt = |k: &str, label: &str, max: usize| -> Result<Option<String>, Friendly> {
        if p.get(k).is_some_and(crate::ported::github::truthy) {
            as_string(
                p.get(k),
                label,
                StrOpts {
                    max,
                    ..Default::default()
                },
            )
            .map(Some)
        } else {
            Ok(None)
        }
    };
    let username = try_out!(opt("username", "username", 200));
    let email = try_out!(opt("email", "email", 254));
    let org = try_out!(opt("org", "organization", 100));
    static ORG: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]*$").unwrap());
    if let Some(o) = &org {
        if !ORG.is_match(o) {
            return Outcome::Err(app_err(
                "connection-input",
                "Invalid Organization",
                "Use the organization name exactly as it appears after dev.azure.com/.",
            ));
        }
    }
    let (who, display) = try_out!(
        verify(
            env,
            &provider,
            &host,
            &token,
            username.as_deref(),
            email.as_deref(),
            org.as_deref()
        )
        .await
    );
    let who_text = crate::ported::github::js_string(&who);
    // `store.save`: the same provider, host, organization and username is replaced.
    let mut list = load(env);
    let same = list
        .iter()
        .find(|x| {
            x["provider"] == json!(provider)
                && x["host"] == json!(host)
                && x["org"].as_str().unwrap_or("") == org.as_deref().unwrap_or("")
                && x["username"].as_str().map(str::to_lowercase) == Some(who_text.to_lowercase())
        })
        .cloned();
    let id = same
        .as_ref()
        .and_then(|s| s["id"].as_str().map(str::to_string))
        .unwrap_or_else(random_id);
    let Some(key) = env.secrets_key.as_deref() else {
        return Outcome::Err(app_err(
            "unavailable",
            "Secure Storage Unavailable",
            "The token cannot be stored securely on this computer.",
        ));
    };
    let Some(sealed) = crate::secrets::encrypt(key, &token) else {
        return Outcome::Err(app_err(
            "unavailable",
            "Secure Storage Unavailable",
            "The token cannot be stored securely on this computer.",
        ));
    };
    let file = secret_file(env, &id);
    if let Some(d) = file.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Err(e) = std::fs::write(&file, sealed) {
        return Outcome::Error(json!({ "message": e.to_string() }));
    }
    let added_at = same
        .as_ref()
        .map(|s| s["addedAt"].clone())
        .unwrap_or_else(|| json!(crate::js::iso_now()));
    let git_user = git_username
        .map(|g| json!(g))
        .or_else(|| username.as_ref().map(|u| json!(u)))
        .unwrap_or(who.clone());
    let rec = json!({
        "provider": provider, "host": host, "org": org, "username": who, "displayName": display,
        "gitUsername": git_user, "lastVerifiedAt": crate::js::iso_now(), "id": id, "addedAt": added_at, "remembered": true,
    });
    list.retain(|x| x["id"] != json!(id));
    list.push(rec.clone());
    persist(env, &list);
    let org_text = org.as_deref().map(|o| format!("/{o}")).unwrap_or_default();
    log_operation(
        env,
        None,
        None,
        "Connect provider",
        "SUCCESS",
        format!("{name} · {who_text} @ {host}{org_text}"),
    );
    Outcome::Ok(rec)
}

fn split(full: &str) -> (String, String) {
    match full.rfind('/') {
        Some(i) => (full[..i].to_string(), full[i + 1..].to_string()),
        None => (String::new(), full.to_string()),
    }
}

/// `https://user@host/…` → `https://host/…` (no user names in clone addresses).
fn strip_user(u: &str) -> String {
    static USER: Lazy<Regex> = Lazy::new(|| Regex::new(r"^https://[^@/]+@").unwrap());
    USER.replace(u, "https://").into_owned()
}

fn or_null(v: &Value) -> Value {
    if crate::ported::github::truthy(v) {
        v.clone()
    } else {
        Value::Null
    }
}

#[allow(clippy::too_many_arguments)]
fn repo_entry(
    full: Value,
    owner: String,
    name: String,
    private: bool,
    fork: bool,
    archived: bool,
    description: Value,
    updated: Value,
    clone: Value,
) -> Value {
    json!({ "fullName": full, "owner": owner, "name": name, "private": private, "fork": fork, "archived": archived, "description": description, "updatedAt": updated, "cloneUrl": clone })
}

pub async fn repos(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let id = try_out!(as_id(p.get("id"), "connection"));
    let Some(c) = all(env).into_iter().find(|c| c["id"] == json!(id)) else {
        return Outcome::Err(app_err(
            "connection-missing",
            "Connection Not Found",
            "That connection is no longer available. Connect the account again.",
        ));
    };
    let Some(tok) = token(env, &id) else {
        return Outcome::Err(app_err(
            "connection-token",
            "Token Unavailable",
            "The token of this connection could not be read. Connect the account again.",
        ));
    };
    let host = c["host"].as_str().unwrap_or("").to_string();
    let truthy = crate::ported::github::truthy;
    let js = crate::ported::github::js_string;
    let need = |r: (u16, Value), who: &str| -> Result<Value, Friendly> {
        if r.0 != 200 || !truthy(&r.1) {
            return Err(refused(
                who,
                "token (it may lack read access to repositories)",
            ));
        }
        Ok(r.1)
    };
    let list: Vec<Value> = match c["provider"].as_str().unwrap_or("") {
        "gitlab" => {
            let b = try_out!(need(try_out!(get_json(env, &format!("https://{host}/api/v4/projects?membership=true&simple=true&per_page=100&order_by=last_activity_at"), &[("PRIVATE-TOKEN", tok.clone())]).await), &host));
            b.as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|p| {
                    let (o, n) = split(&js(&p["path_with_namespace"]));
                    repo_entry(
                        p.get("path_with_namespace").cloned().unwrap_or(Value::Null),
                        o,
                        n,
                        p["visibility"] != json!("public"),
                        truthy(&p["forked_from_project"]),
                        truthy(&p["archived"]),
                        or_null(&p["description"]),
                        p.get("last_activity_at")
                            .filter(|v| !v.is_null())
                            .cloned()
                            .unwrap_or(Value::Null),
                        p.get("http_url_to_repo").cloned().unwrap_or(Value::Null),
                    )
                })
                .collect()
        }
        "gitea" => {
            let b = try_out!(need(
                try_out!(
                    get_json(
                        env,
                        &format!("https://{host}/api/v1/user/repos?limit=100"),
                        &[("Authorization", format!("token {tok}"))]
                    )
                    .await
                ),
                &host
            ));
            b.as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|p| {
                    let (o, n) = split(&js(&p["full_name"]));
                    repo_entry(
                        p.get("full_name").cloned().unwrap_or(Value::Null),
                        o,
                        n,
                        truthy(&p["private"]),
                        truthy(&p["fork"]),
                        truthy(&p["archived"]),
                        or_null(&p["description"]),
                        p.get("updated_at")
                            .filter(|v| !v.is_null())
                            .cloned()
                            .unwrap_or(Value::Null),
                        p.get("clone_url").cloned().unwrap_or(Value::Null),
                    )
                })
                .collect()
        }
        "bitbucket" => {
            let user = c["gitUsername"].as_str().unwrap_or("");
            let b = try_out!(need(try_out!(get_json(env, "https://api.bitbucket.org/2.0/repositories?role=member&pagelen=100&sort=-updated_on", &[("Authorization", basic(user, &tok))]).await), "Bitbucket"));
            b["values"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|p| {
                    let full = js(&p["full_name"]);
                    let (o, n) = split(&full);
                    let clone = p["links"]["clone"]
                        .as_array()
                        .and_then(|l| l.iter().find(|x| x["name"] == json!("https")))
                        .and_then(|l| l["href"].as_str())
                        .map(strip_user)
                        .unwrap_or_else(|| format!("https://bitbucket.org/{full}.git"));
                    repo_entry(
                        p.get("full_name").cloned().unwrap_or(Value::Null),
                        o,
                        n,
                        truthy(&p["is_private"]),
                        truthy(&p["parent"]),
                        false,
                        or_null(&p["description"]),
                        p.get("updated_on")
                            .filter(|v| !v.is_null())
                            .cloned()
                            .unwrap_or(Value::Null),
                        json!(clone),
                    )
                })
                .collect()
        }
        "azure" => {
            let Some(org) = c["org"]
                .as_str()
                .filter(|o| !o.is_empty())
                .map(str::to_string)
            else {
                return Outcome::Ok(json!([]));
            };
            let url = format!(
                "https://dev.azure.com/{}/_apis/git/repositories?api-version=7.0",
                crate::ported::github::encode_uri_component(&org)
            );
            let b = try_out!(need(
                try_out!(get_json(env, &url, &[("Authorization", basic("", &tok))]).await),
                &format!("Azure DevOps ({org})")
            ));
            b["value"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|p| {
                    let project = if p["project"]["name"].is_null() {
                        "undefined".to_string()
                    } else {
                        js(&p["project"]["name"])
                    };
                    let remote = if p["remoteUrl"].is_null() {
                        String::new()
                    } else {
                        js(&p["remoteUrl"])
                    };
                    repo_entry(
                        json!(format!("{org}/{project}/{}", js(&p["name"]))),
                        format!("{org}/{project}"),
                        js(&p["name"]),
                        p["project"]["visibility"] != json!("public"),
                        truthy(&p["isFork"]),
                        truthy(&p["isDisabled"]),
                        Value::Null,
                        p["project"]
                            .get("lastUpdateTime")
                            .filter(|v| !v.is_null())
                            .cloned()
                            .unwrap_or(Value::Null),
                        json!(strip_user(&remote)),
                    )
                })
                .collect()
        }
        _ => vec![],
    };
    Outcome::Ok(Value::Array(list))
}

pub async fn remove(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    try_out!(as_confirmed(p.get("confirmed")));
    let id = try_out!(as_id(p.get("id"), "connection"));
    let before = all(env).into_iter().find(|c| c["id"] == json!(id));
    let mut list = load(env);
    list.retain(|c| c["id"] != json!(id));
    let _ = std::fs::remove_file(secret_file(env, &id));
    persist(env, &list);
    if let Some(c) = before {
        let (name, _, _) = info(c["provider"].as_str().unwrap_or(""));
        let js = crate::ported::github::js_string;
        log_operation(
            env,
            None,
            None,
            "Disconnect provider",
            "SUCCESS",
            format!("{name} · {} @ {}", js(&c["username"]), js(&c["host"])),
        );
    }
    Outcome::Ok(Value::Array(all(env)))
}
