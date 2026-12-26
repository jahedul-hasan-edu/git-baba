//! Signing in accounts through the GitHub CLI or an SSH key (src/main/ipc/accountHandlers.ts,
//! src/main/github/ghCli.ts browser login, src/main/accounts/sshIdentity.ts), and the repository
//! view's own CLI browser sign-in (githubHandlers.ts `gh:browserLogin*`).

use super::account_ops::state;
use super::accounts;
use super::common::{
    as_id, as_line, as_object, as_string, log_operation, Friendly, Outcome, StrOpts,
};
use super::github::{err, DEFAULT_API_BASE};
use super::Env;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{watch, Notify};

macro_rules! tri {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(f) => return Outcome::Err(f),
        }
    };
}

static LOGIN_ID: Lazy<Regex> = Lazy::new(|| Regex::new(r"^login-[a-z0-9-]+$").unwrap());

fn home(env: &Env) -> std::path::PathBuf {
    env.home
        .clone()
        .or_else(|| std::env::var_os("USERPROFILE").map(std::path::PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(std::path::PathBuf::from))
        .unwrap_or_else(|| ".".into())
}

fn host_for(api_base: Option<&str>) -> String {
    super::github_ops::host_for_api_base(api_base)
}

/// `apiBaseOf(p)`.
fn api_base_of(p: &serde_json::Map<String, Value>) -> Result<Option<String>, Friendly> {
    if !super::common::truthy(p.get("apiBaseUrl")) {
        return Ok(None);
    }
    let raw = as_line(
        p.get("apiBaseUrl"),
        "API URL",
        StrOpts {
            max: 300,
            ..Default::default()
        },
    )?;
    super::repos::validate_api_base_url(&raw).map(Some)
}

fn login_id(v: Option<&Value>) -> Result<String, Friendly> {
    as_string(
        v,
        "loginId",
        StrOpts {
            max: 80,
            pattern: Some(&LOGIN_ID),
            ..Default::default()
        },
    )
}

// ------------------------------------------------------------------ gh auth status

/// `parseGhAuthStatus`.
fn parse_gh_auth_status(out: &str) -> (Vec<String>, Option<String>) {
    static LOGGED: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"Logged in to \S+ (?:account|as) ([A-Za-z0-9-]+)").unwrap());
    static ACTIVE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)Active account: true").unwrap());
    let text = out.replace('\r', "");
    let lines: Vec<&str> = text.split('\n').collect();
    let mut logins: Vec<String> = Vec::new();
    let mut active = None;
    for (i, l) in lines.iter().enumerate() {
        let Some(m) = LOGGED.captures(l) else {
            continue;
        };
        let login = m[1].to_string();
        if !logins.contains(&login) {
            logins.push(login.clone());
        }
        let next = lines[i + 1..(i + 4).min(lines.len())].join("\n");
        if ACTIVE.is_match(&next) {
            active = Some(login);
        }
    }
    if active.is_none() && logins.len() == 1 {
        active = Some(logins[0].clone());
    }
    (logins, active)
}

pub async fn cli_status(payload: &Value, env: &Env) -> Outcome {
    let empty = serde_json::Map::new();
    let p = match payload {
        Value::Null => &empty,
        v => tri!(as_object(v)),
    };
    let host = host_for(tri!(api_base_of(p)).as_deref());
    let cwd = home(env).display().to_string();
    let v = match super::github::run_gh(&["--version"], &cwd).await {
        Some((Some(0), out)) => out,
        _ => {
            return Outcome::Ok(
                json!({ "host": host, "installed": false, "version": null, "logins": [], "active": null }),
            )
        }
    };
    let version = Regex::new(r"gh version ([A-Za-z0-9_.-]+)")
        .unwrap()
        .captures(&v)
        .map(|c| c[1].to_string());
    let (logins, active) =
        match super::github::run_gh(&["auth", "status", "--hostname", &host], &cwd).await {
            Some((_, out)) => parse_gh_auth_status(&out),
            None => (Vec::new(), None),
        };
    Outcome::Ok(
        json!({ "host": host, "installed": true, "version": version, "logins": logins, "active": active }),
    )
}

// ------------------------------------------------------------------ browser sign-in (gh auth login --web)

