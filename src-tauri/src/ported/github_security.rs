//! Security and quality of a GitHub repository, and its "About" overview (githubHandlers.ts
//! "security & quality", src/main/github/services/security.ts and overview.ts).

use super::common::{
    as_boolean, as_branch_name, as_confirmed, as_enum, as_optional_string, record_operation,
    Friendly, Outcome, StrOpts,
};
use super::github::{as_num, js_string, repo_ctx, repo_path, truthy};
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

/// `a ?? b` on JSON: the first value that is neither missing nor null.
fn coalesce<'a>(vals: &[Option<&'a Value>]) -> Option<&'a Value> {
    vals.iter().flatten().find(|v| !v.is_null()).copied()
}

fn or_null(vals: &[Option<&Value>]) -> Value {
    coalesce(vals).cloned().unwrap_or(Value::Null)
}

fn or_str(vals: &[Option<&Value>], fallback: &str) -> Value {
    coalesce(vals).cloned().unwrap_or_else(|| json!(fallback))
}

/// Sets `key` unless the value is `undefined` (missing), as JSON.stringify drops it.
fn put(m: &mut Map<String, Value>, key: &str, v: Option<&Value>) {
    if let Some(x) = v {
        m.insert(key.to_string(), x.clone());
    }
}

/// `opt?.a?.b` (a missing step is undefined; null and other non-objects too).
fn path<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    let mut cur = v;
    for k in keys {
        cur = cur.as_object()?.get(*k)?;
    }
    Some(cur)
}

// ------------------------------------------------------------------ unavailable features

/// `unavailableReason`: "feature not enabled / no permission" as an explanation instead of an error.
fn unavailable_reason(e: &Friendly, feature: &str) -> Option<String> {
    static OFF: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r"(?i)not enabled|disabled|advanced security|no analysis").unwrap()
    });
    if e.code == "feature-disabled" || e.code == "gone" || OFF.is_match(&e.message) {
        return Some(format!(
            "{feature} is not enabled for this repository. {}",
            e.message
        ));
    }
    if e.code == "forbidden" {
        return Some(format!(
            "Your account cannot read {} for this repository (needs the “security_events” scope or Security alerts permission, and write/security-manager role).",
            feature.to_lowercase()
        ));
    }
    if e.code == "not-found" {
        return Some(format!("{feature} is not available for this repository (not enabled, no analysis yet, or no access)."));
    }
    None
}

fn list_or_unavailable(feature: &str, r: Result<(Vec<Value>, bool), Friendly>) -> Outcome {
    match r {
        Ok((items, more)) => {
            Outcome::Ok(json!({ "items": items, "page": 1, "hasMore": more, "unavailable": null }))
        }
        Err(e) => match unavailable_reason(&e, feature) {
            Some(reason) => Outcome::Ok(
                json!({ "items": [], "page": 1, "hasMore": false, "unavailable": reason }),
            ),
            None => Outcome::Err(e),
        },
    }
}

// ------------------------------------------------------------------ overview and settings

async fn file_exists(c: &GitHubClient, base: &str, file: &str) -> Result<bool, Friendly> {
    let p = file
        .split('/')
        .map(super::github::encode_uri_component)
        .collect::<Vec<_>>()
        .join("/");
    let res = c
        .rest(
            "GET",
            &format!("{base}/contents/{p}"),
            RequestOptions {
                allow_status: vec![404],
                ..Default::default()
            },
        )
        .await?;
    Ok(res.status != 404)
}

