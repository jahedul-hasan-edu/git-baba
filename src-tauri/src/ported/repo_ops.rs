//! Repository list changes and sign-in descriptions (src/main/ipc/handlers.ts `repo:*`,
//! extraHandlers.ts `repo:setAccount`).

use super::auth::describe_auth_options;
use super::common::{
    as_boolean, as_branch_name, as_enum, as_id, as_line, as_object, git_repo, log_operation,
    record_operation, repo, Friendly, Outcome, Repo, StrOpts,
};
use super::Env;
use crate::git::runner::{run_git, RunOpts};
use crate::git::service::GitService;
use crate::stores::repos;
use serde_json::{json, Value};
use std::path::Path;

macro_rules! try_out {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(f) => return Outcome::Err(f),
        }
    };
}

fn app_err(code: &'static str, title: &str, message: impl Into<String>) -> Friendly {
    Friendly {
        code,
        title: title.into(),
        message: message.into(),
        ..Default::default()
    }
}

/// `asFolderName` (src/main/util/validate.ts).
pub(super) fn as_folder_name(v: Option<&Value>) -> Result<String, Friendly> {
    let v = as_line(
        v,
        "folder name",
        StrOpts {
            max: 128,
            ..Default::default()
        },
    )?;
    let bad_char = v.chars().any(|c| "<>:\"/\\|?*".contains(c));
    if v == "."
        || v == ".."
        || bad_char
        || v.starts_with('-')
        || v.ends_with('.')
        || v.ends_with(' ')
    {
        return Err(Friendly::invalid(format!(
            "\"{v}\" is not a valid folder name"
        )));
    }
    let reserved = regex::Regex::new(r"(?i)^(con|prn|aux|nul|com\d|lpt\d)(\..*)?$").unwrap();
    if reserved.is_match(&v) {
        return Err(Friendly::invalid(format!(
            "\"{v}\" is a reserved name on Windows"
        )));
    }
    Ok(v)
}

/// `path.resolve` of git's forward-slash path.
fn native(p: &str) -> String {
    if cfg!(windows) {
        p.replace('/', "\\")
    } else {
        p.to_string()
    }
}

/// `GitService.findTopLevel(dir)`.
pub(super) async fn find_top_level(dir: &str) -> Result<Option<String>, Outcome> {
    if !Path::new(dir).is_dir() {
        return Ok(None);
    }
    match run_git(
        Path::new(dir),
        &["rev-parse", "--show-toplevel"],
        RunOpts::default(),
    )
    .await
    {
        Ok(out) => Ok(Some(native(crate::js::trim(&out)))),
        Err(e) => {
            let text = format!("{} {}", e.stderr, e.message);
            let low = text.to_lowercase();
            if low.contains("dubious ownership") || low.contains("safe.directory") {
                return Err(Outcome::Error(crate::git::errors::friendly_from_git_error(
                    "Open Repository",
                    &e,
                )));
            }
            if low.contains("must be run in a work tree") {
                return Err(Outcome::Err(app_err(
                    "bare-repo",
                    "Repository Without Working Files",
                    format!("{dir} is a bare repository or the .git folder itself, so there are no files to work on. Choose the project folder that contains .git, or clone this repository into a new folder."),
                )));
            }
            Ok(None)
        }
    }
}

/// `addRepoAt(dir)`: the repository at (or above) `dir`, added to the list.
async fn add_repo_at(env: &Env, dir: &str) -> Result<Value, Outcome> {
    let Some(top) = find_top_level(dir).await? else {
        return Err(Outcome::Err(app_err(
            "not-a-repo",
            "Not a Git Repository",
            format!("{dir} is not inside a Git repository. Use \"Create Repository\" to initialise one."),
        )));
    };
    let real = super::common::real_path(&top).unwrap_or(top);
    Ok(repos::add(&env.user_data, &real))
}

fn log_for(env: &Env, rec: &Value, operation: &str, summary: String) {
    log_operation(
        env,
        rec["id"].as_str(),
        rec["name"].as_str(),
        operation,
        "SUCCESS",
        summary,
    );
}

