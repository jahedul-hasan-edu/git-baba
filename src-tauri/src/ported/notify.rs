//! Activity notifications (src/main/notifications/NotificationCenter.ts, ipc/notifyHandlers.ts):
//! every minute the repositories of every account and provider connection are compared with the
//! last check, and what other people did becomes a notification. Rust owns notifications.json.

use super::common::{Friendly, Outcome};
use super::Env;
use crate::notify::activity::{
    diff_snapshot, parse_snapshot, parse_worktrees, runs_to_activity, worktree_changes, Draft,
    SNAPSHOT_QUERY,
};
use once_cell::sync::{Lazy, OnceCell};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MAX_ITEMS_PER_ACCOUNT: usize = 300;
const MAX_REPOS: usize = 25;
/// Items sent with every feed update; the rest are fetched page by page.
const FEED_PAGE: usize = 5;
pub const POLL: Duration = Duration::from_secs(60);

struct Runtime {
    status: &'static str,
    message: Option<String>,
    checked_at: Option<String>,
    watching: Vec<String>,
}

static RUNTIME: Lazy<Mutex<Runtime>> = Lazy::new(|| {
    Mutex::new(Runtime {
        status: "ok",
        message: None,
        checked_at: None,
        watching: vec![],
    })
});
/// One check at a time; a caller that finds one running waits for it instead of starting another.
static POLLING: Lazy<tokio::sync::Mutex<()>> = Lazy::new(Default::default);
/// Sends `gg:notify` to the window (set by the app; none in tests).
static EMIT: OnceCell<Box<dyn Fn(Value) + Send + Sync>> = OnceCell::new();
/// The poller's wake-up (preferences changed: check again soon).
static WAKE: Lazy<tokio::sync::Notify> = Lazy::new(Default::default);
/// Remote address per repository, for five minutes (`originOf`).
type Origins = HashMap<String, (Instant, Option<String>)>;
static ORIGINS: Lazy<Mutex<Origins>> = Lazy::new(Default::default);

pub fn set_emitter(f: impl Fn(Value) + Send + Sync + 'static) {
    let _ = EMIT.set(Box::new(f));
}

// ------------------------------------------------------------------ the file

fn file(env: &Env) -> std::path::PathBuf {
    env.user_data.join("notifications.json")
}

fn default_prefs() -> Value {
    json!({ "desktop": true, "snoozeUntil": null })
}

/// `load()`: items (only other people's), watch state and preferences.
fn load(env: &Env) -> Map<String, Value> {
    let raw: Value = std::fs::read_to_string(file(env))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    if !raw.is_object() {
        return json!({ "version": 1, "items": [], "watch": {}, "prefs": default_prefs() })
            .as_object()
            .cloned()
            .unwrap_or_default();
    }
    let items: Vec<Value> = raw["items"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|n| !crate::ported::github::truthy(&n["own"]))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let mut prefs = default_prefs().as_object().cloned().unwrap_or_default();
    if let Some(p) = raw["prefs"].as_object() {
        for (k, v) in p {
            prefs.insert(k.clone(), v.clone());
        }
    }
    prefs.remove("includeOwn");
    let watch = if raw["watch"].is_null() {
        json!({})
    } else {
        raw["watch"].clone()
    };
    json!({ "version": 1, "items": items, "watch": watch, "prefs": prefs })
        .as_object()
        .cloned()
        .unwrap_or_default()
}

fn save(env: &Env, data: &Map<String, Value>) {
    let f = file(env);
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = f.with_file_name("notifications.json.tmp");
    if std::fs::write(&tmp, serde_json::to_string(data).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&tmp, &f);
    }
}

