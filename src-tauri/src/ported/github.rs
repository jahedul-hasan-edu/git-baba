//! GitHub features of a repository (src/main/ipc/githubHandlers.ts) and the account sessions they
//! use (src/main/accounts/AccountSessions.ts, accountAuth.ts).
//!
//! Sessions: each account's verified token is kept in memory and restored from its saved
//! (encrypted) sign-in. An account with nothing saved adopts the sign-in this PC already has
//! (GitHub CLI, Git's credential store).
//!
//! Transport: when the account's token cannot read the repository, the user's own GitHub CLI
//! login is used (`gh api`).

use super::accounts;
use super::common::{
    as_int, as_object, as_optional_string, git_repo, Friendly, Outcome, Repo, StrOpts,
};
use super::Env;
use crate::git::remote_url::parse_remote_url;
use crate::github::client::{GitHubClient, RequestOptions};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const DEFAULT_API_BASE: &str = "https://api.github.com";
const SESSION_TTL: Duration = Duration::from_secs(12 * 60 * 60);
const TRANSPORT_TTL: Duration = Duration::from_secs(5 * 60);
const METADATA_TTL: Duration = Duration::from_secs(2 * 60);
/// `Number.MAX_SAFE_INTEGER`.
const MAX_SAFE: i64 = 9_007_199_254_740_991;

macro_rules! try_out {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(f) => return Outcome::Err(f),
        }
    };
}

/// Like `try_out!` for steps that fail with a whole outcome.
macro_rules! try_ctx {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(o) => return o,
        }
    };
}

pub(super) fn err(
    code: &'static str,
    title: &str,
    message: impl Into<String>,
    actions: Vec<&'static str>,
) -> Friendly {
    Friendly {
        code,
        title: title.into(),
        message: message.into(),
        actions,
        ..Default::default()
    }
}

/// `new URL(u).host`.
pub(super) fn host_of(u: &str) -> String {
    url::Url::parse(u)
        .ok()
        .map(|x| match (x.host_str(), x.port()) {
            (Some(h), Some(p)) => format!("{h}:{p}"),
            (Some(h), None) => h.to_string(),
            _ => String::new(),
        })
        .unwrap_or_default()
}

/// `apiBaseForHost`.
pub(super) fn api_base_for_host(host: Option<&str>) -> String {
    match host {
        None | Some("") | Some("github.com") => DEFAULT_API_BASE.to_string(),
        Some(h) => format!("https://{h}/api/v3"),
    }
}

/// `encodeURIComponent`.
pub fn encode_uri_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

// ------------------------------------------------------------------ sessions

struct Session {
    login: String,
    api_base: String,
    token: String,
    /// Classic OAuth scopes; None for fine-grained tokens (GitHub reports none).
    scopes: Option<Vec<String>>,
    expires: Instant,
}

/// `sessions.status(id).scopes`.
pub(super) fn session_scopes(account_id: &str) -> Option<Vec<String>> {
    SESSIONS
        .lock()
        .unwrap()
        .get(account_id)
        .filter(|s| s.expires > Instant::now())
        .and_then(|s| s.scopes.clone())
}

static SESSIONS: Lazy<Mutex<HashMap<String, Session>>> = Lazy::new(Default::default);

fn secret_file(env: &Env, account_id: &str) -> std::path::PathBuf {
    env.user_data
        .join("secrets-tauri")
        .join("accounts")
        .join(format!("{account_id}.bin"))
}

/// `accountSecrets.get(id)`: the saved sign-in, or None (none saved, or it cannot be read).
pub(super) fn saved_token(env: &Env, account_id: &str) -> Option<String> {
    let key = env.secrets_key.as_deref()?;
    crate::secrets::decrypt(key, &std::fs::read(secret_file(env, account_id)).ok()?)
}

/// `GitHubService.getAuthenticatedUser` + `toAppError(err, 'repositories')`.
async fn authenticated_user(
    env: &Env,
    api_base: &str,
    token: &str,
) -> Result<(String, Option<Vec<String>>), Friendly> {
    let url = format!("{api_base}/user");
    let res = crate::github::client::plain_get(&url, token, env.github_ca.as_deref()).await;
    let redact = |s: &str| crate::redact::redact_secrets(s, &[token]);
    match res {
        Err(e) => Err(Friendly {
            code: "network",
            title: "Cannot Reach GitHub".into(),
            message: "GitHub could not be reached. Check your internet connection, proxy, or the API URL.".into(),
            actions: vec!["retry"],
            extra: [("technical".to_string(), json!(redact(&format!("GET /user: {e}"))))].into_iter().collect(),
        }),
        Ok((status, headers, text)) if (200..300).contains(&status) => {
            let data: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            let scopes = headers
                .get("x-oauth-scopes")
                .and_then(|v| v.to_str().ok())
                .map(|raw| raw.split(',').map(|s| crate::js::trim(s).to_string()).filter(|s| !s.is_empty()).collect());
            Ok((data["login"].as_str().unwrap_or("").to_string(), scopes))
        }
        Ok((status, headers, text)) => {
            let mut message = reqwest::StatusCode::from_u16(status).ok().and_then(|s| s.canonical_reason()).unwrap_or("").to_string();
            if let Ok(parsed) = serde_json::from_str::<Value>(&text) {
                if let Some(m) = parsed["message"].as_str() {
                    message = m.to_string();
                }
                let extra: Vec<String> = parsed["errors"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|e| e["message"].as_str().or(e["code"].as_str()).map(str::to_string))
                    .filter(|s| !s.is_empty())
                    .collect();
                if !extra.is_empty() {
                    message = format!("{message}: {}", extra.join("; "));
                }
            }
            let exhausted = headers.get("x-ratelimit-remaining").and_then(|v| v.to_str().ok()) == Some("0");
            let technical = redact(&format!("GET /user → HTTP {status}\n{message}{}", if exhausted { "\n(rate limit exhausted)" } else { "" }));
            let message = redact(&message);
            let t = |f: Friendly| {
                let mut f = f;
                f.extra.insert("technical".into(), json!(technical));
                f
            };
            let with_reasons = |mut f: Friendly, r: &[&str]| {
                if !r.is_empty() {
                    f.extra.insert("reasons".into(), json!(r));
                }
                f
            };
            Err(t(match status {
                401 => with_reasons(err("github-auth-failed", "Authentication Failed", "GitHub rejected the token.", vec!["review-auth"]), &["Token expired or was revoked", "Token was copied incompletely"]),
                404 => with_reasons(
                    err("github-not-found", "Not Found", "GitHub could not find the repository, or the credentials cannot access it.", vec!["review-auth"]),
                    &["The repository is private and the token has no access", "The owner or repository name is misspelled"],
                ),
                403 => {
                    let rate = message.to_lowercase().contains("rate limit") || technical.to_lowercase().contains("rate limit");
                    if rate {
                        err("rate-limited", "GitHub Rate Limit Reached", "Too many requests were sent to GitHub. Wait a few minutes and try again.", vec!["retry"])
                    } else {
                        with_reasons(
                            err("github-forbidden", "Permission Denied", "The credentials are valid but lack permission for this action on the repository.", vec!["review-auth"]),
                            &[
                                "The GitHub App installation does not grant the requested permission",
                                "The App needs \"Contents: Read & write\" to push",
                                "The organization restricts this App",
                            ],
                        )
                    }
                }
                422 => err("github-validation", "GitHub Rejected the Request", message, vec![]),
                n => err("github-error", "GitHub Request Failed", format!("GitHub returned an error (HTTP {n})."), vec!["retry"]),
            }))
        }
    }
}

