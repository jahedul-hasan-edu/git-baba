//! Changing pull requests (githubHandlers.ts): create, edit, open/close, comments and replies,
//! conversations, reviews, reviewers, assignees, labels and milestone.

use super::common::{
    as_boolean, as_branch_name, as_confirmed, as_enum, as_int, as_line, as_optional_string,
    as_string, as_string_array, record_operation, Friendly, Outcome, StrOpts,
};
use super::github::{as_num, err, invalidate_metadata, js_string, repo_ctx, repo_path};
use super::Env;
use crate::github::client::{GitHubClient, RequestOptions};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Map, Value};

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

/// `String(p.x)` for an operation summary (`undefined` when missing).
fn raw(p: &Map<String, Value>, k: &str) -> String {
    p.get(k)
        .map(js_string)
        .unwrap_or_else(|| "undefined".into())
}

/// `asBody`.
fn as_body(v: Option<&Value>, name: &str) -> Result<String, Friendly> {
    as_string(
        v,
        name,
        StrOpts {
            min: 1,
            max: 65_000,
            trim: false,
            ..Default::default()
        },
    )
}

/// `asSha`.
fn as_sha(v: Option<&Value>) -> Result<String, Friendly> {
    static SHA: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[0-9a-f]{40}([0-9a-f]{24})?$").unwrap());
    as_string(
        v,
        "commit",
        StrOpts {
            pattern: Some(&SHA),
            ..Default::default()
        },
    )
}

/// `asGitHubName`.
pub(super) fn as_github_name(v: &Value, name: &str) -> Result<String, Friendly> {
    static NAME: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"^[A-Za-z0-9](?:[A-Za-z0-9._-]{0,99})$").unwrap());
    as_line(
        Some(v),
        name,
        StrOpts {
            max: 100,
            pattern: Some(&NAME),
            ..Default::default()
        },
    )
}

/// `asLogins`: `asStringArray(v ?? [], name, 100)` of GitHub names.
fn as_logins(v: Option<&Value>, name: &str) -> Result<Vec<String>, Friendly> {
    let empty = json!([]);
    let v = match v {
        None | Some(Value::Null) => &empty,
        Some(x) => x,
    };
    as_string_array(Some(v), name, 100)?
        .iter()
        .map(|s| as_github_name(&json!(s), name))
        .collect()
}

/// `draftComment`: one pending review comment.
fn draft_comment(v: &Value) -> Result<Value, Friendly> {
    let o = v
        .as_object()
        .ok_or_else(|| Friendly::invalid("comment must be an object"))?;
    let path = as_string(
        o.get("path"),
        "path",
        StrOpts {
            max: 4096,
            trim: false,
            ..Default::default()
        },
    )?;
    let line = match o.get("line") {
        None | Some(Value::Null) => None,
        l => Some(as_int(l, "line", 1, 10_000_000)?),
    };
    let side_default = json!("RIGHT");
    let side = as_enum(
        Some(
            o.get("side")
                .filter(|s| !s.is_null())
                .unwrap_or(&side_default),
        ),
        "side",
        &["LEFT", "RIGHT"],
    )?;
    let body = as_body(o.get("body"), "Comment")?;
    // `commentPayload`
    Ok(match line {
        None => json!({ "path": path, "body": body, "subject_type": "file" }),
        Some(l) => json!({ "path": path, "body": body, "line": l, "side": side }),
    })
}

async fn send(
    c: &GitHubClient,
    method: &str,
    path: String,
    body: Option<Value>,
    action: &str,
) -> Result<crate::github::client::RestResponse, Friendly> {
    c.rest(
        method,
        &path,
        RequestOptions {
            body,
            action: Some(action),
            ..Default::default()
        },
    )
    .await
}

// ------------------------------------------------------------------ handlers

pub async fn pr_edit(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let mut patch = Map::new();
    if c.p.contains_key("title") {
        patch.insert(
            "title".into(),
            json!(try_out!(as_line(
                c.p.get("title"),
                "Title",
                StrOpts {
                    max: 256,
                    ..Default::default()
                }
            ))),
        );
    }
    if c.p.contains_key("body") {
        patch.insert(
            "body".into(),
            json!(try_out!(as_string(
                c.p.get("body"),
                "Description",
                StrOpts {
                    min: 0,
                    max: 65_000,
                    trim: false,
                    ..Default::default()
                }
            ))),
        );
    }
    if c.p.contains_key("base") {
        patch.insert(
            "base".into(),
            json!(try_out!(as_branch_name(c.p.get("base"), "base branch"))),
        );
    }
    let number = try_out!(as_num(c.p.get("number"), "number"));
    let keys: Vec<String> = ["title", "body", "base"]
        .iter()
        .filter(|k| patch.contains_key(**k))
        .map(|k| k.to_string())
        .collect();
    let base = repo_path(&c.owner, &c.name);
    try_out!(
        send(
            &c.client,
            "PATCH",
            format!("{base}/pulls/{number}"),
            Some(Value::Object(patch)),
            "edit the pull request"
        )
        .await
    );
    record_operation(
        env,
        &c.repo,
        "Edit PR",
        "SUCCESS",
        format!("#{} {}", raw(&c.p, "number"), keys.join(", ")),
    );
    Outcome::Done
}

