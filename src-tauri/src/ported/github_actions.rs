//! GitHub Actions of a repository (githubHandlers.ts "actions" and src/main/github/services/
//! workflows.ts): workflows, runs, jobs and their logs, label gates, manual-dispatch forms,
//! starter configurations, and reading a file of the local working copy.

use super::common::{
    as_boolean, as_branch_name, as_confirmed, as_enum, as_int, as_line, as_object, as_string,
    git_repo, record_operation, truthy as js_truthy, Friendly, Outcome, StrOpts,
};
use super::github::{as_num, err, js_string, repo_ctx, repo_path, truthy};
use super::Env;
use crate::github::client::{keep_end, GitHubClient, RequestOptions};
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

const MAX_LOG: usize = 512 * 1024;

fn put(m: &mut Map<String, Value>, key: &str, v: Option<&Value>) {
    if let Some(x) = v {
        m.insert(key.to_string(), x.clone());
    }
}

fn nn(v: Option<&Value>) -> Value {
    v.cloned().unwrap_or(Value::Null)
}

/// `x ?? y` on JSON (null and missing both fall through).
fn first<'a>(a: Option<&'a Value>, b: Option<&'a Value>) -> Option<&'a Value> {
    match a {
        Some(x) if !x.is_null() => Some(x),
        _ => b,
    }
}

/// `${x}` / `String(x)` where a missing field is `undefined`.
fn tpl(v: Option<&Value>) -> String {
    v.map(js_string).unwrap_or_else(|| "undefined".into())
}

fn list(v: Option<&Value>) -> Vec<Value> {
    v.and_then(Value::as_array).cloned().unwrap_or_default()
}

/// JS `.length` of a string.
fn len16(s: &str) -> usize {
    s.encode_utf16().count()
}

// ------------------------------------------------------------------ runs and jobs

/// `mapRun`.
fn map_run(x: &Value) -> Value {
    let start = first(x.get("run_started_at"), x.get("created_at"));
    let done = if x["status"] == "completed" {
        x.get("updated_at")
    } else {
        None
    };
    let duration = match (start.filter(|s| truthy(s)), done.filter(|d| truthy(d))) {
        (Some(s), Some(d)) => {
            let ms = |v: &Value| v.as_str().and_then(crate::git::history::parse_iso_ms);
            match (ms(d), ms(s)) {
                (Some(a), Some(b)) => json!(a - b),
                _ => json!(null),
            }
        }
        _ => Value::Null,
    };
    let title = first(x.get("display_title"), None)
        .cloned()
        .or_else(|| {
            x["head_commit"]["message"]
                .as_str()
                .map(|m| json!(m.split('\n').next().unwrap_or("")))
        })
        .unwrap_or(json!(""));
    let mut m = Map::new();
    put(&mut m, "id", x.get("id"));
    m.insert(
        "name".into(),
        first(x.get("name"), None).cloned().unwrap_or(json!("")),
    );
    put(&mut m, "workflowId", x.get("workflow_id"));
    put(&mut m, "runNumber", x.get("run_number"));
    m.insert(
        "attempt".into(),
        first(x.get("run_attempt"), None)
            .cloned()
            .unwrap_or(json!(1)),
    );
    put(&mut m, "event", x.get("event"));
    m.insert("branch".into(), nn(first(x.get("head_branch"), None)));
    put(&mut m, "sha", x.get("head_sha"));
    put(&mut m, "status", x.get("status"));
    m.insert("conclusion".into(), nn(first(x.get("conclusion"), None)));
    put(&mut m, "createdAt", x.get("created_at"));
    m.insert("startedAt".into(), nn(start.filter(|s| !s.is_null())));
    put(&mut m, "updatedAt", x.get("updated_at"));
    m.insert("durationMs".into(), duration);
    m.insert(
        "actor".into(),
        nn(first(x.get("actor").and_then(|a| a.get("login")), None)),
    );
    m.insert("title".into(), title);
    put(&mut m, "url", x.get("html_url"));
    Value::Object(m)
}

pub async fn workflows(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let base = repo_path(&c.owner, &c.name);
    let (wfs, _) = try_out!(
        c.client
            .paginate_key(
                &format!("{base}/actions/workflows"),
                vec![],
                200,
                Some("load workflows"),
                Some("workflows")
            )
            .await
    );
    let runs = c
        .client
        .get(
            &format!("{base}/actions/runs"),
            RequestOptions {
                query: vec![("per_page", "100".into())],
                action: Some("load workflow runs"),
                ..Default::default()
            },
        )
        .await
        .unwrap_or(json!({ "workflow_runs": [] }));
    let mut latest: Vec<(Value, Value)> = Vec::new();
    for run in list(runs.get("workflow_runs")).iter().map(map_run) {
        let id = run.get("workflowId").cloned().unwrap_or(Value::Null);
        if !latest.iter().any(|(k, _)| *k == id) {
            latest.push((id, run));
        }
    }
    let out: Vec<Value> = wfs
        .iter()
        .map(|w| {
            let mut m = Map::new();
            for (k, src) in [
                ("id", "id"),
                ("name", "name"),
                ("path", "path"),
                ("state", "state"),
                ("url", "html_url"),
            ] {
                put(&mut m, k, w.get(src));
            }
            let id = w.get("id").cloned().unwrap_or(Value::Null);
            m.insert(
                "lastRun".into(),
                latest
                    .iter()
                    .find(|(k, _)| *k == id)
                    .map(|(_, r)| r.clone())
                    .unwrap_or(Value::Null),
            );
            m.insert("dispatchable".into(), Value::Null);
            Value::Object(m)
        })
        .collect();
    Outcome::Ok(json!(out))
}

pub async fn runs(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let workflow = if js_truthy(c.p.get("workflowId")) {
        Some(try_out!(as_num(c.p.get("workflowId"), "workflow")))
    } else {
        None
    };
    let branch = if js_truthy(c.p.get("branch")) {
        Some(try_out!(as_branch_name(c.p.get("branch"), "branch")))
    } else {
        None
    };
    let status = if js_truthy(c.p.get("status")) {
        Some(try_out!(as_enum(
            c.p.get("status"),
            "status",
            &[
                "completed",
                "success",
                "failure",
                "cancelled",
                "in_progress",
                "queued",
                "waiting",
                "action_required"
            ]
        )))
    } else {
        None
    };
    let page = if js_truthy(c.p.get("page")) {
        try_out!(as_int(c.p.get("page"), "page", 1, 1000))
    } else {
        1
    };
    let base = repo_path(&c.owner, &c.name);
    let path = match workflow {
        Some(w) => format!("{base}/actions/workflows/{w}/runs"),
        None => format!("{base}/actions/runs"),
    };
    let mut query = vec![("per_page", "30".to_string()), ("page", page.to_string())];
    if let Some(b) = branch {
        query.push(("branch", b));
    }
    if let Some(s) = status {
        query.push(("status", s));
    }
    let res = try_out!(
        c.client
            .get(
                &path,
                RequestOptions {
                    query,
                    action: Some("load workflow runs"),
                    ..Default::default()
                }
            )
            .await
    );
    let total = res["total_count"].as_f64().unwrap_or(f64::NAN);
    Outcome::Ok(json!({
        "runs": list(res.get("workflow_runs")).iter().map(map_run).collect::<Vec<_>>(),
        "total": res.get("total_count").cloned().unwrap_or(Value::Null),
        "page": page,
        "hasMore": (page as f64) * 30.0 < total,
    }))
}

