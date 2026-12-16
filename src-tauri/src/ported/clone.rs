//! Cloning a repository (src/main/workflows/cloneRepo.ts and extraHandlers.ts `clone:*`): sign in,
//! check access, clone with live progress (gg:progress), verify, add to the list.

use super::common::{
    as_confirmed, as_id, as_line, as_object, log_operation, Friendly, Outcome, StrOpts,
};
use super::github::err;
use super::github_ops::{authenticate_account, parse_account_credential};
use super::Env;
use crate::git::runner::{run_git, run_git_streaming, RunOpts};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

macro_rules! tri {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(f) => return Outcome::Err(f),
        }
    };
}

const STEPS: [(&str, &str); 5] = [
    ("authenticate", "Authenticate"),
    ("verify-access", "Verify repository access"),
    ("clone", "Clone repository"),
    ("verify", "Verify local repository"),
    ("add", "Add to repository list"),
];

/// How git authenticates for the clone: its environment and the secrets to redact.
struct GitAuth {
    env: Vec<(String, String)>,
    secrets: Vec<String>,
    transport_url: Option<String>,
    /// The original's credential handle (cleaned up after the network step).
    bridge: Option<super::auth::Resolved>,
}

struct Flow {
    url: String,
    owner: Option<String>,
    repo_name: Option<String>,
    parent: String,
    folder: String,
    dest: String,
    account_id: Option<String>,
    git: Option<GitAuth>,
    cancel: Option<Arc<tokio::sync::Notify>>,
    state: Value,
}

static FLOWS: Lazy<Mutex<HashMap<String, Flow>>> = Lazy::new(Default::default);

fn missing() -> Friendly {
    err(
        "workflow-missing",
        "Clone Not Found",
        "This clone is no longer active. Start again.",
        vec![],
    )
}

/// Sends the flow's state to the window and returns it.
fn emit(env: &Env, state: &Value) -> Value {
    env.emit("gg:progress", json!({ "kind": "clone", "state": state }));
    state.clone()
}

fn with_flow<T>(id: &str, f: impl FnOnce(&mut Flow) -> T) -> Result<T, Friendly> {
    let mut flows = FLOWS.lock().unwrap();
    flows.get_mut(id).map(f).ok_or_else(missing)
}

fn step<'a>(state: &'a mut Value, id: &str) -> &'a mut Value {
    let steps = state["steps"].as_array_mut().expect("steps");
    let i = steps.iter().position(|s| s["id"] == id).unwrap_or(0);
    &mut steps[i]
}

fn label_of(state: &Value, id: &str) -> String {
    state["steps"]
        .as_array()
        .and_then(|a| a.iter().find(|s| s["id"] == id))
        .and_then(|s| s["label"].as_str())
        .unwrap_or("")
        .to_string()
}

/// `basic` git auth (buildGitAuthEnv): an Authorization header for `http_prefix` only.
fn basic_env(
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

/// `normalizeCloneTarget`: "owner/repo" → a GitHub URL; full URLs as they are.
fn normalize_clone_target(
    input: &str,
) -> Result<(String, Option<String>, Option<String>), Friendly> {
    let v = crate::js::trim(input);
    static SHORT: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9-]{0,38}/[A-Za-z0-9._-]{1,100}$").unwrap());
    if SHORT.is_match(v) {
        let t = v.strip_suffix(".git").unwrap_or(v);
        let mut parts = t.split('/');
        let owner = parts.next().unwrap_or("").to_string();
        let repo = parts.next().unwrap_or("").to_string();
        return Ok((
            format!("https://github.com/{owner}/{repo}.git"),
            Some(owner),
            Some(repo),
        ));
    }
    if let Err(reason) = crate::git::push::validate_remote_url(v) {
        return Err(err(
            "invalid-url",
            "Invalid Repository",
            format!("{reason} You can also type owner/repository."),
            vec![],
        ));
    }
    let p = super::auth::parse(v);
    Ok((
        v.to_string(),
        p.as_ref().and_then(|x| x.owner.clone()),
        p.as_ref().and_then(|x| x.repo.clone()),
    ))
}