/// `authenticateAccount({ useRemembered: true })` and `signIn`: verifies the saved token with
/// GitHub (it must still belong to the account) and starts the session.
async fn sign_in_remembered(env: &Env, account_id: &str) -> Result<(), Friendly> {
    let Some(account) = accounts::account(env, account_id) else {
        return Err(err(
            "unknown-account",
            "Account Not Found",
            "This GitHub account is no longer in the app. Add it again.",
            vec![],
        ));
    };
    let login = account["login"].as_str().unwrap_or("").to_string();
    let Some(token) = saved_token(env, account_id).filter(|t| !t.is_empty()) else {
        return Err(err(
            "auth-input",
            "Authentication Required",
            format!("No credential is remembered for {login}. Enter a token."),
            vec!["review-auth"],
        ));
    };
    if token.chars().any(char::is_whitespace) || token.encode_utf16().count() > 512 {
        return Err(err(
            "auth-input",
            "Authentication Required",
            "Enter a valid GitHub token.",
            vec!["review-auth"],
        ));
    }
    let api_base = account["apiBaseUrl"]
        .as_str()
        .unwrap_or(DEFAULT_API_BASE)
        .to_string();
    let (verified, scopes) = authenticated_user(env, &api_base, &token).await?;
    if verified.to_lowercase() != login.to_lowercase() {
        return Err(err(
            "account-mismatch",
            "Token Belongs to Another Account",
            format!("This token belongs to \"{verified}\", but the selected account is \"{login}\". Use a token of {login}, or switch the account."),
            vec!["review-auth"],
        ));
    }
    SESSIONS.lock().unwrap().insert(
        account_id.to_string(),
        Session {
            login: verified,
            api_base,
            token,
            scopes,
            expires: Instant::now() + SESSION_TTL,
        },
    );
    Ok(())
}

/// `sessions.ensure(id)`: a live session, restored from the saved sign-in when needed.
async fn ensure(env: &Env, account_id: Option<&str>) -> Result<(), Friendly> {
    let Some(id) = account_id else { return Ok(()) };
    let saved = saved_token(env, id);
    {
        let mut s = SESSIONS.lock().unwrap();
        match s.get(id) {
            // Still the saved sign-in (the original may have signed out or in again meanwhile).
            Some(x)
                if x.expires > Instant::now()
                    && (saved.as_deref() == Some(x.token.as_str())
                        || (saved.is_none() && !env.encryption_available)) =>
            {
                return Ok(())
            }
            Some(_) => {
                s.remove(id);
            }
            None => {}
        }
    }
    if !secret_file(env, id).exists() {
        // Nothing saved yet: adopt the sign-in this PC already has, so the user is not asked again.
        adopt_machine_sign_in(env, id).await;
        return Ok(());
    }
    match sign_in_remembered(env, id).await {
        Ok(()) => Ok(()),
        Err(e) if matches!(e.code, "session-expired" | "github-auth-failed") => {
            Err(invalidate(env, id))
        }
        Err(e) => Err(e),
    }
}

/// Accounts with no sign-in found on this PC, and when that was checked.
static MACHINE_MISS: Lazy<Mutex<HashMap<String, Instant>>> = Lazy::new(Default::default);
const MACHINE_RETRY: Duration = Duration::from_secs(2 * 60);

/// `signIn({ useMachine: true })`: the GitHub CLI's or Git's own sign-in for the account, verified
/// and saved. Failures mean "not signed in".
async fn adopt_machine_sign_in(env: &Env, account_id: &str) {
    // Tests have their own home: never look for this PC's real sign-ins there.
    if env.home.is_some() {
        return;
    }
    // One at a time: a second caller finds the session the first one started.
    static BUSY: Lazy<tokio::sync::Mutex<()>> = Lazy::new(Default::default);
    let _one = BUSY.lock().await;
    let live = |m: &HashMap<String, Session>| {
        m.get(account_id)
            .is_some_and(|x| x.expires > Instant::now())
    };
    if live(&SESSIONS.lock().unwrap()) {
        return;
    }
    let missed = MACHINE_MISS.lock().unwrap().get(account_id).copied();
    if missed.is_some_and(|at| at.elapsed() < MACHINE_RETRY) {
        return;
    }
    let credential = super::github_ops::Credential::machine(account_id);
    match super::github_ops::authenticate_account(env, &credential).await {
        Ok(a) => {
            MACHINE_MISS.lock().unwrap().remove(account_id);
            start_session(account_id, &a.login, &a.api_base, &a.token, a.scopes);
        }
        Err(_) => {
            MACHINE_MISS
                .lock()
                .unwrap()
                .insert(account_id.to_string(), Instant::now());
        }
    }
}

