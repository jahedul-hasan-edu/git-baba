//! The account and session channels (src/main/ipc/extraHandlers.ts `accounts:*`,
//! githubHandlers.ts `session:*`). Rust owns accounts.json and the saved sign-ins; the sidecar's
//! own session for an account is ended through the bridge when Rust ends one.

use super::accounts;
use super::common::{
    as_confirmed, as_id, as_line, as_object, as_string, log_operation, Outcome, StrOpts,
};
use super::github::DEFAULT_API_BASE;
use super::github::{
    clear_metadata_for, end_session, ensure_session, forget_secret, has_secret, save_secret,
    session_status, start_session,
};
use super::github_ops::{authenticate_account, parse_account_credential};
use super::Env;
use crate::github::service::Service;
use serde_json::{json, Value};

macro_rules! tri {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(e) => return Outcome::Err(e),
        }
    };
}

/// `accountsState()`.
pub(super) fn state(env: &Env) -> Value {
    let active = accounts::active_id(env);
    let list: Vec<Value> = accounts::all(env)
        .into_iter()
        .map(|mut a| {
            let id = a["id"].as_str().unwrap_or("").to_string();
            a["active"] = json!(Some(id.as_str()) == active.as_deref());
            a["remembered"] = json!(!id.is_empty() && has_secret(env, &id));
            a
        })
        .collect();
    json!({
        "accounts": list,
        "activeAccountId": active,
        "signedOut": accounts::signed_out_list(env),
        "encryptionAvailable": env.encryption_available,
    })
}

/// `describeScopes(scopes)`.
pub(super) fn describe_scopes(scopes: &Option<Vec<String>>) -> String {
    match scopes {
        None => "fine-grained token (permissions are checked by GitHub when used)".into(),
        Some(s) if s.is_empty() => "classic token without scopes".into(),
        Some(s) => format!("classic token — scopes: {}", s.join(", ")),
    }
}

fn login_of(env: &Env, id: &str) -> Option<String> {
    accounts::account(env, id).and_then(|a| a["login"].as_str().map(str::to_string))
}

fn record(env: &Env, operation: &str, summary: String) {
    log_operation(env, None, None, operation, "SUCCESS", summary);
}

pub async fn list(_p: &Value, env: &Env) -> Outcome {
    Outcome::Ok(state(env))
}

