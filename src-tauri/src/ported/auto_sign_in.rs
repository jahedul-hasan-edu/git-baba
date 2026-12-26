//! "Sign in as", chosen when a repository is opened: an SSH key of this PC that really works for it,
//! else the account. A choice a person made is never changed, and a GitHub App is only ever theirs.
//!
//! Nothing here is an error for the person: no network, no key or no account leaves the sign-in as
//! it is, and the next opening looks again.

use super::auth::{parse, resolve};
use super::common::{self, as_object, Friendly, Outcome, Repo};
use super::Env;
use crate::git::errors::friendly_from_git_error;
use crate::git::remote_url::ParsedRemote;
use crate::git::runner::{run_git, RunOpts};
use crate::git::service::GitService;
use crate::ssh_key::{self, basename};
use once_cell::sync::Lazy;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long all keys together may take; after that SSH counts as not reached.
const LIMIT: Duration = Duration::from_secs(25);
/// How long a key's answer is remembered (the same repository opened again, its worktrees).
const FRESH: Duration = Duration::from_secs(10 * 60);
/// More keys than this are not tried: servers cut off someone who offers many.
const MAX_KEYS: usize = 6;

/// Whether the app may set this repository's sign-in: nobody chose one.
fn is_automatic(settings: &Value) -> bool {
    let si = &settings["signIn"];
    !si.is_object() || si["auto"] == json!(true)
}

/// A key file that works without asking for anything.
fn is_usable(path: &str) -> bool {
    ssh_key::inspect(Path::new(path)).is_some_and(|d| !d.encrypted)
}

/// Whether an action has to choose first: nothing is set, or the key the app chose is gone.
pub(super) fn needs_choice(settings: &Value) -> bool {
    let si = &settings["signIn"];
    let key = settings["sshKeyPath"].as_str().unwrap_or("");
    !si.is_object() || (is_automatic(settings) && si["others"] == json!("ssh") && !is_usable(key))
}

/// `repo:autoSignIn`: one step. `changed`: the repository has a new sign-in; `more`: call again (the
/// account is set at once, so that no action has to wait while the SSH keys are tried).
pub async fn auto_sign_in(payload: &Value, env: &Env) -> Outcome {
    let p = match as_object(payload) {
        Ok(p) => p,
        Err(f) => return Outcome::Err(f),
    };
    let repo = match common::repo(&env.user_data, p.get("repoId")) {
        Ok(r) => r,
        Err(f) => return Outcome::Err(f),
    };
    let mut done = Step::default();
    if is_automatic(&repo.settings) && Path::new(&repo.path).exists() {
        let g = GitService::new(&repo.path, false);
        if let Ok(Some((_, url))) = super::push::primary_remote(&g, None).await {
            done = step(env, &repo, &url).await;
        }
    }
    Outcome::Ok(json!({ "changed": done.changed, "more": done.more }))
}

/// The repository with a sign-in, for an action that `needs_choice`. None: there is none.
pub(super) async fn ensure(env: &Env, repo: &Repo, remote_url: &str) -> Option<Repo> {
    if is_automatic(&repo.settings) {
        step(env, repo, remote_url).await;
    }
    let now = common::repo(&env.user_data, Some(&json!(repo.id))).ok()?;
    now.settings["signIn"].is_object().then_some(now)
}

#[derive(Default)]
struct Step {
    changed: bool,
    more: bool,
}

async fn step(env: &Env, repo: &Repo, remote_url: &str) -> Step {
    // One at a time for each repository: the next one finds what this one chose.
    static LOCKS: Lazy<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> =
        Lazy::new(Default::default);
    let lock = LOCKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(repo.id.clone())
        .or_default()
        .clone();
    let _one = lock.lock().await;
    let nothing = Step::default();
    let Ok(repo) = common::repo(&env.user_data, Some(&json!(repo.id))) else {
        return nothing;
    };
    let Some(remote) = parse(remote_url).filter(|_| is_automatic(&repo.settings)) else {
        return nothing;
    };
    let is_set = repo.settings["signIn"].is_object();
    if remote.is_git_hub && !is_set {
        let changed = save(env, &repo, Some(Choice::Account));
        return Step {
            changed,
            more: changed,
        };
    }
    let choice =
        match tokio::time::timeout(LIMIT, working_key(env, &repo, &remote, remote_url)).await {
            Ok(Keys::Works(path)) => Some(Choice::Ssh(path)),
            // Not known: what is set stays.
            Ok(Keys::NotReached) | Err(_) => return nothing,
            Ok(Keys::None) if remote.is_git_hub => Some(Choice::Account),
            // The account is GitHub's: on another server without a key, the person chooses.
            Ok(Keys::None) => None,
        };
    Step {
        changed: save(env, &repo, choice),
        more: false,
    }
}

