//! Repository administration on GitHub (githubHandlers.ts "repository administration",
//! src/main/github/services/repoAdmin.ts): secrets and where workflows use them, environments,
//! deploy keys, and the branches, tags and commits GitHub holds.

use super::common::{as_int, as_line, as_string, record_operation, Friendly, Outcome, StrOpts};
use super::github::{encode_uri_component as enc, repo_ctx, repo_path, truthy};
use super::Env;
use crate::github::client::{GitHubClient, RequestOptions};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Map, Value};

macro_rules! try_out {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(f) => return Outcome::Err(f),
        }
    };
}

macro_rules! try_ctx {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(o) => return o,
        }
    };
}

/// The environment GitHub Copilot coding agent reads its secrets and variables from.
pub(super) const COPILOT_ENV: &str = "copilot";

fn put(m: &mut Map<String, Value>, key: &str, v: Option<&Value>) {
    if let Some(x) = v {
        m.insert(key.to_string(), x.clone());
    }
}

fn path<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    let mut cur = v;
    for k in keys {
        cur = cur.as_object()?.get(*k)?;
    }
    Some(cur)
}

/// `x ?? null`.
fn nn(v: Option<&Value>) -> Value {
    v.filter(|x| !x.is_null()).cloned().unwrap_or(Value::Null)
}

// ------------------------------------------------------------------ secrets

fn map_secret(s: &Value) -> Value {
    let mut m = Map::new();
    put(&mut m, "name", s.get("name"));
    m.insert("createdAt".into(), nn(s.get("created_at")));
    m.insert("updatedAt".into(), nn(s.get("updated_at")));
    if let Some(v) = s.get("visibility").filter(|v| truthy(v)) {
        m.insert("visibility".into(), v.clone());
    }
    Value::Object(m)
}

async fn list_secrets(c: &GitHubClient, p: &str) -> Result<Vec<Value>, Friendly> {
    let (items, _) = c
        .paginate_key(p, vec![], 500, Some("list secrets"), Some("secrets"))
        .await?;
    Ok(items.iter().map(map_secret).collect())
}

pub async fn admin_secrets(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let base = repo_path(&c.owner, &c.name);
    let is_org = match c
        .client
        .get(
            &base,
            RequestOptions {
                action: Some("read the repository"),
                ..Default::default()
            },
        )
        .await
    {
        Ok(x) => path(&x, &["owner", "type"]) == Some(&json!("Organization")),
        Err(_) => false,
    };
    let envs = c
        .client
        .get(
            &format!("{base}/environments"),
            RequestOptions {
                query: vec![("per_page", "100".into())],
                action: Some("list environments"),
                ..Default::default()
            },
        )
        .await
        .unwrap_or(json!({ "environments": [] }));
    let (repo, repo_error) = match list_secrets(&c.client, &format!("{base}/actions/secrets")).await
    {
        Ok(s) => (json!(s), Value::Null),
        Err(e) => (Value::Null, json!(e.message)),
    };
    let envs: Vec<Value> = envs
        .get("environments")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut environments = Vec::new();
    for e in envs
        .iter()
        .filter(|e| e.get("name") != Some(&json!(COPILOT_ENV)))
    {
        let prot = e["protection_rules"]
            .as_array()
            .is_some_and(|r| !r.is_empty());
        let name = e
            .get("name")
            .map(super::github::js_string)
            .unwrap_or_else(|| "undefined".into());
        let mut m = Map::new();
        put(&mut m, "name", e.get("name"));
        m.insert("protected".into(), json!(prot));
        match list_secrets(
            &c.client,
            &format!("{base}/environments/{}/secrets", enc(&name)),
        )
        .await
        {
            Ok(s) => {
                m.insert("secrets".into(), json!(s));
                m.insert("error".into(), Value::Null);
            }
            Err(err) => {
                m.insert("secrets".into(), Value::Null);
                m.insert("error".into(), json!(err.message));
            }
        }
        environments.push(Value::Object(m));
    }
    let mut copilot = json!({ "exists": false, "secrets": null, "error": null });
    if envs
        .iter()
        .any(|e| e.get("name") == Some(&json!(COPILOT_ENV)))
    {
        copilot["exists"] = json!(true);
        match list_secrets(
            &c.client,
            &format!("{base}/environments/{COPILOT_ENV}/secrets"),
        )
        .await
        {
            Ok(s) => copilot["secrets"] = json!(s),
            Err(e) => copilot["error"] = json!(e.message),
        }
    }
    let mut org = Value::Null;
    if is_org {
        org = match list_secrets(&c.client, &format!("{base}/actions/organization-secrets")).await {
            Ok(shared) => {
                let manageable = match c
                    .client
                    .rest(
                        "GET",
                        &format!("/orgs/{}/actions/secrets", enc(&c.owner)),
                        RequestOptions {
                            query: vec![("per_page", "1".into())],
                            allow_status: vec![403, 404],
                            action: Some("check organisation access"),
                            ..Default::default()
                        },
                    )
                    .await
                {
                    Ok(x) => x.status == 200,
                    Err(_) => false,
                };
                json!({ "name": c.owner, "secrets": shared, "manageable": manageable, "error": null })
            }
            Err(e) => {
                json!({ "name": c.owner, "secrets": null, "manageable": false, "error": e.message })
            }
        };
    }
    Outcome::Ok(
        json!({ "repo": repo, "repoError": repo_error, "environments": environments, "org": org, "copilot": copilot }),
    )
}