pub async fn add_existing(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let dir = try_out!(super::picks::consume(p.get("selectionId"), &["open"]));
    let rec = match add_repo_at(env, &dir).await {
        Ok(r) => r,
        Err(o) => return o,
    };
    let summary = super::repos::summarize(env, &rec).await;
    log_for(
        env,
        &rec,
        "Add repository",
        summary["path"].as_str().unwrap_or("").to_string(),
    );
    Outcome::Ok(summary)
}

pub async fn relocate(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let r = try_out!(repo(&env.user_data, p.get("repoId")));
    let dir = try_out!(super::picks::consume(p.get("selectionId"), &["open"]));
    let top = match find_top_level(&dir).await {
        Ok(Some(t)) => t,
        Ok(None) => {
            return Outcome::Err(app_err(
                "not-a-repo",
                "Not a Git Repository",
                format!("{dir} is not inside a Git repository."),
            ))
        }
        Err(o) => return o,
    };
    let real = super::common::real_path(&top).unwrap_or(top);
    if let Some(other) = repos::find_by_path(&env.user_data, &real) {
        if other["id"].as_str() != Some(r.id.as_str()) {
            return Outcome::Err(app_err(
                "already-added",
                "Already Added",
                format!(
                    "{real} is already in the app as {}.",
                    other["name"].as_str().unwrap_or("")
                ),
            ));
        }
    }
    let updated = repos::update(&env.user_data, &r.id, |o| {
        o.insert("path".into(), json!(real));
        true
    })
    .unwrap_or(Value::Null);
    let summary = super::repos::summarize(env, &updated).await;
    log_for(env, &updated, "Locate repository", real);
    Outcome::Ok(summary)
}

pub async fn create(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let parent = try_out!(super::picks::consume(
        p.get("selectionId"),
        &["create", "open"]
    ));
    let folder = if super::common::truthy(p.get("folderName")) {
        Some(try_out!(as_folder_name(p.get("folderName"))))
    } else {
        None
    };
    let branch = try_out!(as_branch_name(p.get("initialBranch"), "initial branch"));
    let dir = match &folder {
        Some(f) => Path::new(&parent).join(f).display().to_string(),
        None => parent,
    };
    if Path::new(&dir).join(".git").exists() {
        return Outcome::Err(app_err(
            "already-repo",
            "Already a Repository",
            format!("{dir} already contains a Git repository. Use \"Open Existing\" instead."),
        ));
    }
    if !crate::git::branches::is_valid_branch_name(&branch) {
        return Outcome::Err(app_err(
            "invalid-branch",
            "Invalid Branch Name",
            format!("\"{branch}\" is not a valid branch name."),
        ));
    }
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return Outcome::Err(super::common::unexpected("repo:create", &e.to_string()));
    }
    let arg = format!("--initial-branch={branch}");
    if let Err(e) = run_git(Path::new(&dir), &["init", &arg], RunOpts::default()).await {
        return Outcome::Git(e);
    }
    let rec = match add_repo_at(env, &dir).await {
        Ok(r) => r,
        Err(o) => return o,
    };
    let summary = super::repos::summarize(env, &rec).await;
    log_for(env, &rec, "Init", format!("git init ({branch}) in {dir}"));
    Outcome::Ok(summary)
}

