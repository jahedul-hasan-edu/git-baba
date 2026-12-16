//! commit:prepare and commit:execute (src/main/ipc/handlers.ts): review exactly what is staged,
//! then commit only if nothing changed since the review.

use super::accounts::{account_author, guard_account};
use super::common::{
    as_enum, as_id, as_object, as_string, git_repo, record_operation, Friendly, Outcome, Repo,
    StrOpts,
};
use super::{confirm, Env};
use crate::git::commit::{signing_default, signing_options};
use crate::git::history::HistoryError;
use crate::git::service::GitService;
use serde_json::{json, Map, Value};
use std::path::Path;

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
            Err(e) => return Outcome::Git(e),
        }
    };
}

fn app(code: &'static str, title: &str, message: &str, actions: Vec<&'static str>) -> Outcome {
    Outcome::Err(Friendly {
        code,
        title: title.into(),
        message: message.into(),
        actions,
        ..Default::default()
    })
}

/// `savedSshKey(repo)`: the key file chosen in the repository's settings, if it is still a key.
pub(super) fn saved_ssh_key(repo: &Repo) -> Value {
    let Some(p) = repo.settings["sshKeyPath"]
        .as_str()
        .filter(|p| !p.is_empty())
    else {
        return Value::Null;
    };
    let Some(d) = crate::ssh_key::inspect(Path::new(p)) else {
        return Value::Null;
    };
    let file_name = Path::new(p)
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    json!({ "fileName": file_name, "path": p, "encrypted": d.encrypted, "fingerprint": d.fingerprint })
}

pub async fn prepare(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    try_out!(guard_account(env, &repo, &g, "commit").await);
    build_preview(env, &repo, &g, "commit").await
}

/// `buildCommitPreview(repo, git, kind)`: "continue" (finishing a merge/rebase) skips the checks
/// that only apply to a new commit.
pub(super) async fn build_preview(
    env: &Env,
    repo: &Repo,
    g: &GitService,
    kind: &'static str,
) -> Outcome {
    let status = try_git!(g.status().await);
    let st = &status.status;
    if kind != "commit" {
        // no commit-only checks
    } else if status.operation == Some("rebase") {
        return app(
            "rebase-in-progress",
            "Rebase in Progress",
            "Finish the rebase from the Conflicts view instead of creating a new commit.",
            vec!["resolve-conflicts"],
        );
    }
    if !st.conflicted.is_empty() {
        return app(
            "conflict",
            "Unresolved Conflicts",
            "Resolve all conflicts before committing.",
            vec!["resolve-conflicts"],
        );
    }
    if st.staged.is_empty() && status.operation != Some("merge") {
        return app(
            "nothing-to-commit",
            "Nothing to Commit",
            "Stage at least one file before committing.",
            vec![],
        );
    }
    let identity = g.identity().await;
    let options = signing_options(&identity);
    let method = |o: &Value| o["method"].as_str().unwrap_or("").to_string();
    let signed = options.get(1).map(method);
    let default = signing_default(
        repo.settings["commitSigning"].as_str(),
        identity.commit_gpg_sign,
        signed.as_deref(),
    );
    let review = json!({
        "fingerprint": try_git!(g.staged_fingerprint().await),
        "headOid": st.head_oid,
        "fileCount": st.staged.len(),
        "signingAllowed": options.iter().map(method).collect::<Vec<_>>(),
    });
    let confirmation_id = confirm::create(kind, &repo.id, review);
    let mut out = Map::new();
    out.insert("confirmationId".into(), json!(confirmation_id));
    if let Some(n) = &repo.name {
        out.insert("repoName".into(), json!(n));
    }
    out.insert("branch".into(), json!(st.branch));
    out.insert("files".into(), json!(st.staged));
    out.insert("identity".into(), json!(identity));
    out.insert("signingOptions".into(), json!(options));
    out.insert("defaultSigning".into(), json!(default));
    if let Some(h) = repo.settings.get("runHooks") {
        out.insert("hooksEnabled".into(), h.clone());
    }
    out.insert("operation".into(), json!(status.operation));
    out.insert("savedSshKey".into(), saved_ssh_key(repo));
    out.insert(
        "accountAuthor".into(),
        account_author(env, repo, g).await.unwrap_or(Value::Null),
    );
    Outcome::Ok(Value::Object(out))
}