pub async fn admin_secret_usage(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let base = repo_path(&c.owner, &c.name);
    let repo = try_out!(
        c.client
            .get(
                &base,
                RequestOptions {
                    action: Some("read the repository"),
                    ..Default::default()
                }
            )
            .await
    );
    let (wfs, _) = try_out!(
        c.client
            .paginate_key(
                &format!("{base}/actions/workflows"),
                vec![],
                60,
                Some("list workflows"),
                Some("workflows")
            )
            .await
    );
    static PATH: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"^\.github/workflows/[A-Za-z0-9._-]+\.ya?ml$").unwrap());
    static SECRET: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"secrets\.([A-Za-z_][A-Za-z0-9_]*)").unwrap());
    let mut usage: Map<String, Value> = Map::new();
    for w in wfs.iter() {
        let Some(p) = w["path"].as_str().filter(|p| PATH.is_match(p)) else {
            continue;
        };
        let mut query = Vec::new();
        if let Some(b) = repo.get("default_branch").filter(|b| !b.is_null()) {
            query.push(("ref", super::github::js_string(b)));
        }
        let file = p.split('/').map(enc).collect::<Vec<_>>().join("/");
        let res = c
            .client
            .rest(
                "GET",
                &format!("{base}/contents/{file}"),
                RequestOptions {
                    query,
                    allow_status: vec![404],
                    action: Some("read a workflow"),
                    ..Default::default()
                },
            )
            .await;
        let Ok(res) = res else { continue };
        let Some(content) = res
            .data
            .get("content")
            .and_then(Value::as_str)
            .filter(|_| res.status == 200)
        else {
            continue;
        };
        let text = String::from_utf8_lossy(&super::github_actions::decode_base64_lenient(content))
            .into_owned();
        let wname = w.get("name").cloned().unwrap_or(Value::Null);
        for m in SECRET.captures_iter(&text) {
            let name = m[1].to_uppercase();
            if name == "GITHUB_TOKEN" {
                continue;
            }
            let list = usage.entry(name).or_insert_with(|| json!([]));
            if let Some(a) = list.as_array_mut() {
                if !a.contains(&wname) {
                    a.push(wname.clone());
                }
            }
        }
    }
    Outcome::Ok(Value::Object(usage))
}

