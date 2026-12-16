//! Pull request lists, details, checks of a commit and branch comparison
//! (githubHandlers.ts gh:prList / gh:prDetails / gh:refChecks / gh:prCompare and
//! src/main/github/services/pullRequests.ts).

use super::common::{
    as_branch_name, as_enum, as_optional_string, as_string, git, truthy as js_truthy, Friendly,
    Outcome, StrOpts,
};
use super::github::{
    as_num, err, js_string, map_check, permissions_from, repo_ctx, repo_path, truthy, RepoCtx,
    CHECK_CONTEXTS,
};
use super::Env;
use crate::github::client::{GitHubClient, RequestOptions};
use crate::github::pr_query::{ensure_pr, get_qualifier, scope_to_repo, state_of, tokenize};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::time::Duration;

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

// ------------------------------------------------------------------ JS value helpers

/// `a?.b?.c`: None is `undefined` (a missing field, or a null/undefined on the way).
fn at<'a>(v: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut cur = v;
    for (i, k) in path.iter().enumerate() {
        if i > 0 && cur.is_null() {
            return None;
        }
        cur = cur.as_object()?.get(*k)?;
    }
    Some(cur)
}

/// `x ?? null`.
fn nn(v: Option<&Value>) -> Value {
    v.cloned().unwrap_or(Value::Null)
}

/// `x ?? fallback` (null and undefined both fall back).
fn or<'a>(v: Option<&'a Value>, fallback: &'a Value) -> &'a Value {
    match v {
        Some(x) if !x.is_null() => x,
        _ => fallback,
    }
}

/// `${x}` in a template string.
fn tpl(v: Option<&Value>) -> String {
    match v {
        None => "undefined".into(),
        Some(x) => js_string(x),
    }
}

/// Sets `key` unless the value is `undefined` (JSON.stringify drops those).
fn put(m: &mut Map<String, Value>, key: &str, v: Option<&Value>) {
    if let Some(x) = v {
        m.insert(key.to_string(), x.clone());
    }
}

fn nodes(v: Option<&Value>) -> Vec<Value> {
    v.and_then(Value::as_array).cloned().unwrap_or_default()
}

// ------------------------------------------------------------------ list items

/// `toListItem`.
fn to_list_item(p: &Value) -> Value {
    let mut reviewers: Vec<(String, Value)> = Vec::new();
    let mut set = |who: String, state: Value, only_new: bool| match reviewers
        .iter_mut()
        .find(|(w, _)| *w == who)
    {
        Some(e) if !only_new => e.1 = state,
        Some(_) => {}
        None => reviewers.push((who, state)),
    };
    for r in nodes(at(p, &["latestReviews", "nodes"])) {
        if truthy(&r["author"]) {
            set(
                tpl(at(&r, &["author", "login"])),
                r.get("state").cloned().unwrap_or(Value::Null),
                false,
            );
        }
    }
    for r in nodes(at(p, &["reviewRequests", "nodes"])) {
        let who = at(&r, &["requestedReviewer", "login"])
            .filter(|x| !x.is_null())
            .or(at(&r, &["requestedReviewer", "name"]));
        if let Some(w) = who.filter(|w| truthy(w)) {
            set(js_string(w), json!("REQUESTED"), true);
        }
    }
    let mut m = Map::new();
    for k in ["id", "number", "title", "state", "isDraft"] {
        put(&mut m, k, p.get(k));
    }
    let author = if truthy(&p["author"]) {
        let mut a = Map::new();
        put(&mut a, "login", p["author"].get("login"));
        put(&mut a, "avatarUrl", p["author"].get("avatarUrl"));
        Value::Object(a)
    } else {
        Value::Null
    };
    m.insert("author".into(), author);
    m.insert(
        "authorIsBot".into(),
        json!(at(p, &["author", "__typename"]) == Some(&json!("Bot"))),
    );
    put(&mut m, "assignees", at(p, &["assignees", "nodes"]));
    m.insert(
        "reviewers".into(),
        json!(reviewers
            .into_iter()
            .map(|(login, state)| json!({ "login": login, "state": state }))
            .collect::<Vec<_>>()),
    );
    put(&mut m, "labels", at(p, &["labels", "nodes"]));
    m.insert("milestone".into(), nn(at(p, &["milestone", "title"])));
    put(&mut m, "createdAt", p.get("createdAt"));
    put(&mut m, "updatedAt", p.get("updatedAt"));
    put(&mut m, "comments", at(p, &["comments", "totalCount"]));
    put(&mut m, "commits", at(p, &["commits", "totalCount"]));
    for k in ["changedFiles", "reviewDecision"] {
        put(&mut m, k, p.get(k));
    }
    let first = at(p, &["rollup", "nodes"]).and_then(|n| n.get(0));
    m.insert(
        "checks".into(),
        nn(first.and_then(|f| at(f, &["commit", "statusCheckRollup", "state"]))),
    );
    for k in [
        "mergeable",
        "mergeStateStatus",
        "baseRefName",
        "headRefName",
    ] {
        put(&mut m, k, p.get(k));
    }
    Value::Object(m)
}

const PR_LIST_FIELDS: &str = r#"
  id number title state isDraft createdAt updatedAt baseRefName headRefName
  author { __typename login avatarUrl }
  assignees(first: 10) { nodes { login avatarUrl } }
  labels(first: 15) { nodes { name color } }
  milestone { title }
  comments { totalCount }
  commits { totalCount }
  changedFiles reviewDecision mergeable mergeStateStatus
  reviewRequests(first: 10) { nodes { requestedReviewer { ... on User { login } ... on Team { name } ... on Bot { login } } } }
  latestReviews(first: 10) { nodes { author { login } state } }
  rollup: commits(last: 1) { nodes { commit { statusCheckRollup { state } } } }"#;

// ------------------------------------------------------------------ list queries

struct ListQuery {
    state: String,
    sort: String,
    author: Option<String>,
    label: Option<String>,
    milestone: Option<String>,
    assignee: Option<String>,
    review: String,
    text: Option<String>,
    after: Option<String>,
    raw: Option<String>,
    source: Option<String>,
}

/// `qv`: quote a qualifier value when it contains spaces; strip characters that would break the query.
fn qv(v: &str) -> String {
    let clean = crate::js::trim(&v.replace(['"', '\\'], "")).to_string();
    if clean.chars().any(char::is_whitespace) {
        format!("\"{clean}\"")
    } else {
        clean
    }
}

