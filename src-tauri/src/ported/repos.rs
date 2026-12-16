//! The repository list channels of src/main/ipc/handlers.ts: `summarize` and the repo:* handlers
//! that only read or change repositories.json.

use super::common::{
    as_boolean, as_enum, as_line, as_object, as_string, Friendly, Outcome, Repo, StrOpts,
};
use super::Env;
use crate::git::remote_url::parse_remote_url;
use crate::git::service::GitService;
use crate::stores::repos;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// `providerWebHosts`: web hosts of the repositories' providers seen this session (links to them may be opened).
pub(super) static PROVIDER_WEB_HOSTS: once_cell::sync::Lazy<Mutex<HashSet<String>>> =
    once_cell::sync::Lazy::new(Default::default);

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
        actions: vec![],
        extra: Map::new(),
    }
}

fn not_found() -> Friendly {
    app_err(
        "not-found",
        "Repository Not Found",
        "That repository is no longer registered in the app.",
    )
}

/// The record behind `ctx.repo(id)`.
fn record(env: &Env, id: Option<&Value>) -> Result<Value, Friendly> {
    let r = super::common::repo(&env.user_data, id)?;
    repos::get(&env.user_data, &r.id).ok_or_else(not_found)
}

fn as_repo(v: &Value) -> Repo {
    Repo {
        id: v["id"].as_str().unwrap_or("").to_string(),
        name: v["name"].as_str().map(str::to_string),
        path: v["path"].as_str().unwrap_or("").to_string(),
        run_hooks: v["settings"]["runHooks"] == json!(true),
        settings: v["settings"].clone(),
    }
}

/// `knownHosts()`: connected self-hosted servers, and GitHub Enterprise hosts of added accounts.
fn known_hosts(env: &Env) -> HashMap<String, String> {
    let mut map: HashMap<String, String> = HashMap::new();
    for c in super::providers::all(env) {
        if let (Some(h), Some(p)) = (c["host"].as_str(), c["provider"].as_str()) {
            map.insert(h.to_string(), p.to_string());
        }
    }
    static HOST: once_cell::sync::Lazy<regex::Regex> =
        once_cell::sync::Lazy::new(|| regex::Regex::new(r"^https?://(?:api\.)?([^/]+)").unwrap());
    for a in super::accounts::all(env) {
        if let Some(h) = a["apiBaseUrl"]
            .as_str()
            .and_then(|u| HOST.captures(u))
            .map(|m| m[1].to_lowercase())
        {
            if h != "github.com" {
                map.insert(h, "github".into());
            }
        }
    }
    map
}

/// `ctx.secrets.status(id)`, asked of the original (it owns the secret files).
async fn secrets_status(env: &Env, id: &str) -> Value {
    let (pat, key) = super::repo_secrets::status(env, id);
    json!({ "pat": pat, "githubAppKey": key, "encryptionAvailable": env.encryption_available })
}

