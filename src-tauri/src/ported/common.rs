//! Shared pieces of ported channels: the error envelope, payload validation
//! (src/main/util/validate.ts) and repository lookup (AppContext.repo / .git).

use crate::git::service::GitService;
use serde_json::{json, Value};
use std::path::Path;

/// A FriendlyError, as `toFriendlyError` returns it for AppError / ValidationError.
#[derive(Default, Debug, Clone)]
pub struct Friendly {
    pub code: &'static str,
    pub title: String,
    pub message: String,
    pub actions: Vec<&'static str>,
    /// Further fields of the error (`switchAccount`, `pushRules`, `technical`…).
    pub extra: serde_json::Map<String, Value>,
}

impl Friendly {
    pub fn invalid(message: impl Into<String>) -> Self {
        Friendly {
            code: "invalid-input",
            title: "Invalid Input".into(),
            message: message.into(),
            ..Default::default()
        }
    }

    pub fn to_json(&self) -> Value {
        let mut v = json!({ "code": self.code, "title": self.title, "message": self.message, "reasons": [], "actions": self.actions });
        for (k, x) in &self.extra {
            v[k] = x.clone();
        }
        v
    }
}

/// What a ported handler returns. `Git` is a failed git command, explained the way
/// `toFriendlyError` does (git/errors.rs). `Fallback` sends the call to the original instead.
pub enum Outcome {
    Ok(Value),
    /// The handler returned `undefined`: `{ ok: true }` with no `data`.
    Done,
    Err(Friendly),
    Git(crate::git::runner::GitError),
    /// A finished error value (a mapped git error with the handler's own message).
    Error(Value),
    Fallback,
}

impl From<Result<Value, Friendly>> for Outcome {
    fn from(r: Result<Value, Friendly>) -> Self {
        match r {
            Ok(v) => Outcome::Ok(v),
            Err(e) => Outcome::Err(e),
        }
    }
}

pub fn as_object(v: &Value) -> Result<&serde_json::Map<String, Value>, Friendly> {
    v.as_object()
        .ok_or_else(|| Friendly::invalid("payload must be an object"))
}

/// `asId`: a trimmed string of 8–64 characters from [A-Za-z0-9_-].
pub fn as_id(v: Option<&Value>, name: &str) -> Result<String, Friendly> {
    let s = v
        .and_then(Value::as_str)
        .ok_or_else(|| Friendly::invalid(format!("{name} must be a string")))?;
    let t = crate::js::trim(s);
    if t.is_empty() {
        return Err(Friendly::invalid(format!("{name} is required")));
    }
    let ok = (8..=64).contains(&t.len())
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if !ok {
        return Err(Friendly::invalid(if t.encode_utf16().count() > 64 {
            format!("{name} is too long")
        } else {
            format!("{name} has an invalid format")
        }));
    }
    Ok(t.to_string())
}

/// `asInt(value, name, min, max)`.
pub fn as_int(v: Option<&Value>, name: &str, min: i64, max: i64) -> Result<i64, Friendly> {
    let n = v
        .and_then(Value::as_f64)
        .filter(|n| n.fract() == 0.0 && *n >= min as f64 && *n <= max as f64);
    n.map(|n| n as i64).ok_or_else(|| {
        Friendly::invalid(format!("{name} must be an integer between {min} and {max}"))
    })
}

pub struct Repo {
    pub id: String,
    pub name: Option<String>,
    pub path: String,
    pub run_hooks: bool,
    /// The record's `settings` as stored.
    pub settings: Value,
}