/// `buildPrSearchQuery`.
fn build_search(owner: &str, name: &str, q: &ListQuery) -> String {
    let mut parts = vec![format!("repo:{owner}/{name}"), "is:pr".to_string()];
    match q.state.as_str() {
        "open" => parts.push("is:open".into()),
        "closed" => parts.extend(["is:closed".to_string(), "is:unmerged".to_string()]),
        "merged" => parts.push("is:merged".into()),
        _ => {}
    }
    if let Some(a) = &q.author {
        parts.push(format!("author:{}", qv(a)));
    }
    if let Some(l) = &q.label {
        parts.push(format!("label:{}", qv(l)));
    }
    if let Some(m) = &q.milestone {
        parts.push(format!("milestone:{}", qv(m)));
    }
    if let Some(a) = &q.assignee {
        parts.push(if a == "__none__" {
            "no:assignee".into()
        } else {
            format!("assignee:{}", qv(a))
        });
    }
    match q.review.as_str() {
        "none" | "required" | "approved" | "changes_requested" => {
            parts.push(format!("review:{}", q.review))
        }
        "reviewed-by-me" => parts.push("reviewed-by:@me".into()),
        "review-requested-me" => parts.push("review-requested:@me".into()),
        _ => {}
    }
    let sort = match q.sort.as_str() {
        "newest" => Some("sort:created-desc"),
        "oldest" => Some("sort:created-asc"),
        "recently-updated" => Some("sort:updated-desc"),
        "least-recently-updated" => Some("sort:updated-asc"),
        "most-comments" => Some("sort:comments-desc"),
        "least-comments" => Some("sort:comments-asc"),
        _ => None,
    };
    if let Some(s) = sort {
        parts.push(s.into());
    }
    if let Some(t) = &q.text {
        let t = crate::js::trim(&t.replace(['"', '\\'], " ")).to_string();
        if !t.is_empty() {
            parts.push(t);
        }
    }
    parts.join(" ")
}

/// `effectiveSearch`: the user's query scoped to this repository.
fn effective_search(owner: &str, name: &str, q: &ListQuery) -> String {
    match &q.raw {
        None => build_search(owner, name, q),
        Some(raw) => crate::js::trim(&format!(
            "repo:{owner}/{name} {}",
            ensure_pr(&scope_to_repo(&raw.replace('\\', " ")))
        ))
        .to_string(),
    }
}

/// `matchesQuery`: does a list item match the simple qualifiers of a query?
fn matches_query(p: &Value, raw: &str) -> bool {
    let lower = |v: &Value| v.as_str().unwrap_or("").to_lowercase();
    for t in tokenize(raw) {
        let v = t.value.to_lowercase();
        let ok = match t.key.as_deref() {
            None => {
                p["title"]
                    .as_str()
                    .unwrap_or("")
                    .to_lowercase()
                    .contains(&v)
                    || js_string(&p["number"]) == v.strip_prefix('#').unwrap_or(&v)
            }
            Some("author") => lower(&p["author"]["login"]) == v,
            Some("label") => nodes(p.get("labels"))
                .iter()
                .any(|l| lower(&l["name"]) == v),
            Some("assignee") => nodes(p.get("assignees"))
                .iter()
                .any(|a| lower(&a["login"]) == v),
            Some("base") => lower(&p["baseRefName"]) == v,
            Some("head") => lower(&p["headRefName"]) == v,
            Some("milestone") => lower(&p["milestone"]) == v,
            Some("draft") => p["isDraft"] == json!(v == "true"),
            Some("is") => {
                if v != "draft" {
                    continue;
                }
                truthy(&p["isDraft"])
            }
            Some("review") => {
                let d = &p["reviewDecision"];
                match v.as_str() {
                    "approved" => d == "APPROVED",
                    "changes_requested" => d == "CHANGES_REQUESTED",
                    "required" => d == "REVIEW_REQUIRED",
                    "none" => !truthy(d),
                    _ => continue,
                }
            }
            Some("status") => {
                let want = match v.as_str() {
                    "success" => "success",
                    "failure" => "failure",
                    _ => "pending",
                };
                lower(&p["checks"]) == want
            }
            Some("no") => match v.as_str() {
                "label" => nodes(p.get("labels")).is_empty(),
                "assignee" => nodes(p.get("assignees")).is_empty(),
                "milestone" => !truthy(&p["milestone"]),
                _ => continue,
            },
            Some(_) => continue,
        };
        if if t.negated { ok } else { !ok } {
            return false;
        }
    }
    true
}

/// `listPullRequests`: GitHub search, so filters and sorting combine exactly like on github.com.
async fn list_search(
    c: &GitHubClient,
    owner: &str,
    name: &str,
    q: &ListQuery,
) -> Result<Value, Friendly> {
    let query = format!(
        "query($q: String!, $after: String) {{
        search(query: $q, type: ISSUE, first: 25, after: $after) {{
          issueCount
          pageInfo {{ endCursor hasNextPage }}
          nodes {{ ... on PullRequest {{ {PR_LIST_FIELDS} }} }}
        }}
      }}"
    );
    let effective = effective_search(owner, name, q);
    let d = c
        .graphql(
            &query,
            json!({ "q": effective, "after": q.after }),
            Some("load pull requests"),
        )
        .await?;
    let s = &d["search"];
    if !s.is_object() {
        return Err(err(
            "github-unexpected",
            "GitHub Request Failed",
            "GitHub answered the search without results.",
            vec![],
        ));
    }
    let items: Vec<Value> = nodes(s.get("nodes"))
        .iter()
        .filter(|n| n.get("number").is_some())
        .map(to_list_item)
        .collect();
    Ok(json!({
        "items": items, "total": s["issueCount"], "endCursor": s["pageInfo"]["endCursor"], "hasNextPage": s["pageInfo"]["hasNextPage"],
        "source": "search", "notice": null, "query": effective,
    }))
}

/// `prCounts`: open / closed / merged totals straight from the repository (None when hidden).
async fn pr_counts(
    c: &GitHubClient,
    owner: &str,
    name: &str,
) -> Result<Option<(Value, Value, Value)>, Friendly> {
    let q = "query($o: String!, $n: String!) { repository(owner: $o, name: $n) {
      open: pullRequests(states: OPEN) { totalCount } closed: pullRequests(states: CLOSED) { totalCount } merged: pullRequests(states: MERGED) { totalCount } } }";
    let d = c
        .graphql(
            q,
            json!({ "o": owner, "n": name }),
            Some("count pull requests"),
        )
        .await?;
    let x = &d["repository"];
    if truthy(&x["open"]) && truthy(&x["closed"]) && truthy(&x["merged"]) {
        return Ok(Some((
            x["open"]["totalCount"].clone(),
            x["closed"]["totalCount"].clone(),
            x["merged"]["totalCount"].clone(),
        )));
    }
    Ok(None)
}

/// `listFromRepository`: works even when the search index has nothing for this repository.
async fn list_from_repository(
    c: &GitHubClient,
    owner: &str,
    name: &str,
    raw: &str,
    after: Option<&str>,
) -> Result<Value, Friendly> {
    let st = state_of(raw);
    let states: Vec<String> = if st == "all" {
        vec!["OPEN".into(), "CLOSED".into(), "MERGED".into()]
    } else {
        vec![st.to_uppercase()]
    };
    let sort = get_qualifier(raw, "sort").unwrap_or_else(|| "created-desc".into());
    let field = if sort.starts_with("updated") {
        "UPDATED_AT"
    } else {
        "CREATED_AT"
    };
    let direction = if sort.ends_with("asc") { "ASC" } else { "DESC" };
    let q = format!(
        "query($o: String!, $n: String!, $after: String, $states: [PullRequestState!]) {{ repository(owner: $o, name: $n) {{
      pullRequests(first: 50, after: $after, states: $states, orderBy: {{ field: {field}, direction: {direction} }}) {{
        totalCount pageInfo {{ endCursor hasNextPage }} nodes {{ {PR_LIST_FIELDS} }} }} }} }}"
    );
    let d = c
        .graphql(
            &q,
            json!({ "o": owner, "n": name, "after": after, "states": states }),
            Some("load pull requests"),
        )
        .await?;
    let conn = &d["repository"]["pullRequests"];
    if !truthy(conn) {
        return Err(err(
            "not-found",
            "Repository Not Visible",
            format!("The signed-in token cannot see {owner}/{name}."),
            vec![],
        ));
    }
    let all: Vec<Value> = nodes(conn.get("nodes")).iter().map(to_list_item).collect();
    let items: Vec<Value> = all
        .iter()
        .filter(|p| matches_query(p, raw))
        .cloned()
        .collect();
    let total = if items.len() != all.len() {
        json!(items.len())
    } else {
        conn["totalCount"].clone()
    };
    Ok(json!({
        "items": items, "total": total, "endCursor": conn["pageInfo"]["endCursor"], "hasNextPage": conn["pageInfo"]["hasNextPage"],
        "source": "repository", "notice": null, "query": raw,
    }))
}

