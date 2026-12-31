//! Credentials for one git operation: `authFor` (src/main/ipc/handlers.ts), `resolveAuth`
//! (src/main/github/authResolver.ts) and `buildGitAuthEnv` (src/main/git/credentials.ts).
//!
//! The result is the environment for a single git run. Credentials are never on a command line or
//! in git config on disk. `cleanup` revokes GitHub App tokens when the operation ends.

use super::auth::{
    describe_auth_options, https_equivalent, method_text, parse, parts, ssh_equivalent,
};
use super::common::{truthy, Friendly, Repo};
use super::github::err;
use super::Env;
use crate::git::remote_url::ParsedRemote;
use crate::github::service::{mask_token, parse_private_key, Service};
use serde_json::{json, Value};

/// Credentials for one git run.
pub struct Resolved {
    pub env: Vec<(String, String)>,
    pub secrets: Vec<String>,
    pub transport_url: Option<String>,
    pub description: String,
    /// For pull requests: the token the GitHub API is called with.
    pub api_token: Option<String>,
    /// A GitHub App installation token, revoked by `cleanup`.
    revoke: Option<Revocation>,
    /// `detectedInstallationId` / `sshKeyPath`: non-secret choices that can be remembered.
    installation_id: Option<String>,
    ssh_key_path: Option<String>,
}

struct Revocation {
    api_base: String,
    token: String,
    /// The repository and purpose recorded in the history (none while cloning).
    record: Option<(Repo, String)>,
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
            installation_id: None,
            ssh_key_path: None,
        }
    }

    /// `kind: 'basic'`: a username and token over HTTPS, for this host only.
    fn basic(username: &str, token: &str, t: Transport, description: String) -> Self {
        let (env, secrets) = basic_env(username, token, &t.http_prefix);
        Resolved {
            env,
            secrets,
            transport_url: t.transport_url,
            ..Resolved::local(description)
        }
    }
}

// ------------------------------------------------------------------ buildGitAuthEnv

fn no_helper() -> Vec<(String, String)> {
    [
        ("GIT_CONFIG_COUNT", "1"),
        ("GIT_CONFIG_KEY_0", "credential.helper"),
        ("GIT_CONFIG_VALUE_0", ""),
    ]
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .to_vec()
}

/// `basic`: an Authorization header for `http_prefix` only. The empty helper keeps stored
/// credentials out of the run, and the token out of any helper's store.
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

/// `ssh`: exactly the chosen key file (with its passphrase), or the user's agent.
fn ssh_env(key: Option<(&str, &str)>, ssh_command_configured: bool) -> Vec<(String, String)> {
    let mut env = no_helper();
    if let Some((path, passphrase)) = key {
        // accept-new: trust a host on first contact, but still refuse a CHANGED host key.
        let quoted = format!(
            "'{}'",
            crate::ssh_key::to_ssh_path(path).replace('\'', "'\\''")
        );
        let mut cmd = format!("ssh -i {quoted} -o IdentitiesOnly=yes -o IdentityAgent=none -o StrictHostKeyChecking=accept-new");
        if passphrase.is_empty() {
            cmd.push_str(" -o BatchMode=yes");
        } else {
            env.extend(crate::ssh_key::passphrase_env(passphrase));
        }
        env.push(("GIT_SSH_COMMAND".into(), cmd));
        return env;
    }
    // The user's own SSH setup (core.sshCommand, GIT_SSH, GIT_SSH_COMMAND) wins.
    let set = |k: &str| std::env::var_os(k).is_some_and(|v| !v.is_empty());
    if !ssh_command_configured && !set("GIT_SSH") && !set("GIT_SSH_COMMAND") {
        env.push((
            "GIT_SSH_COMMAND".into(),
            "ssh -o BatchMode=yes -o StrictHostKeyChecking=accept-new".into(),
        ));
    }
    env
}

// ------------------------------------------------------------------ resolveAuth

fn auth_error(message: impl Into<String>) -> Friendly {
    err(
        "auth-input",
        "Authentication Required",
        message,
        vec!["review-auth"],
    )
}

/// A validated text field of the auth input ("" when absent).
fn text(auth: &Value, key: &str) -> String {
    match &auth[key] {
        Value::String(s) => crate::js::trim(s).to_string(),
        Value::Number(_) => super::github::js_string(&auth[key]),
        _ => String::new(),
    }
}

fn raw_text<'a>(auth: &'a Value, key: &str) -> &'a str {
    auth[key].as_str().unwrap_or("")
}

fn is_true(auth: &Value, key: &str) -> bool {
    auth[key] == json!(true)
}

struct Transport {
    http_prefix: String,
    transport_url: Option<String>,
}

