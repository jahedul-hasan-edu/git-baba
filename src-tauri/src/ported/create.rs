//! Creating a repository (src/main/workflows/createRepo.ts and extraHandlers.ts `create:*`): an
//! explicit state machine whose steps inspect the current state first, so a retry never creates
//! duplicates and a failure stops at that step with its fixes. Live state goes out as gg:progress.

use super::common::{
    as_boolean, as_enum, as_id, as_object, as_object_named, log_operation, Friendly, Outcome,
};
use super::github::{encode_uri_component, err};
use super::github_ops::{authenticate_account, parse_account_credential};
use super::Env;
use crate::git::history::HistoryError;
use crate::git::remote_url::ParsedRemote;
use crate::git::service::GitService;
use crate::github::service::{to_app_error, Auth, Service, Stage};
use once_cell::sync::Lazy;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

macro_rules! tri {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(f) => return Outcome::Err(f),
        }
    };
}

const STEPS: [(&str, &str); 9] = [
    ("authenticate", "Authenticate GitHub"),
    ("validate-account", "Validate account"),
    ("validate-name", "Validate repository name"),
    ("create-github", "Create GitHub repository"),
    ("init-local", "Create local Git repository"),
    ("configure-remote", "Configure remote"),
    ("status-check", "Initial status check"),
    ("publish", "Publish default branch"),
    ("ready", "Ready"),
];
const GITHUB_STEPS: [&str; 5] = [
    "authenticate",
    "validate-account",
    "create-github",
    "configure-remote",
    "publish",
];
const TOKEN_TTL: Duration = Duration::from_secs(30 * 60);

#[derive(Clone)]
struct AuthData {
    token: String,
    verified: Value,
    scopes: Option<Vec<String>>,
    api_base: String,
    until: Instant,
}

struct Workflow {
    local_only: bool,
    visibility: String,
    description: Option<String>,
    local_path: String,
    account: Option<Value>,
    personal: bool,
    auth: Option<AuthData>,
    github: Option<Value>,
    candidate: Option<Value>,
    create_attempted: bool,
    created_by_us: bool,
    allow_nested: bool,
    state: Value,
}

impl Workflow {
    /// The token, while it may still be needed (dropped after 30 minutes).
    fn auth(&mut self) -> Option<AuthData> {
        if self
            .auth
            .as_ref()
            .is_some_and(|a| a.until <= Instant::now())
        {
            self.auth = None;
        }
        self.auth.clone()
    }
}

static FLOWS: Lazy<Mutex<HashMap<String, Workflow>>> = Lazy::new(Default::default);

fn missing() -> Friendly {
    err(
        "workflow-missing",
        "Workflow Not Found",
        "This repository creation is no longer active. Start again.",
        vec![],
    )
}

fn with<T>(id: &str, f: impl FnOnce(&mut Workflow) -> T) -> Result<T, Friendly> {
    FLOWS.lock().unwrap().get_mut(id).map(f).ok_or_else(missing)
}

fn emit(env: &Env, state: &Value) -> Value {
    env.emit("gg:progress", json!({ "kind": "create", "state": state }));
    state.clone()
}

fn step<'a>(state: &'a mut Value, id: &str) -> &'a mut Value {
    let steps = state["steps"].as_array_mut().expect("steps");
    let i = steps.iter().position(|s| s["id"] == id).unwrap_or(0);
    &mut steps[i]
}

fn status_of(state: &Value, id: &str) -> String {
    state["steps"]
        .as_array()
        .and_then(|a| a.iter().find(|s| s["id"] == id))
        .and_then(|s| s["status"].as_str())
        .unwrap_or("")
        .to_string()
}

/// `toRepoInfo`.
fn repo_info(r: &Value) -> Value {
    let or_null = |v: &Value| {
        if v.is_boolean() {
            v.clone()
        } else {
            Value::Null
        }
    };
    json!({
        "fullName": r["full_name"], "name": r["name"], "owner": r["owner"]["login"], "ownerType": r["owner"]["type"],
        "private": r["private"], "htmlUrl": r["html_url"], "cloneUrl": r["clone_url"], "sshUrl": r["ssh_url"],
        "canPush": or_null(&r["permissions"]["push"]), "canPull": or_null(&r["permissions"]["pull"]),
    })
}

fn fe(
    code: &'static str,
    title: &str,
    message: String,
    reasons: Vec<String>,
    actions: Vec<&'static str>,
) -> Value {
    let mut f = err(code, title, message, actions);
    f.extra.insert("reasons".into(), json!(reasons));
    f.to_json()
}