pub async fn run_jobs(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let run_id = try_out!(as_num(c.p.get("runId"), "run"));
    let base = repo_path(&c.owner, &c.name);
    let run = try_out!(
        c.client
            .get(
                &format!("{base}/actions/runs/{run_id}"),
                RequestOptions {
                    action: Some("load the run"),
                    ..Default::default()
                }
            )
            .await
    );
    let (jobs, _) = try_out!(
        c.client
            .paginate_key(
                &format!("{base}/actions/runs/{run_id}/jobs"),
                vec![("filter", "latest".into())],
                200,
                Some("load jobs"),
                Some("jobs")
            )
            .await
    );
    let jobs: Vec<Value> = jobs
        .iter()
        .map(|j| {
            let mut m = Map::new();
            for k in ["id", "name", "status"] {
                put(&mut m, k, j.get(k));
            }
            m.insert("conclusion".into(), nn(first(j.get("conclusion"), None)));
            m.insert("startedAt".into(), nn(first(j.get("started_at"), None)));
            m.insert("completedAt".into(), nn(first(j.get("completed_at"), None)));
            let steps: Vec<Value> = list(j.get("steps"))
                .iter()
                .map(|s| {
                    let mut x = Map::new();
                    put(&mut x, "name", s.get("name"));
                    put(&mut x, "status", s.get("status"));
                    x.insert("conclusion".into(), nn(first(s.get("conclusion"), None)));
                    put(&mut x, "number", s.get("number"));
                    x.insert("startedAt".into(), nn(first(s.get("started_at"), None)));
                    x.insert("completedAt".into(), nn(first(s.get("completed_at"), None)));
                    Value::Object(x)
                })
                .collect();
            m.insert("steps".into(), json!(steps));
            m.insert("runnerName".into(), nn(first(j.get("runner_name"), None)));
            let labels: Vec<Value> = j["labels"]
                .as_array()
                .map(|a| a.iter().map(|l| json!(js_string(l))).collect())
                .unwrap_or_default();
            m.insert("labels".into(), json!(labels));
            m.insert("url".into(), nn(first(j.get("html_url"), None)));
            Value::Object(m)
        })
        .collect();
    Outcome::Ok(json!({ "run": map_run(&run), "jobs": jobs }))
}

// ------------------------------------------------------------------ job logs

/// `norm`: lower-case letters and digits only.
fn norm(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        .collect()
}

/// The text of a log, cut to its last MAX_LOG units.
fn capped(text: String) -> (String, bool) {
    keep_end(text, MAX_LOG)
}