/// `httpTransport`: HTTPS for token methods; GitHub SSH remotes use their HTTPS address.
fn http_transport(p: &ParsedRemote) -> Result<Transport, Friendly> {
    if let Some(prefix) = p.http_prefix.clone().filter(|s| !s.is_empty()) {
        return Ok(Transport {
            http_prefix: prefix,
            transport_url: None,
        });
    }
    if let Some(url) = https_equivalent(p) {
        return Ok(Transport {
            http_prefix: format!("https://{}/", p.host.as_deref().unwrap_or("")),
            transport_url: Some(url),
        });
    }
    Err(err(
        "auth-not-applicable",
        "HTTPS Remote Required",
        "Token authentication only works with GitHub or https:// remotes.",
        vec![],
    ))
}

fn check_token(token: &str) -> Result<(), Friendly> {
    if token.chars().any(char::is_whitespace) || token.encode_utf16().count() > 512 {
        return Err(auth_error("The token contains invalid characters."));
    }
    Ok(())
}

fn not_saved() -> Friendly {
    err(
        "unexpected",
        "Credential Not Saved",
        "Secure storage is not available on this system; credentials cannot be saved.",
        vec![],
    )
}

fn allow_saved(repo: &Repo) -> Result<(), Friendly> {
    if truthy(repo.settings.get("allowSavedCredentials")) {
        return Ok(());
    }
    Err(auth_error(
        "Saved credentials are disabled for this repository.",
    ))
}

async fn resolve_ssh(
    env: &Env,
    repo: &Repo,
    parsed: &ParsedRemote,
    auth: &Value,
    ssh_command_configured: bool,
) -> Result<Resolved, Friendly> {
    let transport_url = ssh_equivalent(parsed);
    if auth["keySource"] != json!("file") {
        return Ok(Resolved {
            env: ssh_env(None, ssh_command_configured),
            transport_url,
            ..Resolved::local("SSH (ssh-agent)")
        });
    }
    let handle = text(auth, "keyHandle");
    let key_path = if handle == "saved" {
        repo.settings["sshKeyPath"].as_str().map(str::to_string)
    } else {
        super::vault::get(&handle, "ssh-key-path")
    };
    let Some(key_path) = key_path.filter(|p| !p.is_empty()) else {
        return Err(auth_error(
            "Provide your SSH public key so the matching private key can be found.",
        ));
    };
    let name = crate::ssh_key::basename(&key_path);
    let details = crate::ssh_key::inspect_checked(std::path::Path::new(&key_path))
        .map_err(|e| super::ssh::key_error(e, &key_path))?;
    let passphrase = raw_text(auth, "passphrase");
    if details.encrypted && passphrase.is_empty() {
        return Err(auth_error(format!(
            "The SSH key {name} is protected by a passphrase. Enter the passphrase."
        )));
    }
    // Checked locally first, so a typo gets a clear message instead of "Permission denied".
    let home = super::ssh::home_env(env);
    if details.encrypted && !crate::ssh_key::verify_passphrase(&key_path, passphrase, &home).await {
        return Err(err(
            "ssh-passphrase",
            "Incorrect Passphrase",
            format!("The passphrase for {name} is not correct. Re-type it and try again."),
            vec!["review-auth"],
        ));
    }
    let fingerprint = details
        .fingerprint
        .filter(|f| !f.is_empty())
        .map_or(String::new(), |f| format!(" ({f})"));
    let supplied = if details.encrypted {
        ", passphrase supplied"
    } else {
        ""
    };
    Ok(Resolved {
        env: ssh_env(Some((&key_path, passphrase)), ssh_command_configured),
        secrets: Some(passphrase.to_string())
            .filter(|p| !p.is_empty())
            .into_iter()
            .collect(),
        transport_url,
        ssh_key_path: Some(key_path.clone()),
        ..Resolved::local(format!("SSH key {name}{fingerprint}{supplied}"))
    })
}