fn items_of(data: &Map<String, Value>) -> Vec<Value> {
    data.get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// `mine()`: every item, newest first.
fn sorted(data: &Map<String, Value>) -> Vec<Value> {
    let mut items = items_of(data);
    items.sort_by(|a, b| {
        b["at"]
            .as_str()
            .unwrap_or("")
            .cmp(a["at"].as_str().unwrap_or(""))
    });
    items
}

fn snoozed(data: &Map<String, Value>) -> bool {
    data.get("prefs")
        .and_then(|p| p["snoozeUntil"].as_str())
        .is_some_and(|u| !u.is_empty() && u > crate::js::iso_now().as_str())
}

// ------------------------------------------------------------------ the feed

fn feed_of(env: &Env, data: &Map<String, Value>) -> Value {
    let account = super::accounts::active_account(env)
        .map(|a| json!({ "id": a["id"], "login": a["login"] }))
        .unwrap_or(Value::Null);
    let items = sorted(data);
    let mut counts = Map::new();
    for n in &items {
        let k = crate::ported::github::js_string(&n["kind"]);
        let c = counts.get(&k).and_then(Value::as_i64).unwrap_or(0);
        counts.insert(k, json!(c + 1));
    }
    let unread = items
        .iter()
        .filter(|n| !crate::ported::github::truthy(&n["read"]))
        .count();
    let rt = RUNTIME.lock().unwrap();
    let mut f = json!({
        "account": account,
        "items": items.iter().take(FEED_PAGE).cloned().collect::<Vec<_>>(),
        "total": items.len(),
        "counts": counts,
        "unread": unread,
        "prefs": data.get("prefs").cloned().unwrap_or_else(default_prefs),
        "watching": rt.watching,
        "checkedAt": rt.checked_at,
        "status": if snoozed(data) { "snoozed" } else { rt.status },
        "desktopSupported": false,
    });
    if let Some(m) = &rt.message {
        f["message"] = json!(m);
    }
    f
}

/// `changed()`: the feed, also sent to the window.
fn changed(env: &Env, data: &Map<String, Value>) -> Value {
    let f = feed_of(env, data);
    if let Some(emit) = EMIT.get() {
        emit(json!({ "type": "feed", "feed": f }));
    }
    f
}

pub async fn feed(_payload: &Value, env: &Env) -> Outcome {
    Outcome::Ok(feed_of(env, &load(env)))
}

pub async fn page(payload: &Value, env: &Env) -> Outcome {
    let p = payload.as_object().cloned().unwrap_or_default();
    let num = |v: Option<&Value>, max: f64| {
        v.and_then(Value::as_f64)
            .filter(|n| n.fract() == 0.0 && *n >= 0.0 && *n <= max)
            .map(|n| n as usize)
    };
    let (Some(offset), Some(limit)) = (num(p.get("offset"), 100_000.0), num(p.get("limit"), 100.0))
    else {
        return Outcome::Err(Friendly::invalid("Invalid page"));
    };
    let kinds: Option<Vec<Value>> = p
        .get("kinds")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter(|k| k.is_string()).cloned().collect());
    let all: Vec<Value> = match kinds.filter(|k| !k.is_empty()) {
        Some(k) => sorted(&load(env))
            .into_iter()
            .filter(|n| k.contains(&n["kind"]))
            .collect(),
        None => sorted(&load(env)),
    };
    let items: Vec<Value> = all.iter().skip(offset).take(limit).cloned().collect();
    Outcome::Ok(json!({ "items": items, "total": all.len() }))
}

pub async fn mark_all_read(_payload: &Value, env: &Env) -> Outcome {
    let mut data = load(env);
    if let Some(items) = data.get_mut("items").and_then(Value::as_array_mut) {
        for n in items.iter_mut() {
            if n.is_object() {
                n["read"] = json!(true);
            }
        }
    }
    save(env, &data);
    Outcome::Ok(changed(env, &data))
}

pub async fn clear(_payload: &Value, env: &Env) -> Outcome {
    let mut data = load(env);
    data.insert("items".into(), json!([]));
    save(env, &data);
    Outcome::Ok(changed(env, &data))
}

