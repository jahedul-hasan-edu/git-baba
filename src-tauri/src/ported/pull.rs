//! git:fetch and pull:prepare / pull:execute / pull:cancel (src/main/ipc/handlers.ts): fetch,
//! review the incoming commits with the security scanner, then integrate exactly the reviewed commit.
use super::accounts::guard_account;
use super::auth::{self, parse_auth_input};
use super::common::{
    as_boolean, as_enum, as_id, as_object, git_repo, record_operation, Friendly, Outcome, Repo,
};
use super::push::primary_remote;
use super::{confirm, Env};
use crate::git::history::HistoryError;
use crate::git::parsers::count_changes;
use crate::git::service::GitService;
use crate::security::scanner;
use serde_json::{json, Value};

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

fn no_remote() -> Outcome {
    app(
        "no-remote",
        "No Remote Configured",
        "Add a remote in Repository Settings first.",
        vec!["open-settings"],
    )
}

/// Signs in for a fetch (authFor(…, 'fetch')) and fetches; the credentials end either way.
async fn fetch_with(
    env: &Env,
    repo: &Repo,
    g: &GitService,
    remote: &str,
    url: &str,
    payload: &Value,
) -> Result<String, Outcome> {
    let method = parse_auth_input(payload.get("auth")).map_err(Outcome::Err)?;
    let ssh_configured = method == "ssh" && g.get_config("core.sshCommand").await.is_some();
    let auth_value = payload.get("auth").cloned().unwrap_or(Value::Null);
    let mut resolved = auth::resolve(
        env,
        repo,
        url,
        &auth_value,
        &method,
        "fetch",
        "Fetch",
        ssh_configured,
    )
    .await
    .map_err(Outcome::Err)?;
    let fetched = g
        .fetch(
            remote,
            resolved.env.clone(),
            resolved.secrets.clone(),
            resolved.transport_url.as_deref(),
        )
        .await;
    auth::cleanup(env, &mut resolved).await;
    fetched.map_err(history_err)?;
    Ok(resolved.description)
}

pub async fn fetch(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    try_out!(parse_auth_input(p.get("auth")));
    let st = try_git!(g.status().await).status;
    let Some((remote, url)) = try_git!(primary_remote(&g, st.upstream.as_deref()).await) else {
        return no_remote();
    };
    // The original records the sign-in's description, known only once it resolved.
    let method = try_out!(parse_auth_input(p.get("auth")));
    let ssh_configured = method == "ssh" && g.get_config("core.sshCommand").await.is_some();
    let auth_value = p.get("auth").cloned().unwrap_or(Value::Null);
    let mut resolved = try_out!(
        auth::resolve(
            env,
            &repo,
            &url,
            &auth_value,
            &method,
            "fetch",
            "Fetch",
            ssh_configured
        )
        .await
    );
    let fetched = g
        .fetch(
            &remote,
            resolved.env.clone(),
            resolved.secrets.clone(),
            resolved.transport_url.as_deref(),
        )
        .await;
    let detail = format!("{remote} using {}", resolved.description);
    let result = match fetched {
        Ok(()) => {
            record_operation(env, &repo, "Fetch", "SUCCESS", detail);
            Outcome::Ok(json!({ "remote": remote }))
        }
        Err(e) => {
            record_operation(env, &repo, "Fetch", "FAILED", detail);
            history_err(e)
        }
    };
    auth::cleanup(env, &mut resolved).await;
    result
}

