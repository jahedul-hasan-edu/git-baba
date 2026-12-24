//! Sign-in for push, fetch, pull, clone and pull requests: `parseAuthInput` (src/main/ipc/authInput.ts),
//! `authFor` / `configuredAuth` / `accountAuth` (src/main/ipc/handlers.ts), `describeAuthOptions` and
//! `resolveAuth` (src/main/github/authResolver.ts), and `buildGitAuthEnv` (src/main/git/credentials.ts).
//!
//! All of it is answered here, in development too: shipped builds have no Node sidecar. `ask` is only
//! for state a development sidecar shares (its vault and token list, see tokens.rs).

use super::common::{as_enum, as_optional_string, as_string, Friendly, Repo, StrOpts};
use super::Env;
use crate::git::remote_url::{parse_remote_url, ParsedRemote};
use crate::github::service::{mask_token, Service};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Map, Value};
use tokio::sync::oneshot;

/// Requests to the original (see src/main/sidecar.ts, message `auth`) and its answer.
pub type Bridge = tokio::sync::mpsc::UnboundedSender<(Value, oneshot::Sender<Value>)>;

const HANDLE: &str = r"^[A-Za-z0-9_-]+$";

fn optional_bool(o: &Map<String, Value>, key: &str, name: &str) -> Result<Option<bool>, Friendly> {
    match o.get(key) {
        None => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(Friendly::invalid(format!("{name} must be true or false"))),
    }
}

fn line(v: Option<&Value>, name: &str, o: StrOpts) -> Result<String, Friendly> {
    super::common::as_line(v, name, o)
}

fn github_name(v: Option<&Value>, name: &str) -> Result<String, Friendly> {
    static RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"^[A-Za-z0-9](?:[A-Za-z0-9._-]{0,99})$").unwrap());
    line(
        v,
        name,
        StrOpts {
            max: 100,
            pattern: Some(&RE),
            ..Default::default()
        },
    )
}

fn numeric_id(v: Option<&Value>, name: &str) -> Result<String, Friendly> {
    static RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[1-9][0-9]{0,19}$").unwrap());
    if let Some(Value::Number(n)) = v {
        if let Some(f) = n.as_f64() {
            if f.fract() == 0.0 && f > 0.0 && f < 1e21 {
                return Ok(format!("{f:.0}"));
            }
        }
    }
    line(
        v,
        name,
        StrOpts {
            max: 20,
            pattern: Some(&RE),
            ..Default::default()
        },
    )
}

fn handle(v: Option<&Value>, name: &str) -> Result<Option<String>, Friendly> {
    static RE: Lazy<Regex> = Lazy::new(|| Regex::new(HANDLE).unwrap());
    as_optional_string(
        v,
        name,
        StrOpts {
            max: 64,
            pattern: Some(&RE),
            ..Default::default()
        },
    )
}

fn empty_or(v: Option<&Value>) -> bool {
    super::common::truthy(v)
}

/// `parseAuthInput`: validates the renderer's choice; returns its method. The original parses the
/// same input again when it resolves it.
pub fn parse_auth_input(value: Option<&Value>) -> Result<String, Friendly> {
    let o = value
        .and_then(Value::as_object)
        .ok_or_else(|| Friendly::invalid("auth must be an object"))?;
    let method = as_enum(
        o.get("method"),
        "auth.method",
        &["pat", "github-app", "ssh", "system", "none", "configured"],
    )?;
    match method.as_str() {
        "ssh" => {
            let source = match o.get("keySource") {
                None => "agent".to_string(),
                v => as_enum(v, "keySource", &["agent", "file"])?,
            };
            if source == "file" {
                static RE: Lazy<Regex> = Lazy::new(|| Regex::new(HANDLE).unwrap());
                as_string(
                    o.get("keyHandle"),
                    "SSH key",
                    StrOpts {
                        max: 64,
                        pattern: Some(&RE),
                        ..Default::default()
                    },
                )?;
                as_optional_string(
                    o.get("passphrase"),
                    "passphrase",
                    StrOpts {
                        max: 1024,
                        trim: false,
                        ..Default::default()
                    },
                )?;
                optional_bool(o, "rememberKeyPath", "rememberKeyPath")?;
            }
        }
        "pat" => {
            if optional_bool(o, "useAccount", "useAccount")? != Some(true) {
                let use_saved = optional_bool(o, "useSaved", "useSaved")?.unwrap_or(false);
                if !use_saved {
                    as_string(
                        o.get("token"),
                        "token",
                        StrOpts {
                            max: 512,
                            ..Default::default()
                        },
                    )?;
                }
                if empty_or(o.get("username")) {
                    line(
                        o.get("username"),
                        "username",
                        StrOpts {
                            max: 100,
                            ..Default::default()
                        },
                    )?;
                }
                optional_bool(o, "saveForRepo", "saveForRepo")?;
            }
        }
        "github-app" => {
            let mode = match o.get("tokenMode") {
                None => "generate".to_string(),
                v => as_enum(v, "tokenMode", &["generate", "existing"])?,
            };
            optional_bool(o, "rememberApp", "rememberApp")?;
            if mode == "existing" {
                let token_handle = handle(o.get("tokenHandle"), "tokenHandle")?;
                if token_handle.is_none() {
                    as_string(
                        o.get("existingToken"),
                        "Installation token",
                        StrOpts {
                            max: 512,
                            ..Default::default()
                        },
                    )?;
                }
                if empty_or(o.get("appId")) {
                    numeric_id(o.get("appId"), "App ID")?;
                }
                if empty_or(o.get("owner")) {
                    github_name(o.get("owner"), "Owner")?;
                }
                if empty_or(o.get("repo")) {
                    github_name(o.get("repo"), "Repository")?;
                }
            } else {
                let use_saved_key =
                    optional_bool(o, "useSavedKey", "useSavedKey")?.unwrap_or(false);
                let key = as_optional_string(
                    o.get("privateKey"),
                    "privateKey",
                    StrOpts {
                        max: 16_384,
                        trim: false,
                        ..Default::default()
                    },
                )?;
                let key_handle = handle(o.get("keyHandle"), "keyHandle")?;
                if !use_saved_key && key.is_none() && key_handle.is_none() {
                    return Err(Friendly::invalid("A private key is required"));
                }
                numeric_id(o.get("appId"), "App ID")?;
                github_name(o.get("owner"), "Owner")?;
                github_name(o.get("repo"), "Repository")?;
                if !matches!(o.get("installationId"), None | Some(Value::Null))
                    && o.get("installationId") != Some(&json!(""))
                {
                    numeric_id(o.get("installationId"), "Installation ID")?;
                }
                optional_bool(o, "saveKeyForRepo", "saveKeyForRepo")?;
            }
        }
        _ => {}
    }
    Ok(method)
}

