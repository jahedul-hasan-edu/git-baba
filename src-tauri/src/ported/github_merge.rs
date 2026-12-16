//! Merging pull requests (githubHandlers.ts `gh:preMerge` / `gh:merge`, services/merge.ts): the
//! checklist of what GitHub requires, and the merge itself for exactly the reviewed head commit.

use super::common::{
    as_confirmed, as_enum, as_optional_string, as_string, record_operation, Friendly, Outcome,
    StrOpts,
};
use super::github::{as_num, err, js_string, map_check, repo_ctx, truthy};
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

fn put(m: &mut Map<String, Value>, key: &str, v: Option<&Value>) {
    if let Some(x) = v {
        m.insert(key.to_string(), x.clone());
    }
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

fn enc(s: &str) -> String {
    super::github::encode_uri_component(s)
}

/// `MergeState`: the pull request and repository as GitHub's GraphQL API reports them.
struct MergeState {
    pr: Value,
    repo: Value,
    checks: Vec<Value>,
    unresolved_threads: usize,
}

impl MergeState {
    fn s(&self, k: &str) -> Option<&str> {
        self.pr.get(k).and_then(Value::as_str)
    }
    fn merge_commit_oid(&self) -> Value {
        self.pr["mergeCommit"]
            .get("oid")
            .filter(|v| !v.is_null())
            .cloned()
            .unwrap_or(Value::Null)
    }
    fn method_allowed(&self, m: &str) -> bool {
        let k = match m {
            "merge" => "mergeCommitAllowed",
            "squash" => "squashMergeAllowed",
            "rebase" => "rebaseMergeAllowed",
            _ => return false,
        };
        truthy(&self.repo[k])
    }
    fn merge_methods(&self) -> Value {
        let mut m = Map::new();
        put(&mut m, "merge", self.repo.get("mergeCommitAllowed"));
        put(&mut m, "squash", self.repo.get("squashMergeAllowed"));
        put(&mut m, "rebase", self.repo.get("rebaseMergeAllowed"));
        Value::Object(m)
    }
}

const MERGE_QUERY: &str = "query($owner: String!, $name: String!, $number: Int!) { repository(owner: $owner, name: $name) {
      viewerPermission mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed viewerDefaultMergeMethod
      pullRequest(number: $number) {
        number title state isDraft mergeable mergeStateStatus reviewDecision headRefOid baseRefName headRefName mergeCommit { oid }
        reviewThreads(first: 100) { nodes { isResolved } }
        commits(last: 1) { nodes { commit { statusCheckRollup { contexts(first: 100) { nodes { __typename
          ... on CheckRun { id databaseId name status conclusion startedAt completedAt detailsUrl isRequired(pullRequestNumber: $number) checkSuite { workflowRun { databaseId workflow { name } } } }
          ... on StatusContext { id context state targetUrl createdAt description isRequired(pullRequestNumber: $number) }
        } } } } } }
      } } }";

/// `loadMergeState`.
async fn load_merge_state(
    c: &GitHubClient,
    owner: &str,
    name: &str,
    number: i64,
) -> Result<MergeState, Friendly> {
    let d = c
        .graphql(
            MERGE_QUERY,
            json!({ "owner": owner, "name": name, "number": number }),
            Some("check the merge requirements"),
        )
        .await?;
    let pr = d["repository"]["pullRequest"].clone();
    if pr.is_null() || !pr.is_object() {
        return Err(err(
            "not-found",
            "Pull Request Not Found",
            format!("#{number} no longer exists or is not visible."),
            vec![],
        ));
    }
    let unresolved_threads = pr["reviewThreads"]["nodes"]
        .as_array()
        .map(|a| a.iter().filter(|t| !truthy(&t["isResolved"])).count())
        .unwrap_or(0);
    let checks = pr["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"]["nodes"]
        .as_array()
        .map(|a| a.iter().map(map_check).collect())
        .unwrap_or_default();
    Ok(MergeState {
        repo: d["repository"].clone(),
        pr,
        checks,
        unresolved_threads,
    })
}