pub async fn prepare(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    try_out!(guard_account(env, &repo, &g, "pull").await);
    try_out!(parse_auth_input(p.get("auth")));
    let full = try_git!(g.status().await);
    let st = &full.status;
    let branch = match (&st.branch, st.detached) {
        (Some(b), false) if !b.is_empty() => b.clone(),
        _ => {
            return app(
                "detached",
                "Not on a Branch",
                "Switch to a branch before pulling.",
                vec![],
            )
        }
    };
    if full.operation.is_some() || !st.conflicted.is_empty() {
        return app(
            "operation-in-progress",
            "Operation in Progress",
            "Finish or abort the current merge/rebase first.",
            vec!["resolve-conflicts"],
        );
    }
    let Some((remote, url)) = try_git!(primary_remote(&g, st.upstream.as_deref()).await) else {
        return no_remote();
    };

    // 1. Fetch (does not touch your files).
    if let Err(out) = fetch_with(env, &repo, &g, &remote, &url, payload).await {
        return out;
    }
    let st = try_git!(g.status().await).status;
    let gone = st.upstream_gone == Some(true);
    let mut upstream = if gone {
        None
    } else {
        st.upstream.clone().filter(|u| !u.is_empty())
    };
    if upstream.is_none() {
        let candidate = st
            .upstream
            .clone()
            .filter(|u| !u.is_empty())
            .unwrap_or(format!("{remote}/{branch}"));
        if g.rev_parse(&format!("refs/remotes/{candidate}"))
            .await
            .is_ok()
        {
            upstream = Some(candidate);
        } else {
            let message = if gone {
                format!(
                    "{candidate} does not exist on the remote{} — the repository may be empty, or the branch was deleted there. Push (publish) {branch} to create it.",
                    if st.head_oid.is_some() { "" } else { " yet" }
                )
            } else {
                format!("There is no {candidate} branch to pull from. Push this branch first.")
            };
            return app("no-upstream", "No Remote Branch", message, vec![]);
        }
    }
    let upstream = upstream.unwrap_or_default();

    // 2. Pin the exact commit that was fetched; only this commit can be integrated later.
    let target = try_git!(g.rev_parse(&format!("refs/remotes/{upstream}")).await);
    let head = st.head_oid.clone().filter(|h| !h.is_empty());
    let up_to_date = match &head {
        Some(h) => try_git!(g.is_ancestor(&target, h).await),
        None => false,
    };
    let commits = if up_to_date {
        vec![]
    } else {
        let range = head
            .as_ref()
            .map_or(target.clone(), |h| format!("{h}..{target}"));
        try_git!(g.log_range(&range, 500).await)
    };

    // 3. Inspect and scan incoming changes.
    let (files, report) = if up_to_date {
        (json!([]), scanner::generate_security_report(&[], 0, false))
    } else {
        try_git!(scan_incoming(&g, &target, head.is_some()).await)
    };
    let can_ff = match &head {
        None => true,
        Some(h) => try_git!(g.is_ancestor(h, &target).await),
    };
    let unrelated = match &head {
        Some(h) if !up_to_date && !can_ff => try_git!(g.merge_base(h, &target).await).is_none(),
        _ => false,
    };
    let status = report["status"].as_str().unwrap_or("").to_string();
    let review = json!({
        "targetOid": target,
        "headOid": head,
        "upstream": upstream,
        "branch": branch,
        "status": status,
        "flagged": report["flaggedFiles"],
        "unrelated": unrelated,
    });
    let review_id = confirm::create("pull", &repo.id, review);
    record_operation(
        env,
        &repo,
        "Fetch for pull",
        if status == "NO_ISSUES_DETECTED" {
            "SUCCESS"
        } else {
            "WARNING"
        },
        format!("{} incoming commit(s); security: {status}", commits.len()),
    );
    let lists = [&st.staged, &st.unstaged, &st.untracked];
    let paths: Vec<Vec<Option<String>>> = lists
        .iter()
        .map(|l| l.iter().map(|f| f.path.clone()).collect())
        .collect();
    Outcome::Ok(json!({
        "reviewId": review_id,
        "repoName": repo.name,
        "branch": branch,
        "upstream": upstream,
        "targetOid": target,
        "commits": commits,
        "files": files,
        "report": report,
        "localChangeCount": count_changes(&paths),
        "canFastForward": can_ff,
        "upToDate": up_to_date,
        "unrelated": unrelated,
    }))
}

/// `scanIncomingChanges`: everything between the merge-base of HEAD and the target.
async fn scan_incoming(
    g: &GitService,
    target: &str,
    has_head: bool,
) -> Result<(Value, Value), HistoryError> {
    let mut partial = false;
    let diffs = if has_head {
        g.diff_range("HEAD", target, true).await
    } else {
        g.diff_range(crate::git::push::EMPTY_TREE, target, false)
            .await
    };
    let files: Vec<Value> = match diffs {
        Ok(d) => d
            .iter()
            .map(|f| serde_json::to_value(f).unwrap_or(Value::Null))
            .collect(),
        Err(_) => {
            // Diff too large to load: fall back to path-only scanning.
            partial = true;
            let names = if has_head {
                g.name_status_three_dot("HEAD", target).await?
            } else {
                vec![]
            };
            names
                .iter()
                .map(|n| {
                    let status = match n.status.as_str() {
                        "deleted" | "added" => n.status.as_str(),
                        _ => "modified",
                    };
                    json!({ "oldPath": n.path, "newPath": n.path, "status": status, "binary": false, "hunks": [], "additions": 0, "deletions": 0, "truncated": true })
                })
                .collect()
        }
    };
    let findings: Vec<Value> = files.iter().flat_map(scanner::scan_diff).collect();
    if files.iter().any(|f| f["truncated"] == json!(true)) {
        partial = true;
    }
    let report = scanner::generate_security_report(&findings, files.len(), partial);
    Ok((Value::Array(files), report))
}