/// `listFromRest`: when GraphQL is refused for pull requests but REST is allowed.
async fn list_from_rest(
    c: &GitHubClient,
    owner: &str,
    name: &str,
    raw: &str,
) -> Result<Value, Friendly> {
    let st = state_of(raw);
    let sort = get_qualifier(raw, "sort").unwrap_or_else(|| "created-desc".into());
    let state = match st {
        "open" => "open",
        "all" => "all",
        _ => "closed",
    };
    let rows = c
        .get(
            &format!("{}/pulls", repo_path(owner, name)),
            RequestOptions {
                query: vec![
                    ("state", state.to_string()),
                    ("per_page", "100".into()),
                    (
                        "sort",
                        (if sort.starts_with("updated") {
                            "updated"
                        } else {
                            "created"
                        })
                        .into(),
                    ),
                    (
                        "direction",
                        (if sort.ends_with("asc") { "asc" } else { "desc" }).into(),
                    ),
                ],
                action: Some("load pull requests"),
                ..Default::default()
            },
        )
        .await?;
    let empty = Value::Null;
    let all: Vec<Value> = nodes(Some(&rows))
        .iter()
        .map(|p| {
            let user = &p["user"];
            let author = if truthy(user) {
                let mut a = Map::new();
                put(&mut a, "login", user.get("login"));
                put(&mut a, "avatarUrl", user.get("avatar_url"));
                Value::Object(a)
            } else {
                Value::Null
            };
            let mut m = Map::new();
            m.insert(
                "id".into(),
                json!(js_string(or(
                    p.get("node_id"),
                    p.get("id").unwrap_or(&empty)
                ))),
            );
            put(&mut m, "number", p.get("number"));
            m.insert("title".into(), or(p.get("title"), &json!("")).clone());
            let state = if truthy(&p["merged_at"]) {
                "MERGED"
            } else if p["state"] == "open" {
                "OPEN"
            } else {
                "CLOSED"
            };
            m.insert("state".into(), json!(state));
            m.insert("isDraft".into(), json!(truthy(&p["draft"])));
            m.insert("author".into(), author);
            m.insert(
                "authorIsBot".into(),
                json!(at(p, &["user", "type"]) == Some(&json!("Bot"))),
            );
            let users = |k: &str, state: Option<&str>| -> Value {
                json!(nodes(p.get(k))
                    .iter()
                    .map(|u| {
                        let mut x = Map::new();
                        put(&mut x, "login", u.get("login"));
                        match state {
                            Some(s) => {
                                x.insert("state".into(), json!(s));
                            }
                            None => put(&mut x, "avatarUrl", u.get("avatar_url")),
                        }
                        Value::Object(x)
                    })
                    .collect::<Vec<_>>())
            };
            m.insert("assignees".into(), users("assignees", None));
            m.insert(
                "reviewers".into(),
                users("requested_reviewers", Some("REQUESTED")),
            );
            let labels: Vec<Value> = nodes(p.get("labels"))
                .iter()
                .map(|l| {
                    let mut x = Map::new();
                    put(&mut x, "name", l.get("name"));
                    x.insert("color".into(), or(l.get("color"), &json!("888888")).clone());
                    x.insert("description".into(), nn(l.get("description")));
                    Value::Object(x)
                })
                .collect();
            m.insert("labels".into(), json!(labels));
            m.insert("milestone".into(), nn(at(p, &["milestone", "title"])));
            put(&mut m, "createdAt", p.get("created_at"));
            put(&mut m, "updatedAt", p.get("updated_at"));
            for k in ["comments", "commits", "changedFiles"] {
                m.insert(k.into(), json!(0));
            }
            m.insert("reviewDecision".into(), Value::Null);
            m.insert("checks".into(), Value::Null);
            m.insert("mergeable".into(), json!("UNKNOWN"));
            m.insert("mergeStateStatus".into(), json!("UNKNOWN"));
            m.insert(
                "baseRefName".into(),
                or(at(p, &["base", "ref"]), &json!("")).clone(),
            );
            m.insert(
                "headRefName".into(),
                or(at(p, &["head", "ref"]), &json!("")).clone(),
            );
            Value::Object(m)
        })
        // "closed" over REST also includes merged ones: keep the state the query asked for.
        .filter(|p| st == "all" || p["state"] == json!(st.to_uppercase()))
        .collect();
    let items: Vec<Value> = all.into_iter().filter(|p| matches_query(p, raw)).collect();
    Ok(
        json!({ "items": items, "total": items.len(), "endCursor": null, "hasNextPage": false, "source": "rest", "notice": null, "query": raw }),
    )
}

const GH_LIST_FIELDS: &str = "id,number,title,state,isDraft,author,assignees,labels,milestone,createdAt,updatedAt,comments,changedFiles,reviewDecision,statusCheckRollup,mergeable,mergeStateStatus,baseRefName,headRefName,reviewRequests,latestReviews";