/// `fail(wf, stepId, error, fixes)`.
fn fail(wf: &mut Workflow, step_id: &str, error: Value, fixes: Value) {
    let s = step(&mut wf.state, step_id);
    s["status"] = json!("failed");
    s["error"] = error;
    wf.state["phase"] = json!("failed");
    wf.state["fixes"] = fixes;
    if wf.created_by_us
        && wf.github.is_some()
        && ["init-local", "configure-remote", "status-check"].contains(&step_id)
    {
        let full = wf
            .github
            .as_ref()
            .map(|g| g["fullName"].as_str().unwrap_or("").to_string())
            .unwrap_or_default();
        wf.state["incomplete"] = json!(format!("The GitHub repository {full} was created successfully, but the local repository could not be set up. Retrying continues the local setup — the GitHub repository will not be created again."));
    } else if step_id == "publish" {
        wf.state["incomplete"] =
            json!("The repository is created. Only its default branch is not on GitHub yet.");
    } else if status_of(&wf.state, "init-local") == "done" && step_id == "create-github" {
        wf.state["incomplete"] =
            json!("The local repository exists, but the GitHub repository could not be created.");
    }
}

pub async fn start(payload: &Value, env: &Env) -> Outcome {
    let o = tri!(as_object(payload));
    let i = tri!(as_object_named(o.get("input"), "input"));
    let local_only = tri!(as_boolean(i.get("localOnly"), "localOnly"));
    let selection = i.get("selectionId");
    tri!(as_id(selection, "selectionId"));
    let folder = if super::common::truthy(i.get("folderName")) {
        Some(tri!(super::repo_ops::as_folder_name(i.get("folderName"))))
    } else {
        None
    };
    let account_id = if local_only || !super::common::truthy(i.get("accountId")) {
        None
    } else {
        Some(tri!(as_id(i.get("accountId"), "accountId")))
    };
    let name = tri!(super::github_pr_write::as_github_name(
        i.get("name").unwrap_or(&Value::Null),
        "Repository name"
    ));
    let owner_in = if local_only {
        String::new()
    } else {
        tri!(super::github_pr_write::as_github_name(
            i.get("owner").unwrap_or(&Value::Null),
            "Owner"
        ))
    };
    let visibility = tri!(as_enum(
        i.get("visibility"),
        "visibility",
        &["private", "public"]
    ));
    let description = match i.get("description") {
        None | Some(Value::Null) => None,
        v => Some(tri!(super::common::as_string(
            v,
            "description",
            super::common::StrOpts {
                min: 0,
                max: 350,
                ..Default::default()
            }
        ))),
    };
    let parent = tri!(super::picks::consume(selection, &["create", "open"]));
    // `start(input, parent)`.
    if name.ends_with(".git") {
        return Outcome::Err(Friendly::invalid(
            "Repository name must not end with \".git\"",
        ));
    }
    let local_path = match &folder {
        Some(f) => Path::new(&parent).join(f).display().to_string(),
        None => parent,
    };
    let (mut account, mut personal, mut owner) = (None, false, owner_in.clone());
    if !local_only {
        let Some(aid) = account_id else {
            return Outcome::Err(Friendly::invalid("Select a GitHub account"));
        };
        let Some(a) = super::accounts::account(env, &aid) else {
            return Outcome::Err(err(
                "unknown-account",
                "Account Not Found",
                "Add the GitHub account first.",
                vec![],
            ));
        };
        owner = owner_in;
        personal = owner.to_lowercase() == a["login"].as_str().unwrap_or("").to_lowercase();
        account = Some(a);
    }
    let id = {
        use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
        let mut b = [0u8; 12];
        let _ = getrandom::getrandom(&mut b);
        URL_SAFE_NO_PAD.encode(b)
    };
    let steps: Vec<Value> = STEPS
        .iter()
        .map(|(sid, label)| {
            let skipped = local_only && GITHUB_STEPS.contains(sid);
            json!({ "id": sid, "label": label, "status": if skipped { "skipped" } else { "pending" } })
        })
        .collect();
    let state = json!({
        "workflowId": id,
        "phase": if local_only { "running" } else { "awaiting-auth" },
        "steps": steps,
        "summary": {
            "account": account.as_ref().map(|a| a["login"].clone()),
            "owner": owner, "name": name, "visibility": visibility, "localPath": local_path, "localOnly": local_only,
        },
        "githubUrl": null, "repoId": null, "publishedBranch": null, "incomplete": null, "fixes": [],
    });
    FLOWS.lock().unwrap().insert(
        id.clone(),
        Workflow {
            local_only,
            visibility,
            description,
            local_path,
            account,
            personal,
            auth: None,
            github: None,
            candidate: None,
            create_attempted: false,
            created_by_us: false,
            allow_nested: false,
            state: state.clone(),
        },
    );
    let snap = emit(env, &state);
    if local_only {
        // Runs in the background; the window learns it finished from the event.
        let env2 = env.clone();
        tokio::spawn(async move { run(&env2, &id).await });
    }
    Outcome::Ok(snap)
}