pub async fn remove(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let r = try_out!(repo(&env.user_data, p.get("repoId")));
    let mut remote_missing = false;
    // A repository with a network remote can only be removed after the user proves access to it.
    if Path::new(&r.path).exists() {
        let g = GitService::new(&r.path, false);
        let st = g.status().await.ok();
        let remote = match &st {
            Some(s) => super::push::primary_remote(&g, s.status.upstream.as_deref())
                .await
                .ok()
                .flatten(),
            None => None,
        };
        if let Some((rname, url)) =
            remote.filter(|(_, u)| super::auth::parse(u).map(|x| x.protocol) != Some("local"))
        {
            if p.get("auth").is_none() {
                return Outcome::Err(Friendly {
                    code: "auth-required",
                    title: "Authentication Required".into(),
                    message: format!(
                        "Verify your credentials for {} before removing it.",
                        r.name.as_deref().unwrap_or("")
                    ),
                    actions: vec!["review-auth"],
                    ..Default::default()
                });
            }
            let method = try_out!(super::auth::parse_auth_input(p.get("auth")));
            let ssh_configured = method == "ssh" && g.get_config("core.sshCommand").await.is_some();
            let auth_value = p.get("auth").cloned().unwrap_or(Value::Null);
            let mut res = try_out!(
                super::auth::resolve(
                    env,
                    &r,
                    &url,
                    &auth_value,
                    &method,
                    "fetch",
                    "Verify credentials",
                    ssh_configured
                )
                .await
            );
            let branch = st
                .as_ref()
                .and_then(|s| s.status.branch.clone())
                .unwrap_or_else(|| "main".into());
            let checked = g
                .ls_remote_branch(
                    &rname,
                    &branch,
                    res.env.clone(),
                    res.secrets.clone(),
                    res.transport_url.as_deref(),
                )
                .await;
            let description = res.description.clone();
            super::auth::cleanup(env, &mut res).await;
            if let Err(e) = checked {
                let f = match &e {
                    crate::git::history::HistoryError::App(f) => f.to_json(),
                    crate::git::history::HistoryError::Git(g) => {
                        crate::git::errors::friendly_from_git_error("Verify credentials", g)
                    }
                };
                if f["code"] == "repo-not-found" {
                    remote_missing = true;
                } else {
                    record_operation(
                        env,
                        &r,
                        "Remove repository",
                        "FAILED",
                        format!("Credential check failed using {description}"),
                    );
                    return Outcome::Error(f);
                }
            }
        }
    }
    let delete_folder = match p.get("deleteFolder") {
        None => false,
        v => try_out!(as_boolean(v, "deleteFolder")),
    };
    super::repo_secrets::forget(env, &r.id, None);
    repos::remove(&env.user_data, &r.id);
    let name = r.name.clone().unwrap_or_default();
    let mut folder_deleted = false;
    if delete_folder && Path::new(&r.path).exists() {
        // The Recycle Bin / Trash (recoverable), never a permanent delete.
        match env.host_call("shell.trashItem", &[json!(r.path)]).await {
            Ok(_) => folder_deleted = true,
            Err(e) => {
                log_operation(env, None, None, "Remove repository", "WARNING", format!("{name} removed from the app, but its folder could not be moved to the trash: {e}"));
                return Outcome::Ok(
                    json!({ "remoteMissing": remote_missing, "folderDeleted": false }),
                );
            }
        }
    }
    log_operation(
        env,
        None,
        None,
        "Remove repository",
        "SUCCESS",
        format!(
            "{name} removed from the app{}{}",
            if folder_deleted {
                " and its folder moved to the trash"
            } else {
                " (files untouched)"
            },
            if remote_missing {
                " — its remote no longer exists"
            } else {
                ""
            }
        ),
    );
    Outcome::Ok(json!({ "remoteMissing": remote_missing, "folderDeleted": folder_deleted }))
}

