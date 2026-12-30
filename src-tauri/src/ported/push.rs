//! push:prepare and push:execute (src/main/ipc/handlers.ts): review what a push sends, then push
//! exactly that. Sign-in: auth.rs (the original still resolves methods that need secrets).

use super::accounts::{guard_account, repo_account};
use super::auth::{self, describe_auth_options, parse_auth_input, saved_status};
use super::common::{as_id, as_object, git_repo, record_operation, Friendly, Outcome, Repo};
use super::{confirm, Env};
use crate::git::errors::friendly_from_git_error;
use crate::git::history::HistoryError;
use crate::git::push::{analyze_report, EMPTY_TREE};
use crate::git::push_rules::parse_push_rejection;
use crate::git::runner::GitError;
use crate::git::service::GitService;
use crate::redact::redact_secrets;
use serde_json::{json, Map, Value};

macro_rules! try_out {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(f) => return Outcome::Err(f),
        }
    };
}

macro_rules! try_git {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(e) => return history_err(e.into()),
        }
    };
}

fn history_err(e: HistoryError) -> Outcome {
    match e {
        HistoryError::App(f) => Outcome::Err(f),
        HistoryError::Git(e) => Outcome::Git(e),
    }
}

fn app(
    code: &'static str,
    title: impl Into<String>,
    message: impl Into<String>,
    actions: Vec<&'static str>,
) -> Outcome {
    Outcome::Err(Friendly {
        code,
        title: title.into(),
        message: message.into(),
        actions,
        ..Default::default()
    })
}

/// `primaryRemote(git, upstream)`: the upstream's remote, else origin, else the first; its push URL.
pub(super) async fn primary_remote(
    g: &GitService,
    upstream: Option<&str>,
) -> Result<Option<(String, String)>, GitError> {
    let remotes = g.remotes().await?;
    if remotes.is_empty() {
        return Ok(None);
    }
    if let Some(up) = upstream {
        let by_upstream = remotes
            .iter()
            .filter(|r| up.starts_with(&format!("{}/", r.name)))
            .max_by_key(|r| r.name.encode_utf16().count());
        if let Some(r) = by_upstream {
            return Ok(Some((r.name.clone(), r.push_url.clone())));
        }
    }
    let r = remotes
        .iter()
        .find(|r| r.name == "origin")
        .unwrap_or(&remotes[0]);
    Ok(Some((r.name.clone(), r.push_url.clone())))
}

fn saved_ssh_key(repo: &Repo) -> Value {
    super::commit::saved_ssh_key(repo)
}