/// `fromArchive`: this job's steps (`<job>/<n>_<step>.txt`) of a run-log archive, or its single file.
fn from_archive(zip: &[u8], job_name: &str) -> Result<Option<Value>, String> {
    let entries = crate::github::zip::read_zip(zip, 32 * 1024 * 1024)?;
    let want = norm(job_name);
    let mut dirs: Vec<String> = Vec::new();
    for e in &entries {
        let parts: Vec<&str> = e.name.split('/').collect();
        if parts.len() > 1 && !dirs.iter().any(|d| d == parts[0]) {
            dirs.push(parts[0].to_string());
        }
    }
    let dir = dirs
        .iter()
        .find(|d| *d == job_name)
        .or_else(|| dirs.iter().find(|d| norm(d) == want))
        .or_else(|| {
            dirs.iter()
                .find(|d| norm(d).starts_with(&want) || want.starts_with(&norm(d)))
        });
    static STEP: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?s)^(\d+)_(.*)\.txt$").unwrap());
    if let Some(dir) = dir {
        let prefix = format!("{dir}/");
        let mut steps: Vec<(Option<f64>, String, String)> = Vec::new();
        for e in entries.iter().filter(|e| e.name.starts_with(&prefix)) {
            let rest = &e.name[prefix.len()..];
            let text = String::from_utf8_lossy(&e.read()?).into_owned();
            match STEP.captures(rest) {
                Some(m) => steps.push((Some(crate::js::number(&m[1])), m[2].to_string(), text)),
                None => steps.push((None, e.name.clone(), text)),
            }
        }
        steps.sort_by(|a, b| {
            a.0.unwrap_or(0.0)
                .partial_cmp(&b.0.unwrap_or(0.0))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        if !steps.is_empty() {
            let text = steps
                .iter()
                .map(|s| s.2.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let (text, truncated) = capped(text);
            let steps: Vec<Value> = steps
                .into_iter()
                .map(|(n, name, text)| json!({ "number": n, "name": name, "text": text }))
                .collect();
            return Ok(Some(
                json!({ "text": text, "truncated": truncated, "steps": steps }),
            ));
        }
    }
    static NUM: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\d+_").unwrap());
    let top = entries.iter().find(|e| {
        let n = NUM.replace(&e.name, "");
        !e.name.contains('/') && norm(n.strip_suffix(".txt").unwrap_or(&n)) == want
    });
    let Some(top) = top else { return Ok(None) };
    let (text, truncated) = capped(String::from_utf8_lossy(&top.read()?).into_owned());
    Ok(Some(
        json!({ "text": text, "truncated": truncated, "steps": null }),
    ))
}

/// `parseGhRunLog`: `gh run view --log` lines, "<job>\t<step>\t<timestamp> <line>", by step.
fn parse_gh_run_log(out: &str) -> Vec<(String, String)> {
    let mut steps: Vec<(String, Vec<String>)> = Vec::new();
    for line in out.replace('\r', "").split('\n') {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 3 {
            continue;
        }
        let step = parts[1];
        let body = parts[2..].join("\t");
        if steps.last().map_or(true, |s| s.0 != step) {
            steps.push((step.to_string(), Vec::new()));
        }
        steps.last_mut().unwrap().1.push(body);
    }
    steps.into_iter().map(|(n, l)| (n, l.join("\n"))).collect()
}

pub async fn job_logs(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let job_id = try_out!(as_num(c.p.get("jobId"), "job"));
    let run_id = match c.p.get("runId") {
        None | Some(Value::Null) => None,
        v => Some(try_out!(as_num(v, "run"))),
    };
    let job_name = match c.p.get("jobName") {
        None | Some(Value::Null) => None,
        v => Some(try_out!(as_string(
            v,
            "job name",
            StrOpts {
                max: 300,
                ..Default::default()
            }
        ))),
    };
    let host = super::github::host_of(&c.api_base);
    let gh_repo = if host == "api.github.com" {
        format!("{}/{}", c.owner, c.name)
    } else {
        format!("{host}/{}/{}", c.owner, c.name)
    };
    let base = repo_path(&c.owner, &c.name);
    let mut notes: Vec<String> = Vec::new();
    match c
        .client
        .download_text(
            &format!("{base}/actions/jobs/{job_id}/logs"),
            MAX_LOG,
            Some("download the job log"),
        )
        .await
    {
        Ok((text, truncated)) if !crate::js::trim(&text).is_empty() => {
            return Outcome::Ok(
                json!({ "text": text, "truncated": truncated, "steps": null, "source": "job", "note": null }),
            );
        }
        Ok(_) => notes.push("the job log was empty".into()),
        Err(e) => notes.push(format!("job log: {}", e.message)),
    }
    if let (Some(run), Some(name)) = (run_id, job_name.as_deref().filter(|n| !n.is_empty())) {
        match c
            .client
            .download_bytes(
                &format!("{base}/actions/runs/{run}/logs"),
                Some("download the run logs"),
                64 * 1024 * 1024,
            )
            .await
        {
            Ok(zip) => match from_archive(&zip, name) {
                Ok(Some(mut got)) => {
                    got["source"] = json!("archive");
                    got["note"] = json!(notes.join("; "));
                    return Outcome::Ok(got);
                }
                Ok(None) => notes.push("run archive: no files for this job".into()),
                Err(e) => notes.push(format!("run archive: {e}")),
            },
            Err(e) => notes.push(format!("run archive: {}", e.message)),
        }
    }
    if let Some(run) = run_id {
        let args: Vec<String> = [
            "run",
            "view",
            &run.to_string(),
            "--job",
            &job_id.to_string(),
            "--log",
            "-R",
            &gh_repo,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        match super::github_prs::run_gh_checked(&args, &c.repo.path, "").await {
            Ok(out) => {
                let steps = parse_gh_run_log(&out);
                if !steps.is_empty() {
                    let text = steps
                        .iter()
                        .map(|s| s.1.as_str())
                        .collect::<Vec<_>>()
                        .join("\n");
                    let (text, truncated) = capped(text);
                    let steps: Vec<Value> = steps
                        .into_iter()
                        .map(|(name, text)| json!({ "number": null, "name": name, "text": text }))
                        .collect();
                    return Outcome::Ok(
                        json!({ "text": text, "truncated": truncated, "steps": steps, "source": "gh-cli", "note": notes.join("; ") }),
                    );
                }
                notes.push("GitHub CLI: no output".into());
            }
            Err(e) => notes.push(format!("GitHub CLI: {}", e.message)),
        }
    }
    Outcome::Err(err(
        "logs-unavailable",
        "Logs Unavailable",
        format!("The log could not be loaded ({}).", notes.join("; ")),
        vec!["retry"],
    ))
}

pub async fn job_annotations(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let job = try_out!(as_num(c.p.get("jobId"), "job"));
    let base = repo_path(&c.owner, &c.name);
    let (items, _) = try_out!(
        c.client
            .paginate(
                &format!("{base}/check-runs/{job}/annotations"),
                vec![],
                200,
                Some("load annotations")
            )
            .await
    );
    let out: Vec<Value> = items
        .iter()
        .map(|a| {
            let level = match a["annotation_level"].as_str() {
                Some("failure") => "failure",
                Some("warning") => "warning",
                _ => "notice",
            };
            let path = a.get("path").filter(|p| truthy(p) && **p != json!(".github")).cloned().unwrap_or(Value::Null);
            json!({
                "level": level,
                "title": if truthy(&a["title"]) { a["title"].clone() } else { Value::Null },
                "message": match first(a.get("message"), None) { Some(m) => js_string(m), None => String::new() },
                "path": path,
                "line": nn(first(a.get("start_line"), None)),
            })
        })
        .collect();
    Outcome::Ok(json!(out))
}

pub async fn rerun_job(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    try_out!(as_confirmed(c.p.get("confirmed")));
    let job = try_out!(as_num(c.p.get("jobId"), "job"));
    let base = repo_path(&c.owner, &c.name);
    try_out!(
        c.client
            .rest(
                "POST",
                &format!("{base}/actions/jobs/{job}/rerun"),
                RequestOptions {
                    action: Some("re-run the job"),
                    ..Default::default()
                }
            )
            .await
    );
    record_operation(
        env,
        &c.repo,
        "Re-run check",
        "SUCCESS",
        format!("job {}", js_string(&c.p["jobId"])),
    );
    Outcome::Done
}

pub async fn run_action(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    try_out!(as_confirmed(c.p.get("confirmed")));
    let action = try_out!(as_enum(
        c.p.get("action"),
        "action",
        &["rerun", "rerun-failed", "cancel"]
    ));
    let run = try_out!(as_num(c.p.get("runId"), "run"));
    let suffix = match action.as_str() {
        "rerun" => "rerun",
        "rerun-failed" => "rerun-failed-jobs",
        _ => "cancel",
    };
    let what = if action == "cancel" {
        "cancel the run"
    } else {
        "re-run the workflow"
    };
    let base = repo_path(&c.owner, &c.name);
    try_out!(
        c.client
            .rest(
                "POST",
                &format!("{base}/actions/runs/{run}/{suffix}"),
                RequestOptions {
                    action: Some(what),
                    ..Default::default()
                }
            )
            .await
    );
    let op = if action == "cancel" {
        "Cancel workflow run"
    } else {
        "Re-run workflow"
    };
    record_operation(
        env,
        &c.repo,
        op,
        "SUCCESS",
        format!("run {}", js_string(&c.p["runId"])),
    );
    Outcome::Done
}

// ------------------------------------------------------------------ workflow files

/// `Buffer.from(s, 'base64')`: lenient (whitespace and stray characters are skipped).
pub(super) fn decode_base64_lenient(s: &str) -> Vec<u8> {
    use base64::Engine;
    let clean: String = s
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '-' | '_'))
        .map(|c| match c {
            '-' => '+',
            '_' => '/',
            c => c,
        })
        .collect();
    let engine = base64::engine::GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        base64::engine::GeneralPurposeConfig::new()
            .with_decode_padding_mode(base64::engine::DecodePaddingMode::Indifferent)
            .with_decode_allow_trailing_bits(true),
    );
    let usable = clean.len() - clean.len() % 4
        + if clean.len() % 4 >= 2 {
            clean.len() % 4
        } else {
            0
        };
    engine.decode(&clean[..usable]).unwrap_or_default()
}

/// `readFile`: a file of the repository on GitHub (None when it does not exist).
async fn read_file(
    c: &GitHubClient,
    base: &str,
    path: &str,
    r#ref: Option<&str>,
) -> Result<Option<(String, Value)>, Friendly> {
    let enc_path = path
        .split('/')
        .map(super::github::encode_uri_component)
        .collect::<Vec<_>>()
        .join("/");
    let action = format!("read {path}");
    let mut query = Vec::new();
    if let Some(r) = r#ref {
        query.push(("ref", r.to_string()));
    }
    let res = c
        .rest(
            "GET",
            &format!("{base}/contents/{enc_path}"),
            RequestOptions {
                query,
                allow_status: vec![404],
                action: Some(&action),
                ..Default::default()
            },
        )
        .await?;
    if res.status == 404 {
        return Ok(None);
    }
    if res.data.is_array() || res.data["type"] != "file" {
        return Err(err(
            "not-a-file",
            "Not a File",
            format!("{path} is not a file."),
            vec![],
        ));
    }
    let content = match first(res.data.get("content"), None) {
        Some(v) => js_string(v),
        None => String::new(),
    };
    let text = String::from_utf8_lossy(&decode_base64_lenient(&content)).into_owned();
    Ok(Some((
        text,
        res.data.get("sha").cloned().unwrap_or(Value::Null),
    )))
}