struct LoginRun {
    kill: Arc<Notify>,
    done: watch::Receiver<Option<(bool, String)>>,
}

static LOGINS: Lazy<Mutex<HashMap<String, LoginRun>>> = Lazy::new(Default::default);

fn base36(mut n: u128) -> String {
    const D: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if n == 0 {
        return "0".into();
    }
    let mut s = Vec::new();
    while n > 0 {
        s.push(D[(n % 36) as usize]);
        n /= 36;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

fn last_line(text: &str) -> String {
    let t = crate::js::trim(text);
    let l = t.split('\n').rfind(|l| !l.is_empty()).unwrap_or("");
    crate::redact::redact_secrets(l, &[])
}

/// `startBrowserLogin`: starts GitHub's device flow; resolves with the one-time code to show.
async fn start_browser_login(cwd: &std::path::Path, host: &str) -> Result<Value, Friendly> {
    let not_started = |m: String| err("gh-failed", "Sign-In Did Not Start", m, vec![]);
    let mut cmd = tokio::process::Command::new("gh");
    cmd.args([
        "auth",
        "login",
        "--hostname",
        host,
        "--web",
        "--git-protocol",
        "https",
        "--skip-ssh-key",
        // Without it GitHub refuses every push that changes a workflow file.
        "--scopes",
        "workflow",
    ])
    .current_dir(cwd)
    .env("NO_COLOR", "1")
    .env("GH_PROMPT_DISABLED", "")
    .env("BROWSER", "none")
    .stdin(std::process::Stdio::piped())
    .stdout(std::process::Stdio::piped())
    .stderr(std::process::Stdio::piped())
    .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let m = if e.kind() == std::io::ErrorKind::NotFound {
                "The GitHub CLI is not installed.".to_string()
            } else {
                e.to_string()
            };
            return Err(not_started(m));
        }
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let mut rnd = [0u8; 6];
    let _ = getrandom::getrandom(&mut rnd);
    let tail: String = rnd.iter().map(|b| base36(u128::from(*b % 36))).collect();
    let id = format!("login-{}-{tail}", base36(now));

    let text = Arc::new(Mutex::new(String::new()));
    let (text_tx, mut text_rx) = watch::channel(());
    let (done_tx, done_rx) = watch::channel::<Option<(bool, String)>>(None);
    let kill = Arc::new(Notify::new());
    let mut stdin = child.stdin.take();
    let pump = |r: Option<Box<dyn tokio::io::AsyncRead + Unpin + Send>>| {
        let text = text.clone();
        let tx = text_tx.clone();
        async move {
            let Some(mut r) = r else { return };
            let mut buf = [0u8; 4096];
            while let Ok(n) = r.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                text.lock()
                    .unwrap()
                    .push_str(&String::from_utf8_lossy(&buf[..n]));
                let _ = tx.send(());
            }
        }
    };
    let out = pump(
        child
            .stdout
            .take()
            .map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
    );
    let errs = pump(
        child
            .stderr
            .take()
            .map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
    );
    {
        let kill = kill.clone();
        let text = text.clone();
        let id = id.clone();
        tokio::spawn(async move {
            let reading = async {
                tokio::join!(out, errs);
            };
            let status = tokio::select! {
                (_, s) = async { tokio::join!(reading, child.wait()) } => s.ok().and_then(|s| s.code()),
                _ = kill.notified() => { let _ = child.kill().await; None }
                _ = tokio::time::sleep(Duration::from_secs(15 * 60)) => { let _ = child.kill().await; None }
            };
            LOGINS.lock().unwrap().remove(&id);
            let msg = last_line(&text.lock().unwrap());
            let _ = done_tx.send(Some((status == Some(0), msg)));
        });
    }
    LOGINS.lock().unwrap().insert(
        id.clone(),
        LoginRun {
            kill,
            done: done_rx.clone(),
        },
    );

    static CODE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\b([A-Z0-9]{4}-[A-Z0-9]{4})\b").unwrap());
    static URL: Lazy<Regex> = Lazy::new(|| Regex::new(r"(https://\S+/login/device)").unwrap());
    static ENTER: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)press enter").unwrap());
    let mut done = done_rx;
    let deadline = tokio::time::sleep(Duration::from_secs(30));
    tokio::pin!(deadline);
    let mut pressed = false;
    loop {
        let snapshot = text.lock().unwrap().clone();
        if !pressed && ENTER.is_match(&snapshot) {
            pressed = true;
            if let Some(s) = stdin.as_mut() {
                let _ = s.write_all(b"\n").await;
            }
        }
        if let Some(c) = CODE.captures(&snapshot) {
            let url = URL
                .captures(&snapshot)
                .map(|u| u[1].to_string())
                .unwrap_or_else(|| format!("https://{host}/login/device"));
            return Ok(json!({ "loginId": id, "code": &c[1], "url": url }));
        }
        tokio::select! {
            r = text_rx.changed() => { if r.is_err() { /* both streams closed */ } }
            _ = done.changed() => {
                if let Some((ok, m)) = done.borrow().clone() {
                    if !ok {
                        return Err(not_started(if m.is_empty() { "The GitHub CLI could not start the browser sign-in.".into() } else { m }));
                    }
                }
            }
            _ = &mut deadline => {
                return Err(not_started("GitHub did not provide a sign-in code. Check your connection and try again.".into()));
            }
        }
    }
}