pub async fn prepare(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    try_out!(guard_account(env, &repo, &g, "push").await);
    let status = try_git!(g.status().await);
    let st = &status.status;
    let branch = match (&st.branch, st.detached) {
        (Some(b), false) if !b.is_empty() => b.clone(),
        _ => {
            return app(
                "detached",
                "Not on a Branch",
                "Switch to a branch before pushing.",
                vec![],
            )
        }
    };
    if let Some(op) = status.operation {
        return app(
            "operation-in-progress",
            format!("{op} in progress"),
            "Finish or abort the current operation before pushing.",
            vec!["resolve-conflicts"],
        );
    }
    let Some(head) = st.head_oid.clone().filter(|h| !h.is_empty()) else {
        return app(
            "no-commits",
            "No Commits Yet",
            "Create a commit before pushing.",
            vec![],
        );
    };
    let Some((remote, remote_url)) = try_git!(primary_remote(&g, st.upstream.as_deref()).await)
    else {
        return app(
            "no-remote",
            "No Remote Configured",
            "Add a remote in Repository Settings before pushing.",
            vec!["open-settings"],
        );
    };

    // Like push.default=simple: push to the tracked branch only when it has the same name.
    let mut remote_branch = branch.clone();
    let mut tracks_other = false;
    if st.upstream.as_deref().is_some_and(|u| !u.is_empty()) {
        let merge = g.get_config(&format!("branch.{branch}.merge")).await;
        let tracked = merge
            .as_deref()
            .and_then(|m| m.strip_prefix("refs/heads/"))
            .map(str::to_string);
        if let Some(t) = tracked.filter(|t| t != &branch) {
            if g.get_config("push.default").await.as_deref() == Some("upstream") {
                remote_branch = t;
            } else {
                tracks_other = true;
            }
        }
    }
    let remote_ref = format!("{remote}/{remote_branch}");
    let remote_oid = g.try_rev_parse(&format!("refs/remotes/{remote_ref}")).await;
    let (commits, files) = match &remote_oid {
        Some(r) => (
            try_git!(g.log_range(&format!("{r}..{head}"), 500).await),
            try_git!(g.name_status(r, &head).await),
        ),
        None => {
            let commits = try_git!(g.commits_not_on_remote(&head, &remote, 500).await);
            let files = match commits.last().and_then(|c| c.hash.clone()) {
                Some(oldest) => {
                    let base = try_git!(g.parent_of(&oldest).await)
                        .unwrap_or_else(|| EMPTY_TREE.to_string());
                    try_git!(g.name_status(&base, &head).await)
                }
                None => vec![],
            };
            (commits, files)
        }
    };
    // Push only sends commits; uncommitted edits are a common source of "my change wasn't pushed".
    let mut uncommitted: Vec<Option<String>> = Vec::new();
    for f in st.staged.iter().chain(&st.unstaged).chain(&st.untracked) {
        if !uncommitted.contains(&f.path) {
            uncommitted.push(f.path.clone());
        }
    }
    let shown = |p: &Option<String>| p.clone().unwrap_or_else(|| "undefined".into());
    if remote_oid.is_some() && commits.is_empty() {
        let message = if !uncommitted.is_empty() {
            let first: Vec<String> = uncommitted.iter().take(3).map(shown).collect();
            format!(
                "{branch} has no new commits — it is already up to date with {remote_ref}. You have {} uncommitted change(s) ({}{}). Push only sends commits: stage and commit these changes first, then push.",
                uncommitted.len(),
                first.join(", "),
                if uncommitted.len() > 3 { ", …" } else { "" }
            )
        } else if st.behind > 0.0 {
            format!(
                "{branch} has no new commits to send, and {remote_ref} has {} newer commit(s). Pull to bring them in.",
                st.behind
            )
        } else {
            format!(
                "{branch} is already up to date with {remote_ref}. There is nothing new to send."
            )
        };
        let actions = if st.behind > 0.0 && uncommitted.is_empty() {
            vec!["pull"]
        } else {
            vec![]
        };
        return app("nothing-to-push", "Nothing to Push", message, actions);
    }
    let saved = try_out!(saved_status(env, &repo).await);
    let review = json!({
        "headOid": head,
        "branch": branch,
        "remote": remote,
        "remoteBranch": remote_branch,
        "remoteUrl": remote_url,
        "setUpstream": st.upstream.as_deref().map_or(true, str::is_empty) || tracks_other,
        "commitCount": commits.len(),
        "fileCount": files.len(),
    });
    let confirmation_id = confirm::create("push", &repo.id, review);
    let mut out = Map::new();
    out.insert("confirmationId".into(), json!(confirmation_id));
    if let Some(n) = &repo.name {
        out.insert("repoName".into(), json!(n));
    }
    out.insert("branch".into(), json!(branch));
    out.insert("remote".into(), json!(remote));
    out.insert("remoteUrl".into(), json!(redact_secrets(&remote_url, &[])));
    out.insert("remoteBranch".into(), json!(remote_branch));
    out.insert("headOid".into(), json!(head));
    out.insert("commits".into(), json!(commits));
    out.insert("files".into(), json!(files));
    out.insert("isNewRemoteBranch".into(), json!(remote_oid.is_none()));
    out.insert("uncommittedFiles".into(), json!(uncommitted));
    out.insert(
        "authOptions".into(),
        json!(describe_auth_options(
            &repo,
            Some(&remote_url),
            "push",
            saved
        )),
    );
    if let Some(a) = repo.settings.get("githubApp") {
        out.insert("githubApp".into(), a.clone());
    }
    out.insert("savedSshKey".into(), saved_ssh_key(&repo));
    out.insert(
        "account".into(),
        repo_account(env, &repo, Some(&remote_url)),
    );
    if let Some(h) = repo.settings.get("runHooks") {
        out.insert("hooksEnabled".into(), h.clone());
    }
    Outcome::Ok(Value::Object(out))
}

/// GitHub refused the push only because the sign-in may not change workflow files.
pub(super) fn refused_for_workflows(e: &HistoryError) -> bool {
    matches!(e, HistoryError::Git(e) if friendly_from_git_error("Push", e)["code"] == "workflow-permission")
}

/// `git.push` with this sign-in. Refused for a workflow file, it goes once more with the same
/// sign-in's workflow access, if it has any; `resolved` is then that one.
#[allow(clippy::too_many_arguments)]
pub(super) async fn push_as(
    env: &Env,
    repo: &Repo,
    g: &GitService,
    (remote, remote_url): (&str, &str),
    auth: &Value,
    resolved: &mut auth::Resolved,
    oid: &str,
    remote_branch: &str,
    set_upstream: Option<&str>,
) -> Result<String, HistoryError> {
    let send = |r: &auth::Resolved| {
        let (vars, secrets, url) = (r.env.clone(), r.secrets.clone(), r.transport_url.clone());
        async move {
            let url = url.as_deref();
            g.push(remote, oid, remote_branch, vars, secrets, set_upstream, url)
                .await
        }
    };
    let first = send(resolved).await;
    if !first.as_ref().is_err_and(refused_for_workflows) {
        return first;
    }
    let method = auth["method"].as_str().unwrap_or("");
    let Some(wider) = auth::resolve_workflows(env, repo, remote_url, auth, method).await else {
        return first;
    };
    auth::cleanup(env, resolved).await;
    *resolved = wider;
    send(resolved).await
}