pub async fn admin_create_env(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    static NAME: Lazy<Regex> = Lazy::new(|| Regex::new(r#"^[^/\\\x00'"]+$"#).unwrap());
    let name = try_out!(as_line(
        c.p.get("name"),
        "Environment",
        StrOpts {
            max: 255,
            pattern: Some(&NAME),
            ..Default::default()
        }
    ));
    let base = repo_path(&c.owner, &c.name);
    try_out!(
        c.client
            .rest(
                "PUT",
                &format!("{base}/environments/{}", enc(&name)),
                RequestOptions {
                    body: Some(json!({})),
                    action: Some("create the environment"),
                    ..Default::default()
                }
            )
            .await
    );
    record_operation(env, &c.repo, "Create environment", "SUCCESS", name);
    Outcome::Done
}

// ------------------------------------------------------------------ deploy keys

pub async fn admin_deploy_keys(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let base = repo_path(&c.owner, &c.name);
    let (items, _) = try_out!(
        c.client
            .paginate(
                &format!("{base}/keys"),
                vec![],
                200,
                Some("list deploy keys")
            )
            .await
    );
    let out: Vec<Value> = items
        .iter()
        .map(|k| {
            let mut m = Map::new();
            put(&mut m, "id", k.get("id"));
            m.insert(
                "title".into(),
                k.get("title")
                    .filter(|t| !t.is_null())
                    .cloned()
                    .unwrap_or(json!("")),
            );
            put(&mut m, "key", k.get("key"));
            m.insert(
                "readOnly".into(),
                json!(k.get("read_only").is_some_and(truthy)),
            );
            m.insert(
                "verified".into(),
                json!(k.get("verified").is_some_and(truthy)),
            );
            m.insert("createdAt".into(), nn(k.get("created_at")));
            m.insert("lastUsed".into(), nn(k.get("last_used")));
            m.insert("addedBy".into(), nn(k.get("added_by")));
            Value::Object(m)
        })
        .collect();
    Outcome::Ok(json!(out))
}

// ------------------------------------------------------------------ branches, tags, commits

/// `refCommits`: date, author and headline of the newest 100 refs under a prefix (best effort).
async fn ref_commits(
    c: &GitHubClient,
    owner: &str,
    name: &str,
    prefix: &str,
) -> Vec<(String, Map<String, Value>)> {
    let commit = "oid committedDate messageHeadline author { name user { login } }";
    let q = format!(
        "query($o: String!, $n: String!, $p: String!) {{ repository(owner: $o, name: $n) {{ refs(refPrefix: $p, first: 100, orderBy: {{ field: TAG_COMMIT_DATE, direction: DESC }}) {{
    nodes {{ name target {{ __typename ... on Commit {{ {commit} }} ... on Tag {{ target {{ ... on Commit {{ {commit} }} }} }} }} }} }} }} }}"
    );
    let mut out: Vec<(String, Map<String, Value>)> = Vec::new();
    let Ok(data) = c
        .graphql(
            &q,
            json!({ "o": owner, "n": name, "p": prefix }),
            Some("read branch dates"),
        )
        .await
    else {
        return out;
    };
    let nodes = path(&data, &["repository", "refs", "nodes"])
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for n in &nodes {
        // `n.target` on a null node throws: the refs read so far stay.
        if !n.is_object() {
            break;
        }
        let target = n.get("target");
        let t = if target.and_then(|t| t.get("__typename")) == Some(&json!("Tag")) {
            target.and_then(|t| t.get("target"))
        } else {
            target
        };
        let Some(t) = t.filter(|t| truthy(t)) else {
            continue;
        };
        let mut m = Map::new();
        m.insert("date".into(), nn(t.get("committedDate")));
        m.insert(
            "author".into(),
            nn(path(t, &["author", "user", "login"])
                .filter(|x| !x.is_null())
                .or_else(|| path(t, &["author", "name"]))),
        );
        m.insert("message".into(), nn(t.get("messageHeadline")));
        let key = n
            .get("name")
            .map(super::github::js_string)
            .unwrap_or_else(|| "undefined".into());
        match out.iter_mut().find(|(k, _)| *k == key) {
            Some(e) => e.1 = m,
            None => out.push((key, m)),
        }
    }
    out
}

fn with_info(
    mut m: Map<String, Value>,
    name: Option<&Value>,
    info: &[(String, Map<String, Value>)],
) -> Value {
    let key = name
        .map(super::github::js_string)
        .unwrap_or_else(|| "undefined".into());
    if let Some((_, extra)) = info.iter().find(|(k, _)| *k == key) {
        for (k, v) in extra {
            m.insert(k.clone(), v.clone());
        }
    }
    Value::Object(m)
}