pub async fn set_prefs(payload: &Value, env: &Env) -> Outcome {
    let p = payload.as_object().cloned().unwrap_or_default();
    let mut patch = Map::new();
    if let Some(d) = p.get("desktop") {
        patch.insert("desktop".into(), json!(d == &json!(true)));
    }
    if let Some(s) = p.get("snoozeUntil") {
        if s.is_null() {
            patch.insert("snoozeUntil".into(), Value::Null);
        } else {
            match s.as_str().and_then(crate::git::history::parse_iso_ms) {
                Some(ms) => {
                    patch.insert(
                        "snoozeUntil".into(),
                        json!(crate::js::iso_from_millis(ms as i64)),
                    );
                }
                None => return Outcome::Err(Friendly::invalid("Invalid snooze time")),
            }
        }
    }
    let mut data = load(env);
    let mut prefs = data
        .get("prefs")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    prefs.extend(patch);
    data.insert("prefs".into(), Value::Object(prefs));
    save(env, &data);
    if !snoozed(&data) {
        WAKE.notify_one();
    }
    Outcome::Ok(changed(env, &data))
}

pub async fn refresh(_payload: &Value, env: &Env) -> Outcome {
    poll(env).await;
    Outcome::Ok(feed_of(env, &load(env)))
}

// ------------------------------------------------------------------ checking

/// `poll()`: one check at a time; a caller that arrives during one waits for it.
pub async fn poll(env: &Env) {
    match POLLING.try_lock() {
        Ok(_guard) => poll_once(env).await,
        Err(_) => {
            let _ = POLLING.lock().await;
        }
    }
}

/// The poller: a first look shortly after start, then every minute (sooner after a preference change).
pub async fn run(env: Env) {
    tokio::time::sleep(Duration::from_secs(8)).await;
    loop {
        poll(&env).await;
        tokio::select! {
            _ = tokio::time::sleep(POLL) => {}
            _ = WAKE.notified() => tokio::time::sleep(Duration::from_millis(500)).await,
        }
    }
}

struct Watched {
    repo: super::common::Repo,
    owner: String,
    name: String,
}

/// `originOf`: the first remote (origin preferred), its push address; cached for five minutes.
async fn origin_of(repo: &super::common::Repo) -> Option<String> {
    if let Some((at, url)) = ORIGINS.lock().unwrap().get(&repo.id).cloned() {
        if at.elapsed() < Duration::from_secs(300) {
            return url;
        }
    }
    let remotes = crate::git::service::GitService::new(&repo.path, false)
        .remotes()
        .await
        .unwrap_or_default();
    let url = remotes
        .iter()
        .find(|r| r.name == "origin")
        .or(remotes.first())
        .map(|r| r.push_url.clone());
    ORIGINS
        .lock()
        .unwrap()
        .insert(repo.id.clone(), (Instant::now(), url.clone()));
    url
}

