//! Creating a pull request from the push flow (src/main/ipc/handlers.ts `pr:prepare`, `pr:create`).

use super::auth::{describe_auth_options, parse_auth_input};
use super::common::{
    as_boolean, as_branch_name, as_line, as_object, as_string, git_repo, record_operation,
    Friendly, Outcome, StrOpts,
};
use super::Env;
use crate::github::service::{to_app_error, Auth, Service, Stage};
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
            Err(e) => return Outcome::Git(e),
        }
    };
}

fn fail(code: &'static str, title: &str, message: &str, actions: Vec<&'static str>) -> Outcome {
    Outcome::Err(Friendly {
        code,
        title: title.into(),
        message: message.into(),
        actions,
        ..Default::default()
    })
}

pub async fn prepare(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let source = try_out!(as_branch_name(p.get("source"), "source branch"));
    let target = try_out!(as_branch_name(p.get("target"), "target branch"));
    let st = try_git!(g.status().await);
    let Some((rname, url)) =
        try_git!(super::push::primary_remote(&g, st.status.upstream.as_deref()).await)
    else {
        return fail(
            "no-remote",
            "No Remote Configured",
            "Add a GitHub remote first.",
            vec!["open-settings"],
        );
    };
    let parsed = super::auth::parse(&url);
    let (owner, name) = match &parsed {
        Some(x) if x.is_git_hub && x.owner.is_some() && x.repo.is_some() => {
            (x.owner.clone().unwrap(), x.repo.clone().unwrap())
        }
        _ => {
            return fail(
                "not-github",
                "Not a GitHub Repository",
                "Pull requests can only be created for repositories hosted on GitHub.",
                vec![],
            )
        }
    };
    let mut warnings: Vec<String> = Vec::new();
    let mut blockers: Vec<String> = Vec::new();
    if source == target {
        blockers.push("Source and target branch must be different.".into());
    }
    let local_source = g.rev_parse(&format!("refs/heads/{source}")).await.ok();
    let remote_source = g
        .rev_parse(&format!("refs/remotes/{rname}/{source}"))
        .await
        .ok();
    let remote_target = g
        .rev_parse(&format!("refs/remotes/{rname}/{target}"))
        .await
        .ok();
    if remote_target.is_none() {
        blockers.push(format!("Target branch \"{target}\" was not found on {rname}. Fetch first or choose another branch."));
    }
    match (&remote_source, &local_source) {
        (None, _) => blockers.push(format!(
            "Source branch \"{source}\" has not been pushed to {rname}. Push it first."
        )),
        (Some(r), Some(l)) if l != r => {
            if g.is_ancestor(r, l).await.unwrap_or(false) {
                warnings.push(format!("Your local \"{source}\" has commits that are not pushed yet. They will not be part of the pull request until you push."));
            } else {
                warnings.push(format!("Local and remote \"{source}\" have diverged. The pull request uses the remote version."));
            }
        }
        _ => {}
    }
    let s = &st.status;
    if s.unstaged.len() + s.staged.len() + s.untracked.len() > 0 {
        warnings.push(
            "You have uncommitted changes. They are not included in the pull request.".into(),
        );
    }
    let mut commits = json!([]);
    let mut files = json!([]);
    if let (Some(rs), Some(rt)) = (&remote_source, &remote_target) {
        if source != target {
            let c = match g.log_range(&format!("{rt}..{rs}"), 500).await {
                Ok(c) => c,
                Err(crate::git::history::HistoryError::App(f)) => return Outcome::Err(f),
                Err(crate::git::history::HistoryError::Git(e)) => return Outcome::Git(e),
            };
            if c.is_empty() {
                blockers.push(format!(
                    "There are no commits on \"{source}\" that are not already in \"{target}\"."
                ));
            }
            commits = json!(c);
            files = match g.diff_range(rt, rs, true).await {
                Ok(f) => json!(f),
                Err(crate::git::history::HistoryError::App(f)) => return Outcome::Err(f),
                Err(crate::git::history::HistoryError::Git(e)) => return Outcome::Git(e),
            };
        }
    }
    let saved = super::repo_secrets::status(env, &repo.id);
    let mut out = serde_json::Map::new();
    out.insert("owner".into(), json!(owner));
    out.insert("repo".into(), json!(name));
    out.insert("source".into(), json!(source));
    out.insert("target".into(), json!(target));
    out.insert("commits".into(), commits);
    out.insert("files".into(), files);
    out.insert("warnings".into(), json!(warnings));
    out.insert("blockers".into(), json!(blockers));
    out.insert(
        "authOptions".into(),
        json!(describe_auth_options(&repo, Some(&url), "pr", saved)),
    );
    if let Some(a) = repo.settings.get("githubApp").filter(|v| !v.is_null()) {
        out.insert("githubApp".into(), a.clone());
    }
    out.insert("savedSshKey".into(), super::commit::saved_ssh_key(&repo));
    out.insert(
        "account".into(),
        super::accounts::repo_account(env, &repo, Some(&url)),
    );
    Outcome::Ok(Value::Object(out))
}