pub async fn authenticate(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let id = tri!(as_id(p.get("workflowId"), "workflowId"));
    let credential = tri!(parse_account_credential(p.get("credential")));
    let account = tri!(with(&id, |w| w.account.clone()));
    if account.as_ref().and_then(|a| a["id"].as_str()) != Some(credential.account_id.as_str()) {
        let who = account
            .as_ref()
            .and_then(|a| a["login"].as_str())
            .unwrap_or("another account")
            .to_string();
        return Outcome::Err(err(
            "account-mismatch",
            "Wrong Account",
            format!("This repository is being created with {who}. Authenticate that account."),
            vec![],
        ));
    }
    let snap = tri!(with(&id, |w| {
        let s = step(&mut w.state, "authenticate");
        s["status"] = json!("running");
        if let Some(o) = s.as_object_mut() {
            o.remove("error");
        }
        w.state["phase"] = json!("running");
        w.auth = None;
        w.state.clone()
    }));
    emit(env, &snap);
    match authenticate_account(env, &credential).await {
        Ok(a) => {
            let scopes_text = super::account_ops::describe_scopes(&a.scopes);
            let login = a.verified["login"].as_str().unwrap_or(&a.login).to_string();
            tri!(with(&id, |w| {
                w.auth = Some(AuthData {
                    token: a.token.clone(),
                    verified: a.verified.clone(),
                    scopes: a.scopes.clone(),
                    api_base: a.api_base.clone(),
                    until: Instant::now() + TOKEN_TTL,
                });
                let s = step(&mut w.state, "authenticate");
                s["status"] = json!("done");
                s["detail"] = json!(format!("Signed in as {login} ({scopes_text})"));
            }));
        }
        Err(e) => {
            let mut e = e;
            if e.code == "unexpected" {
                e.title = "Authenticate Failed".into();
            }
            let snap = tri!(with(&id, |w| {
                fail(w, "authenticate", e.to_json(), json!([]));
                w.state["phase"] = json!("awaiting-auth");
                w.state.clone()
            }));
            return Outcome::Ok(emit(env, &snap));
        }
    }
    run(env, &id).await;
    Outcome::Ok(emit(env, &tri!(with(&id, |w| w.state.clone()))))
}

pub async fn retry(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let id = tri!(as_id(p.get("workflowId"), "workflowId"));
    let waiting = tri!(with(&id, |w| {
        let needs_github = w.state["steps"].as_array().into_iter().flatten().any(|s| {
            let sid = s["id"].as_str().unwrap_or("");
            GITHUB_STEPS.contains(&sid)
                && sid != "authenticate"
                && (s["status"] == "pending" || s["status"] == "failed")
        });
        if !w.local_only && w.auth().is_none() && needs_github {
            w.state["phase"] = json!("awaiting-auth");
            let s = step(&mut w.state, "authenticate");
            s["status"] = json!("pending");
            s["detail"] = json!(
                "Authenticate again to continue (credentials are not kept longer than needed)."
            );
            Some(w.state.clone())
        } else {
            None
        }
    }));
    if let Some(s) = waiting {
        return Outcome::Ok(emit(env, &s));
    }
    run(env, &id).await;
    Outcome::Ok(emit(env, &tri!(with(&id, |w| w.state.clone()))))
}

pub async fn fix(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let id = tri!(as_id(p.get("workflowId"), "workflowId"));
    let fix_id = tri!(as_enum(
        p.get("fixId"),
        "fix",
        &[
            "replace-remote",
            "use-existing",
            "init-nested",
            "publish-later"
        ]
    ));
    let (github, local_path, has_candidate) = tri!(with(&id, |w| (
        w.github.clone(),
        w.local_path.clone(),
        w.candidate.is_some()
    )));
    if fix_id == "replace-remote" && github.is_some() {
        let g = GitService::new(&local_path, false);
        let url = github
            .as_ref()
            .map(|g| g["cloneUrl"].as_str().unwrap_or("").to_string())
            .unwrap_or_default();
        match g.set_remote("origin", &url).await {
            Ok(()) => {}
            Err(HistoryError::App(f)) => return Outcome::Err(f),
            Err(HistoryError::Git(e)) => return Outcome::Git(e),
        }
    } else if fix_id == "use-existing" && has_candidate {
        tri!(with(&id, |w| {
            w.github = w.candidate.clone();
            let gh = w.github.clone().unwrap_or(Value::Null);
            w.state["githubUrl"] = gh["htmlUrl"].clone();
            let s = step(&mut w.state, "create-github");
            s["status"] = json!("done");
            s["detail"] = json!(format!(
                "Using the existing repository {}",
                gh["fullName"].as_str().unwrap_or("")
            ));
            let v = step(&mut w.state, "validate-name");
            v["status"] = json!("done");
            if let Some(o) = v.as_object_mut() {
                o.remove("error");
            }
        }));
    } else if fix_id == "init-nested" {
        tri!(with(&id, |w| w.allow_nested = true));
    } else if fix_id == "publish-later"
        && tri!(with(&id, |w| status_of(&w.state, "publish") == "failed"))
    {
        tri!(with(&id, |w| {
            let s = step(&mut w.state, "publish");
            s["status"] = json!("skipped");
            s["detail"] = json!("Publish it from the repository");
            if let Some(o) = s.as_object_mut() {
                o.remove("error");
            }
        }));
    } else {
        return Outcome::Err(Friendly::invalid("That fix is not available"));
    }
    tri!(with(&id, |w| w.state["fixes"] = json!([])));
    run(env, &id).await;
    Outcome::Ok(emit(env, &tri!(with(&id, |w| w.state.clone()))))
}