/// `fromGhJson`: `gh pr list --json …` rows as list items.
fn from_gh_json(rows: &[Value]) -> Vec<Value> {
    let rollup = |checks: Option<&Value>| -> Value {
        let list = nodes(checks);
        if list.is_empty() {
            return Value::Null;
        }
        let states: Vec<String> = list
            .iter()
            .map(|c| {
                let pick = [&c["conclusion"], &c["state"], &c["status"]]
                    .into_iter()
                    .find(|v| truthy(v));
                pick.map(js_string).unwrap_or_default().to_uppercase()
            })
            .collect();
        if states.iter().any(|s| {
            [
                "FAILURE",
                "ERROR",
                "TIMED_OUT",
                "CANCELLED",
                "ACTION_REQUIRED",
            ]
            .contains(&s.as_str())
        }) {
            return json!("FAILURE");
        }
        if states.iter().any(|s| {
            [
                "PENDING",
                "IN_PROGRESS",
                "QUEUED",
                "EXPECTED",
                "WAITING",
                "",
            ]
            .contains(&s.as_str())
        }) {
            return json!("PENDING");
        }
        json!("SUCCESS")
    };
    rows.iter()
        .map(|p| {
            let mut reviewers: Vec<(String, Value)> = Vec::new();
            for rv in nodes(p.get("latestReviews")) {
                if let Some(l) = at(&rv, &["author", "login"]).filter(|l| truthy(l)) {
                    let who = js_string(l);
                    let state = rv.get("state").cloned().unwrap_or(Value::Null);
                    match reviewers.iter_mut().find(|(w, _)| *w == who) {
                        Some(e) => e.1 = state,
                        None => reviewers.push((who, state)),
                    }
                }
            }
            for rq in nodes(p.get("reviewRequests")) {
                let who = [rq.get("login"), rq.get("name"), rq.get("slug")].into_iter().flatten().find(|v| !v.is_null());
                if let Some(w) = who.filter(|w| truthy(w)) {
                    let w = js_string(w);
                    if !reviewers.iter().any(|(x, _)| *x == w) {
                        reviewers.push((w, json!("REQUESTED")));
                    }
                }
            }
            let author = match at(p, &["author", "login"]).filter(|l| truthy(l)) {
                Some(l) => json!({ "login": js_string(l).strip_prefix("app/").map(str::to_string).unwrap_or_else(|| js_string(l)), "avatarUrl": "" }),
                None => Value::Null,
            };
            let count = |k: &str| p[k].as_array().map_or(0, Vec::len);
            let mut m = Map::new();
            m.insert("id".into(), match p.get("id").filter(|v| !v.is_null()) {
                Some(v) => v.clone(),
                None => json!(format!("gh-{}", tpl(p.get("number")))),
            });
            put(&mut m, "number", p.get("number"));
            m.insert("title".into(), or(p.get("title"), &json!("")).clone());
            let state = match p["state"].as_str() {
                Some("MERGED") => "MERGED",
                Some("CLOSED") => "CLOSED",
                _ => "OPEN",
            };
            m.insert("state".into(), json!(state));
            m.insert("isDraft".into(), json!(truthy(&p["isDraft"])));
            m.insert("author".into(), author);
            m.insert("authorIsBot".into(), json!(truthy(&p["author"]["is_bot"])));
            m.insert(
                "assignees".into(),
                json!(nodes(p.get("assignees")).iter().map(|a| { let mut x = Map::new(); put(&mut x, "login", a.get("login")); x.insert("avatarUrl".into(), json!("")); Value::Object(x) }).collect::<Vec<_>>()),
            );
            m.insert("reviewers".into(), json!(reviewers.into_iter().map(|(l, s)| json!({ "login": l, "state": s })).collect::<Vec<_>>()));
            m.insert(
                "labels".into(),
                json!(nodes(p.get("labels")).iter().map(|l| { let mut x = Map::new(); put(&mut x, "name", l.get("name")); x.insert("color".into(), or(l.get("color"), &json!("888888")).clone()); Value::Object(x) }).collect::<Vec<_>>()),
            );
            m.insert("milestone".into(), nn(at(p, &["milestone", "title"])));
            put(&mut m, "createdAt", p.get("createdAt"));
            match p.get("updatedAt").filter(|v| !v.is_null()) {
                Some(v) => {
                    m.insert("updatedAt".into(), v.clone());
                }
                None => put(&mut m, "updatedAt", p.get("createdAt")),
            }
            m.insert("comments".into(), json!(count("comments")));
            m.insert("commits".into(), json!(count("commits")));
            m.insert("changedFiles".into(), or(p.get("changedFiles"), &json!(0)).clone());
            m.insert("reviewDecision".into(), if truthy(&p["reviewDecision"]) { p["reviewDecision"].clone() } else { Value::Null });
            m.insert("checks".into(), rollup(p.get("statusCheckRollup")));
            m.insert("mergeable".into(), or(p.get("mergeable"), &json!("UNKNOWN")).clone());
            m.insert("mergeStateStatus".into(), or(p.get("mergeStateStatus"), &json!("UNKNOWN")).clone());
            m.insert("baseRefName".into(), or(p.get("baseRefName"), &json!("")).clone());
            m.insert("headRefName".into(), or(p.get("headRefName"), &json!("")).clone());
            Value::Object(m)
        })
        .collect()
}

/// `runGhChecked`: stdout of a successful `gh` run; a failure explained (stdin gets `input`).
pub(super) async fn run_gh_checked(
    args: &[String],
    cwd: &str,
    input: &str,
) -> Result<String, Friendly> {
    use tokio::io::AsyncWriteExt;
    let mut cmd = tokio::process::Command::new("gh");
    cmd.args(args)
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
                "Install the GitHub CLI from cli.github.com and run \"gh auth login\".",
                vec![],
            ))
        }
        Err(e) => return Err(err("gh-failed", "GitHub CLI Failed", e.to_string(), vec![])),
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes()).await;
    }
    let out = tokio::time::timeout(Duration::from_secs(120), child.wait_with_output()).await;
    let (code, stdout, stderr) = match out {
        Ok(Ok(o)) => (
            o.status.code(),
            String::from_utf8_lossy(&o.stdout).into_owned(),
            String::from_utf8_lossy(&o.stderr).into_owned(),
        ),
        Ok(Err(e)) => return Err(err("gh-failed", "GitHub CLI Failed", e.to_string(), vec![])),
        Err(_) => (None, String::new(), String::new()),
    };
    if code == Some(0) {
        return Ok(stdout);
    }
    let text = crate::js::slice_utf16(
        &crate::redact::redact_secrets(crate::js::trim(&format!("{stdout}\n{stderr}")), &[]),
        4000,
    );
    static NOT_AUTHED: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"(?i)gh auth login|not logged in").unwrap());
    let mut f = if NOT_AUTHED.is_match(&text) {
        err(
            "gh-auth",
            "GitHub CLI Not Signed In",
            "Run \"gh auth login\" in a terminal, then try again.",
            vec![],
        )
    } else {
        let last = text
            .split('\n')
            .rfind(|l| !l.is_empty())
            .map(str::to_string);
        let code = code.map_or("null".to_string(), |c| c.to_string());
        err(
            "gh-failed",
            "GitHub CLI Reported a Problem",
            last.unwrap_or_else(|| format!("gh exited with code {code}.")),
            vec![],
        )
    };
    f.extra.insert("technical".into(), json!(text));
    Err(f)
}

// ------------------------------------------------------------------ gh:prList