pub async fn create(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let source = try_out!(as_branch_name(p.get("source"), "source branch"));
    let target = try_out!(as_branch_name(p.get("target"), "target branch"));
    let title = try_out!(as_line(
        p.get("title"),
        "Title",
        StrOpts {
            max: 256,
            ..Default::default()
        }
    ));
    let empty = json!("");
    let body = try_out!(as_string(
        Some(p.get("body").filter(|v| !v.is_null()).unwrap_or(&empty)),
        "Description",
        StrOpts {
            min: 0,
            max: 65_000,
            trim: false,
            ..Default::default()
        }
    ));
    let draft = try_out!(as_boolean(p.get("draft"), "draft"));
    let method = try_out!(parse_auth_input(p.get("auth")));
    let st = try_git!(g.status().await);
    let Some((_, url)) =
        try_git!(super::push::primary_remote(&g, st.status.upstream.as_deref()).await)
    else {
        return fail(
            "no-remote",
            "No Remote Configured",
            "Add a GitHub remote first.",
            vec![],
        );
    };
    let parsed = super::auth::parse(&url);
    let (owner, name, host) = match &parsed {
        Some(x) if x.is_git_hub && x.owner.is_some() && x.repo.is_some() => (
            x.owner.clone().unwrap(),
            x.repo.clone().unwrap(),
            x.host.clone(),
        ),
        _ => {
            return fail(
                "not-github",
                "Not a GitHub Repository",
                "Pull requests require a GitHub remote.",
                vec![],
            )
        }
    };
    let auth_value = p.get("auth").cloned().unwrap_or(Value::Null);
    let mut res = try_out!(
        super::auth::resolve(
            env,
            &repo,
            &url,
            &auth_value,
            &method,
            "pr",
            "PR Created",
            false
        )
        .await
    );
    let api_base = match repo.settings["apiBaseUrl"]
        .as_str()
        .filter(|s| !s.is_empty())
    {
        Some(b) => match super::repos::validate_api_base_url(b) {
            Ok(b) => b,
            Err(f) => {
                super::auth::cleanup(env, &mut res).await;
                return Outcome::Err(f);
            }
        },
        None => super::github::api_base_for_host(host.as_deref()),
    };
    let token = res.api_token.clone().unwrap_or_default();
    let gh = Service::new(&api_base, env.github_ca.as_deref());
    let path = format!(
        "/repos/{}/{}/pulls",
        super::github::encode_uri_component(&owner),
        super::github::encode_uri_component(&name)
    );
    let body =
        json!({ "title": title, "body": body, "head": source, "base": target, "draft": draft });
    let r = gh
        .request("POST", &path, Auth::Token(&token), Some(body))
        .await;
    super::auth::cleanup(env, &mut res).await;
    match r {
        Ok((d, _)) => {
            let pr = json!({ "number": d["number"], "url": d["html_url"], "title": d["title"] });
            record_operation(
                env,
                &repo,
                "PR Created",
                "SUCCESS",
                format!(
                    "#{} {source} → {target}: {}",
                    super::github::js_string(&d["number"]),
                    d["html_url"].as_str().unwrap_or("")
                ),
            );
            Outcome::Ok(pr)
        }
        Err(e) => {
            record_operation(
                env,
                &repo,
                "PR Created",
                "FAILED",
                format!("{source} → {target}"),
            );
            Outcome::Err(to_app_error(&e, Stage::PullRequest, Some((&owner, &name))))
        }
    }
}
