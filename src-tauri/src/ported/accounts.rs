//! The account a repository belongs to (src/main/accounts/repoAccount.ts, AccountStore.ts),
//! read from userData/accounts.json, which Rust owns (the sidecar reloads it when it changes).

use super::common::{Friendly, Repo};
use super::Env;
use crate::git::remote_url::{parse_remote_url, ParsedRemote};
use crate::git::service::GitService;
use serde_json::{json, Value};

struct Accounts {
    /// `data.activeAccountId` as stored (matchOwner uses it unchecked).
    raw_active: Option<String>,
    list: Vec<Value>,
}

fn load(env: &Env) -> Accounts {
    let d: Value = std::fs::read_to_string(env.user_data.join("accounts.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    Accounts {
        raw_active: d["activeAccountId"].as_str().map(str::to_string),
        list: d["accounts"].as_array().cloned().unwrap_or_default(),
    }
}

/// `ctx.accounts.activeId()`'s record.
pub(super) fn active_account(env: &Env) -> Option<Value> {
    let a = load(env);
    let id = a.active_id()?.to_string();
    a.get(&id).cloned()
}

/// `ctx.accounts.get(id)`.
pub(super) fn account(env: &Env, id: &str) -> Option<Value> {
    load(env).get(id).cloned()
}

/// `ctx.accounts.list()`.
pub(super) fn all(env: &Env) -> Vec<Value> {
    load(env).list
}

/// `ctx.accounts.matchOwner(owner)?.account`.
pub(super) fn match_owner(env: &Env, owner: &str) -> Option<Value> {
    load(env).match_owner(owner).cloned()
}

/// The active account's `apiBaseUrl`, if one is active (`ctx.accounts.get(activeId())`).
pub(super) fn active_api_base(env: &Env) -> Option<String> {
    let a = load(env);
    let id = a.active_id()?;
    a.get(id)?["apiBaseUrl"].as_str().map(str::to_string)
}

impl Accounts {
    fn get(&self, id: &str) -> Option<&Value> {
        self.list.iter().find(|a| a["id"].as_str() == Some(id))
    }

    fn active_id(&self) -> Option<&str> {
        let id = self.raw_active.as_deref().filter(|s| !s.is_empty())?;
        self.get(id).map(|_| id)
    }

    fn match_owner(&self, owner: &str) -> Option<&Value> {
        let o = owner.to_lowercase();
        let login = |a: &Value| a["login"].as_str().unwrap_or("").to_lowercase();
        if let Some(p) = self.list.iter().find(|a| login(a) == o) {
            return Some(p);
        }
        let member: Vec<&Value> = self
            .list
            .iter()
            .filter(|a| {
                a["orgs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|g| g.as_str().unwrap_or("").to_lowercase() == o)
            })
            .collect();
        let active = member
            .iter()
            .find(|a| a["id"].as_str() == self.raw_active.as_deref());
        active.or(member.first()).copied()
    }

    /// `repoOwnerAccount`: the account chosen in the repository's settings, else the remote owner's.
    fn owner_of(&self, repo: &Repo, parsed: Option<&ParsedRemote>) -> Option<&Value> {
        if let Some(id) = repo.settings["accountId"]
            .as_str()
            .filter(|s| !s.is_empty())
        {
            if let Some(a) = self.get(id) {
                return Some(a);
            }
        }
        let parsed = parsed.filter(|p| p.is_git_hub)?;
        self.match_owner(parsed.owner.as_deref().filter(|o| !o.is_empty())?)
    }
}

/// `primaryRemote(git, null)` as a parsed URL; any failure counts as no remote.
async fn primary_remote(git: &GitService) -> Option<ParsedRemote> {
    let remotes = git.remotes().await.ok()?;
    let r = remotes
        .iter()
        .find(|r| r.name == "origin")
        .or(remotes.first())?;
    parse_remote_url(&r.push_url, &["github.com"])
}

/// `guardAccount`: refuses work on a repository that belongs to another added account.
pub async fn guard_account(
    env: &Env,
    repo: &Repo,
    git: &GitService,
    what: &str,
) -> Result<(), Friendly> {
    let parsed = primary_remote(git).await;
    assert_repo_account_active(env, repo, parsed.as_ref(), what)
}

/// `assertRepoAccountActive`: a repository that belongs to another added account needs that
/// account to be the active one.
pub(super) fn assert_repo_account_active(
    env: &Env,
    repo: &Repo,
    parsed: Option<&ParsedRemote>,
    what: &str,
) -> Result<(), Friendly> {
    let accounts = load(env);
    let Some(owner) = accounts.owner_of(repo, parsed) else {
        return Ok(());
    };
    let active_id = accounts.active_id();
    if owner["id"].as_str() == active_id {
        return Ok(());
    }
    let login = owner["login"].as_str().unwrap_or("");
    let using = active_id
        .and_then(|id| accounts.get(id))
        .map(|a| format!(", but you are using {}", a["login"].as_str().unwrap_or("")))
        .unwrap_or_default();
    let name = repo.name.as_deref().unwrap_or("undefined");
    Err(Friendly {
        code: "switch-account",
        title: format!("Switch to {login}"),
        message: format!("{name} belongs to {login}{using}. Switch to {login} to {what}."),
        actions: vec!["switch-account"],
        extra: [(
            "switchAccount".to_string(),
            json!({ "accountId": owner["id"], "login": login }),
        )]
        .into_iter()
        .collect(),
    })
}

/// `accountAuthor`: the active account's GitHub noreply identity when the repository belongs to it.
pub async fn account_author(env: &Env, repo: &Repo, git: &GitService) -> Option<Value> {
    let parsed = primary_remote(git).await;
    let accounts = load(env);
    let owner = accounts.owner_of(repo, parsed.as_ref())?;
    let parsed = parsed.filter(|p| p.is_git_hub)?;
    if owner["id"].as_str() != accounts.active_id() || accounts.active_id().is_none() {
        return None;
    }
    Some(noreply_author(owner, parsed.host.as_deref().unwrap_or("")))
}

/// An account as the author of a commit, with the noreply address of its server.
pub(super) fn noreply_author(account: &Value, host: &str) -> Value {
    let login = account["login"].as_str().unwrap_or("");
    let name = account["name"]
        .as_str()
        .filter(|n| !n.is_empty())
        .unwrap_or(login);
    json!({ "login": login, "name": name, "email": format!("{login}@users.noreply.{host}") })
}

/// `repoAccount(repo, remoteUrl)`: `{ id, login }` of the account the repository belongs to.
pub fn repo_account(env: &Env, repo: &Repo, remote_url: Option<&str>) -> Value {
    let parsed = remote_url.and_then(|u| parse_remote_url(u, &["github.com"]));
    let accounts = load(env);
    accounts.owner_of(repo, parsed.as_ref()).map_or(
        Value::Null,
        |a| json!({ "id": a["id"], "login": a["login"] }),
    )
}

/// `repoIdentity(repo, parsed)`: `{ identity, account, ownerLabel, missingAccount }`.
pub(super) fn repo_identity(env: &Env, repo: &Repo, parsed: Option<&ParsedRemote>) -> Value {
    let d: Value = std::fs::read_to_string(env.user_data.join("accounts.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    let accounts = load(env);
    let identity = parsed.and_then(|p| match (&p.host, &p.owner, &p.repo) {
        (Some(h), Some(o), Some(r)) if !h.is_empty() && !o.is_empty() && !r.is_empty() => {
            Some(format!("{h}/{o}/{r}"))
        }
        _ => None,
    });
    let account = accounts.owner_of(repo, parsed);
    let owner = parsed
        .filter(|p| p.is_git_hub)
        .and_then(|p| p.owner.clone());
    let missing = if account.is_some() {
        None
    } else {
        // `signedOutList()`: signed-out accounts that were not added back.
        let list: Vec<&Value> = d["signedOut"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|s| s["login"].is_string() && s["id"].is_string())
            .filter(|s| {
                let l = s["login"].as_str().unwrap_or("").to_lowercase();
                !accounts
                    .list
                    .iter()
                    .any(|a| a["login"].as_str().unwrap_or("").to_lowercase() == l)
            })
            .collect();
        let linked_id = repo.settings["accountId"]
            .as_str()
            .filter(|s| !s.is_empty());
        let mut found: Option<(Value, Option<String>)> = None;
        if let Some(lid) = linked_id {
            if accounts.get(lid).is_none() {
                if let Some(l) = list.iter().find(|s| s["id"].as_str() == Some(lid)) {
                    let login = l["login"].as_str().unwrap_or("").to_lowercase();
                    let via = owner.clone().filter(|o| o.to_lowercase() != login);
                    found = Some(((*l).clone(), via));
                }
            }
        }
        if found.is_none() {
            if let Some(o) = owner.as_deref().filter(|o| !o.is_empty()) {
                if accounts.match_owner(o).is_none() {
                    let ol = o.to_lowercase();
                    if let Some(p) = list
                        .iter()
                        .find(|s| s["login"].as_str().unwrap_or("").to_lowercase() == ol)
                    {
                        found = Some(((*p).clone(), None));
                    } else if let Some(m) = list.iter().find(|s| {
                        s["orgs"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .any(|g| g.as_str().unwrap_or("").to_lowercase() == ol)
                    }) {
                        found = Some(((*m).clone(), Some(o.to_string())));
                    }
                }
            }
        }
        found
    };
    let owner_login = account
        .map(|a| a["login"].as_str().unwrap_or("").to_string())
        .or_else(|| {
            missing
                .as_ref()
                .map(|(m, _)| m["login"].as_str().unwrap_or("").to_string())
        });
    let owner_label = owner.as_ref().map(|o| match &owner_login {
        Some(l) if !l.is_empty() && l.to_lowercase() == o.to_lowercase() => "personal".to_string(),
        _ => o.clone(),
    });
    let mut missing_json = Value::Null;
    if let Some((m, via)) = missing {
        missing_json = json!({ "login": m["login"], "viaOrg": via });
        if !m["apiBaseUrl"].is_null() {
            missing_json["apiBaseUrl"] = m["apiBaseUrl"].clone();
        }
    }
    json!({
        "identity": identity,
        "account": account.map_or(Value::Null, |a| json!({ "id": a["id"], "login": a["login"] })),
        "ownerLabel": owner_label,
        "missingAccount": missing_json,
    })
}

// ------------------------------------------------------------------ writes (AccountStore)
// Rust owns accounts.json now; the sidecar's AccountStore reloads it when the file changes.

const MAX_SIGNED_OUT: usize = 50;

fn file(env: &Env) -> std::path::PathBuf {
    env.user_data.join("accounts.json")
}

/// The file as `AccountStore.reload` normalises it.
fn read_raw(env: &Env) -> Value {
    let d: Value = std::fs::read_to_string(file(env))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    let signed_out: Vec<Value> = d["signedOut"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| s["login"].is_string() && s["id"].is_string())
        .cloned()
        .collect();
    json!({
        "version": 1,
        "activeAccountId": d["activeAccountId"].as_str().map_or(Value::Null, |s| json!(s)),
        "accounts": d["accounts"].as_array().cloned().unwrap_or_default(),
        "signedOut": signed_out,
    })
}

fn write_raw(env: &Env, d: &Value) {
    let _ = crate::stores::history::write_json(&file(env), d);
}

fn lower(v: &Value) -> String {
    v.as_str().unwrap_or("").to_lowercase()
}

/// `ctx.accounts.activeId()`.
pub(super) fn active_id(env: &Env) -> Option<String> {
    load(env).active_id().map(str::to_string)
}

/// `ctx.accounts.signedOutList()`.
pub(super) fn signed_out_list(env: &Env) -> Vec<Value> {
    let d = read_raw(env);
    let logins: Vec<String> = d["accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| lower(&a["login"]))
        .collect();
    d["signedOut"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| !logins.contains(&lower(&s["login"])))
        .cloned()
        .collect()
}

/// `ctx.accounts.setActive(id)`; false for an unknown account.
pub(super) fn set_active(env: &Env, id: Option<&str>) -> bool {
    let mut d = read_raw(env);
    if let Some(id) = id {
        if !d["accounts"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|a| a["id"].as_str() == Some(id))
        {
            return false;
        }
    }
    d["activeAccountId"] = id.map_or(Value::Null, |s| json!(s));
    write_raw(env, &d);
    true
}

fn new_id() -> String {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    let mut b = [0u8; 12];
    let _ = getrandom::getrandom(&mut b);
    URL_SAFE_NO_PAD.encode(b)
}

/// `ctx.accounts.upsert(login, name, orgs, apiBaseUrl, method)`: the stored account.
pub(super) fn upsert(
    env: &Env,
    login: &str,
    name: &Value,
    orgs: &Value,
    api_base: Option<&str>,
    method: &str,
) -> Value {
    let mut d = read_raw(env);
    let now = crate::git::service::iso_millis(std::time::SystemTime::now());
    let l = login.to_lowercase();
    let list = d["accounts"].as_array_mut().expect("normalised");
    if let Some(existing) = list.iter_mut().find(|a| lower(&a["login"]) == l) {
        let keep = method == "ssh" && existing["method"].as_str() != Some("ssh");
        let o = existing.as_object_mut().expect("account object");
        if !keep {
            o.insert("login".into(), json!(login));
            o.insert("name".into(), name.clone());
            o.insert("orgs".into(), orgs.clone());
            match api_base {
                Some(b) => o.insert("apiBaseUrl".into(), json!(b)),
                None => o.remove("apiBaseUrl"),
            };
            o.insert("method".into(), json!(method));
        }
        o.insert("lastVerifiedAt".into(), json!(now));
        let out = existing.clone();
        write_raw(env, &d);
        return out;
    }
    // Signing in again to a signed-out account keeps its id, so linked repositories find it again.
    let back = d["signedOut"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|s| lower(&s["login"]) == l)
        .and_then(|s| s["id"].as_str().map(str::to_string));
    let taken = |id: &str| {
        d["accounts"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|a| a["id"].as_str() == Some(id))
    };
    let id = back.filter(|b| !taken(b)).unwrap_or_else(new_id);
    let rest: Vec<Value> = d["signedOut"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| lower(&s["login"]) != l)
        .cloned()
        .collect();
    d["signedOut"] = json!(rest);
    let mut account = json!({
        "id": id, "login": login, "name": name, "orgs": orgs,
        "addedAt": now, "lastVerifiedAt": now, "method": method,
    });
    if let Some(b) = api_base {
        account["apiBaseUrl"] = json!(b);
    }
    d["accounts"]
        .as_array_mut()
        .expect("normalised")
        .push(account.clone());
    if d["activeAccountId"].is_null() {
        d["activeAccountId"] = json!(id);
    }
    write_raw(env, &d);
    account
}

/// `ctx.accounts.remove(id)`: kept in the signed-out list so its repositories can ask for it.
pub(super) fn remove(env: &Env, id: &str) {
    let mut d = read_raw(env);
    let gone = d["accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|a| a["id"].as_str() == Some(id))
        .cloned();
    if let Some(g) = gone {
        let gl = lower(&g["login"]);
        let mut entry =
            json!({ "id": g["id"], "login": g["login"], "name": g["name"], "orgs": g["orgs"] });
        if !g["apiBaseUrl"].is_null() {
            entry["apiBaseUrl"] = g["apiBaseUrl"].clone();
        }
        entry["at"] = json!(crate::git::service::iso_millis(std::time::SystemTime::now()));
        let mut list = vec![entry];
        list.extend(
            d["signedOut"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|s| lower(&s["login"]) != gl)
                .cloned(),
        );
        list.truncate(MAX_SIGNED_OUT);
        d["signedOut"] = json!(list);
    }
    let rest: Vec<Value> = d["accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| a["id"].as_str() != Some(id))
        .cloned()
        .collect();
    if d["activeAccountId"].as_str() == Some(id) {
        d["activeAccountId"] = rest.first().map_or(Value::Null, |a| a["id"].clone());
    }
    d["accounts"] = json!(rest);
    write_raw(env, &d);
}
