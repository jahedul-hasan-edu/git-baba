//! Notification drafts (src/main/notifications/activity.ts, snapshot.ts): what changed in a GitHub
//! repository between two checks, finished workflow runs, and worktree changes.

use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashSet};

/// A notification before it gets its id, account and read state (`ActivityDraft`).
pub type Draft = Map<String, Value>;

/// Builds a draft from (field, value) pairs, leaving out `undefined` (None) fields.
fn draft(pairs: &[(&str, Option<Value>)]) -> Draft {
    let mut m = Map::new();
    for (k, v) in pairs {
        if let Some(v) = v {
            m.insert((*k).to_string(), v.clone());
        }
    }
    m
}

fn s(v: &str) -> Option<Value> {
    Some(json!(v))
}

/// JavaScript string comparison (`a > b` on strings): UTF-16 code units.
fn js_gt(a: &str, b: &str) -> bool {
    a.encode_utf16().cmp(b.encode_utf16()) == std::cmp::Ordering::Greater
}

/// `excerpt` / `short`: the first non-blank line, trimmed, at most `n` UTF-16 units (with "…").
pub fn excerpt(v: &Value, n: usize) -> Option<Value> {
    let text = v.as_str()?;
    let text = text.replace('\r', "");
    let line = text
        .split('\n')
        .find(|l| !crate::js::trim(l).is_empty())
        .unwrap_or("");
    let t = crate::js::trim(line);
    if t.is_empty() {
        return None;
    }
    let units: Vec<u16> = t.encode_utf16().collect();
    if units.len() > n {
        Some(json!(format!(
            "{}…",
            String::from_utf16_lossy(&units[..n - 1])
        )))
    } else {
        Some(json!(t))
    }
}

fn plural(n: i64, w: &str) -> String {
    format!("{n} {w}{}", if n == 1 { "" } else { "s" })
}

/// `login(a)`: `a?.user?.login ?? a?.login ?? a?.name ?? undefined`.
fn login(a: &Value) -> Option<Value> {
    [&a["user"]["login"], &a["login"], &a["name"]]
        .into_iter()
        .find(|v| !v.is_null())
        .cloned()
}

fn nonnull(v: &Value) -> Option<Value> {
    (!v.is_null()).then(|| v.clone())
}

fn branch_of(r: &str) -> String {
    r.strip_prefix("refs/heads/")
        .or_else(|| r.strip_prefix("refs/tags/"))
        .unwrap_or(r)
        .to_string()
}

// ------------------------------------------------------------------ workflow runs