/// `sessions.rememberDetected()`: at start, accounts found on this PC keep its sign-in.
pub async fn remember_detected(env: Env) {
    if !env.encryption_available {
        return;
    }
    for a in accounts::all(&env) {
        if let Some(id) = a["id"].as_str().filter(|id| !has_secret(&env, id)) {
            adopt_machine_sign_in(&env, id).await;
        }
    }
}

/// `sessions.token(id)`: (login, token) of the live session, restored when needed.
pub(super) async fn session_token(
    env: &Env,
    account_id: &str,
) -> Result<Option<(String, String)>, Friendly> {
    ensure(env, Some(account_id)).await?;
    let s = SESSIONS.lock().unwrap();
    Ok(s.get(account_id)
        .filter(|x| x.expires > Instant::now())
        .map(|x| (x.login.clone(), x.token.clone())))
}

/// `sessions.signIn`'s session record: the verified token, kept in memory for 12 hours.
pub(super) fn start_session(
    account_id: &str,
    login: &str,
    api_base: &str,
    token: &str,
    scopes: Option<Vec<String>>,
) {
    SESSIONS.lock().unwrap().insert(
        account_id.to_string(),
        Session {
            login: login.to_string(),
            api_base: api_base.to_string(),
            token: token.to_string(),
            scopes,
            expires: Instant::now() + SESSION_TTL,
        },
    );
}

/// `sessions.end(id)`.
pub(super) fn end_session(account_id: &str) {
    SESSIONS.lock().unwrap().remove(account_id);
}

/// `sessions.status(id)`.
pub(super) fn session_status(env: &Env, account_id: &str) -> Value {
    let s = SESSIONS.lock().unwrap();
    let x = s.get(account_id);
    let login = accounts::account(env, account_id)
        .and_then(|a| a["login"].as_str().map(str::to_string))
        .or_else(|| x.map(|x| x.login.clone()))
        .unwrap_or_default();
    let now = Instant::now();
    let active = x.is_some_and(|x| x.expires > now);
    let expires_at = x.map_or(Value::Null, |x| {
        let at = if x.expires > now {
            std::time::SystemTime::now() + (x.expires - now)
        } else {
            std::time::SystemTime::now() - (now - x.expires)
        };
        json!(crate::git::service::iso_millis(at))
    });
    json!({
        "accountId": account_id,
        "login": login,
        "active": active,
        "expiresAt": expires_at,
        "scopes": x.and_then(|x| x.scopes.clone()),
    })
}

/// `sessions.ensure(id)` for callers outside this module.
pub(super) async fn ensure_session(env: &Env, account_id: &str) -> Result<(), Friendly> {
    ensure(env, Some(account_id)).await
}

/// `accountSecrets.has(id)`.
pub(super) fn has_secret(env: &Env, account_id: &str) -> bool {
    secret_file(env, account_id).exists()
}

/// `accountSecrets.save(id, token)`: encrypted with the keychain's key; false without one.
pub(super) fn save_secret(env: &Env, account_id: &str, token: &str) -> bool {
    let Some(key) = env.secrets_key.as_deref() else {
        return false;
    };
    let Some(data) = crate::secrets::encrypt(key, token) else {
        return false;
    };
    let f = secret_file(env, account_id);
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    std::fs::write(f, data).is_ok()
}

/// `accountSecrets.forget(id)`.
pub(super) fn forget_secret(env: &Env, account_id: &str) {
    let _ = std::fs::remove_file(secret_file(env, account_id));
}

/// `sessions.invalidate`: GitHub rejected the saved sign-in: forget it and ask to sign in again.
fn invalidate(env: &Env, account_id: &str) -> Friendly {
    SESSIONS.lock().unwrap().remove(account_id);
    let _ = std::fs::remove_file(secret_file(env, account_id));
    let login = accounts::account(env, account_id)
        .and_then(|a| a["login"].as_str().map(str::to_string))
        .unwrap_or_else(|| "your account".into());
    err(
        "session-expired",
        "Sign In Again",
        format!("GitHub no longer accepts the saved sign-in for {login}. This happens when the password is changed, the token is revoked or it expires. Sign in again to continue."),
        vec!["review-auth"],
    )
}

/// `isRejectedCredential`.
pub(super) fn is_rejected(f: &Friendly) -> bool {
    matches!(f.code, "session-expired" | "github-auth-failed")
}

/// `sessions.stillValid(id)`: Some(false) when GitHub rejects the session's token.
async fn still_valid(env: &Env, account_id: &str) -> Option<bool> {
    let (base, token) = {
        let s = SESSIONS.lock().unwrap();
        let x = s.get(account_id)?;
        (x.api_base.clone(), x.token.clone())
    };
    match authenticated_user(env, &base, &token).await {
        Ok(_) => Some(true),
        Err(e) if is_rejected(&e) => Some(false),
        Err(_) => None,
    }
}

/// The wrapper around every GitHub handler: a failure GitHub gives for a rejected token, while
/// the token really is rejected, signs the account out and asks to sign in again.
pub async fn when_rejected(env: &Env, out: Outcome) -> Outcome {
    let Outcome::Err(f) = &out else { return out };
    if !is_rejected(f) {
        return out;
    }
    let Some(id) = accounts::active_account(env).and_then(|a| a["id"].as_str().map(str::to_string))
    else {
        return out;
    };
    if still_valid(env, &id).await == Some(false) {
        return Outcome::Err(invalidate(env, &id));
    }
    out
}

pub struct SessionClient {
    pub client: GitHubClient,
    pub login: String,
    /// The account record (`accounts.get`).
    pub account: Value,
}