/// `getSecurityOverview`.
async fn security_overview(c: &GitHubClient, owner: &str, name: &str) -> Result<Value, Friendly> {
    let base = repo_path(owner, name);
    let mut notes: Vec<&str> = Vec::new();
    let repo = c
        .get(
            &base,
            RequestOptions {
                action: Some("read the repository"),
                ..Default::default()
            },
        )
        .await?;
    let saa = repo.get("security_and_analysis").filter(|v| truthy(v));
    if saa.is_none() {
        notes.push("Security feature settings are visible to repository admins only.");
    }
    let vulnerability = match c
        .rest(
            "GET",
            &format!("{base}/vulnerability-alerts"),
            RequestOptions {
                allow_status: vec![404, 403],
                ..Default::default()
            },
        )
        .await
    {
        Ok(x) if x.status == 204 => json!(true),
        Ok(x) if x.status == 404 => json!(false),
        _ => Value::Null,
    };
    let autofix: Option<Value> = match c
        .get(
            &format!("{base}/automated-security-fixes"),
            RequestOptions::default(),
        )
        .await
    {
        // `x.enabled` on a null body throws, and the catch answers null.
        Ok(Value::Null) | Err(_) => Some(Value::Null),
        Ok(x) => path(&x, &["enabled"]).cloned(),
    };
    let dependabot = match file_exists(c, &base, ".github/dependabot.yml").await {
        Ok(true) => json!(true),
        Ok(false) => match file_exists(c, &base, ".github/dependabot.yaml").await {
            Ok(b) => json!(b),
            Err(_) => Value::Null,
        },
        Err(_) => Value::Null,
    };
    let code_scanning = match c
        .get(
            &format!("{base}/code-scanning/default-setup"),
            RequestOptions::default(),
        )
        .await
    {
        Ok(Value::Null) | Err(_) => Value::Null,
        Ok(x) => json!(x.get("state") == Some(&json!("configured"))),
    };
    let saa = saa.cloned().unwrap_or(Value::Null);
    let mut m = Map::new();
    m.insert("vulnerabilityAlertsEnabled".into(), vulnerability);
    put(&mut m, "automatedSecurityFixes", autofix.as_ref());
    m.insert("dependabotConfig".into(), dependabot);
    m.insert(
        "secretScanning".into(),
        or_null(&[path(&saa, &["secret_scanning", "status"])]),
    );
    m.insert("codeScanningConfigured".into(), code_scanning);
    m.insert(
        "advancedSecurity".into(),
        or_null(&[path(&saa, &["advanced_security", "status"])]),
    );
    m.insert("notes".into(), json!(notes));
    Ok(Value::Object(m))
}

pub async fn sec_overview(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    Outcome::Ok(try_out!(
        security_overview(&c.client, &c.owner, &c.name).await
    ))
}

pub async fn sec_setting(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    try_out!(as_confirmed(c.p.get("confirmed")));
    let setting = try_out!(as_enum(
        c.p.get("setting"),
        "setting",
        &["vulnerability-alerts", "automated-security-fixes"]
    ));
    let enabled = try_out!(as_boolean(c.p.get("enabled"), "enabled"));
    let base = repo_path(&c.owner, &c.name);
    let method = if enabled { "PUT" } else { "DELETE" };
    let action = match (setting.as_str(), enabled) {
        ("vulnerability-alerts", true) => "enable Dependabot alerts",
        ("vulnerability-alerts", false) => "disable Dependabot alerts",
        (_, true) => "enable Dependabot security updates",
        (_, false) => "disable Dependabot security updates",
    };
    try_out!(
        c.client
            .rest(
                method,
                &format!("{base}/{setting}"),
                RequestOptions {
                    action: Some(action),
                    ..Default::default()
                }
            )
            .await
    );
    record_operation(
        env,
        &c.repo,
        "Security setting",
        "SUCCESS",
        format!("{setting} {}", if enabled { "enabled" } else { "disabled" }),
    );
    Outcome::Ok(try_out!(
        security_overview(&c.client, &c.owner, &c.name).await
    ))
}

// ------------------------------------------------------------------ code scanning

const QUALITY_TAGS: &[&str] = &[
    "maintainability",
    "reliability",
    "quality",
    "correctness",
    "readability",
    "useless-code",
    "complexity",
    "style",
];

