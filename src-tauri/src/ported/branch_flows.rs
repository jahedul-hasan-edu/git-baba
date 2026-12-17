//! The branch review flows of src/main/ipc/branchHandlers.ts: switch safely (with session, finish
//! and undo), merge, fast-forward, create & publish, delete. Each preview is reviewed, then the
//! execute step re-checks that nothing moved since.
use super::accounts::{guard_account, repo_account};
use super::auth::{self, describe_auth_options, parse_auth_input, saved_status, Resolved};
use super::common::{
    as_boolean, as_branch_name, as_confirmed, as_enum, as_id, as_object, as_string, git_repo,
    record_operation, truthy, Friendly, Outcome, Repo, StrOpts,
};
use super::push::primary_remote;
use super::{confirm, Env};
use crate::git::errors::friendly_from_git_error;
use crate::git::history::HistoryError;
use crate::git::service::{GitService, Status};
use crate::js;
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

fn friendly(
    code: &'static str,
    title: impl Into<String>,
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

fn app(
    code: &'static str,
    title: impl Into<String>,
    message: impl Into<String>,
    actions: Vec<&'static str>,
) -> Outcome {
    Outcome::Err(friendly(code, title, message, actions))
}

fn changed(what: &str) -> Outcome {
    app(
        "changed-since-review",
        "Changed Since Review",
        format!("{what} changed after you reviewed this operation. Review it again."),
        vec![],
    )
}

/// `toFriendlyError(err, operation)` as a value (secrets are already redacted by the runner).
fn friendly_value(e: &HistoryError, operation: &str) -> Value {
    match e {
        HistoryError::App(f) => f.to_json(),
        HistoryError::Git(g) => friendly_from_git_error(operation, g),
    }
}

const UNSIGNED: &str = "Unsigned (Git identity only)";
const MARKER: &str = "gitbaba-switch.json";

type Remote = (String, String);

fn block_if_busy(full: &Status) -> Option<Outcome> {
    (full.operation.is_some() || !full.status.conflicted.is_empty()).then(|| {
        app(
            "operation-in-progress",
            "Operation in Progress",
            "Finish or abort the current merge/rebase first.",
            vec!["resolve-conflicts"],
        )
    })
}

async fn branch_upstream(g: &GitService, branch: &str) -> Option<(String, String)> {
    let remote = g.get_config(&format!("branch.{branch}.remote")).await?;
    let merge = g.get_config(&format!("branch.{branch}.merge")).await?;
    if remote.is_empty() || remote == "." {
        return None;
    }
    merge
        .strip_prefix("refs/heads/")
        .map(|b| (remote, b.to_string()))
}

async fn remote_by_name(
    g: &GitService,
    name: &str,
) -> Result<Option<Remote>, crate::git::runner::GitError> {
    Ok(g.remotes()
        .await?
        .into_iter()
        .find(|r| r.name == name)
        .map(|r| (r.name, r.push_url)))
}

/// The remote whose name `full` starts with ("origin/x"), the longest such name.
async fn remote_prefix_of(
    g: &GitService,
    full: &str,
) -> Result<Option<Remote>, crate::git::runner::GitError> {
    Ok(g.remotes()
        .await?
        .into_iter()
        .filter(|r| full.starts_with(&format!("{}/", r.name)))
        .max_by_key(|r| r.name.encode_utf16().count())
        .map(|r| (r.name, r.push_url)))
}

/// The sign-in choices of a branch flow (push's, limited to the ones these flows offer).
async fn auth_context(
    env: &Env,
    repo: &Repo,
    remote: Option<&Remote>,
) -> Result<Map<String, Value>, Friendly> {
    let options: Vec<Value> = match remote {
        None => vec![json!({
            "method": "system",
            "label": UNSIGNED,
            "description": "No remote is configured, so only local changes are made and no credentials are needed.",
        })],
        Some((_, url)) => {
            let saved = saved_status(env, repo).await?;
            describe_auth_options(repo, Some(url), "push", saved)
                .into_iter()
                .filter(|o| matches!(o["method"].as_str(), Some("system" | "ssh" | "github-app" | "none")))
                .map(|mut o| {
                    if o["method"] == "system" {
                        o["label"] = json!(UNSIGNED);
                        o["description"] = json!("Uses this computer's existing Git setup (ssh-agent / ~/.ssh keys, Git Credential Manager). No credentials are entered here.");
                    }
                    o
                })
                .collect()
        }
    };
    let mut out = Map::new();
    out.insert("authOptions".into(), json!(options));
    if let Some(a) = repo.settings.get("githubApp").filter(|v| !v.is_null()) {
        out.insert("githubApp".into(), a.clone());
    }
    out.insert("savedSshKey".into(), super::commit::saved_ssh_key(repo));
    out.insert(
        "account".into(),
        repo_account(env, repo, remote.map(|r| r.1.as_str())),
    );
    Ok(out)
}

/// Signs in before anything changes, so a wrong key fails safely. No remote: only "Unsigned".
async fn resolve_for(
    env: &Env,
    repo: &Repo,
    g: &GitService,
    remote: Option<&Remote>,
    payload: &Value,
) -> Result<Resolved, Friendly> {
    let method = parse_auth_input(payload.get("auth"))?;
    match remote {
        Some((_, url)) => {
            let ssh_configured = method == "ssh" && g.get_config("core.sshCommand").await.is_some();
            let auth_value = payload.get("auth").cloned().unwrap_or(Value::Null);
            auth::resolve(
                env,
                repo,
                url,
                &auth_value,
                &method,
                "push",
                "Push",
                ssh_configured,
            )
            .await
        }
        None if method != "system" => Err(friendly(
            "auth-not-applicable",
            "No Remote Configured",
            "This repository has no remote, so only \"Unsigned\" applies.",
            vec!["review-auth"],
        )),
        None => Ok(Resolved::local(format!("{UNSIGNED}, local only"))),
    }
}

/// Asks the remote that `branch` now points to `oid`.
async fn verify_published(
    g: &GitService,
    remote: &Remote,
    branch: &str,
    oid: &str,
    r: &Resolved,
) -> Result<String, HistoryError> {
    let remote_oid = g
        .ls_remote_branch(
            &remote.0,
            branch,
            r.env.clone(),
            r.secrets.clone(),
            r.transport_url.as_deref(),
        )
        .await?;
    if remote_oid.as_deref() != Some(oid) {
        let short = |s: &str| s.chars().take(10).collect::<String>();
        let message = match &remote_oid {
            Some(o) => format!(
                "{}/{branch} points to {}, not the pushed commit {}.",
                remote.0,
                short(o),
                short(oid)
            ),
            None => format!(
                "{}/{branch} was not found on the remote after pushing.",
                remote.0
            ),
        };
        return Err(HistoryError::App(friendly(
            "publish-unverified",
            "Could Not Verify the Remote Branch",
            message,
            vec![],
        )));
    }
    Ok(oid.to_string())
}

fn path_of(f: &crate::git::parsers::FileChange) -> String {
    f.path.clone().unwrap_or_default()
}

fn dirty_fingerprint(st: &crate::git::parsers::RepoStatus) -> String {
    let mut lines: Vec<String> = st
        .staged
        .iter()
        .map(|f| format!("S:{}:{}", f.kind, path_of(f)))
        .chain(
            st.unstaged
                .iter()
                .map(|f| format!("U:{}:{}", f.kind, path_of(f))),
        )
        .chain(st.untracked.iter().map(|f| format!("N:{}", path_of(f))))
        .collect();
    lines.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    lines.join("\n")
}

async fn read_marker(g: &GitService) -> Option<Value> {
    let dir = g.git_dir().await.ok()?;
    let raw: Value = serde_json::from_str(&std::fs::read_to_string(dir.join(MARKER)).ok()?).ok()?;
    let oid_ok = raw["stashOid"].as_str().is_some_and(|s| {
        s.len() == 40
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    });
    (oid_ok && raw["to"].is_string()).then_some(raw)
}

async fn write_marker(g: &GitService, m: Option<Value>) -> Result<(), HistoryError> {
    let file = g.git_dir().await?.join(MARKER);
    match m {
        Some(m) => {
            let text = serde_json::to_string_pretty(&m).unwrap_or_default();
            std::fs::write(file, text)
                .map_err(|e| HistoryError::App(Friendly::invalid(e.to_string())))?;
        }
        None => {
            let _ = std::fs::remove_file(file);
            // The conflicts of that switch are finished or undone: their undo snapshots no longer apply.
            g.clear_conflict_snapshots().await?;
        }
    }
    Ok(())
}

fn short8(s: &str) -> String {
    s.chars().take(8).collect()
}

// ---------------- switch branches safely ----------------

pub async fn switch_preview(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let target = try_out!(as_branch_name(p.get("target"), "branch"));
    let kind = try_out!(as_enum(p.get("kind"), "kind", &["local", "remote"]));
    let full = try_git!(g.status().await);
    if let Some(o) = block_if_busy(&full) {
        return o;
    }
    let st = &full.status;
    if read_marker(&g).await.is_some() {
        return app(
            "switch-in-progress",
            "Finish the Previous Switch First",
            "Changes re-applied during an earlier switch still have conflicts. Finish or undo that in the Conflicts tab.",
            vec!["resolve-conflicts"],
        );
    }
    let mut local = target.clone();
    let mut target_ref = format!("refs/heads/{target}");
    let mut creates_local_from: Option<String> = None;
    if kind == "remote" {
        let Some((name, _)) = try_git!(remote_prefix_of(&g, &target).await) else {
            return app(
                "branch-not-found",
                "Remote Not Found",
                format!("No remote matches \"{target}\"."),
                vec![],
            );
        };
        local = target[name.len() + 1..].to_string();
        if g.try_rev_parse(&format!("refs/heads/{local}"))
            .await
            .is_some()
        {
            return app(
                "already-exists",
                "Local Branch Exists",
                format!("A local branch \"{local}\" already exists. Switch to it instead."),
                vec![],
            );
        }
        target_ref = format!("refs/remotes/{target}");
        creates_local_from = Some(target.clone());
    }
    if st.branch.as_deref() == Some(local.as_str()) && creates_local_from.is_none() {
        return app(
            "same-branch",
            "Already on This Branch",
            format!("You are already on {local}."),
            vec![],
        );
    }
    let Some(target_oid) = g.try_rev_parse(&target_ref).await else {
        return app(
            "branch-not-found",
            "Branch Not Found",
            format!("The branch \"{target}\" does not exist."),
            vec![],
        );
    };

    // Classify every uncommitted file, read-only (stash create / merge-tree / ls-tree).
    let mut tracked: Vec<(String, &str, bool)> = Vec::new();
    for (list, staged) in [(&st.unstaged, false), (&st.staged, true)] {
        for f in list {
            let p = path_of(f);
            match tracked.iter_mut().find(|t| t.0 == p) {
                Some(t) => {
                    t.1 = f.kind;
                    t.2 = staged;
                }
                None => tracked.push((p, f.kind, staged)),
            }
        }
    }
    let untracked: Vec<String> = st.untracked.iter().map(path_of).collect();
    let head = st.head_oid.clone().filter(|h| !h.is_empty());
    let changed_on_target: Vec<String> = match &head {
        Some(h) => try_git!(g.name_status(h, &target_oid).await)
            .into_iter()
            .filter_map(|n| n.path)
            .collect(),
        None => vec![],
    };
    let mut conflicts: Option<Vec<String>> = Some(vec![]);
    if let (false, Some(h)) = (tracked.is_empty(), &head) {
        conflicts = match try_git!(g.snapshot_tracked_changes().await) {
            Some(snap) => try_git!(g.predict_apply_conflicts(h, &target_oid, &snap).await),
            None => Some(vec![]),
        };
    }
    let conflict_set = conflicts.clone().unwrap_or_default();
    let untracked_on_target = try_git!(g.paths_in_tree(&target_oid, &untracked).await);
    let mut files: Vec<Value> = tracked
        .iter()
        .map(|(p, k, staged)| {
            let state = if conflict_set.contains(p) {
                "conflict"
            } else if changed_on_target.contains(p) {
                if conflicts.is_none() {
                    "conflict"
                } else {
                    "merges"
                }
            } else {
                "safe"
            };
            json!({ "path": p, "kind": k, "staged": staged, "state": state })
        })
        .chain(untracked.iter().map(|p| {
            let state = if untracked_on_target.contains(p) {
                "blocked"
            } else {
                "safe"
            };
            json!({ "path": p, "kind": "untracked", "staged": false, "state": state })
        }))
        .collect();
    files.sort_by(|a, b| {
        js::locale_compare(
            a["path"].as_str().unwrap_or(""),
            b["path"].as_str().unwrap_or(""),
        )
    });
    let state_is = |f: &Value, s: &str| f["state"] == s;
    let can_carry = files.iter().all(|f| state_is(f, "safe"));
    let can_reapply = !files.iter().any(|f| state_is(f, "blocked"));
    let dirty = !files.is_empty();
    let recommended = if !dirty || can_carry {
        "carry"
    } else if can_reapply && !files.iter().any(|f| state_is(f, "conflict")) {
        "stash-apply"
    } else {
        "stash"
    };
    let parent = try_git!(g.parent_of(&target_oid).await);
    let subject = match parent {
        Some(par) => g
            .log_range(&format!("{par}..{target_oid}"), 1)
            .await
            .ok()
            .and_then(|l| l.into_iter().next())
            .map(|c| c.subject)
            .unwrap_or_default(),
        None => String::new(),
    };
    let review = json!({
        "current": st.branch, "headOid": head, "target": local, "targetRef": target_ref,
        "targetOid": target_oid, "createsLocalFrom": creates_local_from,
        "fingerprint": dirty_fingerprint(st), "canCarry": can_carry, "canReapply": can_reapply, "dirty": dirty,
    });
    Outcome::Ok(json!({
        "confirmationId": confirm::create("branch-switch", &repo.id, review),
        "current": st.branch,
        "target": local,
        "targetRef": target_ref,
        "targetOid": target_oid,
        "targetSubject": subject,
        "createsLocalFrom": creates_local_from,
        "files": files,
        "canCarry": can_carry,
        "canReapply": can_reapply,
        "predictionAvailable": conflicts.is_some(),
        "recommended": recommended,
    }))
}

pub async fn switch_execute(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let strategy = try_out!(as_enum(
        p.get("strategy"),
        "strategy",
        &["carry", "stash", "stash-apply"]
    ));
    let id = try_out!(as_id(p.get("confirmationId"), "confirmationId"));
    let r = try_out!(confirm::consume(&id, "branch-switch", &repo.id));
    let s = |k: &str| r[k].as_str().map(str::to_string);
    let (current, head, target, target_ref, target_oid) = (
        s("current"),
        s("headOid"),
        s("target").unwrap_or_default(),
        s("targetRef").unwrap_or_default(),
        s("targetOid"),
    );
    let creates_from = s("createsLocalFrom");
    let b = |k: &str| r[k] == json!(true);
    let (dirty, can_carry, can_reapply) = (b("dirty"), b("canCarry"), b("canReapply"));
    let full = try_git!(g.status().await);
    if let Some(o) = block_if_busy(&full) {
        return o;
    }
    let st = &full.status;
    if st.branch != current || st.head_oid.clone().filter(|h| !h.is_empty()) != head {
        return changed("The current branch");
    }
    if Some(dirty_fingerprint(st)) != s("fingerprint") {
        return changed("Your uncommitted changes");
    }
    if g.try_rev_parse(&target_ref).await != target_oid {
        return changed(&target);
    }
    let do_switch = || async {
        match &creates_from {
            Some(from) => g.switch_to_new_tracking(&target, from).await,
            None => g.switch_branch(&target).await,
        }
    };
    let from = current.clone().unwrap_or_else(|| "detached HEAD".into());
    let done = |outcome: &str,
                stash_ref: Option<&str>,
                conflicted: Vec<String>,
                message: String| {
        Outcome::Ok(
            json!({ "outcome": outcome, "branch": target, "stashRef": stash_ref, "conflicted": conflicted, "message": message }),
        )
    };

    if !dirty || strategy == "carry" {
        if dirty && !can_carry {
            return app(
                "local-changes",
                "Changes Would Be Overwritten",
                format!("Some of your changes differ on {target}, so they cannot simply come along. Stash them, or stash and re-apply."),
                vec![],
            );
        }
        try_git!(do_switch().await);
        let note = if dirty {
            " (uncommitted changes carried over)"
        } else {
            ""
        };
        record_operation(
            env,
            &repo,
            "Switch branch",
            "SUCCESS",
            format!("{from} → {target}{note}"),
        );
        return if dirty {
            done(
                "carried",
                None,
                vec![],
                format!("Switched to {target}. Your uncommitted changes came along unchanged."),
            )
        } else {
            done("switched", None, vec![], format!("Switched to {target}."))
        };
    }
    if strategy == "stash-apply" && !can_reapply {
        return app(
            "untracked-collision",
            "Cannot Re-apply Automatically",
            format!("Some of your untracked files also exist on {target}. Stash your changes instead and decide on {target}."),
            vec![],
        );
    }
    let message = format!("Git Baba: changes from {from} before switching to {target}");
    let stash_oid = try_git!(g.stash_all(&message).await);
    if let Err(e) = do_switch().await {
        // Put everything back exactly where it was.
        if !try_git!(g.stash_apply_commit(&stash_oid).await) {
            try_git!(g.stash_drop_commit(&stash_oid).await);
        }
        return history_err(e);
    }
    if strategy == "stash" {
        record_operation(
            env,
            &repo,
            "Switch branch",
            "SUCCESS",
            format!("{from} → {target}; changes stashed (\"{message}\")"),
        );
        return done(
            "stashed",
            Some(&message),
            vec![],
            format!("Switched to {target}. Your changes are saved in the stash \"{message}\" — apply or pop it from Branches & Stash whenever you want."),
        );
    }
    if !try_git!(g.stash_apply_commit(&stash_oid).await) {
        try_git!(g.stash_drop_commit(&stash_oid).await);
        record_operation(
            env,
            &repo,
            "Switch branch",
            "SUCCESS",
            format!("{from} → {target}; changes re-applied cleanly"),
        );
        return done(
            "reapplied",
            None,
            vec![],
            format!("Switched to {target} and re-applied your changes cleanly."),
        );
    }
    let marker =
        json!({ "from": current, "to": target, "stashOid": stash_oid, "startedAt": js::iso_now() });
    try_git!(write_marker(&g, Some(marker)).await);
    let conflicted: Vec<String> = try_git!(g.status().await)
        .status
        .conflicted
        .iter()
        .map(path_of)
        .collect();
    let n = conflicted.len();
    record_operation(
        env,
        &repo,
        "Switch branch",
        "WARNING",
        format!("{from} → {target}; re-applying changes stopped with {n} conflict(s); backup stash kept"),
    );
    done(
        "conflicts",
        Some(&message),
        conflicted,
        format!("Switched to {target}, but {n} file(s) conflict with your changes. Resolve them in the Conflicts tab. Your original changes are kept in a backup stash until you finish, so you can always undo."),
    )
}

pub async fn switch_session(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (_, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let Some(mut m) = read_marker(&g).await else {
        return Outcome::Ok(Value::Null);
    };
    let oid = m["stashOid"].as_str().unwrap_or("").to_string();
    m["stashExists"] = json!(try_git!(g.stash_index_of(&oid).await).is_some());
    Outcome::Ok(m)
}

pub async fn switch_finish(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let drop_backup = try_out!(as_boolean(p.get("dropBackup"), "dropBackup"));
    let Some(m) = read_marker(&g).await else {
        return app(
            "no-operation",
            "Nothing to Finish",
            "No switch is waiting for conflict resolution.",
            vec![],
        );
    };
    let st = try_git!(g.status().await).status;
    if !st.conflicted.is_empty() {
        return app(
            "unresolved",
            "Unresolved Conflicts Remain",
            format!("{} file(s) still have conflicts.", st.conflicted.len()),
            vec!["resolve-conflicts"],
        );
    }
    // Resolved files were staged by "Mark as resolved"; leave them as ordinary uncommitted changes.
    try_git!(g.unstage_all_keep_files().await);
    let dropped = if drop_backup {
        try_git!(
            g.stash_drop_commit(m["stashOid"].as_str().unwrap_or(""))
                .await
        )
    } else {
        false
    };
    try_git!(write_marker(&g, None).await);
    let from = m["from"].as_str().unwrap_or("detached HEAD");
    let to = m["to"].as_str().unwrap_or("");
    let kept = if dropped { "" } else { "; backup stash kept" };
    record_operation(
        env,
        &repo,
        "Switch branch",
        "SUCCESS",
        format!("Finished bringing changes from {from} to {to}{kept}"),
    );
    Outcome::Ok(json!({ "droppedBackup": dropped }))
}

pub async fn switch_undo(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    try_out!(as_confirmed(p.get("confirmed")));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let return_to_source = try_out!(as_boolean(p.get("returnToSource"), "returnToSource"));
    let Some(m) = read_marker(&g).await else {
        return app(
            "no-operation",
            "Nothing to Undo",
            "No switch is waiting for conflict resolution.",
            vec![],
        );
    };
    let stash_oid = m["stashOid"].as_str().unwrap_or("").to_string();
    if try_git!(g.stash_index_of(&stash_oid).await).is_none() {
        return app(
            "backup-missing",
            "Backup Stash Missing",
            "The backup stash of your changes no longer exists, so undoing could lose work. Resolve the conflicts instead.",
            vec![],
        );
    }
    // The tree was clean before re-applying: everything uncommitted came from the stash, which is kept.
    let from_stash = try_git!(g.stash_untracked_paths(&stash_oid).await);
    try_git!(g.reset_hard_head().await);
    try_git!(g.clean_untracked(&from_stash).await);
    try_git!(write_marker(&g, None).await);
    let from = m["from"].as_str().map(str::to_string);
    let to = m["to"].as_str().unwrap_or("").to_string();
    let stash_name = format!(
        "Git Baba: changes from {} before switching to {to}",
        from.as_deref().unwrap_or("detached HEAD")
    );
    if let (true, Some(from)) = (return_to_source, &from) {
        try_git!(g.switch_branch(from).await);
        if !try_git!(g.stash_apply_commit(&stash_oid).await) {
            try_git!(g.stash_drop_commit(&stash_oid).await);
            record_operation(
                env,
                &repo,
                "Undo switch",
                "SUCCESS",
                format!("Back on {from} with the original changes"),
            );
            return Outcome::Ok(
                json!({ "branch": from, "restored": true, "message": format!("You are back on {from} with your changes exactly as before.") }),
            );
        }
        let marker =
            json!({ "from": to, "to": from, "stashOid": stash_oid, "startedAt": js::iso_now() });
        try_git!(write_marker(&g, Some(marker)).await);
        return Outcome::Ok(json!({
            "branch": from,
            "restored": false,
            "message": format!("Back on {from}, but {from} changed in the meantime and your changes conflict. Resolve them in the Conflicts tab (the backup stash is kept)."),
        }));
    }
    record_operation(
        env,
        &repo,
        "Undo switch",
        "SUCCESS",
        format!("Re-applied changes removed from {to}; kept in stash"),
    );
    Outcome::Ok(
        json!({ "branch": to, "restored": true, "message": format!("Your changes were taken off {to} and are safe in the stash \"{stash_name}\".") }),
    )
}

// ---------------- merge one branch into another ----------------

fn issue(
    id: &str,
    category: &str,
    severity: &str,
    title: String,
    explanation: String,
    fix: Option<&str>,
) -> Value {
    json!({ "id": id, "category": category, "severity": severity, "title": title, "explanation": explanation, "fix": fix })
}

pub async fn merge_preview(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    try_out!(guard_account(env, &repo, &g, "merge branches").await);
    let source = try_out!(as_branch_name(p.get("source"), "source branch"));
    let target = try_out!(as_branch_name(p.get("target"), "target branch"));
    if source == target {
        return app(
            "same-branch",
            "Same Branch",
            "Choose two different branches.",
            vec![],
        );
    }
    let full = try_git!(g.status().await);
    if let Some(o) = block_if_busy(&full) {
        return o;
    }
    let st = &full.status;
    let Some(target_oid) = g.try_rev_parse(&format!("refs/heads/{target}")).await else {
        return app(
            "branch-not-found",
            "Target Branch Not Found",
            format!("The local branch \"{target}\" does not exist."),
            vec![],
        );
    };
    let source_local = g.try_rev_parse(&format!("refs/heads/{source}")).await;
    let source_oid = match &source_local {
        Some(o) => Some(o.clone()),
        None => g.try_rev_parse(&format!("refs/remotes/{source}")).await,
    };
    let Some(source_oid) = source_oid else {
        return app(
            "branch-not-found",
            "Source Branch Not Found",
            format!("The branch \"{source}\" does not exist."),
            vec![],
        );
    };

    // ---- Diagnose (all read-only) ----
    let merge_base = try_git!(g.merge_base(&target_oid, &source_oid).await);
    let up_to_date = try_git!(g.is_ancestor(&source_oid, &target_oid).await);
    let ff = !up_to_date && try_git!(g.is_ancestor(&target_oid, &source_oid).await);
    let state = if up_to_date {
        "up-to-date"
    } else if ff {
        "fast-forward"
    } else if merge_base.is_some() {
        "merge"
    } else {
        "unrelated"
    };
    let commits = if up_to_date {
        vec![]
    } else {
        try_git!(
            g.log_range(&format!("{target_oid}..{source_oid}"), 300)
                .await
        )
    };
    let target_only = if up_to_date || ff {
        vec![]
    } else {
        try_git!(
            g.log_range(&format!("{source_oid}..{target_oid}"), 1000)
                .await
        )
    };
    // Without a merge base a three-dot diff is impossible; compare the two trees directly.
    let files = if up_to_date {
        vec![]
    } else {
        try_git!(
            g.name_status(merge_base.as_deref().unwrap_or(&target_oid), &source_oid)
                .await
        )
    };
    let predicted = if state == "merge" || state == "unrelated" {
        try_git!(
            g.predict_merge_conflicts(&target_oid, &source_oid, state == "unrelated")
                .await
        )
    } else {
        Some(vec![])
    };

    let up = branch_upstream(&g, &target).await;
    let remote = match &up {
        Some((r, _)) => try_git!(remote_by_name(&g, r).await),
        None => try_git!(primary_remote(&g, None).await),
    };
    let mut remote_info = Value::Null;
    let mut review_remote = Value::Null;
    let (mut behind_remote, mut can_ff_remote, mut tracking_exists) = (0usize, false, false);
    let mut remote_branch_name = String::new();
    if let Some((name, url)) = &remote {
        let remote_branch = up.as_ref().map_or(target.clone(), |u| u.1.clone());
        let tracking = g
            .try_rev_parse(&format!("refs/remotes/{name}/{remote_branch}"))
            .await;
        if let Some(t) = &tracking {
            if !try_git!(g.is_ancestor(t, &target_oid).await) {
                behind_remote =
                    try_git!(g.log_range(&format!("{target_oid}..{t}"), 500).await).len();
            }
            can_ff_remote = behind_remote > 0 && try_git!(g.is_ancestor(&target_oid, t).await);
        }
        tracking_exists = tracking.is_some();
        remote_info = json!({
            "name": name, "url": redact_secrets(url, &[]), "remoteBranch": remote_branch,
            "trackingExists": tracking_exists, "behindRemote": behind_remote, "canFastForward": can_ff_remote,
        });
        review_remote = json!({ "name": name, "url": url, "remoteBranch": remote_branch, "hasUpstream": up.is_some() });
        remote_branch_name = remote_branch;
    }

    // The source's own remote branch (e.g. local qa vs origin/qa).
    let mut source_remote = Value::Null;
    let mut source_behind = 0usize;
    let mut source_ref = String::new();
    if let (Some(_), Some((rname, _))) = (&source_local, &remote) {
        let s_up = branch_upstream(&g, &source).await;
        source_ref = s_up.map_or(format!("{rname}/{source}"), |(r, b)| format!("{r}/{b}"));
        let oid = g.try_rev_parse(&format!("refs/remotes/{source_ref}")).await;
        let (mut ahead, mut behind) = (0, 0);
        if let Some(o) = &oid {
            ahead = try_git!(g.log_range(&format!("{o}..{source_oid}"), 500).await).len();
            behind = try_git!(g.log_range(&format!("{source_oid}..{o}"), 500).await).len();
        }
        source_behind = behind;
        source_remote = json!({ "ref": source_ref, "exists": oid.is_some(), "localAhead": ahead, "localBehind": behind });
    }

    let mut dirty_files: Vec<String> = Vec::new();
    for f in st.staged.iter().chain(&st.unstaged) {
        let p = path_of(f);
        if !dirty_files.contains(&p) {
            dirty_files.push(p);
        }
    }
    let mut issues: Vec<Value> = Vec::new();
    if state == "unrelated" {
        issues.push(issue(
            "unrelated",
            "history",
            "blocker",
            format!("{source} and {target} have no common history"),
            "Git found no shared ancestor commit (no merge base): the branches were started independently, or one was re-created or rewritten. A normal merge is impossible, and GitHub cannot open a pull request between them directly. You can still combine them with \"Merge anyway\" (Git's --allow-unrelated-histories): every file that exists on both sides with different content becomes a conflict for you to decide.".into(),
            Some("merge-anyway"),
        ));
    }
    if let Some(c) = predicted.as_ref().filter(|c| !c.is_empty()) {
        issues.push(issue(
            "conflicts",
            "git-conflict",
            "warning",
            format!("{} file(s) will conflict", c.len()),
            "Both branches changed the same parts of these files. Stop and resolve them yourself, or let Git keep one side for each conflicting part automatically.".into(),
            Some("resolve-conflicts"),
        ));
    }
    if predicted.is_none() && state != "up-to-date" {
        issues.push(issue(
            "no-prediction",
            "git-conflict",
            "info",
            "Conflicts could not be predicted".into(),
            "This Git version cannot preview merges. Any conflicts appear during the merge and can be resolved in the Conflicts tab.".into(),
            None,
        ));
    }
    if st.branch.as_deref() != Some(target.as_str()) && !dirty_files.is_empty() {
        issues.push(issue(
            "dirty",
            "working-tree",
            "blocker",
            format!("{} uncommitted file(s)", dirty_files.len()),
            format!("The merge happens on {target}, so Git must switch branches, which needs a clean working tree. Commit or stash your changes first."),
            Some("commit-or-stash"),
        ));
    }
    if let Some((rname, _)) = &remote {
        if behind_remote > 0 {
            let rb = &remote_branch_name;
            issues.push(issue(
                "target-behind",
                "remote",
                "warning",
                format!("{target} is {behind_remote} commit(s) behind {rname}/{rb}"),
                if can_ff_remote {
                    format!("Your local {target} is out of date, so publishing would be rejected. It can be moved forward safely (fast-forward, no merge commit) before merging.")
                } else {
                    format!("Your local {target} and {rname}/{rb} have diverged. Pull {target} first, or merge into a new branch and open a pull request.")
                },
                Some(if can_ff_remote { "fast-forward-target" } else { "bridge-pr" }),
            ));
        }
    }
    if source_remote["exists"] == json!(true) && source_behind > 0 {
        issues.push(issue(
            "source-behind",
            "remote",
            "info",
            format!("Local {source} is {source_behind} commit(s) behind {source_ref}"),
            format!("Those newer remote commits are not part of this merge. Pull {source} first if you want them included."),
            None,
        ));
    }
    if let (Some((rname, _)), false) = (&remote, tracking_exists) {
        issues.push(issue(
            "target-untracked",
            "remote",
            "info",
            format!("{rname}/{remote_branch_name} is not known locally"),
            "The remote state is unknown or the branch is new. Fetch to refresh what Git Baba knows about the remote.".into(),
            Some("fetch"),
        ));
    }

    let short_source = match &remote {
        Some((rname, _)) if source_local.is_none() && source.starts_with(&format!("{rname}/")) => {
            source[rname.len() + 1..].to_string()
        }
        _ => source.clone(),
    };
    static BRIDGE: once_cell::sync::Lazy<regex::Regex> =
        once_cell::sync::Lazy::new(|| regex::Regex::new(r"[^A-Za-z0-9._/-]+").unwrap());
    let suggested = BRIDGE
        .replace_all(&format!("merge/{short_source}-into-{target}"), "-")
        .into_owned();
    let head = st.head_oid.clone().filter(|h| !h.is_empty());
    let review = json!({
        "source": source, "target": target, "sourceOid": source_oid, "targetOid": target_oid,
        "currentBranch": st.branch, "headOid": head, "state": state, "remote": review_remote,
    });
    let mut out = json!({
        "confirmationId": confirm::create("branch-merge", &repo.id, review),
        "source": source,
        "target": target,
        "sourceOid": source_oid,
        "targetOid": target_oid,
        "currentBranch": st.branch,
        "state": state,
        "mergeBase": merge_base,
        "sourceOnly": commits.len(),
        "targetOnly": target_only.len(),
        "commits": commits,
        "files": files,
        "predictedConflicts": predicted,
        "dirtyFiles": dirty_files,
        "remote": remote_info,
        "sourceRemote": source_remote,
        "issues": issues,
        "suggestedBridge": suggested,
    });
    let ctx = try_out!(auth_context(env, &repo, remote.as_ref()).await);
    out.as_object_mut().unwrap().extend(ctx);
    Outcome::Ok(out)
}

fn base_name(p: &str) -> String {
    std::path::Path::new(p)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn same_path(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.replace('/', "\\").trim_end_matches('\\').to_lowercase();
    norm(a) == norm(b)
}

pub async fn merge_execute(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    // A merge creates commits: without a git name / email, use the repository's account (as commits do).
    let fallback_identity = merge_identity(env, &repo, &g).await;
    let g = match &fallback_identity {
        Some((n, e)) => g.with_identity(n, e),
        None => g,
    };
    try_out!(guard_account(env, &repo, &g, "merge and push").await);
    try_out!(parse_auth_input(p.get("auth")));
    let return_to_current = try_out!(as_boolean(p.get("returnToCurrent"), "returnToCurrent"));
    let allow_unrelated = p.get("allowUnrelated") == Some(&json!(true));
    let strategy = if truthy(p.get("conflictStrategy")) {
        try_out!(as_enum(
            p.get("conflictStrategy"),
            "conflict strategy",
            &["stop", "prefer-target", "prefer-source"]
        ))
    } else {
        "stop".to_string()
    };
    let bridge = if truthy(p.get("bridge")) {
        Some(try_out!(as_branch_name(
            p.get("bridge"),
            "merge branch name"
        )))
    } else {
        None
    };
    let method = if truthy(p.get("method")) {
        try_out!(as_enum(
            p.get("method"),
            "merge method",
            &["merge", "squash", "rebase"]
        ))
    } else {
        "merge".to_string()
    };
    let custom_message = p
        .get("message")
        .and_then(Value::as_str)
        .map(js::trim)
        .filter(|m| !m.is_empty())
        .map(|m| js::slice_utf16(m, 20_000));
    // A merge branch exists to be published for a pull request.
    let push = if bridge.is_some() {
        true
    } else {
        try_out!(as_boolean(p.get("push"), "push"))
    };
    let id = try_out!(as_id(p.get("confirmationId"), "confirmationId"));
    let r = try_out!(confirm::consume(&id, "branch-merge", &repo.id));
    let s = |k: &str| r[k].as_str().unwrap_or("").to_string();
    let (source, target, source_oid, target_oid, state) = (
        s("source"),
        s("target"),
        s("sourceOid"),
        s("targetOid"),
        s("state"),
    );
    let current = r["currentBranch"].as_str().map(str::to_string);
    let head = r["headOid"].as_str().map(str::to_string);
    let remote: Option<Remote> = r["remote"]["name"].as_str().map(|n| {
        (
            n.to_string(),
            r["remote"]["url"].as_str().unwrap_or("").to_string(),
        )
    });
    let remote_branch_of_target = r["remote"]["remoteBranch"].as_str().map(str::to_string);
    let has_upstream = r["remote"]["hasUpstream"] == json!(true);

    let full = try_git!(g.status().await);
    if let Some(o) = block_if_busy(&full) {
        return o;
    }
    let st = &full.status;
    if st.branch != current || st.head_oid.clone().filter(|h| !h.is_empty()) != head {
        return changed("The current branch");
    }
    if g.try_rev_parse(&format!("refs/heads/{target}"))
        .await
        .as_deref()
        != Some(target_oid.as_str())
    {
        return changed(&target);
    }
    let src_now = match g.try_rev_parse(&format!("refs/heads/{source}")).await {
        Some(o) => Some(o),
        None => g.try_rev_parse(&format!("refs/remotes/{source}")).await,
    };
    if src_now.as_deref() != Some(source_oid.as_str()) {
        return changed(&source);
    }
    if state == "unrelated" && !allow_unrelated {
        return app(
            "unrelated-histories",
            "No Common History",
            format!("{source} and {target} share no history. Tick \"Merge anyway\" to combine them on purpose."),
            vec![],
        );
    }
    if method == "rebase" && state == "unrelated" {
        return app(
            "unrelated-histories",
            "Cannot Rebase",
            format!("{source} and {target} share no history, so there is nothing to rebase onto. Use a merge commit or squash instead."),
            vec![],
        );
    }
    let work_branch = bridge.clone().unwrap_or_else(|| target.clone());
    if let Some(b) = &bridge {
        if g.try_rev_parse(&format!("refs/heads/{b}")).await.is_some() {
            return app(
                "already-exists",
                "Merge Branch Exists",
                format!("A branch named \"{b}\" already exists. Choose another name."),
                vec![],
            );
        }
    }
    let on_target = st.branch.as_deref() == Some(target.as_str());
    // Worktrees: when the target is checked out in another folder, merge there; this folder stays untouched.
    let mut elsewhere: Option<String> = None;
    let mut other: Option<GitService> = None;
    if bridge.is_none() && !on_target {
        let repo_path = repo.path.clone();
        let holder = g.worktree_entries().await.into_iter().find(|w| {
            w.branch.as_deref() == Some(target.as_str())
                && !w.prunable
                && !same_path(&w.path, &repo_path)
        });
        if let Some(h) = holder {
            let wg = match &fallback_identity {
                Some((n, e)) => GitService::new(&h.path, false).with_identity(n, e),
                None => GitService::new(&h.path, false),
            };
            let hs = try_git!(wg.status().await);
            if let Some(o) = block_if_busy(&hs) {
                return o;
            }
            if !hs.status.staged.is_empty() || !hs.status.unstaged.is_empty() {
                return app(
                    "local-changes",
                    "Uncommitted Changes",
                    format!("{target} is checked out in {}, which has uncommitted changes. Commit or stash them there first — nothing was changed.", base_name(&h.path)),
                    vec![],
                );
            }
            elsewhere = Some(h.path);
            other = Some(wg);
        }
    }
    let local_dirty = !st.staged.is_empty() || !st.unstaged.is_empty();
    if elsewhere.is_none() && (bridge.is_some() || !on_target) && local_dirty {
        return app(
            "local-changes",
            "Uncommitted Changes",
            format!("Switching to {work_branch} for the merge needs a clean working tree. Commit or stash your changes first — nothing was changed."),
            vec![],
        );
    }
    if push && remote.is_none() {
        return app(
            "no-remote",
            "No Remote Configured",
            "There is no remote to publish the merge to.",
            vec![],
        );
    }
    // Sign-in is needed only to publish: a local merge (or one that stops at conflicts) needs none.
    let mut resolved = if push || bridge.is_some() {
        try_out!(resolve_for(env, &repo, &g, remote.as_ref(), payload).await)
    } else {
        super::auth::Resolved::local("Not needed — nothing is published".to_string())
    };
    let wgit = other.as_ref().unwrap_or(&g);
    let result: Outcome = async {
        let mut switched = false;
        if let Some(b) = &bridge {
            // New branch at exactly the reviewed target commit; the target itself is not changed.
            try_git!(g.create_branch(b, Some(&target_oid), true).await);
            switched = true;
        } else if elsewhere.is_none() && !on_target {
            try_git!(g.switch_branch(&target).await);
            switched = true;
        }
        let mut outcome = "up-to-date";
        if state != "up-to-date" {
            let prefer = match strategy.as_str() {
                "prefer-target" => Some("ours"),
                "prefer-source" => Some("theirs"),
                _ => None,
            };
            // A fast-forward is already linear: rebase adds nothing, so it simply moves the branch.
            let base = if method == "rebase" && state != "fast-forward" { try_git!(wgit.merge_base(&target_oid, &source_oid).await) } else { None };
            let unrelated = state == "unrelated";
            let conflicts = if method == "squash" {
                let m = custom_message.clone().unwrap_or_else(|| format!("Squashed merge of '{source}' into {target}"));
                try_git!(wgit.squash_merge(&source_oid, &m, unrelated, prefer).await)
            } else if let Some(b) = &base {
                try_git!(wgit.replay_commits(b, &source_oid, prefer).await)
            } else {
                let m = custom_message.clone().unwrap_or_else(|| format!("Merge branch '{source}' into {target}"));
                try_git!(wgit.merge_preferring(&source_oid, Some(&m), unrelated, prefer).await)
            };
            if conflicts {
                let conflicted: Vec<String> = try_git!(wgit.status().await).status.conflicted.iter().map(path_of).collect();
                record_operation(env, &repo, "Merge branch", "WARNING", format!("{source} → {work_branch}: {} conflicted file(s)", conflicted.len()));
                let where_ = match &elsewhere {
                    Some(e) => format!("The merge is waiting in {} (where {work_branch} is checked out); open that folder to resolve it.", base_name(e)),
                    None => format!("You are now on {work_branch}."),
                };
                let after = match &bridge {
                    Some(b) => format!(" Afterwards publish {b} (Push) and open the pull request {b} → {target}."),
                    None => String::new(),
                };
                return Outcome::Ok(json!({
                    "outcome": "conflicts", "bridge": bridge, "newOid": null, "conflicted": conflicted,
                    "pushed": false, "pushError": null, "verifiedRemoteOid": null, "returnedTo": null,
                    "authDescription": resolved.description,
                    "worktreePath": elsewhere,
                    "message": format!("Merging {source} into {work_branch} stopped with conflicts. {where_} Resolve them (or abort the merge) in the Conflicts tab, then Continue; nothing was pushed.{after}"),
                }));
            }
            outcome = if state == "fast-forward" { "fast-forward" } else { "merged" };
        }
        let new_oid = try_git!(wgit.rev_parse("HEAD").await);
        let unrelated_note = if state == "unrelated" { ", unrelated histories" } else { "" };
        let strategy_note = if strategy != "stop" { format!(", conflicts auto-resolved {strategy}") } else { String::new() };
        record_operation(
            env,
            &repo,
            "Merge branch",
            "SUCCESS",
            format!("{source} → {work_branch} ({method}, {outcome}{unrelated_note}{strategy_note}, {})", short8(&new_oid)),
        );

        let (mut pushed, mut push_error, mut verified) = (false, Value::Null, Value::Null);
        let remote_branch = bridge.clone().or(remote_branch_of_target.clone());
        if let (true, Some(rm), Some(rb)) = (push, &remote, &remote_branch) {
            let set_upstream = match &bridge {
                Some(b) => Some(b.as_str()),
                None if has_upstream => None,
                None => Some(target.as_str()),
            };
            let attempt = async {
                wgit.push(&rm.0, &new_oid, rb, resolved.env.clone(), resolved.secrets.clone(), set_upstream, resolved.transport_url.as_deref())
                    .await?;
                verify_published(wgit, rm, rb, &new_oid, &resolved).await
            }
            .await;
            match attempt {
                Ok(v) => {
                    verified = json!(v);
                    pushed = true;
                    record_operation(env, &repo, "Push", "SUCCESS", format!("{work_branch} → {}/{rb} after merge, using {}", rm.0, resolved.description));
                }
                Err(e) => {
                    push_error = friendly_value(&e, "Push");
                    record_operation(env, &repo, "Push", "FAILED", format!("{work_branch} → {}/{rb} after merge, using {}", rm.0, resolved.description));
                }
            }
        }
        let mut returned_to = Value::Null;
        if let (true, true, Some(c)) = (switched, return_to_current, &current) {
            if g.switch_branch(c).await.is_ok() {
                returned_to = json!(c);
            }
        }
        let what = if outcome == "up-to-date" {
            format!("{target} already contained {source}")
        } else {
            let verb = if method == "squash" {
                "squashed into one commit on"
            } else if method == "rebase" && outcome != "fast-forward" {
                "rebased onto"
            } else {
                "merged into"
            };
            let into = match &bridge {
                Some(b) => format!("the new branch {b} (based on {target})"),
                None => target.clone(),
            };
            let ff_note = if outcome == "fast-forward" && method != "squash" { " (fast-forward)" } else { "" };
            format!("{source} was {verb} {into}{ff_note}")
        };
        let where_ = match &elsewhere {
            Some(e) => format!(" in {}, where it is checked out; this folder was not touched", base_name(e)),
            None => String::new(),
        };
        let push_note = if !push {
            " Not pushed (local only).".to_string()
        } else if pushed {
            format!(" Published to {}/{} and verified.", remote.as_ref().map_or("", |r| r.0.as_str()), remote_branch.clone().unwrap_or_default())
        } else {
            " The merge is done locally, but publishing it failed.".to_string()
        };
        Outcome::Ok(json!({
            "outcome": outcome, "bridge": bridge, "newOid": new_oid, "conflicted": [],
            "pushed": pushed, "pushError": push_error, "verifiedRemoteOid": verified, "returnedTo": returned_to,
            "authDescription": resolved.description,
            "message": format!("{what}{where_}.{push_note}"),
        }))
    }
    .await;
    auth::cleanup(env, &mut resolved).await;
    // Failed before merging anything (identity, hooks…): back on the branch the user was on.
    let failed = !matches!(&result, Outcome::Ok(v) if v.get("outcome").is_some());
    if failed && elsewhere.is_none() && bridge.is_none() && !on_target {
        if let (Some(c), Ok(None)) = (&current, g.operation_in_progress().await) {
            if try_git!(g.status().await).status.branch.as_deref() == Some(target.as_str()) {
                let _ = g.switch_branch(c).await;
            }
        }
    }
    result
}

pub async fn fast_forward_branch(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let branch = try_out!(as_branch_name(p.get("branch"), "branch"));
    let Some(local) = g.try_rev_parse(&format!("refs/heads/{branch}")).await else {
        return app(
            "branch-not-found",
            "Branch Not Found",
            format!("The local branch \"{branch}\" does not exist."),
            vec![],
        );
    };
    let up = branch_upstream(&g, &branch).await;
    let remote = match &up {
        Some((r, _)) => Some(r.clone()),
        None => try_git!(primary_remote(&g, None).await).map(|r| r.0),
    };
    let remote_oid = match &remote {
        Some(r) => {
            g.try_rev_parse(&format!(
                "refs/remotes/{r}/{}",
                up.as_ref().map_or(branch.as_str(), |u| u.1.as_str())
            ))
            .await
        }
        None => None,
    };
    let Some(remote_oid) = remote_oid else {
        return app(
            "no-upstream",
            "No Remote Branch",
            format!("There is no remote branch for {branch}. Fetch first."),
            vec![],
        );
    };
    if remote_oid == local {
        return Outcome::Ok(json!({ "from": local, "to": local }));
    }
    if !try_git!(g.is_ancestor(&local, &remote_oid).await) {
        return app(
            "diverged",
            "Branches Have Diverged",
            format!("{branch} has commits that are not on the remote, so it cannot simply move forward. Pull it with a merge or rebase instead."),
            vec![],
        );
    }
    let st = try_git!(g.status().await).status;
    // Checked out: git's own fast-forward refuses to overwrite local changes. Otherwise move the ref atomically.
    if st.branch.as_deref() == Some(branch.as_str()) {
        try_git!(g.merge_fast_forward_only(&remote_oid).await);
    } else {
        try_git!(g.update_branch_ref(&branch, &remote_oid, &local).await);
    }
    record_operation(
        env,
        &repo,
        "Fast-forward branch",
        "SUCCESS",
        format!("{branch} {} → {}", short8(&local), short8(&remote_oid)),
    );
    Outcome::Ok(json!({ "from": local, "to": remote_oid }))
}

// ---------------- create & publish ----------------

fn pending_paths(st: &crate::git::parsers::RepoStatus) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for f in st.staged.iter().chain(&st.unstaged).chain(&st.untracked) {
        let p = path_of(f);
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    out
}

pub async fn publish_preview(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    try_out!(guard_account(env, &repo, &g, "publish a branch").await);
    let name = try_out!(as_branch_name(p.get("name"), "branch name"));
    let base = if truthy(p.get("base")) {
        Some(try_out!(as_branch_name(p.get("base"), "base branch")))
    } else {
        None
    };
    let full = try_git!(g.status().await);
    if let Some(o) = block_if_busy(&full) {
        return o;
    }
    let st = &full.status;
    let mut base_ref: Option<String> = None;
    let base_oid: String;
    if let Some(b) = &base {
        let mut oid = g.try_rev_parse(&format!("refs/heads/{b}")).await;
        if oid.is_some() {
            base_ref = Some(format!("refs/heads/{b}"));
        } else {
            oid = g.try_rev_parse(&format!("refs/remotes/{b}")).await;
            if oid.is_some() {
                base_ref = Some(format!("refs/remotes/{b}"));
            }
        }
        // A commit chosen in Git History: commits never move, so there is no ref to re-check.
        let is_hash = (b.len() == 40 || b.len() == 64)
            && b.bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c));
        if oid.is_none() && is_hash {
            oid = g.try_rev_parse(&format!("{b}^{{commit}}")).await;
        }
        let Some(o) = oid else {
            return app(
                "branch-not-found",
                "Base Branch Not Found",
                format!("The branch \"{b}\" does not exist."),
                vec![],
            );
        };
        base_oid = o;
    } else {
        let Some(h) = st.head_oid.clone().filter(|h| !h.is_empty()) else {
            return app(
                "no-commits",
                "No Commits Yet",
                "Create a first commit before creating branches.",
                vec![],
            );
        };
        base_oid = h;
    }
    let local_oid = g.try_rev_parse(&format!("refs/heads/{name}")).await;
    if local_oid.is_none() {
        if let Some(clash) = try_git!(g.branch_name_clash(&name).await) {
            return history_err(crate::git::branches::branch_clash_error(&name, &clash));
        }
    }
    if let Some(l) = &local_oid {
        if !try_git!(g.is_ancestor(&base_oid, l).await) {
            return app(
                "already-exists",
                "Branch Already Exists",
                format!("A different branch named \"{name}\" already exists locally. Choose another name."),
                vec![],
            );
        }
    }
    let Some(remote) = try_git!(primary_remote(&g, None).await) else {
        return app(
            "no-remote",
            "No Remote Configured",
            "Publishing needs a remote. Add one in Settings, or use \"Create locally\".",
            vec!["open-settings"],
        );
    };
    let pending = pending_paths(st);
    // The changes come along on a switch (git refuses if they would collide), so they can be committed there.
    let can_commit_pending = !pending.is_empty();
    let subject = match try_git!(g.parent_of(&base_oid).await) {
        Some(par) => g
            .log_range(&format!("{par}..{base_oid}"), 1)
            .await
            .ok()
            .and_then(|l| l.into_iter().next())
            .map(|c| c.subject)
            .unwrap_or_default(),
        None => String::new(),
    };
    let head = st.head_oid.clone().filter(|h| !h.is_empty());
    let review = json!({
        "name": name, "baseRef": base_ref, "baseOid": base_oid, "localOid": local_oid,
        "currentBranch": st.branch, "headOid": head, "pending": pending, "canCommitPending": can_commit_pending,
        "remote": { "name": remote.0, "url": remote.1 },
    });
    let tracking = g
        .try_rev_parse(&format!("refs/remotes/{}/{name}", remote.0))
        .await
        .is_some();
    let mut out = json!({
        "confirmationId": confirm::create("branch-publish", &repo.id, review),
        "name": name,
        "base": base.clone().or(st.branch.clone()).unwrap_or_else(|| "HEAD".into()),
        "baseOid": base_oid,
        "baseSubject": subject,
        "currentBranch": st.branch,
        "localExists": local_oid.is_some(),
        "localOid": local_oid,
        "remote": { "name": remote.0, "url": redact_secrets(&remote.1, &[]) },
        "remoteTrackingExists": tracking,
        "pendingFiles": pending,
        "canCommitPending": can_commit_pending,
    });
    let ctx = try_out!(auth_context(env, &repo, Some(&remote)).await);
    out.as_object_mut().unwrap().extend(ctx);
    Outcome::Ok(out)
}

pub async fn publish_execute(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    try_out!(guard_account(env, &repo, &g, "publish a branch").await);
    try_out!(parse_auth_input(p.get("auth")));
    let switch_to = try_out!(as_boolean(p.get("switchTo"), "switchTo"));
    let commit_message = if truthy(p.get("commitMessage")) {
        Some(try_out!(as_string(
            p.get("commitMessage"),
            "Commit message",
            StrOpts {
                max: 20_000,
                ..Default::default()
            }
        )))
    } else {
        None
    };
    let changes = match p.get("changes") {
        None => None,
        Some(v) => Some(try_out!(as_enum(
            Some(v),
            "changes",
            &["carry", "stash", "leave"]
        ))),
    };
    if commit_message.is_some() && changes.as_deref().is_some_and(|c| c != "carry") {
        return app(
            "cannot-commit-pending",
            "Nothing To Commit There",
            "Your changes only reach the new branch when they come along with it. Choose \"Bring them along\" to commit them there.",
            vec![],
        );
    }
    let id = try_out!(as_id(p.get("confirmationId"), "confirmationId"));
    let r = try_out!(confirm::consume(&id, "branch-publish", &repo.id));
    let s = |k: &str| r[k].as_str().map(str::to_string);
    let name = s("name").unwrap_or_default();
    let base_oid = s("baseOid").unwrap_or_default();
    let local_oid = s("localOid");
    let remote: Remote = (
        r["remote"]["name"].as_str().unwrap_or("").to_string(),
        r["remote"]["url"].as_str().unwrap_or("").to_string(),
    );
    let pending: Vec<String> = r["pending"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    let full = try_git!(g.status().await);
    if let Some(o) = block_if_busy(&full) {
        return o;
    }
    let st = &full.status;
    if st.branch != s("currentBranch")
        || st.head_oid.clone().filter(|h| !h.is_empty()) != s("headOid")
    {
        return changed("The current branch");
    }
    if let Some(base_ref) = s("baseRef") {
        if g.try_rev_parse(&base_ref).await.as_deref() != Some(base_oid.as_str()) {
            return changed("The base branch");
        }
    }
    if g.try_rev_parse(&format!("refs/heads/{name}")).await != local_oid {
        return changed(&format!("The branch {name}"));
    }
    if commit_message.is_some() {
        if r["canCommitPending"] != json!(true) {
            return app(
                "cannot-commit-pending",
                "Cannot Commit Pending Changes",
                "Pending changes can only be committed when the new branch starts from the current commit.",
                vec![],
            );
        }
        if pending_paths(st) != pending {
            return changed("Your uncommitted changes");
        }
        let identity = g.identity().await;
        if identity.name.as_deref().unwrap_or("").is_empty()
            || identity.email.as_deref().unwrap_or("").is_empty()
        {
            return app(
                "identity-missing",
                "Git Identity Not Configured",
                "Set your name and email before committing.",
                vec!["set-identity"],
            );
        }
    }
    let mut resolved = try_out!(resolve_for(env, &repo, &g, Some(&remote), payload).await);
    let current = st.branch.clone();
    let attempt: Result<Value, HistoryError> = async {
        let checkout = match &changes {
            Some(c) => c != "leave",
            None => switch_to || commit_message.is_some(),
        };
        let mut stashed: Option<String> = None;
        let from = current.clone().unwrap_or_else(|| "HEAD".into());
        if local_oid.is_none() {
            let how = changes.clone().unwrap_or_else(|| {
                if checkout {
                    "carry".into()
                } else {
                    "leave".into()
                }
            });
            stashed = g
                .create_branch_with_changes(&name, Some(&base_oid), &how, &from)
                .await?;
        } else if checkout && current.as_deref() != Some(name.as_str()) {
            if changes.as_deref() == Some("stash") && !pending.is_empty() {
                let message = format!("Git Baba: changes left on {from} when switching to {name}");
                let stash_oid = g.stash_all(&message).await?;
                if let Err(e) = g.switch_branch(&name).await {
                    if !g.stash_apply_commit(&stash_oid).await? {
                        g.stash_drop_commit(&stash_oid).await?;
                    }
                    return Err(e);
                }
                stashed = Some(message);
            } else {
                g.switch_branch(&name).await?;
            }
        }
        if let Some(m) = &stashed {
            record_operation(
                env,
                &repo,
                "Stash",
                "SUCCESS",
                format!("Changes on {from} stashed before switching to {name} (\"{m}\")"),
            );
        }
        // The branch must contain exactly the reviewed base state (or build on it, when reused).
        let mut oid = g.rev_parse(&format!("refs/heads/{name}")).await?;
        if oid != base_oid && !g.is_ancestor(&base_oid, &oid).await? {
            return Err(HistoryError::App(friendly(
                "changed-since-review",
                "Changed Since Review",
                format!(
                    "The branch {name} changed after you reviewed this operation. Review it again."
                ),
                vec![],
            )));
        }
        let mut committed = Value::Null;
        if let Some(m) = &commit_message {
            g.stage_all().await?;
            let c = g.commit(m, "none", false, None).await?;
            oid = g.rev_parse(&format!("refs/heads/{name}")).await?;
            if let Some(c) = &c {
                record_operation(
                    env,
                    &repo,
                    "Commit",
                    "SUCCESS",
                    format!(
                        "{} \"{}\" on new branch {name} (unsigned)",
                        c.short_hash.as_deref().unwrap_or(""),
                        c.subject
                    ),
                );
            }
            committed = json!(c);
        }
        let out = g
            .push(
                &remote.0,
                &oid,
                &name,
                resolved.env.clone(),
                resolved.secrets.clone(),
                Some(&name),
                resolved.transport_url.as_deref(),
            )
            .await?;
        let verified = verify_published(&g, &remote, &name, &oid, &resolved).await?;
        let summary = format!(
            "{name} created from {} and published to {}/{name} using {}",
            short8(&base_oid),
            remote.0,
            resolved.description
        );
        record_operation(
            env,
            &repo,
            "Create & publish branch",
            "SUCCESS",
            summary.clone(),
        );
        let secrets: Vec<&str> = resolved.secrets.iter().map(String::as_str).collect();
        let shown = redact_secrets(&out, &secrets);
        Ok(json!({
            "branch": name, "oid": oid, "remote": remote.0, "verifiedRemoteOid": verified,
            "committed": committed, "stashed": stashed,
            "switched": checkout || current.as_deref() == Some(name.as_str()),
            "authDescription": resolved.description,
            "summary": if shown.is_empty() { summary } else { shown },
        }))
    }
    .await;
    let result = match attempt {
        Ok(v) => Outcome::Ok(v),
        Err(e) => {
            record_operation(
                env,
                &repo,
                "Create & publish branch",
                "FAILED",
                format!("{name} using {}", resolved.description),
            );
            let mut f = friendly_value(&e, "Publish branch");
            if g.try_rev_parse(&format!("refs/heads/{name}"))
                .await
                .is_some()
            {
                let m = f["message"].as_str().unwrap_or("").to_string();
                f["message"] = json!(format!("{m} The branch “{name}” exists locally but is NOT published. Fix the problem and choose Create & Publish again — the local branch is reused."));
            }
            Outcome::Error(f)
        }
    };
    auth::cleanup(env, &mut resolved).await;
    result
}

// ---------------- delete ----------------

pub async fn delete_preview(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let branch = try_out!(as_branch_name(p.get("branch"), "branch"));
    let kind = try_out!(as_enum(p.get("kind"), "kind", &["local", "remote"]));
    let st = try_git!(g.status().await).status;
    try_git!(g.remotes().await);
    let mut local_name: Option<String> = None;
    let mut remote: Option<Remote> = None;
    let mut remote_branch: Option<String> = None;
    if kind == "local" {
        local_name = Some(branch.clone());
        if let Some((rname, rb)) = branch_upstream(&g, &branch).await {
            remote = try_git!(remote_by_name(&g, &rname).await);
            remote_branch = Some(rb);
        } else if let Some(r) = try_git!(primary_remote(&g, None).await) {
            if g.try_rev_parse(&format!("refs/remotes/{}/{branch}", r.0))
                .await
                .is_some()
            {
                remote = Some(r);
                remote_branch = Some(branch.clone());
            }
        }
    } else {
        let Some(r) = try_git!(remote_prefix_of(&g, &branch).await) else {
            return app(
                "branch-not-found",
                "Remote Not Found",
                format!("No remote matches \"{branch}\"."),
                vec![],
            );
        };
        let rb = branch[r.0.len() + 1..].to_string();
        if g.try_rev_parse(&format!("refs/heads/{rb}")).await.is_some() {
            local_name = Some(rb.clone());
        }
        remote_branch = Some(rb);
        remote = Some(r);
    }

    let mut local = Value::Null;
    let mut review_local = Value::Null;
    if let Some(ln) = &local_name {
        let Some(oid) = g.try_rev_parse(&format!("refs/heads/{ln}")).await else {
            return app(
                "branch-not-found",
                "Branch Not Found",
                format!("The local branch \"{ln}\" does not exist."),
                vec![],
            );
        };
        let up = branch_upstream(&g, ln).await;
        let up_oid = match &up {
            Some((r, b)) => g.try_rev_parse(&format!("refs/remotes/{r}/{b}")).await,
            None => None,
        };
        let current = st.branch.as_deref() == Some(ln.as_str());
        let head = st.head_oid.clone().filter(|h| !h.is_empty());
        let mut merged = match &head {
            Some(h) if !current => try_git!(g.is_ancestor(&oid, h).await),
            _ => false,
        };
        if !merged {
            if let Some(u) = &up_oid {
                merged = try_git!(g.is_ancestor(&oid, u).await);
            }
        }
        let upstream = up.map(|(r, b)| format!("{r}/{b}"));
        local = json!({ "name": ln, "oid": oid, "current": current, "merged": merged, "upstream": upstream });
        review_local = json!({ "name": ln, "oid": oid, "current": current, "merged": merged });
    }

    let mut remote_info = Value::Null;
    let mut review_remote = Value::Null;
    if let (Some((rname, url)), Some(rb)) = (&remote, &remote_branch) {
        let tracking_ref = format!("refs/remotes/{rname}/{rb}");
        let oid = g.try_rev_parse(&tracking_ref).await;
        let is_default =
            try_git!(g.remote_default_branch(rname).await).as_deref() == Some(rb.as_str());
        let (mut unique, mut unique_with_local) = (0, 0);
        if oid.is_some() {
            unique = try_git!(
                g.unique_commit_count(&tracking_ref, std::slice::from_ref(&tracking_ref))
                    .await
            );
            let mut ex = vec![tracking_ref.clone()];
            if let Some(ln) = &local_name {
                ex.push(format!("refs/heads/{ln}"));
            }
            unique_with_local = try_git!(g.unique_commit_count(&tracking_ref, &ex).await);
        }
        remote_info = json!({
            "name": rname, "url": redact_secrets(url, &[]), "branch": rb, "oid": oid, "isDefault": is_default,
            "uniqueCommits": unique, "uniqueCommitsWithLocal": unique_with_local,
        });
        review_remote = json!({ "name": rname, "url": url, "branch": rb, "isDefault": is_default });
    }
    let review = json!({ "local": review_local, "remote": review_remote });
    let mut out = json!({
        "confirmationId": confirm::create("branch-delete", &repo.id, review),
        "local": local,
        "remote": remote_info,
    });
    let ctx = try_out!(auth_context(env, &repo, remote.as_ref()).await);
    out.as_object_mut().unwrap().extend(ctx);
    Outcome::Ok(out)
}

pub async fn delete_execute(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    try_out!(as_confirmed(p.get("confirmed")));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    try_out!(parse_auth_input(p.get("auth")));
    let delete_local = try_out!(as_boolean(p.get("deleteLocal"), "deleteLocal"));
    let delete_remote = try_out!(as_boolean(p.get("deleteRemote"), "deleteRemote"));
    let force = try_out!(as_boolean(p.get("force"), "force"));
    let id = try_out!(as_id(p.get("confirmationId"), "confirmationId"));
    let r = try_out!(confirm::consume(&id, "branch-delete", &repo.id));
    let local = r["local"].as_object().map(|l| {
        (
            l["name"].as_str().unwrap_or("").to_string(),
            l["oid"].as_str().unwrap_or("").to_string(),
            l["merged"] == json!(true),
        )
    });
    let remote = r["remote"].as_object().map(|x| {
        (
            (
                x["name"].as_str().unwrap_or("").to_string(),
                x["url"].as_str().unwrap_or("").to_string(),
            ),
            x["branch"].as_str().unwrap_or("").to_string(),
            x["isDefault"] == json!(true),
        )
    });
    if !delete_local && !delete_remote {
        return app(
            "invalid-input",
            "Nothing Selected",
            "Choose the local and/or remote branch to delete.",
            vec![],
        );
    }
    if delete_local && local.is_none() {
        return app(
            "invalid-input",
            "No Local Branch",
            "There is no local branch to delete.",
            vec![],
        );
    }
    if delete_remote && remote.is_none() {
        return app(
            "invalid-input",
            "No Remote Branch",
            "There is no remote branch to delete.",
            vec![],
        );
    }
    let st = try_git!(g.status().await).status;
    if let (true, Some((ln, oid, merged))) = (delete_local, &local) {
        if st.branch.as_deref() == Some(ln.as_str()) {
            return app(
                "current-branch",
                "Branch Is Checked Out",
                format!("You are on {ln}. Switch to another branch before deleting it."),
                vec![],
            );
        }
        if g.try_rev_parse(&format!("refs/heads/{ln}"))
            .await
            .as_deref()
            != Some(oid.as_str())
        {
            return changed(&format!("The branch {ln}"));
        }
        if !merged && !force {
            return app(
                "branch-not-merged",
                "Branch Not Fully Merged",
                format!("{ln} has commits that are not merged into the current branch or its upstream. Confirm a forced delete if you really want to lose them."),
                vec![],
            );
        }
    }
    if let (true, Some(((rname, _), rb, true))) = (delete_remote, &remote) {
        return app(
            "default-branch-delete",
            "Cannot Delete the Default Branch",
            format!("{rname}/{rb} is the repository's default branch. Change the default branch on GitHub first."),
            vec![],
        );
    }

    let mut messages: Vec<String> = Vec::new();
    let (mut remote_deleted, mut remote_missing, mut local_deleted) = (false, false, false);
    let mut resolved = match (delete_remote, &remote) {
        (true, Some((rm, _, _))) => Some(try_out!(
            resolve_for(env, &repo, &g, Some(rm), payload).await
        )),
        _ => None,
    };
    let result: Outcome = async {
        // Remote first: if the remote refuses (protected, no permission), nothing local has changed yet.
        if let (Some(((rname, url), rb, _)), Some(res)) = (&remote, &resolved) {
            let rm = (rname.clone(), url.clone());
            let attempt: Result<(), HistoryError> = async {
                // Ask the server first: a branch that is already gone is reported as such, not as "deleted".
                if g.ls_remote_branch(rname, rb, res.env.clone(), res.secrets.clone(), res.transport_url.as_deref()).await?.is_some() {
                    g.delete_remote_branch(rname, rb, res.env.clone(), res.secrets.clone(), res.transport_url.as_deref()).await?;
                } else {
                    remote_missing = true;
                    g.drop_tracking_ref(rname, rb).await;
                }
                Ok(())
            }
            .await;
            if let Err(e) = attempt {
                let f = friendly_value(&e, "Delete remote branch");
                if f["code"] != "remote-branch-missing" {
                    record_operation(env, &repo, "Delete remote branch", "FAILED", format!("{rname}/{rb} using {}", res.description));
                    return history_err(e);
                }
                remote_missing = true;
                g.drop_tracking_ref(rname, rb).await;
            }
            let still = try_git!(g.ls_remote_branch(&rm.0, rb, res.env.clone(), res.secrets.clone(), res.transport_url.as_deref()).await);
            if still.is_some() {
                return app(
                    "delete-unverified",
                    "Remote Branch Still Exists",
                    format!("{rname}/{rb} still exists on the remote after deleting it."),
                    vec![],
                );
            }
            remote_deleted = !remote_missing;
            messages.push(if remote_missing {
                format!("{rname}/{rb} was already gone on the remote; the stale reference was removed.")
            } else {
                format!("Deleted {rname}/{rb} on the remote (verified).")
            });
            record_operation(env, &repo, "Delete remote branch", "SUCCESS", format!("{rname}/{rb} using {}", res.description));
        }
        if let (true, Some((ln, _, _))) = (delete_local, &local) {
            if let Err(e) = g.delete_branch(ln, force).await {
                if remote_deleted || remote_missing {
                    let mut f = friendly_value(&e, "Delete branch");
                    let m = f["message"].as_str().unwrap_or("").to_string();
                    f["message"] = json!(format!("{m} (The remote branch was already deleted; the local branch {ln} still exists.)"));
                    return Outcome::Error(f);
                }
                return history_err(e);
            }
            local_deleted = true;
            messages.push(format!("Deleted the local branch {ln}{}.", if force { " (forced)" } else { "" }));
            record_operation(env, &repo, if force { "Force delete branch" } else { "Delete branch" }, "SUCCESS", ln.clone());
        }
        Outcome::Ok(json!({
            "localDeleted": local_deleted,
            "remoteDeleted": remote_deleted,
            "remoteMissing": remote_missing,
            "authDescription": resolved.as_ref().map(|r| r.description.clone()),
            "messages": messages,
        }))
    }
    .await;
    if let Some(res) = resolved.as_mut() {
        auth::cleanup(env, res).await;
    }
    result
}

/// The identity a merge commits with when git has none configured: the repository's account.
pub(super) async fn merge_identity(
    env: &Env,
    repo: &Repo,
    g: &GitService,
) -> Option<(String, String)> {
    let i = g.identity().await;
    if !i.name.as_deref().unwrap_or("").is_empty() && !i.email.as_deref().unwrap_or("").is_empty() {
        return None;
    }
    let a = super::accounts::account_author(env, repo, g).await?;
    Some((
        a["name"].as_str()?.to_string(),
        a["email"].as_str()?.to_string(),
    ))
}