/// `session(apiBase)`: the active account's session client.
pub(super) async fn session(env: &Env, api_base: Option<&str>) -> Result<SessionClient, Friendly> {
    let account_id =
        accounts::active_account(env).and_then(|a| a["id"].as_str().map(str::to_string));
    ensure(env, account_id.as_deref()).await?;
    let Some(id) = account_id else {
        return Err(err(
            "no-account",
            "No GitHub Account",
            "Add a GitHub account and sign in to use GitHub features.",
            vec!["review-auth"],
        ));
    };
    let (login, base, token) = {
        let s = SESSIONS.lock().unwrap();
        match s.get(&id).filter(|x| x.expires > Instant::now()) {
            Some(x) => (x.login.clone(), x.api_base.clone(), x.token.clone()),
            None => {
                let login = accounts::account(env, &id)
                    .and_then(|a| a["login"].as_str().map(str::to_string))
                    .unwrap_or_else(|| "this account".into());
                return Err(err("session-required", "Sign In Required", format!("Sign in to {login} to load GitHub data. You stay signed in until you sign out."), vec!["review-auth"]));
            }
        }
    };
    let account = accounts::account(env, &id).unwrap_or(Value::Null);
    let account_base = account["apiBaseUrl"]
        .as_str()
        .unwrap_or(DEFAULT_API_BASE)
        .to_string();
    if let Some(b) = api_base.filter(|b| *b != account_base) {
        return Err(err(
            "host-mismatch",
            "Different GitHub Server",
            format!(
                "This repository is on {}, but the signed-in account {} belongs to {}. Switch to an account on that server.",
                host_of(b),
                account["login"].as_str().unwrap_or(""),
                host_of(&account_base)
            ),
            vec![],
        ));
    }
    Ok(SessionClient {
        client: GitHubClient::new(&base, &token, env.github_ca.as_deref())?,
        login,
        account,
    })
}

/// `sessions.client(accountId)` for the notification poller: a client for that account, or None
/// when it is not signed in.
pub(super) async fn account_client(env: &Env, account_id: &str) -> Option<GitHubClient> {
    ensure(env, Some(account_id)).await.ok()?;
    let (base, token) = {
        let s = SESSIONS.lock().unwrap();
        let x = s.get(account_id).filter(|x| x.expires > Instant::now())?;
        (x.api_base.clone(), x.token.clone())
    };
    GitHubClient::new(&base, &token, env.github_ca.as_deref()).ok()
}

// ------------------------------------------------------------------ the GitHub CLI

/// `runGh`: output (stdout and stderr together) and exit code; None when gh cannot start.
pub(super) async fn run_gh(args: &[&str], cwd: &str) -> Option<(Option<i32>, String)> {
    let mut cmd = tokio::process::Command::new("gh");
    cmd.args(args)
        .current_dir(cwd)
        .env("GH_PROMPT_DISABLED", "1")
        .env("NO_COLOR", "1")
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let out = tokio::time::timeout(Duration::from_secs(20), cmd.output()).await;
    match out {
        Ok(Ok(o)) => {
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            );
            Some((o.status.code(), crate::redact::redact_secrets(&text, &[])))
        }
        Ok(Err(_)) => None,
        Err(_) => Some((None, String::new())),
    }
}

/// `cliStatus`: installed, signed in to `host`, as whom, and which version (never reads its token).
pub(super) async fn cli_status(cwd: &str, host: &str) -> Value {
    let v = match run_gh(&["--version"], cwd).await {
        Some((Some(0), out)) => out,
        _ => {
            return json!({ "installed": false, "loggedIn": false, "login": null, "version": null })
        }
    };
    static VERSION: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"gh version ([A-Za-z0-9_.-]+)").unwrap());
    static ACCOUNT: Lazy<Regex> = Lazy::new(|| Regex::new(r"account (\S+)").unwrap());
    static AS: Lazy<Regex> = Lazy::new(|| Regex::new(r"as (\S+)").unwrap());
    let version = VERSION.captures(&v).map(|c| c[1].to_string());
    let s = run_gh(&["auth", "status", "--hostname", host], cwd).await;
    let login = s.as_ref().and_then(|(_, out)| {
        ACCOUNT
            .captures(out)
            .or_else(|| AS.captures(out))
            .map(|c| c[1].replace(['(', ')'], ""))
    });
    json!({ "installed": true, "loggedIn": matches!(s, Some((Some(0), _))), "login": login, "version": version })
}

// ------------------------------------------------------------------ repository context

pub struct RepoCtx {
    pub p: Map<String, Value>,
    pub repo: Repo,
    pub owner: String,
    pub name: String,
    pub client: GitHubClient,
    pub login: String,
    pub api_base: String,
    pub via: &'static str,
    /// The signed-in account whose token `client` uses.
    pub account: Value,
}

/// The GitHub CLI's name for the server of an API base (`--hostname`, `--repo host/o/n`).
pub(super) fn cli_host(api_base: &str) -> String {
    let api_host = host_of(api_base);
    if api_host == "api.github.com" {
        "github.com".to_string()
    } else {
        api_host
    }
}

/// repo id|login → (the GitHub CLI's login when it is used, else None; when decided).
type TransportCache = HashMap<String, (Option<String>, Instant)>;
static TRANSPORTS: Lazy<Mutex<TransportCache>> = Lazy::new(Default::default);

/// `repoCtx`: owner/name of the repository's GitHub remote and the client to use for it.
pub(super) async fn repo_ctx(env: &Env, payload: &Value) -> Result<RepoCtx, Outcome> {
    let p = as_object(payload).map_err(Outcome::Err)?.clone();
    let (repo, git) = git_repo(&env.user_data, p.get("repoId")).map_err(Outcome::Err)?;
    let remotes = git.remotes().await.map_err(Outcome::Git)?;
    let remote = remotes
        .iter()
        .find(|r| r.name == "origin")
        .or(remotes.first());
    let parsed = remote.and_then(|r| parse_remote_url(&r.fetch_url, &["github.com"]));
    let (owner, name) = match &parsed {
        Some(x) if x.is_git_hub => match (
            x.owner.clone().filter(|s| !s.is_empty()),
            x.repo.clone().filter(|s| !s.is_empty()),
        ) {
            (Some(o), Some(n)) => (o, n),
            _ => return Err(not_github(&repo)),
        },
        _ => return Err(not_github(&repo)),
    };
    accounts::assert_repo_account_active(env, &repo, parsed.as_ref(), "use its GitHub features")
        .map_err(Outcome::Err)?;
    let api_base = repo.settings["apiBaseUrl"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| api_base_for_host(parsed.as_ref().and_then(|x| x.host.as_deref())));
    let (client, login, via, account) = transport(env, &repo, &owner, &name, &api_base).await?;
    Ok(RepoCtx {
        p,
        repo,
        owner,
        name,
        client,
        login,
        api_base,
        via,
        account,
    })
}