/// `splitLabels`: "a, b\n c" values of a `labels:` input.
fn split_labels(v: &str) -> Vec<String> {
    static QUOTES: Lazy<Regex> = Lazy::new(|| Regex::new(r#"^['"]|['"]$"#).unwrap());
    v.split([',', '\n'])
        .map(|s| QUOTES.replace_all(crate::js::trim(s), "").into_owned())
        .filter(|s| !s.is_empty() && !s.starts_with("${{"))
        .collect()
}

fn indent_of(l: &str) -> usize {
    len16(l) - len16(crate::js::trim_start(l))
}

/// `parseLabelGate`: the pull request labels a workflow file checks (a text heuristic).
fn parse_label_gate(yaml: &str) -> (Vec<String>, Vec<String>, bool, bool) {
    let text = yaml.replace('\r', "");
    let lines: Vec<&str> = text.split('\n').collect();
    let mut required: Vec<String> = Vec::new();
    let mut blocking: Vec<String> = Vec::new();
    fn add(set: &mut Vec<String>, v: &str) {
        let t = crate::js::trim(v);
        if !t.is_empty() && len16(t) <= 100 && !t.contains("${{") && !set.iter().any(|x| x == t) {
            set.push(t.to_string());
        }
    }
    static CONTAINS: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(!\s*)?contains\(\s*(?:toJSON\([^)]*labels[^)]*\)|[^,()]*labels\.\*\.name[^,]*)\s*,\s*['"]([^'"]+)['"]\s*\)"#).unwrap()
    });
    for m in CONTAINS.captures_iter(&text) {
        if m.get(1).is_some() {
            add(&mut blocking, &m[2]);
        } else {
            add(&mut required, &m[2]);
        }
    }
    static EVENT: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"github\.event\.label\.name\s*(==|!=)\s*['"]([^'"]+)['"]"#).unwrap()
    });
    for m in EVENT.captures_iter(&text) {
        if &m[1] == "!=" {
            add(&mut blocking, &m[2]);
        } else {
            add(&mut required, &m[2]);
        }
    }
    static LABEL: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)label").unwrap());
    static NAME_EQ: Lazy<Regex> =
        Lazy::new(|| Regex::new(r#"\b\w+\.name\s*===?\s*['"]([^'"]+)['"]"#).unwrap());
    static INCLUDES: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?i)labels?[^\n]*?\.includes\(\s*['"]([^'"]+)['"]\s*\)"#).unwrap()
    });
    for l in &lines {
        if !LABEL.is_match(l) {
            continue;
        }
        for m in NAME_EQ.captures_iter(l) {
            add(&mut required, &m[1]);
        }
        for m in INCLUDES.captures_iter(l) {
            add(&mut required, &m[1]);
        }
    }
    static USES_REQ: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"(?i)uses:\s*[^\s]*required-?labels?").unwrap());
    static USES_GATE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"(?i)uses:\s*[^\s]*label-?(gate|check|guard|verifier)").unwrap());
    static LABELS_KEY: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?s)^labels:\s*(.*)$").unwrap());
    static BLOCK: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[|>][-+]?$").unwrap());
    for (i, line) in lines.iter().enumerate() {
        if !USES_REQ.is_match(line) && !USES_GATE.is_match(line) {
            continue;
        }
        let step_indent = indent_of(line);
        let mut found: Vec<String> = Vec::new();
        let mut j = i + 1;
        while j < lines.len() && j < i + 40 {
            let raw = lines[j];
            let indent = indent_of(raw);
            if !crate::js::trim(raw).is_empty()
                && indent < step_indent
                && !crate::js::trim_start(raw).starts_with('-')
            {
                break;
            }
            let t = crate::js::trim(raw);
            if let Some(lm) = LABELS_KEY.captures(t) {
                let v = &lm[1];
                if !v.is_empty() && !BLOCK.is_match(v) {
                    found.extend(split_labels(v));
                } else {
                    for next in &lines[j + 1..] {
                        if crate::js::trim(next).is_empty() {
                            continue;
                        }
                        if indent_of(next) <= indent {
                            break;
                        }
                        found.extend(split_labels(next));
                    }
                }
            }
            j += 1;
        }
        for f in found {
            add(&mut required, &f);
        }
    }
    static ON: Lazy<Regex> = Lazy::new(|| Regex::new(r#"^['"]?on['"]?\s*:"#).unwrap());
    static TOP: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\S").unwrap());
    let mut region = String::new();
    if let Some(on) = lines.iter().position(|l| ON.is_match(l)) {
        let end = lines
            .iter()
            .enumerate()
            .position(|(i, l)| i > on && TOP.is_match(l) && !l.starts_with('#'));
        region = lines[on..end.unwrap_or(lines.len())].join("\n");
    }
    static PR: Lazy<Regex> = Lazy::new(|| Regex::new(r"\bpull_request(_target)?\b").unwrap());
    static LABELED: Lazy<Regex> = Lazy::new(|| Regex::new(r"\b(un)?labeled\b").unwrap());
    let on_pr = PR.is_match(&region);
    let reacts = on_pr && LABELED.is_match(&region);
    required.retain(|r| !blocking.contains(r));
    (required, blocking, reacts, on_pr)
}

pub async fn label_gates(payload: &Value, env: &Env) -> Outcome {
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
    let base = repo_path(&c.owner, &c.name);
    let (wfs, _) = try_out!(
        c.client
            .paginate_key(
                &format!("{base}/actions/workflows"),
                vec![],
                100,
                Some("load workflows"),
                Some("workflows")
            )
            .await
    );
    static PATH: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"^\.github/workflows/[A-Za-z0-9._-]+\.ya?ml$").unwrap());
    let candidates: Vec<&Value> = wfs
        .iter()
        .filter(|w| w["state"] == "active" && w["path"].as_str().is_some_and(|p| PATH.is_match(p)))
        .take(40)
        .collect();
    let mut out: Vec<Value> = Vec::new();
    for w in candidates {
        let path = w["path"].as_str().unwrap_or("");
        let Ok(Some((content, _))) = read_file(&c.client, &base, path, Some(&r)).await else {
            continue;
        };
        let (required, blocking, reacts, on_pr) = parse_label_gate(&content);
        if !on_pr || (required.is_empty() && blocking.is_empty()) {
            continue;
        }
        let mut m = Map::new();
        put(&mut m, "workflowId", w.get("id"));
        put(&mut m, "name", w.get("name"));
        put(&mut m, "path", w.get("path"));
        m.insert("requiredLabels".into(), json!(required));
        m.insert("blockingLabels".into(), json!(blocking));
        m.insert("reactsToLabeling".into(), json!(reacts));
        m.insert("onPullRequest".into(), json!(on_pr));
        out.push(Value::Object(m));
    }
    out.sort_by(|a, b| {
        crate::js::locale_compare(
            a["name"].as_str().unwrap_or(""),
            b["name"].as_str().unwrap_or(""),
        )
    });
    Outcome::Ok(json!(out))
}