async fn resolve_pat(
    env: &Env,
    repo: &Repo,
    remote_url: &str,
    parsed: &ParsedRemote,
    auth: &Value,
) -> Result<Resolved, Friendly> {
    let mut username = text(auth, "username");
    if username.is_empty() {
        username = text(&repo.settings, "patUsername");
    }
    let mut token = text(auth, "token");
    let use_saved = is_true(auth, "useSaved");
    if use_saved {
        allow_saved(repo)?;
        let saved = &super::repo_secrets::read(env, &repo.id)["pat"];
        if saved.is_null() {
            return Err(auth_error("No saved token exists for this repository."));
        }
        token = raw_text(saved, "token").to_string();
        if username.is_empty() {
            username = raw_text(saved, "username").to_string();
        }
    }
    if token.is_empty() {
        return Err(auth_error("Enter a personal access token."));
    }
    check_token(&token)?;
    if username.is_empty() {
        // Providers that accept any username with a token get theirs filled in.
        username = if parsed.is_git_hub {
            "x-access-token".into()
        } else {
            let d = super::provider_detect::detect_provider(
                remote_url,
                parsed.host.as_deref(),
                &Default::default(),
            );
            super::providers::git_username(raw_text(&d, "id")).to_string()
        };
    }
    if username.is_empty() {
        return Err(auth_error("Enter the username for this Git server."));
    }
    let t = http_transport(parsed)?;
    if is_true(auth, "saveForRepo")
        && !use_saved
        && !super::repo_secrets::save_pat(env, &repo.id, &username, &token)
    {
        return Err(not_saved());
    }
    let over = if t.transport_url.is_some() {
        " (over HTTPS)"
    } else {
        ""
    };
    let description = format!("Personal access token {}{over}", mask_token(&token));
    Ok(Resolved {
        api_token: Some(token.clone()),
        ..Resolved::basic(&username, &token, t, description)
    })
}

async fn resolve_app(
    env: &Env,
    repo: &Repo,
    parsed: &ParsedRemote,
    auth: &Value,
    purpose: &str,
    workflows: bool,
) -> Result<Resolved, Friendly> {
    let or = |v: String, d: &Option<String>| {
        if v.is_empty() {
            d.clone().unwrap_or_default()
        } else {
            v
        }
    };
    let owner = or(text(auth, "owner"), &parsed.owner);
    let name = or(text(auth, "repo"), &parsed.repo);
    let same = |a: &Option<String>, b: &str| {
        a.as_deref()
            .is_some_and(|a| !a.is_empty() && a.to_lowercase() == b.to_lowercase())
    };
    // GitHub App credentials may only be used for the repository the remote points to.
    if !same(&parsed.owner, &owner) || !same(&parsed.repo, &name) {
        return Err(err(
            "repo-mismatch",
            "Repository Mismatch",
            format!(
                "The GitHub App details are for {owner}/{name}, but this repository's remote is {}/{}. Credentials can only be used for the repository they belong to.",
                parsed.owner.as_deref().unwrap_or("?"),
                parsed.repo.as_deref().unwrap_or("?")
            ),
            vec!["review-auth"],
        ));
    }
    let transport = http_transport(parsed)?;
    let via = if transport.transport_url.is_some() {
        " over HTTPS"
    } else {
        ""
    };
    let api_base = || match repo.settings["apiBaseUrl"]
        .as_str()
        .filter(|s| !s.is_empty())
    {
        Some(u) => super::repos::validate_api_base_url(u),
        None => Ok(super::github::api_base_for_host(parsed.host.as_deref())),
    };
    let repositories = json!([format!("{owner}/{name}")]);

    if auth["tokenMode"] == json!("existing") {
        // Taken out of the vault: single-use, and revoked right after this operation.
        let handle = text(auth, "tokenHandle");
        let (token, source, missing) = if handle.is_empty() {
            (
                text(auth, "existingToken"),
                "pasted",
                "Paste an installation token or generate one.",
            )
        } else {
            (
                super::vault::take(&handle, "installation-token").unwrap_or_default(),
                "dialog",
                "The generated token has expired. Generate a new one.",
            )
        };
        if token.is_empty() {
            return Err(auth_error(missing));
        }
        check_token(&token)?;
        let api_base = api_base()?;
        super::tokens::track(
            &token,
            json!({ "source": source, "apiBase": api_base, "repositories": repositories, "purpose": purpose }),
        );
        let description = format!(
            "Installation token {} (revoked after use){via}",
            mask_token(&token)
        );
        return Ok(Resolved {
            api_token: Some(token.clone()),
            revoke: Some(Revocation {
                api_base,
                token: token.clone(),
                record: None,
            }),
            ..Resolved::basic("x-access-token", &token, transport, description)
        });
    }

    let key_handle = text(auth, "keyHandle");
    let use_saved_key = is_true(auth, "useSavedKey");
    let pem = if !key_handle.is_empty() {
        super::vault::take(&key_handle, "private-key")
    } else if !raw_text(auth, "privateKey").is_empty() {
        Some(raw_text(auth, "privateKey").to_string())
    } else if use_saved_key {
        allow_saved(repo)?;
        super::repo_secrets::github_app_key(env, &repo.id)
    } else {
        None
    };
    let Some(pem) = pem.filter(|p| !p.is_empty()) else {
        return Err(auth_error(
            "Provide the GitHub App private key (paste it or load the .pem file).",
        ));
    };
    let key = parse_private_key(&pem)?;
    if is_true(auth, "saveKeyForRepo")
        && !use_saved_key
        && !super::repo_secrets::save_app_key(env, &repo.id, &pem)
    {
        return Err(not_saved());
    }
    drop(pem);
    let api_base = api_base()?;
    let permissions = match purpose {
        "push" if workflows => json!({ "contents": "write", "workflows": "write" }),
        "push" => json!({ "contents": "write" }),
        "pr" => json!({ "pull_requests": "write", "contents": "read" }),
        _ => json!({ "contents": "read" }),
    };
    let app_id = text(auth, "appId");
    let tok = Service::new(&api_base, env.github_ca.as_deref())
        .installation_token(
            &app_id,
            &key,
            &owner,
            &name,
            Some(text(auth, "installationId")).filter(|s| !s.is_empty()),
            Some(permissions),
        )
        .await?;
    super::tokens::track(
        &tok.token,
        json!({ "source": "operation", "apiBase": api_base, "appId": app_id, "repositories": repositories, "permissions": tok.permissions, "expiresAt": tok.expires_at, "purpose": purpose }),
    );
    let granted = tok
        .permissions
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, v)| format!("{k}:{}", super::github::js_string(v)))
        .collect::<Vec<_>>()
        .join(", ");
    let description = format!(
        "GitHub App {app_id} installation token {} ({granted}; revoked after use){via}",
        mask_token(&tok.token)
    );
    Ok(Resolved {
        api_token: Some(tok.token.clone()),
        installation_id: Some(tok.installation_id),
        revoke: Some(Revocation {
            api_base,
            token: tok.token.clone(),
            record: None,
        }),
        ..Resolved::basic("x-access-token", &tok.token, transport, description)
    })
}