pub async fn admin_branches(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let base = repo_path(&c.owner, &c.name);
    let (items, _) = try_out!(
        c.client
            .paginate(
                &format!("{base}/branches"),
                vec![],
                500,
                Some("list branches")
            )
            .await
    );
    let info = ref_commits(&c.client, &c.owner, &c.name, "refs/heads/").await;
    let out: Vec<Value> = items
        .iter()
        .map(|b| {
            let mut m = Map::new();
            put(&mut m, "name", b.get("name"));
            m.insert(
                "sha".into(),
                path(b, &["commit", "sha"])
                    .filter(|s| !s.is_null())
                    .cloned()
                    .unwrap_or(json!("")),
            );
            m.insert(
                "protected".into(),
                json!(b.get("protected").is_some_and(truthy)),
            );
            with_info(m, b.get("name"), &info)
        })
        .collect();
    Outcome::Ok(json!(out))
}

pub async fn admin_tags(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let base = repo_path(&c.owner, &c.name);
    let (items, _) = try_out!(
        c.client
            .paginate(&format!("{base}/tags"), vec![], 500, Some("list tags"))
            .await
    );
    let info = ref_commits(&c.client, &c.owner, &c.name, "refs/tags/").await;
    let out: Vec<Value> = items
        .iter()
        .map(|t| {
            let mut m = Map::new();
            put(&mut m, "name", t.get("name"));
            m.insert(
                "sha".into(),
                path(t, &["commit", "sha"])
                    .filter(|s| !s.is_null())
                    .cloned()
                    .unwrap_or(json!("")),
            );
            with_info(m, t.get("name"), &info)
        })
        .collect();
    Outcome::Ok(json!(out))
}

pub async fn admin_commits(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    static REF: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"^[^-\s~^:?*\[\\][^\s~^:?*\[\\]*$").unwrap());
    let r#ref = try_out!(as_string(
        c.p.get("ref"),
        "branch or tag",
        StrOpts {
            max: 255,
            pattern: Some(&REF),
            ..Default::default()
        }
    ));
    let page = if c.p.get("page").is_some_and(truthy) {
        try_out!(as_int(c.p.get("page"), "page", 1, 1000))
    } else {
        1
    };
    let base = repo_path(&c.owner, &c.name);
    let res = try_out!(
        c.client
            .get(
                &format!("{base}/commits"),
                RequestOptions {
                    query: vec![
                        ("sha", r#ref),
                        ("per_page", "40".into()),
                        ("page", page.to_string())
                    ],
                    action: Some("list commits"),
                    ..Default::default()
                }
            )
            .await
    );
    let list = res.as_array().cloned().unwrap_or_default();
    let commits: Vec<Value> = list
        .iter()
        .map(|x| {
            let msg = match path(x, &["commit", "message"]).filter(|m| !m.is_null()) {
                Some(m) => super::github::js_string(m),
                None => String::new(),
            };
            let mut m = Map::new();
            put(&mut m, "sha", x.get("sha"));
            m.insert(
                "message".into(),
                json!(msg.split('\n').next().unwrap_or("")),
            );
            m.insert(
                "author".into(),
                nn(path(x, &["author", "login"])
                    .filter(|v| !v.is_null())
                    .or_else(|| path(x, &["commit", "author", "name"]))),
            );
            m.insert("avatarUrl".into(), nn(path(x, &["author", "avatar_url"])));
            m.insert("date".into(), nn(path(x, &["commit", "author", "date"])));
            put(&mut m, "url", x.get("html_url"));
            m.insert(
                "verified".into(),
                json!(path(x, &["commit", "verification", "verified"]).is_some_and(truthy)),
            );
            Value::Object(m)
        })
        .collect();
    Outcome::Ok(json!({ "hasMore": list.len() == 40, "commits": commits }))
}

// ------------------------------------------------------------------ writes with the operation's own credentials