/// `mapCodeScanningAlert`.
fn map_code_scanning_alert(a: &Value) -> Value {
    let empty = json!({});
    let rule = coalesce(&[a.get("rule")]).unwrap_or(&empty);
    let tags = coalesce(&[rule.get("tags")]).cloned().unwrap_or(json!([]));
    let inst = a.get("most_recent_instance");
    let loc = inst
        .and_then(|i| path(i, &["location"]))
        .filter(|l| !l.is_null())
        .unwrap_or(&empty);
    let sec_level = rule.get("security_severity_level");
    let mut m = Map::new();
    put(&mut m, "number", a.get("number"));
    put(&mut m, "state", a.get("state"));
    m.insert(
        "severity".into(),
        or_str(&[sec_level, rule.get("severity")], "none"),
    );
    m.insert("securitySeverity".into(), or_null(&[sec_level]));
    m.insert(
        "rule".into(),
        json!({
            "id": or_str(&[rule.get("id")], ""),
            "name": or_str(&[rule.get("name"), rule.get("id")], ""),
            "description": or_str(&[rule.get("full_description"), rule.get("description")], ""),
            "tags": tags,
        }),
    );
    m.insert(
        "tool".into(),
        or_str(&[path(a, &["tool", "name"])], "unknown"),
    );
    m.insert(
        "toolVersion".into(),
        or_null(&[path(a, &["tool", "version"])]),
    );
    m.insert("path".into(), or_null(&[loc.get("path")]));
    m.insert("startLine".into(), or_null(&[loc.get("start_line")]));
    m.insert("endLine".into(), or_null(&[loc.get("end_line")]));
    m.insert(
        "message".into(),
        or_str(
            &[
                inst.and_then(|i| path(i, &["message", "text"])),
                rule.get("description"),
            ],
            "",
        ),
    );
    m.insert(
        "ref".into(),
        or_null(&[inst.and_then(|i| path(i, &["ref"]))]),
    );
    put(&mut m, "createdAt", a.get("created_at"));
    put(
        &mut m,
        "updatedAt",
        coalesce(&[a.get("updated_at")]).or(a.get("created_at")),
    );
    m.insert(
        "dismissedReason".into(),
        or_null(&[a.get("dismissed_reason")]),
    );
    put(&mut m, "url", a.get("html_url"));
    let quality_tag = tags.as_array().is_some_and(|t| {
        t.iter()
            .any(|t| QUALITY_TAGS.contains(&js_string(t).to_lowercase().as_str()))
    });
    m.insert(
        "isQuality".into(),
        json!(!sec_level.is_some_and(truthy) || quality_tag),
    );
    Value::Object(m)
}

/// `p.x ? asEnum(p.x, …) : undefined`.
fn opt_enum(v: Option<&Value>, name: &str, allowed: &[&str]) -> Result<Option<String>, Friendly> {
    if v.is_some_and(truthy) {
        as_enum(v, name, allowed).map(Some)
    } else {
        Ok(None)
    }
}

pub async fn code_scanning(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let state = try_out!(opt_enum(
        c.p.get("state"),
        "state",
        &["open", "closed", "dismissed", "fixed"]
    ));
    let severity = try_out!(opt_enum(
        c.p.get("severity"),
        "severity",
        &["critical", "high", "medium", "low", "warning", "note", "error"]
    ));
    let tool = try_out!(as_optional_string(
        c.p.get("tool"),
        "tool",
        StrOpts {
            max: 100,
            ..Default::default()
        }
    ));
    let r#ref = if c.p.get("ref").is_some_and(truthy) {
        Some(try_out!(as_branch_name(c.p.get("ref"), "branch")))
    } else {
        None
    };
    let mut query: Vec<(&str, String)> = Vec::new();
    for (k, v) in [
        ("state", state),
        ("severity", severity),
        ("tool_name", tool),
    ] {
        if let Some(v) = v.filter(|s| !s.is_empty()) {
            query.push((k, v));
        }
    }
    if let Some(r) = r#ref.filter(|s| !s.is_empty()) {
        query.push((
            "ref",
            if r.starts_with("refs/") {
                r
            } else {
                format!("refs/heads/{r}")
            },
        ));
    }
    query.push(("sort", "updated".into()));
    query.push(("direction", "desc".into()));
    let base = repo_path(&c.owner, &c.name);
    let res = c
        .client
        .paginate(
            &format!("{base}/code-scanning/alerts"),
            query,
            500,
            Some("load code scanning alerts"),
        )
        .await;
    list_or_unavailable(
        "Code scanning",
        res.map(|(items, more)| (items.iter().map(map_code_scanning_alert).collect(), more)),
    )
}

