//! Sign-in for push (and later fetch, pull, clone): `parseAuthInput` (src/main/ipc/authInput.ts),
//! `describeAuthOptions` and the credential-free methods of `resolveAuth`
//! (src/main/github/authResolver.ts), and `buildGitAuthEnv` (src/main/git/credentials.ts).
//!
//! Every method that needs a secret (typed or saved tokens, SSH keys picked in a dialog, account
//! sign-ins, GitHub App tokens) is still resolved by the original through the bridge
//! (`Env.bridge`): it returns the environment for one git run and is told when to clean up
//! (revoking App tokens). Those parts of the original keep state in memory, so they move later
//! as their own units.

use super::common::{as_enum, as_optional_string, as_string, Friendly, Repo, StrOpts};
use super::Env;
use crate::git::remote_url::{parse_remote_url, ParsedRemote};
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
    /// The original's handle, for `cleanup` (None when resolved here).
    handle: Option<String>,
}

impl Resolved {
    /// A credential the original resolved (a bridge answer with its handle).
    pub fn from_bridge(v: &Value) -> Self {
        Resolved {
            env: vec![],
            secrets: vec![],
            transport_url: None,
            description: v["description"].as_str().unwrap_or("").to_string(),
            api_token: None,
            handle: v["handle"].as_str().map(str::to_string),
        }
    }

    /// Credentials-free: git runs as configured, nothing to clean up.
    pub fn local(description: impl Into<String>) -> Self {
        Resolved {
            env: vec![],
            secrets: vec![],
            transport_url: None,
            description: description.into(),
            api_token: None,
            handle: None,
        }
    }
}

/// `authFor(repo, remoteUrl, input, purpose)` with the git environment it leads to.
#[allow(clippy::too_many_arguments)]
pub async fn resolve(
    env: &Env,
    repo: &Repo,
    remote_url: &str,
    auth: &Value,
    method: &str,
    purpose: &str,
    operation: &str,
    ssh_command_configured: bool,
) -> Result<Resolved, Friendly> {
    // resolveAuth's first check, for every method that reaches it directly ("configured" and the
    // account's own sign-in are decided by the original first).
    let use_account = method == "pat" && auth["useAccount"] == json!(true);
    if method != "configured" && !use_account {
        let allowed: Vec<String> =
            describe_auth_options(repo, Some(remote_url), purpose, (true, true))
                .iter()
                .filter_map(|o| o["method"].as_str().map(str::to_string))
                .collect();
        if !allowed.iter().any(|m| m == method) {
            let host = parse(remote_url)
                .and_then(|p| p.host)
                .unwrap_or_else(|| "URL".into());
            return Err(Friendly {
                code: "auth-not-applicable",
                title: "Authentication Method Not Available".into(),
                message: format!(
                    "\"{}\" cannot be used for this {purpose} with remote {host}.",
                    method_text(method).0
                ),
                actions: vec!["review-auth"],
                ..Default::default()
            });
        }
    }
    if method == "none" || method == "system" {
        let (env, description) = if method == "none" {
            let reset = [
                ("GIT_CONFIG_COUNT", "1"),
                ("GIT_CONFIG_KEY_0", "credential.helper"),
                ("GIT_CONFIG_VALUE_0", ""),
            ];
            (
                reset.map(|(k, v)| (k.to_string(), v.to_string())).to_vec(),
                "No authentication (local remote)",
            )
        } else {
            (vec![], "Git identity only (existing Git setup)")
        };
        return Ok(Resolved {
            env,
            secrets: vec![],
            transport_url: None,
            description: description.into(),
            api_token: None,
            handle: None,
        });
    }
    let v = ask(
        env,
        json!({
            "op": "resolve",
            "repoId": repo.id,
            "remoteUrl": remote_url,
            "auth": auth,
            "purpose": purpose,
            "operation": operation,
            "sshCommandConfigured": ssh_command_configured,
        }),
    )
    .await?;
    let strings = |k: &str| -> Vec<String> {
        v[k].as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect()
    };
    Ok(Resolved {
        env: v["env"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, x)| (k.clone(), x.as_str().unwrap_or("").to_string()))
            .collect(),
        secrets: strings("secrets"),
        transport_url: v["transportUrl"].as_str().map(str::to_string),
        description: v["description"].as_str().unwrap_or("").to_string(),
        api_token: v["apiToken"].as_str().map(str::to_string),
        handle: v["handle"].as_str().map(str::to_string),
    })
}

/// Ends the credentials' use: the original revokes GitHub App tokens. `tokenRevoked` for the
/// result: true / false (GitHub not reached), None when nothing was revoked.
pub async fn cleanup(env: &Env, r: &mut Resolved) -> Option<bool> {
    let handle = r.handle.take()?;
    let v = ask(env, json!({ "op": "cleanup", "handle": handle }))
        .await
        .ok()?;
    v["revoked"].as_bool()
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

    #[tokio::test]
    async fn borrowed_sign_in_and_cleanup() {
        let env = env_with(|req| match req["op"].as_str() {
            Some("resolve") => {
                assert_eq!(req["auth"]["token"], "tok");
                json!({ "ok": true, "data": { "handle": "h1", "env": { "GIT_CONFIG_COUNT": "2" }, "secrets": ["tok"], "transportUrl": null, "description": "Personal access token tok…" } })
            }
            Some("cleanup") => json!({ "ok": true, "data": { "revoked": true } }),
            _ => json!({ "ok": false, "error": { "code": "bridge" } }),
        });
        let auth = json!({ "method": "pat", "token": "tok" });
        let mut r = resolve(
            &env,
            &repo(),
            "https://example.com/a/b.git",
            &auth,
            "pat",
            "push",
            "Push",
            false,
        )
        .await
        .unwrap_or_else(|f| panic!("{}", f.message));
        assert_eq!(
            r.env,
            vec![("GIT_CONFIG_COUNT".to_string(), "2".to_string())]
        );
        assert_eq!(r.secrets, vec!["tok".to_string()]);
        assert_eq!(cleanup(&env, &mut r).await, Some(true));
        assert_eq!(cleanup(&env, &mut r).await, None, "cleaned up once");
    }

    #[tokio::test]
    async fn the_originals_error_passes_through() {
        let env = env_with(
            |_| json!({ "ok": false, "error": { "code": "auth-required", "title": "Choose How to Sign In", "message": "m", "reasons": [], "actions": ["open-settings"], "technical": "t" } }),
        );
        let auth = json!({ "method": "configured" });
        let Err(f) = resolve(
            &env,
            &repo(),
            "https://example.com/a/b.git",
            &auth,
            "configured",
            "push",
            "Push",
            false,
        )
        .await
        else {
            panic!("expected an error")
        };
        assert_eq!(
            (f.code, f.actions.clone()),
            ("auth-required", vec!["open-settings"])
        );
        assert_eq!(f.to_json()["technical"], "t");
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
            "Push",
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
            "Push",
            false,
        )
        .await
        else {
            panic!("a token cannot be used for a folder")
        };
        assert_eq!(f.code, "auth-not-applicable");
    }
}