pub async fn pr_state(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    try_out!(as_confirmed(c.p.get("confirmed")));
    let state = try_out!(as_enum(c.p.get("state"), "state", &["open", "closed"]));
    let number = try_out!(as_num(c.p.get("number"), "number"));
    let action = if state == "closed" {
        "close the pull request"
    } else {
        "reopen the pull request"
    };
    let base = repo_path(&c.owner, &c.name);
    try_out!(
        send(
            &c.client,
            "PATCH",
            format!("{base}/pulls/{number}"),
            Some(json!({ "state": state })),
            action
        )
        .await
    );
    let op = if state == "closed" {
        "Close PR"
    } else {
        "Reopen PR"
    };
    record_operation(
        env,
        &c.repo,
        op,
        "SUCCESS",
        format!("#{}", raw(&c.p, "number")),
    );
    Outcome::Done
}

pub async fn pr_comment(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let number = try_out!(as_num(c.p.get("number"), "number"));
    let body = try_out!(as_body(c.p.get("body"), "Comment"));
    let base = repo_path(&c.owner, &c.name);
    try_out!(
        send(
            &c.client,
            "POST",
            format!("{base}/issues/{number}/comments"),
            Some(json!({ "body": body })),
            "add the comment"
        )
        .await
    );
    Outcome::Done
}

pub async fn pr_edit_comment(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let kind = try_out!(as_enum(c.p.get("kind"), "kind", &["issue", "review"]));
    let id = try_out!(as_num(c.p.get("databaseId"), "comment"));
    let body = try_out!(as_body(c.p.get("body"), "Comment"));
    let base = repo_path(&c.owner, &c.name);
    let path = if kind == "issue" {
        format!("{base}/issues/comments/{id}")
    } else {
        format!("{base}/pulls/comments/{id}")
    };
    try_out!(
        send(
            &c.client,
            "PATCH",
            path,
            Some(json!({ "body": body })),
            "edit the comment"
        )
        .await
    );
    Outcome::Done
}

pub async fn pr_reply(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let number = try_out!(as_num(c.p.get("number"), "number"));
    let comment = try_out!(as_num(c.p.get("commentId"), "comment"));
    let body = try_out!(as_body(c.p.get("body"), "Comment"));
    let base = repo_path(&c.owner, &c.name);
    try_out!(
        send(
            &c.client,
            "POST",
            format!("{base}/pulls/{number}/comments/{comment}/replies"),
            Some(json!({ "body": body })),
            "reply to the comment"
        )
        .await
    );
    Outcome::Done
}

pub async fn pr_resolve_thread(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    static NODE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9_=-]+$").unwrap());
    let id = try_out!(as_string(
        c.p.get("threadId"),
        "thread",
        StrOpts {
            max: 200,
            pattern: Some(&NODE),
            ..Default::default()
        }
    ));
    let resolved = try_out!(as_boolean(c.p.get("resolved"), "resolved"));
    let m = if resolved {
        "resolveReviewThread"
    } else {
        "unresolveReviewThread"
    };
    let action = if resolved {
        "resolve the conversation"
    } else {
        "unresolve the conversation"
    };
    let q = format!(
        "mutation($id: ID!) {{ {m}(input: {{ threadId: $id }}) {{ thread {{ id isResolved }} }} }}"
    );
    try_out!(
        c.client
            .graphql(&q, json!({ "id": id }), Some(action))
            .await
    );
    Outcome::Done
}

pub async fn pr_review_comment(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let number = try_out!(as_num(c.p.get("number"), "number"));
    let commit = try_out!(as_sha(c.p.get("commitId")));
    let comment = try_out!(draft_comment(c.p.get("comment").unwrap_or(&Value::Null)));
    let mut body = json!({ "commit_id": commit });
    for (k, v) in comment.as_object().unwrap() {
        body[k] = v.clone();
    }
    let base = repo_path(&c.owner, &c.name);
    try_out!(
        send(
            &c.client,
            "POST",
            format!("{base}/pulls/{number}/comments"),
            Some(body),
            "add the review comment"
        )
        .await
    );
    Outcome::Done
}