#[derive(Clone)]
enum Choice {
    Account,
    Ssh(String),
}

/// Saves the choice, unless a person chose meanwhile. True when it is a new one.
fn save(env: &Env, repo: &Repo, choice: Option<Choice>) -> bool {
    let mut changed = false;
    crate::stores::repos::update(&env.user_data, &repo.id, |r| {
        let s = r.entry("settings").or_insert_with(|| json!({}));
        if !s.is_object() || !is_automatic(s) {
            return false;
        }
        let before = (s["signIn"].clone(), s["sshKeyPath"].clone());
        let commit = match s["signIn"]["commit"].as_str() {
            Some("gpg") => "gpg",
            _ => "account",
        };
        match &choice {
            None => {
                if let Some(o) = s.as_object_mut() {
                    o.remove("signIn");
                }
            }
            Some(Choice::Account) => {
                s["signIn"] = json!({ "commit": commit, "others": "account", "auto": true });
            }
            Some(Choice::Ssh(path)) => {
                s["signIn"] = json!({ "commit": commit, "others": "ssh", "auto": true });
                s["sshKeyPath"] = json!(path);
            }
        }
        changed = before != (s["signIn"].clone(), s["sshKeyPath"].clone());
        changed
    });
    if changed {
        let what = match &choice {
            None => "None works; choose one in Security & Access".to_string(),
            Some(Choice::Account) => "Account".to_string(),
            Some(Choice::Ssh(path)) => format!("SSH key {}", basename(path)),
        };
        common::log_operation(
            env,
            None,
            repo.name.as_deref(),
            "Sign-in chosen automatically",
            "SUCCESS",
            what,
        );
    }
    changed
}

// ------------------------------------------------------------------ keys

enum Keys {
    Works(String),
    None,
    /// No network, or the server did not answer: says nothing about the keys.
    NotReached,
}

enum Answer {
    Yes,
    No,
    NotReached,
}

/// Servers the keys may be offered to unasked. Opening a repository from someone else must not
/// show this PC's public keys to whatever server its remote names.
fn is_known_server(env: &Env, host: &str) -> bool {
    const PUBLIC: &[&str] = &[
        "github.com",
        "ssh.github.com",
        "gitlab.com",
        "bitbucket.org",
        "ssh.dev.azure.com",
        "codeberg.org",
    ];
    let host = host.to_lowercase();
    PUBLIC.contains(&host.as_str())
        || super::accounts::all(env).iter().any(|a| {
            super::github_ops::host_for_api_base(a["apiBaseUrl"].as_str()).to_lowercase() == host
        })
        || super::providers::host_map(env)
            .keys()
            .any(|h| h.to_lowercase() == host)
}

/// Private keys without a passphrase, the repository's own first. One with a passphrase would ask
/// for it at every action, so it is only ever chosen by the person.
fn candidates(env: &Env, repo: &Repo) -> Vec<String> {
    let saved = repo.settings["sshKeyPath"].as_str().map(str::to_string);
    let local = ssh_key::list_local_public_keys(&super::ssh::ssh_directory(env))
        .into_iter()
        .filter_map(|k| k.private_path);
    let mut out: Vec<String> = Vec::new();
    for path in saved.into_iter().chain(local) {
        if is_usable(&path) && !out.contains(&path) {
            out.push(path);
        }
    }
    out.truncate(MAX_KEYS);
    out
}

/// The first key that signs in as the repository's account and can read the repository.
async fn working_key(env: &Env, repo: &Repo, remote: &ParsedRemote, remote_url: &str) -> Keys {
    type Seen = HashMap<String, (Instant, bool)>;
    static SEEN: Lazy<Mutex<Seen>> = Lazy::new(Default::default);
    let Some(host) = remote.host.as_deref().filter(|h| is_known_server(env, h)) else {
        return Keys::None;
    };
    let account = super::accounts::repo_account(env, repo, Some(remote_url));
    let login = account["login"].as_str();
    for path in candidates(env, repo) {
        let changed = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let id = format!("{path}|{changed:?}|{remote_url}|{login:?}");
        let seen = SEEN
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&id)
            .filter(|(at, _)| at.elapsed() < FRESH)
            .map(|(_, ok)| *ok);
        let ok = match seen {
            Some(ok) => ok,
            None => {
                let ok = match try_key(env, repo, remote_url, host, login, &path).await {
                    Answer::Yes => true,
                    Answer::No => false,
                    // The other keys would not get there either.
                    Answer::NotReached => return Keys::NotReached,
                };
                SEEN.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(id, (Instant::now(), ok));
                ok
            }
        };
        if ok {
            return Keys::Works(path);
        }
    }
    Keys::None
}

