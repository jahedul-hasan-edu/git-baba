//! GPG keys on this computer (src/main/ipc/githubHandlers.ts `gh:localGpg*`, src/main/git/gpg.ts).

use super::common::{
    as_enum, as_line, as_object, as_string, log_operation, Friendly, Outcome, StrOpts,
};
use super::Env;
use serde_json::{json, Value};

macro_rules! try_out {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(f) => return Outcome::Err(f),
        }
    };
}

fn fail(code: &'static str, title: &str, message: impl Into<String>) -> Friendly {
    Friendly {
        code,
        title: title.into(),
        message: message.into(),
        ..Default::default()
    }
}

/// `need()`: the gpg binary, or the "install GnuPG" error.
async fn need(henv: &[(String, String)]) -> Result<String, Friendly> {
    match crate::signing::gpg_status(henv).await {
        Some((bin, _)) => Ok(bin),
        None => Err(fail(
            "gpg-missing",
            "GPG Not Found",
            "Install GnuPG (Gpg4win on Windows) to create and manage GPG keys on this computer.",
        )),
    }
}

async fn export(henv: &[(String, String)], key_id: &str) -> Result<String, Friendly> {
    let hex = regex::Regex::new(r"^[0-9A-Fa-f]{8,40}$").unwrap();
    if !hex.is_match(key_id) {
        return Err(fail("invalid-input", "Invalid Key", "Unknown key id."));
    }
    let bin = need(henv).await?;
    crate::signing::export_gpg_public_key(&bin, henv, key_id)
        .await
        .ok_or_else(|| {
            fail(
                "gpg-failed",
                "Export Failed",
                "gpg could not export the public key.",
            )
        })
}

pub async fn status(_payload: &Value, env: &Env) -> Outcome {
    let henv = super::ssh::home_env(env);
    let st = crate::signing::gpg_status(&henv).await;
    let keys = match &st {
        Some((bin, _)) => crate::signing::local_gpg_keys(bin, &henv).await,
        None => Vec::new(),
    };
    Outcome::Ok(json!({
        "available": st.is_some(),
        "version": st.as_ref().map(|s| s.1.clone()),
        "binary": st.as_ref().map(|s| s.0.clone()),
        "keys": keys,
    }))
}

pub async fn generate(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let name_re = regex::Regex::new(r"^[^<>()]+$").unwrap();
    let email_re = regex::Regex::new(r"^[^\s<>()@]+@[^\s<>()@]+\.[^\s<>()@]+$").unwrap();
    let name = try_out!(as_line(
        p.get("name"),
        "Name",
        StrOpts {
            max: 100,
            pattern: Some(&name_re),
            ..Default::default()
        }
    ));
    let email = try_out!(as_string(
        p.get("email"),
        "Email",
        StrOpts {
            max: 254,
            pattern: Some(&email_re),
            ..Default::default()
        }
    ));
    let empty = json!("");
    let pass = try_out!(as_string(
        Some(
            p.get("passphrase")
                .filter(|v| !v.is_null())
                .unwrap_or(&empty)
        ),
        "Passphrase",
        StrOpts {
            min: 0,
            max: 256,
            trim: false,
            ..Default::default()
        }
    ));
    if pass.contains('\r') || pass.contains('\n') {
        return Outcome::Err(Friendly::invalid(
            "The passphrase cannot contain line breaks",
        ));
    }
    let expiry = try_out!(as_enum(p.get("expiry"), "expiry", &["1y", "2y", "never"]));
    let henv = super::ssh::home_env(env);
    let bin = try_out!(need(&henv).await);
    let uid = format!("{name} <{email}>");
    let key = match crate::signing::generate_gpg_key(&bin, &henv, &uid, &pass, &expiry).await {
        Ok(k) => k,
        Err((title, message, technical)) => {
            let mut f = fail("gpg-failed", &title, message);
            if let Some(t) = technical {
                f.extra.insert("technical".into(), json!(t));
            }
            return Outcome::Err(f);
        }
    };
    let key_id = key["keyId"].as_str().unwrap_or("").to_string();
    log_operation(
        env,
        None,
        None,
        "Generate GPG key",
        "SUCCESS",
        format!("{key_id} for {email}"),
    );
    let fpr = key["fingerprint"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(&key_id)
        .to_string();
    let public_key = try_out!(export(&henv, &fpr).await);
    Outcome::Ok(json!({ "key": key, "publicKey": public_key }))
}

pub async fn export_key(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let key_id = try_out!(as_string(
        p.get("keyId"),
        "key",
        StrOpts {
            max: 40,
            ..Default::default()
        }
    ));
    let henv = super::ssh::home_env(env);
    Outcome::Ok(json!({ "publicKey": try_out!(export(&henv, &key_id).await) }))
}
