//! The GitHub CLI's own pull request actions (githubHandlers.ts `gh:cliStatus`, `gh:prCli`,
//! `gh:prCreateCli`, ghCli.ts): run as the user's gh login, values as separate arguments and
//! bodies through stdin.

use super::common::{
    as_boolean, as_branch_name, as_confirmed, as_enum, as_line, as_string, as_string_array,
    record_operation, Friendly, Outcome, StrOpts,
};
use super::github::{as_num, cli_host, cli_status, err, repo_ctx, repo_host};
use super::Env;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value};

macro_rules! try_out {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(f) => return Outcome::Err(f),
        }
    };
}

macro_rules! try_ctx {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(o) => return o,
        }
    };
}

pub async fn cli_status_channel(payload: &Value, env: &Env) -> Outcome {
    let (repo, host) = try_ctx!(repo_host(env, payload).await);
    let mut v = cli_status(&repo.path, &host).await;
    v["host"] = json!(host);
    Outcome::Ok(v)
}

/// `asLogins`.
fn as_logins(v: Option<&Value>, name: &str) -> Result<Vec<String>, Friendly> {
    static NAME: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"^[A-Za-z0-9](?:[A-Za-z0-9._-]{0,99})$").unwrap());
    let empty = json!([]);
    let v = match v {
        None | Some(Value::Null) => &empty,
        Some(x) => x,
    };
    as_string_array(Some(v), name, 100)?
        .iter()
        .map(|s| {
            as_line(
                Some(&json!(s)),
                name,
                StrOpts {
                    max: 100,
                    pattern: Some(&NAME),
                    ..Default::default()
                },
            )
        })
        .collect()
}

/// `prCliArgs`: the `gh pr …` arguments of one allow-listed action.
fn pr_cli_args(
    repo: &str,
    number: i64,
    action: &str,
    title: Option<&str>,
    method: Option<&str>,
    delete_branch: bool,
    has_body: bool,
) -> Vec<String> {
    let n = number.to_string();
    let mut a: Vec<String> = match action {
        "checkout" => vec!["pr", "checkout", &n, "--repo", repo],
        "comment" => vec!["pr", "comment", &n, "--repo", repo, "--body-file", "-"],
        "approve" => vec!["pr", "review", &n, "--repo", repo, "--approve"],
        "request-changes" => vec![
            "pr",
            "review",
            &n,
            "--repo",
            repo,
            "--request-changes",
            "--body-file",
            "-",
        ],
        "review-comment" => vec![
            "pr",
            "review",
            &n,
            "--repo",
            repo,
            "--comment",
            "--body-file",
            "-",
        ],
        "merge" => vec!["pr", "merge", &n, "--repo", repo],
        "ready" => vec!["pr", "ready", &n, "--repo", repo],
        "draft" => vec!["pr", "ready", &n, "--repo", repo, "--undo"],
        "close" => vec!["pr", "close", &n, "--repo", repo],
        "reopen" => vec!["pr", "reopen", &n, "--repo", repo],
        _ => vec!["pr", "edit", &n, "--repo", repo],
    }
    .into_iter()
    .map(str::to_string)
    .collect();
    match action {
        "approve" if has_body => a.extend(["--body-file".to_string(), "-".to_string()]),
        "merge" => {
            a.push(format!("--{}", method.unwrap_or("merge")));
            if delete_branch {
                a.push("--delete-branch".into());
            }
        }
        "edit-title" => a.push(format!("--title={}", title.unwrap_or(""))),
        _ => {}
    }
    a
}

fn cli_repo(host: &str, owner: &str, name: &str) -> String {
    if host == "github.com" {
        format!("{owner}/{name}")
    } else {
        format!("{host}/{owner}/{name}")
    }
}

/// The first `max` UTF-16 units of `s` (`String.prototype.slice(0, max)`).
fn js_slice(s: &str, max: usize) -> String {
    let units: Vec<u16> = s.encode_utf16().take(max).collect();
    String::from_utf16_lossy(&units)
}