/// `parseDispatch`: the `on: workflow_dispatch: inputs:` block (input names and simple attributes).
fn parse_dispatch(yaml: &str) -> (bool, Vec<Value>) {
    let text = yaml.replace('\r', "");
    let lines: Vec<&str> = text.split('\n').collect();
    static COMMENT: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+#.*$").unwrap());
    static QUOTES: Lazy<Regex> = Lazy::new(|| Regex::new(r#"^['"]|['"]$"#).unwrap());
    let strip = |v: &str| {
        QUOTES
            .replace_all(crate::js::trim(&COMMENT.replace(v, "")), "")
            .into_owned()
    };
    static FLOW: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"^['"]?on['"]?\s*:\s*(\[.*\bworkflow_dispatch\b.*\]|workflow_dispatch\s*$)"#)
            .unwrap()
    });
    if lines
        .iter()
        .any(|l| FLOW.is_match(crate::js::trim(l)) && indent_of(l) == 0)
    {
        return (true, vec![]);
    }
    static WD: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\s*workflow_dispatch\s*:").unwrap());
    let Some(idx) = lines.iter().position(|l| WD.is_match(l)) else {
        return (false, vec![]);
    };
    let wd_indent = indent_of(lines[idx]);
    static INPUTS: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\s*inputs\s*:").unwrap());
    static NAME: Lazy<Regex> = Lazy::new(|| Regex::new(r"^([A-Za-z0-9_-]+)\s*:\s*$").unwrap());
    static KV: Lazy<Regex> = Lazy::new(|| Regex::new(r"^([A-Za-z_]+)\s*:\s*(.*)$").unwrap());
    let mut inputs: Vec<Map<String, Value>> = Vec::new();
    let mut i = idx + 1;
    while i < lines.len()
        && (crate::js::trim(lines[i]).is_empty() || indent_of(lines[i]) > wd_indent)
    {
        if INPUTS.is_match(lines[i]) {
            let in_indent = indent_of(lines[i]);
            i += 1;
            let mut current: Option<usize> = None;
            let mut current_indent = 0usize;
            let mut in_options = false;
            while i < lines.len()
                && (crate::js::trim(lines[i]).is_empty() || indent_of(lines[i]) > in_indent)
            {
                let line = lines[i];
                let t = crate::js::trim(line);
                let ind = indent_of(line);
                if t.is_empty() || t.starts_with('#') {
                    i += 1;
                    continue;
                }
                if current.is_none() || ind <= current_indent {
                    if let Some(m) = NAME.captures(t) {
                        let mut x = Map::new();
                        x.insert("name".into(), json!(&m[1]));
                        x.insert("description".into(), json!(""));
                        x.insert("required".into(), json!(false));
                        x.insert("default".into(), Value::Null);
                        x.insert("type".into(), json!("string"));
                        x.insert("options".into(), json!([]));
                        inputs.push(x);
                        current = Some(inputs.len() - 1);
                        current_indent = ind;
                        in_options = false;
                    }
                } else if let Some(cur) = current {
                    let kv = KV.captures(t);
                    match kv {
                        Some(kv) if !t.starts_with("- ") => {
                            let (k, raw) = (&kv[1], &kv[2]);
                            in_options = k == "options" && raw.is_empty();
                            let v = strip(raw);
                            let x = &mut inputs[cur];
                            match k {
                                "description" => {
                                    x.insert("description".into(), json!(v));
                                }
                                "required" => {
                                    x.insert("required".into(), json!(v == "true"));
                                }
                                "default" => {
                                    x.insert("default".into(), json!(v));
                                }
                                "type" => {
                                    x.insert("type".into(), json!(v));
                                }
                                "options" if v.starts_with('[') => {
                                    // `v.slice(1, -1)`
                                    let u: Vec<u16> = v.encode_utf16().collect();
                                    let inner = if u.len() >= 2 {
                                        String::from_utf16_lossy(&u[1..u.len() - 1])
                                    } else {
                                        String::new()
                                    };
                                    let opts: Vec<Value> = inner
                                        .split(',')
                                        .map(&strip)
                                        .filter(|o| !o.is_empty())
                                        .map(|o| json!(o))
                                        .collect();
                                    x.insert("options".into(), json!(opts));
                                }
                                _ => {}
                            }
                        }
                        _ if in_options && t.starts_with("- ") => {
                            let v = strip(&t[2..]);
                            if let Some(Value::Array(a)) = inputs[cur].get_mut("options") {
                                a.push(json!(v));
                            }
                        }
                        _ => {}
                    }
                }
                i += 1;
            }
            break;
        }
        i += 1;
    }
    (true, inputs.into_iter().map(Value::Object).collect())
}

pub async fn dispatch_info(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    static PATH: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"^\.github/workflows/[A-Za-z0-9._-]+\.ya?ml$").unwrap());
    let path = try_out!(as_string(
        c.p.get("path"),
        "path",
        StrOpts {
            max: 300,
            pattern: Some(&PATH),
            ..Default::default()
        }
    ));
    let r = try_out!(as_branch_name(c.p.get("ref"), "branch"));
    let base = repo_path(&c.owner, &c.name);
    match try_out!(read_file(&c.client, &base, &path, Some(&r)).await) {
        None => Outcome::Ok(json!({ "dispatchable": false, "inputs": [], "source": null })),
        Some((content, _)) => {
            let (dispatchable, inputs) = parse_dispatch(&content);
            Outcome::Ok(
                json!({ "dispatchable": dispatchable, "inputs": inputs, "source": content }),
            )
        }
    }
}

// ------------------------------------------------------------------ starter configurations

struct Template {
    id: &'static str,
    name: &'static str,
    category: &'static str,
    description: &'static str,
    path: &'static str,
    kind: &'static str,
    marketplace_url: &'static str,
}

const TEMPLATES: &[Template] = &[
    Template { id: "codeql", name: "CodeQL analysis", category: "Code scanning (SAST)", description: "GitHub’s semantic code analysis. Finds security vulnerabilities and code-quality issues; results appear under Code scanning.", path: ".github/workflows/codeql.yml", kind: "workflow", marketplace_url: "https://github.com/marketplace/actions/codeql-analysis" },
    Template { id: "dependency-review", name: "Dependency review", category: "Dependency scanning", description: "Blocks pull requests that add dependencies with known vulnerabilities.", path: ".github/workflows/dependency-review.yml", kind: "workflow", marketplace_url: "https://github.com/marketplace/actions/dependency-review" },
    Template { id: "dependabot", name: "Dependabot version updates", category: "Dependency updates", description: "Weekly pull requests that keep dependencies up to date, for the ecosystems detected in the repository.", path: ".github/dependabot.yml", kind: "config", marketplace_url: "https://docs.github.com/code-security/dependabot/dependabot-version-updates" },
    Template { id: "scorecard", name: "OpenSSF Scorecard", category: "Security analysis", description: "Checks supply-chain security practices (branch protection, pinned actions, token permissions…).", path: ".github/workflows/scorecard.yml", kind: "workflow", marketplace_url: "https://github.com/marketplace/actions/ossf-scorecard-action" },
    Template { id: "super-linter", name: "Super-Linter", category: "Linting / code quality", description: "Runs many linters (JS/TS, Python, YAML, Markdown, shell…) on changed files.", path: ".github/workflows/super-linter.yml", kind: "workflow", marketplace_url: "https://github.com/marketplace/actions/super-linter" },
    Template { id: "secret-scanning", name: "Secret scanning & push protection", category: "Secret scanning", description: "Detects committed credentials. It is a repository setting, not a workflow — configured in GitHub settings.", path: "", kind: "guided", marketplace_url: "https://docs.github.com/code-security/secret-scanning" },
];