/// `ctx.repo(repoId)`: reads repositories.json fresh (the sidecar writes it atomically).
pub fn repo(user_data: &Path, repo_id: Option<&Value>) -> Result<Repo, Friendly> {
    let id = as_id(repo_id, "repoId")?;
    let file: Value = std::fs::read_to_string(user_data.join("repositories.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    let found = file["repos"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|r| r["id"].as_str() == Some(id.as_str()));
    let Some(r) = found else {
        return Err(Friendly {
            code: "unknown-repo",
            title: "Repository Not Found".into(),
            message: "This repository is no longer in the app.".into(),
            ..Default::default()
        });
    };
    Ok(Repo {
        id: id.clone(),
        name: r["name"].as_str().map(str::to_string),
        path: r["path"].as_str().unwrap_or("").to_string(),
        run_hooks: r["settings"]["runHooks"].as_bool().unwrap_or(false),
        settings: r["settings"].clone(),
    })
}

/// `ctx.git(repoId)`: the repository, which must still exist on disk.
pub fn git(user_data: &Path, repo_id: Option<&Value>) -> Result<GitService, Friendly> {
    git_repo(user_data, repo_id).map(|(_, g)| g)
}

/// `const { repo, git } = ctx.git(repoId)`.
pub fn git_repo(user_data: &Path, repo_id: Option<&Value>) -> Result<(Repo, GitService), Friendly> {
    let r = repo(user_data, repo_id)?;
    if !Path::new(&r.path).exists() {
        return Err(Friendly {
            code: "repo-missing",
            title: "Repository Folder Missing".into(),
            message: format!(
                "The folder {} no longer exists. It may have been moved or deleted. Remove it from the app or add it again.",
                r.path
            ),
            ..Default::default()
        });
    }
    let g = GitService::new(r.path.clone(), r.run_hooks);
    Ok((r, g))
}

/// Options of `asString` (src/main/util/validate.ts).
pub struct StrOpts<'a> {
    pub min: usize,
    pub max: usize,
    pub pattern: Option<&'a regex::Regex>,
    pub trim: bool,
}

impl Default for StrOpts<'_> {
    fn default() -> Self {
        StrOpts {
            min: 1,
            max: 4096,
            pattern: None,
            trim: true,
        }
    }
}

/// `asString(value, name, opts)`: lengths count UTF-16 units, as in JS.
pub fn as_string(v: Option<&Value>, name: &str, o: StrOpts) -> Result<String, Friendly> {
    let s = v
        .and_then(Value::as_str)
        .ok_or_else(|| Friendly::invalid(format!("{name} must be a string")))?;
    let s = if o.trim { crate::js::trim(s) } else { s };
    let len = s.encode_utf16().count();
    if len < o.min {
        return Err(Friendly::invalid(format!("{name} is required")));
    }
    if len > o.max {
        return Err(Friendly::invalid(format!("{name} is too long")));
    }
    if s.contains('\0') {
        return Err(Friendly::invalid(format!(
            "{name} contains invalid characters"
        )));
    }
    if o.pattern.is_some_and(|p| !p.is_match(s)) {
        return Err(Friendly::invalid(format!("{name} has an invalid format")));
    }
    Ok(s.to_string())
}

/// `asOptionalString`: undefined, null and "" are "not given".
pub fn as_optional_string(
    v: Option<&Value>,
    name: &str,
    o: StrOpts,
) -> Result<Option<String>, Friendly> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.is_empty() => Ok(None),
        some => as_string(some, name, o).map(Some),
    }
}

/// `asEnum`.
pub fn as_enum(v: Option<&Value>, name: &str, allowed: &[&str]) -> Result<String, Friendly> {
    match v.and_then(Value::as_str) {
        Some(s) if allowed.contains(&s) => Ok(s.to_string()),
        _ => Err(Friendly::invalid(format!(
            "{name} must be one of: {}",
            allowed.join(", ")
        ))),
    }
}

/// `asStringArray(value, name, maxItems)`: every item a string (untrimmed, at most 4096 long).
pub fn as_string_array(
    v: Option<&Value>,
    name: &str,
    max_items: usize,
) -> Result<Vec<String>, Friendly> {
    let a = v
        .and_then(Value::as_array)
        .ok_or_else(|| Friendly::invalid(format!("{name} must be a list")))?;
    if a.len() > max_items {
        return Err(Friendly::invalid(format!("{name} has too many items")));
    }
    a.iter()
        .enumerate()
        .map(|(i, x)| {
            as_string(
                Some(x),
                &format!("{name}[{i}]"),
                StrOpts {
                    trim: false,
                    ..Default::default()
                },
            )
        })
        .collect()
}

