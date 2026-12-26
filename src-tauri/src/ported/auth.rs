//! Sign-in choices for push, fetch, pull and clone: `parseAuthInput` (src/main/ipc/authInput.ts)
//! and `describeAuthOptions` (src/main/github/authResolver.ts). sign_in.rs turns a choice into
//! credentials for one git run.

use super::common::{as_enum, as_optional_string, as_string, Friendly, Repo, StrOpts};
pub use super::sign_in::{cleanup, resolve, resolve_workflows, Resolved};
use super::Env;
use crate::git::remote_url::{parse_remote_url, ParsedRemote};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Map, Value};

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

/// `parseAuthInput`: validates the renderer's choice; returns its method. `resolve` reads the
/// validated fields from the same value.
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
            let use_account = optional_bool(o, "useAccount", "useAccount")? == Some(true);
            if !use_account && empty_or(o.get("connectionId")) {
                super::common::as_id(o.get("connectionId"), "connectionId")?;
            } else if !use_account {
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

pub(super) fn method_text(m: &str) -> (&'static str, &'static str) {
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

pub(super) fn parts(p: &ParsedRemote) -> Option<(&str, &str, &str)> {
    let h = p.host.as_deref().filter(|s| !s.is_empty())?;
    let o = p.owner.as_deref().filter(|s| !s.is_empty())?;
    let r = p.repo.as_deref().filter(|s| !s.is_empty())?;
    Some((h, o, r))
}

/// `httpsEquivalent`: a GitHub SSH remote's HTTPS URL.
pub(super) fn https_equivalent(p: &ParsedRemote) -> Option<String> {
    if p.protocol != "ssh" || !p.is_git_hub {
        return None;
    }
    parts(p).map(|(h, o, r)| format!("https://{h}/{o}/{r}.git"))
}

/// `sshEquivalent`: a GitHub HTTPS remote's SSH URL.
pub(super) fn ssh_equivalent(p: &ParsedRemote) -> Option<String> {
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

/// `ctx.secrets.status(repo.id)`: whether a token / App key is saved for the repository. Only
/// asked when the repository allows saved credentials (otherwise it cannot matter).
pub async fn saved_status(env: &Env, repo: &Repo) -> Result<(bool, bool), Friendly> {
    if !super::common::truthy(Some(&repo.settings["allowSavedCredentials"])) {
        return Ok((false, false));
    }
    Ok(super::repo_secrets::status(env, &repo.id))
}