pub async fn execute(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let method = try_out!(parse_auth_input(p.get("auth")));
    try_out!(guard_account(env, &repo, &g, "push").await);
    let id = try_out!(as_id(p.get("confirmationId"), "confirmationId"));
    let review = try_out!(confirm::consume(&id, "push", &repo.id));
    let st = try_git!(g.status().await).status;
    let s = |k: &str| review[k].as_str().unwrap_or("").to_string();
    let (head, branch, remote, remote_branch, remote_url) = (
        s("headOid"),
        s("branch"),
        s("remote"),
        s("remoteBranch"),
        s("remoteUrl"),
    );
    if st.head_oid.as_deref() != Some(head.as_str())
        || st.branch.as_deref() != Some(branch.as_str())
    {
        return app(
            "changed-since-review",
            "Branch Changed Since Review",
            "New commits were made or the branch changed after you reviewed the push. Review it again.",
            vec![],
        );
    }
    let ssh_configured = method == "ssh" && g.get_config("core.sshCommand").await.is_some();
    let auth_value = p.get("auth").cloned().unwrap_or(Value::Null);
    let mut resolved = try_out!(
        auth::resolve(
            env,
            &repo,
            &remote_url,
            &auth_value,
            &method,
            "push",
            ssh_configured
        )
        .await
    );
    let set_upstream = (review["setUpstream"] == json!(true)).then_some(branch.as_str());
    let pushed = push_as(
        env,
        &repo,
        &g,
        (&remote, &remote_url),
        &auth_value,
        &mut resolved,
        &head,
        &remote_branch,
        set_upstream,
    )
    .await;
    let (commits, files) = (&review["commitCount"], &review["fileCount"]);
    match pushed {
        Ok(out) => {
            let summary = format!(
                "{branch} → {remote}/{remote_branch} ({commits} commit(s), {files} file(s)) using {}",
                resolved.description
            );
            record_operation(env, &repo, "Push", "SUCCESS", summary.clone());
            let secrets: Vec<&str> = resolved.secrets.iter().map(String::as_str).collect();
            let shown = redact_secrets(&out, &secrets);
            let revoked = auth::cleanup(env, &mut resolved).await;
            Outcome::Ok(json!({
                "summary": if shown.is_empty() { summary } else { shown },
                "authDescription": resolved.description,
                "tokenRevoked": revoked,
            }))
        }
        Err(err) => {
            record_operation(
                env,
                &repo,
                "Push",
                "FAILED",
                format!(
                    "{branch} → {remote}/{remote_branch} using {}",
                    resolved.description
                ),
            );
            let o = failed(env, &repo, &g, err, &branch, &remote, &remote_branch, &head).await;
            auth::cleanup(env, &mut resolved).await;
            o
        }
    }
}

/// A failed push: a rule rejection is explained rule by rule; anything else as it is.
#[allow(clippy::too_many_arguments)]
async fn failed(
    env: &Env,
    repo: &Repo,
    g: &GitService,
    err: HistoryError,
    branch: &str,
    remote: &str,
    remote_branch: &str,
    head: &str,
) -> Outcome {
    let HistoryError::Git(e) = err else {
        return history_err(err);
    };
    let f = friendly_from_git_error("Push", &e);
    let Some(parsed) = parse_push_rejection(f["technical"].as_str().unwrap_or("")) else {
        return Outcome::Git(e);
    };
    let can_rewrite = !matches!(g.operation_in_progress().await, Ok(Some(_)));
    let report =
        match analyze_report(g, &parsed, branch, remote, remote_branch, head, can_rewrite).await {
            Ok(r) => r,
            Err(_) => {
                let mut r = parsed.clone();
                r["branch"] = json!(branch);
                r["remote"] = json!(remote);
                r["remoteBranch"] = json!(remote_branch);
                r
            }
        };
    let titles: Vec<&str> = report["violations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v["title"].as_str())
        .collect();
    record_operation(
        env,
        repo,
        "Push blocked by rules",
        "FAILED",
        titles.join("; "),
    );
    let count = report["violations"].as_array().map_or(0, Vec::len);
    let mut extra: Map<String, Value> = f.as_object().cloned().unwrap_or_default();
    for k in ["code", "title", "message", "reasons", "actions"] {
        extra.remove(k);
    }
    extra.insert("pushRules".into(), report);
    Outcome::Err(Friendly {
        code: "push-rules",
        title: "Push Blocked by Repository Rules".into(),
        message: format!("GitHub refused the push to {remote_branch}: {count} rule(s) were not met. Nothing was changed on GitHub."),
        actions: vec![],
        extra,
    })
}