/// `connectionAuth`: a GitLab / Bitbucket / Azure DevOps / Gitea connection. Its token is only ever
/// sent to its own server (and, for Azure DevOps, the same organization).
pub(super) fn connection_auth(
    env: &Env,
    parsed: &ParsedRemote,
    remote_url: &str,
    connection_id: &str,
) -> Result<Resolved, Friendly> {
    let Some(c) = super::providers::all(env)
        .into_iter()
        .find(|c| c["id"].as_str() == Some(connection_id))
    else {
        return Err(auth_error(
            "That provider connection is no longer available. Connect the account again.",
        ));
    };
    let p = super::provider_detect::detect_provider(
        remote_url,
        parsed.host.as_deref().filter(|_| parsed.protocol == "ssh"),
        &super::providers::host_map(env),
    );
    let provider = raw_text(&c, "provider");
    let (host, remote_host) = (raw_text(&c, "host"), raw_text(&p, "host"));
    let (org, remote_org) = (raw_text(&c, "org"), raw_text(&p, "org"));
    let azure = provider == "azure";
    let azure_host = matches!(remote_host, "dev.azure.com" | "ssh.dev.azure.com")
        || remote_host.ends_with(".visualstudio.com");
    let same_host = p["id"] == c["provider"] && (remote_host == host || (azure && azure_host));
    if !same_host || (azure && remote_org.to_lowercase() != org.to_lowercase()) {
        let slash = |s: &str| {
            if s.is_empty() {
                String::new()
            } else {
                format!("/{s}")
            }
        };
        let on = p["host"]
            .as_str()
            .or(parsed.host.as_deref())
            .unwrap_or("another server");
        return Err(err(
            "repo-mismatch",
            "Different Server",
            format!(
                "This connection is for {host}{}, but the remote is on {on}{}. A connection's token is only ever sent to its own server.",
                slash(org),
                slash(remote_org)
            ),
            vec!["review-auth"],
        ));
    }
    let Some(token) = super::providers::token(env, connection_id).filter(|t| !t.is_empty()) else {
        return Err(auth_error(
            "The token of this connection could not be read. Connect the account again.",
        ));
    };
    let transport = match parsed.http_prefix.clone().filter(|s| !s.is_empty()) {
        Some(http_prefix) => Transport {
            http_prefix,
            transport_url: None,
        },
        None => {
            let Some(web) = p["web"].as_str().filter(|w| !w.is_empty()) else {
                return Err(err(
                    "auth-not-applicable",
                    "HTTPS Remote Required",
                    "This remote has no HTTPS address to use the connection with. Use SSH instead.",
                    vec![],
                ));
            };
            Transport {
                http_prefix: format!("https://{}/", super::github::host_of(web)),
                transport_url: Some(if azure {
                    web.to_string()
                } else {
                    format!("{web}.git")
                }),
            }
        }
    };
    let over = if transport.transport_url.is_some() {
        " (over HTTPS)"
    } else {
        ""
    };
    let description = format!(
        "{} connection {}{over}",
        super::providers::name(provider),
        raw_text(&c, "username")
    );
    Ok(Resolved::basic(
        raw_text(&c, "gitUsername"),
        &token,
        transport,
        description,
    ))
}