const METHODS: &[(&str, &str, &str)] = &[
    ("pat", "Git Credential / PAT", "Personal access token (or password) entered for this operation only."),
    (
        "github-app",
        "GitHub App Installation Token",
        "Generate a short-lived token from your GitHub App (scoped to this repository, revoked right after use), or use an installation token you already have.",
    ),
    (
        "ssh",
        "SSH",
        "Provide your SSH public key (paste it or load the .pub file). The app finds the matching private key on this computer and asks for its passphrase.",
    ),
    (
        "system",
        "Git identity only",
        "Push directly with this computer's existing Git setup (ssh-agent / ~/.ssh keys for SSH, Git Credential Manager for HTTPS). The app does not ask for any credentials.",
    ),
    ("none", "No authentication (local remote)", "The remote is a folder on this computer."),
];

fn method_text(m: &str) -> (&'static str, &'static str) {
    METHODS
        .iter()
        .find(|x| x.0 == m)
        .map(|x| (x.1, x.2))
        .unwrap_or(("", ""))
}

/// `applicableAuthMethods`: what can work for a remote, in display order.
fn applicable(p: &ParsedRemote) -> Vec<&'static str> {
    let github = p.is_git_hub
        && p.owner.as_deref().is_some_and(|o| !o.is_empty())
        && p.repo.as_deref().is_some_and(|r| !r.is_empty());
    match p.protocol {
        "https" | "http" if github => vec!["system", "ssh", "github-app", "pat"],
        "https" | "http" => vec!["system", "pat"],
        "ssh" if github => vec!["system", "ssh", "github-app", "pat"],
        "ssh" => vec!["system", "ssh"],
        "local" => vec!["none"],
        _ => vec!["system"],
    }
}

fn parts(p: &ParsedRemote) -> Option<(&str, &str, &str)> {
    let h = p.host.as_deref().filter(|s| !s.is_empty())?;
    let o = p.owner.as_deref().filter(|s| !s.is_empty())?;
    let r = p.repo.as_deref().filter(|s| !s.is_empty())?;
    Some((h, o, r))
}

/// `httpsEquivalent`: a GitHub SSH remote's HTTPS URL.
fn https_equivalent(p: &ParsedRemote) -> Option<String> {
    if p.protocol != "ssh" || !p.is_git_hub {
        return None;
    }
    parts(p).map(|(h, o, r)| format!("https://{h}/{o}/{r}.git"))
}

/// `sshEquivalent`: a GitHub HTTPS remote's SSH URL.
fn ssh_equivalent(p: &ParsedRemote) -> Option<String> {
    if !matches!(p.protocol, "https" | "http") || !p.is_git_hub {
        return None;
    }
    parts(p).map(|(h, o, r)| format!("git@{h}:{o}/{r}.git"))
}

/// `parseRemoteUrl` with the default GitHub host; None where the original throws.
pub fn parse(url: &str) -> Option<ParsedRemote> {
    parse_remote_url(url, &["github.com"])
}

/// `describeAuthOptions(repo, remoteUrl, purpose, saved)`.
pub fn describe_auth_options(
    repo: &Repo,
    remote_url: Option<&str>,
    purpose: &str,
    saved: (bool, bool),
) -> Vec<Value> {
    let parsed = remote_url.and_then(parse);
    let mut methods: Vec<&str> = parsed
        .as_ref()
        .map_or(vec!["pat", "ssh", "system"], applicable);
    if purpose == "pr" {
        methods = if parsed.as_ref().is_some_and(|p| p.is_git_hub) {
            vec!["github-app", "pat"]
        } else {
            vec![]
        };
    }
    let https = parsed.as_ref().and_then(https_equivalent);
    let ssh = parsed.as_ref().and_then(ssh_equivalent);
    let allow_saved = repo.settings["allowSavedCredentials"].clone();
    methods
        .into_iter()
        .map(|m| {
            let (label, description) = method_text(m);
            let has = (m == "pat" && saved.0) || (m == "github-app" && saved.1);
            // `settings.allowSavedCredentials && (…)`: a falsy setting is itself the value.
            let mut o = json!({ "method": m, "label": label, "description": description });
            if super::common::truthy(Some(&allow_saved)) {
                o["hasSaved"] = json!(has);
            } else if !allow_saved.is_null() {
                o["hasSaved"] = allow_saved.clone(); // undefined stays absent
            }
            if let Some(u) = &https {
                if purpose != "pr" && (m == "pat" || m == "github-app") {
                    o["viaHttps"] = json!(u);
                }
            }
            if let (Some(u), "ssh") = (&ssh, m) {
                o["viaSsh"] = json!(u);
            }
            o
        })
        .collect()
}