fn template_json(t: &Template) -> Value {
    json!({ "id": t.id, "name": t.name, "category": t.category, "description": t.description, "path": t.path, "kind": t.kind, "marketplaceUrl": t.marketplace_url })
}

pub async fn templates(_payload: &Value, _env: &Env) -> Outcome {
    Outcome::Ok(json!(TEMPLATES
        .iter()
        .map(template_json)
        .collect::<Vec<_>>()))
}

fn codeql_lang(l: &str) -> Option<&'static str> {
    Some(match l {
        "JavaScript" | "TypeScript" => "javascript-typescript",
        "Python" => "python",
        "Java" | "Kotlin" => "java-kotlin",
        "C#" => "csharp",
        "Go" => "go",
        "Ruby" => "ruby",
        "C" | "C++" => "c-cpp",
        "Swift" => "swift",
        _ => return None,
    })
}

/// `renderTemplate`.
fn render_template(
    id: &str,
    branch: &str,
    languages: &[String],
    ecosystems: &[String],
) -> Result<String, Friendly> {
    Ok(match id {
        "codeql" => {
            let mut langs: Vec<&str> = Vec::new();
            for l in languages.iter().filter_map(|l| codeql_lang(l)) {
                if !langs.contains(&l) {
                    langs.push(l);
                }
            }
            if langs.is_empty() {
                langs.push("actions");
            }
            let list = langs.iter().map(|l| format!("'{l}'")).collect::<Vec<_>>().join(", ");
            format!(
                "name: CodeQL\n\non:\n  push:\n    branches: [ \"{branch}\" ]\n  pull_request:\n    branches: [ \"{branch}\" ]\n  schedule:\n    - cron: '27 3 * * 1'\n\npermissions:\n  contents: read\n\njobs:\n  analyze:\n    name: Analyze (${{{{ matrix.language }}}})\n    runs-on: ubuntu-latest\n    permissions:\n      security-events: write\n      actions: read\n      contents: read\n    strategy:\n      fail-fast: false\n      matrix:\n        language: [ {list} ]\n    steps:\n      - uses: actions/checkout@v4\n      - uses: github/codeql-action/init@v3\n        with:\n          languages: ${{{{ matrix.language }}}}\n          build-mode: none\n      - uses: github/codeql-action/analyze@v3\n        with:\n          category: \"/language:${{{{ matrix.language }}}}\"\n"
            )
        }
        "dependency-review" => format!(
            "name: Dependency review\n\non:\n  pull_request:\n    branches: [ \"{branch}\" ]\n\npermissions:\n  contents: read\n  pull-requests: write\n\njobs:\n  dependency-review:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@v4\n      - uses: actions/dependency-review-action@v4\n        with:\n          fail-on-severity: high\n          comment-summary-in-pr: on-failure\n"
        ),
        "scorecard" => format!(
            "name: OpenSSF Scorecard\n\non:\n  push:\n    branches: [ \"{branch}\" ]\n  schedule:\n    - cron: '30 4 * * 2'\n\npermissions: read-all\n\njobs:\n  analysis:\n    runs-on: ubuntu-latest\n    permissions:\n      security-events: write\n      id-token: write\n    steps:\n      - uses: actions/checkout@v4\n        with:\n          persist-credentials: false\n      - uses: ossf/scorecard-action@v2.4.0\n        with:\n          results_file: results.sarif\n          results_format: sarif\n          publish_results: false\n      - uses: github/codeql-action/upload-sarif@v3\n        with:\n          sarif_file: results.sarif\n"
        ),
        "super-linter" => format!(
            "name: Lint\n\non:\n  pull_request:\n    branches: [ \"{branch}\" ]\n\npermissions:\n  contents: read\n  statuses: write\n\njobs:\n  lint:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@v4\n        with:\n          fetch-depth: 0\n      - uses: super-linter/super-linter/slim@v7\n        env:\n          DEFAULT_BRANCH: {branch}\n          VALIDATE_ALL_CODEBASE: false\n          GITHUB_TOKEN: ${{{{ secrets.GITHUB_TOKEN }}}}\n"
        ),
        "dependabot" => {
            let ecos: Vec<String> = if ecosystems.is_empty() { vec!["github-actions".into()] } else { ecosystems.to_vec() };
            let mut out = String::from("version: 2\nupdates:\n");
            for e in ecos {
                out.push_str(&format!("  - package-ecosystem: \"{e}\"\n    directory: \"/\"\n    schedule:\n      interval: \"weekly\"\n    open-pull-requests-limit: 5\n"));
            }
            out
        }
        _ => return Err(err("unknown-template", "Unknown Template", "This configuration cannot be generated automatically.", vec![])),
    })
}

fn ecosystem_of(name: &str) -> Vec<&'static str> {
    static RULES: Lazy<Vec<(Regex, &'static str)>> = Lazy::new(|| {
        [
            (r"^package\.json$", "npm"),
            (
                r"^(requirements.*\.txt|pyproject\.toml|setup\.py|Pipfile)$",
                "pip",
            ),
            (r"^go\.mod$", "gomod"),
            (r"^pom\.xml$", "maven"),
            (r"^build\.gradle(\.kts)?$", "gradle"),
            (r"^Gemfile$", "bundler"),
            (r"^Cargo\.toml$", "cargo"),
            (r"^composer\.json$", "composer"),
            (r"\.(csproj|sln)$", "nuget"),
            (r"^Dockerfile", "docker"),
            (r"^pubspec\.yaml$", "pub"),
        ]
        .into_iter()
        .map(|(r, e)| (Regex::new(r).unwrap(), e))
        .collect()
    });
    RULES
        .iter()
        .filter(|(r, _)| r.is_match(name))
        .map(|(_, e)| *e)
        .collect()
}