pub async fn cancel(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let id = tri!(as_id(p.get("workflowId"), "workflowId"));
    let snap = tri!(with(&id, |w| {
        w.auth = None;
        w.state["phase"] = json!("cancelled");
        // Nothing is deleted: explain what already exists so the user can decide.
        let mut made: Vec<String> = Vec::new();
        if w.created_by_us {
            if let Some(g) = &w.github {
                made.push(format!(
                    "GitHub repository {}",
                    g["fullName"].as_str().unwrap_or("")
                ));
            }
        }
        if status_of(&w.state, "init-local") == "done" {
            made.push(format!("local repository at {}", w.local_path));
        }
        w.state["incomplete"] = json!(if made.is_empty() {
            "Cancelled. Nothing was created.".to_string()
        } else {
            format!(
                "Cancelled. Already created and left untouched: {}.",
                made.join(" and ")
            )
        });
        w.state.clone()
    }));
    FLOWS.lock().unwrap().remove(&id);
    Outcome::Ok(emit(env, &snap))
}

/// Runs the remaining steps in order until one fails or waits for sign-in.
async fn run(env: &Env, id: &str) {
    if with(id, |w| {
        w.state["phase"] = json!("running");
        w.state["fixes"] = json!([]);
    })
    .is_err()
    {
        return;
    }
    for (sid, label) in STEPS {
        let Ok(next) = with(id, |w| {
            let st = status_of(&w.state, sid);
            if st == "done" || st == "skipped" {
                return Some(false);
            }
            if sid == "authenticate" {
                if w.auth().is_none() {
                    w.state["phase"] = json!("awaiting-auth");
                    return None;
                }
                step(&mut w.state, sid)["status"] = json!("done");
                return Some(false);
            }
            let s = step(&mut w.state, sid);
            s["status"] = json!("running");
            if let Some(o) = s.as_object_mut() {
                o.remove("error");
            }
            Some(true)
        }) else {
            return;
        };
        match next {
            None => return,
            Some(false) => continue,
            Some(true) => {}
        }
        if let Ok(s) = with(id, |w| w.state.clone()) {
            emit(env, &s);
        }
        let r = exec(env, id, sid).await;
        let snap = with(id, |w| {
            match r {
                // A step with nothing to do has said so itself.
                Ok(true) if status_of(&w.state, sid) == "skipped" => {}
                Ok(true) => step(&mut w.state, sid)["status"] = json!("done"),
                Ok(false) => {}
                Err(e) => {
                    let mut e = e;
                    if e["code"] == "unexpected" {
                        e["title"] = json!(format!("{label} Failed"));
                    }
                    fail(w, sid, e, json!([]));
                }
            }
            let st = status_of(&w.state, sid);
            (w.state.clone(), st == "done" || st == "skipped")
        });
        let Ok((s, ok)) = snap else { return };
        emit(env, &s);
        if !ok {
            return;
        }
    }
    let Ok((repo_id, summary, state)) = with(id, |w| {
        w.state["phase"] = json!("done");
        w.state["incomplete"] = Value::Null;
        w.auth = None; // the credential leaves memory as soon as the workflow completes
        let s = &w.state["summary"];
        let what = format!(
            "{}{} at {}",
            if s["localOnly"] == json!(true) {
                String::new()
            } else {
                format!("{}/", s["owner"].as_str().unwrap_or(""))
            },
            s["name"].as_str().unwrap_or(""),
            w.local_path
        );
        (
            w.state["repoId"].as_str().map(str::to_string),
            what,
            w.state.clone(),
        )
    }) else {
        return;
    };
    let rec = repo_id
        .as_deref()
        .and_then(|r| crate::stores::repos::get(&env.user_data, r));
    log_operation(
        env,
        rec.as_ref().and_then(|r| r["id"].as_str()),
        rec.as_ref().and_then(|r| r["name"].as_str()),
        "Create repository",
        "SUCCESS",
        summary,
    );
    emit(env, &state);
}