pub async fn code_scanning_alert(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let number = try_out!(as_num(c.p.get("number"), "alert"));
    let base = repo_path(&c.owner, &c.name);
    let alert = try_out!(
        c.client
            .get(
                &format!("{base}/code-scanning/alerts/{number}"),
                RequestOptions {
                    action: Some("load the alert"),
                    ..Default::default()
                }
            )
            .await
    );
    let instances = c
        .client
        .paginate(
            &format!("{base}/code-scanning/alerts/{number}/instances"),
            vec![],
            50,
            None,
        )
        .await
        .map(|x| x.0)
        .unwrap_or_default();
    let instances: Vec<Value> = instances
        .iter()
        .map(|i| {
            let mut m = Map::new();
            put(&mut m, "ref", i.get("ref"));
            put(&mut m, "state", i.get("state"));
            m.insert("path".into(), or_null(&[path(i, &["location", "path"])]));
            m.insert(
                "line".into(),
                or_null(&[path(i, &["location", "start_line"])]),
            );
            m.insert("commit".into(), or_null(&[i.get("commit_sha")]));
            Value::Object(m)
        })
        .collect();
    Outcome::Ok(json!({
        "alert": map_code_scanning_alert(&alert),
        "help": or_null(&[path(&alert, &["rule", "help"])]),
        "instances": instances,
    }))
}

/// The body of a dismiss/reopen PATCH.
fn alert_patch(state: &str, reason: Option<String>, comment: Option<String>) -> Value {
    if state != "dismissed" {
        return json!({ "state": "open" });
    }
    let mut b = json!({ "state": "dismissed", "dismissed_reason": reason });
    if let Some(c) = comment.filter(|c| !c.is_empty()) {
        b["dismissed_comment"] = json!(c);
    }
    b
}

pub async fn code_scanning_update(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    try_out!(as_confirmed(c.p.get("confirmed")));
    let state = try_out!(as_enum(c.p.get("state"), "state", &["open", "dismissed"]));
    let number = try_out!(as_num(c.p.get("number"), "alert"));
    let reason = if state == "dismissed" {
        Some(try_out!(as_enum(
            c.p.get("reason"),
            "reason",
            &["false positive", "won't fix", "used in tests"]
        )))
    } else {
        None
    };
    let comment = try_out!(as_optional_string(
        c.p.get("comment"),
        "comment",
        StrOpts {
            max: 280,
            ..Default::default()
        }
    ));
    let base = repo_path(&c.owner, &c.name);
    let action = if state == "dismissed" {
        "dismiss the alert"
    } else {
        "reopen the alert"
    };
    try_out!(
        c.client
            .rest(
                "PATCH",
                &format!("{base}/code-scanning/alerts/{number}"),
                RequestOptions {
                    body: Some(alert_patch(&state, reason, comment)),
                    action: Some(action),
                    ..Default::default()
                }
            )
            .await
    );
    let op = if state == "dismissed" {
        "Dismiss code scanning alert"
    } else {
        "Reopen code scanning alert"
    };
    record_operation(
        env,
        &c.repo,
        op,
        "SUCCESS",
        format!("#{}", c.p.get("number").map(js_string).unwrap_or_default()),
    );
    Outcome::Done
}

// ------------------------------------------------------------------ Dependabot