fn friendly_value(e: &Friendly) -> Value {
    e.to_json()
}

/// `release`: the credential leaves memory (and the original revokes App tokens).
async fn release(env: &Env, git: Option<GitAuth>) {
    if let Some(mut g) = git {
        if let Some(r) = g.bridge.as_mut() {
            super::auth::cleanup(env, r).await;
        }
    }
}

pub async fn list_repos(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let credential = tri!(parse_account_credential(p.get("credential")));
    let auth = tri!(authenticate_account(env, &credential).await);
    let gh = crate::github::service::Service::new(&auth.api_base, env.github_ca.as_deref());
    let mut out: Vec<Value> = Vec::new();
    for page in 1..=10 {
        let path = format!("/user/repos?per_page=100&page={page}&sort=updated&affiliation=owner,collaborator,organization_member");
        let rows = match gh
            .request(
                "GET",
                &path,
                crate::github::service::Auth::Token(&auth.token),
                None,
            )
            .await
        {
            Ok((v, _)) => v,
            Err(e) => {
                return Outcome::Err(crate::github::service::to_app_error(
                    &e,
                    crate::github::service::Stage::Repositories,
                    None,
                ))
            }
        };
        let list = rows.as_array().cloned().unwrap_or_default();
        for r in &list {
            let updated = if r["pushed_at"].is_string() {
                r["pushed_at"].clone()
            } else if r["updated_at"].is_string() {
                r["updated_at"].clone()
            } else {
                Value::Null
            };
            out.push(json!({
                "fullName": r["full_name"], "owner": r["owner"]["login"], "name": r["name"], "private": r["private"],
                "fork": r["fork"] == json!(true), "archived": r["archived"] == json!(true),
                "description": if r["description"].is_string() { r["description"].clone() } else { Value::Null },
                "updatedAt": updated,
            }));
        }
        if list.len() < 100 {
            break;
        }
    }
    let login = super::accounts::account(env, &credential.account_id)
        .and_then(|a| a["login"].as_str().map(str::to_string))
        .unwrap_or(auth.login);
    Outcome::Ok(json!({ "login": login, "repos": out }))
}

pub async fn resolve_folder(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let raw = p
        .get("path")
        .and_then(Value::as_str)
        .map(crate::js::trim)
        .unwrap_or("");
    let raw = raw
        .strip_prefix('"')
        .and_then(|r| r.strip_suffix('"'))
        .unwrap_or(raw)
        .to_string();
    let opt_bool = |k: &str| -> Result<bool, Friendly> {
        match p.get(k) {
            None | Some(Value::Null) => Ok(false),
            v => super::common::as_boolean(v, k),
        }
    };
    let register = tri!(opt_bool("register"));
    let create = tri!(opt_bool("create"));
    let home = env
        .home
        .clone()
        .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("/"));
    let expanded = match raw.strip_prefix('~') {
        Some(rest) => format!("{}{rest}", home.display()),
        None => raw.clone(),
    };
    let invalid = |m: &str| Outcome::Err(err("invalid-path", "Invalid Folder", m, vec![]));
    if !raw.is_empty() && !Path::new(&expanded).is_absolute() {
        return invalid("Enter a full folder path, e.g. C:\\Workspace\\github-repo.");
    }
    let target = if expanded.is_empty() {
        home.ancestors()
            .last()
            .map(|r| r.display().to_string())
            .unwrap_or_else(|| "/".into())
    } else {
        super::repo_ops::resolve_path(&expanded)
    };
    if target.contains(['\0', '\r', '\n']) || target.encode_utf16().count() > 1024 {
        return invalid("The folder path contains invalid characters.");
    }
    let mut meta = std::fs::metadata(&target).ok();
    if meta.is_none() && register && create {
        let _ = std::fs::create_dir_all(&target);
        meta = std::fs::metadata(&target).ok();
    }
    let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
    let selection = if register && is_dir {
        Some(super::picks::register(env, &target, "clone-parent").await)
    } else {
        None
    };
    Outcome::Ok(
        json!({ "path": target, "exists": meta.is_some(), "isDirectory": is_dir, "selectionId": selection }),
    )
}