/// `runsToActivity`: runs that finished since the last check; the next seen-state.
pub fn runs_to_activity(
    runs: &[Value],
    seen: &Map<String, Value>,
    since: &str,
) -> (Vec<Draft>, Map<String, Value>) {
    let mut next = Map::new();
    let mut drafts = vec![];
    for r in runs {
        let id = crate::ported::github::js_string(&r["id"]);
        let status = if r["status"].is_null() {
            String::new()
        } else {
            crate::ported::github::js_string(&r["status"])
        };
        let conclusion = nonnull(&r["conclusion"]).unwrap_or(Value::Null);
        next.insert(
            id.clone(),
            json!({ "status": status, "conclusion": conclusion }),
        );
        if status != "completed" {
            continue;
        }
        let finished = [&r["updated_at"], &r["run_started_at"], &r["created_at"]]
            .into_iter()
            .find(|v| !v.is_null())
            .cloned();
        let fresh = match seen.get(&id) {
            Some(before) => before["status"] != json!("completed"),
            None => finished
                .as_ref()
                .and_then(Value::as_str)
                .is_some_and(|f| !f.is_empty() && js_gt(f, since)),
        };
        if !fresh {
            continue;
        }
        let c = if conclusion.is_null() {
            "completed".to_string()
        } else {
            crate::ported::github::js_string(&conclusion)
        };
        let tone = match c.as_str() {
            "success" => "success",
            "failure" | "timed_out" | "startup_failure" => "failure",
            "cancelled" => "neutral",
            _ => "warning",
        };
        let verb = match c.as_str() {
            "success" => "succeeded".to_string(),
            "failure" => "failed".to_string(),
            "cancelled" => "was cancelled".to_string(),
            other => other.replace('_', " "),
        };
        let name = nonnull(&r["name"]);
        let title = nonnull(&r["display_title"]);
        let subject = name
            .clone()
            .or_else(|| title.clone())
            .unwrap_or(json!("Workflow"));
        let mut parts: Vec<String> = vec![];
        if let Some(t) = title
            .as_ref()
            .filter(|t| crate::ported::github::truthy(t) && Some(*t) != name.as_ref())
        {
            if let Some(Value::String(x)) = excerpt(t, 90) {
                parts.push(x);
            }
        }
        if crate::ported::github::truthy(&r["event"]) {
            parts.push(format!(
                "on {}",
                crate::ported::github::js_string(&r["event"])
            ));
        }
        let detail = (!parts.is_empty()).then(|| json!(parts.join(" · ")));
        let actor =
            nonnull(&r["triggering_actor"]["login"]).or_else(|| nonnull(&r["actor"]["login"]));
        drafts.push(draft(&[
            ("key", Some(json!(format!("run:{id}:{c}")))),
            ("kind", s("workflow")),
            ("tone", s(tone)),
            ("action", Some(json!(format!("workflow {verb}")))),
            ("subject", Some(subject)),
            ("detail", detail),
            ("ref", nonnull(&r["head_branch"])),
            ("actor", actor),
            (
                "at",
                Some(finished.unwrap_or_else(|| json!(crate::js::iso_now()))),
            ),
        ]));
    }
    (drafts, next)
}

// ------------------------------------------------------------------ worktrees

/// `parseWorktrees`: `git worktree list --porcelain` → path → branch.
pub fn parse_worktrees(out: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let mut cur: Option<String> = None;
    for line in out.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if let Some(p) = line.strip_prefix("worktree ") {
            let p = crate::js::trim(p).to_string();
            map.insert(p.clone(), "(detached)".to_string());
            cur = Some(p);
        } else if let (Some(c), Some(b)) = (&cur, line.strip_prefix("branch ")) {
            map.insert(c.clone(), branch_of(crate::js::trim(b)));
        }
    }
    map
}

/// `worktreeChanges`: worktrees added, removed or switched since the last check.
pub fn worktree_changes(
    before: &Map<String, Value>,
    after: &BTreeMap<String, String>,
    at: &str,
) -> Vec<Draft> {
    let name = |p: &str| {
        p.trim_end_matches(['\\', '/'])
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(p)
            .to_string()
    };
    let mut out = vec![];
    for (p, b) in after {
        match before.get(p) {
            None => out.push(draft(&[
                ("key", Some(json!(format!("wt:add:{p}:{at}")))),
                ("kind", s("worktree")),
                ("tone", s("success")),
                ("action", s("added worktree")),
                ("subject", Some(json!(name(p)))),
                ("ref", Some(json!(b))),
                ("detail", Some(json!(p))),
                ("at", s(at)),
            ])),
            Some(old) if old.as_str() != Some(b.as_str()) => out.push(draft(&[
                ("key", Some(json!(format!("wt:sw:{p}:{at}")))),
                ("kind", s("worktree")),
                ("tone", s("info")),
                ("action", Some(json!(format!("switched worktree to {b}")))),
                ("subject", Some(json!(name(p)))),
                ("ref", Some(json!(b))),
                ("detail", Some(json!(p))),
                ("at", s(at)),
            ])),
            _ => {}
        }
    }
    for p in before.keys() {
        if !after.contains_key(p) {
            out.push(draft(&[
                ("key", Some(json!(format!("wt:rm:{p}:{at}")))),
                ("kind", s("worktree")),
                ("tone", s("warning")),
                ("action", s("removed worktree")),
                ("subject", Some(json!(name(p)))),
                ("detail", Some(json!(p))),
                ("at", s(at)),
            ]));
        }
    }
    out
}