pub async fn pr_submit_review(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    try_out!(as_confirmed(c.p.get("confirmed")));
    let drafts: Vec<Value> =
        c.p.get("comments")
            .and_then(Value::as_array)
            .map(|a| a.iter().take(300).cloned().collect())
            .unwrap_or_default();
    let mut comments = Vec::new();
    for d in &drafts {
        comments.push(try_out!(draft_comment(d)));
    }
    let event = try_out!(as_enum(
        c.p.get("event"),
        "review type",
        &["COMMENT", "APPROVE", "REQUEST_CHANGES"]
    ));
    let empty = json!("");
    let body_v = c.p.get("body").filter(|b| !b.is_null()).unwrap_or(&empty);
    let body = try_out!(as_string(
        Some(body_v),
        "Review summary",
        StrOpts {
            min: 0,
            max: 65_000,
            trim: false,
            ..Default::default()
        }
    ));
    if event != "APPROVE" && crate::js::trim(&body).is_empty() && comments.is_empty() {
        return Outcome::Err(Friendly::invalid(
            "Add a summary or at least one comment to submit this review",
        ));
    }
    let number = try_out!(as_num(c.p.get("number"), "number"));
    let commit = try_out!(as_sha(c.p.get("commitId")));
    let mut req = json!({ "commit_id": commit, "event": event, "comments": comments });
    if !body.is_empty() {
        req["body"] = json!(body);
    }
    let base = repo_path(&c.owner, &c.name);
    let res = match send(
        &c.client,
        "POST",
        format!("{base}/pulls/{number}/reviews"),
        Some(req),
        "submit the review",
    )
    .await
    {
        Ok(r) => r,
        Err(e) => {
            static OWN: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)own pull request").unwrap());
            if e.code == "validation" && OWN.is_match(&e.message) {
                let mut f = err(
                    "own-pr",
                    "Cannot Review Your Own Pull Request",
                    "GitHub does not allow approving or requesting changes on your own pull request. Submit a comment instead.",
                    vec![],
                );
                if let Some(t) = e.extra.get("technical") {
                    f.extra.insert("technical".into(), t.clone());
                }
                return Outcome::Err(f);
            }
            return Outcome::Err(e);
        }
    };
    record_operation(
        env,
        &c.repo,
        "Submit review",
        "SUCCESS",
        format!(
            "#{} {} with {} comment(s)",
            raw(&c.p, "number"),
            event.to_lowercase(),
            comments.len()
        ),
    );
    let mut out = Map::new();
    for (k, src) in [("id", "id"), ("state", "state"), ("url", "html_url")] {
        if let Some(v) = res.data.get(src) {
            out.insert(k.into(), v.clone());
        }
    }
    Outcome::Ok(Value::Object(out))
}

/// `updateReviewers` / `updateAssignees`: add, then remove.
async fn add_remove(
    c: &GitHubClient,
    path: String,
    key: &str,
    add: &[String],
    remove: &[String],
    what: (&str, &str),
) -> Result<(), Friendly> {
    if !add.is_empty() {
        send(c, "POST", path.clone(), Some(json!({ key: add })), what.0).await?;
    }
    if !remove.is_empty() {
        send(c, "DELETE", path, Some(json!({ key: remove })), what.1).await?;
    }
    Ok(())
}

pub async fn pr_reviewers(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let number = try_out!(as_num(c.p.get("number"), "number"));
    let add = try_out!(as_logins(c.p.get("add"), "add"));
    let remove = try_out!(as_logins(c.p.get("remove"), "remove"));
    let base = repo_path(&c.owner, &c.name);
    try_out!(
        add_remove(
            &c.client,
            format!("{base}/pulls/{number}/requested_reviewers"),
            "reviewers",
            &add,
            &remove,
            ("request reviewers", "remove reviewers")
        )
        .await
    );
    Outcome::Done
}

pub async fn pr_assignees(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let number = try_out!(as_num(c.p.get("number"), "number"));
    let add = try_out!(as_logins(c.p.get("add"), "add"));
    let remove = try_out!(as_logins(c.p.get("remove"), "remove"));
    let base = repo_path(&c.owner, &c.name);
    try_out!(
        add_remove(
            &c.client,
            format!("{base}/issues/{number}/assignees"),
            "assignees",
            &add,
            &remove,
            ("assign users", "remove assignees")
        )
        .await
    );
    Outcome::Done
}