pub async fn pr_list(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let q = match c.p.get("query") {
        Some(Value::Object(m)) => m.clone(),
        _ => return Outcome::Err(Friendly::invalid("query must be an object")),
    };
    let opt = |k: &str, name: &str, max: usize| {
        as_optional_string(
            q.get(k),
            name,
            StrOpts {
                max,
                ..Default::default()
            },
        )
    };
    let query = ListQuery {
        state: try_out!(as_enum(
            q.get("state"),
            "state",
            &["open", "closed", "merged", "all"]
        )),
        sort: try_out!(as_enum(
            q.get("sort"),
            "sort",
            &[
                "best-match",
                "newest",
                "oldest",
                "recently-updated",
                "least-recently-updated",
                "most-comments",
                "least-comments"
            ]
        )),
        author: try_out!(opt("author", "author", 100)),
        label: try_out!(opt("label", "label", 100)),
        milestone: try_out!(opt("milestone", "milestone", 200)),
        assignee: try_out!(opt("assignee", "assignee", 100)),
        review: if js_truthy(q.get("review")) {
            try_out!(as_enum(
                q.get("review"),
                "review",
                &[
                    "",
                    "none",
                    "required",
                    "approved",
                    "changes_requested",
                    "reviewed-by-me",
                    "review-requested-me"
                ]
            ))
        } else {
            String::new()
        },
        text: try_out!(opt("text", "search", 200)),
        after: try_out!(opt("after", "cursor", 200)),
        raw: match q.get("raw") {
            None | Some(Value::Null) => None,
            v => Some(try_out!(as_string(
                v,
                "search",
                StrOpts {
                    min: 0,
                    max: 500,
                    trim: false,
                    ..Default::default()
                }
            ))),
        },
        source: if js_truthy(q.get("source")) {
            Some(try_out!(as_enum(
                q.get("source"),
                "source",
                &["search", "repository", "gh"]
            )))
        } else {
            None
        },
    };
    let (owner, name) = (c.owner.as_str(), c.name.as_str());
    static REPO_PREFIX: Lazy<Regex> = Lazy::new(|| Regex::new(r"^repo:\S+\s*").unwrap());
    let raw = match &query.raw {
        Some(r) => r.clone(),
        None => REPO_PREFIX
            .replace(&effective_search(owner, name, &query), "")
            .into_owned(),
    };
    if query.after.is_some() && query.source.as_deref() == Some("repository") {
        return match list_from_repository(&c.client, owner, name, &raw, query.after.as_deref())
            .await
        {
            Ok(v) => Outcome::Ok(v),
            Err(e) => Outcome::Err(e),
        };
    }
    let counts = if query.after.is_some() {
        None
    } else {
        pr_counts(&c.client, owner, name).await.ok().flatten()
    };
    let counted = query.after.is_none() && counts.is_some();
    let (mut res, search_error) = match list_search(&c.client, owner, name, &query).await {
        Ok(v) => (Some(v), None),
        Err(e) => (None, Some(e)),
    };
    let empty = |r: &Option<Value>| {
        r.as_ref()
            .is_some_and(|v| v["items"].as_array().is_some_and(Vec::is_empty))
    };
    let known = counts.as_ref().map_or(0.0, |(o, c2, m)| {
        o.as_f64().unwrap_or(0.0) + c2.as_f64().unwrap_or(0.0) + m.as_f64().unwrap_or(0.0)
    });
    if query.after.is_none() && counted && (res.is_none() || (known > 0.0 && empty(&res))) {
        if let Ok(v) = list_from_repository(&c.client, owner, name, &raw, None).await {
            res = Some(v);
        }
    }
    let unreadable = |r: &Option<Value>| r.is_none() || (counts.is_none() && empty(r));
    if query.after.is_none() && unreadable(&res) {
        if let Ok(mut v) = list_from_rest(&c.client, owner, name, &raw).await {
            v["counts"] = Value::Null;
            v["notice"] = json!(format!(
                "GitHub refuses {}'s token GraphQL access to pull requests, so this list comes from the REST API: reviews and checks are not shown. Grant \"Pull requests: Read\" to the token (or sign in again) for the full view.",
                c.login
            ));
            return Outcome::Ok(v);
        }
    }
    let mut gh_problem: Option<String> = None;
    if query.after.is_none() && unreadable(&res) {
        match gh_list(&c, &raw).await {
            Ok(v) => return Outcome::Ok(v),
            Err(m) => gh_problem = Some(m),
        }
    }
    let Some(mut res) = res else {
        return Outcome::Err(search_error.unwrap_or_else(|| {
            err(
                "github-error",
                "GitHub Request Failed",
                "Pull requests could not be loaded.",
                vec![],
            )
        }));
    };
    // `counts === null`: not when they were never asked for (a later page).
    let notice = if query.after.is_none() && counts.is_none() && empty(&Some(res.clone())) {
        json!(format!(
            "GitHub returned no pull requests for {}.{}",
            c.login,
            gh_problem.map(|p| format!(" {p}")).unwrap_or_default()
        ))
    } else {
        Value::Null
    };
    res["notice"] = notice;
    res["counts"] = match counts {
        Some((o, cl, m)) => json!({ "open": o, "closed": cl, "merged": m }),
        None => Value::Null,
    };
    Outcome::Ok(res)
}