/// `SSH_PUBLIC_KEY` (githubHandlers.ts).
pub(super) static SSH_PUBLIC_KEY: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"^\s*(ssh-ed25519|ssh-rsa|ecdsa-sha2-nistp(256|384|521)|sk-ssh-ed25519@openssh\.com|sk-ecdsa-sha2-nistp256@openssh\.com) [A-Za-z0-9+/=]+( [^\r\n]*)?\s*$").unwrap()
});

/// `asSecretName`: letters, digits, underscores; not starting with a digit or GITHUB_.
fn as_secret_name(v: Option<&Value>) -> Result<String, Friendly> {
    static NAME: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_]*$").unwrap());
    let n = as_string(
        v,
        "Secret name",
        StrOpts {
            max: 100,
            pattern: Some(&NAME),
            ..Default::default()
        },
    )?
    .to_uppercase();
    if n.starts_with("GITHUB_") {
        return Err(Friendly::invalid("Secret names cannot start with GITHUB_"));
    }
    Ok(n)
}

/// `scope` and (for "env") the environment of a secrets request.
fn secret_scope(p: &Map<String, Value>) -> Result<(String, Option<String>), Friendly> {
    let scope =
        super::common::as_enum(p.get("scope"), "scope", &["repo", "env", "org", "copilot"])?;
    static ENV: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[^/\\\x00]+$").unwrap());
    let env = if scope == "env" {
        Some(as_string(
            p.get("env"),
            "environment",
            StrOpts {
                max: 255,
                pattern: Some(&ENV),
                ..Default::default()
            },
        )?)
    } else {
        None
    };
    Ok((scope, env))
}

/// `scopePath`.
fn scope_path(base: &str, owner: &str, scope: &str, env: Option<&str>) -> Result<String, Friendly> {
    Ok(match scope {
        "repo" => format!("{base}/actions/secrets"),
        "env" => match env {
            Some(e) => format!("{base}/environments/{}/secrets", enc(e)),
            None => {
                return Err(super::github::err(
                    "invalid-input",
                    "Environment Required",
                    "Choose an environment.",
                    vec![],
                ))
            }
        },
        "copilot" => format!("{base}/environments/{COPILOT_ENV}/secrets"),
        _ => format!("/orgs/{}/actions/secrets", enc(owner)),
    })
}

fn secret_permissions(scope: &str) -> Value {
    if scope == "org" {
        json!({ "organization_secrets": "write" })
    } else {
        json!({ "secrets": "write", "environments": "write" })
    }
}

/// `encryptSecretForGitHub`: a libsodium sealed box of the value for the target's public key.
fn seal_for_github(value: &str, public_key_b64: &str) -> Result<String, Friendly> {
    use base64::Engine;
    let unexpected = || Friendly {
        code: "unexpected",
        title: "Save secret Failed".into(),
        message: "Invalid public key length".into(),
        ..Default::default()
    };
    let pk = base64::engine::general_purpose::STANDARD
        .decode(public_key_b64.trim())
        .map_err(|_| unexpected())?;
    let pk: [u8; 32] = pk.try_into().map_err(|_| unexpected())?;
    let sealed = crypto_box::PublicKey::from(pk)
        .seal(&mut crypto_box::aead::OsRng, value.as_bytes())
        .map_err(|_| unexpected())?;
    Ok(base64::engine::general_purpose::STANDARD.encode(sealed))
}