/// `mapDependabotAlert`.
fn map_dependabot_alert(a: &Value) -> Value {
    let empty = json!({});
    let adv = coalesce(&[a.get("security_advisory")]).unwrap_or(&empty);
    let vuln = coalesce(&[a.get("security_vulnerability")]).unwrap_or(&empty);
    let mut m = Map::new();
    put(&mut m, "number", a.get("number"));
    put(&mut m, "state", a.get("state"));
    m.insert(
        "package".into(),
        or_str(
            &[
                path(a, &["dependency", "package", "name"]),
                path(vuln, &["package", "name"]),
            ],
            "",
        ),
    );
    m.insert(
        "ecosystem".into(),
        or_str(
            &[
                path(a, &["dependency", "package", "ecosystem"]),
                path(vuln, &["package", "ecosystem"]),
            ],
            "",
        ),
    );
    m.insert(
        "manifest".into(),
        or_str(&[path(a, &["dependency", "manifest_path"])], ""),
    );
    m.insert(
        "scope".into(),
        or_null(&[path(a, &["dependency", "scope"])]),
    );
    m.insert(
        "severity".into(),
        or_str(&[vuln.get("severity"), adv.get("severity")], "unknown"),
    );
    m.insert("ghsaId".into(), or_str(&[adv.get("ghsa_id")], ""));
    m.insert("cveId".into(), or_null(&[adv.get("cve_id")]));
    m.insert("summary".into(), or_str(&[adv.get("summary")], ""));
    m.insert("description".into(), or_str(&[adv.get("description")], ""));
    m.insert(
        "vulnerableRange".into(),
        or_str(&[vuln.get("vulnerable_version_range")], ""),
    );
    m.insert(
        "patchedVersion".into(),
        or_null(&[path(vuln, &["first_patched_version", "identifier"])]),
    );
    m.insert(
        "cvss".into(),
        or_null(&[
            path(adv, &["cvss", "score"]),
            path(adv, &["cvss_severities", "cvss_v4", "score"]),
            path(adv, &["cvss_severities", "cvss_v3", "score"]),
        ]),
    );
    put(&mut m, "createdAt", a.get("created_at"));
    put(
        &mut m,
        "updatedAt",
        coalesce(&[a.get("updated_at")]).or(a.get("created_at")),
    );
    m.insert(
        "dismissedReason".into(),
        or_null(&[a.get("dismissed_reason")]),
    );
    put(&mut m, "url", a.get("html_url"));
    let refs: Vec<Value> = coalesce(&[adv.get("references")])
        .and_then(Value::as_array)
        .map(|r| {
            r.iter()
                .filter_map(|x| x.get("url").filter(|u| truthy(u)).cloned())
                .take(10)
                .collect()
        })
        .unwrap_or_default();
    m.insert("references".into(), json!(refs));
    Value::Object(m)
}

pub async fn dependabot(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let state = try_out!(opt_enum(
        c.p.get("state"),
        "state",
        &["open", "dismissed", "fixed", "auto_dismissed"]
    ));
    let severity = try_out!(opt_enum(
        c.p.get("severity"),
        "severity",
        &["critical", "high", "medium", "low"]
    ));
    let ecosystem = try_out!(as_optional_string(
        c.p.get("ecosystem"),
        "ecosystem",
        StrOpts {
            max: 50,
            ..Default::default()
        }
    ));
    let mut query: Vec<(&str, String)> = Vec::new();
    for (k, v) in [
        ("state", state),
        ("severity", severity),
        ("ecosystem", ecosystem),
    ] {
        if let Some(v) = v.filter(|s| !s.is_empty()) {
            query.push((k, v));
        }
    }
    query.push(("sort", "updated".into()));
    query.push(("direction", "desc".into()));
    let base = repo_path(&c.owner, &c.name);
    let res = c
        .client
        .paginate(
            &format!("{base}/dependabot/alerts"),
            query,
            500,
            Some("load Dependabot alerts"),
        )
        .await;
    list_or_unavailable(
        "Dependabot alerts",
        res.map(|(items, more)| (items.iter().map(map_dependabot_alert).collect(), more)),
    )
}

