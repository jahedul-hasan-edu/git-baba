//! History channels from src/main/ipc/extraHandlers.ts: graph:log, graph:decorate,
//! graph:commit, graph:compare, graph:fileAt, graph:blame.
//! As in the original, the repository is looked up before the arguments of a GitService call
//! are checked (JS evaluates `graphGit(p)` before the call's arguments).

use super::common::{
    as_enum, as_int, as_object, as_optional_string, as_string, git, Friendly, Outcome, StrOpts,
};
use super::Env;
use crate::git::history::{HistoryError, HistoryQuery, OID_RE};
use crate::js;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::Value;

/// Branch, remote branch, tag or commit id.
static REF_RE: Lazy<Regex> = Lazy::new(|| {
    let ws = js::JS_SPACE_CLASS;
    Regex::new(&format!(r"^[^\-{ws}~^:?*\[\\][^{ws}~^:?*\[\\]*$")).unwrap()
});

pub(super) fn as_ref(v: Option<&Value>, name: &str) -> Result<String, Friendly> {
    as_string(
        v,
        name,
        StrOpts {
            max: 255,
            pattern: Some(&REF_RE),
            ..Default::default()
        },
    )
}

fn as_hash(v: Option<&Value>, name: &str) -> Result<String, Friendly> {
    as_string(
        v,
        name,
        StrOpts {
            max: 64,
            pattern: Some(&OID_RE),
            ..Default::default()
        },
    )
}

macro_rules! try_out {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(f) => return Outcome::Err(f),
        }
    };
}

pub(super) fn finish<T: serde::Serialize>(r: Result<T, HistoryError>) -> Outcome {
    match r {
        Ok(v) => Outcome::Ok(serde_json::to_value(v).expect("serializable")),
        Err(HistoryError::App(f)) => Outcome::Err(f),
        Err(HistoryError::Git(e)) => Outcome::Git(e),
    }
}

fn query(q: &serde_json::Map<String, Value>) -> Result<HistoryQuery, Friendly> {
    let opt_str = |k: &str, name: &str, max: usize| {
        as_optional_string(
            q.get(k),
            name,
            StrOpts {
                max,
                ..Default::default()
            },
        )
    };
    let scope = as_enum(
        q.get("scope"),
        "scope",
        &["current", "all", "remotes", "tags", "ref"],
    )?;
    let r#ref = opt_str("ref", "ref", 255)?;
    let author = opt_str("author", "author", 254)?;
    let since_days = match q.get("sinceDays") {
        None | Some(Value::Null) => None,
        v => Some(as_int(v, "sinceDays", 1, 36500)?),
    };
    let search = opt_str("search", "search", 200)?;
    let skip = match q.get("skip") {
        None => 0,
        v => as_int(v, "skip", 0, 10_000_000)?,
    };
    let limit = match q.get("limit") {
        None => 300,
        v => as_int(v, "limit", 1, 2000)?,
    };
    let decorate = match q.get("decorate") {
        None => true,
        Some(v) => v == &Value::Bool(true),
    };
    let worktrees = match q.get("worktrees") {
        None | Some(Value::Null) => None,
        v => Some(as_enum(v, "worktrees", &["only", "exclude"])?),
    };
    Ok(HistoryQuery {
        scope,
        r#ref,
        author,
        since_days,
        search,
        skip,
        limit,
        decorate,
        worktrees,
    })
}

pub async fn log(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let q = try_out!(p
        .get("query")
        .and_then(Value::as_object)
        .ok_or_else(|| Friendly::invalid("query must be an object")));
    let q = try_out!(query(q));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    finish(g.graph_log_decorated(&q).await)
}

pub async fn decorate(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let list = match p.get("hashes").and_then(Value::as_array) {
        Some(a) if a.len() <= 2000 => a,
        _ => {
            return Outcome::Err(Friendly {
                code: "invalid-input",
                title: "Invalid Request".into(),
                message: "Up to 2000 commits at a time.".into(),
                ..Default::default()
            })
        }
    };
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    let mut hashes = Vec::with_capacity(list.len());
    for (i, h) in list.iter().enumerate() {
        hashes.push(try_out!(as_hash(Some(h), &format!("commit {}", i + 1))));
    }
    finish(g.graph_decorate(&hashes).await)
}

pub async fn commit(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    let hash = try_out!(as_hash(p.get("hash"), "commit"));
    finish(g.commit_details(&hash).await)
}

pub async fn compare(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    // Commit ids, or branch / tag names (resolved to the commit they point at now).
    let mut ends = Vec::new();
    for key in ["from", "to"] {
        let r = try_out!(as_ref(p.get(key), key));
        if OID_RE.is_match(&r) {
            ends.push(r);
            continue;
        }
        match g.try_rev_parse(&format!("{r}^{{commit}}")).await {
            Some(oid) => ends.push(oid),
            None => {
                return Outcome::Err(Friendly {
                    code: "invalid-revision",
                    title: "Not Found".into(),
                    message: format!("{r} does not exist."),
                    ..Default::default()
                })
            }
        }
    }
    finish(g.compare_commits(&ends[0], &ends[1]).await)
}

pub async fn file_at(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    let hash = try_out!(as_hash(p.get("hash"), "commit"));
    let path = try_out!(as_string(
        p.get("path"),
        "path",
        StrOpts {
            trim: false,
            ..Default::default()
        }
    ));
    finish(g.file_at_commit(&hash, &path).await)
}

pub async fn blame(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let g = try_out!(git(&env.user_data, p.get("repoId")));
    let rev = try_out!(as_string(
        p.get("rev"),
        "revision",
        StrOpts {
            max: 255,
            ..Default::default()
        }
    ));
    let path = try_out!(as_string(
        p.get("path"),
        "path",
        StrOpts {
            trim: false,
            ..Default::default()
        }
    ));
    finish(g.blame(&rev, &path).await)
}