/// JS truthiness of a JSON value (`undefined` is `None`).
pub fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// `ctx.recordOperation(repo, operation, status, summary)`.
pub fn record_operation(
    env: &super::Env,
    repo: &Repo,
    operation: &str,
    status: &str,
    summary: String,
) {
    log_operation(
        env,
        Some(&repo.id),
        repo.name.as_deref(),
        operation,
        status,
        summary,
    );
}

/// `ctx.recordOperation`: the history entry (Rust owns history.json), and the operation sent to the
/// sidecar, which still keeps the repository's last operation.
pub fn log_operation(
    env: &super::Env,
    repo_id: Option<&str>,
    repo_name: Option<&str>,
    operation: &str,
    status: &str,
    summary: String,
) {
    crate::stores::history::add(&env.user_data, repo_name, operation, status, &summary);
    if let Some(id) = repo_id {
        crate::stores::repos::set_last_operation(&env.user_data, id, operation, status);
    }
    if let Some(tx) = &env.op_log {
        let _ = tx.send(json!({
            "repoId": repo_id, "repoName": repo_name, "operation": operation, "status": status, "summary": summary,
        }));
    }
}

/// `asConfirmed(value)` (src/main/ipc/authInput.ts).
pub fn as_confirmed(v: Option<&Value>) -> Result<(), Friendly> {
    match v {
        Some(Value::Bool(true)) => Ok(()),
        Some(Value::Bool(false)) => Err(Friendly::invalid(
            "This action requires explicit confirmation",
        )),
        _ => Err(Friendly::invalid("confirmed must be true or false")),
    }
}

/// `new Date().toISOString().replace(/[:.]/g, '-')`: the original's backup folder stamp.
pub fn backup_stamp() -> String {
    crate::git::service::iso_millis(std::time::SystemTime::now()).replace([':', '.'], "-")
}

/// `asBoolean(value, name)`.
pub fn as_boolean(v: Option<&Value>, name: &str) -> Result<bool, Friendly> {
    v.and_then(Value::as_bool)
        .ok_or_else(|| Friendly::invalid(format!("{name} must be true or false")))
}

/// `asLine(value, name, opts)`: a single-line string without control characters.
pub fn as_line(v: Option<&Value>, name: &str, o: StrOpts) -> Result<String, Friendly> {
    let s = as_string(v, name, o)?;
    let control = s
        .chars()
        .any(|c| matches!(c, '\u{0}'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{7f}' | '\r' | '\n'));
    if control {
        return Err(Friendly::invalid(format!("{name} must be a single line")));
    }
    Ok(s)
}

/// `asBranchName(value, name)`.
pub fn as_branch_name(v: Option<&Value>, name: &str) -> Result<String, Friendly> {
    let s = as_line(
        v,
        name,
        StrOpts {
            max: 255,
            ..Default::default()
        },
    )?;
    if !crate::git::branches::is_valid_branch_name(&s) {
        return Err(Friendly::invalid(format!(
            "\"{s}\" is not a valid branch name"
        )));
    }
    Ok(s)
}

/// A plain `Error` a handler threw, as `toFriendlyError` shows it: "<Operation> Failed".
pub fn unexpected(channel: &str, technical: &str) -> Friendly {
    let mut f = Friendly {
        code: "unexpected",
        title: format!("{} Failed", crate::git::errors::operation_name(channel)),
        message: "Something unexpected went wrong.".into(),
        actions: vec!["retry"],
        ..Default::default()
    };
    f.extra.insert(
        "technical".into(),
        json!(crate::redact::redact_secrets(technical, &[])),
    );
    f
}

/// `fs.realpathSync.native`: the canonical path, without Windows' `\\?\` verbatim prefix.
pub fn real_path(p: &str) -> Option<String> {
    let c = std::fs::canonicalize(p).ok()?.display().to_string();
    Some(match c.strip_prefix(r"\\?\UNC\") {
        Some(rest) => format!(r"\\{rest}"),
        None => c.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(c),
    })
}

/// `asObject(value, name)`.
pub fn as_object_named<'a>(
    v: Option<&'a Value>,
    name: &str,
) -> Result<&'a serde_json::Map<String, Value>, Friendly> {
    v.and_then(Value::as_object)
        .ok_or_else(|| Friendly::invalid(format!("{name} must be an object")))
}