/// Error codes and actions are a small fixed set: each distinct one is kept once.
fn intern(s: &str) -> &'static str {
    static SEEN: Lazy<std::sync::Mutex<std::collections::HashSet<&'static str>>> =
        Lazy::new(Default::default);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(x) = seen.get(s) {
        return x;
    }
    let x: &'static str = Box::leak(s.to_string().into_boxed_str());
    seen.insert(x);
    x
}

pub(super) async fn ask(env: &Env, req: Value) -> Result<Value, Friendly> {
    let unavailable = || Friendly {
        code: "bridge",
        title: "Background Service Unavailable".into(),
        message:
            "The background service that holds your sign-ins is not running. Restart Git Baba."
                .into(),
        ..Default::default()
    };
    let Some(bridge) = &env.bridge else {
        return Err(unavailable());
    };
    let (tx, rx) = oneshot::channel();
    bridge.send((req, tx)).map_err(|_| unavailable())?;
    let res = rx.await.map_err(|_| unavailable())?;
    if res["ok"] == json!(true) {
        Ok(res["data"].clone())
    } else {
        // The original's own friendly error, passed through as it is.
        let e = &res["error"];
        let mut extra = e.as_object().cloned().unwrap_or_default();
        for k in ["code", "title", "message", "reasons", "actions"] {
            extra.remove(k);
        }
        let code = intern(e["code"].as_str().unwrap_or("unexpected"));
        Err(Friendly {
            code,
            title: e["title"].as_str().unwrap_or("").into(),
            message: e["message"].as_str().unwrap_or("").into(),
            actions: e["actions"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(intern)
                .collect(),
            extra,
        })
    }
}

/// `ctx.secrets.status(repo.id)`: whether a token / App key is saved for the repository. Only
/// asked when the repository allows saved credentials (otherwise it cannot matter).
pub async fn saved_status(env: &Env, repo: &Repo) -> Result<(bool, bool), Friendly> {
    if !super::common::truthy(Some(&repo.settings["allowSavedCredentials"])) {
        return Ok((false, false));
    }
    Ok(super::repo_secrets::status(env, &repo.id))
}

/// Credentials for one git run.
pub struct Resolved {
    pub env: Vec<(String, String)>,
    pub secrets: Vec<String>,
    pub transport_url: Option<String>,
    pub description: String,
    /// For pull requests: the token the GitHub API is called with.
    pub api_token: Option<String>,
    /// A GitHub App installation token to revoke when the operation ends.
    revoke: Option<Revocation>,
}

struct Revocation {
    api_base: String,
    token: String,
    /// The repository (id, name) and purpose its outcome is recorded under; None for a clone.
    record: Option<(String, Option<String>, String)>,
}

impl Resolved {
    /// Credentials-free: git runs as configured, nothing to clean up.
    pub fn local(description: impl Into<String>) -> Self {
        Resolved {
            env: vec![],
            secrets: vec![],
            transport_url: None,
            description: description.into(),
            api_token: None,
            revoke: None,
        }
    }
}

fn auth_error(message: impl Into<String>) -> Friendly {
    friendly(
        "auth-input",
        "Authentication Required",
        message,
        vec!["review-auth"],
    )
}

fn friendly(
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

// ------------------------------------------------------------------ git's environment

/// `buildGitAuthEnv` for a user name and token: an Authorization header for `http_prefix` only. The
/// empty credential.helper keeps stored credentials out, and the token out of them.
pub(super) fn basic_env(
    username: &str,
    password: &str,
    http_prefix: &str,
) -> (Vec<(String, String)>, Vec<String>) {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let encoded = STANDARD.encode(format!("{username}:{password}"));
    let env = [
        ("GIT_CONFIG_COUNT", "2".to_string()),
        ("GIT_CONFIG_KEY_0", "credential.helper".into()),
        ("GIT_CONFIG_VALUE_0", String::new()),
        (
            "GIT_CONFIG_KEY_1",
            format!("http.{http_prefix}.extraHeader"),
        ),
        (
            "GIT_CONFIG_VALUE_1",
            format!("Authorization: Basic {encoded}"),
        ),
        ("GIT_ASKPASS", String::new()),
        ("SSH_ASKPASS", String::new()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    (env, vec![password.to_string(), encoded])
}

/// Stored credentials are not consulted.
fn no_helper_env() -> Vec<(String, String)> {
    [
        ("GIT_CONFIG_COUNT", "1"),
        ("GIT_CONFIG_KEY_0", "credential.helper"),
        ("GIT_CONFIG_VALUE_0", ""),
    ]
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .to_vec()
}

/// `shellQuote`: for the POSIX shell git runs GIT_SSH_COMMAND with.
fn shell_quote(v: &str) -> String {
    format!("'{}'", v.replace('\'', r"'\''"))
}

/// `buildGitAuthEnv` for SSH: exactly the chosen key file, or the user's own agent.
fn ssh_env(
    key: Option<(&str, &str)>,
    ssh_command_configured: bool,
) -> (Vec<(String, String)>, Vec<String>) {
    let mut env = no_helper_env();
    let mut secrets = vec![];
    if let Some((path, passphrase)) = key {
        // accept-new: trust a host on first contact, but still refuse a CHANGED host key.
        let mut command = format!(
            "ssh -i {} -o IdentitiesOnly=yes -o IdentityAgent=none -o StrictHostKeyChecking=accept-new",
            shell_quote(&crate::ssh_key::to_ssh_path(path))
        );
        if passphrase.is_empty() {
            command.push_str(" -o BatchMode=yes");
        } else {
            env.extend(crate::ssh_key::passphrase_env(passphrase));
            secrets.push(passphrase.to_string());
        }
        env.push(("GIT_SSH_COMMAND".into(), command));
    } else if !ssh_command_configured
        && !std::env::var_os("GIT_SSH").is_some_and(|v| !v.is_empty())
        && !std::env::var_os("GIT_SSH_COMMAND").is_some_and(|v| !v.is_empty())
    {
        // The user's own SSH setup wins; otherwise fail instead of hanging on an invisible prompt.
        env.push((
            "GIT_SSH_COMMAND".into(),
            "ssh -o BatchMode=yes -o StrictHostKeyChecking=accept-new".into(),
        ));
    }
    (env, secrets)
}

/// `httpTransport`: where a token goes: the header's prefix, and the HTTPS address when the remote
/// itself is SSH.
fn http_transport(p: Option<&ParsedRemote>) -> Result<(String, Option<String>), Friendly> {
    if let Some(prefix) = p.and_then(|p| p.http_prefix.clone()) {
        return Ok((prefix, None));
    }
    if let (Some(url), Some(host)) = (
        p.and_then(https_equivalent),
        p.and_then(|p| p.host.as_deref()),
    ) {
        return Ok((format!("https://{host}/"), Some(url)));
    }
    Err(friendly(
        "auth-not-applicable",
        "HTTPS Remote Required",
        "Token authentication only works with GitHub or https:// remotes.",
        vec![],
    ))
}

// ------------------------------------------------------------------ the repository's own sign-in

/// Reads a .pem for one use (`loadPem`).
fn load_pem(raw: &str) -> Result<String, Friendly> {
    let file = std::path::absolute(raw).unwrap_or_else(|_| raw.into());
    let bad = |title: &str, message: String, actions| {
        friendly("invalid-private-key", title, message, actions)
    };
    let ext = file
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if ext != "pem" && ext != "key" {
        return Err(bad(
            "Not a Private Key",
            "Choose the App’s private key file (.pem).".into(),
            vec![],
        ));
    }
    let Ok(meta) = std::fs::metadata(&file) else {
        return Err(bad(
            "Key File Not Found",
            format!(
                "{} is no longer in {}. Choose the key again in Security & Access.",
                file.file_name().unwrap_or_default().to_string_lossy(),
                file.parent()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default()
            ),
            vec!["open-settings"],
        ));
    };
    if !meta.is_file() || meta.len() > 16_384 {
        return Err(bad(
            "Invalid Private Key",
            "That file is not a GitHub App private key.".into(),
            vec![],
        ));
    }
    std::fs::read(&file)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .map_err(|e| {
            bad(
                "Key File Not Readable",
                format!("{} could not be read: {e}", file.display()),
                vec!["open-settings"],
            )
        })
}

/// `configuredAuth`: the repository's saved "Sign in as" as a concrete choice.
fn configured_auth(repo: &Repo, parsed: Option<&ParsedRemote>) -> Result<Value, Friendly> {
    let need = |m: String| {
        friendly(
            "auth-required",
            "Choose How to Sign In",
            m,
            vec!["open-settings"],
        )
    };
    let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_string);
    let si = &repo.settings["signIn"];
    if !si.is_object() {
        return Err(need(format!(
            "Set \"Sign in as\" for {} in Security & Access.",
            repo.name.as_deref().unwrap_or("this repository")
        )));
    }
    match si["others"].as_str() {
        Some("account") => Ok(json!({ "method": "pat", "useAccount": true })),
        Some("ssh") => {
            if text(&repo.settings["sshKeyPath"]).is_none() {
                return Err(need(
                    "No SSH key is set for this repository. Choose one in Security & Access."
                        .into(),
                ));
            }
            Ok(json!({ "method": "ssh", "keySource": "file", "keyHandle": "saved" }))
        }
        _ => {
            let (Some(key), Some(app)) = (text(&si["appKeyPath"]), text(&si["appId"])) else {
                return Err(need(
                    "Choose the App private key (.pem) from your key folder in Security & Access."
                        .into(),
                ));
            };
            let Some((_, owner, name)) = parsed.and_then(parts) else {
                return Err(need(
                    "This remote has no GitHub owner and repository for the App.".into(),
                ));
            };
            Ok(
                json!({ "method": "github-app", "appId": app, "owner": owner, "repo": name, "privateKey": load_pem(&key)? }),
            )
        }
    }
}

/// `accountAuth`: the active account's signed-in session. Its token only ever goes to the account's
/// own server.
async fn account_auth(
    env: &Env,
    repo: &Repo,
    remote_url: &str,
    purpose: &str,
) -> Result<Resolved, Friendly> {
    let account = super::accounts::active_account(env);
    let id = account.as_ref().and_then(|a| a["id"].as_str());
    let session = match id {
        Some(id) => super::github::session_token(env, id).await?,
        None => None,
    };
    let Some((token, login)) = session else {
        return Err(friendly(
            "session-required",
            "Sign In Required",
            match account.as_ref().and_then(|a| a["login"].as_str()) {
                Some(login) => format!("Sign in to {login} to {purpose} as that account."),
                None => "Add and sign in to a GitHub account first.".into(),
            },
            vec!["review-auth"],
        ));
    };
    if let Some(p) = parse(remote_url).filter(|p| p.http_prefix.is_some()) {
        let bare = |h: &str| {
            let h = h.split(':').next().unwrap_or("").to_lowercase();
            h.strip_prefix("www.").map(str::to_string).unwrap_or(h)
        };
        let base = account.as_ref().and_then(|a| a["apiBaseUrl"].as_str());
        let own = super::github_ops::host_for_api_base(base);
        let host = p.host.unwrap_or_default();
        if bare(&own) != bare(&host) {
            return Err(friendly(
                "repo-mismatch",
                "Different Server",
                format!("{login} is an account on {own}, but the remote is on {host}. An account's token is only ever sent to its own server. Choose another sign-in in Security & Access."),
                vec!["open-settings"],
            ));
        }
    }
    let input = json!({ "method": "pat", "token": token, "username": "x-access-token" });
    let mut r = resolve_auth(env, repo, remote_url, &input, "pat", purpose, false).await?;
    r.resolved.description = format!("GitHub account {login} (signed in)");
    Ok(r.resolved)
}

// ------------------------------------------------------------------ resolving a choice

/// What `resolveAuth` found out besides the credentials, for the repository's settings.
struct Found {
    resolved: Resolved,
    /// The token itself (`apiToken`), whatever the purpose.
    token: Option<String>,
    ssh_key_path: Option<String>,
    installation_id: Option<String>,
}

impl From<Resolved> for Found {
    fn from(resolved: Resolved) -> Self {
        Found {
            resolved,
            token: None,
            ssh_key_path: None,
            installation_id: None,
        }
    }
}

fn check_token(token: &str) -> Result<(), Friendly> {
    if token.chars().any(char::is_whitespace) || token.encode_utf16().count() > 512 {
        return Err(auth_error("The token contains invalid characters."));
    }
    Ok(())
}

/// `resolveAuth(repo, remoteUrl, input, purpose)`: the per-operation choice (already validated by
/// `parse_auth_input`) as credentials for one operation on one repository.
async fn resolve_auth(
    env: &Env,
    repo: &Repo,
    remote_url: &str,
    input: &Value,
    method: &str,
    purpose: &str,
    ssh_command_configured: bool,
) -> Result<Found, Friendly> {
    if method == "configured" {
        return Err(auth_error("Choose how this repository signs in."));
    }
    let parsed = parse(remote_url);
    let allowed = describe_auth_options(repo, Some(remote_url), purpose, (true, true));
    if !allowed.iter().any(|o| o["method"] == json!(method)) {
        let host = parsed.and_then(|p| p.host).unwrap_or_else(|| "URL".into());
        return Err(friendly(
            "auth-not-applicable",
            "Authentication Method Not Available",
            format!(
                "\"{}\" cannot be used for this {purpose} with remote {host}.",
                method_text(method).0
            ),
            vec!["review-auth"],
        ));
    }
    let api = |token: &str| (purpose == "pr").then(|| token.to_string());
    match method {
        "none" => {
            let mut r = Resolved::local("No authentication (local remote)");
            r.env = no_helper_env();
            Ok(r.into())
        }
        "system" => Ok(Resolved::local("Git identity only (existing Git setup)").into()),
        "ssh" => {
            resolve_ssh(
                env,
                repo,
                input,
                parsed.as_ref().and_then(ssh_equivalent),
                ssh_command_configured,
            )
            .await
        }
        "pat" => {
            let filled = |v: &Value| {
                v.as_str()
                    .map(|s| crate::js::trim(s).to_string())
                    .filter(|s| !s.is_empty())
            };
            let mut username =
                filled(&input["username"]).or_else(|| filled(&repo.settings["patUsername"]));
            let use_saved = input["useSaved"] == json!(true);
            let token = if use_saved {
                if !super::common::truthy(repo.settings.get("allowSavedCredentials")) {
                    return Err(auth_error(
                        "Saved credentials are disabled for this repository.",
                    ));
                }
                let Some((user, token)) = super::repo_secrets::pat(env, &repo.id) else {
                    return Err(auth_error("No saved token exists for this repository."));
                };
                username = username.or(Some(user).filter(|u| !u.is_empty()));
                token
            } else {
                filled(&input["token"]).unwrap_or_default()
            };
            if token.is_empty() {
                return Err(auth_error("Enter a personal access token."));
            }
            check_token(&token)?;
            // Providers that accept any user name with a token get theirs filled in.
            let username = match username {
                Some(u) => u,
                None if parsed.as_ref().is_some_and(|p| p.is_git_hub) => "x-access-token".into(),
                None => super::providers::git_username(
                    remote_url,
                    parsed.as_ref().and_then(|p| p.host.as_deref()),
                )
                .ok_or_else(|| auth_error("Enter the username for this Git server."))?,
            };
            let (prefix, transport_url) = http_transport(parsed.as_ref())?;
            if input["saveForRepo"] == json!(true) && !use_saved {
                super::repo_secrets::save_pat(env, &repo.id, &username, &token);
            }
            let (genv, secrets) = basic_env(&username, &token, &prefix);
            Ok(Found {
                resolved: Resolved {
                    env: genv,
                    secrets,
                    description: format!(
                        "Personal access token {}{}",
                        mask_token(&token),
                        if transport_url.is_some() {
                            " (over HTTPS)"
                        } else {
                            ""
                        }
                    ),
                    transport_url,
                    api_token: api(&token),
                    revoke: None,
                },
                token: Some(token),
                ssh_key_path: None,
                installation_id: None,
            })
        }
        _ => resolve_app(env, repo, input, parsed.as_ref(), purpose).await,
    }
}

/// SSH with the user's agent, or with one key file (`resolveSshKeyFile`): a dialog's handle or the
/// path remembered for the repository.
async fn resolve_ssh(
    env: &Env,
    repo: &Repo,
    input: &Value,
    transport_url: Option<String>,
    ssh_command_configured: bool,
) -> Result<Found, Friendly> {
    if input["keySource"] != json!("file") {
        let (genv, secrets) = ssh_env(None, ssh_command_configured);
        return Ok(Resolved {
            env: genv,
            secrets,
            transport_url,
            ..Resolved::local("SSH (ssh-agent)")
        }
        .into());
    }
    let path = match input["keyHandle"].as_str() {
        Some("saved") => repo.settings["sshKeyPath"].as_str().map(str::to_string),
        Some(h) => super::tokens::vault_get(env, h, "ssh-key-path").await,
        None => None,
    };
    let Some(path) = path.filter(|p| !p.is_empty()) else {
        return Err(auth_error(
            "Provide your SSH public key so the matching private key can be found.",
        ));
    };
    let name = crate::ssh_key::basename(&path);
    let key = crate::ssh_key::inspect_checked(std::path::Path::new(&path))
        .map_err(|e| super::ssh::key_error(e, &path))?;
    let passphrase = input["passphrase"].as_str().unwrap_or("");
    if key.encrypted {
        if passphrase.is_empty() {
            return Err(auth_error(format!(
                "The SSH key {name} is protected by a passphrase. Enter the passphrase."
            )));
        }
        // Checked locally first, so a typo gets a clear message instead of "Permission denied".
        let home = super::ssh::home_env(env);
        if !crate::ssh_key::verify_passphrase(&path, passphrase, &home).await {
            return Err(friendly(
                "ssh-passphrase",
                "Incorrect Passphrase",
                format!("The passphrase for {name} is not correct. Re-type it and try again."),
                vec!["review-auth"],
            ));
        }
    }
    let (genv, secrets) = ssh_env(Some((&path, passphrase)), ssh_command_configured);
    let fingerprint = key
        .fingerprint
        .map(|f| format!(" ({f})"))
        .unwrap_or_default();
    let supplied = if key.encrypted {
        ", passphrase supplied"
    } else {
        ""
    };
    Ok(Found {
        ssh_key_path: Some(path),
        ..Resolved {
            env: genv,
            secrets,
            transport_url,
            ..Resolved::local(format!("SSH key {name}{fingerprint}{supplied}"))
        }
        .into()
    })
}

/// A GitHub App installation token: one the user already has, or a new one for this repository with
/// only the permissions the purpose needs. Either is revoked by `cleanup`.
async fn resolve_app(
    env: &Env,
    repo: &Repo,
    input: &Value,
    parsed: Option<&ParsedRemote>,
    purpose: &str,
) -> Result<Found, Friendly> {
    let text = |k: &str| {
        input[k]
            .as_str()
            .map(|s| crate::js::trim(s).to_string())
            .filter(|s| !s.is_empty())
    };
    let (remote_owner, remote_name) = (
        parsed.and_then(|p| p.owner.clone()).unwrap_or_default(),
        parsed.and_then(|p| p.repo.clone()).unwrap_or_default(),
    );
    let owner = text("owner").unwrap_or_else(|| remote_owner.clone());
    let name = text("repo").unwrap_or_else(|| remote_name.clone());
    // An App's credentials may only be used for the repository the remote points to.
    if remote_owner.is_empty()
        || remote_name.is_empty()
        || remote_owner.to_lowercase() != owner.to_lowercase()
        || remote_name.to_lowercase() != name.to_lowercase()
    {
        let or = |s: &str| {
            if s.is_empty() {
                "?".into()
            } else {
                s.to_string()
            }
        };
        return Err(friendly(
            "repo-mismatch",
            "Repository Mismatch",
            format!(
                "The GitHub App details are for {owner}/{name}, but this repository's remote is {}/{}. Credentials can only be used for the repository they belong to.",
                or(&remote_owner),
                or(&remote_name)
            ),
            vec!["review-auth"],
        ));
    }
    let (prefix, transport_url) = http_transport(parsed)?;
    let via = if transport_url.is_some() {
        " over HTTPS"
    } else {
        ""
    };
    let api_base = match repo.settings["apiBaseUrl"]
        .as_str()
        .filter(|s| !s.is_empty())
    {
        Some(b) => super::repos::validate_api_base_url(b)?,
        None => super::github::api_base_for_host(parsed.and_then(|p| p.host.as_deref())),
    };
    let repositories = json!([format!("{owner}/{name}")]);

    let (token, description, installation_id) = if input["tokenMode"] == json!("existing") {
        let handle = text("tokenHandle");
        // Taken out of the vault: it is single-use.
        let token = match &handle {
            Some(h) => super::tokens::vault_take(env, h, "installation-token").await,
            None => text("existingToken"),
        };
        let Some(token) = token.filter(|t| !t.is_empty()) else {
            return Err(auth_error(if handle.is_some() {
                "The generated token has expired. Generate a new one."
            } else {
                "Paste an installation token or generate one."
            }));
        };
        check_token(&token)?;
        super::tokens::track(
            env,
            &token,
            json!({
                "source": if handle.is_some() { "dialog" } else { "pasted" },
                "apiBase": api_base, "repositories": repositories, "purpose": purpose,
            }),
        )
        .await;
        let d = format!(
            "Installation token {} (revoked after use){via}",
            mask_token(&token)
        );
        (token, d, None)
    } else {
        let pem = if let Some(h) = text("keyHandle") {
            super::tokens::vault_take(env, &h, "private-key").await
        } else if let Some(p) = input["privateKey"].as_str().filter(|p| !p.is_empty()) {
            Some(p.to_string())
        } else if input["useSavedKey"] == json!(true) {
            if !super::common::truthy(repo.settings.get("allowSavedCredentials")) {
                return Err(auth_error(
                    "Saved credentials are disabled for this repository.",
                ));
            }
            super::repo_secrets::github_app_key(env, &repo.id)
        } else {
            None
        };
        let Some(pem) = pem.filter(|p| !p.is_empty()) else {
            return Err(auth_error(
                "Provide the GitHub App private key (paste it or load the .pem file).",
            ));
        };
        let key = crate::github::service::parse_private_key(&pem)?;
        if input["saveKeyForRepo"] == json!(true) && input["useSavedKey"] != json!(true) {
            super::repo_secrets::save_app_key(env, &repo.id, &pem);
        }
        drop(pem);
        let app_id = super::github_ops::as_numeric_id(input.get("appId"), "App ID")?;
        let installation = match input.get("installationId") {
            v if super::common::truthy(v) => {
                Some(super::github_ops::as_numeric_id(v, "Installation ID")?)
            }
            _ => None,
        };
        let permissions = match purpose {
            "push" => json!({ "contents": "write" }),
            "pr" => json!({ "pull_requests": "write", "contents": "read" }),
            _ => json!({ "contents": "read" }),
        };
        let tok = Service::new(&api_base, env.github_ca.as_deref())
            .installation_token(
                &app_id,
                &key,
                &owner,
                &name,
                installation,
                Some(permissions),
            )
            .await?;
        super::tokens::track(
            env,
            &tok.token,
            json!({
                "source": "operation", "apiBase": api_base, "appId": app_id, "repositories": repositories,
                "permissions": tok.permissions, "expiresAt": tok.expires_at, "purpose": purpose,
            }),
        )
        .await;
        let granted: Vec<String> = tok
            .permissions
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, v)| format!("{k}:{}", v.as_str().unwrap_or("")))
            .collect();
        let d = format!(
            "GitHub App {app_id} installation token {} ({}; revoked after use){via}",
            mask_token(&tok.token),
            granted.join(", ")
        );
        (tok.token, d, Some(tok.installation_id))
    };
    let (genv, secrets) = basic_env("x-access-token", &token, &prefix);
    Ok(Found {
        resolved: Resolved {
            env: genv,
            secrets,
            transport_url,
            description,
            api_token: (purpose == "pr").then(|| token.clone()),
            revoke: Some(Revocation {
                api_base,
                token: token.clone(),
                record: None,
            }),
        },
        token: Some(token),
        ssh_key_path: None,
        installation_id,
    })
}

/// `authFor(repo, remoteUrl, input, purpose)` with the git environment it leads to: the sign-in the
/// user chose, or the repository's saved one ("configured").
pub async fn resolve(
    env: &Env,
    repo: &Repo,
    remote_url: &str,
    auth: &Value,
    method: &str,
    purpose: &str,
    ssh_command_configured: bool,
) -> Result<Resolved, Friendly> {
    let parsed = parse(remote_url);
    let configured = match method {
        "configured" => Some(configured_auth(repo, parsed.as_ref())?),
        _ => None,
    };
    let input = configured.as_ref().unwrap_or(auth);
    let method = input["method"].as_str().unwrap_or(method);
    if method == "pat" && input["useAccount"] == json!(true) {
        return account_auth(env, repo, remote_url, purpose).await;
    }
    let mut found = resolve_auth(
        env,
        repo,
        remote_url,
        input,
        method,
        purpose,
        ssh_command_configured,
    )
    .await?;

    // A typed or saved token must belong to the account the repository is used with.
    let account = super::accounts::repo_account(env, repo, Some(remote_url));
    if let (Some(token), "pat", Some(login), Some(p)) = (
        &found.token,
        method,
        account["login"].as_str(),
        parsed.as_ref().filter(|p| p.is_git_hub),
    ) {
        let base = super::github::api_base_for_host(p.host.as_deref());
        let (owner, _, _) = Service::new(&base, env.github_ca.as_deref())
            .authenticated_user(token)
            .await?;
        if owner.to_lowercase() != login.to_lowercase() {
            return Err(friendly(
                "account-mismatch",
                "Token Belongs to Another Account",
                format!(
                    "This token belongs to \"{owner}\", but {} is associated with \"{login}\". Use a token of {login}, or change the repository's account in Settings.",
                    repo.name.as_deref().unwrap_or("this repository")
                ),
                vec!["review-auth", "open-settings"],
            ));
        }
    }
    remember(env, repo, input, method, &found);
    if let Some(r) = found.resolved.revoke.as_mut() {
        r.record = Some((repo.id.clone(), repo.name.clone(), purpose.to_string()));
    }
    Ok(found.resolved)
}

/// The non-secret details the user asked to keep for next time: the SSH key's path, the App's ids.
fn remember(env: &Env, repo: &Repo, input: &Value, method: &str, found: &Found) {
    let mut patch: Vec<(&str, Option<Value>)> = vec![];
    if let (Some(path), true) = (&found.ssh_key_path, input["rememberKeyPath"] == json!(true)) {
        patch.push(("sshKeyPath", Some(json!(path))));
    }
    if method == "github-app" && input["tokenMode"] != json!("existing") {
        let saved = &repo.settings["githubApp"];
        let same = saved.is_object()
            && ["appId", "owner", "repo"]
                .iter()
                .all(|k| saved[*k] == input[*k]);
        let missing_id = !super::common::truthy(saved.get("installationId"));
        if input["rememberApp"] == json!(true) || (same && missing_id) {
            // The same App keeps what else is known about it (its link to the account's Apps).
            let mut app = if same { saved.clone() } else { json!({}) };
            for k in ["appId", "owner", "repo"] {
                app[k] = input[k].clone();
            }
            if let Some(id) = &found.installation_id {
                app["installationId"] = json!(id);
            }
            patch.push(("githubApp", Some(app)));
        }
    }
    if !patch.is_empty() {
        crate::stores::repos::update_settings(&env.user_data, &repo.id, &patch);
    }
}

/// `resolveCloneAuth`: a clone's sign-in, for a repository that is not in the app yet.
pub async fn resolve_clone(
    env: &Env,
    remote_url: &str,
    auth: &Value,
    method: &str,
) -> Result<Resolved, Friendly> {
    let repo = Repo {
        id: "pending-clone".into(),
        name: Some(String::new()),
        path: String::new(),
        run_hooks: false,
        settings: json!({ "runHooks": false, "allowSystemCredentials": true, "allowSavedCredentials": false }),
    };
    if method == "pat" && auth["useAccount"] == json!(true) {
        return account_auth(env, &repo, remote_url, "clone").await;
    }
    Ok(
        resolve_auth(env, &repo, remote_url, auth, method, "clone", false)
            .await?
            .resolved,
    )
}

/// Ends the credentials' use: a GitHub App token is revoked, and the outcome recorded. True / false
/// (GitHub not reached), None when there was nothing to revoke.
pub async fn cleanup(env: &Env, r: &mut Resolved) -> Option<bool> {
    let x = r.revoke.take()?;
    let ok = Service::new(&x.api_base, env.github_ca.as_deref())
        .revoke_with_retry(&x.token)
        .await;
    super::tokens::set_result(env, &x.token, ok).await;
    if let Some((id, name, purpose)) = &x.record {
        let (status, summary) = if ok {
            (
                "SUCCESS",
                format!("Token used for {purpose} revoked on GitHub"),
            )
        } else {
            (
                "FAILED",
                format!("GitHub could not be reached to revoke the token used for {purpose}; it expires automatically within 1 hour"),
            )
        };
        super::common::log_operation(
            env,
            Some(id),
            name.as_deref(),
            "Revoke installation token",
            status,
            summary,
        );
    }
    Some(ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for the original that answers like src/main/sidecar.ts (checked against the real
    /// one by scripts/check-bridge.cjs).
    fn env_with(answer: impl Fn(&Value) -> Value + Send + 'static) -> Env {
        let (tx, mut rx) =
            tokio::sync::mpsc::unbounded_channel::<(Value, oneshot::Sender<Value>)>();
        tokio::spawn(async move {
            while let Some((req, reply)) = rx.recv().await {
                let _ = reply.send(answer(&req));
            }
        });
        Env {
            version: String::new(),
            encryption_available: true,
            user_data: std::env::temp_dir(),
            op_log: None,
            bridge: Some(tx),
            home: None,
            secrets_key: None,
            github_ca: None,
            host: None,
            dev_menus: false,
        }
    }

    fn repo() -> Repo {
        Repo {
            id: "repoAAAA01".into(),
            name: Some("r".into()),
            path: String::new(),
            run_hooks: false,
            settings: json!({}),
        }
    }

    /// Not even a development sidecar is asked for a sign-in: both builds run the same code.
    #[tokio::test]
    async fn never_asks_the_sidecar_for_a_sign_in() {
        let env = env_with(|req| panic!("asked the sidecar: {}", req["op"]));
        let auth = json!({ "method": "pat", "username": "me", "token": "tok" });
        let mut r = resolve(
            &env,
            &repo(),
            "https://example.com/a/b.git",
            &auth,
            "pat",
            "push",
            false,
        )
        .await
        .unwrap_or_else(|f| panic!("{}", f.message));
        assert!(r.env.contains(&(
            "GIT_CONFIG_VALUE_1".to_string(),
            "Authorization: Basic bWU6dG9r".to_string()
        )));
        assert_eq!(cleanup(&env, &mut r).await, None, "nothing to revoke");
    }

    #[tokio::test]
    async fn the_originals_error_passes_through() {
        let env = env_with(
            |_| json!({ "ok": false, "error": { "code": "auth-required", "title": "Choose How to Sign In", "message": "m", "reasons": [], "actions": ["open-settings"], "technical": "t" } }),
        );
        let Err(f) = ask(&env, json!({ "op": "tokens" })).await else {
            panic!("expected an error")
        };
        assert_eq!(
            (f.code, f.actions.clone()),
            ("auth-required", vec!["open-settings"])
        );
        assert_eq!(f.to_json()["technical"], "t");
    }

    #[test]
    fn ssh_command_quotes_the_key() {
        let (env, secrets) = ssh_env(Some((r"C:\Users\O'Neil\id", "")), false);
        let cmd = &env.iter().find(|x| x.0 == "GIT_SSH_COMMAND").unwrap().1;
        assert!(
            cmd.starts_with(r"ssh -i 'C:/Users/O'\''Neil/id' -o IdentitiesOnly=yes"),
            "{cmd}"
        );
        assert!(cmd.ends_with("-o BatchMode=yes") && secrets.is_empty());
    }

    #[tokio::test]
    async fn local_remote_needs_no_original() {
        let env = Env {
            version: String::new(),
            encryption_available: true,
            user_data: std::env::temp_dir(),
            op_log: None,
            bridge: None,
            home: None,
            secrets_key: None,
            github_ca: None,
            host: None,
            dev_menus: false,
        };
        let ok = resolve(
            &env,
            &repo(),
            "C:/remotes/x.git",
            &json!({ "method": "none" }),
            "none",
            "push",
            false,
        )
        .await;
        assert!(ok.is_ok());
        let Err(f) = resolve(
            &env,
            &repo(),
            "C:/remotes/x.git",
            &json!({ "method": "pat", "token": "t" }),
            "pat",
            "push",
            false,
        )
        .await
        else {
            panic!("a token cannot be used for a folder")
        };
        assert_eq!(f.code, "auth-not-applicable");
    }
}