async fn try_key(
    env: &Env,
    repo: &Repo,
    remote_url: &str,
    host: &str,
    login: Option<&str>,
    path: &str,
) -> Answer {
    // Whose key it is: reading a public repository works with anybody's.
    if let Some(login) = login {
        let known_hosts = ssh_key::join(&super::ssh::ssh_directory(env), "known_hosts");
        let home = super::ssh::home_env(env);
        let hello =
            crate::signing::test_ssh_connection(path, &known_hosts, host, None, &home).await;
        match whose(&hello, login) {
            Answer::Yes => {}
            other => return other,
        }
    }
    // Exactly as an action would use it, but outside the repository: its own Git settings could
    // send the key somewhere else.
    let mut with_key = repo.clone();
    with_key.settings["sshKeyPath"] = json!(path);
    let auth = json!({ "method": "ssh", "keySource": "file", "keyHandle": "saved" });
    let signed: Result<_, Friendly> = Box::pin(resolve(
        env, &with_key, remote_url, &auth, "ssh", "fetch", false,
    ))
    .await;
    let Ok(signed) = signed else {
        return Answer::No;
    };
    let url = signed.transport_url.as_deref().unwrap_or(remote_url);
    let opts = RunOpts {
        env: signed.env.clone(),
        timeout: Some(Duration::from_secs(15)),
        ..Default::default()
    };
    match run_git(&env.user_data, &["ls-remote", "--heads", "--", url], opts).await {
        Ok(_) => Answer::Yes,
        Err(e) => match friendly_from_git_error("Fetch", &e)["code"].as_str() {
            Some("network" | "timeout") => Answer::NotReached,
            _ => Answer::No,
        },
    }
}

/// What the server's greeting says about the key: this account's, someone else's (or a deploy key,
/// which may be read-only), or no answer.
fn whose(hello: &Value, login: &str) -> Answer {
    if hello["ok"] == json!(true) {
        let same = hello["login"]
            .as_str()
            .is_some_and(|l| l.to_lowercase() == login.to_lowercase());
        return if same { Answer::Yes } else { Answer::No };
    }
    match hello["reason"].as_str() {
        Some("network") => Answer::NotReached,
        _ => Answer::No,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_nobody_chose_is_automatic() {
        for (settings, automatic) in [
            (json!({}), true),
            (json!({ "signIn": null }), true),
            (
                json!({ "signIn": { "others": "account", "auto": true } }),
                true,
            ),
            (json!({ "signIn": { "others": "ssh", "auto": true } }), true),
            (json!({ "signIn": { "others": "account" } }), false),
            (json!({ "signIn": { "others": "ssh" } }), false),
            (json!({ "signIn": { "others": "app" } }), false),
        ] {
            assert_eq!(is_automatic(&settings), automatic, "{settings}");
        }
    }

    #[test]
    fn a_key_must_be_the_accounts_own() {
        let hello = |ok: bool, login: Value, reason: &str| json!({ "ok": ok, "login": login, "reason": reason });
        let say = |a: Answer| match a {
            Answer::Yes => "yes",
            Answer::No => "no",
            Answer::NotReached => "not reached",
        };
        for (h, expected) in [
            (hello(true, json!("Octo-Dev"), "ok"), "yes"),
            (hello(true, json!("someone-else"), "ok"), "no"),
            (hello(true, json!("acme/harbor"), "ok"), "no"),
            (hello(true, Value::Null, "ok"), "no"),
            (hello(false, Value::Null, "denied"), "no"),
            (hello(false, Value::Null, "host-key"), "no"),
            (hello(false, Value::Null, "no-ssh"), "no"),
            (hello(false, Value::Null, "network"), "not reached"),
        ] {
            assert_eq!(say(whose(&h, "octo-dev")), expected, "{h}");
        }
    }
}