pub async fn template_propose(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let id = try_out!(as_string(
        c.p.get("templateId"),
        "template",
        StrOpts {
            max: 50,
            ..Default::default()
        }
    ));
    let Some(t) = TEMPLATES.iter().find(|t| t.id == id) else {
        return Outcome::Err(err(
            "unknown-template",
            "Unknown Template",
            "Choose one of the listed configurations.",
            vec![],
        ));
    };
    let base = repo_path(&c.owner, &c.name);
    let repo = try_out!(
        c.client
            .get(
                &base,
                RequestOptions {
                    action: Some("read the repository"),
                    ..Default::default()
                }
            )
            .await
    );
    let default_branch = repo.get("default_branch").cloned().unwrap_or(Value::Null);
    if t.kind == "guided" {
        return Outcome::Ok(json!({
            "template": template_json(t), "path": "", "content": "", "existing": null, "existingSha": null, "defaultBranch": default_branch,
            "guidance": [
                "Secret scanning and push protection are repository settings, not workflow files, so nothing is written here.",
                format!("Open {}/settings/security_analysis", tpl(repo.get("html_url"))),
                "Enable “Secret scanning” and “Push protection” (public repositories: free; private: needs GitHub Secret Protection / Advanced Security).",
                "Detected secrets then appear under Security → Secret scanning on GitHub.",
            ],
        }));
    }
    let branch = tpl(repo.get("default_branch"));
    let languages = c
        .client
        .get_keys_in_order(&format!("{base}/languages"))
        .await
        .unwrap_or_default();
    let root = c
        .client
        .get(
            &format!("{base}/contents"),
            RequestOptions {
                query: vec![("ref", branch.clone())],
                ..Default::default()
            },
        )
        .await
        .unwrap_or(json!([]));
    let mut ecosystems: Vec<String> = Vec::new();
    let files = list(Some(&root));
    for f in &files {
        for e in ecosystem_of(f["name"].as_str().unwrap_or(&js_string(&f["name"]))) {
            if !ecosystems.iter().any(|x| x == e) {
                ecosystems.push(e.to_string());
            }
        }
    }
    if files
        .iter()
        .any(|f| f["name"] == ".github" && f["type"] == "dir")
        && !ecosystems.iter().any(|x| x == "github-actions")
    {
        ecosystems.push("github-actions".into());
    }
    let existing = try_out!(read_file(&c.client, &base, t.path, Some(&branch)).await);
    let content = try_out!(render_template(t.id, &branch, &languages, &ecosystems));
    Outcome::Ok(json!({
        "template": template_json(t), "path": t.path, "content": content,
        "existing": existing.as_ref().map(|e| json!(e.0)).unwrap_or(Value::Null),
        "existingSha": existing.as_ref().map(|e| e.1.clone()).unwrap_or(Value::Null),
        "defaultBranch": default_branch, "guidance": [],
    }))
}

pub async fn template_apply(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    try_out!(as_confirmed(c.p.get("confirmed")));
    static PATH: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r"^\.github/(workflows/[A-Za-z0-9._-]+\.ya?ml|dependabot\.ya?ml)$").unwrap()
    });
    let path = try_out!(as_string(
        c.p.get("path"),
        "path",
        StrOpts {
            max: 200,
            pattern: Some(&PATH),
            ..Default::default()
        }
    ));
    // Only paths of known templates may be written — never arbitrary workflows.
    if !TEMPLATES.iter().any(|t| t.path == path) {
        return Outcome::Err(Friendly::invalid(
            "Only the listed configurations can be written",
        ));
    }
    let content = try_out!(as_string(
        c.p.get("content"),
        "content",
        StrOpts {
            max: 100_000,
            trim: false,
            ..Default::default()
        }
    ));
    let mode = try_out!(as_enum(
        c.p.get("mode"),
        "mode",
        &["pull-request", "direct"]
    ));
    let overwrite = try_out!(as_boolean(c.p.get("overwrite"), "overwrite"));
    static SHA: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[0-9a-f]{40}$").unwrap());
    let existing_sha = if js_truthy(c.p.get("existingSha")) {
        Some(try_out!(as_string(
            c.p.get("existingSha"),
            "sha",
            StrOpts {
                pattern: Some(&SHA),
                ..Default::default()
            }
        )))
    } else {
        None
    };
    let template_name = try_out!(as_line(
        c.p.get("templateName"),
        "name",
        StrOpts {
            max: 100,
            ..Default::default()
        }
    ));
    let base = repo_path(&c.owner, &c.name);
    let repo = try_out!(
        c.client
            .get(
                &base,
                RequestOptions {
                    action: Some("read the repository"),
                    ..Default::default()
                }
            )
            .await
    );
    let default_branch = tpl(repo.get("default_branch"));
    let current = try_out!(read_file(&c.client, &base, &path, Some(&default_branch)).await);
    if current.is_some() && !overwrite {
        return Outcome::Err(err("exists", "File Already Exists", format!("{path} already exists. Nothing was changed. Tick “Replace the existing file” to update it."), vec![]));
    }
    if let Some((_, sha)) = &current {
        if Some(sha.clone()) != existing_sha.clone().map(Value::String) {
            return Outcome::Err(err(
                "changed",
                "File Changed",
                format!("{path} changed on GitHub after it was shown to you. Review it again."),
                vec![],
            ));
        }
    }
    let message = format!(
        "{} {template_name} ({path})",
        if current.is_some() { "Update" } else { "Add" }
    );
    let encoded = {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(content.as_bytes())
    };
    let enc_path = path
        .split('/')
        .map(super::github::encode_uri_component)
        .collect::<Vec<_>>()
        .join("/");
    let file_path = format!("{base}/contents/{enc_path}");
    let write_action = format!("write {path}");
    let file_body = |branch: &str| {
        let mut b = json!({ "message": message, "content": encoded, "branch": branch });
        if let Some((_, sha)) = &current {
            b["sha"] = sha.clone();
        }
        b
    };
    let (url, mode_out) = if mode == "direct" {
        let res = try_out!(
            c.client
                .rest(
                    "PUT",
                    &file_path,
                    RequestOptions {
                        body: Some(file_body(&default_branch)),
                        action: Some(&write_action),
                        ..Default::default()
                    }
                )
                .await
        );
        (res.data["commit"]["html_url"].clone(), "direct")
    } else {
        let head = try_out!(
            c.client
                .get(
                    &format!(
                        "{base}/git/ref/heads/{}",
                        super::github::encode_uri_component(&default_branch)
                    ),
                    RequestOptions {
                        action: Some("read the default branch"),
                        ..Default::default()
                    }
                )
                .await
        );
        let stem = path.rsplit('/').next().unwrap_or("");
        static EXT: Lazy<Regex> = Lazy::new(|| Regex::new(r"\.(ya?ml)$").unwrap());
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let branch = format!("git-baba/{}-{}", EXT.replace(stem, ""), to_base36(now));
        try_out!(
            c.client
                .rest("POST", &format!("{base}/git/refs"), RequestOptions { body: Some(json!({ "ref": format!("refs/heads/{branch}"), "sha": head["object"]["sha"] })), action: Some("create a branch"), ..Default::default() })
                .await
        );
        try_out!(
            c.client
                .rest(
                    "PUT",
                    &file_path,
                    RequestOptions {
                        body: Some(file_body(&branch)),
                        action: Some(&write_action),
                        ..Default::default()
                    }
                )
                .await
        );
        let body = format!("Proposed by Git Baba. Review the configuration (including action versions) before merging.\n\nFile: `{path}`");
        let pr = try_out!(
            c.client
                .rest("POST", &format!("{base}/pulls"), RequestOptions { body: Some(json!({ "title": message, "head": branch, "base": default_branch, "body": body })), action: Some("open the pull request"), ..Default::default() })
                .await
        );
        (pr.data["html_url"].clone(), "pull-request")
    };
    record_operation(
        env,
        &c.repo,
        "Configure workflow",
        "SUCCESS",
        format!(
            "{path} via {}: {}",
            if mode_out == "pull-request" {
                "pull request"
            } else {
                "direct commit"
            },
            js_string(&url)
        ),
    );
    Outcome::Ok(json!({ "url": url, "mode": mode_out }))
}