fn base_name(p: &str) -> String {
    Path::new(p)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn auth_status_text(repo: &Value, remote_url: Option<&str>, saved: &Value) -> String {
    let Some(url) = remote_url else {
        return "No remote configured".into();
    };
    let protocol = parse_remote_url(url, &["github.com"]).map_or("unknown", |p| p.protocol);
    let s = &repo["settings"];
    if protocol == "local" {
        return "Local remote".into();
    }
    if protocol == "ssh" {
        let mut parts = vec![match s["sshKeyPath"].as_str().filter(|k| !k.is_empty()) {
            Some(k) => format!("SSH key {}", base_name(k)),
            None => "SSH".into(),
        }];
        if super::common::truthy(Some(&s["githubApp"])) {
            parts.push("GitHub App configured".into());
        }
        return parts.join(" · ");
    }
    let mut parts = vec![protocol.to_uppercase()];
    if super::common::truthy(Some(&s["githubApp"])) {
        parts.push("GitHub App configured".into());
    }
    let allow = s["allowSavedCredentials"] == json!(true);
    if allow && saved["pat"] == json!(true) {
        parts.push("PAT saved".into());
    }
    if allow && saved["githubAppKey"] == json!(true) {
        parts.push("App key saved".into());
    }
    if parts.len() == 1 {
        parts.push("asks every time".into());
    }
    parts.join(" · ")
}

fn resolve(base: &Path, rel: &str) -> PathBuf {
    let joined = base.join(rel);
    let mut out = PathBuf::new();
    for c in joined.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

/// `mainWorktreeOf(dir)`: the main repository folder of a linked worktree, from its `.git` file.
fn main_worktree_of(dir: &str) -> Option<String> {
    let dot_git = Path::new(dir).join(".git");
    if !std::fs::metadata(&dot_git).ok()?.is_file() {
        return None;
    }
    let text = std::fs::read_to_string(&dot_git).ok()?;
    let line = text
        .split('\n')
        .find_map(|l| l.strip_prefix("gitdir:"))?
        .trim();
    let gitdir = resolve(Path::new(dir), line);
    let common = match std::fs::read_to_string(gitdir.join("commondir")) {
        Ok(c) => resolve(&gitdir, c.trim()),
        Err(_) => resolve(&gitdir, "../.."),
    };
    if base_name(&common.to_string_lossy()).to_lowercase() == ".git" {
        common.parent().map(|p| p.to_string_lossy().into_owned())
    } else {
        None
    }
}

fn norm(p: &str) -> String {
    let r = p.trim_end_matches(['\\', '/']).to_string();
    if cfg!(any(windows, target_os = "macos")) {
        r.to_lowercase()
    } else {
        r
    }
}

/// `parentOfMissingWorktree(dir, repos)`.
fn parent_of_missing_worktree(dir: &str, list: &[Value]) -> Option<Value> {
    let target = norm(dir);
    let others: Vec<&Value> = list
        .iter()
        .filter(|r| norm(r["path"].as_str().unwrap_or("")) != target)
        .collect();
    for r in &others {
        let root = Path::new(r["path"].as_str().unwrap_or(""))
            .join(".git")
            .join("worktrees");
        let Ok(names) = std::fs::read_dir(&root) else {
            continue;
        };
        for n in names.flatten() {
            if let Ok(g) = std::fs::read_to_string(n.path().join("gitdir")) {
                let parent = Path::new(g.trim())
                    .parent()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if norm(&parent) == target {
                    return Some((*r).clone());
                }
            }
        }
    }
    let base = base_name(&target);
    let mut best: Option<&Value> = None;
    for r in &others {
        let name = base_name(&norm(r["path"].as_str().unwrap_or("")));
        let better = best.map_or(true, |b| {
            name.len() > base_name(b["path"].as_str().unwrap_or("")).len()
        });
        if !name.is_empty()
            && base.starts_with(&format!("{name}-"))
            && Path::new(r["path"].as_str().unwrap_or(""))
                .join(".git")
                .exists()
            && better
        {
            best = Some(r);
        }
    }
    best.cloned()
}

/// `summarize(repo)`.
pub(super) async fn summarize(env: &Env, rec: &Value) -> Value {
    let path = rec["path"].as_str().unwrap_or("").to_string();
    let id = rec["id"].as_str().unwrap_or("").to_string();
    let exists = Path::new(&path).exists();
    let mut branch: Option<String> = None;
    let mut change_count = 0usize;
    let mut has_conflicts = false;
    let mut remote_url: Option<String> = None;
    if exists {
        let git = GitService::new(&path, false);
        if let Ok(st) = git.status().await {
            let s = &st.status;
            branch = s
                .branch
                .clone()
                .or_else(|| s.detached.then(|| "detached HEAD".to_string()));
            let mut set = HashSet::new();
            for list in [&s.staged, &s.unstaged, &s.untracked, &s.conflicted] {
                for f in list {
                    set.insert(f.path.clone());
                }
            }
            change_count = set.len();
            has_conflicts = !s.conflicted.is_empty();
            if let Ok(r) = super::push::primary_remote(&git, s.upstream.as_deref()).await {
                remote_url = r.map(|(_, u)| u);
            }
        }
    }
    let saved = secrets_status(env, &id).await;
    let parsed = remote_url
        .as_deref()
        .and_then(|u| parse_remote_url(u, &["github.com"]));
    let mut worktree_of: Option<String> = None;
    if exists {
        let parent = main_worktree_of(&path).and_then(|m| repos::find_by_path(&env.user_data, &m));
        if let Some(p) = parent.filter(|p| p["id"].as_str() != Some(id.as_str())) {
            let pid = p["id"].as_str().unwrap_or("").to_string();
            let b = branch.as_deref().filter(|b| *b != "detached HEAD");
            repos::set_worktree_parent(&env.user_data, &id, Some(&pid), b.map(Some));
            worktree_of = Some(pid);
        }
    } else {
        let known = rec["worktreeParent"]
            .as_str()
            .and_then(|p| repos::get(&env.user_data, p));
        let parent =
            known.or_else(|| parent_of_missing_worktree(&path, &repos::list(&env.user_data)));
        if let Some(p) = parent.filter(|p| p["id"].as_str() != Some(id.as_str())) {
            let pid = p["id"].as_str().unwrap_or("").to_string();
            repos::set_worktree_parent(&env.user_data, &id, Some(&pid), None);
            worktree_of = Some(pid);
        }
    }
    let provider = remote_url.as_deref().map_or(Value::Null, |u| {
        let resolved = parsed
            .as_ref()
            .filter(|p| p.protocol == "ssh")
            .and_then(|p| p.host.clone());
        super::provider_detect::detect_provider(u, resolved.as_deref(), &known_hosts(env))
    });
    if let Some(h) = provider["web"]
        .as_str()
        .and_then(|w| url::Url::parse(w).ok())
        .and_then(|u| u.host_str().map(str::to_string))
    {
        PROVIDER_WEB_HOSTS.lock().unwrap().insert(h);
    }
    let repo = as_repo(rec);
    let ident = super::accounts::repo_identity(env, &repo, parsed.as_ref());
    // The record as stored now (the worktree parent may have just been remembered), as `...repo`.
    let mut out = match rec.as_object() {
        Some(o) => o.clone(),
        None => Map::new(),
    };
    let github = match &parsed {
        Some(p) if p.is_git_hub => match (&p.owner, &p.repo) {
            (Some(o), Some(r)) if !o.is_empty() && !r.is_empty() => {
                json!({ "owner": o, "repo": r })
            }
            _ => Value::Null,
        },
        _ => Value::Null,
    };
    out.insert("worktreeOf".into(), json!(worktree_of));
    out.insert("github".into(), github);
    out.insert("provider".into(), provider);
    if let Some(i) = ident.as_object() {
        for (k, v) in i {
            out.insert(k.clone(), v.clone());
        }
    }
    out.insert("exists".into(), json!(exists));
    out.insert("branch".into(), json!(branch));
    out.insert("changeCount".into(), json!(change_count));
    out.insert("hasConflicts".into(), json!(has_conflicts));
    out.insert(
        "remoteUrl".into(),
        json!(remote_url
            .as_deref()
            .map(|u| crate::redact::redact_secrets(u, &[]))),
    );
    out.insert(
        "authStatus".into(),
        json!(auth_status_text(rec, remote_url.as_deref(), &saved)),
    );
    out.insert("savedSecrets".into(), saved);
    Value::Object(out)
}

pub async fn list(_payload: &Value, env: &Env) -> Outcome {
    let mut out = Vec::new();
    for r in repos::list(&env.user_data) {
        out.push(summarize(env, &r).await);
    }
    Outcome::Ok(Value::Array(out))
}

pub async fn summary(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let rec = try_out!(record(env, p.get("repoId")));
    Outcome::Ok(summarize(env, &rec).await)
}

pub async fn set_favorite(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let rec = try_out!(record(env, p.get("repoId")));
    let fav = try_out!(as_boolean(p.get("favorite"), "favorite"));
    let id = rec["id"].as_str().unwrap_or("");
    let updated = repos::update(&env.user_data, id, |r| {
        if fav {
            r.insert("favorite".into(), json!(true));
        } else {
            r.remove("favorite");
        }
        true
    });
    match updated {
        Some(u) => Outcome::Ok(summarize(env, &u).await),
        None => Outcome::Err(not_found()),
    }
}

pub async fn contributors(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(super::common::git(&env.user_data, p.get("repoId")));
    if !g.has_head().await {
        return Outcome::Ok(json!([]));
    }
    let out = match g
        .out(&["log", "--all", "--no-merges", "--format=%aN%x1f%aE%x1f%aI"])
        .await
    {
        Ok(o) => o,
        Err(e) => return Outcome::Git(e),
    };
    let mut order: Vec<String> = Vec::new();
    let mut by: HashMap<String, (String, String, u64, String, String)> = HashMap::new();
    for line in out.split('\n') {
        let f: Vec<&str> = line.split('\x1f').collect();
        let (Some(name), Some(email), Some(date)) = (f.first(), f.get(1), f.get(2)) else {
            continue;
        };
        if date.is_empty() {
            continue;
        }
        let key = email.to_lowercase();
        match by.get_mut(&key) {
            None => {
                order.push(key.clone());
                by.insert(
                    key,
                    (
                        name.to_string(),
                        email.to_string(),
                        1,
                        date.to_string(),
                        date.to_string(),
                    ),
                );
            }
            Some(c) => {
                c.2 += 1;
                if *date < c.3.as_str() {
                    c.3 = date.to_string();
                }
                if *date > c.4.as_str() {
                    c.4 = date.to_string();
                }
            }
        }
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let day = 86_400_000i64;
    let mut list: Vec<(String, String, u64, String, String)> =
        order.into_iter().filter_map(|k| by.remove(&k)).collect();
    // A stable sort, as Array.prototype.sort.
    list.sort_by_key(|c| std::cmp::Reverse(c.2));
    let out: Vec<Value> = list
        .into_iter()
        .take(1000)
        .map(|(name, email, commits, first, last)| {
            let t = |s: &str| parse_iso_millis(s).unwrap_or(0);
            let status = if now - t(&last) > 90 * day {
                "left"
            } else if now - t(&first) <= 30 * day {
                "joined"
            } else {
                "active"
            };
            json!({ "name": name, "email": email, "commits": commits, "firstCommit": first, "lastCommit": last, "status": status })
        })
        .collect();
    Outcome::Ok(Value::Array(out))
}

/// `ctx.secrets.forget(id, kind)` in the original, which owns the secret files.
async fn forget(env: &Env, id: &str, kind: Option<&str>) {
    super::repo_secrets::forget(env, id, kind);
}

pub async fn forget_secrets(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let rec = try_out!(record(env, p.get("repoId")));
    let kind = match p.get("kind") {
        None => None,
        Some(v) => Some(try_out!(as_enum(Some(v), "kind", &["pat", "githubAppKey"]))),
    };
    let repo = as_repo(&rec);
    forget(env, &repo.id, kind.as_deref()).await;
    super::common::record_operation(
        env,
        &repo,
        "Forget credentials",
        "SUCCESS",
        match &kind {
            Some(k) => format!("Removed saved {k}"),
            None => "Removed all saved credentials".into(),
        },
    );
    // The original summarizes the record it just changed: its last operation included.
    let rec = repos::get(&env.user_data, &repo.id).unwrap_or(rec);
    Outcome::Ok(summarize(env, &rec).await)
}

/// `validateApiBaseUrl`.
pub(super) fn validate_api_base_url(raw: &str) -> Result<String, Friendly> {
    let bad = |m: &str| app_err("invalid-api-url", "Invalid API URL", m);
    let u = url::Url::parse(raw).map_err(|_| bad("The GitHub API URL is not a valid URL."))?;
    if u.scheme() != "https" || !u.username().is_empty() || u.password().is_some() {
        return Err(bad(
            "The GitHub API URL must be an https:// URL without credentials.",
        ));
    }
    Ok(u.to_string().trim_end_matches('/').to_string())
}

fn line(v: &Value, name: &str, max: usize) -> Result<String, Friendly> {
    as_line(
        Some(v),
        name,
        StrOpts {
            max,
            ..Default::default()
        },
    )
}

/// A JS-truthy setting value: `x ? … : undefined`.
fn js_truthy(v: &Value) -> bool {
    super::common::truthy(Some(v))
}

pub async fn update_settings(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let rec = try_out!(record(env, p.get("repoId")));
    let s = match p.get("settings") {
        Some(Value::Object(o)) => o.clone(),
        _ => return Outcome::Err(Friendly::invalid("settings must be an object")),
    };
    let mut patch: Vec<(&str, Option<Value>)> = Vec::new();
    for k in [
        "runHooks",
        "allowSystemCredentials",
        "allowSavedCredentials",
    ] {
        if let Some(v) = s.get(k) {
            patch.push((k, Some(json!(try_out!(as_boolean(Some(v), k))))));
        }
    }
    if let Some(v) = s.get("patUsername") {
        patch.push((
            "patUsername",
            if js_truthy(v) {
                Some(json!(try_out!(line(v, "username", 100))))
            } else {
                None
            },
        ));
    }
    if let Some(v) = s.get("sshKeyPath") {
        if !v.is_null() {
            return Outcome::Err(Friendly::invalid(
                "The SSH key can only be chosen with the file dialog",
            ));
        }
        patch.push(("sshKeyPath", None));
    }
    if let Some(v) = s.get("remoteAuth") {
        patch.push((
            "remoteAuth",
            if v.is_null() {
                None
            } else {
                Some(json!(try_out!(as_enum(
                    Some(v),
                    "remote authentication",
                    &["ssh", "pat", "system"]
                ))))
            },
        ));
    }
    if let Some(v) = s.get("commitSigning") {
        patch.push((
            "commitSigning",
            if v.is_null() {
                None
            } else {
                Some(json!(try_out!(as_enum(
                    Some(v),
                    "commit signing",
                    &["signed", "unsigned"]
                ))))
            },
        ));
    }
    if let Some(v) = s.get("actionAuth") {
        let a = match v {
            Value::Object(o) => o,
            _ => return Outcome::Err(Friendly::invalid("actionAuth must be an object")),
        };
        let mut next = rec["settings"]["actionAuth"]
            .as_object()
            .cloned()
            .unwrap_or_default();
        for (keys, allowed) in [
            (
                &["push", "pull", "merge"][..],
                &["ssh", "pat", "system"][..],
            ),
            (
                &["prMerge", "deploy"][..],
                &["session", "pat", "github-app"][..],
            ),
        ] {
            for k in keys {
                if let Some(x) = a.get(*k) {
                    if x.is_null() {
                        next.remove(*k);
                    } else {
                        let e = try_out!(as_enum(Some(x), &format!("{k} sign-in"), allowed));
                        next.insert((*k).to_string(), json!(e));
                    }
                }
            }
        }
        let any = next.values().any(|v| !v.is_null());
        patch.push(("actionAuth", any.then_some(Value::Object(next))));
    }
    if let Some(v) = s.get("signIn") {
        if v.is_null() {
            patch.push(("signIn", None));
        } else {
            let g = match v {
                Value::Object(o) => o,
                _ => return Outcome::Err(Friendly::invalid("signIn must be an object")),
            };
            let key_path = match g.get("appKeyPath").filter(|x| js_truthy(x)) {
                Some(x) => Some(try_out!(as_string(
                    Some(x),
                    "App key",
                    StrOpts {
                        max: 1024,
                        ..Default::default()
                    }
                ))),
                None => None,
            };
            if let Some(k) = &key_path {
                if !k.to_lowercase().ends_with(".pem") {
                    return Outcome::Err(Friendly::invalid("The App key must be a .pem file"));
                }
            }
            let app_id = match g.get("appId").filter(|x| js_truthy(x)) {
                Some(x) => Some(try_out!(super::github_ops::as_numeric_id(
                    Some(x),
                    "App ID"
                ))),
                None => None,
            };
            let commit = try_out!(as_enum(
                g.get("commit"),
                "commit sign-in",
                &["account", "gpg"]
            ));
            let others = try_out!(as_enum(
                g.get("others"),
                "sign-in",
                &["account", "ssh", "app"]
            ));
            let mut o = json!({ "commit": commit, "others": others });
            if let Some(k) = key_path {
                o["appKeyPath"] = json!(k);
            }
            if let Some(a) = app_id {
                o["appId"] = json!(a);
            }
            patch.push(("signIn", Some(o)));
        }
    }
    if let Some(v) = s.get("apiBaseUrl") {
        patch.push((
            "apiBaseUrl",
            if js_truthy(v) {
                let l = try_out!(line(v, "API URL", 300));
                Some(json!(try_out!(validate_api_base_url(&l))))
            } else {
                None
            },
        ));
    }
    if let Some(v) = s.get("githubApp") {
        if v.is_null() {
            patch.push(("githubApp", None));
        } else {
            let g = match v {
                Value::Object(o) => o,
                _ => return Outcome::Err(Friendly::invalid("githubApp must be an object")),
            };
            let app_id = try_out!(super::github_ops::as_numeric_id(g.get("appId"), "App ID"));
            let owner = try_out!(super::github_pr_write::as_github_name(
                g.get("owner").unwrap_or(&Value::Null),
                "Owner"
            ));
            let repo = try_out!(super::github_pr_write::as_github_name(
                g.get("repo").unwrap_or(&Value::Null),
                "Repository"
            ));
            let mut o = json!({ "appId": app_id, "owner": owner, "repo": repo });
            match g.get("installationId") {
                None | Some(Value::Null) => {}
                Some(Value::String(x)) if x.is_empty() => {}
                Some(x) => {
                    o["installationId"] = json!(try_out!(super::github_ops::as_numeric_id(
                        Some(x),
                        "Installation ID"
                    )));
                }
            }
            patch.push(("githubApp", Some(o)));
        }
    }
    let id = rec["id"].as_str().unwrap_or("").to_string();
    let forget_saved = patch
        .iter()
        .any(|(k, v)| *k == "allowSavedCredentials" && v.as_ref() == Some(&json!(false)));
    let Some(updated) = repos::update_settings(&env.user_data, &id, &patch) else {
        return Outcome::Err(not_found());
    };
    if forget_saved {
        forget(env, &id, None).await;
    }
    Outcome::Ok(summarize(env, &updated).await)
}

/// `Date.parse` of git's strict ISO dates (`%aI`: `2024-01-02T03:04:05+02:00`).
pub(super) fn parse_iso_millis(s: &str) -> Option<i64> {
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, se) = (
        n(0, 4)?,
        n(5, 7)?,
        n(8, 10)?,
        n(11, 13)?,
        n(14, 16)?,
        n(17, 19)?,
    );
    // Fractional seconds (`toISOString`'s ".123"), then the zone.
    let mut rest = s.get(19..)?;
    let mut ms = 0;
    if let Some(f) = rest.strip_prefix('.') {
        let digits = f.bytes().take_while(u8::is_ascii_digit).count();
        ms = format!("{:0<3}", &f[..digits.min(3)])
            .parse::<i64>()
            .unwrap_or(0);
        rest = &f[digits..];
    }
    let off = match rest {
        "Z" | "" => 0,
        z => {
            let sign = if z.starts_with('-') { -1 } else { 1 };
            sign * (z.get(1..3)?.parse::<i64>().ok()? * 60 + z.get(4..6)?.parse::<i64>().ok()?)
        }
    };
    // Days from civil (Howard Hinnant).
    let yy = if mo <= 2 { y - 1 } else { y };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(((days * 86_400 + h * 3600 + mi * 60 + se) - off * 60) * 1000 + ms)
}
