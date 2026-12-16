//! What the account behind a repository may do with it on GitHub (githubHandlers.ts `gh:access`,
//! `gh:prAccessDiagnose`): its role, and whether pull requests and Actions can be read with the
//! credential the app uses there. The app shows only what works; the reasons say what to grant.

use super::common::{Friendly, Outcome};
use super::github::{cli_status, host_of, repo_ctx, session_scopes, truthy};
use super::{accounts, Env};
use crate::github::client::{GitHubClient, RequestOptions};
use once_cell::sync::Lazy;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

macro_rules! try_ctx {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(o) => return o,
        }
    };
}

const ACCESS_TTL: Duration = Duration::from_secs(3 * 60);
static ACCESS: Lazy<Mutex<HashMap<String, (Instant, Value)>>> = Lazy::new(Default::default);

/// One probe: its status (0 when GitHub could not be reached) and body.
struct Probe {
    status: u16,
    data: Value,
}

async fn probe(c: &GitHubClient, path: &str, query: Vec<(&str, String)>, allow: &[u16]) -> Probe {
    match c
        .rest(
            "GET",
            path,
            RequestOptions {
                query,
                allow_status: allow.to_vec(),
                ..Default::default()
            },
        )
        .await
    {
        Ok(r) => Probe {
            status: r.status,
            data: r.data,
        },
        Err(_) => Probe {
            status: 0,
            data: json!({ "message": "GitHub could not be reached" }),
        },
    }
}

/// `admin ? 'admin' : maintain ? … : null` from a repository's `permissions`.
fn role_of(repo: &Value) -> Value {
    let p = &repo["permissions"];
    for (k, role) in [
        ("admin", "admin"),
        ("maintain", "maintain"),
        ("push", "write"),
        ("triage", "triage"),
        ("pull", "read"),
    ] {
        if truthy(&p[k]) {
            return json!(role);
        }
    }
    Value::Null
}

fn account_id(account: &Value) -> Option<&str> {
    account.get("id").and_then(Value::as_str)
}