pub async fn admin_put_secret(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    try_out!(super::common::as_confirmed(c.p.get("confirmed")));
    let (scope, env_name) = try_out!(secret_scope(&c.p));
    let name = try_out!(as_secret_name(c.p.get("name")));
    let value = try_out!(as_string(
        c.p.get("value"),
        "Secret value",
        StrOpts {
            min: 1,
            max: 48 * 1024,
            trim: false,
            ..Default::default()
        }
    ));
    let visibility = if c.p.get("orgVisibility").is_some_and(truthy) {
        Some(try_out!(super::common::as_enum(
            c.p.get("orgVisibility"),
            "visibility",
            &["all", "private", "selected"]
        )))
    } else {
        None
    };
    let op = try_out!(
        super::github_ops::operation_client(
            env,
            &c.repo,
            &c.owner,
            &c.name,
            &c.api_base,
            &c.login,
            c.p.get("auth"),
            secret_permissions(&scope),
            "save a secret"
        )
        .await
    );
    let base = repo_path(&c.owner, &c.name);
    let result: Result<(), Friendly> = async {
        let repo_id = if scope == "org" && visibility.as_deref().unwrap_or("selected") == "selected" {
            // `admin.repoId(client, r)`: with the session, not the operation's credentials.
            let repo = c.client.get(&base, RequestOptions { action: Some("read the repository"), ..Default::default() }).await?;
            repo.get("id").cloned()
        } else {
            None
        };
        if scope == "copilot" {
            op.client.rest("PUT", &format!("{base}/environments/{COPILOT_ENV}"), RequestOptions { body: Some(json!({})), action: Some("prepare the Copilot environment"), ..Default::default() }).await?;
        }
        let path = scope_path(&base, &c.owner, &scope, env_name.as_deref())?;
        let key = op.client.get(&format!("{path}/public-key"), RequestOptions { action: Some("read the encryption key"), ..Default::default() }).await?;
        let encrypted = seal_for_github(&value, key["key"].as_str().unwrap_or(""))?;
        let mut body = json!({ "encrypted_value": encrypted, "key_id": key.get("key_id").cloned().unwrap_or(Value::Null) });
        if scope == "org" {
            let vis = visibility.clone().unwrap_or_else(|| "selected".into());
            body["visibility"] = json!(vis);
            if let Some(id) = repo_id.filter(|i| vis == "selected" && truthy(i)) {
                body["selected_repository_ids"] = json!([id]);
            }
        }
        let action = format!("save secret {name}");
        op.client.rest("PUT", &format!("{path}/{}", enc(&name)), RequestOptions { body: Some(body), action: Some(&action), ..Default::default() }).await?;
        Ok(())
    }
    .await;
    let env_text = env_name
        .as_deref()
        .map(|e| format!(": {e}"))
        .unwrap_or_default();
    match result {
        Ok(()) => record_operation(
            env,
            &c.repo,
            "Save secret",
            "SUCCESS",
            format!("{name} ({scope}{env_text}) using {}", op.description),
        ),
        Err(_) => record_operation(
            env,
            &c.repo,
            "Save secret",
            "FAILED",
            format!("{name} ({scope}) using {}", op.description),
        ),
    }
    op.cleanup(env).await;
    match result {
        Ok(()) => Outcome::Done,
        Err(e) => Outcome::Err(e),
    }
}

pub async fn admin_delete_secret(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    try_out!(super::common::as_confirmed(c.p.get("confirmed")));
    let (scope, env_name) = try_out!(secret_scope(&c.p));
    let name = try_out!(as_secret_name(c.p.get("name")));
    let op = try_out!(
        super::github_ops::operation_client(
            env,
            &c.repo,
            &c.owner,
            &c.name,
            &c.api_base,
            &c.login,
            c.p.get("auth"),
            secret_permissions(&scope),
            "delete a secret"
        )
        .await
    );
    let base = repo_path(&c.owner, &c.name);
    let result: Result<(), Friendly> = async {
        let path = scope_path(&base, &c.owner, &scope, env_name.as_deref())?;
        let action = format!("delete secret {name}");
        op.client
            .rest(
                "DELETE",
                &format!("{path}/{}", enc(&name)),
                RequestOptions {
                    action: Some(&action),
                    ..Default::default()
                },
            )
            .await?;
        Ok(())
    }
    .await;
    if result.is_ok() {
        let env_text = env_name
            .as_deref()
            .map(|e| format!(": {e}"))
            .unwrap_or_default();
        record_operation(
            env,
            &c.repo,
            "Delete secret",
            "SUCCESS",
            format!("{name} ({scope}{env_text}) using {}", op.description),
        );
    }
    op.cleanup(env).await;
    match result {
        Ok(()) => Outcome::Done,
        Err(e) => Outcome::Err(e),
    }
}