/// The list through the user's own GitHub CLI login (the token cannot see the repository).
async fn gh_list(c: &RepoCtx, raw: &str) -> Result<Value, String> {
    let host = super::github::cli_host(&c.api_base);
    let repo = if host == "github.com" {
        format!("{}/{}", c.owner, c.name)
    } else {
        format!("{host}/{}/{}", c.owner, c.name)
    };
    let args: Vec<String> = [
        "pr",
        "list",
        "--repo",
        &repo,
        "--state",
        "all",
        "--limit",
        "200",
        &format!("--search={}", ensure_pr(&scope_to_repo(raw))),
        "--json",
        GH_LIST_FIELDS,
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = run_gh_checked(&args, &c.repo.path, "")
        .await
        .map_err(|f| f.message)?;
    let text = crate::js::trim(&out);
    let rows: Value = serde_json::from_str(if text.starts_with('[') { text } else { "[]" })
        .map_err(|e| e.to_string())?;
    let items = from_gh_json(rows.as_array().map(Vec::as_slice).unwrap_or(&[]));
    Ok(json!({
        "items": items, "total": items.len(), "endCursor": null, "hasNextPage": false,
        "source": "gh", "notice": null, "query": raw, "counts": null,
    }))
}

// ------------------------------------------------------------------ gh:prDetails

fn details_query() -> String {
    format!(
        r#"
query($owner: String!, $name: String!, $number: Int!) {{
  repository(owner: $owner, name: $name) {{
    viewerPermission
    pullRequest(number: $number) {{
      {PR_LIST_FIELDS}
      body url merged mergedAt mergedBy {{ login }} mergeCommit {{ oid }} closedAt additions deletions
      headRefOid headRepository {{ nameWithOwner }} viewerCanUpdate viewerDidAuthor
      allLabels: labels(first: 30) {{ nodes {{ id name color description }} }}
      latestReviews(first: 10) {{ nodes {{ submittedAt }} }}
      milestone {{ title number }}
      closingIssuesReferences(first: 10) {{ nodes {{ number title url state }} }}
      reviewThreads(first: 100) {{ nodes {{
        id isResolved isOutdated viewerCanResolve viewerCanUnresolve path line diffSide
        comments(first: 50) {{ nodes {{ id databaseId author {{ login avatarUrl }} body createdAt updatedAt viewerCanUpdate url path line originalLine diffHunk replyTo {{ databaseId }} }} }}
      }} }}
      timelineItems(first: 100, itemTypes: [ISSUE_COMMENT, PULL_REQUEST_REVIEW, PULL_REQUEST_COMMIT, LABELED_EVENT, UNLABELED_EVENT, ASSIGNED_EVENT, UNASSIGNED_EVENT, REVIEW_REQUESTED_EVENT, REVIEW_REQUEST_REMOVED_EVENT, MERGED_EVENT, CLOSED_EVENT, REOPENED_EVENT, RENAMED_TITLE_EVENT, HEAD_REF_FORCE_PUSHED_EVENT, MILESTONED_EVENT, DEMILESTONED_EVENT, READY_FOR_REVIEW_EVENT, CONVERT_TO_DRAFT_EVENT, BASE_REF_CHANGED_EVENT]) {{
        pageInfo {{ hasNextPage }}
        nodes {{ __typename
          ... on IssueComment {{ id databaseId author {{ login avatarUrl }} body createdAt updatedAt viewerCanUpdate url }}
          ... on PullRequestReview {{ id author {{ login avatarUrl }} state body submittedAt createdAt url }}
          ... on PullRequestCommit {{ commit {{ oid messageHeadline committedDate author {{ name user {{ login }} }} }} }}
          ... on LabeledEvent {{ createdAt actor {{ login }} label {{ name }} }}
          ... on UnlabeledEvent {{ createdAt actor {{ login }} label {{ name }} }}
          ... on AssignedEvent {{ createdAt actor {{ login }} assignee {{ ... on User {{ login }} }} }}
          ... on UnassignedEvent {{ createdAt actor {{ login }} assignee {{ ... on User {{ login }} }} }}
          ... on ReviewRequestedEvent {{ createdAt actor {{ login }} requestedReviewer {{ ... on User {{ login }} ... on Team {{ name }} }} }}
          ... on ReviewRequestRemovedEvent {{ createdAt actor {{ login }} requestedReviewer {{ ... on User {{ login }} ... on Team {{ name }} }} }}
          ... on MergedEvent {{ createdAt actor {{ login }} commit {{ oid }} mergeRefName }}
          ... on ClosedEvent {{ createdAt actor {{ login }} }}
          ... on ReopenedEvent {{ createdAt actor {{ login }} }}
          ... on RenamedTitleEvent {{ createdAt actor {{ login }} previousTitle currentTitle }}
          ... on HeadRefForcePushedEvent {{ createdAt actor {{ login }} }}
          ... on MilestonedEvent {{ createdAt actor {{ login }} milestoneTitle }}
          ... on DemilestonedEvent {{ createdAt actor {{ login }} milestoneTitle }}
          ... on ReadyForReviewEvent {{ createdAt actor {{ login }} }}
          ... on ConvertToDraftEvent {{ createdAt actor {{ login }} }}
          ... on BaseRefChangedEvent {{ createdAt actor {{ login }} previousRefName currentRefName }}
        }}
      }}
      checks: commits(last: 1) {{ nodes {{ commit {{ statusCheckRollup {{ state {CHECK_CONTEXTS} }} }} }} }}
    }}
  }}
}}"#
    )
}

/// `toComment`.
fn to_comment(n: &Value) -> Map<String, Value> {
    let mut m = Map::new();
    for k in ["id", "databaseId", "author"] {
        put(&mut m, k, n.get(k));
    }
    m.insert("body".into(), or(n.get("body"), &json!("")).clone());
    put(&mut m, "createdAt", n.get("createdAt"));
    put(&mut m, "updatedAt", n.get("updatedAt"));
    m.insert(
        "viewerCanUpdate".into(),
        json!(truthy(&n["viewerCanUpdate"])),
    );
    put(&mut m, "url", n.get("url"));
    m
}

/// `timelineEvent`.
fn timeline_event(n: &Value) -> Option<Value> {
    let actor = nn(at(n, &["actor", "login"]));
    let event = |text: String| {
        let mut m = Map::new();
        m.insert("type".into(), json!("event"));
        put(&mut m, "at", n.get("createdAt"));
        m.insert("actor".into(), actor.clone());
        m.insert("text".into(), json!(text));
        Some(Value::Object(m))
    };
    let who = |k: &str| {
        let v = at(n, &[k, "login"])
            .filter(|x| !x.is_null())
            .or(at(n, &[k, "name"]));
        v.filter(|x| !x.is_null())
            .map(js_string)
            .unwrap_or_else(|| "someone".into())
    };
    match n["__typename"].as_str()? {
        "IssueComment" => {
            let mut m = Map::new();
            m.insert("type".into(), json!("comment"));
            put(&mut m, "at", n.get("createdAt"));
            m.insert("comment".into(), Value::Object(to_comment(n)));
            Some(Value::Object(m))
        }
        "PullRequestReview" => {
            let mut m = Map::new();
            m.insert("type".into(), json!("review"));
            let at_v = n
                .get("submittedAt")
                .filter(|x| !x.is_null())
                .or(n.get("createdAt"));
            put(&mut m, "at", at_v);
            for k in ["id", "author", "state"] {
                put(&mut m, k, n.get(k));
            }
            m.insert("body".into(), or(n.get("body"), &json!("")).clone());
            put(&mut m, "url", n.get("url"));
            Some(Value::Object(m))
        }
        "PullRequestCommit" => {
            let c = &n["commit"];
            let author = at(c, &["author", "user", "login"])
                .filter(|x| !x.is_null())
                .or(at(c, &["author", "name"]))
                .filter(|x| !x.is_null())
                .cloned()
                .unwrap_or(json!(""));
            let mut m = Map::new();
            m.insert("type".into(), json!("commit"));
            put(&mut m, "at", c.get("committedDate"));
            put(&mut m, "oid", c.get("oid"));
            put(&mut m, "message", c.get("messageHeadline"));
            m.insert("author".into(), author);
            Some(Value::Object(m))
        }
        "LabeledEvent" => event(format!(
            "added the label “{}”",
            tpl(at(n, &["label", "name"]))
        )),
        "UnlabeledEvent" => event(format!(
            "removed the label “{}”",
            tpl(at(n, &["label", "name"]))
        )),
        "AssignedEvent" => event(format!(
            "assigned {}",
            nn_str(at(n, &["assignee", "login"]), "someone")
        )),
        "UnassignedEvent" => event(format!(
            "unassigned {}",
            nn_str(at(n, &["assignee", "login"]), "someone")
        )),
        "ReviewRequestedEvent" => event(format!(
            "requested a review from {}",
            who("requestedReviewer")
        )),
        "ReviewRequestRemovedEvent" => event(format!(
            "removed the review request for {}",
            who("requestedReviewer")
        )),
        "MergedEvent" => {
            let oid = nn_str(at(n, &["commit", "oid"]), "");
            event(format!(
                "merged commit {} into {}",
                crate::js::slice_utf16(&oid, 7),
                tpl(n.get("mergeRefName"))
            ))
        }
        "ClosedEvent" => event("closed this pull request".into()),
        "ReopenedEvent" => event("reopened this pull request".into()),
        "RenamedTitleEvent" => event(format!(
            "changed the title “{}” → “{}”",
            tpl(n.get("previousTitle")),
            tpl(n.get("currentTitle"))
        )),
        "HeadRefForcePushedEvent" => event("force-pushed the branch".into()),
        "MilestonedEvent" => event(format!(
            "added this to the {} milestone",
            tpl(n.get("milestoneTitle"))
        )),
        "DemilestonedEvent" => event(format!(
            "removed this from the {} milestone",
            tpl(n.get("milestoneTitle"))
        )),
        "ReadyForReviewEvent" => event("marked this pull request as ready for review".into()),
        "ConvertToDraftEvent" => event("converted this pull request to a draft".into()),
        "BaseRefChangedEvent" => event(format!(
            "changed the base branch from {} to {}",
            tpl(n.get("previousRefName")),
            tpl(n.get("currentRefName"))
        )),
        _ => None,
    }
}

/// `String(x ?? fallback)`.
fn nn_str(v: Option<&Value>, fallback: &str) -> String {
    match v {
        Some(x) if !x.is_null() => js_string(x),
        _ => fallback.to_string(),
    }
}

pub async fn pr_details(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let number = try_out!(as_num(c.p.get("number"), "number"));
    let d = try_out!(
        c.client
            .graphql(
                &details_query(),
                json!({ "owner": c.owner, "name": c.name, "number": number }),
                Some("load the pull request")
            )
            .await
    );
    let Some(p) = at(&d, &["repository", "pullRequest"]).filter(|p| truthy(p)) else {
        return Outcome::Err(err(
            "not-found",
            "Pull Request Not Found",
            format!(
                "#{number} does not exist in {}/{}, or you cannot see it.",
                c.owner, c.name
            ),
            vec![],
        ));
    };
    let Value::Object(mut out) = to_list_item(p) else {
        unreachable!()
    };
    let first = at(p, &["checks", "nodes"]).and_then(|n| n.get(0));
    let checks: Vec<Value> =
        nodes(first.and_then(|f| at(f, &["commit", "statusCheckRollup", "contexts", "nodes"])))
            .iter()
            .map(map_check)
            .collect();
    let threads: Vec<Value> = nodes(at(p, &["reviewThreads", "nodes"]))
        .iter()
        .map(|t| {
            let mut m = Map::new();
            for k in [
                "id",
                "isResolved",
                "isOutdated",
                "viewerCanResolve",
                "viewerCanUnresolve",
                "path",
            ] {
                put(&mut m, k, t.get(k));
            }
            m.insert("line".into(), nn(t.get("line")));
            put(&mut m, "diffSide", t.get("diffSide"));
            let comments: Vec<Value> = nodes(at(t, &["comments", "nodes"]))
                .iter()
                .map(|cm| {
                    let mut x = to_comment(cm);
                    put(&mut x, "path", cm.get("path"));
                    x.insert("line".into(), nn(cm.get("line")));
                    x.insert("originalLine".into(), nn(cm.get("originalLine")));
                    x.insert(
                        "diffHunk".into(),
                        or(cm.get("diffHunk"), &json!("")).clone(),
                    );
                    x.insert("replyToId".into(), nn(at(cm, &["replyTo", "databaseId"])));
                    Value::Object(x)
                })
                .collect();
            m.insert("comments".into(), json!(comments));
            Value::Object(m)
        })
        .collect();
    let labels = match at(p, &["allLabels", "nodes"]).filter(|x| !x.is_null()) {
        Some(l) => Some(l.clone()),
        None => out.get("labels").cloned(),
    };
    match labels {
        Some(l) => {
            out.insert("labels".into(), l);
        }
        None => {
            out.remove("labels");
        }
    }
    out.insert("milestone".into(), nn(at(p, &["milestone", "title"])));
    out.insert("body".into(), or(p.get("body"), &json!("")).clone());
    for k in ["url", "headRefOid"] {
        put(&mut out, k, p.get(k));
    }
    out.insert(
        "headRepository".into(),
        nn(at(p, &["headRepository", "nameWithOwner"])),
    );
    put(&mut out, "merged", p.get("merged"));
    put(&mut out, "mergedAt", p.get("mergedAt"));
    out.insert("mergedBy".into(), nn(at(p, &["mergedBy", "login"])));
    out.insert("mergeCommitOid".into(), nn(at(p, &["mergeCommit", "oid"])));
    for k in [
        "closedAt",
        "additions",
        "deletions",
        "viewerCanUpdate",
        "viewerDidAuthor",
    ] {
        put(&mut out, k, p.get(k));
    }
    out.insert(
        "linkedIssues".into(),
        json!(nodes(at(p, &["closingIssuesReferences", "nodes"]))),
    );
    out.insert(
        "timeline".into(),
        json!(nodes(at(p, &["timelineItems", "nodes"]))
            .iter()
            .filter_map(timeline_event)
            .collect::<Vec<_>>()),
    );
    out.insert("reviewThreads".into(), json!(threads));
    let latest: Vec<Value> = nodes(at(p, &["latestReviews", "nodes"]))
        .iter()
        .filter(|n| truthy(&n["author"]))
        .map(|n| {
            let mut m = Map::new();
            put(&mut m, "author", n["author"].get("login"));
            put(&mut m, "state", n.get("state"));
            m.insert("submittedAt".into(), nn(n.get("submittedAt")));
            Value::Object(m)
        })
        .collect();
    out.insert("latestReviews".into(), json!(latest));
    let requested: Vec<Value> = nodes(at(p, &["reviewRequests", "nodes"]))
        .iter()
        .filter_map(|n| {
            let v = at(n, &["requestedReviewer", "login"])
                .filter(|x| !x.is_null())
                .or(at(n, &["requestedReviewer", "name"]));
            v.filter(|x| truthy(x)).cloned()
        })
        .collect();
    out.insert("requestedReviewers".into(), json!(requested));
    let count = |f: &dyn Fn(&str) -> bool| {
        checks
            .iter()
            .filter(|x| f(x["status"].as_str().unwrap_or("")))
            .count()
    };
    out.insert(
        "checksSummary".into(),
        json!({
            "total": checks.len(),
            "passed": count(&|s| matches!(s, "passed" | "skipped" | "neutral")),
            "failed": count(&|s| matches!(s, "failed" | "cancelled")),
            "pending": count(&|s| matches!(s, "pending" | "running")),
        }),
    );
    out.insert(
        "permissions".into(),
        permissions_from(d["repository"]["viewerPermission"].as_str()),
    );
    Outcome::Ok(Value::Object(out))
}

// ------------------------------------------------------------------ gh:refChecks

pub async fn ref_checks(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    static REF: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"^[^-\s~^:?*\[\\][^\s~^:?*\[\\]*$").unwrap());
    let r = try_out!(as_string(
        c.p.get("ref"),
        "commit or branch",
        StrOpts {
            max: 255,
            pattern: Some(&REF),
            ..Default::default()
        }
    ));
    let pr = if js_truthy(c.p.get("prNumber")) {
        Some(try_out!(as_num(c.p.get("prNumber"), "number")))
    } else {
        None
    };
    // "Required" only has a meaning relative to a pull request; without one, the field is left out.
    let contexts = match pr {
        Some(_) => CHECK_CONTEXTS.to_string(),
        None => CHECK_CONTEXTS.replace(" isRequired(pullRequestNumber: $number)", ""),
    };
    let q = format!(
        "query($owner: String!, $name: String!, $expr: String!{}) {{ repository(owner: $owner, name: $name) {{ object(expression: $expr) {{
      ... on Commit {{ oid messageHeadline committedDate statusCheckRollup {{ state {contexts} }} }} }} }} }}",
        if pr.is_some() { ", $number: Int!" } else { "" }
    );
    let mut vars = json!({ "owner": c.owner, "name": c.name, "expr": r });
    if let Some(n) = pr {
        vars["number"] = json!(n);
    }
    let d = try_out!(c.client.graphql(&q, vars, Some("load checks")).await);
    let o = at(&d, &["repository", "object"])
        .cloned()
        .unwrap_or(Value::Null);
    if !truthy(&o["oid"]) {
        return Outcome::Err(err(
            "not-found",
            "Commit Not Found",
            format!("{r} was not found on GitHub. Push it first."),
            vec![],
        ));
    }
    let checks: Vec<Value> = nodes(at(&o, &["statusCheckRollup", "contexts", "nodes"]))
        .iter()
        .map(map_check)
        .collect();
    Outcome::Ok(json!({
        "ref": r, "oid": o["oid"], "headline": or(o.get("messageHeadline"), &json!("")),
        "date": nn(o.get("committedDate")), "state": nn(at(&o, &["statusCheckRollup", "state"])), "checks": checks,
    }))
}