pub async fn start(payload: &Value, env: &Env) -> Outcome {
    let o = tri!(as_object(payload));
    let i = tri!(super::common::as_object_named(o.get("input"), "input"));
    let parent = tri!(super::picks::consume(
        i.get("selectionId"),
        &["clone-parent"]
    ));
    let folder_in = if super::common::truthy(i.get("folderName")) {
        tri!(super::repo_ops::as_folder_name(i.get("folderName")))
    } else {
        String::new()
    };
    let repository = tri!(as_line(
        i.get("repository"),
        "Repository",
        StrOpts {
            max: 2048,
            ..Default::default()
        }
    ));
    let account_id = if super::common::truthy(i.get("accountId")) {
        Some(tri!(as_id(i.get("accountId"), "accountId")))
    } else {
        None
    };
    let (url, owner, repo_name) = tri!(normalize_clone_target(&repository));
    let folder_src = if folder_in.is_empty() {
        repo_name.clone().unwrap_or_default()
    } else {
        folder_in
    };
    let folder = tri!(super::repo_ops::as_folder_name(Some(&json!(folder_src))));
    let dest = Path::new(&parent).join(&folder).display().to_string();
    if Path::new(&dest).exists() {
        return Outcome::Err(err(
            "already-exists",
            "Folder Already Exists",
            format!("{dest} already exists. Choose another folder name."),
            vec![],
        ));
    }
    let account = account_id
        .as_deref()
        .and_then(|a| super::accounts::account(env, a));
    if account_id.is_some() && account.is_none() {
        return Outcome::Err(Friendly::invalid("Unknown GitHub account"));
    }
    let login = account
        .as_ref()
        .and_then(|a| a["login"].as_str().map(str::to_string));
    let id = {
        use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
        let mut b = [0u8; 12];
        let _ = getrandom::getrandom(&mut b);
        URL_SAFE_NO_PAD.encode(b)
    };
    let repository_label = match (&owner, &repo_name) {
        (Some(o), Some(r)) => format!("{o}/{r}"),
        _ => url.clone(),
    };
    let state = json!({
        "workflowId": id,
        "phase": "awaiting-auth",
        "steps": STEPS.iter().map(|(sid, label)| json!({ "id": sid, "label": label, "status": "pending" })).collect::<Vec<_>>(),
        "progress": null,
        "summary": {
            "repository": repository_label,
            "owner": owner,
            "account": login,
            "destination": dest,
            "authentication": match &login { Some(l) => format!("GitHub account {l}"), None => "Chosen in the next step".into() },
        },
        "repo": null,
        "leftoverFolder": null,
    });
    let flow = Flow {
        url,
        owner,
        repo_name,
        parent,
        folder,
        dest,
        account_id: account
            .as_ref()
            .and_then(|a| a["id"].as_str().map(str::to_string)),
        git: None,
        cancel: None,
        state: state.clone(),
    };
    FLOWS.lock().unwrap().insert(id, flow);
    Outcome::Ok(emit(env, &state))
}