/// `resolveAuth(repo, remoteUrl, input, purpose)`: one choice into credentials for one operation.
#[allow(clippy::too_many_arguments)]
async fn resolve_auth(
    env: &Env,
    repo: &Repo,
    remote_url: &str,
    auth: &Value,
    method: &str,
    purpose: &str,
    ssh_command_configured: bool,
    workflows: bool,
) -> Result<Resolved, Friendly> {
    if method == "configured" {
        return Err(auth_error("Choose how this repository signs in."));
    }
    let parsed = parse(remote_url);
    let connection = text(auth, "connectionId");
    if method == "pat" && !connection.is_empty() && purpose != "pr" {
        if let Some(p) = &parsed {
            return connection_auth(env, p, remote_url, &connection);
        }
    }
    let allowed = describe_auth_options(repo, Some(remote_url), purpose, (true, true))
        .iter()
        .any(|o| o["method"] == json!(method));
    match (method, &parsed) {
        ("none", _) if allowed => Ok(Resolved {
            env: no_helper(),
            ..Resolved::local("No authentication (local remote)")
        }),
        ("system", _) if allowed => Ok(Resolved::local("Git identity only (existing Git setup)")),
        ("ssh", Some(p)) if allowed => {
            resolve_ssh(env, repo, p, auth, ssh_command_configured).await
        }
        ("pat", Some(p)) if allowed => resolve_pat(env, repo, remote_url, p, auth).await,
        ("github-app", Some(p)) if allowed => {
            resolve_app(env, repo, p, auth, purpose, workflows).await
        }
        _ => Err(err(
            "auth-not-applicable",
            "Authentication Method Not Available",
            format!(
                "\"{}\" cannot be used for this {purpose} with remote {}.",
                method_text(method).0,
                parsed
                    .as_ref()
                    .and_then(|p| p.host.as_deref())
                    .unwrap_or("URL")
            ),
            vec!["review-auth"],
        )),
    }
}

// ------------------------------------------------------------------ authFor

/// An account's token is only ever sent to the account's own server.
fn check_own_server(account: &Value, login: &str, remote_url: &str) -> Result<(), Friendly> {
    // Other remotes take no token: `resolve_auth` refuses them.
    let Some(p) =
        parse(remote_url).filter(|p| p.http_prefix.is_some() || https_equivalent(p).is_some())
    else {
        return Ok(());
    };
    let bare = |h: &str| {
        let h = h.split(':').next().unwrap_or("").to_lowercase();
        h.strip_prefix("www.").map(str::to_string).unwrap_or(h)
    };
    let own = super::github_ops::host_for_api_base(account["apiBaseUrl"].as_str());
    let host = p.host.unwrap_or_default();
    if bare(&own) == bare(&host) {
        return Ok(());
    }
    Err(err(
        "repo-mismatch",
        "Different Server",
        format!("{login} is an account on {own}, but the remote is on {host}. An account's token is only ever sent to its own server. Choose another sign-in in Security & Access."),
        vec!["open-settings"],
    ))
}

/// `accountAuth`: the active account's own sign-in, whatever Git Credential Manager has cached.
async fn account_auth(
    env: &Env,
    repo: &Repo,
    remote_url: &str,
    purpose: &str,
    workflows: bool,
) -> Result<Resolved, Friendly> {
    let account = super::accounts::active_account(env).unwrap_or(Value::Null);
    let session = match account["id"].as_str() {
        Some(id) => super::github::session_token(env, id).await?,
        None => None,
    };
    let Some((login, token)) = session else {
        let message = match account["login"].as_str() {
            Some(login) => format!("Sign in to {login} to {purpose} as that account."),
            None => "Add and sign in to a GitHub account first.".into(),
        };
        return Err(err(
            "session-required",
            "Sign In Required",
            message,
            vec!["review-auth"],
        ));
    };
    check_own_server(&account, &login, remote_url)?;
    let (token, how) = if workflows {
        let wider = super::github_ops::workflow_token(env, &account).await;
        (wider.ok_or_else(no_wider)?, "Git's saved sign-in")
    } else {
        (token, "signed in")
    };
    let auth = json!({ "method": "pat", "token": token, "username": "x-access-token" });
    let mut r = resolve_auth(env, repo, remote_url, &auth, "pat", purpose, false, false).await?;
    r.description = format!("GitHub account {login} ({how})");
    Ok(r)
}

