//! Repository settings kept in Git (handlers.ts `git:setIdentity`, `git:removeRemote`,
//! `git:changeStats`).

use super::common::{
    as_confirmed, as_line, as_object, git_repo, record_operation, Friendly, Outcome, StrOpts,
};
use super::Env;
use crate::git::history::HistoryError;
use crate::git::push::is_valid_remote_name;
use crate::redact::redact_secrets;
use serde_json::Value;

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
            Err(e) => {
                return match HistoryError::from(e) {
                    HistoryError::App(f) => Outcome::Err(f),
                    HistoryError::Git(e) => Outcome::Git(e),
                }
            }
        }
    };
}

/// `isValidEmail`.
fn is_valid_email(email: &str) -> bool {
    let Some((a, b)) = email.split_once('@') else {
        return false;
    };
    let ok = |s: &str| {
        !s.is_empty()
            && !s
                .chars()
                .any(|c| c.is_whitespace() || c == '@' || c == '<' || c == '>')
    };
    ok(a) && ok(b) && email.encode_utf16().count() <= 254
}

/// `asRemoteName`.
fn as_remote_name(v: Option<&Value>) -> Result<String, Friendly> {
    let r = as_line(
        v,
        "remote",
        StrOpts {
            max: 64,
            ..Default::default()
        },
    )?;
    if !is_valid_remote_name(&r) {
        return Err(Friendly::invalid(format!(
            "\"{r}\" is not a valid remote name"
        )));
    }
    Ok(r)
}

/// The remotes, credentials in URLs redacted.
async fn redacted_remotes(git: &crate::git::service::GitService) -> Outcome {
    let mut list = try_git!(git.remotes().await);
    for r in &mut list {
        r.fetch_url = redact_secrets(&r.fetch_url, &[]);
        r.push_url = redact_secrets(&r.push_url, &[]);
    }
    Outcome::Ok(serde_json::to_value(list).unwrap_or(Value::Null))
}

pub async fn set_identity(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, git) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let name = try_out!(as_line(
        p.get("name"),
        "Name",
        StrOpts {
            max: 200,
            ..Default::default()
        }
    ));
    let email = try_out!(as_line(
        p.get("email"),
        "Email",
        StrOpts {
            max: 254,
            ..Default::default()
        }
    ));
    if !is_valid_email(&email) {
        return Outcome::Err(Friendly::invalid("Enter a valid email address"));
    }
    try_git!(git.set_identity(&name, &email).await);
    record_operation(
        env,
        &repo,
        "Configure identity",
        "SUCCESS",
        "user.name / user.email set for this repository".into(),
    );
    Outcome::Ok(serde_json::to_value(git.identity().await).unwrap_or(Value::Null))
}

pub async fn remove_remote(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    try_out!(as_confirmed(p.get("confirmed")));
    let (repo, git) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let name = try_out!(as_remote_name(p.get("name")));
    try_git!(git.remove_remote(&name).await);
    record_operation(env, &repo, "Remove remote", "SUCCESS", name);
    redacted_remotes(&git).await
}

pub async fn set_remote(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, git) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let name = try_out!(as_remote_name(p.get("name")));
    let url = try_out!(as_line(
        p.get("url"),
        "Remote URL",
        StrOpts {
            max: 2048,
            ..Default::default()
        }
    ));
    try_git!(git.set_remote(&name, &url).await);
    // A GitHub App linked to the old repository cannot authenticate the new one.
    let app = &repo.settings["githubApp"];
    if name == "origin" && super::common::truthy(Some(app)) {
        let next = crate::git::remote_url::parse_remote_url(&url, &["github.com"]);
        let low = |v: Option<&str>| v.map(str::to_lowercase);
        let same = |field: Option<String>, key: &str| {
            low(field.as_deref()) == low(app[key].as_str()) && field.is_some()
        };
        let (owner, name_) = next.map(|n| (n.owner, n.repo)).unwrap_or((None, None));
        if !(same(owner, "owner") && same(name_, "repo")) {
            let _ = super::auth::ask(
                env,
                serde_json::json!({ "op": "unlinkApp", "repoId": repo.id }),
            )
            .await;
        }
    }
    record_operation(
        env,
        &repo,
        "Configure remote",
        "SUCCESS",
        format!("{name} → {}", redact_secrets(&url, &[])),
    );
    redacted_remotes(&git).await
}

pub async fn change_stats(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (_, git) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    Outcome::Ok(git.change_stats().await)
}

#[cfg(test)]
mod tests {
    use super::is_valid_email;

    #[test]
    fn validates_email() {
        assert!(is_valid_email("a@b"));
        assert!(!is_valid_email("a b@c"));
        assert!(!is_valid_email("a@b@c"));
        assert!(!is_valid_email("@b"));
    }
}