pub async fn pr_cli(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    try_out!(as_confirmed(c.p.get("confirmed")));
    let number = try_out!(as_num(c.p.get("number"), "number"));
    let action = try_out!(as_enum(
        c.p.get("action"),
        "action",
        &[
            "checkout",
            "comment",
            "approve",
            "request-changes",
            "review-comment",
            "merge",
            "ready",
            "draft",
            "close",
            "reopen",
            "edit-title"
        ]
    ));
    let body = match c.p.get("body") {
        None => String::new(),
        v => try_out!(as_string(
            v,
            "Comment",
            StrOpts {
                min: 0,
                max: 65_000,
                trim: false,
                ..Default::default()
            }
        )),
    };
    let blank = crate::js::trim(&body).is_empty();
    if ["comment", "request-changes", "review-comment"].contains(&action.as_str()) && blank {
        return Outcome::Err(Friendly::invalid("Write a comment first"));
    }
    let host = cli_host(&c.api_base);
    let title = if action == "edit-title" {
        Some(try_out!(as_line(
            c.p.get("title"),
            "Title",
            StrOpts {
                max: 256,
                ..Default::default()
            }
        )))
    } else {
        None
    };
    let method = if c.p.get("method").is_some_and(super::github::truthy) {
        Some(try_out!(as_enum(
            c.p.get("method"),
            "method",
            &["merge", "squash", "rebase"]
        )))
    } else {
        None
    };
    let delete_branch = match c.p.get("deleteBranch") {
        None => false,
        v => try_out!(as_boolean(v, "deleteBranch")),
    };
    let args = pr_cli_args(
        &cli_repo(&host, &c.owner, &c.name),
        number,
        &action,
        title.as_deref(),
        method.as_deref(),
        delete_branch,
        !blank,
    );
    let out = try_out!(super::github_prs::run_gh_checked(&args, &c.repo.path, &body).await);
    let output = js_slice(&crate::redact::redact_secrets(&out, &[]), 4000);
    record_operation(
        env,
        &c.repo,
        &format!("PR {action} (GitHub CLI)"),
        "SUCCESS",
        format!("#{number}"),
    );
    Outcome::Ok(json!({ "output": output }))
}

/// `createPrWithCli`: `gh pr create`, its URL read from the output.
async fn create_pr_with_cli(cwd: &str, args: Vec<String>, body: &str) -> Result<Value, Friendly> {
    use tokio::io::AsyncWriteExt;
    let mut cmd = tokio::process::Command::new("gh");
    cmd.args(&args)
        .current_dir(cwd)
        .env("GH_PROMPT_DISABLED", "1")
        .env("NO_COLOR", "1")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(err(
                "gh-missing",
                "GitHub CLI Not Found",
                "The gh command is not installed or not on PATH. Install it from cli.github.com and run \"gh auth login\".",
                vec![],
            ))
        }
        Err(e) => return Err(err("gh-failed", "GitHub CLI Failed", e.to_string(), vec![])),
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(body.as_bytes()).await;
    }
    let (code, out, err_out) =
        match tokio::time::timeout(std::time::Duration::from_secs(90), child.wait_with_output())
            .await
        {
            Ok(Ok(o)) => (
                o.status.code(),
                String::from_utf8_lossy(&o.stdout).into_owned(),
                String::from_utf8_lossy(&o.stderr).into_owned(),
            ),
            Ok(Err(e)) => return Err(err("gh-failed", "GitHub CLI Failed", e.to_string(), vec![])),
            Err(_) => (None, String::new(), String::new()),
        };
    static URL: Lazy<Regex> = Lazy::new(|| Regex::new(r"https?://\S+/pull/(\d+)").unwrap());
    if code == Some(0) {
        if let Some(m) = URL.captures(&out) {
            return Ok(
                json!({ "number": m[1].parse::<i64>().map(Value::from).unwrap_or(Value::Null), "url": &m[0] }),
            );
        }
    }
    let raw = if crate::js::trim(&err_out).is_empty() {
        crate::js::trim(&out).to_string()
    } else {
        crate::js::trim(&err_out).to_string()
    };
    let detail = js_slice(&crate::redact::redact_secrets(&raw, &[]), 2000);
    static NOT_AUTHED: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"(?i)gh auth login|not logged in|authentication").unwrap());
    let not_authed = NOT_AUTHED.is_match(&detail);
    let last = detail.split('\n').next_back().unwrap_or("").to_string();
    let code_text = code.map(|c| c.to_string()).unwrap_or_else(|| "null".into());
    let mut f = Friendly {
        code: if not_authed { "gh-auth" } else { "gh-failed" },
        title: if not_authed {
            "GitHub CLI Not Signed In"
        } else {
            "GitHub CLI Could Not Create the Pull Request"
        }
        .into(),
        message: if not_authed {
            "Run \"gh auth login\" in a terminal, then try again.".into()
        } else if last.is_empty() {
            format!("gh exited with code {code_text}.")
        } else {
            last
        },
        ..Default::default()
    };
    f.extra.insert("technical".into(), json!(detail));
    Err(f)
}