/// `configuredAuth`: the repository's saved "Sign in as", as a concrete auth input.
async fn configured_auth(
    env: &Env,
    repo: &Repo,
    remote_url: &str,
    purpose: &str,
) -> Result<Value, Friendly> {
    let need = |message: String| {
        err(
            "auth-required",
            "Choose How to Sign In",
            message,
            vec!["open-settings"],
        )
    };
    // A folder or a network share asks for no sign-in.
    if purpose != "pr" && parse(remote_url).is_some_and(|p| p.protocol == "local") {
        return Ok(json!({ "method": "none" }));
    }
    let si = &repo.settings["signIn"];
    if !truthy(Some(si)) {
        return Err(need(format!(
            "Set \"Sign in as\" for {} in Security & Access.",
            repo.name.as_deref().unwrap_or("this repository")
        )));
    }
    // SSH cannot call GitHub's API: the account signs in for a pull request.
    let ssh = si["others"] == json!("ssh");
    if si["others"] == json!("account") || (ssh && purpose == "pr") {
        return Ok(json!({ "method": "pat", "useAccount": true }));
    }
    if ssh {
        if !truthy(repo.settings.get("sshKeyPath")) {
            return Err(need(
                "No SSH key is set for this repository. Choose one in Security & Access.".into(),
            ));
        }
        return Ok(json!({ "method": "ssh", "keySource": "file", "keyHandle": "saved" }));
    }
    let (key, app_id) = (raw_text(si, "appKeyPath"), text(si, "appId"));
    if key.is_empty() || app_id.is_empty() {
        return Err(need(
            "Choose the App private key (.pem) from your key folder in Security & Access.".into(),
        ));
    }
    let parsed = parse(remote_url);
    let Some((_, owner, name)) = parsed.as_ref().and_then(parts) else {
        return Err(need(
            "This remote has no GitHub owner and repository for the App.".into(),
        ));
    };
    let pem = super::github_keys::load_pem(env, key).await?;
    Ok(
        json!({ "method": "github-app", "appId": app_id, "owner": owner, "repo": name, "keyHandle": pem["handle"] }),
    )
}

/// `authFor(repo, remoteUrl, input, purpose)` with the git environment it leads to.
pub async fn resolve(
    env: &Env,
    repo: &Repo,
    remote_url: &str,
    auth: &Value,
    method: &str,
    purpose: &str,
    ssh_command_configured: bool,
) -> Result<Resolved, Friendly> {
    let ssh = ssh_command_configured;
    resolve_with(env, repo, remote_url, auth, method, purpose, ssh, false).await
}

/// The same sign-in with the right to change workflow files, after GitHub refused a push for that
/// alone. None when it has no such right (SSH keys always do, and a typed token is what it is).
pub async fn resolve_workflows(
    env: &Env,
    repo: &Repo,
    remote_url: &str,
    auth: &Value,
    method: &str,
) -> Option<Resolved> {
    resolve_with(env, repo, remote_url, auth, method, "push", false, true)
        .await
        .ok()
}

fn no_wider() -> Friendly {
    auth_error("This sign-in may not change workflow files.")
}

#[allow(clippy::too_many_arguments)]
async fn resolve_with(
    env: &Env,
    repo: &Repo,
    remote_url: &str,
    auth: &Value,
    method: &str,
    purpose: &str,
    ssh_command_configured: bool,
    workflows: bool,
) -> Result<Resolved, Friendly> {
    let configured;
    let chosen;
    let mut repo = repo;
    let (auth, method) = if method == "configured" {
        // Not set yet (the repository was just opened): set now, instead of refusing the action.
        if super::auto_sign_in::needs_choice(&repo.settings) {
            if let Some(r) = Box::pin(super::auto_sign_in::ensure(env, repo, remote_url)).await {
                chosen = r;
                repo = &chosen;
            }
        }
        configured = configured_auth(env, repo, remote_url, purpose).await?;
        (&configured, raw_text(&configured, "method"))
    } else {
        (auth, method)
    };
    let account = method == "pat" && is_true(auth, "useAccount");
    if workflows && !account && method != "github-app" {
        return Err(no_wider());
    }
    if account {
        return account_auth(env, repo, remote_url, purpose, workflows).await;
    }
    let mut r = resolve_auth(
        env,
        repo,
        remote_url,
        auth,
        method,
        purpose,
        ssh_command_configured,
        workflows,
    )
    .await?;
    if method == "pat" {
        check_token_account(env, repo, remote_url, &r).await?;
    }
    remember_choices(env, repo, auth, method, &r);
    if let Some(v) = r.revoke.as_mut() {
        v.record = Some((repo.clone(), purpose.to_string()));
    }
    Ok(r)
}