/// `waitBrowserLogin`.
async fn wait_browser_login(id: &str) -> (bool, String) {
    let rx = LOGINS.lock().unwrap().get(id).map(|r| r.done.clone());
    let Some(mut rx) = rx else {
        return (
            false,
            "This sign-in is no longer running. Start again.".into(),
        );
    };
    loop {
        if let Some(r) = rx.borrow().clone() {
            return r;
        }
        if rx.changed().await.is_err() {
            return (
                false,
                "This sign-in is no longer running. Start again.".into(),
            );
        }
    }
}

fn cancel_browser_login(id: &str) {
    if let Some(r) = LOGINS.lock().unwrap().get(id) {
        r.kill.notify_one();
    }
}

pub async fn browser_login_start(payload: &Value, env: &Env) -> Outcome {
    let empty = serde_json::Map::new();
    let p = match payload {
        Value::Null => &empty,
        v => tri!(as_object(v)),
    };
    let host = host_for(tri!(api_base_of(p)).as_deref());
    Outcome::from(start_browser_login(&home(env), &host).await)
}

pub async fn browser_login_cancel(payload: &Value, _env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    cancel_browser_login(&tri!(login_id(p.get("loginId"))));
    Outcome::Done
}

/// `adoptArgs`: who the sign-in is for (an existing account, or a new one) and where.
fn adopt_args(
    env: &Env,
    p: &serde_json::Map<String, Value>,
) -> Result<(Option<Value>, Option<String>), Friendly> {
    let target = match p.get("accountId") {
        None | Some(Value::Null) => None,
        v => accounts::account(env, &as_id(v, "accountId")?),
    };
    if super::common::truthy(p.get("accountId")) && target.is_none() {
        return Err(err(
            "unknown-account",
            "Account Not Found",
            "This account is no longer in the app. Add it again.",
            vec![],
        ));
    }
    let api_base = api_base_of(p)?.or_else(|| {
        target
            .as_ref()
            .and_then(|t| t["apiBaseUrl"].as_str().map(str::to_string))
    });
    Ok((target, api_base))
}