pub async fn dependabot_update(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    try_out!(as_confirmed(c.p.get("confirmed")));
    let state = try_out!(as_enum(c.p.get("state"), "state", &["open", "dismissed"]));
    let number = try_out!(as_num(c.p.get("number"), "alert"));
    let reason = if state == "dismissed" {
        Some(try_out!(as_enum(
            c.p.get("reason"),
            "reason",
            &[
                "fix_started",
                "inaccurate",
                "no_bandwidth",
                "not_used",
                "tolerable_risk"
            ]
        )))
    } else {
        None
    };
    let comment = try_out!(as_optional_string(
        c.p.get("comment"),
        "comment",
        StrOpts {
            max: 280,
            ..Default::default()
        }
    ));
    let base = repo_path(&c.owner, &c.name);
    let action = if state == "dismissed" {
        "dismiss the alert"
    } else {
        "reopen the alert"
    };
    try_out!(
        c.client
            .rest(
                "PATCH",
                &format!("{base}/dependabot/alerts/{number}"),
                RequestOptions {
                    body: Some(alert_patch(&state, reason, comment)),
                    action: Some(action),
                    ..Default::default()
                }
            )
            .await
    );
    let op = if state == "dismissed" {
        "Dismiss Dependabot alert"
    } else {
        "Reopen Dependabot alert"
    };
    record_operation(
        env,
        &c.repo,
        op,
        "SUCCESS",
        format!("#{}", c.p.get("number").map(js_string).unwrap_or_default()),
    );
    Outcome::Done
}

pub async fn dependabot_prs(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let query = vec![
        (
            "q",
            format!("repo:{}/{} is:pr author:app/dependabot", c.owner, c.name),
        ),
        ("sort", "updated".into()),
        ("order", "desc".into()),
        ("per_page", "100".into()),
    ];
    let res = try_out!(
        c.client
            .get(
                "/search/issues",
                RequestOptions {
                    query,
                    action: Some("load Dependabot pull requests"),
                    ..Default::default()
                }
            )
            .await
    );
    static BUMP: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)bump (\S+)").unwrap());
    let items: Vec<Value> = res
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|i| {
            let title = i.get("title").map(js_string).unwrap_or_default();
            let merged = path(i, &["pull_request", "merged_at"]).is_some_and(truthy);
            let mut m = Map::new();
            put(&mut m, "number", i.get("number"));
            put(&mut m, "title", i.get("title"));
            if merged {
                m.insert("state".into(), json!("merged"));
            } else {
                put(&mut m, "state", i.get("state"));
            }
            put(&mut m, "url", i.get("html_url"));
            m.insert(
                "package".into(),
                BUMP.captures(&title)
                    .map(|c| json!(&c[1]))
                    .unwrap_or(Value::Null),
            );
            Value::Object(m)
        })
        .collect();
    Outcome::Ok(json!(items))
}

pub async fn dependabot_command(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    try_out!(as_confirmed(c.p.get("confirmed")));
    let command = try_out!(as_enum(
        c.p.get("command"),
        "command",
        &["rebase", "recreate"]
    ));
    let number = try_out!(as_num(c.p.get("number"), "number"));
    let base = repo_path(&c.owner, &c.name);
    try_out!(
        c.client
            .rest(
                "POST",
                &format!("{base}/issues/{number}/comments"),
                RequestOptions {
                    body: Some(json!({ "body": format!("@dependabot {command}") })),
                    action: Some("add the comment"),
                    ..Default::default()
                }
            )
            .await
    );
    record_operation(
        env,
        &c.repo,
        "Dependabot command",
        "SUCCESS",
        format!(
            "#{} @dependabot {command}",
            c.p.get("number").map(js_string).unwrap_or_default()
        ),
    );
    Outcome::Done
}

// ------------------------------------------------------------------ gh:repoOverview