pub async fn access(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let key = format!("{}|{}|{}", c.repo.id, c.login, c.via);
    let hit = ACCESS.lock().unwrap().get(&key).cloned();
    if let Some((at, data)) = hit {
        if at.elapsed() < ACCESS_TTL {
            let refresh = match payload.get("refresh") {
                None => false,
                Some(Value::Bool(b)) => *b,
                Some(_) => return Outcome::Err(Friendly::invalid("refresh must be true or false")),
            };
            if !refresh {
                return Outcome::Ok(data);
            }
        }
    }
    let base = format!("/repos/{}/{}", c.owner, c.name);
    let allow = [401, 403, 404, 409];
    // The same routes the features use: REST and GraphQL can be allowed differently for one token.
    let q = "query($o: String!, $n: String!) { repository(owner: $o, name: $n) { pullRequests(first: 1) { totalCount } } }";
    let pulls_path = format!("{base}/pulls");
    let runs_path = format!("{base}/actions/runs");
    let (repo_res, pulls, runs, gql_ok) = tokio::join!(
        probe(&c.client, &base, vec![], &allow),
        probe(
            &c.client,
            &pulls_path,
            vec![("per_page", "1".into())],
            &allow
        ),
        probe(
            &c.client,
            &runs_path,
            vec![("per_page", "1".into())],
            &allow
        ),
        async {
            match c
                .client
                .graphql(
                    q,
                    json!({ "o": c.owner, "n": c.name }),
                    Some("check access"),
                )
                .await
            {
                Ok(d) => truthy(&d["repository"]["pullRequests"]),
                Err(_) => false,
            }
        }
    );
    let role = role_of(&repo_res.data);
    let id = account_id(&c.account);
    let fine_grained =
        c.via == "token" && id.is_some() && session_scopes(id.unwrap_or("")).is_none();
    // Your role is what YOU may do; the token is what the APP may do for you.
    let method = id.map(|i| {
        accounts::account(env, i)
            .and_then(|a| a.get("method").filter(|m| !m.is_null()).cloned())
            .unwrap_or(json!("token"))
    });
    let role_text = match role.as_str() {
        Some(r) => format!("Your role is {}{}, but ", r[..1].to_uppercase(), &r[1..]),
        None => String::new(),
    };
    let login = &c.login;
    let why = |status: u16, feature: &str, grant: &str| -> String {
        if status == 0 {
            "GitHub could not be reached".into()
        } else if status == 404 && feature == "Actions" {
            "Actions is turned off for this repository".into()
        } else if status == 401 {
            format!("The sign-in of {login} has expired — sign in again")
        } else if c.via == "gh" {
            format!(
                "{role_text}the GitHub CLI login ({login}) may not read {} here",
                feature.to_lowercase()
            )
        } else if fine_grained {
            format!("{role_text}{login}'s fine-grained token lacks \"{grant}\" for this repository")
        } else if method == Some(json!("browser")) {
            format!("{role_text}the browser sign-in of {login} was not granted {} — sign in again and approve it", feature.to_lowercase())
        } else {
            format!(
                "{role_text}{login}'s token may not read {} (classic tokens need the \"repo\" scope{})",
                feature.to_lowercase(),
                if feature == "Actions" { " and \"workflow\"" } else { "" }
            )
        }
    };
    let pulls_v = if pulls.status == 200 || gql_ok {
        let mut m = Map::new();
        m.insert("ok".into(), json!(true));
        if !gql_ok {
            m.insert("why".into(), json!("Shown with fewer details: GitHub allows this token the REST API but not GraphQL for pull requests"));
        }
        Value::Object(m)
    } else {
        json!({ "ok": false, "why": why(pulls.status, "Pull requests", "Pull requests: Read") })
    };
    let actions_v = if runs.status == 200 {
        json!({ "ok": true })
    } else {
        json!({ "ok": false, "why": why(runs.status, "Actions", "Actions: Read") })
    };
    let data = json!({
        "login": c.login,
        "via": c.via,
        "role": role,
        "visible": repo_res.status == 200,
        "fineGrained": fine_grained,
        "pulls": pulls_v,
        "actions": actions_v,
        "checkedAt": crate::js::iso_now(),
    });
    ACCESS
        .lock()
        .unwrap()
        .insert(key, (Instant::now(), data.clone()));
    Outcome::Ok(data)
}

pub async fn pr_access_diagnose(payload: &Value, env: &Env) -> Outcome {
    let c = try_ctx!(repo_ctx(env, payload).await);
    let api_host = host_of(&c.api_base);
    let host = if api_host == "api.github.com" {
        "github.com".to_string()
    } else {
        api_host
    };
    let base = format!("/repos/{}/{}", c.owner, c.name);
    let allow = [401, 403, 404];
    let (repo_res, pulls, cli) = tokio::join!(
        probe(&c.client, &base, vec![], &allow),
        async {
            match c
                .client
                .rest(
                    "GET",
                    &format!("{base}/pulls"),
                    RequestOptions {
                        query: vec![("per_page", "1".into())],
                        allow_status: allow.to_vec(),
                        ..Default::default()
                    },
                )
                .await
            {
                Ok(r) => r.status == 200,
                Err(_) => false,
            }
        },
        cli_status(&c.repo.path, &host)
    );
    let owner_type = match repo_res.data["owner"]["type"].as_str() {
        Some(t @ ("Organization" | "User")) => json!(t),
        _ => Value::Null,
    };
    let fine = account_id(&c.account).is_some_and(|id| session_scopes(id).is_none());
    let repo_message = if repo_res.status == 200 {
        Value::Null
    } else {
        repo_res
            .data
            .get("message")
            .filter(|m| !m.is_null())
            .cloned()
            .unwrap_or(Value::Null)
    };
    Outcome::Ok(json!({
        "login": c.login,
        "host": host,
        "owner": c.owner,
        "name": c.name,
        "ownerType": owner_type,
        "tokenKind": if fine { "fine-grained" } else { "classic" },
        "repoStatus": repo_res.status,
        "repoMessage": repo_message,
        "role": role_of(&repo_res.data),
        "pullsReadable": pulls,
        "cli": cli,
    }))
}