fn not_github(repo: &Repo) -> Outcome {
    Outcome::Err(err(
        "not-github",
        "Not a GitHub Repository",
        format!("{} has no GitHub remote. Pull requests, security and actions need a GitHub repository.", repo.name.as_deref().unwrap_or("undefined")),
        vec![],
    ))
}

/// `transport`: the account's token when it can read the repository's pull requests, else the
/// user's own GitHub CLI login, decided once per few minutes.
async fn transport(
    env: &Env,
    repo: &Repo,
    owner: &str,
    name: &str,
    api_base: &str,
) -> Result<(GitHubClient, String, &'static str, Value), Outcome> {
    let s = session(env, Some(api_base)).await;
    let api_host = host_of(api_base);
    let host = if api_host == "api.github.com" {
        "github.com".to_string()
    } else {
        api_host
    };
    let key = format!(
        "{}|{}",
        repo.id,
        s.as_ref().map(|x| x.login.as_str()).unwrap_or("-")
    );
    let known = TRANSPORTS.lock().unwrap().get(&key).cloned();
    let via_cli = |login: String| {
        GitHubClient::via_cli(api_base, &repo.path, env.github_ca.as_deref())
            .map(|c| (c, login, "gh", Value::Null))
            .map_err(Outcome::Err)
    };
    if let Some((cli, at)) = known {
        if at.elapsed() < TRANSPORT_TTL {
            if let Some(login) = cli {
                return via_cli(login);
            }
            if let Ok(s) = s {
                return Ok((s.client, s.login, "token", s.account));
            }
        }
    }
    if let Ok(sc) = &s {
        let q = "query($o: String!, $n: String!) { repository(owner: $o, name: $n) { pullRequests(first: 1) { totalCount } } }";
        let can_read = match sc
            .client
            .graphql(q, json!({ "o": owner, "n": name }), Some("check access"))
            .await
        {
            Ok(d) => {
                let pr = &d["repository"]["pullRequests"];
                !pr.is_null()
            }
            Err(_) => false,
        };
        if can_read {
            TRANSPORTS
                .lock()
                .unwrap()
                .insert(key, (None, Instant::now()));
            let sc = s.map_err(Outcome::Err)?;
            return Ok((sc.client, sc.login, "token", sc.account));
        }
    }
    let cli = cli_status(&repo.path, &host).await;
    if cli["loggedIn"] == json!(true) {
        let login = cli["login"].as_str().unwrap_or("GitHub CLI").to_string();
        TRANSPORTS
            .lock()
            .unwrap()
            .insert(key, (Some(login.clone()), Instant::now()));
        return via_cli(login);
    }
    match s {
        Ok(sc) => Ok((sc.client, sc.login, "token", sc.account)),
        Err(e) => Err(Outcome::Err(e)),
    }
}

/// `asNum`: GitHub ids and numbers (any safe integer from 1).
pub(super) fn as_num(v: Option<&Value>, name: &str) -> Result<i64, Friendly> {
    as_int(v, name, 1, MAX_SAFE)
}

/// `permissionsFrom`.
pub(super) fn permissions_from(level: Option<&str>) -> Value {
    let l = level.unwrap_or("NONE").to_uppercase();
    let rank = match l.as_str() {
        "READ" => 1,
        "TRIAGE" => 2,
        "WRITE" => 3,
        "MAINTAIN" => 4,
        "ADMIN" => 5,
        _ => 0,
    };
    json!({ "level": l, "canTriage": rank >= 2, "canWrite": rank >= 3, "canAdmin": rank >= 5 })
}

pub(super) fn repo_path(owner: &str, name: &str) -> String {
    format!(
        "/repos/{}/{}",
        encode_uri_component(owner),
        encode_uri_component(name)
    )
}

// ------------------------------------------------------------------ handlers

pub async fn context(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let q = "query($o: String!, $n: String!) { repository(owner: $o, name: $n) { defaultBranchRef { name } isPrivate owner { __typename } viewerPermission mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed } }";
    let d = try_out!(
        c.client
            .graphql(
                q,
                json!({ "o": c.owner, "n": c.name }),
                Some("open the repository on GitHub")
            )
            .await
    );
    let r = &d["repository"];
    if r.is_null() {
        return Outcome::Err(err(
            "not-found",
            "Repository Not Found",
            format!("{}/{} was not found on GitHub, or {} cannot see it. It may have been renamed or deleted.", c.owner, c.name, c.login),
            vec![],
        ));
    }
    let assoc = match c.repo.settings["accountId"]
        .as_str()
        .filter(|s| !s.is_empty())
    {
        Some(id) => accounts::account(env, id),
        None => accounts::match_owner(env, &c.owner),
    };
    let mismatch = match &assoc {
        Some(a)
            if c.via == "token"
                && a["login"].as_str().unwrap_or("").to_lowercase() != c.login.to_lowercase() =>
        {
            a["login"].clone()
        }
        _ => Value::Null,
    };
    Outcome::Ok(json!({
        "owner": c.owner, "name": c.name, "account": c.login,
        "defaultBranch": r["defaultBranchRef"]["name"].as_str().unwrap_or("main"),
        "isPrivate": r["isPrivate"],
        "ownerType": if r["owner"]["__typename"] == "User" { "User" } else { "Organization" },
        "permissions": permissions_from(r["viewerPermission"].as_str()),
        "mergeMethods": { "merge": r["mergeCommitAllowed"], "squash": r["squashMergeAllowed"], "rebase": r["rebaseMergeAllowed"] },
        "accountMismatch": mismatch, "via": c.via,
    }))
}

pub(super) const CHECK_CONTEXTS: &str = r#"
  contexts(first: 100) { nodes { __typename
    ... on CheckRun { id databaseId name status conclusion startedAt completedAt detailsUrl isRequired(pullRequestNumber: $number) checkSuite { workflowRun { databaseId workflow { name } } } }
    ... on StatusContext { id context state targetUrl createdAt description isRequired(pullRequestNumber: $number) }
  } }"#;