/// Signs in with the selected account (and checks access over the API), or another method.
#[allow(clippy::result_large_err)]
async fn sign_in(
    env: &Env,
    id: &str,
    p: &serde_json::Map<String, Value>,
) -> Result<(), (&'static str, Friendly)> {
    let (url, owner, repo_name, account_id) = with_flow(id, |f| {
        (
            f.url.clone(),
            f.owner.clone(),
            f.repo_name.clone(),
            f.account_id.clone(),
        )
    })
    .map_err(|e| ("authenticate", e))?;
    let credential = if super::common::truthy(p.get("credential")) {
        Some(parse_account_credential(p.get("credential")).map_err(|e| ("authenticate", e))?)
    } else {
        None
    };
    let other = if credential.is_none() && super::common::truthy(p.get("auth")) {
        Some(super::auth::parse_auth_input(p.get("auth")).map_err(|e| ("authenticate", e))?)
    } else {
        None
    };
    if let Some(c) = credential {
        if Some(&c.account_id) != account_id.as_ref() {
            return Err((
                "authenticate",
                err(
                    "account-mismatch",
                    "Wrong Account",
                    "Authenticate the account selected for this clone.",
                    vec![],
                ),
            ));
        }
        let auth = authenticate_account(env, &c)
            .await
            .map_err(|e| ("authenticate", e))?;
        let parsed = super::auth::parse(&url);
        let (transport, prefix) = match parsed.as_ref().and_then(|x| x.http_prefix.clone()) {
            Some(pre) => (None, pre),
            None => match parsed
                .as_ref()
                .filter(|x| x.protocol == "ssh" && x.is_git_hub)
            {
                Some(x) if x.host.is_some() && x.owner.is_some() && x.repo.is_some() => {
                    let h = x.host.clone().unwrap();
                    (
                        Some(format!(
                            "https://{h}/{}/{}.git",
                            x.owner.as_ref().unwrap(),
                            x.repo.as_ref().unwrap()
                        )),
                        format!("https://{h}/"),
                    )
                }
                _ => {
                    return Err((
                        "authenticate",
                        err(
                            "auth-not-applicable",
                            "Not a GitHub Repository",
                            "GitHub account authentication works for GitHub repositories only.",
                            vec![],
                        ),
                    ))
                }
            },
        };
        let login = super::accounts::account(env, &c.account_id)
            .and_then(|a| a["login"].as_str().map(str::to_string))
            .unwrap_or_else(|| auth.login.clone());
        let (genv, secrets) = basic_env(&login, &auth.token, &prefix);
        let vlogin = auth.verified["login"]
            .as_str()
            .unwrap_or(&auth.login)
            .to_string();
        let state = with_flow(id, |f| {
            f.git = Some(GitAuth {
                env: genv,
                secrets,
                transport_url: transport,
                bridge: None,
            });
            let s = step(&mut f.state, "authenticate");
            s["status"] = json!("done");
            s["detail"] = json!(format!("Signed in as {vlogin}"));
            f.state["summary"]["authentication"] = json!(format!("GitHub account {login}"));
            step(&mut f.state, "verify-access")["status"] = json!("running");
            f.state.clone()
        })
        .map_err(|e| ("authenticate", e))?;
        emit(env, &state);
        // Access is checked with the API before anything is downloaded.
        let (Some(o), Some(r)) = (owner, repo_name) else {
            return Err((
                "verify-access",
                err(
                    "invalid-url",
                    "Unknown Repository",
                    "Could not determine owner/repository from the URL.",
                    vec![],
                ),
            ));
        };
        let gh = crate::github::service::Service::new(&auth.api_base, env.github_ca.as_deref());
        let path = format!(
            "/repos/{}/{}",
            super::github::encode_uri_component(&o),
            super::github::encode_uri_component(&r)
        );
        let info = match gh
            .request(
                "GET",
                &path,
                crate::github::service::Auth::Token(&auth.token),
                None,
            )
            .await
        {
            Ok((v, _)) => Some(v),
            Err(e) if e.status == 404 => None,
            Err(e) => {
                return Err((
                    "verify-access",
                    crate::github::service::to_app_error(
                        &e,
                        crate::github::service::Stage::Repositories,
                        Some((&o, &r)),
                    ),
                ))
            }
        };
        let Some(info) = info else {
            let mut f = err(
                "repo-not-found",
                "Repository Not Found",
                format!("{o}/{r} does not exist, or {login} has no access to it."),
                vec!["review-auth"],
            );
            f.extra.insert(
                "reasons".into(),
                json!([
                    "Check the owner and repository name",
                    format!("Make sure {login} has access"),
                    "Fine-grained tokens must include this repository"
                ]),
            );
            return Err(("verify-access", f));
        };
        let detail = format!(
            "{} ({}) — read access verified",
            info["full_name"].as_str().unwrap_or(""),
            if info["private"] == json!(true) {
                "private"
            } else {
                "public"
            }
        );
        with_flow(id, |f| {
            let a = step(&mut f.state, "verify-access");
            a["status"] = json!("done");
            a["detail"] = json!(detail);
        })
        .map_err(|e| ("verify-access", e))?;
        Ok(())
    } else if let Some(method) = other {
        let mut auth = p.get("auth").cloned().unwrap_or(Value::Null);
        // A clone never saves credentials for a repository that does not exist yet.
        if method == "pat" {
            auth["saveForRepo"] = json!(false);
        }
        if method == "github-app" {
            auth["saveKeyForRepo"] = json!(false);
        }
        let r = super::auth::ask(
            env,
            json!({ "op": "resolveClone", "remoteUrl": url, "auth": auth }),
        )
        .await
        .map_err(|e| ("authenticate", e))?;
        let strings = |k: &str| -> Vec<String> {
            r[k].as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        };
        let genv: Vec<(String, String)> = r["env"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, x)| (k.clone(), x.as_str().unwrap_or("").to_string()))
            .collect();
        let description = r["description"].as_str().unwrap_or("").to_string();
        let bridge = super::auth::Resolved::from_bridge(&r);
        with_flow(id, |f| {
            f.git = Some(GitAuth {
                env: genv,
                secrets: strings("secrets"),
                transport_url: r["transportUrl"].as_str().map(str::to_string),
                bridge: Some(bridge),
            });
            let s = step(&mut f.state, "authenticate");
            s["status"] = json!("done");
            s["detail"] = json!(description);
            f.state["summary"]["authentication"] = json!(description);
            let a = step(&mut f.state, "verify-access");
            a["status"] = json!("skipped");
            a["detail"] = json!("Checked by the server while cloning");
        })
        .map_err(|e| ("authenticate", e))?;
        Ok(())
    } else {
        Err((
            "authenticate",
            Friendly::invalid("Choose how to authenticate"),
        ))
    }
}