/// One step. Ok(false): the step recorded its own failure. Err: a FriendlyError value.
async fn exec(env: &Env, id: &str, sid: &str) -> Result<bool, Value> {
    let snap = with(id, |w| {
        let auth = w.auth();
        (
            w.state["summary"]["owner"]
                .as_str()
                .unwrap_or("")
                .to_string(),
            w.state["summary"]["name"]
                .as_str()
                .unwrap_or("")
                .to_string(),
            auth,
            w.personal,
            w.local_only,
            w.local_path.clone(),
            w.github.clone(),
            w.create_attempted,
            w.allow_nested,
            w.visibility.clone(),
            w.description.clone(),
            w.account.clone(),
        )
    })
    .map_err(|e| e.to_json())?;
    let (
        owner,
        name,
        auth,
        personal,
        local_only,
        local_path,
        github,
        attempted,
        allow_nested,
        visibility,
        description,
        account,
    ) = snap;
    let set = |f: &dyn Fn(&mut Workflow)| {
        let _ = with(id, |w| f(w));
    };
    let detail = |d: String| {
        let _ = with(id, |w| step(&mut w.state, sid)["detail"] = json!(d));
    };
    let gh = |a: &AuthData| Service::new(&a.api_base, env.github_ca.as_deref());
    let get_repo = |a: AuthData, o: String, n: String| async move {
        let path = format!(
            "/repos/{}/{}",
            encode_uri_component(&o),
            encode_uri_component(&n)
        );
        match gh(&a)
            .request("GET", &path, Auth::Token(&a.token), None)
            .await
        {
            Ok((v, _)) => Ok(Some(repo_info(&v))),
            Err(e) if e.status == 404 => Ok(None),
            Err(e) => Err(to_app_error(&e, Stage::Repositories, Some((&o, &n))).to_json()),
        }
    };
    match sid {
        "validate-account" => {
            let a = auth.ok_or_else(|| missing().to_json())?;
            let login = a.verified["login"].as_str().unwrap_or("").to_string();
            let mut d;
            if personal {
                d = format!("Owner {owner} is your personal account");
            } else {
                let in_orgs = a.verified["orgs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|o| o.as_str().map(str::to_lowercase) == Some(owner.to_lowercase()));
                let member = in_orgs
                    || {
                        let path =
                            format!("/user/memberships/orgs/{}", encode_uri_component(&owner));
                        matches!(gh(&a).request("GET", &path, Auth::Token(&a.token), None).await, Ok((v, _)) if v["state"] == "active")
                    };
                if !member && a.scopes.is_some() {
                    set(&|w| {
                        fail(
                            w,
                            sid,
                            fe(
                                "not-org-member",
                                "Not a Member of the Organisation",
                                format!("{login} is not an active member of \"{owner}\" (or the token lacks the read:org scope)."),
                                vec!["Check the organisation name".into(), "Accept the organisation invitation on GitHub".into(), "Add the read:org scope to the token".into()],
                                vec!["review-auth"],
                            ),
                            json!([]),
                        )
                    });
                    return Ok(false);
                }
                d = if member {
                    format!("{login} is a member of {owner}")
                } else {
                    format!("Membership of {owner} could not be read with a fine-grained token; GitHub checks it when creating")
                };
            }
            match &a.scopes {
                Some(scopes) => {
                    let can = scopes.iter().any(|s| s == "repo") || (visibility == "public" && scopes.iter().any(|s| s == "public_repo"));
                    if !can {
                        let list = if scopes.is_empty() { "none".to_string() } else { scopes.join(", ") };
                        let need = if visibility == "public" { "public_repo or repo" } else { "repo" };
                        set(&|w| {
                            fail(
                                w,
                                sid,
                                fe(
                                    "missing-scope",
                                    "Token Cannot Create Repositories",
                                    format!("This classic token has the scopes [{list}]. Creating a {visibility} repository needs \"{need}\"."),
                                    vec![],
                                    vec!["review-auth"],
                                ),
                                json!([]),
                            )
                        });
                        return Ok(false);
                    }
                    d.push_str(" · repository creation permission verified");
                }
                None => d.push_str(" · fine-grained token: needs \"Administration: write\" — verified by GitHub on creation"),
            }
            detail(d);
            Ok(true)
        }
        "validate-name" => {
            if local_only {
                detail(format!("Local folder {local_path}"));
                return Ok(true);
            }
            let a = auth.ok_or_else(|| missing().to_json())?;
            let existing = get_repo(a, owner.clone(), name.clone()).await?;
            if let (Some(ex), None) = (&existing, &github) {
                let can_use = ex["canPush"] != json!(false);
                let full = ex["fullName"].as_str().unwrap_or("").to_string();
                let private = if ex["private"] == json!(true) {
                    " (private)"
                } else {
                    ""
                };
                let exc = ex.clone();
                set(&|w| {
                    w.candidate = Some(exc.clone());
                    let fixes = if can_use {
                        json!([{ "id": "use-existing", "label": format!("Use existing {full}") }])
                    } else {
                        json!([])
                    };
                    fail(
                        w,
                        sid,
                        fe(
                            "repo-exists",
                            "Repository Already Exists",
                            format!("{full} already exists on GitHub{private}. Choose another name, or use the existing repository."),
                            vec![],
                            vec![],
                        ),
                        fixes,
                    )
                });
                return Ok(false);
            }
            detail(format!("{owner}/{name} is available"));
            Ok(true)
        }
        "create-github" => {
            let a = auth.ok_or_else(|| missing().to_json())?;
            if let Some(g) = &github {
                detail(format!(
                    "{} already exists — not created again",
                    g["fullName"].as_str().unwrap_or("")
                ));
                return Ok(true);
            }
            // A previous attempt may have succeeded even if its response was lost.
            if attempted {
                if let Some(found) = get_repo(a.clone(), owner.clone(), name.clone()).await? {
                    let full = found["fullName"].as_str().unwrap_or("").to_string();
                    set(&|w| {
                        w.github = Some(found.clone());
                        w.created_by_us = true;
                        w.state["githubUrl"] = found["htmlUrl"].clone();
                    });
                    detail(format!("{full} was created by the previous attempt"));
                    return Ok(true);
                }
            }
            set(&|w| w.create_attempted = true);
            let path = if personal {
                "/user/repos".to_string()
            } else {
                format!("/orgs/{}/repos", encode_uri_component(&owner))
            };
            let body = json!({ "name": name, "private": visibility == "private", "description": description.clone().unwrap_or_default(), "auto_init": false });
            let created = match gh(&a)
                .request("POST", &path, Auth::Token(&a.token), Some(body))
                .await
            {
                Ok((v, _)) => repo_info(&v),
                Err(e) => {
                    let lower = e.message.to_lowercase();
                    if e.status == 422 && lower.contains("name already exists") {
                        let mut f = err(
                            "repo-exists",
                            "Repository Already Exists",
                            format!("{owner}/{name} already exists on GitHub."),
                            vec![],
                        );
                        f.extra.insert("technical".into(), json!(e.details));
                        return Err(f.to_json());
                    }
                    if e.status == 403 || e.status == 404 {
                        let mut f = err(
                            "create-forbidden",
                            "Not Allowed to Create Repository",
                            if personal {
                                "The token is not allowed to create repositories for this account."
                                    .to_string()
                            } else {
                                format!("The token is not allowed to create repositories in the \"{owner}\" organisation.")
                            },
                            vec!["review-auth"],
                        );
                        f.extra.insert(
                            "reasons".into(),
                            json!([
                                "Classic token: needs the \"repo\" scope (or \"public_repo\" for public repositories)",
                                "Fine-grained token: needs \"Administration: Read and write\" for the account/organisation",
                                "The organisation does not allow members to create repositories",
                            ]),
                        );
                        f.extra.insert("technical".into(), json!(e.details));
                        return Err(f.to_json());
                    }
                    return Err(
                        to_app_error(&e, Stage::Repositories, Some((&owner, &name))).to_json()
                    );
                }
            };
            let d = format!(
                "{} ({})",
                created["fullName"].as_str().unwrap_or(""),
                if created["private"] == json!(true) {
                    "private"
                } else {
                    "public"
                }
            );
            set(&|w| {
                w.github = Some(created.clone());
                w.created_by_us = true;
                w.state["githubUrl"] = created["htmlUrl"].clone();
            });
            detail(d);
            Ok(true)
        }
        "init-local" => {
            let _ = std::fs::create_dir_all(&local_path);
            let top = super::repo_ops::find_top_level(&local_path)
                .await
                .map_err(|o| match o {
                    Outcome::Err(f) => f.to_json(),
                    Outcome::Error(v) => v,
                    _ => Value::Null,
                })?;
            let same = |a: &str, b: &str| {
                super::repo_ops::resolve_path(a).to_lowercase()
                    == super::repo_ops::resolve_path(b).to_lowercase()
            };
            if let Some(t) = &top {
                if same(t, &local_path) {
                    detail("Folder is already a Git repository — kept as is".into());
                    return Ok(true);
                }
                if !allow_nested {
                    let msg = format!("{local_path} is inside the existing repository {t}. Creating a repository inside another one is usually a mistake.");
                    set(&|w| {
                        fail(
                            w,
                            sid,
                            fe(
                                "nested-repo",
                                "Folder Is Inside Another Repository",
                                msg.clone(),
                                vec![],
                                vec![],
                            ),
                            json!([{ "id": "init-nested", "label": "Create it anyway" }]),
                        )
                    });
                    return Ok(false);
                }
            }
            crate::git::runner::run_git(
                Path::new(&local_path),
                &["init", "--initial-branch=main"],
                Default::default(),
            )
            .await
            .map_err(|e| {
                crate::git::errors::friendly_from_git_error("Create local Git repository", &e)
            })?;
            detail(format!("git init (branch main) in {local_path}"));
            Ok(true)
        }
        "configure-remote" => {
            let gh_repo = github.ok_or(Value::Null)?;
            let target = gh_repo["cloneUrl"].as_str().unwrap_or("").to_string();
            let full = gh_repo["fullName"].as_str().unwrap_or("").to_string();
            let g = GitService::new(&local_path, false);
            let remotes = g
                .remotes()
                .await
                .map_err(|e| crate::git::errors::friendly_from_git_error("Configure remote", &e))?;
            if let Some(origin) = remotes.iter().find(|r| r.name == "origin") {
                if same_repo(&origin.fetch_url, &target) {
                    detail(format!("origin already points to {full}"));
                    return Ok(true);
                }
                let fetch = origin.fetch_url.clone();
                set(&|w| {
                    fail(
                        w,
                        sid,
                        fe(
                            "remote-exists",
                            "Unable to Configure the GitHub Remote",
                            format!("The remote \"origin\" already exists and points to {fetch}."),
                            vec!["The folder was already connected to another repository".into()],
                            vec![],
                        ),
                        json!([{ "id": "replace-remote", "label": format!("Point origin to {full}") }]),
                    )
                });
                return Ok(false);
            }
            g.set_remote("origin", &target).await.map_err(|e| match e {
                HistoryError::App(f) => f.to_json(),
                HistoryError::Git(e) => {
                    crate::git::errors::friendly_from_git_error("Configure remote", &e)
                }
            })?;
            detail(format!("origin → {target}"));
            Ok(true)
        }
        "status-check" => {
            let g = GitService::new(&local_path, false);
            let st = g.status().await.map_err(|e| {
                crate::git::errors::friendly_from_git_error("Initial status check", &e)
            })?;
            let real = super::common::real_path(&local_path).unwrap_or(local_path.clone());
            let rec = crate::stores::repos::add(&env.user_data, &real);
            let rid = rec["id"].as_str().unwrap_or("").to_string();
            if let Some(a) = account.as_ref().and_then(|a| a["id"].as_str()) {
                crate::stores::repos::update_settings(
                    &env.user_data,
                    &rid,
                    &[("accountId", Some(json!(a)))],
                );
            }
            set(&|w| w.state["repoId"] = json!(rid));
            let s = &st.status;
            let changes = s.untracked.len() + s.unstaged.len() + s.staged.len();
            detail(format!(
                "Branch {} · {changes} file(s) ready to be committed · added to Git Baba",
                s.branch.as_deref().unwrap_or("main")
            ));
            Ok(true)
        }
        "publish" => {
            let a = auth.ok_or_else(|| missing().to_json())?;
            let gh_repo = github.ok_or(Value::Null)?;
            let account = account.unwrap_or(Value::Null);
            match publish(env, &a, &account, &gh_repo, &local_path).await {
                Ok(First::Published(branch)) => {
                    detail(format!("{branch} → origin/{branch}"));
                    set(&|w| w.state["publishedBranch"] = json!(branch));
                }
                Ok(First::NotNeeded(why)) => {
                    detail(why);
                    set(&|w| step(&mut w.state, sid)["status"] = json!("skipped"));
                }
                Err(e) => {
                    let e = match e {
                        HistoryError::App(f) => f.to_json(),
                        HistoryError::Git(e) => {
                            crate::git::errors::friendly_from_git_error("Publish", &e)
                        }
                    };
                    // This sign-in may not write: Retry asks for another one.
                    let refused = ["permission-denied", "auth-failed", "workflow-permission"];
                    let ask = refused.iter().any(|c| e["code"] == *c);
                    set(&|w| {
                        if ask {
                            w.auth = None;
                        }
                        let later = json!([{ "id": "publish-later", "label": "Publish later" }]);
                        fail(w, sid, e.clone(), later);
                    });
                    return Ok(false);
                }
            }
            Ok(true)
        }
        "ready" => {
            detail(if local_only {
                "Local repository created".to_string()
            } else {
                format!(
                    "Repository created{}",
                    github
                        .map(|g| format!(" — {}", g["htmlUrl"].as_str().unwrap_or("")))
                        .unwrap_or_default()
                )
            });
            Ok(true)
        }
        _ => Ok(true),
    }
}

/// How the default branch came to be on GitHub.
enum First {
    Published(String),
    /// Nothing was sent, and why.
    NotNeeded(String),
}

/// The default branch goes to the new GitHub repository, and is tracked. Without any commit it
/// starts with an empty one: files in the folder wait in Changes, so none is sent unseen. A
/// repository that has branches on GitHub already is only fetched, never pushed to.
async fn publish(
    env: &Env,
    a: &AuthData,
    account: &Value,
    gh_repo: &Value,
    local_path: &str,
) -> Result<First, HistoryError> {
    let url = gh_repo["cloneUrl"].as_str().unwrap_or("");
    let parsed = super::auth::parse(url);
    let part = |f: fn(&ParsedRemote) -> &Option<String>| {
        parsed
            .as_ref()
            .and_then(|p| f(p).clone())
            .unwrap_or_default()
    };
    let (prefix, host) = (part(|p| &p.http_prefix), part(|p| &p.host));
    let login = a.verified["login"].as_str().unwrap_or("");
    let sign_in = |token: &str| super::sign_in::basic_env(login, token, &prefix);
    let g = GitService::new(local_path, false);
    let (vars, secrets) = sign_in(&a.token);
    let there = g.remote_heads(url, vars.clone(), secrets.clone()).await?;
    let mut local = g.default_local_branch().await?;

    if let Some((first, _)) = there.branches.first() {
        let theirs = there.default.as_ref().unwrap_or(first).clone();
        let mine = match &local {
            Some(b) => g.try_rev_parse(&format!("refs/heads/{b}")).await,
            None => None,
        };
        g.fetch("origin", vars.clone(), secrets.clone(), Some(url))
            .await?;
        g.set_remote_default("origin", &theirs).await?;
        let st = g.status().await?.status;
        if let Some(b) = local {
            let same = there.branches.iter().find(|(n, _)| *n == b);
            if same.is_some() {
                g.track("origin", &b).await?;
            }
            // Sent by an attempt whose answer was lost.
            if same.is_some_and(|(_, oid)| Some(oid) == mine.as_ref()) {
                return Ok(First::Published(b));
            }
        } else if st.staged.is_empty() && !g.has_head().await {
            g.start_from_remote("origin", &theirs, vars, secrets)
                .await?;
        }
        return Ok(First::NotNeeded(format!("GitHub already has {theirs}")));
    }

    if local.is_none() && !g.has_head().await {
        let st = g.status().await?.status;
        let branch = st.branch.unwrap_or_else(|| "main".into());
        let by = super::accounts::noreply_author(account, &host);
        let who = |k: &str| by[k].as_str().unwrap_or("").to_string();
        g.first_commit(&branch, &who("name"), &who("email")).await?;
        local = Some(branch);
    }
    let Some(branch) = local else {
        return Ok(First::NotNeeded(
            "No default branch here: publish the one you want".into(),
        ));
    };
    let oid = g
        .try_rev_parse(&format!("refs/heads/{branch}"))
        .await
        .unwrap_or_default();
    let send = |(vars, secrets): (Vec<(String, String)>, Vec<String>)| {
        g.push(
            "origin",
            &oid,
            &branch,
            vars,
            secrets,
            Some(&branch),
            Some(url),
        )
    };
    let mut sent = send((vars, secrets)).await;
    if sent.as_ref().is_err_and(super::push::refused_for_workflows) {
        if let Some(wider) = super::github_ops::workflow_token(env, account).await {
            sent = send(sign_in(&wider)).await;
        }
    }
    sent?;
    g.set_remote_default("origin", &branch).await?;
    Ok(First::Published(branch))
}

/// `sameRepo(a, b)`: the same host, owner and repository.
fn same_repo(a: &str, b: &str) -> bool {
    let (Some(pa), Some(pb)) = (super::auth::parse(a), super::auth::parse(b)) else {
        return false;
    };
    pa.host.is_some()
        && pa.host == pb.host
        && pa.owner.unwrap_or_default().to_lowercase()
            == pb.owner.unwrap_or_default().to_lowercase()
        && pa.repo.unwrap_or_default().to_lowercase() == pb.repo.unwrap_or_default().to_lowercase()
}