pub async fn admin_add_deploy_key(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    try_out!(super::common::as_confirmed(c.p.get("confirmed")));
    let title = try_out!(as_line(
        c.p.get("title"),
        "Title",
        StrOpts {
            max: 100,
            ..Default::default()
        }
    ));
    let key = try_out!(as_string(
        c.p.get("key"),
        "Public key",
        StrOpts {
            max: 16_384,
            pattern: Some(&SSH_PUBLIC_KEY),
            ..Default::default()
        }
    ));
    let key = crate::js::trim(&key).to_string();
    let read_only = try_out!(super::common::as_boolean(c.p.get("readOnly"), "readOnly"));
    let op = try_out!(
        super::github_ops::operation_client(
            env,
            &c.repo,
            &c.owner,
            &c.name,
            &c.api_base,
            &c.login,
            c.p.get("auth"),
            json!({ "administration": "write" }),
            "add a deploy key"
        )
        .await
    );
    let base = repo_path(&c.owner, &c.name);
    let result = op
        .client
        .rest(
            "POST",
            &format!("{base}/keys"),
            RequestOptions {
                body: Some(json!({ "title": title, "key": key, "read_only": read_only })),
                action: Some("add the deploy key"),
                ..Default::default()
            },
        )
        .await;
    if result.is_ok() {
        record_operation(
            env,
            &c.repo,
            "Add deploy key",
            "SUCCESS",
            format!(
                "{title} ({}) using {}",
                if read_only { "read-only" } else { "read/write" },
                op.description
            ),
        );
    }
    op.cleanup(env).await;
    match result {
        Ok(_) => Outcome::Done,
        Err(e) => Outcome::Err(e),
    }
}

pub async fn admin_delete_deploy_key(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    try_out!(super::common::as_confirmed(c.p.get("confirmed")));
    let id = try_out!(super::github::as_num(c.p.get("id"), "key"));
    let op = try_out!(
        super::github_ops::operation_client(
            env,
            &c.repo,
            &c.owner,
            &c.name,
            &c.api_base,
            &c.login,
            c.p.get("auth"),
            json!({ "administration": "write" }),
            "delete a deploy key"
        )
        .await
    );
    let base = repo_path(&c.owner, &c.name);
    let result = op
        .client
        .rest(
            "DELETE",
            &format!("{base}/keys/{id}"),
            RequestOptions {
                action: Some("delete the deploy key"),
                ..Default::default()
            },
        )
        .await;
    if result.is_ok() {
        record_operation(
            env,
            &c.repo,
            "Delete deploy key",
            "SUCCESS",
            format!("key {id} using {}", op.description),
        );
    }
    op.cleanup(env).await;
    match result {
        Ok(_) => Outcome::Done,
        Err(e) => Outcome::Err(e),
    }
}

pub async fn admin_delete_repo(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    try_out!(super::common::as_confirmed(c.p.get("confirmed")));
    let full = format!("{}/{}", c.owner, c.name);
    if try_out!(as_string(
        c.p.get("typedName"),
        "confirmation",
        StrOpts {
            max: 300,
            ..Default::default()
        }
    )) != full
    {
        return Outcome::Err(Friendly::invalid(format!("Type {full} exactly to confirm")));
    }
    let op = try_out!(
        super::github_ops::operation_client(
            env,
            &c.repo,
            &c.owner,
            &c.name,
            &c.api_base,
            &c.login,
            c.p.get("auth"),
            json!({ "administration": "write" }),
            "delete the repository"
        )
        .await
    );
    let base = repo_path(&c.owner, &c.name);
    let result = op
        .client
        .rest(
            "DELETE",
            &base,
            RequestOptions {
                action: Some("delete the repository"),
                ..Default::default()
            },
        )
        .await;
    let status = if result.is_ok() { "SUCCESS" } else { "FAILED" };
    record_operation(
        env,
        &c.repo,
        "Delete GitHub repository",
        status,
        format!("{full} using {}", op.description),
    );
    op.cleanup(env).await;
    match result {
        Ok(_) => Outcome::Done,
        Err(e) => Outcome::Err(e),
    }
}