pub async fn authenticate(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let id = tri!(as_id(p.get("workflowId"), "workflowId"));
    let prior = tri!(with_flow(&id, |f| {
        let s = step(&mut f.state, "authenticate");
        s["status"] = json!("running");
        if let Some(o) = s.as_object_mut() {
            o.remove("error");
        }
        f.state["phase"] = json!("running");
        (f.state.clone(), f.git.take())
    }));
    emit(env, &prior.0);
    release(env, prior.1).await;
    if let Err((which, e)) = sign_in(env, &id, p).await {
        let (state, git) = tri!(with_flow(&id, |f| {
            // The step that was running when it failed.
            let target = if step(&mut f.state, "authenticate")["status"] == "running" {
                "authenticate"
            } else {
                which
            };
            let label = label_of(&f.state, target);
            let mut fe = e.clone();
            if fe.code == "unexpected" {
                fe.title = format!("{label} Failed");
            }
            let s = step(&mut f.state, target);
            s["status"] = json!("failed");
            s["error"] = friendly_value(&fe);
            f.state["phase"] = json!("awaiting-auth");
            (f.state.clone(), f.git.take())
        }));
        release(env, git).await;
        return Outcome::Ok(emit(env, &state));
    }
    run_clone(env, &id).await;
    // Done: the full repository summary goes in, and the flow is finished.
    let done = tri!(with_flow(&id, |f| f.state.clone()));
    if done["phase"] == "done" {
        if let Some(rid) = done["repo"]["id"].as_str() {
            if let Some(rec) = crate::stores::repos::get(&env.user_data, rid) {
                let summary = super::repos::summarize(env, &rec).await;
                let state = tri!(with_flow(&id, |f| {
                    f.state["repo"] = summary;
                    f.state.clone()
                }));
                FLOWS.lock().unwrap().remove(&id);
                return Outcome::Ok(emit(env, &state));
            }
        }
    }
    Outcome::Ok(emit(env, &done))
}