/// `value ?? null`.
pub(super) fn or_null(v: &Value) -> Value {
    v.clone()
}

/// `!!v`.
pub(crate) fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// `mapCheck`.
pub fn map_check(n: &Value) -> Value {
    if n["__typename"] == "StatusContext" {
        let s = js_string_or_undefined(&n["state"]);
        let status = match s.as_str() {
            "SUCCESS" => "passed",
            "FAILURE" | "ERROR" => "failed",
            _ => "pending",
        };
        return json!({
            "id": n["id"], "kind": "status", "name": n["context"], "workflow": or_null(&n["description"]),
            "status": status, "rawStatus": s, "conclusion": s, "startedAt": or_null(&n["createdAt"]),
            "completedAt": null, "detailsUrl": or_null(&n["targetUrl"]), "jobId": null, "runId": null,
            "isRequired": truthy(&n["isRequired"]),
        });
    }
    let status = js_string_or_undefined(&n["status"]);
    let conclusion = if truthy(&n["conclusion"]) {
        Some(js_string(&n["conclusion"]))
    } else {
        None
    };
    let mapped = if status != "COMPLETED" {
        if status == "IN_PROGRESS" {
            "running"
        } else {
            "pending"
        }
    } else {
        match conclusion.as_deref() {
            Some("SUCCESS") => "passed",
            Some("CANCELLED") => "cancelled",
            Some("SKIPPED") | Some("STALE") => "skipped",
            Some("NEUTRAL") => "neutral",
            _ => "failed",
        }
    };
    let run = &n["checkSuite"]["workflowRun"];
    json!({
        "id": n["id"], "kind": "check-run", "name": n["name"], "workflow": or_null(&run["workflow"]["name"]),
        "status": mapped, "rawStatus": status, "conclusion": conclusion, "startedAt": or_null(&n["startedAt"]),
        "completedAt": or_null(&n["completedAt"]), "detailsUrl": or_null(&n["detailsUrl"]),
        "jobId": if truthy(run) { or_null(&n["databaseId"]) } else { Value::Null },
        "runId": or_null(&run["databaseId"]), "isRequired": truthy(&n["isRequired"]),
    })
}

/// `String(v)`.
pub(crate) fn js_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "null".into(),
        other => other.to_string(),
    }
}

pub async fn pr_checks(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let number = try_out!(as_num(c.p.get("number"), "number"));
    let q = format!(
        "query($owner: String!, $name: String!, $number: Int!) {{ repository(owner: $owner, name: $name) {{ pullRequest(number: $number) {{
      checks: commits(last: 1) {{ nodes {{ commit {{ statusCheckRollup {{ state {CHECK_CONTEXTS} }} }} }} }} }} }} }}"
    );
    let d = try_out!(
        c.client
            .graphql(
                &q,
                json!({ "owner": c.owner, "name": c.name, "number": number }),
                Some("load checks")
            )
            .await
    );
    let nodes = d["repository"]["pullRequest"]["checks"]["nodes"][0]["commit"]["statusCheckRollup"]
        ["contexts"]["nodes"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    Outcome::Ok(json!(nodes.iter().map(map_check).collect::<Vec<_>>()))
}

pub async fn pr_commits(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let number = try_out!(as_num(c.p.get("number"), "number"));
    let after = try_out!(as_optional_string(
        c.p.get("after"),
        "cursor",
        StrOpts {
            max: 200,
            ..Default::default()
        }
    ));
    let q = |with_files: bool| {
        format!(
            "query($owner: String!, $name: String!, $number: Int!, $after: String) {{ repository(owner: $owner, name: $name) {{ pullRequest(number: $number) {{
        commits(first: 100, after: $after) {{ totalCount pageInfo {{ endCursor hasNextPage }} nodes {{ commit {{
          oid abbreviatedOid messageHeadline message committedDate authoredDate additions deletions {} statusCheckRollup {{ state }}
          author {{ name user {{ login }} }} }} }} }} }} }} }}",
            if with_files { "changedFilesIfAvailable" } else { "" }
        )
    };
    let vars = json!({ "owner": c.owner, "name": c.name, "number": number, "after": after });
    let d = match c
        .client
        .graphql(&q(true), vars.clone(), Some("load commits"))
        .await
    {
        Ok(d) => d,
        Err(e) if e.code == "validation" => try_out!(
            c.client
                .graphql(&q(false), vars, Some("load commits"))
                .await
        ),
        Err(e) => return Outcome::Err(e),
    };
    let commits = &d["repository"]["pullRequest"]["commits"];
    if commits.is_null() {
        return Outcome::Err(err(
            "not-found",
            "Pull Request Not Found",
            format!("#{number} could not be loaded."),
            vec![],
        ));
    }
    let list: Vec<Value> = commits["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|n| {
            let m = &n["commit"];
            let date = if m["authoredDate"].is_null() { &m["committedDate"] } else { &m["authoredDate"] };
            json!({
                "oid": m["oid"], "shortOid": m["abbreviatedOid"], "headline": m["messageHeadline"], "message": m["message"],
                "author": m["author"]["name"].as_str().unwrap_or(""), "authorLogin": or_null(&m["author"]["user"]["login"]),
                "date": date, "additions": m["additions"], "deletions": m["deletions"],
                "changedFiles": or_null(&m["changedFilesIfAvailable"]), "checkState": or_null(&m["statusCheckRollup"]["state"]),
            })
        })
        .collect();
    Outcome::Ok(json!({
        "total": commits["totalCount"], "endCursor": commits["pageInfo"]["endCursor"],
        "hasNextPage": commits["pageInfo"]["hasNextPage"], "commits": list,
    }))
}