// ------------------------------------------------------------------ repository snapshots

pub const SNAPSHOT_QUERY: &str = "query($o: String!, $n: String!) {
  repository(owner: $o, name: $n) {
    branches: refs(refPrefix: \"refs/heads/\", first: 60, orderBy: { field: TAG_COMMIT_DATE, direction: DESC }) {
      totalCount
      nodes { name target { ... on Commit { oid committedDate messageHeadline history(first: 0) { totalCount } author { name user { login } } } } }
    }
    tags: refs(refPrefix: \"refs/tags/\", first: 30, orderBy: { field: TAG_COMMIT_DATE, direction: DESC }) { nodes { name } }
    releases(first: 5, orderBy: { field: CREATED_AT, direction: DESC }) { nodes { tagName name isDraft publishedAt author { login } } }
    pullRequests(first: 20, orderBy: { field: UPDATED_AT, direction: DESC }) {
      nodes {
        number title state createdAt closedAt mergedAt headRefName baseRefName
        author { login } mergedBy { login }
        reviews(last: 5) { nodes { id state body submittedAt author { login } } }
        comments(last: 5) { nodes { id body createdAt author { login } } }
        reviewThreads(last: 5) { nodes { comments(last: 3) { nodes { id body createdAt path author { login } } } } }
      }
    }
    issues(first: 15, orderBy: { field: UPDATED_AT, direction: DESC }) {
      nodes { number title state createdAt closedAt author { login } comments(last: 5) { nodes { id body createdAt author { login } } } }
    }
  }
}";

struct Discussion {
    id: String,
    review: bool,
    at: Value,
    author: Option<Value>,
    body: Value,
    state: Value,
    number: Value,
    title: Value,
    /// "pull request" | "issue" | "change".
    place: &'static str,
}

/// `parseSnapshot`: the snapshot to keep, and what the diff needs.
pub struct Parsed {
    pub snap: Value,
    heads: Map<String, Value>,
    prs: Vec<Value>,
    issues: Vec<Value>,
    releases: Vec<Value>,
    discussions: Vec<Discussion>,
}

fn nodes(v: &Value) -> Vec<Value> {
    v["nodes"].as_array().cloned().unwrap_or_default()
}

/// A JS object key for a number (`prs[pr.number]`).
fn key_of(v: &Value) -> String {
    crate::ported::github::js_string(v)
}