pub async fn add(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let token = tri!(as_string(
        p.get("token"),
        "Token",
        StrOpts {
            max: 512,
            ..Default::default()
        }
    ));
    let remember = env.encryption_available;
    let api_base = if super::common::truthy(p.get("apiBaseUrl")) {
        let raw = tri!(as_line(
            p.get("apiBaseUrl"),
            "API URL",
            StrOpts {
                max: 300,
                ..Default::default()
            }
        ));
        Some(tri!(super::repos::validate_api_base_url(&raw)))
    } else {
        None
    };
    // `verifyToken`
    if token.is_empty()
        || token.chars().any(char::is_whitespace)
        || token.encode_utf16().count() > 512
    {
        return Outcome::Err(super::github::err(
            "auth-input",
            "Authentication Required",
            "Enter a valid GitHub token.",
            vec!["review-auth"],
        ));
    }
    let base = api_base
        .clone()
        .unwrap_or_else(|| DEFAULT_API_BASE.to_string());
    let gh = Service::new(&base, env.github_ca.as_deref());
    let (login, name, scopes) = tri!(gh.authenticated_user(&token).await);
    let orgs = gh.user_orgs(&token).await;
    let account = accounts::upsert(
        env,
        &login,
        &name,
        &json!(orgs),
        api_base.as_deref(),
        "token",
    );
    let id = account["id"].as_str().unwrap_or("").to_string();
    if remember {
        save_secret(env, &id, &token);
    }
    // Signed in now, so GitHub features work without asking for the token again.
    start_session(&id, &login, &base, &token, scopes.clone());
    record(
        env,
        "Add GitHub account",
        format!(
            "{}{}",
            account["login"].as_str().unwrap_or(""),
            if remember {
                " (credential remembered in OS keychain)"
            } else {
                " (credential not stored)"
            }
        ),
    );
    let st = state(env);
    let found = st["accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|a| a["id"].as_str() == Some(id.as_str()))
        .cloned()
        .unwrap_or(Value::Null);
    Outcome::Ok(json!({ "state": st, "account": found, "scopes": describe_scopes(&scopes) }))
}

pub async fn authenticate(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let credential = tri!(parse_account_credential(p.get("credential")));
    let auth = tri!(authenticate_account(env, &credential).await);
    record(env, "Authenticate account", auth.login.clone());
    Outcome::Ok(json!({
        "state": state(env),
        "verified": auth.verified,
        "scopes": describe_scopes(&auth.scopes),
    }))
}

pub async fn set_active(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let id = match p.get("accountId") {
        Some(Value::Null) => None,
        v => Some(tri!(as_id(v, "accountId"))),
    };
    if !accounts::set_active(env, id.as_deref()) {
        return Outcome::Err(super::common::unexpected(
            "accounts:setActive",
            "Unknown account",
        ));
    }
    // The notification feed follows the active account: check it right away.
    let e = env.clone();
    tokio::spawn(async move {
        let _ = Box::pin(super::notify::refresh(&Value::Null, &e)).await;
    });
    Outcome::Ok(state(env))
}

pub async fn remove(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    tri!(as_confirmed(p.get("confirmed")));
    let id = tri!(as_id(p.get("accountId"), "accountId"));
    let login = login_of(env, &id);
    end_session(env, &id).await;
    forget_secret(env, &id);
    accounts::remove(env, &id);
    record(
        env,
        "Remove GitHub account",
        format!(
            "{} removed from the app (repositories untouched)",
            login.unwrap_or_else(|| id.clone())
        ),
    );
    Outcome::Ok(state(env))
}

pub async fn sign_out(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let id = tri!(as_id(p.get("accountId"), "accountId"));
    let Some(login) = login_of(env, &id) else {
        return Outcome::Err(super::github::err(
            "unknown-account",
            "Account Not Found",
            "That account is no longer in the app.",
            vec![],
        ));
    };
    end_session(env, &id).await;
    forget_secret(env, &id);
    accounts::remove(env, &id);
    record(
        env,
        "Sign out",
        format!("{login} signed out and taken out of the account menu (repositories untouched)"),
    );
    Outcome::Ok(state(env))
}

pub async fn forget_credential(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let id = tri!(as_id(p.get("accountId"), "accountId"));
    forget_secret(env, &id);
    record(
        env,
        "Forget account credential",
        login_of(env, &id).unwrap_or_else(|| id.clone()),
    );
    Outcome::Ok(state(env))
}

// ------------------------------------------------------------------ session:*

pub async fn session_status_channel(payload: &Value, env: &Env) -> Outcome {
    let truthy = super::common::truthy(Some(payload));
    let p = if truthy {
        tri!(as_object(payload)).clone()
    } else {
        Default::default()
    };
    let id = if super::common::truthy(p.get("accountId")) {
        Some(tri!(as_id(p.get("accountId"), "accountId")))
    } else {
        accounts::active_id(env)
    };
    let Some(id) = id else {
        return Outcome::Ok(Value::Null);
    };
    // Restore a saved sign-in; a rejected one is dropped and reported as signed out.
    let _ = ensure_session(env, &id).await;
    Outcome::Ok(session_status(env, &id))
}

pub async fn session_sign_in(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let credential = tri!(parse_account_credential(p.get("credential")));
    let auth = tri!(authenticate_account(env, &credential).await);
    end_session(env, &credential.account_id).await;
    start_session(
        &credential.account_id,
        &auth.login,
        &auth.api_base,
        &auth.token,
        auth.scopes.clone(),
    );
    let status = session_status(env, &credential.account_id);
    record(
        env,
        "Sign in",
        format!(
            "{} (session kept in memory only)",
            status["login"].as_str().unwrap_or("")
        ),
    );
    Outcome::Ok(status)
}

pub async fn session_sign_out(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let id = tri!(as_id(p.get("accountId"), "accountId"));
    end_session(env, &id).await;
    forget_secret(env, &id);
    let login = login_of(env, &id);
    clear_metadata_for(login.as_deref().unwrap_or(""));
    record(env, "Sign out", login.unwrap_or_else(|| id.clone()));
    Outcome::Ok(session_status(env, &id))
}