// ------------------------------------------------------------------ gh:prCompare

/// `diagnoseCompare`: which of the situations behind the compare endpoint's bare 404 it is.
pub(super) async fn diagnose(
    c: &GitHubClient,
    owner: &str,
    name: &str,
    base: &str,
    head: &str,
) -> Result<Value, Friendly> {
    let ok = |path: String, action: &'static str| async move {
        match c
            .get(
                &path,
                RequestOptions {
                    action: Some(action),
                    ..Default::default()
                },
            )
            .await
        {
            Ok(_) => Ok(true),
            Err(e) if e.code == "not-found" => Ok(false),
            Err(e) => Err(e),
        }
    };
    let rp = repo_path(owner, name);
    if !ok(rp.clone(), "open the repository").await? {
        return Ok(json!({
            "code": "no-access", "title": "Repository Not Visible to This Account",
            "message": format!("{owner}/{name} cannot be seen with the signed-in account. Switch to the account that has access in the header, or ask for access to the repository."),
        }));
    }
    let enc = super::github::encode_uri_component;
    let (base_ok, head_ok) = tokio::join!(
        ok(
            format!("{rp}/branches/{}", enc(base)),
            "check the base branch"
        ),
        ok(
            format!("{rp}/branches/{}", enc(head)),
            "check the compare branch"
        )
    );
    let (base_ok, head_ok) = (base_ok?, head_ok?);
    if !head_ok {
        return Ok(
            json!({ "code": "head-missing", "title": format!("{head} Is Not on GitHub"), "message": format!("The branch {head} does not exist on GitHub yet. Publish (push) it first, then compare again.") }),
        );
    }
    if !base_ok {
        return Ok(
            json!({ "code": "base-missing", "title": format!("{base} Is Not on GitHub"), "message": format!("The base branch {base} does not exist on GitHub. Choose another base branch.") }),
        );
    }
    Ok(json!({
        "code": "unrelated", "title": "No Common History",
        "message": format!("{head} and {base} both exist on GitHub but share no commit history, so GitHub cannot compare them or open a pull request between them. Prepare a merge branch (based on {base}, with {head} merged in) and open the pull request from that branch."),
    }))
}