pub fn parse_snapshot(data: &Value, prev_seen: &[Value]) -> Parsed {
    let r = &data["repository"];
    let mut branches = Map::new();
    let mut heads = Map::new();
    for b in nodes(&r["branches"]) {
        let t = &b["target"];
        if !crate::ported::github::truthy(&b["name"]) || !crate::ported::github::truthy(&t["oid"]) {
            continue;
        }
        let name = key_of(&b["name"]);
        let count = nonnull(&t["history"]["totalCount"]).unwrap_or(json!(0));
        branches.insert(name.clone(), json!({ "oid": t["oid"], "count": count }));
        let mut h = Map::new();
        if let Some(a) = login(&t["author"]) {
            h.insert("author".into(), a);
        }
        if let Some(m) = t.get("messageHeadline") {
            h.insert("message".into(), m.clone());
        }
        if let Some(m) = t.get("committedDate") {
            h.insert("at".into(), m.clone());
        }
        heads.insert(name, Value::Object(h));
    }
    let mut discussions = vec![];
    let prs_nodes = nodes(&r["pullRequests"]);
    for pr in &prs_nodes {
        for v in nodes(&pr["reviews"]) {
            if crate::ported::github::truthy(&v["id"]) && v["state"] != json!("PENDING") {
                discussions.push(Discussion {
                    id: key_of(&v["id"]),
                    review: true,
                    at: v["submittedAt"].clone(),
                    author: login(&v["author"]),
                    body: v["body"].clone(),
                    state: v["state"].clone(),
                    number: pr["number"].clone(),
                    title: pr["title"].clone(),
                    place: "pull request",
                });
            }
        }
        for c in nodes(&pr["comments"]) {
            if crate::ported::github::truthy(&c["id"]) {
                discussions.push(Discussion {
                    id: key_of(&c["id"]),
                    review: false,
                    at: c["createdAt"].clone(),
                    author: login(&c["author"]),
                    body: c["body"].clone(),
                    state: Value::Null,
                    number: pr["number"].clone(),
                    title: pr["title"].clone(),
                    place: "pull request",
                });
            }
        }
        for th in nodes(&pr["reviewThreads"]) {
            for c in nodes(&th["comments"]) {
                if crate::ported::github::truthy(&c["id"]) {
                    discussions.push(Discussion {
                        id: key_of(&c["id"]),
                        review: false,
                        at: c["createdAt"].clone(),
                        author: login(&c["author"]),
                        body: c["body"].clone(),
                        state: Value::Null,
                        number: pr["number"].clone(),
                        title: pr["title"].clone(),
                        place: "change",
                    });
                }
            }
        }
    }
    let issue_nodes = nodes(&r["issues"]);
    for is in &issue_nodes {
        for c in nodes(&is["comments"]) {
            if crate::ported::github::truthy(&c["id"]) {
                discussions.push(Discussion {
                    id: key_of(&c["id"]),
                    review: false,
                    at: c["createdAt"].clone(),
                    author: login(&c["author"]),
                    body: c["body"].clone(),
                    state: Value::Null,
                    number: is["number"].clone(),
                    title: is["title"].clone(),
                    place: "issue",
                });
            }
        }
    }
    let mut prs = Map::new();
    for pr in &prs_nodes {
        if crate::ported::github::truthy(&pr["number"]) {
            prs.insert(key_of(&pr["number"]), pr["state"].clone());
        }
    }
    let mut issues = Map::new();
    for is in &issue_nodes {
        if crate::ported::github::truthy(&is["number"]) {
            issues.insert(key_of(&is["number"]), is["state"].clone());
        }
    }
    let release_nodes = nodes(&r["releases"]);
    let releases: Vec<Value> = release_nodes
        .iter()
        .filter(|x| {
            crate::ported::github::truthy(x) && !crate::ported::github::truthy(&x["isDraft"])
        })
        .map(|x| x["tagName"].clone())
        .collect();
    let total = r["branches"]["totalCount"].as_f64().unwrap_or(0.0);
    let mut seen: Vec<Value> = vec![];
    let mut set = HashSet::new();
    for id in discussions
        .iter()
        .map(|d| json!(d.id))
        .chain(prev_seen.iter().cloned())
    {
        if set.insert(id.to_string()) {
            seen.push(id);
        }
    }
    seen.truncate(600);
    let tags: Vec<Value> = nodes(&r["tags"])
        .iter()
        .map(|t| t["name"].clone())
        .collect();
    Parsed {
        snap: json!({
            "branches": branches,
            "truncated": total > branches.len() as f64,
            "tags": tags,
            "releases": releases,
            "prs": prs,
            "issues": issues,
            "seen": seen,
        }),
        heads,
        prs: prs_nodes,
        issues: issue_nodes,
        releases: release_nodes,
        discussions,
    }
}