/// `patchToFileDiff`.
fn patch_to_file_diff(
    path: &str,
    previous: Option<&str>,
    status: &str,
    patch: Option<&str>,
) -> Value {
    let Some(patch) = patch.filter(|p| !p.is_empty()) else {
        return Value::Null;
    };
    let a = previous.unwrap_or(path);
    let mut header = vec![format!("diff --git a/{a} b/{path}")];
    if status == "added" {
        header.extend([
            "new file mode 100644".to_string(),
            "--- /dev/null".to_string(),
            format!("+++ b/{path}"),
        ]);
    } else if status == "removed" {
        header.extend([
            "deleted file mode 100644".to_string(),
            format!("--- a/{a}"),
            "+++ /dev/null".to_string(),
        ]);
    } else {
        if let Some(prev) = previous.filter(|p| *p != path) {
            header.extend([format!("rename from {prev}"), format!("rename to {path}")]);
        }
        header.extend([format!("--- a/{a}"), format!("+++ b/{path}")]);
    }
    let text = format!("{}\n{patch}\n", header.join("\n"));
    crate::git::parsers::parse_unified_diff(&text, Some(4000.0))
        .into_iter()
        .next()
        .map(|d| json!(d))
        .unwrap_or(Value::Null)
}

pub async fn pr_files(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let number = try_out!(as_num(c.p.get("number"), "number"));
    let base = repo_path(&c.owner, &c.name);
    let pr = try_out!(
        c.client
            .get(
                &format!("{base}/pulls/{number}"),
                RequestOptions {
                    action: Some("load the pull request"),
                    ..Default::default()
                }
            )
            .await
    );
    let (files, more) = try_out!(
        c.client
            .paginate(
                &format!("{base}/pulls/{number}/files"),
                vec![],
                3000,
                Some("load changed files")
            )
            .await
    );
    let list: Vec<Value> = files
        .iter()
        .map(|f| {
            let patch = f["patch"].as_str().filter(|p| !p.is_empty());
            let changes = f["changes"].as_f64().unwrap_or(0.0);
            let status = js_string(&f["status"]);
            let binary = patch.is_none() && changes == 0.0 && status != "renamed";
            let path = f["filename"].as_str().unwrap_or("");
            let prev = f["previous_filename"].as_str();
            json!({
                "path": f["filename"], "previousPath": or_null(&f["previous_filename"]), "status": f["status"],
                "additions": f["additions"], "deletions": f["deletions"], "binary": binary,
                "tooLarge": patch.is_none() && !binary && changes > 0.0,
                "diff": patch_to_file_diff(path, prev, &status, patch),
            })
        })
        .collect();
    Outcome::Ok(json!({ "headOid": pr["head"]["sha"], "truncated": more, "files": list }))
}

static METADATA: Lazy<Mutex<HashMap<String, (Instant, Value)>>> = Lazy::new(Default::default);

/// `invalidate(r, login)`: the next metadata read asks GitHub again (a label was created).
pub(super) fn invalidate_metadata(login: &str, owner: &str, name: &str) {
    METADATA
        .lock()
        .unwrap()
        .remove(&format!("{login}:{owner}/{name}").to_lowercase());
}

/// `branchesByRecentCommit`: branch names, most recently committed first (up to 500).
async fn branches_by_recent_commit(
    client: &GitHubClient,
    owner: &str,
    name: &str,
) -> Result<Vec<String>, Friendly> {
    let mut found: Vec<(String, f64)> = Vec::new();
    let mut after = Value::Null;
    let mut more = true;
    let mut page = 0;
    while page < 5 && more {
        let q = r#"query($o: String!, $n: String!, $after: String) { repository(owner: $o, name: $n) { refs(refPrefix: "refs/heads/", first: 100, after: $after) { nodes { name target { ... on Commit { committedDate } } } pageInfo { hasNextPage endCursor } } } }"#;
        let d = client
            .graphql(
                q,
                json!({ "o": owner, "n": name, "after": after }),
                Some("list branches"),
            )
            .await?;
        let refs = &d["repository"]["refs"];
        if refs.is_null() {
            break;
        }
        for n in refs["nodes"].as_array().into_iter().flatten() {
            let at = n["target"]["committedDate"]
                .as_str()
                .and_then(crate::git::history::parse_iso_ms)
                .unwrap_or(0.0);
            found.push((js_string(&n["name"]), at));
        }
        more = refs["pageInfo"]["hasNextPage"] == true;
        after = refs["pageInfo"]["endCursor"].clone();
        page += 1;
    }
    found.sort_by(|x, y| {
        y.1.partial_cmp(&x.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| crate::js::locale_compare(&x.0, &y.0))
    });
    Ok(found.into_iter().map(|(n, _)| n).collect())
}

pub async fn pr_metadata(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let key = format!("{}:{}/{}", c.login, c.owner, c.name).to_lowercase();
    let cached = METADATA.lock().unwrap().get(&key).cloned();
    if let Some((at, data)) = cached {
        // `asOptionalBoolean(p.refresh)`: checked only when there is a cached answer, as the original.
        let refresh = match c.p.get("refresh") {
            None => false,
            Some(Value::Bool(b)) => *b,
            Some(_) => return Outcome::Err(Friendly::invalid("refresh must be true or false")),
        };
        if !refresh && at.elapsed() < METADATA_TTL {
            return Outcome::Ok(data);
        }
    }
    let base = repo_path(&c.owner, &c.name);
    let safe = |r: Result<(Vec<Value>, bool), Friendly>| r.map(|x| x.0).unwrap_or_default();
    let labels = safe(
        c.client
            .paginate(&format!("{base}/labels"), vec![], 300, None)
            .await,
    );
    let milestones = safe(
        c.client
            .paginate(
                &format!("{base}/milestones"),
                vec![("state", "open".into())],
                100,
                None,
            )
            .await,
    );
    let users = safe(
        c.client
            .paginate(&format!("{base}/assignees"), vec![], 300, None)
            .await,
    );
    let branches = match branches_by_recent_commit(&c.client, &c.owner, &c.name).await {
        Ok(b) => b,
        Err(_) => safe(
            c.client
                .paginate(&format!("{base}/branches"), vec![], 500, None)
                .await,
        )
        .iter()
        .map(|b| js_string(&b["name"]))
        .collect(),
    };
    let data = json!({
        "labels": labels.iter().map(|l| json!({ "name": l["name"], "color": l["color"], "description": l["description"] })).collect::<Vec<_>>(),
        "milestones": milestones.iter().map(|m| json!({ "number": m["number"], "title": m["title"], "state": m["state"], "dueOn": m["due_on"] })).collect::<Vec<_>>(),
        "assignableUsers": users.iter().map(|u| json!({ "login": u["login"], "avatarUrl": u["avatar_url"] })).collect::<Vec<_>>(),
        "branches": branches,
    });
    METADATA
        .lock()
        .unwrap()
        .insert(key, (Instant::now(), data.clone()));
    Outcome::Ok(data)
}