/// `adoptCliToken`: the CLI's token, verified, adds or refreshes the account and signs it in.
async fn adopt_cli_token(
    env: &Env,
    api_base: Option<String>,
    login: Option<String>,
    target: Option<Value>,
    what: &str,
) -> Result<Value, Friendly> {
    let remember = env.encryption_available;
    let host = host_for(api_base.as_deref());
    let token = super::github_ops::gh_auth_token_opt(env, &host, login.as_deref())
        .await
        .unwrap_or_default();
    if token.is_empty() {
        return Err(err(
            "browser-login",
            "No Token Received",
            "The GitHub CLI did not provide a token. Run \"gh auth status\" to check it, or use a personal access token.",
            vec![],
        ));
    }
    let base = api_base
        .clone()
        .unwrap_or_else(|| DEFAULT_API_BASE.to_string());
    let gh = crate::github::service::Service::new(&base, env.github_ca.as_deref());
    let (vlogin, name, scopes) = gh.authenticated_user(&token).await?;
    let expected = target
        .as_ref()
        .and_then(|t| t["login"].as_str().map(str::to_string))
        .or(login.clone());
    if let Some(e) = &expected {
        if vlogin.to_lowercase() != e.to_lowercase() {
            return Err(err(
                "account-mismatch",
                "Signed In as Another Account",
                format!("GitHub says this sign-in is \"{vlogin}\", not \"{e}\". Sign out on github.com (or use a private window) and sign in as {e}."),
                vec!["review-auth"],
            ));
        }
    }
    if target.is_none() && login.is_none() {
        let existing = accounts::all(env).into_iter().find(|a| {
            a["login"].as_str().map(str::to_lowercase) == Some(vlogin.to_lowercase())
                && a["apiBaseUrl"].as_str() == api_base.as_deref()
        });
        if existing.is_some_and(|a| a["method"] != "ssh") {
            return Err(err(
                "account-exists",
                &format!("{vlogin} Is Already Added"),
                format!("{host} approved the code as {vlogin}, which is already in Git Baba. To add another account, sign in to it on {host} first (use GitHub's “Switch account” menu or a private browser window), then try again — or add it with a personal access token."),
                vec!["review-auth"],
            ));
        }
    }
    let orgs = gh.user_orgs(&token).await;
    let account = accounts::upsert(
        env,
        &vlogin,
        &name,
        &json!(orgs),
        api_base.as_deref(),
        "browser",
    );
    let id = account["id"].as_str().unwrap_or("").to_string();
    if remember {
        super::github::save_secret(env, &id, &token);
    }
    super::github::start_session(&id, &vlogin, &base, &token, scopes.clone());
    log_operation(
        env,
        None,
        None,
        what,
        "SUCCESS",
        format!(
            "{}{}",
            account["login"].as_str().unwrap_or(""),
            if remember {
                " (credential remembered in OS keychain)"
            } else {
                " (session in memory only)"
            }
        ),
    );
    let st = state(env);
    let found = st["accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|a| a["id"].as_str() == Some(id.as_str()))
        .cloned()
        .unwrap_or(Value::Null);
    Ok(
        json!({ "state": st, "account": found, "scopes": super::account_ops::describe_scopes(&scopes) }),
    )
}

pub async fn browser_login_finish(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let id = tri!(login_id(p.get("loginId")));
    let (target, api_base) = tri!(adopt_args(env, p));
    let (ok, message) = wait_browser_login(&id).await;
    if !ok {
        return Outcome::Err(err(
            "browser-login",
            "Browser Sign-In Did Not Finish",
            if message.is_empty() {
                "The sign-in was cancelled or timed out. Start again.".to_string()
            } else {
                message
            },
            vec!["review-auth"],
        ));
    }
    // gh just made the new sign-in its active account for the host.
    Outcome::from(adopt_cli_token(env, api_base, None, target, "Sign in with browser").await)
}

pub async fn add_from_cli(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let re = Regex::new(r"^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})$").unwrap();
    let login = tri!(as_string(
        p.get("login"),
        "login",
        StrOpts {
            max: 39,
            pattern: Some(&re),
            ..Default::default()
        }
    ));
    let (target, api_base) = tri!(adopt_args(env, p));
    Outcome::from(
        adopt_cli_token(
            env,
            api_base,
            Some(login),
            target,
            "Sign in with GitHub CLI",
        )
        .await,
    )
}

// ------------------------------------------------------------------ SSH identity

/// `parseSshWhoAmI(output, code)`: (ok, login, message).
fn parse_ssh_who_am_i(output: &str, code: Option<i32>) -> (bool, Option<String>, String) {
    let text = output.replace('\r', "");
    let hi = Regex::new(r"Hi ([A-Za-z0-9](?:[A-Za-z0-9-]{0,38}))(/[A-Za-z0-9._-]+)?! You've successfully authenticated").unwrap();
    if let Some(c) = hi.captures(&text) {
        if let Some(r) = c.get(2) {
            return (false, None, format!("This key is a deploy key of the repository {}{} — it does not belong to a personal account.", &c[1], r.as_str()));
        }
        return (
            true,
            Some(c[1].to_string()),
            format!("The SSH key authenticates as {}.", &c[1]),
        );
    }
    let welcome = Regex::new(r"Welcome to [\w .]+, @([A-Za-z0-9_.-]+)!").unwrap();
    if let Some(c) = welcome.captures(&text) {
        return (
            true,
            Some(c[1].to_string()),
            format!("The SSH key authenticates as {}.", &c[1]),
        );
    }
    let has = |re: &str| Regex::new(&format!("(?i){re}")).unwrap().is_match(&text);
    if has("passphrase|bad permissions|load key") && has("key") {
        return (false, None, "The key is passphrase-protected or unreadable. Load it into ssh-agent (ssh-add) first, then try again.".into());
    }
    if has(r"Permission denied \(publickey") {
        return (false, None, "GitHub did not accept any SSH key from this computer. Add your public key on GitHub (Settings → SSH keys) or load it into ssh-agent.".into());
    }
    if has("Host key verification failed|REMOTE HOST IDENTIFICATION HAS CHANGED") {
        return (false, None, "The server’s host key does not match the one this computer remembers (known_hosts). Check it before continuing.".into());
    }
    if has("Could not resolve hostname|Connection timed out|Connection refused|Network is unreachable|Connection closed") {
        return (false, None, "Could not reach the server over SSH (port 22). Check the network or proxy.".into());
    }
    if code.is_none() && crate::js::trim(&text).is_empty() {
        return (false, None, "SSH did not answer in time.".into());
    }
    let t = crate::js::trim(&text);
    match t.split('\n').rfind(|l| !l.is_empty()) {
        Some(l) => (
            false,
            None,
            format!("SSH said: {}", l.chars().take(300).collect::<String>()),
        ),
        None => (
            false,
            None,
            format!(
                "ssh exited with code {}.",
                code.map_or("null".into(), |c| c.to_string())
            ),
        ),
    }
}

/// `sshWhoAmI(host, keyPath)`.
async fn ssh_who_am_i(
    env: &Env,
    host: &str,
    key_path: Option<&str>,
) -> (bool, Option<String>, String) {
    if !Regex::new(r"^[A-Za-z0-9.-]{1,253}$")
        .unwrap()
        .is_match(host)
    {
        return (false, None, "Invalid host.".into());
    }
    let mut args: Vec<String> = [
        "-T",
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=accept-new",
        "-o",
        "ConnectTimeout=10",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if let Some(k) = key_path {
        args.extend([
            "-i".to_string(),
            k.to_string(),
            "-o".into(),
            "IdentitiesOnly=yes".into(),
        ]);
    }
    args.push(format!("git@{host}"));
    let mut cmd = tokio::process::Command::new("ssh");
    cmd.args(&args)
        .current_dir(home(env))
        .env("SSH_ASKPASS", "")
        .env("DISPLAY", "")
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    match tokio::time::timeout(Duration::from_secs(20), cmd.output()).await {
        Ok(Ok(o)) => {
            let out = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
            parse_ssh_who_am_i(&crate::redact::redact_secrets(&out, &[]), o.status.code())
        }
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => (
            false,
            None,
            "The ssh command is not installed (Windows: Settings → Optional features → OpenSSH Client, or install Git for Windows).".into(),
        ),
        Ok(Err(e)) => (false, None, e.to_string()),
        Err(_) => parse_ssh_who_am_i("", None),
    }
}

/// `keyPathOf(p)`: the SSH key chosen with the file dialog, by its vault handle.
fn key_path_of(p: &serde_json::Map<String, Value>) -> Result<Option<String>, Friendly> {
    let handle = match p.get("keyHandle") {
        None | Some(Value::Null) => None,
        v => {
            let re = Regex::new(r"^[A-Za-z0-9_-]+$").unwrap();
            Some(as_string(
                v,
                "keyHandle",
                StrOpts {
                    max: 64,
                    pattern: Some(&re),
                    ..Default::default()
                },
            )?)
        }
    };
    let Some(h) = handle.filter(|h| !h.is_empty()) else {
        return Ok(None);
    };
    match super::vault::get(&h, "ssh-key-path") {
        Some(k) => Ok(Some(k)),
        None => Err(err(
            "key-expired",
            "Key No Longer Loaded",
            "Choose the SSH key again.",
            vec![],
        )),
    }
}

pub async fn ssh_who_am_i_channel(payload: &Value, env: &Env) -> Outcome {
    let empty = serde_json::Map::new();
    let p = match payload {
        Value::Null => &empty,
        v => tri!(as_object(v)),
    };
    let host = host_for(tri!(api_base_of(p)).as_deref());
    let key = tri!(key_path_of(p));
    let (ok, login, message) = ssh_who_am_i(env, &host, key.as_deref()).await;
    let account_id = login.as_ref().and_then(|l| {
        accounts::all(env)
            .into_iter()
            .find(|a| a["login"].as_str().map(str::to_lowercase) == Some(l.to_lowercase()))
            .map(|a| a["id"].clone())
    });
    Outcome::Ok(
        json!({ "ok": ok, "login": login, "message": message, "host": host, "accountId": account_id }),
    )
}

pub async fn add_ssh(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let api_base = tri!(api_base_of(p));
    let host = host_for(api_base.as_deref());
    // Re-checked here: the login is never taken from the window.
    let key = tri!(key_path_of(p));
    let (ok, login, message) = ssh_who_am_i(env, &host, key.as_deref()).await;
    let Some(login) = login.filter(|_| ok) else {
        return Outcome::Err(err(
            "ssh-identity",
            "SSH Key Not Accepted",
            message,
            vec!["review-auth"],
        ));
    };
    let account = accounts::upsert(
        env,
        &login,
        &Value::Null,
        &json!([]),
        api_base.as_deref(),
        "ssh",
    );
    let ssh_only = if account["method"] == "ssh" {
        " (SSH only)"
    } else {
        ""
    };
    log_operation(
        env,
        None,
        None,
        "Add GitHub account (SSH)",
        "SUCCESS",
        format!(
            "{} verified with an SSH key{ssh_only}",
            account["login"].as_str().unwrap_or("")
        ),
    );
    let id = account["id"].as_str().unwrap_or("").to_string();
    let st = state(env);
    let found = st["accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|a| a["id"].as_str() == Some(id.as_str()))
        .cloned()
        .unwrap_or(Value::Null);
    Outcome::Ok(json!({ "state": st, "account": found }))
}

// ------------------------------------------------------------------ the repository view's CLI sign-in

pub async fn gh_browser_login_start(payload: &Value, env: &Env) -> Outcome {
    let (repo, host) = match super::github::repo_host(env, payload).await {
        Ok(v) => v,
        Err(o) => return o,
    };
    Outcome::from(start_browser_login(std::path::Path::new(&repo.path), &host).await)
}

pub async fn gh_browser_login_wait(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let id = tri!(login_id(p.get("loginId")));
    let (ok, message) = wait_browser_login(&id).await;
    let mut login: Option<String> = None;
    if ok {
        let cwd = std::env::current_dir()
            .map(|d| d.display().to_string())
            .unwrap_or_else(|_| ".".into());
        if let Some((Some(0), out)) =
            super::github::run_gh(&["api", "user", "--jq", ".login"], &cwd).await
        {
            login = Some(crate::js::trim(&out).to_string()).filter(|s| !s.is_empty());
        }
        // Start the account's own session from this sign-in, so every GitHub view works right away.
        if let (Some(active), Some(l)) = (accounts::active_id(env), &login) {
            if let Some(a) = accounts::account(env, &active) {
                if a["login"].as_str().map(str::to_lowercase) == Some(l.to_lowercase()) {
                    let base = a["apiBaseUrl"]
                        .as_str()
                        .unwrap_or(DEFAULT_API_BASE)
                        .to_string();
                    let host = host_for(Some(&base));
                    if let Some(token) =
                        super::github_ops::gh_auth_token_opt(env, &host, Some(l)).await
                    {
                        let gh =
                            crate::github::service::Service::new(&base, env.github_ca.as_deref());
                        if let Ok((_, _, scopes)) = gh.authenticated_user(&token).await {
                            super::github::start_session(&active, l, &base, &token, scopes);
                        }
                    }
                }
            }
        }
    }
    Outcome::Ok(json!({ "ok": ok, "message": message, "login": login }))
}

pub async fn gh_browser_login_cancel(payload: &Value, _env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    cancel_browser_login(&tri!(login_id(p.get("loginId"))));
    Outcome::Done
}