/// `compareBranches`.
async fn compare_branches(
    c: &GitHubClient,
    owner: &str,
    name: &str,
    base: &str,
    head: &str,
) -> Result<Value, Friendly> {
    let enc = super::github::encode_uri_component;
    let rp = repo_path(owner, name);
    let res = match c
        .get(
            &format!("{rp}/compare/{}...{}", enc(base), enc(head)),
            RequestOptions {
                action: Some("compare the branches"),
                ..Default::default()
            },
        )
        .await
    {
        Ok(v) => v,
        Err(e) if e.code == "not-found" => {
            let problem = diagnose(c, owner, name, base, head).await?;
            return Ok(
                json!({ "status": "problem", "aheadBy": 0, "behindBy": 0, "totalCommits": 0, "files": 0, "commits": [], "existingPr": null, "problem": problem }),
            );
        }
        Err(e) => return Err(e),
    };
    let existing = c
        .get(
            &format!("{rp}/pulls"),
            RequestOptions {
                query: vec![
                    ("head", format!("{owner}:{head}")),
                    ("base", base.to_string()),
                    ("state", "open".into()),
                ],
                action: Some("look for existing pull requests"),
                ..Default::default()
            },
        )
        .await
        .unwrap_or(json!([]));
    let commits = nodes(res.get("commits"));
    let from = commits.len().saturating_sub(20);
    let list: Vec<Value> = commits[from..]
        .iter()
        .map(|x| {
            let message = x["commit"]["message"].as_str().unwrap_or("");
            json!({
                "sha": x["sha"], "message": message.split('\n').next().unwrap_or(""),
                "author": x["commit"]["author"]["name"], "date": x["commit"]["author"]["date"],
            })
        })
        .collect();
    let first = existing.get(0).filter(|e| truthy(e));
    let mut out = Map::new();
    put(&mut out, "status", res.get("status"));
    put(&mut out, "aheadBy", res.get("ahead_by"));
    put(&mut out, "behindBy", res.get("behind_by"));
    put(&mut out, "totalCommits", res.get("total_commits"));
    out.insert(
        "files".into(),
        json!(res["files"].as_array().map_or(0, Vec::len)),
    );
    out.insert("commits".into(), json!(list));
    out.insert(
        "existingPr".into(),
        match first {
            Some(e) => {
                let mut m = Map::new();
                put(&mut m, "number", e.get("number"));
                put(&mut m, "title", e.get("title"));
                put(&mut m, "url", e.get("html_url"));
                Value::Object(m)
            }
            None => Value::Null,
        },
    );
    out.insert("problem".into(), Value::Null);
    Ok(Value::Object(out))
}

pub async fn pr_compare(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let base = try_out!(as_branch_name(c.p.get("base"), "base branch"));
    let head = try_out!(as_branch_name(c.p.get("head"), "compare branch"));
    let g = try_out!(git(&env.user_data, c.p.get("repoId")));
    let head_exists = g
        .try_rev_parse(&format!("refs/heads/{head}"))
        .await
        .is_some_and(|s| !s.is_empty());
    let base_exists = g
        .try_rev_parse(&format!("refs/heads/{base}"))
        .await
        .is_some_and(|s| !s.is_empty());
    let mut v = try_out!(compare_branches(&c.client, &c.owner, &c.name, &base, &head).await);
    v["local"] = json!({ "headExists": head_exists, "baseExists": base_exists });
    Outcome::Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q() -> ListQuery {
        ListQuery {
            state: "closed".into(),
            sort: "oldest".into(),
            author: Some("o c".into()),
            label: Some("bug\"".into()),
            milestone: None,
            assignee: Some("__none__".into()),
            review: "reviewed-by-me".into(),
            text: Some(" fix \\ \"it\" ".into()),
            after: None,
            raw: None,
            source: None,
        }
    }

    #[test]
    fn builds_searches() {
        assert_eq!(
            build_search("a", "b", &q()),
            r#"repo:a/b is:pr is:closed is:unmerged author:"o c" label:bug no:assignee reviewed-by:@me sort:created-asc fix    it"#
        );
        let mut raw = q();
        raw.raw = Some("repo:x/y is:issue fix\\it".into());
        assert_eq!(effective_search("a", "b", &raw), "repo:a/b is:pr fix it");
    }

    #[test]
    fn matches_simple_qualifiers() {
        let p = json!({ "title": "Fix login", "number": 12, "author": { "login": "Octo" }, "labels": [{ "name": "Bug" }], "assignees": [],
            "baseRefName": "main", "headRefName": "f", "milestone": null, "isDraft": false, "reviewDecision": "APPROVED", "checks": "SUCCESS" });
        assert!(matches_query(&p, "login #12 author:octo label:bug no:assignee review:approved status:success draft:false is:open"));
        assert!(!matches_query(&p, "-author:octo"));
        assert!(!matches_query(&p, "no:label"));
        assert!(matches_query(&p, "review:whatever comments:>5"));
    }
}