fn all_repos(env: &Env) -> Vec<super::common::Repo> {
    let file: Value = std::fs::read_to_string(env.user_data.join("repositories.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    file["repos"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| super::common::repo(&env.user_data, Some(&r["id"])).ok())
        .collect()
}

/// `reposFor(accountId)`: the GitHub repositories that belong to the account, each once.
async fn repos_for(env: &Env, account_id: &str) -> Vec<Watched> {
    let mut out: Vec<Watched> = vec![];
    for repo in all_repos(env) {
        if !std::path::Path::new(&repo.path).exists() {
            continue;
        }
        let Some(url) = origin_of(&repo).await else {
            continue;
        };
        let Some(parsed) = crate::git::remote_url::parse_remote_url(&url, &["github.com"]) else {
            continue;
        };
        let (Some(owner), Some(name)) = (
            parsed.owner.clone().filter(|o| !o.is_empty()),
            parsed.repo.clone().filter(|r| !r.is_empty()),
        ) else {
            continue;
        };
        if !parsed.is_git_hub {
            continue;
        }
        if super::accounts::repo_account(env, &repo, Some(&url))["id"].as_str() != Some(account_id)
        {
            continue;
        }
        if out.iter().any(|w| {
            w.owner.to_lowercase() == owner.to_lowercase()
                && w.name.to_lowercase() == name.to_lowercase()
        }) {
            continue;
        }
        out.push(Watched { repo, owner, name });
    }
    out
}

/// A finished notification from a draft (`{ ...rest, id, accountId, … }`).
fn item(
    d: Draft,
    id: String,
    account_id: &str,
    login: &str,
    provider: &str,
    repo_id: &str,
    repo: &str,
) -> Value {
    let mut m = d;
    m.remove("key");
    m.insert("id".into(), json!(id));
    m.insert("accountId".into(), json!(account_id));
    m.insert("accountLogin".into(), json!(login));
    m.insert("provider".into(), json!(provider));
    m.insert("repoId".into(), json!(repo_id));
    m.insert("repo".into(), json!(repo));
    m.insert("read".into(), json!(false));
    m.insert("own".into(), json!(false));
    Value::Object(m)
}

async fn check_repo(
    client: &crate::github::client::GitHubClient,
    acct: (&str, &str),
    w: &Watched,
    data: &mut Map<String, Value>,
) -> Result<Vec<Value>, Friendly> {
    let key = format!("{}:{}", acct.0, w.repo.id);
    let now = crate::js::iso_now();
    let watch = data.entry("watch").or_insert_with(|| json!({}));
    let first = watch.get(&key).is_none();
    let mut st = watch
        .get(&key)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_else(|| {
            json!({ "since": now, "runs": {} })
                .as_object()
                .cloned()
                .unwrap_or_default()
        });
    st.remove("eventIds");
    let mut drafts: Vec<Draft> = vec![];
    let enc = crate::ported::github::encode_uri_component;
    let base = format!("/repos/{}/{}", enc(&w.owner), enc(&w.name));

    let snap = client
        .graphql(
            SNAPSHOT_QUERY,
            json!({ "o": w.owner, "n": w.name }),
            Some("read repository activity"),
        )
        .await?;
    let prev_seen = st
        .get("snapshot")
        .and_then(|s| s["seen"].as_array().cloned())
        .unwrap_or_default();
    let parsed = parse_snapshot(&snap, &prev_seen);
    let since = st
        .get("since")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    match st.get("snapshot") {
        Some(prev) if prev.is_object() => drafts.extend(diff_snapshot(prev, &parsed, &since, &now)),
        _ => {
            st.insert("since".into(), json!(now));
        }
    }
    st.insert("snapshot".into(), parsed.snap.clone());

    let opts = crate::github::client::RequestOptions {
        query: vec![("per_page", "15".into())],
        action: Some("read workflow runs"),
        ..Default::default()
    };
    if let Ok(runs) = client.get(&format!("{base}/actions/runs"), opts).await {
        let list = runs["workflow_runs"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let seen = st
            .get("runs")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let since = st
            .get("since")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let (d, next) = runs_to_activity(&list, &seen, if first { "9999" } else { &since });
        st.insert("runs".into(), Value::Object(next));
        drafts.extend(d);
    }

    let wt = crate::git::runner::run_git(
        std::path::Path::new(&w.repo.path),
        &["worktree", "list", "--porcelain"],
        Default::default(),
    )
    .await
    .ok();
    if let Some(out) = wt {
        let now_wt = parse_worktrees(&out);
        if let (Some(before), false) = (st.get("worktrees").and_then(Value::as_object), first) {
            drafts.extend(worktree_changes(before, &now_wt, &now));
        }
        st.insert("worktrees".into(), json!(now_wt));
    }
    data.entry("watch").or_insert_with(|| json!({}))[&key] = Value::Object(st);
    let login = acct.1.to_lowercase();
    Ok(drafts
        .into_iter()
        .filter(|d| {
            d.get("kind") != Some(&json!("worktree"))
                && !d
                    .get("actor")
                    .and_then(Value::as_str)
                    .is_some_and(|a| a.to_lowercase() == login)
        })
        .map(|d| {
            let k = crate::ported::github::js_string(&d["key"]);
            item(
                d,
                format!("{}:{}:{k}", acct.0, w.repo.id),
                acct.0,
                acct.1,
                "github",
                &w.repo.id,
                &format!("{}/{}", w.owner, w.name),
            )
        })
        .collect())
}

/// `trackingRef`: where this computer last saw the branch on that remote.
async fn tracking_ref(path: &str, remote: &str, branch: &str) -> Option<String> {
    if !crate::git::push::is_valid_remote_name(remote)
        || !crate::git::branches::is_valid_branch_name(branch)
    {
        return None;
    }
    let r = format!("refs/remotes/{remote}/{branch}");
    let out = crate::git::runner::run_git(
        std::path::Path::new(path),
        &["rev-parse", "--verify", "--quiet", &r],
        Default::default(),
    )
    .await
    .unwrap_or_default();
    let t = crate::js::trim(&out).to_string();
    (!t.is_empty()).then_some(t)
}

/// `providerWatches`: repositories on a connected GitLab / Bitbucket / Azure DevOps / Gitea server,
/// with their remote branches and tags now (`refs` null when the server did not answer).
async fn provider_watches(env: &Env) -> Vec<Value> {
    let conns = super::providers::all(env);
    if conns.is_empty() {
        return vec![];
    }
    let known = super::providers::host_map(env);
    let low = |v: &Value| v.as_str().unwrap_or("").to_lowercase();
    let mut out: Vec<Value> = vec![];
    for rec in crate::stores::repos::list(&env.user_data) {
        if out.len() >= MAX_REPOS {
            break;
        }
        let path = rec["path"].as_str().unwrap_or("").to_string();
        if path.is_empty() || !std::path::Path::new(&path).exists() {
            continue;
        }
        let git = crate::git::service::GitService::new(&path, false);
        let remotes = git.remotes().await.unwrap_or_default();
        let Some(r) = remotes
            .iter()
            .find(|r| r.name == "origin")
            .or(remotes.first())
        else {
            continue;
        };
        let url = &r.push_url;
        let Some(parsed) = super::auth::parse(url).filter(|p| !p.is_git_hub) else {
            continue;
        };
        let ssh_host = parsed.host.as_deref().filter(|_| parsed.protocol == "ssh");
        let p = super::provider_detect::detect_provider(url, ssh_host, &known);
        if p.is_null() || p["id"] == json!("github") {
            continue;
        }
        let Some(c) = conns.iter().find(|c| {
            c["provider"] == p["id"]
                && if c["provider"] == json!("azure") {
                    low(&c["org"]) == low(&p["org"])
                } else {
                    c["host"] == p["host"]
                }
        }) else {
            continue;
        };
        // A repository and its worktrees share one remote: watch it once.
        if out
            .iter()
            .any(|w| w["provider"] == p["id"] && low(&w["label"]) == low(&p["path"]))
        {
            continue;
        }
        let id = c["id"].as_str().unwrap_or("");
        let refs = match super::sign_in::connection_auth(env, &parsed, url, id) {
            Ok(auth) => remote_refs(&path, &r.name, auth).await,
            Err(_) => None,
        };
        out.push(json!({
            "repoId": rec["id"], "repoPath": path, "accountId": format!("conn:{id}"), "login": c["username"],
            "provider": p["id"], "label": p["path"], "remote": r.name, "refs": refs,
        }));
    }
    out
}

/// `lsRemoteRefs`: ref → commit of every branch and tag on the server.
async fn remote_refs(
    path: &str,
    remote: &str,
    auth: super::auth::Resolved,
) -> Option<Map<String, Value>> {
    if !crate::git::push::is_valid_remote_name(remote) {
        return None;
    }
    if let Some(t) = &auth.transport_url {
        crate::git::push::validate_remote_url(t).ok()?;
    }
    let target = auth.transport_url.as_deref().unwrap_or(remote);
    let opts = crate::git::runner::RunOpts {
        env: auth.env,
        secrets: auth.secrets,
        timeout: Some(Duration::from_secs(60)),
        ..Default::default()
    };
    let args = ["ls-remote", "--heads", "--tags", "--", target];
    let out = crate::git::runner::run_git(std::path::Path::new(path), &args, opts)
        .await
        .ok()?;
    Some(parse_remote_refs(&out))
}

fn parse_remote_refs(out: &str) -> Map<String, Value> {
    out.lines()
        .filter_map(|l| crate::js::trim(l).split_once('\t'))
        .filter(|(sha, r)| !sha.is_empty() && !r.is_empty() && !r.ends_with("^{}"))
        .map(|(sha, r)| (r.to_string(), json!(sha)))
        .collect()
}

/// `checkProviderRepo`: another provider's branches and tags against the last check.
async fn check_provider_repo(w: &Value, data: &mut Map<String, Value>) -> Result<Vec<Value>, ()> {
    let js = crate::ported::github::js_string;
    let (account_id, repo_id, path, remote) = (
        js(&w["accountId"]),
        js(&w["repoId"]),
        js(&w["repoPath"]),
        js(&w["remote"]),
    );
    let key = format!("{account_id}:{repo_id}");
    let now = crate::js::iso_now();
    let refs = w["refs"].as_object().cloned().ok_or(())?;
    let watch = data.entry("watch").or_insert_with(|| json!({}));
    let mut st = watch
        .get(&key)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_else(|| {
            json!({ "since": now, "runs": {} })
                .as_object()
                .cloned()
                .unwrap_or_default()
        });
    let name_of = |r: &str| {
        r.strip_prefix("refs/heads/")
            .or_else(|| r.strip_prefix("refs/tags/"))
            .unwrap_or(r)
            .to_string()
    };
    let mut drafts: Vec<Draft> = vec![];
    let d = |pairs: Vec<(&str, Value)>| -> Draft {
        pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
    };
    if let Some(prev) = st.get("refs").and_then(Value::as_object).cloned() {
        for (r, sha) in &refs {
            let before = prev.get(r);
            if before == Some(sha) {
                continue;
            }
            let name = name_of(r);
            let sha_s = js(sha);
            if r.starts_with("refs/tags/") {
                if before.is_none() {
                    drafts.push(d(vec![
                        ("key", json!(format!("tag:{name}:{sha_s}"))),
                        ("kind", json!("tag")),
                        ("tone", json!("success")),
                        ("action", json!("created tag")),
                        ("subject", json!(name)),
                        ("ref", json!(name)),
                        ("at", json!(now)),
                    ]));
                }
                continue;
            }
            if tracking_ref(&path, &remote, &name).await.as_deref() == Some(sha_s.as_str()) {
                continue;
            }
            drafts.push(if before.is_some() {
                let short: String = sha_s.chars().take(7).collect();
                d(vec![
                    ("key", json!(format!("push:{name}:{sha_s}"))),
                    ("kind", json!("push")),
                    ("tone", json!("info")),
                    ("action", json!("pushed to")),
                    ("subject", json!(name)),
                    ("ref", json!(name)),
                    ("detail", json!(format!("now at {short}"))),
                    ("at", json!(now)),
                ])
            } else {
                d(vec![
                    ("key", json!(format!("branch:{name}:{sha_s}"))),
                    ("kind", json!("branch-create")),
                    ("tone", json!("success")),
                    ("action", json!("created branch")),
                    ("subject", json!(name)),
                    ("ref", json!(name)),
                    ("at", json!(now)),
                ])
            });
        }
        for (r, sha) in &prev {
            if refs.contains_key(r) || !r.starts_with("refs/heads/") {
                continue;
            }
            let name = name_of(r);
            if tracking_ref(&path, &remote, &name).await.is_none() {
                continue;
            }
            drafts.push(d(vec![
                ("key", json!(format!("gone:{name}:{}", js(sha)))),
                ("kind", json!("branch-delete")),
                ("tone", json!("warning")),
                ("action", json!("deleted branch")),
                ("subject", json!(name)),
                ("ref", json!(name)),
                ("at", json!(now)),
            ]));
        }
    }
    st.insert("refs".into(), Value::Object(refs));
    data.entry("watch").or_insert_with(|| json!({}))[&key] = Value::Object(st);
    let (login, provider, label) = (js(&w["login"]), js(&w["provider"]), js(&w["label"]));
    Ok(drafts
        .into_iter()
        .map(|dr| {
            let k = js(&dr["key"]);
            item(
                dr,
                format!("{key}:{k}"),
                &account_id,
                &login,
                &provider,
                &repo_id,
                &label,
            )
        })
        .collect())
}

fn set_runtime(
    status: &'static str,
    message: Option<String>,
    watching: Option<Vec<String>>,
    checked: bool,
) {
    let mut rt = RUNTIME.lock().unwrap();
    rt.status = status;
    rt.message = message;
    if let Some(w) = watching {
        rt.watching = w;
    }
    if checked {
        rt.checked_at = Some(crate::js::iso_now());
    }
}

async fn poll_once(env: &Env) {
    let data = load(env);
    if snoozed(&data) {
        changed(env, &data);
        return;
    }
    let accts: Vec<(String, String)> = super::accounts::all(env)
        .iter()
        .map(|a| {
            (
                crate::ported::github::js_string(&a["id"]),
                crate::ported::github::js_string(&a["login"]),
            )
        })
        .collect();
    let watches = provider_watches(env).await;
    if accts.is_empty() && watches.is_empty() {
        set_runtime(
            "signed-out",
            Some("Add an account to get notifications.".into()),
            Some(vec![]),
            false,
        );
        changed(env, &data);
        return;
    }
    // The file may change while the servers are asked (read state, clear): work on a copy, merge at the end.
    let mut work = data.clone();
    let mut fresh: Vec<Value> = vec![];
    let mut watching: Vec<String> = vec![];
    let mut signed_out: Vec<String> = vec![];
    let (mut checked, mut failures) = (0usize, 0usize);
    for (id, login) in &accts {
        let Some(client) = super::github::account_client(env, id).await else {
            signed_out.push(login.clone());
            continue;
        };
        for w in repos_for(env, id).await.into_iter().take(MAX_REPOS) {
            watching.push(format!("{}/{}", w.owner, w.name));
            checked += 1;
            match check_repo(&client, (id, login), &w, &mut work).await {
                Ok(items) => fresh.extend(items),
                Err(_) => failures += 1,
            }
        }
    }
    for w in watches.iter().take(MAX_REPOS) {
        watching.push(crate::ported::github::js_string(&w["label"]));
        checked += 1;
        match check_provider_repo(w, &mut work).await {
            Ok(items) => fresh.extend(items),
            Err(_) => failures += 1,
        }
    }
    if checked == 0 {
        let msg = if signed_out.is_empty() {
            "None of your repositories belong to an added account yet.".to_string()
        } else {
            format!("Sign in to {} to get notifications.", signed_out.join(", "))
        };
        set_runtime(
            if signed_out.is_empty() {
                "no-repos"
            } else {
                "signed-out"
            },
            Some(msg),
            Some(watching),
            true,
        );
    } else {
        let status = if failures == checked { "error" } else { "ok" };
        let msg = if status == "error" {
            Some("The servers could not be reached. Retrying in a minute.".to_string())
        } else if !signed_out.is_empty() {
            Some(format!(
                "Not watching {} (signed out).",
                signed_out.join(", ")
            ))
        } else {
            None
        };
        set_runtime(status, msg, Some(watching), true);
    }
    // Merge: the file as it is now, with this check's watch state and new items.
    let mut data = load(env);
    data.insert(
        "watch".into(),
        work.get("watch").cloned().unwrap_or_else(|| json!({})),
    );
    if !fresh.is_empty() {
        let mut items = items_of(&data);
        let ids: std::collections::HashSet<String> = items
            .iter()
            .map(|n| crate::ported::github::js_string(&n["id"]))
            .collect();
        let added: Vec<Value> = fresh
            .into_iter()
            .filter(|n| !ids.contains(&crate::ported::github::js_string(&n["id"])))
            .collect();
        let accounts: std::collections::BTreeSet<String> = added
            .iter()
            .map(|n| crate::ported::github::js_string(&n["accountId"]))
            .collect();
        items.extend(added);
        for a in accounts {
            let mut mine: Vec<&Value> = items
                .iter()
                .filter(|n| crate::ported::github::js_string(&n["accountId"]) == a)
                .collect();
            if mine.len() <= MAX_ITEMS_PER_ACCOUNT {
                continue;
            }
            mine.sort_by(|x, y| {
                y["at"]
                    .as_str()
                    .unwrap_or("")
                    .cmp(x["at"].as_str().unwrap_or(""))
            });
            let drop: std::collections::HashSet<String> = mine[MAX_ITEMS_PER_ACCOUNT..]
                .iter()
                .map(|n| crate::ported::github::js_string(&n["id"]))
                .collect();
            items.retain(|n| !drop.contains(&crate::ported::github::js_string(&n["id"])));
        }
        data.insert("items".into(), Value::Array(items));
    }
    save(env, &data);
    changed(env, &data);
}