pub async fn duplicate(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let r = try_out!(repo(&env.user_data, p.get("repoId")));
    let name = try_out!(as_folder_name(p.get("name")));
    let parent = Path::new(&r.path)
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let target = parent.join(&name);
    let target_s = target.display().to_string();
    if target.exists() {
        return Outcome::Err(app_err(
            "folder-exists",
            "Folder Already Exists",
            format!("{target_s} already exists. Choose another name."),
        ));
    }
    let (_, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let st = match g.status().await {
        Ok(s) => s,
        Err(e) => return Outcome::Git(e),
    };
    let remote = match super::push::primary_remote(&g, st.status.upstream.as_deref()).await {
        Ok(r) => r,
        Err(e) => return Outcome::Git(e),
    };
    // Local clone: full history and branches, no network, no hooks, independent object store.
    let long = RunOpts {
        timeout: Some(std::time::Duration::from_secs(600)),
        ..Default::default()
    };
    if let Err(e) = run_git(
        &parent,
        &[
            "clone",
            "--no-hardlinks",
            "--no-recurse-submodules",
            "--",
            &r.path,
            &name,
        ],
        long,
    )
    .await
    {
        return Outcome::Git(e);
    }
    let fixed = match &remote {
        Some((_, url)) => {
            run_git(
                &target,
                &["remote", "set-url", "--", "origin", url],
                RunOpts::default(),
            )
            .await
        }
        None => run_git(&target, &["remote", "remove", "origin"], RunOpts::default()).await,
    };
    if let Err(e) = fixed {
        return Outcome::Git(e);
    }
    let rec = match add_repo_at(env, &target_s).await {
        Ok(r) => r,
        Err(o) => return o,
    };
    let id = rec["id"].as_str().unwrap_or("").to_string();
    if let Some(a) = r.settings.get("accountId").filter(|v| !v.is_null()) {
        repos::update_settings(&env.user_data, &id, &[("accountId", Some(a.clone()))]);
    }
    let latest = repos::get(&env.user_data, &id).unwrap_or(rec);
    log_for(
        env,
        &latest,
        "Duplicate repository",
        format!("{} → {target_s}", r.name.as_deref().unwrap_or("")),
    );
    Outcome::Ok(super::repos::summarize(env, &latest).await)
}

pub async fn set_account(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let r = try_out!(repo(&env.user_data, p.get("repoId")));
    let account = match p.get("accountId") {
        Some(Value::Null) => None,
        v => Some(try_out!(as_id(v, "accountId"))),
    };
    if let Some(a) = &account {
        if !super::accounts::all(env)
            .iter()
            .any(|x| x["id"].as_str() == Some(a.as_str()))
        {
            return Outcome::Err(Friendly::invalid("Unknown account"));
        }
    }
    let updated = repos::update_settings(
        &env.user_data,
        &r.id,
        &[("accountId", account.map(Value::String))],
    )
    .unwrap_or(Value::Null);
    Outcome::Ok(super::repos::summarize(env, &updated).await)
}

fn saved(env: &Env, r: &Repo) -> (bool, bool) {
    super::repo_secrets::status(env, &r.id)
}

pub async fn auth_options(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (r, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let purpose = try_out!(as_enum(
        p.get("purpose"),
        "purpose",
        &["push", "fetch", "pr"]
    ));
    let st = match g.status().await {
        Ok(s) => s,
        Err(e) => return Outcome::Git(e),
    };
    let remote = match super::push::primary_remote(&g, st.status.upstream.as_deref()).await {
        Ok(r) => r,
        Err(e) => return Outcome::Git(e),
    };
    let url = remote.as_ref().map(|(_, u)| u.as_str());
    let mut out = serde_json::Map::new();
    out.insert(
        "authOptions".into(),
        json!(describe_auth_options(&r, url, &purpose, saved(env, &r))),
    );
    out.insert(
        "remoteUrl".into(),
        json!(url.map(|u| crate::redact::redact_secrets(u, &[]))),
    );
    if let Some(a) = r.settings.get("githubApp").filter(|v| !v.is_null()) {
        out.insert("githubApp".into(), a.clone());
    }
    out.insert("savedSshKey".into(), super::commit::saved_ssh_key(&r));
    out.insert(
        "account".into(),
        super::accounts::repo_account(env, &r, url),
    );
    Outcome::Ok(Value::Object(out))
}

pub async fn clone_auth_options(payload: &Value, env: &Env) -> Outcome {
    let _ = env;
    let p = try_out!(as_object(payload));
    let url = try_out!(as_line(
        p.get("url"),
        "Remote URL",
        StrOpts {
            max: 2048,
            ..Default::default()
        }
    ));
    let placeholder = Repo {
        id: "pending-clone".into(),
        name: Some(String::new()),
        path: String::new(),
        run_hooks: false,
        settings: json!({ "runHooks": false, "allowSystemCredentials": true, "allowSavedCredentials": false }),
    };
    Outcome::Ok(json!(describe_auth_options(
        &placeholder,
        Some(&url),
        "clone",
        (false, false)
    )))
}

/// `remoteAuthDefault` (src/shared/authDefaults.ts).
fn remote_auth_default(
    available: &[String],
    app_linked: bool,
    preference: Option<&str>,
    ssh_remembered: bool,
    pat_saved: bool,
) -> Value {
    let has = |m: &str| available.iter().any(|a| a == m);
    let pick = |m: &str, source: &str| json!({ "method": m, "source": source });
    if available.len() == 1 {
        return pick(&available[0], "default");
    }
    if app_linked && has("github-app") {
        return pick("github-app", "github-app");
    }
    if let Some(p) = preference.filter(|p| has(p)) {
        return pick(p, "repo-setting");
    }
    if ssh_remembered && has("ssh") {
        return pick("ssh", "remembered");
    }
    if pat_saved && has("pat") {
        return pick("pat", "remembered");
    }
    if has("system") {
        return pick("system", "default");
    }
    json!({ "method": available.first(), "source": "default" })
}

pub async fn access_overview(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (r, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let st = g.status().await.ok();
    let remote =
        super::push::primary_remote(&g, st.as_ref().and_then(|s| s.status.upstream.as_deref()))
            .await
            .ok()
            .flatten();
    let parsed = remote.as_ref().and_then(|(_, u)| super::auth::parse(u));
    let (pat_saved, key_saved) = saved(env, &r);
    let available: Vec<String> = describe_auth_options(
        &r,
        remote.as_ref().map(|(_, u)| u.as_str()),
        "push",
        (pat_saved, key_saved),
    )
    .iter()
    .filter_map(|o| o["method"].as_str().map(str::to_string))
    .collect();
    let identity = g.identity().await;
    let helper = g.get_config("credential.helper").await;
    let ssh_command = g.get_config("core.sshCommand").await;
    let options = crate::git::commit::signing_options(&identity);
    let signed = options.get(1).cloned();
    let s = &r.settings;
    let truthy = |v: &Value| super::common::truthy(Some(v));
    let remote_default = remote_auth_default(
        &available,
        truthy(&s["githubApp"]),
        s["remoteAuth"].as_str(),
        truthy(&s["sshKeyPath"]),
        pat_saved,
    );
    let signed_method = signed
        .as_ref()
        .and_then(|o| o["method"].as_str().map(str::to_string));
    let commit_default = match (s["commitSigning"].as_str(), &signed_method) {
        (Some("unsigned"), _) => json!({ "method": "none", "source": "repo-setting" }),
        (Some("signed"), Some(m)) => json!({ "method": m, "source": "repo-setting" }),
        (_, Some(m)) if identity.commit_gpg_sign => json!({ "method": m, "source": "git-config" }),
        _ => json!({ "method": "none", "source": "default" }),
    };
    let remote_v = match (&remote, &parsed) {
        (Some((name, url)), Some(x)) => json!({
            "name": name, "url": crate::redact::redact_secrets(url, &[]), "protocol": x.protocol,
            "host": x.host, "owner": x.owner, "repo": x.repo, "isGitHub": x.is_git_hub,
        }),
        _ => Value::Null,
    };
    let ssh_env = std::env::var("GIT_SSH_COMMAND")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var("GIT_SSH").ok().filter(|v| !v.is_empty()));
    Outcome::Ok(json!({
        "remote": remote_v,
        "available": available,
        "detected": {
            "credentialHelper": helper, "sshCommand": ssh_command, "sshEnv": ssh_env,
            "sshKeyPath": s.get("sshKeyPath").filter(|v| !v.is_null()).cloned().unwrap_or(Value::Null),
            "patSaved": pat_saved, "githubAppKeySaved": key_saved,
        },
        "signing": {
            "name": identity.name, "email": identity.email, "signingKey": identity.signing_key,
            "gpgFormat": identity.gpg_format, "commitGpgSign": identity.commit_gpg_sign,
            "signedMethod": signed_method, "signedLabel": signed.as_ref().map(|o| o["label"].clone()),
        },
        "effective": { "remote": remote_default, "commit": commit_default },
    }))
}

/// `path.resolve(p)` for an absolute path: `.` and `..` folded, native separators, no trailing one.
pub(super) fn resolve_path(p: &str) -> String {
    use std::path::Component;
    let native = if cfg!(windows) {
        p.replace('/', "\\")
    } else {
        p.to_string()
    };
    let mut out = std::path::PathBuf::new();
    for c in Path::new(&native).components() {
        match c {
            Component::ParentDir => {
                if out.parent().is_some() {
                    out.pop();
                }
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out.display().to_string()
}