pub async fn execute(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let message = try_out!(as_string(
        p.get("message"),
        "Commit message",
        StrOpts {
            max: 20_000,
            ..Default::default()
        }
    ));
    let signing = try_out!(as_enum(
        p.get("signing"),
        "signing",
        &["none", "gpg", "ssh", "x509"]
    ));
    let amend = p.get("amend") == Some(&Value::Bool(true));
    try_out!(guard_account(env, &repo, &g, "commit").await);
    let wants_account = p.get("authorAccount") == Some(&Value::Bool(true));
    let as_account = if wants_account {
        account_author(env, &repo, &g).await
    } else {
        None
    };
    if wants_account && as_account.is_none() {
        return app(
            "changed-since-review",
            "Account Changed",
            "The active account changed after you reviewed the commit. Review it again.",
            vec![],
        );
    }

    // verifyCommitReview
    let review = match verify_review(&repo, &g, "commit", p.get("confirmationId"), &signing).await {
        Ok(r) => r,
        Err(o) => return o,
    };
    let file_count = review["fileCount"].as_u64().unwrap_or(0);

    let (name, email) = match &as_account {
        Some(a) => (
            a["name"].as_str().map(str::to_string),
            a["email"].as_str().map(str::to_string),
        ),
        None => {
            let i = g.identity().await;
            (i.name, i.email)
        }
    };
    if name.as_deref().unwrap_or("").is_empty() || email.as_deref().unwrap_or("").is_empty() {
        return app(
            "identity-missing",
            "Git Identity Not Configured",
            "Set your name and email before committing.",
            vec!["set-identity"],
        );
    }
    if amend {
        // Amending rewrites the last commit: only while it exists locally only.
        let Some(head) = review["headOid"].as_str() else {
            return app(
                "no-commits",
                "No Commit to Amend",
                "Make a first commit, then you can amend it.",
                vec![],
            );
        };
        match g.is_on_remote(head).await {
            Ok(false) => {}
            Ok(true) => {
                return app(
                    "already-pushed",
                    "Last Commit Already Pushed",
                    "The last commit is already on the remote. Amending it would rewrite shared history — make a new commit instead.",
                    vec![],
                )
            }
            Err(HistoryError::App(f)) => return Outcome::Err(f),
            Err(HistoryError::Git(e)) => return Outcome::Git(e),
        }
    }
    let author = as_account.as_ref().map(|_| {
        (
            name.as_deref().unwrap_or(""),
            email.as_deref().unwrap_or(""),
        )
    });
    match g.commit(&message, &signing, amend, author).await {
        Ok(commit) => {
            let signed = if signing == "none" {
                "unsigned".to_string()
            } else {
                format!("{signing} signed")
            };
            let (short, subject) = match &commit {
                Some(c) => (
                    c.short_hash.clone().unwrap_or_else(|| "undefined".into()),
                    c.subject.clone(),
                ),
                None => ("undefined".into(), "undefined".into()),
            };
            let summary = format!("{short} \"{subject}\" ({file_count} file(s), {signed})");
            record_operation(
                env,
                &repo,
                if amend { "Amend commit" } else { "Commit" },
                "SUCCESS",
                summary,
            );
            match commit {
                Some(c) => Outcome::Ok(json!(c)),
                None => Outcome::Done,
            }
        }
        Err(e) => {
            record_operation(
                env,
                &repo,
                "Commit",
                "FAILED",
                format!("{file_count} file(s)"),
            );
            Outcome::Git(e)
        }
    }
}

/// `verifyCommitReview`: the confirmation of `kind` exists, nothing staged and HEAD did not move,
/// and the signing method was one offered.
pub(super) async fn verify_review(
    repo: &Repo,
    g: &GitService,
    kind: &'static str,
    confirmation_id: Option<&Value>,
    signing: &str,
) -> Result<Value, Outcome> {
    let id = as_id(confirmation_id, "confirmationId").map_err(Outcome::Err)?;
    let review = confirm::consume(&id, kind, &repo.id).map_err(Outcome::Err)?;
    let status = g.status().await.map_err(Outcome::Git)?;
    let fingerprint = g.staged_fingerprint().await.map_err(Outcome::Git)?;
    if review["fingerprint"].as_str() != Some(fingerprint.as_str())
        || review["headOid"] != json!(status.status.head_oid)
    {
        return Err(app(
            "changed-since-review",
            "Changes Modified Since Review",
            "The staged files changed after you reviewed them. Review the commit again so you confirm exactly what will be committed.",
            vec![],
        ));
    }
    let allowed = review["signingAllowed"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|m| m.as_str() == Some(signing));
    if !allowed {
        return Err(Outcome::Err(Friendly::invalid(
            "That signing method is not available for this repository",
        )));
    }
    Ok(review)
}