/// `Number(x)` of a rule parameter, as text.
fn js_number_text(v: Option<&Value>) -> (f64, String) {
    let n = match v {
        None | Some(Value::Null) => 0.0,
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::String(s)) => {
            let t = crate::js::trim(s);
            if t.is_empty() {
                0.0
            } else {
                t.parse().unwrap_or(f64::NAN)
            }
        }
        _ => f64::NAN,
    };
    let text = if n.is_nan() {
        "NaN".to_string()
    } else if n.is_infinite() {
        if n > 0.0 { "Infinity" } else { "-Infinity" }.to_string()
    } else if n.fract() == 0.0 && n.abs() < 1e21 {
        format!("{}", n as i128)
    } else {
        format!("{n}")
    };
    (n, text)
}

/// `arr.map(...).join(sep)`: null and undefined become empty strings.
fn js_join(items: impl Iterator<Item = Value>, sep: &str) -> String {
    items
        .map(|v| {
            if v.is_null() {
                String::new()
            } else {
                js_string(&v)
            }
        })
        .collect::<Vec<_>>()
        .join(sep)
}

/// `describeRule`.
fn describe_rule(t: &str, p: &Value) -> String {
    match t {
        "pull_request" => {
            let (n, nt) = js_number_text(p.get("required_approving_review_count"));
            let extras: Vec<&str> = [
                (truthy(&p["require_code_owner_review"]), "code owner review"),
                (
                    truthy(&p["required_review_thread_resolution"]),
                    "all conversations resolved",
                ),
                (
                    truthy(&p["dismiss_stale_reviews_on_push"]),
                    "stale approvals dismissed on push",
                ),
            ]
            .iter()
            .filter(|x| x.0)
            .map(|x| x.1)
            .collect();
            format!(
                "Changes must be made through a pull request with {nt} approving review{}{}.",
                if n == 1.0 { "" } else { "s" },
                if extras.is_empty() {
                    String::new()
                } else {
                    format!(", {}", extras.join(", "))
                }
            )
        }
        "required_status_checks" => {
            let checks = js_join(
                p["required_status_checks"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|x| x.get("context").cloned().unwrap_or(Value::Null)),
                ", ",
            );
            format!(
                "Required status checks: {}{}.",
                if checks.is_empty() {
                    "(any)".to_string()
                } else {
                    checks
                },
                if truthy(&p["strict_required_status_checks_policy"]) {
                    " — branch must be up to date"
                } else {
                    ""
                }
            )
        }
        "required_linear_history" => {
            "Linear history required (merge commits are not allowed — use squash or rebase).".into()
        }
        "required_signatures" => "Commits must have verified signatures.".into(),
        "merge_queue" => "Merges go through a merge queue.".into(),
        "required_deployments" => format!(
            "Successful deployment required: {}.",
            js_join(
                p["required_deployment_environments"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .into_iter(),
                ", "
            )
        ),
        "non_fast_forward" => "Force pushes are blocked.".into(),
        "deletion" => "Branch deletion is restricted.".into(),
        "update" => "Updates to the branch are restricted.".into(),
        "creation" => "Branch creation is restricted.".into(),
        "code_scanning" => "Code scanning results must meet the configured thresholds.".into(),
        other => other.replace('_', " "),
    }
}

/// `loadBranchRules`: rules (rulesets and branch protection) of the base branch.
async fn load_branch_rules(
    c: &GitHubClient,
    owner: &str,
    name: &str,
    branch: &str,
) -> (Vec<Value>, bool, Vec<Value>) {
    let mut rules = vec![];
    let mut readable = true;
    let mut raw = vec![];
    let base = format!("/repos/{}/{}", enc(owner), enc(name));
    match c
        .get(
            &format!("{base}/rules/branches/{}", enc(branch)),
            RequestOptions {
                action: Some("read the branch rules"),
                ..Default::default()
            },
        )
        .await
    {
        Ok(Value::Array(a)) => {
            for rule in &a {
                let source = match rule.get("ruleset_source").filter(|v| truthy(v)) {
                    Some(s) => format!("Ruleset ({})", js_string(s)),
                    None => "Ruleset".into(),
                };
                let t = rule
                    .get("type")
                    .map(js_string)
                    .unwrap_or_else(|| "undefined".into());
                let params = rule
                    .get("parameters")
                    .filter(|v| !v.is_null())
                    .cloned()
                    .unwrap_or(json!({}));
                let mut m = Map::new();
                m.insert("source".into(), json!(source));
                put(&mut m, "type", rule.get("type"));
                m.insert("description".into(), json!(describe_rule(&t, &params)));
                rules.push(Value::Object(m));
            }
            raw = a;
        }
        _ => readable = false,
    }
    if let Ok(b) = c
        .get(
            &format!("{base}/branches/{}", enc(branch)),
            RequestOptions {
                action: Some("read the branch"),
                ..Default::default()
            },
        )
        .await
    {
        if truthy(&b["protected"]) {
            let contexts: Vec<String> = b["protection"]["required_status_checks"]["contexts"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|v| {
                            if v.is_null() {
                                String::new()
                            } else {
                                js_string(v)
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();
            rules.push(json!({
                "source": "Branch protection",
                "type": "branch_protection",
                "description": format!("“{branch}” is a protected branch{}.", if contexts.is_empty() { String::new() } else { format!("; required status checks: {}", contexts.join(", ")) }),
            }));
        }
    }
    (rules, readable, raw)
}

const ORDER: [&str; 5] = ["passed", "info", "pending", "warning", "failed"];

/// `worst`.
fn worst(states: &[&str]) -> &'static str {
    let idx = |s: &str| ORDER.iter().position(|x| *x == s).map_or(-1, |i| i as i32);
    let mut w = "passed";
    for s in states {
        if idx(s) > idx(w) {
            w = ORDER[idx(s) as usize];
        }
    }
    w
}

fn req(id: &str, label: &str, state: &str, detail: String) -> Value {
    json!({ "id": id, "label": label, "state": state, "detail": detail })
}

/// `evaluateMerge`: GitHub's state as a checklist (informational: GitHub decides).
fn evaluate_merge(s: &MergeState, raw: &[Value]) -> Vec<Value> {
    let mut out = vec![];
    let head =
        s.pr.get("headRefName")
            .map(js_string)
            .unwrap_or_else(|| "undefined".into());
    let base =
        s.pr.get("baseRefName")
            .map(js_string)
            .unwrap_or_else(|| "undefined".into());
    match s.s("state") {
        Some("MERGED") => {
            let oid = s.merge_commit_oid();
            let at = oid
                .as_str()
                .filter(|o| !o.is_empty())
                .map(|o| format!(" as {}", o.chars().take(7).collect::<String>()))
                .unwrap_or_default();
            out.push(req(
                "state",
                "Pull request state",
                "info",
                format!("Already merged{at}."),
            ));
        }
        Some("CLOSED") => out.push(req(
            "state",
            "Pull request state",
            "failed",
            "The pull request is closed. Reopen it before merging.".into(),
        )),
        _ => out.push(req("state", "Pull request state", "passed", "Open.".into())),
    }
    if truthy(&s.pr["isDraft"]) {
        out.push(req(
            "draft",
            "Draft",
            "failed",
            "Draft pull requests cannot be merged. Mark it ready for review first.".into(),
        ));
    }
    if s.s("mergeable") == Some("CONFLICTING") || s.s("mergeStateStatus") == Some("DIRTY") {
        out.push(req(
            "conflicts",
            "Merge conflicts",
            "failed",
            format!("{head} has conflicts with {base} that must be resolved."),
        ));
    } else if s.s("mergeable") == Some("UNKNOWN") {
        out.push(req(
            "conflicts",
            "Merge conflicts",
            "pending",
            "GitHub is still checking for conflicts.".into(),
        ));
    } else {
        out.push(req(
            "conflicts",
            "Merge conflicts",
            "passed",
            "No conflicts with the base branch.".into(),
        ));
    }
    let status = |c: &Value| c["status"].as_str().unwrap_or("").to_string();
    let names = |v: &[&Value]| {
        js_join(
            v.iter()
                .map(|c| c.get("name").cloned().unwrap_or(Value::Null)),
            ", ",
        )
    };
    let required: Vec<&Value> = s
        .checks
        .iter()
        .filter(|c| truthy(&c["isRequired"]))
        .collect();
    let failed_req: Vec<&Value> = required
        .iter()
        .copied()
        .filter(|c| matches!(status(c).as_str(), "failed" | "cancelled"))
        .collect();
    let pending_req: Vec<&Value> = required
        .iter()
        .copied()
        .filter(|c| matches!(status(c).as_str(), "pending" | "running"))
        .collect();
    if !required.is_empty() {
        let (state, detail) = if !failed_req.is_empty() {
            ("failed", format!("Failing: {}", names(&failed_req)))
        } else if !pending_req.is_empty() {
            ("pending", format!("Waiting for: {}", names(&pending_req)))
        } else {
            (
                "passed",
                format!("{} required check(s) passed.", required.len()),
            )
        };
        out.push(req("required-checks", "Required checks", state, detail));
    }
    let optional: Vec<&Value> = s
        .checks
        .iter()
        .filter(|c| !truthy(&c["isRequired"]))
        .collect();
    let failed_opt: Vec<&Value> = optional
        .iter()
        .copied()
        .filter(|c| matches!(status(c).as_str(), "failed" | "cancelled"))
        .collect();
    let pending_opt = optional
        .iter()
        .filter(|c| matches!(status(c).as_str(), "pending" | "running"))
        .count();
    if !optional.is_empty() {
        let (state, detail) = if !failed_opt.is_empty() {
            ("warning", format!("Failing: {}", names(&failed_opt)))
        } else if pending_opt > 0 {
            ("pending", format!("{pending_opt} still running"))
        } else {
            ("passed", format!("{} check(s) passed.", optional.len()))
        };
        out.push(req(
            "checks",
            if required.is_empty() {
                "Checks"
            } else {
                "Other checks"
            },
            state,
            detail,
        ));
    }
    if s.checks.is_empty() {
        out.push(req(
            "checks",
            "Checks",
            "info",
            "No checks reported for the latest commit.".into(),
        ));
    }
    let pr_rule = raw.iter().find(|r| r["type"] == json!("pull_request"));
    let params = pr_rule
        .map(|r| r["parameters"].clone())
        .unwrap_or(Value::Null);
    let (approvals, approvals_text) = js_number_text(params.get("required_approving_review_count"));
    match s.s("reviewDecision") {
        Some("APPROVED") => out.push(req("reviews", "Reviews", "passed", "Approved.".into())),
        Some("CHANGES_REQUESTED") => out.push(req(
            "reviews",
            "Reviews",
            "failed",
            "Changes were requested by a reviewer.".into(),
        )),
        Some("REVIEW_REQUIRED") => {
            let extra = if approvals != 0.0 && !approvals.is_nan() {
                format!(
                    " ({approvals_text} approving review{})",
                    if approvals == 1.0 { "" } else { "s" }
                )
            } else {
                String::new()
            };
            out.push(req(
                "reviews",
                "Reviews",
                "failed",
                format!("Approval required{extra}."),
            ));
        }
        _ => out.push(req(
            "reviews",
            "Reviews",
            "info",
            "No review is required by the repository settings that GitHub reports.".into(),
        )),
    }
    if s.unresolved_threads > 0 {
        let required = truthy(&params["required_review_thread_resolution"]);
        out.push(req(
            "conversations",
            "Conversations",
            if required { "failed" } else { "warning" },
            format!(
                "{} unresolved conversation(s){}.",
                s.unresolved_threads,
                if required {
                    " — resolution is required"
                } else {
                    ""
                }
            ),
        ));
    } else {
        out.push(req(
            "conversations",
            "Conversations",
            "passed",
            "All conversations resolved.".into(),
        ));
    }
    if s.s("mergeStateStatus") == Some("BEHIND") {
        out.push(req(
            "up-to-date",
            "Branch up to date",
            "warning",
            format!("{head} is behind {base}; the base branch requires it to be up to date."),
        ));
    }
    if s.s("mergeStateStatus") == Some("BLOCKED") {
        out.push(req("blocked", "Protection rules", "warning", "GitHub reports the merge as blocked by branch protection or rulesets. You can still try — GitHub decides.".into()));
    }
    if raw
        .iter()
        .any(|r| r["type"] == json!("required_signatures"))
    {
        out.push(req(
            "signatures",
            "Signed commits",
            "info",
            "The base branch requires verified signatures.".into(),
        ));
    }
    let perm = s.repo["viewerPermission"].as_str().unwrap_or("");
    let rank = match perm {
        "READ" => 1,
        "TRIAGE" => 2,
        "WRITE" => 3,
        "MAINTAIN" => 4,
        "ADMIN" => 5,
        _ => 0,
    };
    if rank < 3 {
        out.push(req(
            "permission",
            "Your permission",
            "warning",
            format!(
                "Your role is {}; merging usually needs write access.",
                perm.to_lowercase()
            ),
        ));
    }
    out
}

/// `defaultMergeMethod`.
fn default_merge_method(s: &MergeState, raw: &[Value]) -> &'static str {
    let linear = raw
        .iter()
        .any(|r| r["type"] == json!("required_linear_history"));
    let preferred = s.repo["viewerDefaultMergeMethod"]
        .as_str()
        .unwrap_or("MERGE")
        .to_lowercase();
    if s.method_allowed(&preferred) && !(linear && preferred == "merge") {
        return match preferred.as_str() {
            "squash" => "squash",
            "rebase" => "rebase",
            _ => "merge",
        };
    }
    if s.method_allowed("squash") {
        return "squash";
    }
    if s.method_allowed("rebase") {
        return "rebase";
    }
    "merge"
}

pub async fn pre_merge(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let number = try_out!(as_num(c.p.get("number"), "number"));
    let state = try_out!(load_merge_state(&c.client, &c.owner, &c.name, number).await);
    let base_ref = state
        .pr
        .get("baseRefName")
        .map(js_string)
        .unwrap_or_else(|| "undefined".into());
    let (rules, readable, raw) = load_branch_rules(&c.client, &c.owner, &c.name, &base_ref).await;
    let requirements = evaluate_merge(&state, &raw);
    let states: Vec<&str> = requirements
        .iter()
        .map(|r| r["state"].as_str().unwrap_or(""))
        .collect();
    let login = &c.login;
    let auth_options = json!([
        { "id": "session", "label": format!("Signed-in account ({login})"), "description": "Merge with the GitHub session of the account selected in the header.", "available": true },
        { "id": "github-app", "label": "GitHub App Installation Token", "description": "Generate a short-lived token (contents + pull requests: write) for this repository only; revoked right after the merge.", "available": true },
        {
            "id": "ssh", "label": "SSH", "description": "SSH authenticates Git transport, not the GitHub API.", "available": false,
            "reason": "GitHub merges pull requests through its API, which cannot be authenticated with an SSH key. To merge over SSH, merge the branch locally and push it (Push dialog → SSH).",
        },
    ]);
    let mut m = Map::new();
    m.insert("prNumber".into(), json!(number));
    put(&mut m, "title", state.pr.get("title"));
    put(&mut m, "headOid", state.pr.get("headRefOid"));
    put(&mut m, "baseRefName", state.pr.get("baseRefName"));
    put(&mut m, "headRefName", state.pr.get("headRefName"));
    put(&mut m, "state", state.pr.get("state"));
    m.insert("summary".into(), json!(worst(&states)));
    m.insert("requirements".into(), json!(requirements));
    m.insert("rules".into(), json!(rules));
    m.insert("rulesReadable".into(), json!(readable));
    m.insert("mergeMethods".into(), state.merge_methods());
    m.insert(
        "defaultMethod".into(),
        json!(default_merge_method(&state, &raw)),
    );
    m.insert("authOptions".into(), auth_options);
    m.insert("account".into(), json!(login));
    let app = &c.repo.settings["githubApp"];
    let github_app = if truthy(app) {
        let mut a = Map::new();
        put(&mut a, "appId", app.get("appId"));
        a.insert("owner".into(), json!(c.owner));
        a.insert("repo".into(), json!(c.name));
        Value::Object(a)
    } else {
        Value::Null
    };
    m.insert("githubApp".into(), github_app);
    Outcome::Ok(Value::Object(m))
}

#[allow(clippy::too_many_arguments)]
/// `mergePullRequest`: GitHub's answer is authoritative; a rejection keeps GitHub's reason.
async fn merge_pull_request(
    c: &GitHubClient,
    owner: &str,
    name: &str,
    number: i64,
    method: &str,
    sha: &str,
    title: Option<&str>,
    message: Option<&str>,
) -> Result<Map<String, Value>, Friendly> {
    let mut body = json!({ "merge_method": method, "sha": sha });
    if let Some(t) = title.filter(|t| !t.is_empty()) {
        body["commit_title"] = json!(t);
    }
    if let Some(t) = message.filter(|t| !t.is_empty()) {
        body["commit_message"] = json!(t);
    }
    let path = format!("/repos/{}/{}/pulls/{number}/merge", enc(owner), enc(name));
    match c
        .rest(
            "PUT",
            &path,
            RequestOptions {
                body: Some(body),
                action: Some("merge the pull request"),
                ..Default::default()
            },
        )
        .await
    {
        Ok(res) => {
            let mut m = Map::new();
            put(&mut m, "merged", res.data.get("merged"));
            m.insert(
                "sha".into(),
                res.data
                    .get("sha")
                    .filter(|v| !v.is_null())
                    .cloned()
                    .unwrap_or(Value::Null),
            );
            put(&mut m, "message", res.data.get("message"));
            Ok(m)
        }
        Err(e) if e.code == "conflict" => {
            static HEAD: Lazy<Regex> =
                Lazy::new(|| Regex::new(r"(?i)head branch was modified|sha").unwrap());
            let head_changed = HEAD.is_match(&e.message);
            let mut f = Friendly {
                code: if head_changed {
                    "head-changed"
                } else {
                    "merge-rejected"
                },
                title: if head_changed {
                    "Pull Request Changed"
                } else {
                    "GitHub Rejected the Merge"
                }
                .into(),
                message: if head_changed {
                    "New commits were pushed after you reviewed the merge. Review it again.".into()
                } else {
                    format!("GitHub's response: {}", e.message)
                },
                actions: vec!["retry"],
                ..Default::default()
            };
            if let Some(t) = e.extra.get("technical") {
                f.extra.insert("technical".into(), t.clone());
            }
            Err(f)
        }
        Err(e) => Err(e),
    }
}

pub async fn merge(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    try_out!(as_confirmed(c.p.get("confirmed")));
    let number = try_out!(as_num(c.p.get("number"), "number"));
    let method = try_out!(as_enum(
        c.p.get("method"),
        "merge method",
        &["merge", "squash", "rebase"]
    ));
    let sha = try_out!(as_sha(c.p.get("sha")));
    let title = try_out!(as_optional_string(
        c.p.get("title"),
        "Commit title",
        StrOpts {
            max: 256,
            ..Default::default()
        }
    ));
    let message = try_out!(as_optional_string(
        c.p.get("message"),
        "Commit message",
        StrOpts {
            max: 65_000,
            trim: false,
            ..Default::default()
        }
    ));
    let Some(auth) = c.p.get("auth").and_then(Value::as_object) else {
        return Outcome::Err(Friendly::invalid("auth must be an object"));
    };
    let mut auth = auth.clone();
    let mut configured_pem = None;
    if auth.get("method") == Some(&json!("configured")) {
        (auth, configured_pem) =
            try_out!(super::github_ops::configured_api_auth(env, &c.repo).await);
    }
    let auth_method = try_out!(as_enum(
        auth.get("method"),
        "authentication",
        &["session", "github-app"]
    ));

    // Inspect the current state first: never merge something other than what was reviewed.
    let current = try_out!(load_merge_state(&c.client, &c.owner, &c.name, number).await);
    if current.s("state") == Some("MERGED") {
        return Outcome::Ok(
            json!({ "merged": true, "sha": current.merge_commit_oid(), "message": "This pull request was already merged.", "authDescription": "not needed" }),
        );
    }
    if current.pr.get("headRefOid") != Some(&json!(sha)) {
        return Outcome::Err(err(
            "head-changed",
            "Pull Request Changed",
            "New commits were pushed after you opened the merge dialog. Review the merge again.",
            vec!["retry"],
        ));
    }
    let op = if auth_method == "github-app" {
        Some(try_out!(
            super::github_ops::app_client(
                env,
                &c.repo,
                &c.owner,
                &c.name,
                &c.api_base,
                &auth,
                configured_pem,
                json!({ "contents": "write", "pull_requests": "write" }),
                "merge"
            )
            .await
        ))
    } else {
        None
    };
    let (merge_client, auth_description) = match &op {
        Some(o) => (&o.client, o.description.clone()),
        None => (&c.client, format!("GitHub session of {}", c.login)),
    };
    let result = merge_pull_request(
        merge_client,
        &c.owner,
        &c.name,
        number,
        &method,
        &sha,
        title.as_deref(),
        message.as_deref(),
    )
    .await;
    match &result {
        Ok(res) => {
            let short = res
                .get("sha")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(|s| s.chars().take(7).collect::<String>())
                .unwrap_or_default();
            let status = if res.get("merged").is_some_and(truthy) {
                "SUCCESS"
            } else {
                "FAILED"
            };
            record_operation(
                env,
                &c.repo,
                "Merge PR",
                status,
                format!("#{number} ({method}) {short} using {auth_description}"),
            );
        }
        Err(_) => record_operation(
            env,
            &c.repo,
            "Merge PR",
            "FAILED",
            format!("#{number} ({method}) using {auth_description}"),
        ),
    }
    if let Some(o) = op {
        o.cleanup(env).await;
    }
    match result {
        Ok(mut res) => {
            res.insert("authDescription".into(), json!(auth_description));
            Outcome::Ok(Value::Object(res))
        }
        Err(e) => Outcome::Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worst_state_wins() {
        assert_eq!(worst(&["passed", "info"]), "info");
        assert_eq!(worst(&["warning", "failed", "pending"]), "failed");
        assert_eq!(worst(&[]), "passed");
    }

    #[test]
    fn describes_rules() {
        assert_eq!(
            describe_rule("pull_request", &json!({ "required_approving_review_count": 1, "require_code_owner_review": true })),
            "Changes must be made through a pull request with 1 approving review, code owner review."
        );
        assert_eq!(
            describe_rule("required_status_checks", &json!({})),
            "Required status checks: (any)."
        );
        assert_eq!(describe_rule("some_new_rule", &json!({})), "some new rule");
    }
}