/// `lastPage`: the page number of rel="last" in a Link header.
fn last_page(link: Option<&str>) -> Option<f64> {
    static LAST: Lazy<Regex> =
        Lazy::new(|| Regex::new(r#"[?&]page=(\d+)[^>]*>;\s*rel="last""#).unwrap());
    link.and_then(|l| LAST.captures(l))
        .map(|m| crate::js::number(&m[1]))
}

pub async fn repo_overview(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let base = format!("/repos/{}/{}", c.owner, c.name);
    let repo = try_out!(
        c.client
            .get(
                &base,
                RequestOptions {
                    action: Some("load the repository"),
                    ..Default::default()
                }
            )
            .await
    );
    let cl = &c.client;
    let contributors = cl
        .rest(
            "GET",
            &format!("{base}/contributors"),
            RequestOptions {
                query: vec![("per_page", "24".into())],
                allow_status: vec![202, 204],
                ..Default::default()
            },
        )
        .await
        .ok()
        .and_then(|r| r.data.as_array().cloned())
        .unwrap_or_default();
    let total = match cl
        .rest(
            "GET",
            &format!("{base}/contributors"),
            RequestOptions {
                query: vec![("per_page", "1".into()), ("anon", "true".into())],
                allow_status: vec![202, 204],
                ..Default::default()
            },
        )
        .await
    {
        Ok(r) => match last_page(r.headers.get("link").and_then(|v| v.to_str().ok())) {
            Some(n) => json!(n),
            None => r
                .data
                .as_array()
                .map(|a| json!(a.len()))
                .unwrap_or(Value::Null),
        },
        Err(_) => Value::Null,
    };
    let languages = cl
        .get(&format!("{base}/languages"), RequestOptions::default())
        .await
        .unwrap_or(json!({}));
    let deployments = match cl
        .get(
            &format!("{base}/deployments"),
            RequestOptions {
                query: vec![("per_page", "8".into())],
                ..Default::default()
            },
        )
        .await
    {
        Ok(Value::Array(list)) => {
            let mut out = Vec::new();
            let mut broken = false;
            for d in &list {
                let id = d
                    .get("id")
                    .map(js_string)
                    .unwrap_or_else(|| "undefined".into());
                let st = cl
                    .get(
                        &format!("{base}/deployments/{id}/statuses"),
                        RequestOptions {
                            query: vec![("per_page", "1".into())],
                            ..Default::default()
                        },
                    )
                    .await
                    .unwrap_or(json!([]));
                // `const [st] = …` throws on a body that is not iterable, which empties the whole list.
                let st = match st {
                    Value::Array(a) => a.first().cloned(),
                    _ => {
                        broken = true;
                        break;
                    }
                };
                let st_ref = st.as_ref().filter(|s| !s.is_null());
                let mut m = Map::new();
                for (k, src) in [
                    ("id", "id"),
                    ("environment", "environment"),
                    ("ref", "ref"),
                    ("sha", "sha"),
                    ("createdAt", "created_at"),
                ] {
                    put(&mut m, k, d.get(src));
                }
                m.insert("creator".into(), or_null(&[path(d, &["creator", "login"])]));
                m.insert(
                    "state".into(),
                    or_str(&[st_ref.and_then(|s| s.get("state"))], "pending"),
                );
                let url = st_ref
                    .and_then(|s| {
                        s.get("environment_url")
                            .filter(|u| truthy(u))
                            .or_else(|| s.get("target_url").filter(|u| truthy(u)))
                    })
                    .cloned()
                    .unwrap_or(Value::Null);
                m.insert("url".into(), url);
                out.push(Value::Object(m));
            }
            if broken {
                vec![]
            } else {
                out
            }
        }
        _ => vec![],
    };
    let releases = cl
        .get(
            &format!("{base}/releases"),
            RequestOptions {
                query: vec![("per_page", "5".into())],
                ..Default::default()
            },
        )
        .await
        .ok()
        .and_then(|r| r.as_array().cloned())
        .unwrap_or_default();
    let starred = match cl
        .rest(
            "GET",
            &format!("/user/starred/{}/{}", c.owner, c.name),
            RequestOptions {
                allow_status: vec![404],
                ..Default::default()
            },
        )
        .await
    {
        Ok(r) => json!(r.status == 204),
        Err(_) => Value::Null,
    };
    let mut m = Map::new();
    put(&mut m, "fullName", repo.get("full_name"));
    put(&mut m, "description", repo.get("description"));
    m.insert(
        "homepage".into(),
        repo.get("homepage")
            .filter(|h| truthy(h))
            .cloned()
            .unwrap_or(Value::Null),
    );
    m.insert(
        "topics".into(),
        coalesce(&[repo.get("topics")])
            .cloned()
            .unwrap_or(json!([])),
    );
    let license = match repo.get("license").filter(|l| truthy(l)) {
        Some(l) => {
            let spdx = l.get("spdx_id");
            if spdx.is_some_and(truthy) && spdx != Some(&json!("NOASSERTION")) {
                spdx.cloned()
            } else {
                l.get("name").cloned()
            }
        }
        None => Some(Value::Null),
    };
    put(&mut m, "license", license.as_ref());
    put(&mut m, "htmlUrl", repo.get("html_url"));
    put(&mut m, "isPrivate", repo.get("private"));
    put(&mut m, "isFork", repo.get("fork"));
    m.insert(
        "parent".into(),
        or_null(&[path(&repo, &["parent", "full_name"])]),
    );
    put(&mut m, "defaultBranch", repo.get("default_branch"));
    put(&mut m, "stars", repo.get("stargazers_count"));
    put(&mut m, "forks", repo.get("forks_count"));
    put(
        &mut m,
        "watchers",
        coalesce(&[repo.get("subscribers_count")]).or(repo.get("watchers_count")),
    );
    put(&mut m, "openIssues", repo.get("open_issues_count"));
    m.insert("viewerStarred".into(), starred);
    let contributors: Vec<Value> = contributors
        .iter()
        .filter(|x| x.get("login").is_some_and(truthy))
        .map(|x| {
            let mut o = Map::new();
            put(&mut o, "login", x.get("login"));
            o.insert("avatarUrl".into(), or_str(&[x.get("avatar_url")], ""));
            put(&mut o, "contributions", x.get("contributions"));
            o.insert("url".into(), or_str(&[x.get("html_url")], ""));
            Value::Object(o)
        })
        .collect();
    m.insert("contributors".into(), json!(contributors));
    m.insert("contributorsTotal".into(), total);
    m.insert("languages".into(), languages);
    m.insert("deployments".into(), json!(deployments));
    let releases: Vec<Value> = releases
        .iter()
        .filter(|x| !x.get("draft").is_some_and(truthy))
        .map(|x| {
            let mut o = Map::new();
            put(
                &mut o,
                "name",
                x.get("name").filter(|n| truthy(n)).or(x.get("tag_name")),
            );
            put(&mut o, "tag", x.get("tag_name"));
            put(&mut o, "publishedAt", x.get("published_at"));
            put(&mut o, "url", x.get("html_url"));
            put(&mut o, "prerelease", x.get("prerelease"));
            Value::Object(o)
        })
        .collect();
    m.insert("releases".into(), json!(releases));
    Outcome::Ok(Value::Object(m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_pages() {
        let l = r#"<https://x/c?per_page=1&page=2>; rel="next", <https://x/c?per_page=1&page=45>; rel="last""#;
        assert_eq!(last_page(Some(l)), Some(45.0));
        assert_eq!(last_page(Some(r#"<https://x/c?page=2>; rel="next""#)), None);
    }

    #[test]
    fn maps_alerts() {
        let a = json!({ "number": 3, "rule": { "id": "js/x", "tags": ["Style"], "security_severity_level": "high" }, "created_at": "t" });
        let m = map_code_scanning_alert(&a);
        assert_eq!(m["severity"], "high");
        assert_eq!(m["isQuality"], true);
        assert_eq!(m["updatedAt"], "t");
        assert_eq!(m["rule"]["name"], "js/x");
        assert!(m.get("url").is_none());
    }
}