async fn run_clone(env: &Env, id: &str) {
    let cancel = Arc::new(tokio::sync::Notify::new());
    let Ok((state, parent, url, folder, dest, genv, secrets, transport)) = with_flow(id, |f| {
        let c = step(&mut f.state, "clone");
        c["status"] = json!("running");
        if let Some(o) = c.as_object_mut() {
            o.remove("error");
        }
        f.state["phase"] = json!("running");
        f.cancel = Some(cancel.clone());
        let g = f.git.as_ref();
        (
            f.state.clone(),
            f.parent.clone(),
            f.url.clone(),
            f.folder.clone(),
            f.dest.clone(),
            g.map(|g| g.env.clone()).unwrap_or_default(),
            g.map(|g| g.secrets.clone()).unwrap_or_default(),
            g.and_then(|g| g.transport_url.clone()),
        )
    }) else {
        return;
    };
    emit(env, &state);
    let result: Result<(), Value> = async {
        for u in [Some(url.as_str()), transport.as_deref()]
            .into_iter()
            .flatten()
        {
            if let Err(reason) = crate::git::push::validate_remote_url(u) {
                return Err(err("invalid-url", "Invalid Remote URL", reason, vec![]).to_json());
            }
        }
        let progress_re = Regex::new(r"^(?:remote: )?([A-Za-z][A-Za-z ]+):\s+(\d{1,3})%").unwrap();
        let last = Mutex::new(std::time::Instant::now() - std::time::Duration::from_secs(1));
        let on_progress = |line: String| {
            let percent = progress_re
                .captures(&line)
                .and_then(|m| m[2].parse::<u32>().ok());
            let text = line.strip_prefix("remote: ").unwrap_or(&line).to_string();
            let snap = with_flow(id, |f| {
                f.state["progress"] = json!({ "text": text, "percent": percent });
                f.state.clone()
            });
            let mut l = last.lock().unwrap();
            if l.elapsed().as_millis() > 120 {
                *l = std::time::Instant::now();
                if let Ok(s) = snap {
                    emit(env, &s);
                }
            }
        };
        let opts = RunOpts {
            env: genv,
            secrets,
            timeout: Some(std::time::Duration::from_secs(10 * 60)),
            ..Default::default()
        };
        let source = transport.clone().unwrap_or_else(|| url.clone());
        run_git_streaming(
            Path::new(&parent),
            &[
                "clone",
                "--progress",
                "--no-recurse-submodules",
                "--",
                &source,
                &folder,
            ],
            opts,
            &on_progress,
            &cancel,
        )
        .await
        .map_err(|e| crate::git::errors::friendly_from_git_error("Clone", &e))?;
        if transport.is_some() {
            run_git(
                Path::new(&dest),
                &["remote", "set-url", "--", "origin", &url],
                RunOpts::default(),
            )
            .await
            .map_err(|e| crate::git::errors::friendly_from_git_error("Clone", &e))?;
        }
        Ok(())
    }
    .await;
    let cancelled =
        Arc::strong_count(&cancel) > 0 && with_flow(id, |f| f.cancel.is_none()).unwrap_or(false);
    let git = with_flow(id, |f| {
        f.cancel = None;
        f.git.take()
    })
    .ok()
    .flatten();
    // The credential leaves memory right after the network operation.
    release(env, git).await;
    if let Err(e) = result {
        let Ok((summary, state)) = with_flow(id, |f| {
            let c = step(&mut f.state, "clone");
            c["status"] = json!("failed");
            c["error"] = if cancelled {
                json!({ "code": "cancelled", "title": "Clone Cancelled", "message": "The clone was stopped.", "reasons": [], "actions": [] })
            } else {
                e
            };
            f.state["phase"] = json!(if cancelled { "cancelled" } else { "failed" });
            f.state["progress"] = Value::Null;
            if Path::new(&f.dest).exists() {
                f.state["leftoverFolder"] = json!(f.dest);
            }
            (
                format!(
                    "{} using {}",
                    f.state["summary"]["repository"].as_str().unwrap_or(""),
                    f.state["summary"]["authentication"].as_str().unwrap_or("")
                ),
                f.state.clone(),
            )
        }) else {
            return;
        };
        let _ = state;
        log_operation(
            env,
            None,
            None,
            "Clone",
            if cancelled { "CANCELLED" } else { "FAILED" },
            summary,
        );
        return;
    }
    let _ = with_flow(id, |f| {
        let c = step(&mut f.state, "clone");
        c["status"] = json!("done");
        c["detail"] = json!(format!("Cloned into {}", f.dest));
        f.state["progress"] = Value::Null;
        step(&mut f.state, "verify")["status"] = json!("running");
        emit(env, &f.state);
    });
    let g = crate::git::service::GitService::new(&dest, false);
    match g.status().await {
        Ok(st) => {
            let s = &st.status;
            let clean = s.unstaged.len() + s.untracked.len() == 0;
            let detail = format!(
                "Branch {} · working tree {}",
                s.branch.as_deref().unwrap_or("detached"),
                if clean { "clean" } else { "has changes" }
            );
            let _ = with_flow(id, |f| {
                let v = step(&mut f.state, "verify");
                v["status"] = json!("done");
                v["detail"] = json!(detail);
            });
        }
        Err(e) => {
            let _ = with_flow(id, |f| {
                let v = step(&mut f.state, "verify");
                v["status"] = json!("failed");
                v["error"] = crate::git::errors::friendly_from_git_error("Verify", &e);
                f.state["phase"] = json!("failed");
            });
            return;
        }
    }
    let real = super::common::real_path(&dest).unwrap_or(dest);
    let rec = crate::stores::repos::add(&env.user_data, &real);
    let rid = rec["id"].as_str().unwrap_or("").to_string();
    let account = with_flow(id, |f| f.account_id.clone()).ok().flatten();
    if let Some(a) = account {
        crate::stores::repos::update_settings(
            &env.user_data,
            &rid,
            &[("accountId", Some(json!(a)))],
        );
    }
    let name = rec["name"].as_str().unwrap_or("").to_string();
    let summary = with_flow(id, |f| {
        let a = step(&mut f.state, "add");
        a["status"] = json!("done");
        a["detail"] = json!(format!("{name} added"));
        f.state["phase"] = json!("done");
        f.state["repo"] = json!({ "id": rid });
        format!(
            "{} using {}",
            f.state["summary"]["repository"].as_str().unwrap_or(""),
            f.state["summary"]["authentication"].as_str().unwrap_or("")
        )
    })
    .unwrap_or_default();
    log_operation(env, Some(&rid), Some(&name), "Clone", "SUCCESS", summary);
}

pub async fn cancel(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let id = tri!(as_id(p.get("workflowId"), "workflowId"));
    let (state, git) = tri!(with_flow(&id, |f| match f.cancel.take() {
        Some(c) => {
            c.notify_one();
            (f.state.clone(), None)
        }
        None => {
            f.state["phase"] = json!("cancelled");
            (f.state.clone(), f.git.take())
        }
    }));
    release(env, git).await;
    Outcome::Ok(emit(env, &state))
}

pub async fn remove_leftover(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    tri!(as_confirmed(p.get("confirmed")));
    let id = tri!(as_id(p.get("workflowId"), "workflowId"));
    let state = tri!(with_flow(&id, |f| {
        if f.state["leftoverFolder"].is_null() || f.state["phase"] == "done" {
            return Err(Friendly::invalid(
                "There is no incomplete clone folder to remove",
            ));
        }
        // Only the exact folder this clone created (it did not exist when the clone started).
        let _ = std::fs::remove_dir_all(&f.dest);
        f.state["leftoverFolder"] = Value::Null;
        Ok(f.state.clone())
    }));
    Outcome::Ok(emit(env, &tri!(state)))
}