pub async fn execute(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let strategy = try_out!(as_enum(
        p.get("strategy"),
        "strategy",
        &["ff-only", "merge", "rebase"]
    ));
    let acknowledged = try_out!(as_boolean(p.get("acknowledgedRisk"), "acknowledgedRisk"));
    let id = try_out!(as_id(p.get("reviewId"), "reviewId"));
    let review = try_out!(confirm::consume(&id, "pull", &repo.id));
    let s = |k: &str| review[k].as_str().unwrap_or("").to_string();
    let (target, upstream, branch, scan) =
        (s("targetOid"), s("upstream"), s("branch"), s("status"));
    let head = review["headOid"].as_str().map(str::to_string);
    if scan != "NO_ISSUES_DETECTED" && !acknowledged {
        return app(
            "not-acknowledged",
            "Confirmation Required",
            "You must confirm that you reviewed the flagged changes before pulling.",
            vec![],
        );
    }
    let st = try_git!(g.status().await).status;
    if st.head_oid.clone().filter(|h| !h.is_empty()) != head
        || st.branch.as_deref() != Some(branch.as_str())
    {
        return app(
            "changed-since-review",
            "Branch Changed Since Review",
            "Your branch changed after the security review. Run the review again.",
            vec![],
        );
    }
    let status = if scan == "NO_ISSUES_DETECTED" {
        "SUCCESS"
    } else {
        "WARNING"
    };
    let short: String = target.chars().take(8).collect();
    if let Some(h) = &head {
        if try_git!(g.is_ancestor(&target, h).await) {
            record_operation(env, &repo, "Pull", "SUCCESS", "Already up to date".into());
            return Outcome::Ok(
                json!({ "outcome": "up-to-date", "message": "Already up to date." }),
            );
        }
    }
    let done = |outcome: &str, message: String| {
        Outcome::Ok(json!({ "outcome": outcome, "message": message }))
    };
    let result: Result<Outcome, HistoryError> = async {
        if strategy == "ff-only" || head.is_none() {
            g.merge_fast_forward_only(&target).await?;
            record_operation(
                env,
                &repo,
                "Pull",
                status,
                format!("Fast-forwarded to {upstream} ({short}); security: {scan}"),
            );
            return Ok(done(
                "fast-forward",
                format!("Fast-forwarded {branch} to {upstream} ({short})."),
            ));
        }
        if strategy == "merge" {
            let message = format!("Merge {upstream} into {branch}");
            if g.merge_commit(&target, Some(&message), review["unrelated"] == json!(true))
                .await?
            {
                record_operation(
                    env,
                    &repo,
                    "Pull",
                    "WARNING",
                    format!("Merge of {upstream} stopped with conflicts"),
                );
                return Ok(done(
                    "conflicts",
                    "The merge stopped because of conflicts. Resolve them to continue, or abort."
                        .into(),
                ));
            }
            record_operation(
                env,
                &repo,
                "Pull",
                status,
                format!("Merged {upstream} ({short}); security: {scan}"),
            );
            return Ok(done(
                "merged",
                format!("Merged {upstream} ({short}) into {branch}."),
            ));
        }
        if g.rebase_onto(&target).await? {
            record_operation(
                env,
                &repo,
                "Pull",
                "WARNING",
                format!("Rebase onto {upstream} stopped with conflicts"),
            );
            return Ok(done(
                "conflicts",
                "The rebase stopped because of conflicts. Resolve them to continue, or abort."
                    .into(),
            ));
        }
        record_operation(
            env,
            &repo,
            "Pull",
            status,
            format!("Rebased onto {upstream} ({short}); security: {scan}"),
        );
        Ok(done(
            "rebased",
            format!("Rebased {branch} onto {upstream} ({short})."),
        ))
    }
    .await;
    match result {
        Ok(out) => out,
        Err(e) => {
            record_operation(
                env,
                &repo,
                "Pull",
                "FAILED",
                format!("{strategy} with {upstream}"),
            );
            history_err(e)
        }
    }
}

pub async fn cancel(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let repo = try_out!(super::common::repo(&env.user_data, p.get("repoId")));
    // An expired or malformed review is still cancelled and recorded.
    if let Ok(id) = as_id(p.get("reviewId"), "reviewId") {
        let _ = confirm::consume(&id, "pull", &repo.id);
    }
    record_operation(
        env,
        &repo,
        "Pull",
        "CANCELLED",
        "Pull cancelled after security review".into(),
    );
    Outcome::Done
}