/// `Number.prototype.toString(36)`.
fn to_base36(mut n: u64) -> String {
    if n == 0 {
        return "0".into();
    }
    let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    while n > 0 {
        out.push(digits[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}

// ------------------------------------------------------------------ gh:readLocalFile

pub async fn read_local_file(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, _) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let rel = try_out!(as_string(
        p.get("path"),
        "path",
        StrOpts {
            trim: false,
            ..Default::default()
        }
    ));
    let parts = match crate::git::history::resolve_inside_repo(&rel) {
        Ok(x) => x,
        Err(crate::git::history::HistoryError::App(f)) => return Outcome::Err(f),
        Err(crate::git::history::HistoryError::Git(g)) => return Outcome::Git(g),
    };
    let full = parts
        .iter()
        .fold(std::path::PathBuf::from(&repo.path), |acc, s| acc.join(s));
    let Ok(buf) = std::fs::read(&full) else {
        return Outcome::Err(err(
            "file-missing",
            "File Not Found Locally",
            format!(
                "{} does not exist in your local working copy (it may be on another branch).",
                js_string(&p["path"])
            ),
            vec![],
        ));
    };
    if crate::git::parsers::looks_binary(&buf) {
        return Outcome::Err(err(
            "binary",
            "Binary File",
            "This file is binary and cannot be shown.",
            vec![],
        ));
    }
    let max = 1024 * 1024;
    let mut file = json!({
        "path": js_string(&p["path"]),
        "content": String::from_utf8_lossy(&buf[..buf.len().min(max)]),
        "truncated": buf.len() > max,
    });
    // The text has lost letters: good enough to show, never to save.
    if std::str::from_utf8(&buf).is_err() {
        file["notUtf8"] = json!(true);
    }
    Outcome::Ok(file)
}

// ------------------------------------------------------------------ gh:dispatch

/// `findDispatchedRun`: the run a dispatch started (GitHub takes a moment to create it).
async fn find_dispatched_run(
    c: &GitHubClient,
    base: &str,
    workflow: i64,
    r#ref: &str,
    since: i64,
) -> Value {
    for i in 0..8 {
        tokio::time::sleep(std::time::Duration::from_millis(if i == 0 {
            1200
        } else {
            1500
        }))
        .await;
        let res = c
            .get(
                &format!("{base}/actions/workflows/{workflow}/runs"),
                RequestOptions {
                    query: vec![
                        ("event", "workflow_dispatch".into()),
                        ("branch", r#ref.to_string()),
                        ("per_page", "5".into()),
                    ],
                    action: Some("find the new run"),
                    ..Default::default()
                },
            )
            .await
            .unwrap_or(json!({ "workflow_runs": [] }));
        let hit = list(res.get("workflow_runs")).into_iter().find(|x| {
            x["created_at"]
                .as_str()
                .and_then(crate::git::history::parse_iso_ms)
                .is_some_and(|t| t >= (since - 5000) as f64)
        });
        if let Some(h) = hit {
            return h.get("id").cloned().unwrap_or(Value::Null);
        }
    }
    Value::Null
}

pub async fn dispatch(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    try_out!(as_confirmed(c.p.get("confirmed")));
    let raw_inputs = match c.p.get("inputs") {
        None | Some(Value::Null) => json!({}),
        Some(v) => v.clone(),
    };
    let Some(obj) = raw_inputs.as_object() else {
        return Outcome::Err(Friendly::invalid("inputs must be an object"));
    };
    static NAME: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9_-]+$").unwrap());
    let mut inputs = Map::new();
    for (k, v) in obj {
        let name = try_out!(as_string(
            Some(&json!(k)),
            "input name",
            StrOpts {
                max: 100,
                pattern: Some(&NAME),
                ..Default::default()
            }
        ));
        let value = try_out!(as_string(
            Some(v),
            k,
            StrOpts {
                min: 0,
                max: 10_000,
                trim: false,
                ..Default::default()
            }
        ));
        inputs.insert(name, json!(value));
    }
    let r#ref = try_out!(as_branch_name(c.p.get("ref"), "branch"));
    let workflow = try_out!(as_num(c.p.get("workflowId"), "workflow"));
    let op = try_out!(
        super::github_ops::operation_client(
            env,
            &c.repo,
            &c.owner,
            &c.name,
            &c.api_base,
            &c.login,
            c.p.get("auth"),
            json!({ "actions": "write", "contents": "read" }),
            "run workflow"
        )
        .await
    );
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let base = repo_path(&c.owner, &c.name);
    let result = op
        .client
        .rest(
            "POST",
            &format!("{base}/actions/workflows/{workflow}/dispatches"),
            RequestOptions {
                body: Some(json!({ "ref": r#ref, "inputs": inputs })),
                action: Some("run the workflow"),
                ..Default::default()
            },
        )
        .await;
    let status = if result.is_ok() { "SUCCESS" } else { "FAILED" };
    record_operation(
        env,
        &c.repo,
        "Run workflow",
        status,
        format!("workflow {workflow} on {} using {}", r#ref, op.description),
    );
    let description = op.description.clone();
    op.cleanup(env).await;
    try_out!(result);
    // Reading the new run only needs the session.
    let run_id = find_dispatched_run(&c.client, &base, workflow, &r#ref, since).await;
    Outcome::Ok(json!({ "runId": run_id, "authDescription": description }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_gates() {
        let y = "on:\n  pull_request:\n    types: [labeled]\njobs:\n  a:\n    if: contains(github.event.pull_request.labels.*.name, 'ok') && !contains(github.event.pull_request.labels.*.name, 'no')\n    steps:\n      - uses: mheap/github-action-required-labels@v5\n        with:\n          labels: |\n            a, 'b'\n            ${{ x }}\n";
        let (req, block, reacts, on_pr) = parse_label_gate(y);
        assert_eq!(req, vec!["ok", "a", "b"]);
        assert_eq!(block, vec!["no"]);
        assert!(reacts && on_pr);
    }

    #[test]
    fn dispatch_forms() {
        assert!(parse_dispatch("on: [push, workflow_dispatch]\n").0);
        let (d, inputs) = parse_dispatch("on:\n  workflow_dispatch:\n    inputs:\n      level:\n        description: 'Lvl' # c\n        required: true\n        options:\n          - a\n      e:\n        options: [ x, 'y' ]\n");
        assert!(d);
        assert_eq!(inputs[0]["description"], "Lvl");
        assert_eq!(inputs[0]["options"], json!(["a"]));
        assert_eq!(inputs[1]["options"], json!(["x", "y"]));
        assert!(!parse_dispatch("on: push\n").0);
    }

    #[test]
    fn base36_and_logs() {
        assert_eq!(to_base36(35), "z");
        assert_eq!(to_base36(36 * 36 + 1), "101");
        assert_eq!(
            parse_gh_run_log("b\tSetup\tt1 a\nb\tSetup\tt2 b\nb\tTest\tt3\tc\nshort"),
            vec![
                ("Setup".to_string(), "t1 a\nt2 b".to_string()),
                ("Test".to_string(), "t3\tc".to_string())
            ]
        );
    }
}