/// A token typed for a repository must belong to the account the repository is associated with.
async fn check_token_account(
    env: &Env,
    repo: &Repo,
    remote_url: &str,
    r: &Resolved,
) -> Result<(), Friendly> {
    let account = super::accounts::repo_account(env, repo, Some(remote_url));
    let parsed = parse(remote_url).filter(|p| p.is_git_hub);
    let (Some(login), Some(p), Some(token)) = (account["login"].as_str(), parsed, &r.api_token)
    else {
        return Ok(());
    };
    let api_base = super::github::api_base_for_host(p.host.as_deref());
    let (owner, _, _) = Service::new(&api_base, env.github_ca.as_deref())
        .authenticated_user(token)
        .await?;
    if owner.to_lowercase() == login.to_lowercase() {
        return Ok(());
    }
    Err(err(
        "account-mismatch",
        "Token Belongs to Another Account",
        format!(
            "This token belongs to \"{owner}\", but {} is associated with \"{login}\". Use a token of {login}, or change the repository's account in Settings.",
            repo.name.as_deref().unwrap_or("this repository")
        ),
        vec!["review-auth", "open-settings"],
    ))
}

/// Non-secret choices the user asked to keep: the SSH key path, the GitHub App and installation.
fn remember_choices(env: &Env, repo: &Repo, auth: &Value, method: &str, r: &Resolved) {
    let patch = if method == "ssh" && is_true(auth, "rememberKeyPath") {
        r.ssh_key_path.as_ref().map(|p| ("sshKeyPath", json!(p)))
    } else if method == "github-app" && auth["tokenMode"] != json!("existing") {
        let chosen = ["appId", "owner", "repo"].map(|k| (k, json!(text(auth, k))));
        let saved = &repo.settings["githubApp"];
        let same_app = saved.is_object() && chosen.iter().all(|(k, v)| saved[*k] == *v);
        // The same App keeps what else is known about it (its link to the account's Apps).
        let mut app = if same_app { saved.clone() } else { json!({}) };
        for (k, v) in chosen {
            app[k] = v;
        }
        let keep =
            is_true(auth, "rememberApp") || (same_app && !truthy(saved.get("installationId")));
        if let Some(i) = &r.installation_id {
            app["installationId"] = json!(i);
        }
        keep.then_some(("githubApp", app))
    } else {
        None
    };
    if let Some((k, v)) = patch {
        crate::stores::repos::update_settings(&env.user_data, &repo.id, &[(k, Some(v))]);
    }
}

/// `resolveCloneAuth`: the sign-in for a repository that does not exist here yet.
pub(super) async fn resolve_clone(
    env: &Env,
    remote_url: &str,
    auth: &Value,
    method: &str,
) -> Result<Resolved, Friendly> {
    let placeholder = Repo {
        id: "pending-clone".into(),
        name: Some(String::new()),
        path: String::new(),
        run_hooks: false,
        settings: json!({ "runHooks": false, "allowSystemCredentials": true, "allowSavedCredentials": false }),
    };
    if method == "pat" && is_true(auth, "useAccount") {
        return account_auth(env, &placeholder, remote_url, "clone", false).await;
    }
    resolve_auth(
        env,
        &placeholder,
        remote_url,
        auth,
        method,
        "clone",
        false,
        false,
    )
    .await
}

/// Ends the credentials' use: GitHub App tokens are revoked and the outcome recorded.
/// `tokenRevoked` for the result: true / false (GitHub not reached), None when nothing was revoked.
pub async fn cleanup(env: &Env, r: &mut Resolved) -> Option<bool> {
    let v = r.revoke.take()?;
    let ok = Service::new(&v.api_base, env.github_ca.as_deref())
        .revoke_with_retry(&v.token)
        .await;
    super::tokens::set_result(&v.token, ok);
    if let Some((repo, purpose)) = &v.record {
        let (status, summary) = if ok {
            (
                "SUCCESS",
                format!("Token used for {purpose} revoked on GitHub"),
            )
        } else {
            ("FAILED", format!("GitHub could not be reached to revoke the token used for {purpose}; it expires automatically within 1 hour"))
        };
        super::common::record_operation(env, repo, "Revoke installation token", status, summary);
    }
    Some(ok)
}

#[cfg(test)]
mod tests {
    use super::super::auth::parse_auth_input;
    use super::*;

