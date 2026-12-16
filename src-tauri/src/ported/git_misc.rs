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
            crate::stores::repos::update_settings(&env.user_data, &repo.id, &[("githubApp", None)]);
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

pub async fn history_list(_payload: &Value, env: &Env) -> Outcome {
    Outcome::Ok(Value::Array(crate::stores::history::list(&env.user_data)))
}

pub async fn history_clear(_payload: &Value, env: &Env) -> Outcome {
    crate::stores::history::clear(&env.user_data);
    Outcome::Done
}

/// `git:checkRemoteChange`: what saving `url` as remote `name` would change, before it is saved.
pub async fn check_remote_change(payload: &Value, env: &Env) -> Outcome {
    use crate::git::remote_url::{parse_remote_url, ParsedRemote};
    use serde_json::json;
    let p = try_out!(as_object(payload));
    let (repo, git) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let name = try_out!(as_remote_name(p.get("name")));
    let url = crate::js::trim(&try_out!(as_line(
        p.get("url"),
        "Remote URL",
        StrOpts {
            max: 2048,
            ..Default::default()
        }
    )))
    .to_string();
    let probe = p.get("probe") != Some(&json!(false));
    let all = try_git!(git.remotes().await);
    let parse = |u: &str| parse_remote_url(u, &["github.com"]);
    let existing = all.iter().find(|r| r.name == name);
    let before = match existing {
        Some(e) => match parse(&e.push_url) {
            Some(x) => Some(x),
            None => return Outcome::Git(crate::git::runner::GitError::unexpected("URI malformed")),
        },
        None => None,
    };
    let Some(after) = parse(&url) else {
        return Outcome::Git(crate::git::runner::GitError::unexpected("URI malformed"));
    };
    let view = |u: &str, x: &ParsedRemote| json!({ "url": redact_secrets(u, &[]), "protocol": x.protocol, "host": x.host, "owner": x.owner, "repo": x.repo });
    let mut checks: Vec<Value> = vec![];
    let check = |level: &str, title: String, detail: String| json!({ "level": level, "title": title, "detail": detail });
    let valid = crate::git::push::validate_remote_url(&url);
    let unchanged = existing.is_some_and(|e| crate::js::trim(&e.push_url) == url);
    let low = |s: &Option<String>| s.as_deref().unwrap_or("").to_lowercase();
    let same_repo = before.as_ref().is_some_and(|b| {
        b.owner.as_deref().is_some_and(|o| !o.is_empty())
            && b.repo.as_deref().is_some_and(|r| !r.is_empty())
            && low(&b.owner) == low(&after.owner)
            && low(&b.repo) == low(&after.repo)
            && b.host.as_deref().unwrap_or("") == after.host.as_deref().unwrap_or("")
    });
    let key = |x: &ParsedRemote| -> Option<String> {
        let (o, r) = (
            x.owner.as_deref().filter(|s| !s.is_empty())?,
            x.repo.as_deref().filter(|s| !s.is_empty())?,
        );
        let r = r.to_lowercase();
        let r = r.strip_suffix(".git").unwrap_or(&r).to_string();
        Some(format!(
            "{}/{}/{}",
            x.host.as_deref().unwrap_or("").to_lowercase(),
            o.to_lowercase(),
            r
        ))
    };
    let target = key(&after);
    let twin = target.as_ref().and_then(|t| {
        all.iter().find(|r| {
            r.name != name && parse(&r.push_url).and_then(|x| key(&x)).as_ref() == Some(t)
        })
    });
    let same_as_now = before
        .as_ref()
        .is_some_and(|b| target.is_some() && key(b) == target && b.protocol == after.protocol);
    let host_text = after.host.clone().unwrap_or_else(|| "this provider".into());
    let (ao, ar) = (
        after.owner.clone().unwrap_or_default(),
        after.repo.clone().unwrap_or_default(),
    );
    if let Err(reason) = &valid {
        checks.push(check(
            "error",
            "This URL cannot be used".into(),
            reason.clone(),
        ));
    } else if unchanged || same_as_now {
        checks.push(check(
            "info",
            "Nothing changes".into(),
            format!("{name} already points to this repository."),
        ));
    } else if let Some(t) = twin {
        checks.push(check(
            "error",
            format!("Already added as {}", t.name),
            format!(
                "{}/{} on {host_text} is already the remote {}. Use it, or remove it first.",
                after.owner.as_deref().unwrap_or("undefined"),
                after.repo.as_deref().unwrap_or("undefined"),
                t.name
            ),
        ));
    } else {
        let mut d = after.protocol.to_uppercase();
        if let Some(h) = after.host.as_deref().filter(|h| !h.is_empty()) {
            d.push_str(&format!(" · {h}"));
        }
        if after.owner.as_deref().is_some_and(|o| !o.is_empty()) {
            d.push_str(&format!(
                " · {ao}/{}",
                after.repo.as_deref().unwrap_or("undefined")
            ));
        }
        checks.push(check("ok", "Valid remote URL".into(), d));
        if let Some(b) = &before {
            if same_repo && b.protocol != after.protocol {
                let detail = if after.protocol == "ssh" {
                    "Git will use your SSH keys (ssh-agent or a key you choose) instead of a token or Git Credential Manager."
                } else {
                    "Git will use a token, the signed-in account or Git Credential Manager instead of SSH keys."
                };
                checks.push(check(
                    "info",
                    format!(
                        "Same repository, now over {}",
                        after.protocol.to_uppercase()
                    ),
                    detail.into(),
                ));
            } else if same_repo {
                checks.push(check(
                    "ok",
                    "Same repository".into(),
                    "Branches, tracking and pull requests keep working as before.".into(),
                ));
            } else if b.owner.as_deref().is_some_and(|o| !o.is_empty()) && !ao.is_empty() {
                checks.push(check("warn", "A different repository".into(), format!("{}/{} → {ao}/{ar}. Fetch, push and pull requests will go to the new repository; remote-tracking branches update on the next fetch.", b.owner.as_deref().unwrap_or(""), b.repo.as_deref().unwrap_or("undefined"))));
            }
        }
        if !after.is_git_hub && after.protocol != "local" {
            checks.push(check(
                "info",
                "Not a GitHub remote".into(),
                "Pull requests, Actions and GitHub App sign-in are not available for this remote."
                    .into(),
            ));
        }
        let app = &repo.settings["githubApp"];
        if name == "origin" && super::common::truthy(Some(app)) {
            let differs = |field: &Option<String>, k: &str| {
                field.as_ref().map(|s| s.to_lowercase())
                    != Some(app[k].as_str().unwrap_or("").to_lowercase())
            };
            if differs(&after.owner, "owner") || differs(&after.repo, "repo") {
                checks.push(check("warn", "The linked GitHub App will be unlinked".into(), format!("It was linked to {}/{}. Link it again for the new repository under Security & access.", app["owner"].as_str().unwrap_or(""), app["repo"].as_str().unwrap_or(""))));
            }
        }
        let has_account = super::common::truthy(Some(&repo.settings["accountId"]));
        if name == "origin" && !ao.is_empty() && !has_account {
            let owner = super::accounts::match_owner(env, &ao);
            let prev = before
                .as_ref()
                .and_then(|b| b.owner.as_deref().filter(|o| !o.is_empty()))
                .and_then(|o| super::accounts::match_owner(env, o));
            if let Some(o) = owner.filter(|o| {
                o["id"]
                    != prev
                        .as_ref()
                        .map(|p| p["id"].clone())
                        .unwrap_or(Value::Null)
            }) {
                let active = super::accounts::active_account(env).map(|a| a["id"].clone());
                let login = o["login"].as_str().unwrap_or("");
                let is_active = Some(o["id"].clone()) == active;
                let detail = if is_active {
                    format!("{login} is your active account.")
                } else {
                    format!("You will need to switch to {login} to work with this repository.")
                };
                checks.push(check(
                    if is_active { "info" } else { "warn" },
                    format!("Belongs to {login}"),
                    detail,
                ));
            }
        }
    }
    let ok = valid.is_ok() && !unchanged && !same_as_now && twin.is_none();
    let mut reachable = "skipped";
    let mut remote_head = Value::Null;
    if ok && probe {
        match git.probe_remote(&url).await {
            Ok((branches, default_branch)) => {
                reachable = "yes";
                remote_head = json!({ "branches": branches, "defaultBranch": default_branch });
                let detail = if branches > 0 {
                    let d = default_branch
                        .as_deref()
                        .map(|b| format!(" · default {b}"))
                        .unwrap_or_default();
                    format!(
                        "{branches} branch{} found{d}.",
                        if branches == 1 { "" } else { "es" }
                    )
                } else {
                    "The repository is empty — your first push will create its branches.".into()
                };
                checks.push(check("ok", "Reachable".into(), detail));
            }
            Err(message) => {
                reachable = "no";
                checks.push(check("warn", "Could not reach it with your current Git setup".into(), format!("{} You can still save it: push and fetch dialogs let you choose SSH, a token or the GitHub App.", redact_secrets(&message, &[]))));
            }
        }
    }
    let from = match (existing, &before) {
        (Some(e), Some(b)) => view(&e.push_url, b),
        _ => Value::Null,
    };
    let mut to = view(&url, &after);
    to["isGitHub"] = json!(after.is_git_hub);
    Outcome::Ok(json!({
        "name": name,
        "ok": ok,
        "unchanged": unchanged || same_as_now,
        "isNew": existing.is_none(),
        "from": from,
        "to": to,
        "checks": checks,
        "reachable": reachable,
        "remoteHead": remote_head,
    }))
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