fn labels_of(v: Option<&Value>) -> Result<Vec<String>, Friendly> {
    let empty = json!([]);
    let v = match v {
        None | Some(Value::Null) => &empty,
        Some(x) => x,
    };
    as_string_array(Some(v), "labels", 100)?
        .iter()
        .map(|l| {
            as_line(
                Some(&json!(l)),
                "label",
                StrOpts {
                    max: 100,
                    ..Default::default()
                },
            )
        })
        .collect()
}

pub async fn pr_labels(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let number = try_out!(as_num(c.p.get("number"), "number"));
    let labels = try_out!(labels_of(c.p.get("labels")));
    let base = repo_path(&c.owner, &c.name);
    try_out!(
        send(
            &c.client,
            "PUT",
            format!("{base}/issues/{number}/labels"),
            Some(json!({ "labels": labels })),
            "change labels"
        )
        .await
    );
    Outcome::Done
}

pub async fn label_create(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let name = try_out!(as_line(
        c.p.get("name"),
        "Label name",
        StrOpts {
            max: 50,
            ..Default::default()
        }
    ));
    static COLOR: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[0-9a-fA-F]{6}$").unwrap());
    let color = try_out!(as_string(
        c.p.get("color"),
        "color",
        StrOpts {
            pattern: Some(&COLOR),
            ..Default::default()
        }
    ));
    let description = try_out!(as_optional_string(
        c.p.get("description"),
        "description",
        StrOpts {
            max: 100,
            ..Default::default()
        }
    ));
    let mut body = json!({ "name": name, "color": color });
    if let Some(d) = description {
        body["description"] = json!(d);
    }
    let base = repo_path(&c.owner, &c.name);
    try_out!(
        send(
            &c.client,
            "POST",
            format!("{base}/labels"),
            Some(body),
            "create the label"
        )
        .await
    );
    invalidate_metadata(&c.login, &c.owner, &c.name);
    Outcome::Done
}

pub async fn pr_milestone(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let number = try_out!(as_num(c.p.get("number"), "number"));
    let milestone = match c.p.get("milestone") {
        Some(Value::Null) => Value::Null,
        v => json!(try_out!(as_num(v, "milestone"))),
    };
    let base = repo_path(&c.owner, &c.name);
    try_out!(
        send(
            &c.client,
            "PATCH",
            format!("{base}/issues/{number}"),
            Some(json!({ "milestone": milestone })),
            "change the milestone"
        )
        .await
    );
    Outcome::Done
}

// ------------------------------------------------------------------ gh:prCreate

/// `explainCreateFailure`: GitHub's terse pull-request errors, explained.
async fn explain_create_failure(
    c: &GitHubClient,
    owner: &str,
    name: &str,
    base: &str,
    head: &str,
    e: Friendly,
) -> Friendly {
    let technical = e
        .extra
        .get("technical")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let text = format!("{} {technical}", e.message);
    let make = |code: &'static str, title: String, message: String| {
        let mut f = e.clone();
        f.code = code;
        f.title = title;
        f.message = message;
        f.actions = vec![];
        f.extra.insert("reasons".into(), json!([]));
        f
    };
    let problem = |v: &Value| -> &'static str {
        match v["code"].as_str() {
            Some("no-access") => "no-access",
            Some("head-missing") => "head-missing",
            Some("base-missing") => "base-missing",
            _ => "unrelated",
        }
    };
    static NO_HISTORY: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)no history in common").unwrap());
    static NO_COMMITS: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)no commits between").unwrap());
    static EXISTS: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)already exists").unwrap());
    static HEAD_BASE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)head|base").unwrap());
    static INVALID: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)invalid").unwrap());
    if e.code == "validation" {
        if NO_HISTORY.is_match(&text) {
            return make(
                "unrelated-histories",
                "No Common History".into(),
                format!("{head} and {base} share no commit history, so GitHub refuses the pull request. Prepare a merge branch based on {base} with {head} merged in, and open the pull request from it."),
            );
        }
        if NO_COMMITS.is_match(&text) {
            return make("nothing-to-merge", "Nothing to Merge".into(), format!("{base} already contains everything in {head}. There is nothing for a pull request to merge."));
        }
        if EXISTS.is_match(&text) {
            return make("pr-exists", "Pull Request Already Exists".into(), format!("An open pull request from {head} into {base} already exists. Open it from the pull request list."));
        }
        if HEAD_BASE.is_match(&text) && INVALID.is_match(&text) {
            if let Ok(p) = super::github_prs::diagnose(c, owner, name, base, head).await {
                return make(
                    problem(&p),
                    js_string(&p["title"]),
                    js_string(&p["message"]),
                );
            }
        }
    }
    if e.code == "not-found" {
        if let Ok(p) = super::github_prs::diagnose(c, owner, name, base, head).await {
            return make(
                problem(&p),
                js_string(&p["title"]),
                js_string(&p["message"]),
            );
        }
    }
    e
}