    fn env() -> Env {
        Env {
            version: String::new(),
            encryption_available: true,
            user_data: std::env::temp_dir().join("gb-sign-in-test"),
            op_log: None,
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

    async fn run(url: &str, auth: Value) -> Result<Resolved, Friendly> {
        let method = parse_auth_input(Some(&auth))?;
        resolve(&env(), &repo(), url, &auth, &method, "push", false).await
    }

    fn value<'a>(r: &'a Resolved, key: &str) -> Option<&'a str> {
        r.env
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    fn code(r: Result<Resolved, Friendly>) -> Option<&'static str> {
        r.err().map(|f| f.code)
    }

    #[tokio::test]
    async fn token_is_scoped_to_its_host() {
        let auth = json!({ "method": "pat", "token": "tok", "username": "me" });
        let mut r = run("https://example.com/a/b.git", auth)
            .await
            .unwrap_or_else(|f| panic!("{}", f.message));
        assert_eq!(
            value(&r, "GIT_CONFIG_KEY_1"),
            Some("http.https://example.com/.extraHeader")
        );
        assert_eq!(
            value(&r, "GIT_CONFIG_VALUE_1"),
            Some("Authorization: Basic bWU6dG9r")
        );
        assert_eq!(value(&r, "GIT_CONFIG_VALUE_0"), Some(""));
        assert_eq!(r.secrets, vec!["tok", "bWU6dG9r"]);
        assert_eq!(cleanup(&env(), &mut r).await, None, "nothing to revoke");
    }

    #[tokio::test]
    async fn token_on_a_github_ssh_remote_goes_over_https() {
        let auth = json!({ "method": "pat", "token": "tok" });
        let url = "git@github.com:o/r.git";
        let r = resolve_auth(&env(), &repo(), url, &auth, "pat", "push", false, false)
            .await
            .unwrap_or_else(|f| panic!("{}", f.message));
        assert_eq!(
            r.transport_url.as_deref(),
            Some("https://github.com/o/r.git")
        );
        assert_eq!(
            value(&r, "GIT_CONFIG_KEY_1"),
            Some("http.https://github.com/.extraHeader")
        );
    }

    #[tokio::test]
    async fn refused_sign_ins() {
        let gh = "https://github.com/o/r.git";
        let configured = json!({ "method": "configured" });
        assert_eq!(code(run(gh, configured).await), Some("auth-required"));
        // App credentials for another repository never reach GitHub.
        let app = json!({ "method": "github-app", "appId": "1", "owner": "x", "repo": "r", "privateKey": "k" });
        assert_eq!(code(run(gh, app).await), Some("repo-mismatch"));
        let saved = json!({ "method": "pat", "useSaved": true });
        assert_eq!(code(run(gh, saved).await), Some("auth-input"));
        let conn = json!({ "method": "pat", "connectionId": "unknownConn1" });
        let gitlab = "https://gitlab.com/a/b.git";
        assert_eq!(code(run(gitlab, conn).await), Some("auth-input"));
    }

    #[tokio::test]
    async fn a_folder_takes_no_credentials() {
        let folder = "C:/remotes/x.git";
        assert!(run(folder, json!({ "method": "none" })).await.is_ok());
        let token = json!({ "method": "pat", "token": "t" });
        assert_eq!(code(run(folder, token).await), Some("auth-not-applicable"));
    }

    #[test]
    fn an_accounts_token_stays_on_its_server() {
        let github = json!({ "login": "me" });
        let enterprise = json!({ "login": "me", "apiBaseUrl": "https://ghe.example.com/api/v3" });
        let on =
            |account: &Value, url: &str| check_own_server(account, "me", url).err().map(|f| f.code);
        // A GitHub SSH remote's token goes over HTTPS, so it is checked as well.
        for url in ["https://github.com/o/r.git", "git@github.com:o/r.git"] {
            assert_eq!(on(&github, url), None, "{url}");
            assert_eq!(on(&enterprise, url), Some("repo-mismatch"), "{url}");
        }
        assert_eq!(on(&enterprise, "https://ghe.example.com/o/r.git"), None);
        assert_eq!(
            on(&github, "https://evil.example/o/r.git"),
            Some("repo-mismatch")
        );
    }

    #[test]
    fn ssh_key_path_is_quoted() {
        let env = ssh_env(Some(("C:\\a b\\it's", "")), false);
        let cmd = &env.iter().find(|(k, _)| k == "GIT_SSH_COMMAND").unwrap().1;
        assert!(
            cmd.starts_with("ssh -i 'C:/a b/it'\\''s' -o IdentitiesOnly=yes"),
            "{cmd}"
        );
        assert!(cmd.ends_with("-o BatchMode=yes"));
    }
}