fn str_of(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// `x > since` for a value that may be missing (undefined > string is false).
fn after(v: &Value, since: &str) -> bool {
    v.as_str().is_some_and(|x| js_gt(x, since))
}

/// `diffSnapshot`: what changed between two snapshots.
pub fn diff_snapshot(prev: &Value, p: &Parsed, since: &str, now: &str) -> Vec<Draft> {
    let mut out = vec![];
    let next = &p.snap;
    let empty = Map::new();
    let prev_branches = prev["branches"].as_object().unwrap_or(&empty);
    for (name, b) in next["branches"].as_object().unwrap_or(&empty) {
        let h = p.heads.get(name).cloned().unwrap_or(json!({}));
        let at = if after(&h["at"], since) {
            h["at"].clone()
        } else {
            json!(now)
        };
        match prev_branches.get(name) {
            None => out.push(draft(&[
                (
                    "key",
                    Some(json!(format!("bc:{name}:{}", str_of(&b["oid"])))),
                ),
                ("kind", s("branch-create")),
                ("tone", s("success")),
                ("action", s("created branch")),
                ("subject", Some(json!(name))),
                ("ref", Some(json!(name))),
                ("actor", h.get("author").cloned()),
                ("detail", excerpt(&h["message"], 140)),
                ("at", Some(at)),
            ])),
            Some(old) if old["oid"] != b["oid"] => {
                let n = b["count"].as_i64().unwrap_or(0) - old["count"].as_i64().unwrap_or(0);
                out.push(draft(&[
                    (
                        "key",
                        Some(json!(format!("push:{name}:{}", str_of(&b["oid"])))),
                    ),
                    ("kind", s("push")),
                    ("tone", s(if n < 0 { "warning" } else { "info" })),
                    (
                        "action",
                        Some(json!(if n > 0 {
                            format!("pushed {} to", plural(n, "commit"))
                        } else if n < 0 {
                            "force-pushed".into()
                        } else {
                            "updated".into()
                        })),
                    ),
                    ("subject", Some(json!(name))),
                    ("ref", Some(json!(name))),
                    ("actor", h.get("author").cloned()),
                    ("detail", excerpt(&h["message"], 140)),
                    ("at", Some(at)),
                ]));
            }
            _ => {}
        }
    }
    if next["truncated"] != json!(true) {
        let next_branches = next["branches"].as_object().unwrap_or(&empty);
        for (name, b) in prev_branches {
            if !next_branches.contains_key(name) {
                out.push(draft(&[
                    (
                        "key",
                        Some(json!(format!("bd:{name}:{}", str_of(&b["oid"])))),
                    ),
                    ("kind", s("branch-delete")),
                    ("tone", s("warning")),
                    ("action", s("deleted branch")),
                    ("subject", Some(json!(name))),
                    ("ref", Some(json!(name))),
                    ("at", s(now)),
                ]));
            }
        }
    }
    let arr = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let (prev_tags, next_rel, prev_rel) = (
        arr(&prev["tags"]),
        arr(&next["releases"]),
        arr(&prev["releases"]),
    );
    for t in arr(&next["tags"]) {
        if !prev_tags.contains(&t) && !next_rel.contains(&t) {
            let name = crate::ported::github::js_string(&t);
            out.push(draft(&[
                ("key", Some(json!(format!("tag:{name}")))),
                ("kind", s("tag")),
                ("tone", s("success")),
                ("action", s("created tag")),
                ("subject", Some(t.clone())),
                ("ref", Some(t.clone())),
                ("at", s(now)),
            ]));
        }
    }
    for rel in &p.releases {
        if !crate::ported::github::truthy(rel)
            || crate::ported::github::truthy(&rel["isDraft"])
            || prev_rel.contains(&rel["tagName"])
        {
            continue;
        }
        let subject = if crate::ported::github::truthy(&rel["name"]) {
            rel["name"].clone()
        } else {
            rel["tagName"].clone()
        };
        out.push(draft(&[
            (
                "key",
                Some(json!(format!(
                    "rel:{}",
                    crate::ported::github::js_string(&rel["tagName"])
                ))),
            ),
            ("kind", s("release")),
            ("tone", s("success")),
            ("action", s("published release")),
            ("subject", Some(subject)),
            ("ref", rel.get("tagName").cloned()),
            ("actor", login(&rel["author"])),
            (
                "at",
                Some(nonnull(&rel["publishedAt"]).unwrap_or(json!(now))),
            ),
        ]));
    }
    let prev_prs = prev["prs"].as_object().unwrap_or(&empty);
    for pr in &p.prs {
        let before = prev_prs.get(&key_of(&pr["number"]));
        let state = str_of(&pr["state"]);
        if before.map(|b| b == &pr["state"]).unwrap_or(false) {
            continue;
        }
        if before.is_none() && !after(&pr["createdAt"], since) {
            continue;
        }
        let merged = state == "MERGED";
        let action = if before.is_none() {
            "opened pull request"
        } else if merged {
            "merged pull request"
        } else if state == "CLOSED" {
            "closed pull request"
        } else {
            "reopened pull request"
        };
        let tone = if merged {
            "success"
        } else if state == "CLOSED" {
            "neutral"
        } else {
            "info"
        };
        let detail = (crate::ported::github::truthy(&pr["headRefName"])
            && crate::ported::github::truthy(&pr["baseRefName"]))
        .then(|| {
            json!(format!(
                "{} → {}",
                str_of(&pr["headRefName"]),
                str_of(&pr["baseRefName"])
            ))
        });
        let actor = if merged {
            login(&pr["mergedBy"]).or_else(|| login(&pr["author"]))
        } else if before.is_none() {
            login(&pr["author"])
        } else {
            None
        };
        let at_v = if merged {
            &pr["mergedAt"]
        } else if state == "CLOSED" {
            &pr["closedAt"]
        } else {
            &pr["createdAt"]
        };
        let before_text = before.map(key_of).unwrap_or_else(|| "new".into());
        out.push(draft(&[
            (
                "key",
                Some(json!(format!(
                    "pr:{}:{state}:{before_text}",
                    key_of(&pr["number"])
                ))),
            ),
            ("kind", s("pr")),
            ("tone", s(tone)),
            ("action", s(action)),
            ("subject", pr.get("title").cloned()),
            ("number", pr.get("number").cloned()),
            ("ref", pr.get("headRefName").cloned()),
            ("detail", detail),
            ("actor", actor),
            ("at", Some(nonnull(at_v).unwrap_or(json!(now)))),
        ]));
    }
    let prev_issues = prev["issues"].as_object().unwrap_or(&empty);
    for is in &p.issues {
        let before = prev_issues.get(&key_of(&is["number"]));
        if before.map(|b| b == &is["state"]).unwrap_or(false)
            || (before.is_none() && !after(&is["createdAt"], since))
        {
            continue;
        }
        let closed = is["state"] == json!("CLOSED");
        let before_text = before.map(key_of).unwrap_or_else(|| "new".into());
        out.push(draft(&[
            (
                "key",
                Some(json!(format!(
                    "issue:{}:{}:{before_text}",
                    key_of(&is["number"]),
                    key_of(&is["state"])
                ))),
            ),
            ("kind", s("issue")),
            ("tone", s(if closed { "neutral" } else { "info" })),
            (
                "action",
                s(if before.is_none() {
                    "opened issue"
                } else if closed {
                    "closed issue"
                } else {
                    "reopened issue"
                }),
            ),
            ("subject", is.get("title").cloned()),
            ("number", is.get("number").cloned()),
            (
                "actor",
                if before.is_none() {
                    login(&is["author"])
                } else {
                    None
                },
            ),
            (
                "at",
                Some(
                    nonnull(if closed {
                        &is["closedAt"]
                    } else {
                        &is["createdAt"]
                    })
                    .unwrap_or(json!(now)),
                ),
            ),
        ]));
    }
    let seen: HashSet<String> = arr(&prev["seen"]).iter().map(key_of).collect();
    for d in &p.discussions {
        if seen.contains(&d.id) || !crate::ported::github::truthy(&d.at) || !after(&d.at, since) {
            continue;
        }
        if d.review {
            let st = if d.state.is_null() {
                String::new()
            } else {
                key_of(&d.state).to_uppercase()
            };
            let body_blank = d
                .body
                .as_str()
                .map(|b| crate::js::trim(b).is_empty())
                .unwrap_or(true);
            if st == "COMMENTED" && body_blank {
                continue;
            }
            out.push(draft(&[
                ("key", Some(json!(format!("rv:{}", d.id)))),
                ("kind", s("review")),
                (
                    "tone",
                    s(match st.as_str() {
                        "APPROVED" => "success",
                        "CHANGES_REQUESTED" => "failure",
                        _ => "info",
                    }),
                ),
                (
                    "action",
                    s(match st.as_str() {
                        "APPROVED" => "approved",
                        "CHANGES_REQUESTED" => "requested changes on",
                        "DISMISSED" => "dismissed a review on",
                        _ => "reviewed",
                    }),
                ),
                ("subject", Some(d.title.clone())),
                ("number", Some(d.number.clone())),
                ("actor", d.author.clone()),
                ("detail", excerpt(&d.body, 140)),
                ("at", Some(d.at.clone())),
            ]));
        } else {
            out.push(draft(&[
                ("key", Some(json!(format!("c:{}", d.id)))),
                ("kind", s("comment")),
                ("tone", s("info")),
                (
                    "action",
                    Some(json!(if d.place == "change" {
                        "commented on a change in".to_string()
                    } else {
                        format!("commented on {}", d.place)
                    })),
                ),
                ("subject", Some(d.title.clone())),
                ("number", Some(d.number.clone())),
                ("actor", d.author.clone()),
                ("detail", excerpt(&d.body, 140)),
                ("at", Some(d.at.clone())),
            ]));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diffs_snapshots() {
        let data = |oid: &str, count: i64, prs: Value| {
            json!({ "repository": {
            "branches": { "totalCount": 1, "nodes": [{ "name": "main", "target": { "oid": oid, "history": { "totalCount": count }, "messageHeadline": "Fix\nmore", "committedDate": "2024-05-02T00:00:00Z", "author": { "user": { "login": "amy" } } } }] },
            "tags": { "nodes": [{ "name": "v1" }] }, "releases": { "nodes": [] },
            "pullRequests": { "nodes": prs }, "issues": { "nodes": [] } } })
        };
        let first = parse_snapshot(&data("a", 3, json!([])), &[]);
        let pr = json!([{ "number": 7, "title": "T", "state": "OPEN", "createdAt": "2024-05-02T00:00:00Z", "author": { "login": "bob" }, "headRefName": "f", "baseRefName": "main",
            "comments": { "nodes": [{ "id": "C1", "body": "hi", "createdAt": "2024-05-02T01:00:00Z", "author": { "login": "cat" } }] } }]);
        let second = parse_snapshot(&data("b", 5, pr), first.snap["seen"].as_array().unwrap());
        let d = diff_snapshot(
            &first.snap,
            &second,
            "2024-05-01T00:00:00Z",
            "2024-05-03T00:00:00Z",
        );
        let actions: Vec<&str> = d.iter().map(|x| x["action"].as_str().unwrap()).collect();
        assert_eq!(
            actions,
            [
                "pushed 2 commits to",
                "opened pull request",
                "commented on pull request"
            ]
        );
        assert_eq!(d[0]["detail"], "Fix");
        assert_eq!(d[1]["detail"], "f → main");
    }

    #[test]
    fn finished_runs_and_worktrees() {
        let runs = [
            json!({ "id": 1, "status": "completed", "conclusion": "failure", "name": "CI", "display_title": "Fix it", "event": "push", "updated_at": "2024-05-02T00:00:00Z", "actor": { "login": "amy" } }),
        ];
        let (d, next) = runs_to_activity(&runs, &Map::new(), "2024-05-01");
        assert_eq!(d[0]["action"], "workflow failed");
        assert_eq!(d[0]["detail"], "Fix it · on push");
        assert_eq!(
            next["1"],
            json!({ "status": "completed", "conclusion": "failure" })
        );
        let wt =
            parse_worktrees("worktree C:/r\nbranch refs/heads/main\n\nworktree C:/r2\ndetached\n");
        assert_eq!(wt["C:/r2"], "(detached)");
        let before = json!({ "C:/r": "dev", "C:/gone": "x" });
        let ch = worktree_changes(before.as_object().unwrap(), &wt, "T");
        assert_eq!(ch.len(), 3);
    }
}