pub async fn repo_tags(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let base = repo_path(&c.owner, &c.name);
    let (items, _) = try_out!(
        c.client
            .paginate(&format!("{base}/tags"), vec![], 300, Some("load tags"))
            .await
    );
    let tags: Vec<Value> = items
        .iter()
        .map(|t| {
            let sha = if t["commit"]["sha"].is_null() {
                String::new()
            } else {
                js_string(&t["commit"]["sha"])
            };
            (js_string_or_undefined(&t["name"]), sha)
        })
        .filter(|(_, sha)| !sha.is_empty())
        .map(|(name, sha)| json!({ "name": name, "sha": sha }))
        .collect();
    Outcome::Ok(json!(tags))
}

/// `String(v)` where a missing field is `undefined`.
pub(super) fn js_string_or_undefined(v: &Value) -> String {
    if v.is_null() {
        "undefined".into()
    } else {
        js_string(v)
    }
}

pub async fn remote_ahead(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (_, git) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let st = match git.status().await {
        Ok(s) => s.status,
        Err(e) => return Outcome::Git(e),
    };
    let Some(upstream) = st.upstream.clone().filter(|u| u.contains('/')) else {
        return Outcome::Ok(json!({ "upstream": null, "incoming": null }));
    };
    let c = try_ctx!(repo_ctx(env, payload).await);
    let branch = &upstream[upstream.find('/').unwrap() + 1..];
    let tracked = git.rev_parse(&upstream).await.unwrap_or_default();
    let base = repo_path(&c.owner, &c.name);
    let head = try_out!(
        c.client
            .rest(
                "GET",
                &format!("{base}/branches/{}", encode_uri_component(branch)),
                RequestOptions {
                    allow_status: vec![404],
                    ..Default::default()
                }
            )
            .await
    );
    let remote_sha = if head.status == 200 {
        head.data["commit"]["sha"].as_str().map(str::to_string)
    } else {
        None
    };
    let Some(remote_sha) = remote_sha.filter(|s| !s.is_empty()) else {
        return Outcome::Ok(json!({ "upstream": upstream, "incoming": null }));
    };
    if remote_sha == tracked {
        return Outcome::Ok(json!({ "upstream": upstream, "incoming": 0 }));
    }
    if tracked.is_empty() {
        return Outcome::Ok(json!({ "upstream": upstream, "incoming": null }));
    }
    let cmp = try_out!(
        c.client
            .rest(
                "GET",
                &format!("{base}/compare/{tracked}...{remote_sha}"),
                RequestOptions {
                    allow_status: vec![404],
                    ..Default::default()
                }
            )
            .await
    );
    let incoming = if cmp.status == 200 && cmp.data["ahead_by"].is_number() {
        cmp.data["ahead_by"].clone()
    } else {
        Value::Null
    };
    Outcome::Ok(json!({ "upstream": upstream, "incoming": incoming }))
}

/// `repoHost`: the repository and the GitHub CLI's name for its server.
pub(super) async fn repo_host(env: &Env, payload: &Value) -> Result<(Repo, String), Outcome> {
    let p = as_object(payload).map_err(Outcome::Err)?;
    let (repo, git) = git_repo(&env.user_data, p.get("repoId")).map_err(Outcome::Err)?;
    let remotes = git.remotes().await.map_err(Outcome::Git)?;
    let remote = remotes
        .iter()
        .find(|r| r.name == "origin")
        .or(remotes.first());
    let parsed = remote.and_then(|r| parse_remote_url(&r.fetch_url, &["github.com"]));
    let api_base = match repo.settings["apiBaseUrl"].as_str() {
        Some(a) => a.to_string(),
        None => match &parsed {
            Some(x) if x.is_git_hub => api_base_for_host(x.host.as_deref()),
            _ => DEFAULT_API_BASE.to_string(),
        },
    };
    Ok((repo, cli_host(&api_base)))
}

/// `session:signOut`'s cache sweep: every cached metadata read made as `login`.
pub(super) fn clear_metadata_for(login: &str) {
    let prefix = format!("{}:", login.to_lowercase());
    METADATA
        .lock()
        .unwrap()
        .retain(|k, _| !k.starts_with(&prefix));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_like_js() {
        assert_eq!(encode_uri_component("feature/x y"), "feature%2Fx%20y");
        assert_eq!(encode_uri_component("a-b_c.d!~*'()"), "a-b_c.d!~*'()");
        assert_eq!(encode_uri_component("é"), "%C3%A9");
    }

    #[test]
    fn hosts() {
        assert_eq!(host_of("https://127.0.0.1:47321/api/v3"), "127.0.0.1:47321");
        assert_eq!(host_of("https://api.github.com"), "api.github.com");
        assert_eq!(api_base_for_host(Some("github.com")), DEFAULT_API_BASE);
        assert_eq!(
            api_base_for_host(Some("ghe.example")),
            "https://ghe.example/api/v3"
        );
    }

    #[test]
    fn maps_checks() {
        let c = map_check(
            &json!({ "__typename": "CheckRun", "id": "x", "name": "b", "status": "COMPLETED", "conclusion": "STALE", "checkSuite": { "workflowRun": null } }),
        );
        assert_eq!(c["status"], "skipped");
        assert_eq!(c["jobId"], Value::Null);
        let s = map_check(
            &json!({ "__typename": "StatusContext", "id": "y", "context": "ci", "state": "ERROR" }),
        );
        assert_eq!(s["status"], "failed");
        assert_eq!(s["isRequired"], false);
    }
}