pub async fn pr_create(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let base_branch = try_out!(as_branch_name(c.p.get("base"), "base branch"));
    let head = try_out!(as_branch_name(c.p.get("head"), "compare branch"));
    if base_branch == head {
        return Outcome::Err(Friendly::invalid(
            "The base and compare branches must be different",
        ));
    }
    let title = try_out!(as_line(
        c.p.get("title"),
        "Title",
        StrOpts {
            max: 256,
            ..Default::default()
        }
    ));
    let empty = json!("");
    let body_v = c.p.get("body").filter(|b| !b.is_null()).unwrap_or(&empty);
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
    let base = repo_path(&c.owner, &c.name);
    let req =
        json!({ "title": title, "body": body, "base": base_branch, "head": head, "draft": draft });
    let created = match send(
        &c.client,
        "POST",
        format!("{base}/pulls"),
        Some(req),
        "create the pull request",
    )
    .await
    {
        Ok(r) => r.data,
        Err(e) => {
            return Outcome::Err(
                explain_create_failure(&c.client, &c.owner, &c.name, &base_branch, &head, e).await,
            )
        }
    };
    let number = created["number"].as_i64().unwrap_or(0);
    let url = created.get("html_url").cloned().unwrap_or(Value::Null);
    // Metadata is applied afterwards; a failure there never hides the created pull request.
    let mut warnings: Vec<String> = Vec::new();
    let reviewers = try_out!(as_logins(c.p.get("reviewers"), "reviewers"));
    let assignees = try_out!(as_logins(c.p.get("assignees"), "assignees"));
    // Unlike gh:prLabels, each label is not checked as a line here.
    let labels = {
        let empty = json!([]);
        let v = c.p.get("labels").filter(|v| !v.is_null()).unwrap_or(&empty);
        try_out!(as_string_array(Some(v), "labels", 100))
    };
    let mut note = |what: &str, r: Result<(), Friendly>| {
        if let Err(e) = r {
            warnings.push(format!("{what}: {}", e.message));
        }
    };
    if !reviewers.is_empty() {
        note(
            "Reviewers",
            add_remove(
                &c.client,
                format!("{base}/pulls/{number}/requested_reviewers"),
                "reviewers",
                &reviewers,
                &[],
                ("request reviewers", "remove reviewers"),
            )
            .await,
        );
    }
    if !assignees.is_empty() {
        note(
            "Assignees",
            add_remove(
                &c.client,
                format!("{base}/issues/{number}/assignees"),
                "assignees",
                &assignees,
                &[],
                ("assign users", "remove assignees"),
            )
            .await,
        );
    }
    if !labels.is_empty() {
        let r = send(
            &c.client,
            "PUT",
            format!("{base}/issues/{number}/labels"),
            Some(json!({ "labels": labels })),
            "change labels",
        )
        .await
        .map(|_| ());
        note("Labels", r);
    }
    match c.p.get("milestone") {
        None | Some(Value::Null) => {}
        m => {
            // `asNum` throws inside the attempt: its message becomes the warning.
            let r = match as_num(m, "milestone") {
                Ok(n) => send(
                    &c.client,
                    "PATCH",
                    format!("{base}/issues/{number}"),
                    Some(json!({ "milestone": n })),
                    "change the milestone",
                )
                .await
                .map(|_| ()),
                Err(_) => Err(err("invalid", "", "failed", vec![])),
            };
            note("Milestone", r);
        }
    }
    let status = if warnings.is_empty() {
        "SUCCESS"
    } else {
        "WARNING"
    };
    record_operation(
        env,
        &c.repo,
        "PR Created",
        status,
        format!(
            "#{} {head} → {base_branch} as {}: {}",
            js_string(&created["number"]),
            c.login,
            js_string(&url)
        ),
    );
    Outcome::Ok(
        json!({ "number": created.get("number").cloned().unwrap_or(Value::Null), "url": url, "warnings": warnings }),
    )
}