pub async fn pr_create_cli(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let base = try_out!(as_branch_name(c.p.get("base"), "base branch"));
    let head = try_out!(as_branch_name(c.p.get("head"), "compare branch"));
    if base == head {
        return Outcome::Err(Friendly::invalid(
            "The base and compare branches must be different",
        ));
    }
    let host = cli_host(&c.api_base);
    let title = try_out!(as_line(
        c.p.get("title"),
        "Title",
        StrOpts {
            max: 256,
            ..Default::default()
        }
    ));
    let empty = json!("");
    let body_v = match c.p.get("body") {
        None | Some(Value::Null) => &empty,
        Some(v) => v,
    };
    let body = try_out!(as_string(
        Some(body_v),
        "Description",
        StrOpts {
            min: 0,
            max: 65_000,
            trim: false,
            ..Default::default()
        }
    ));
    let draft = try_out!(as_boolean(c.p.get("draft"), "draft"));
    let reviewers = try_out!(as_logins(c.p.get("reviewers"), "reviewers"));
    let assignees = try_out!(as_logins(c.p.get("assignees"), "assignees"));
    let empty_list = json!([]);
    let labels_v = match c.p.get("labels") {
        None | Some(Value::Null) => &empty_list,
        Some(v) => v,
    };
    let labels: Vec<String> = try_out!(try_out!(as_string_array(Some(labels_v), "labels", 100))
        .iter()
        .map(|l| as_line(
            Some(&json!(l)),
            "label",
            StrOpts {
                max: 100,
                ..Default::default()
            }
        ))
        .collect::<Result<Vec<_>, _>>());
    let mut args: Vec<String> = vec![
        "pr".into(),
        "create".into(),
        "--repo".into(),
        cli_repo(&host, &c.owner, &c.name),
        "--base".into(),
        base.clone(),
        "--head".into(),
        head.clone(),
        format!("--title={title}"),
        "--body-file".into(),
        "-".into(),
    ];
    if draft {
        args.push("--draft".into());
    }
    for r in &reviewers {
        args.extend(["--reviewer".to_string(), r.clone()]);
    }
    for a in &assignees {
        args.extend(["--assignee".to_string(), a.clone()]);
    }
    for l in &labels {
        args.push(format!("--label={l}"));
    }
    let created = try_out!(create_pr_with_cli(&c.repo.path, args, &body).await);
    record_operation(
        env,
        &c.repo,
        "PR Created",
        "SUCCESS",
        format!(
            "#{} {head} → {base} via GitHub CLI: {}",
            created["number"],
            created["url"].as_str().unwrap_or("")
        ),
    );
    Outcome::Ok(created)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_pr_cli_args() {
        assert_eq!(
            pr_cli_args("o/n", 3, "approve", None, None, false, true).join(" "),
            "pr review 3 --repo o/n --approve --body-file -"
        );
        assert_eq!(
            pr_cli_args("o/n", 3, "merge", None, Some("squash"), true, false).join(" "),
            "pr merge 3 --repo o/n --squash --delete-branch"
        );
        assert_eq!(
            pr_cli_args("h/o/n", 1, "edit-title", Some("T x"), None, false, false),
            ["pr", "edit", "1", "--repo", "h/o/n", "--title=T x"]
        );
    }
}
