//! The account a repository belongs to (src/main/accounts/repoAccount.ts, AccountStore.ts),
//! read from userData/accounts.json. Read only: the original still owns that file.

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
    let host = parsed.host.as_deref().unwrap_or("");
    let host = if host == "github.com" {
        "users.noreply.github.com".to_string()
    } else {
        format!("users.noreply.{host}")
    };
    let login = owner["login"].as_str().unwrap_or("");
    let name = owner["name"]
        .as_str()
        .filter(|n| !n.is_empty())
        .unwrap_or(login);
    Some(json!({ "login": login, "name": name, "email": format!("{login}@{host}") }))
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
