//! SSH keys and commit signing (src/main/ipc/branchHandlers.ts `ssh:*`, handlers.ts
//! `ssh:matchPublicKey`). The file dialogs (`ssh:pickKeyFile`, `ssh:loadPublicKeyFile`) stay with
//! the original until the dialog unit is ported.

use super::common::{
    as_boolean, as_confirmed, as_enum, as_line, as_object, as_string, git_repo, record_operation,
    truthy, Friendly, Outcome, Repo, StrOpts,
};
use super::Env;
use crate::ssh_key::{self, basename, join, KeyError, LocalKey, ParsedPublicKey, PublicKeyError};
use serde_json::{json, Value};
use std::path::Path;

macro_rules! try_out {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(f) => return Outcome::Err(f),
        }
    };
}

fn err(
    code: &'static str,
    title: &str,
    message: impl Into<String>,
    actions: Vec<&'static str>,
) -> Friendly {
    Friendly {
        code,
        title: title.into(),
        message: message.into(),
        actions,
        ..Default::default()
    }
}

/// The environment of every program started here: the gate's fixture home, else nothing extra.
pub(super) fn home_env(env: &Env) -> Vec<(String, String)> {
    let Some(h) = &env.home else {
        return Vec::new();
    };
    let h = h.to_string_lossy().into_owned();
    vec![
        ("HOME".into(), h.clone()),
        ("USERPROFILE".into(), h.clone()),
        ("GIT_CONFIG_GLOBAL".into(), join(&h, ".gitconfig")),
        ("GNUPGHOME".into(), join(&h, ".gnupg")),
    ]
}

/// `sshDirectory()`: ~/.ssh.
fn ssh_directory(env: &Env) -> String {
    let home = env
        .home
        .as_ref()
        .map(|h| h.to_string_lossy().into_owned())
        .unwrap_or_else(ssh_key::real_home);
    join(&home, ".ssh")
}

/// `inspectSshKey`'s errors.
pub(super) fn key_error(e: KeyError, file: &str) -> Friendly {
    const NOT_A_KEY: &str =
        "Choose your private key file (for example ~/.ssh/id_ed25519), not the .pub file.";
    match e {
        KeyError::Missing => err(
            "ssh-key-missing",
            "SSH Key Not Found",
            format!("The SSH key file {file} does not exist anymore. Choose it again."),
            vec!["review-auth"],
        ),
        KeyError::NotAKey => err("ssh-key-invalid", "Not an SSH Private Key", NOT_A_KEY, vec![]),
        KeyError::Putty => err(
            "ssh-key-putty",
            "PuTTY Key Not Supported",
            "This is a PuTTY (.ppk) key. Export it in PuTTYgen via Conversions → Export OpenSSH key, then choose the exported file.",
            vec![],
        ),
        KeyError::Damaged => err(
            "ssh-key-invalid",
            "Invalid SSH Key",
            "The SSH key file is damaged or in an unknown format.",
            vec![],
        ),
    }
}

/// `parsePublicKey`'s errors.
fn public_key_error(e: PublicKeyError) -> Friendly {
    match e {
        PublicKeyError::Invalid => err(
            "ssh-public-key-invalid",
            "Invalid Public Key",
            "Paste a public key line such as \"ssh-ed25519 AAAAC3Nz… you@example.com\", or load your .pub file.",
            vec!["review-auth"],
        ),
        PublicKeyError::PrivatePasted => err(
            "ssh-private-pasted",
            "This Is a Private Key",
            "Never paste a private key. Paste the public key (the contents of the .pub file) instead.",
            vec![],
        ),
    }
}

/// `ctx.vault.put('ssh-key-path', path, 8h)`: the renderer only ever gets a handle. The vault is
/// the original's while it holds the sign-ins; without it (the gate), Rust's own.
async fn vault_ssh_key_path(env: &Env, path: &str) -> Result<String, Friendly> {
    const TTL_MS: u64 = 8 * 60 * 60_000;
    if env.bridge.is_some() {
        let v = super::auth::ask(
            env,
            json!({ "op": "vaultPut", "kind": "ssh-key-path", "value": path, "ttlMs": TTL_MS }),
        )
        .await?;
        return Ok(v["handle"].as_str().unwrap_or("").to_string());
    }
    Ok(super::vault::put(
        "ssh-key-path",
        path,
        std::time::Duration::from_millis(TTL_MS),
    ))
}

/// `matchResult(pub, keyPath)`.
async fn match_result(
    env: &Env,
    p: &ParsedPublicKey,
    key_path: Option<&str>,
) -> Result<Value, Friendly> {
    let mut out = json!({
        "type": p.key_type, "fingerprint": p.fingerprint, "comment": p.comment,
        "match": null, "searched": ssh_directory(env),
    });
    let Some(k) = key_path else {
        return Ok(out);
    };
    let d = ssh_key::inspect_checked(Path::new(k)).map_err(|e| key_error(e, k))?;
    let handle = vault_ssh_key_path(env, k).await?;
    out["match"] = json!({
        "handle": handle, "path": k, "fileName": basename(k), "encrypted": d.encrypted,
        "fingerprint": d.fingerprint.unwrap_or_else(|| p.fingerprint.clone()),
    });
    Ok(out)
}

/// `localKeyFor(raw)`: a .pub path from the renderer is only accepted when ssh:listKeys lists it.
fn local_key_for(env: &Env, raw: Option<&Value>) -> Result<LocalKey, Friendly> {
    let pub_path = as_string(
        raw,
        "key",
        StrOpts {
            max: 1024,
            ..Default::default()
        },
    )?;
    let resolve = |p: &str| {
        std::path::absolute(p)
            .map(|a| a.to_string_lossy().to_lowercase())
            .unwrap_or_else(|_| p.to_lowercase())
    };
    let want = resolve(&pub_path);
    let dir = ssh_directory(env);
    ssh_key::list_local_public_keys(&dir)
        .into_iter()
        .find(|k| resolve(&k.pub_path) == want)
        .ok_or_else(|| {
            err(
                "ssh-key-missing",
                "SSH Key Not Found",
                format!(
                    "{} is no longer in {dir}. Refresh the list.",
                    basename(&pub_path)
                ),
                vec![],
            )
        })
}

/// `activeSshHost()`: the SSH host of the active account (github.com unless it is a GitHub
/// Enterprise Server account).
fn active_ssh_host(env: &Env) -> Result<String, crate::git::runner::GitError> {
    let base =
        super::accounts::active_api_base(env).unwrap_or_else(|| "https://api.github.com".into());
    let host = url::Url::parse(&base)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .ok_or_else(|| crate::git::runner::GitError::unexpected("Invalid URL"))?;
    Ok(if host == "api.github.com" {
        "github.com".into()
    } else {
        host
    })
}

/// `ctx.repos.updateSettings(repo.id, { sshKeyPath })` (Rust owns repositories.json).
async fn set_ssh_key_path(env: &Env, repo: &Repo, key_path: &str) -> Result<(), Friendly> {
    match crate::stores::repos::update_settings(
        &env.user_data,
        &repo.id,
        &[("sshKeyPath", Some(json!(key_path)))],
    ) {
        Some(_) => Ok(()),
        None => Err(err(
            "unexpected",
            "Use SSH Key Failed",
            "Unknown repository".to_string(),
            vec![],
        )),
    }
}

/// `ctx.recordOperation(null, …)`: an operation that belongs to no repository.
fn record_global(env: &Env, operation: &str, summary: String) {
    super::common::log_operation(env, None, None, operation, "SUCCESS", summary);
}

/// `p.passphrase ?? ''` as a passphrase.
fn passphrase(p: &serde_json::Map<String, Value>) -> Result<String, Friendly> {
    let v = p
        .get("passphrase")
        .filter(|v| !v.is_null())
        .cloned()
        .unwrap_or(json!(""));
    as_string(
        Some(&v),
        "Passphrase",
        StrOpts {
            min: 0,
            max: 1024,
            trim: false,
            ..Default::default()
        },
    )
}

pub async fn list_keys(_payload: &Value, env: &Env) -> Outcome {
    let directory = ssh_directory(env);
    let mut keys = Vec::new();
    for k in ssh_key::list_local_public_keys(&directory) {
        let mut m = try_out!(match_result(env, &k.parsed, k.private_path.as_deref()).await);
        m["publicKey"] = json!(k.public_key);
        m["pubPath"] = json!(k.pub_path);
        keys.push(m);
    }
    Outcome::Ok(json!({ "directory": directory, "keys": keys }))
}

pub async fn match_public_key(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let text = try_out!(as_string(
        p.get("publicKey"),
        "Public key",
        StrOpts {
            max: 16_384,
            ..Default::default()
        }
    ));
    let parsed = try_out!(ssh_key::parse_public_key(&text).map_err(public_key_error));
    let found = ssh_key::find_private_key_for(&parsed.fingerprint, None, &ssh_directory(env));
    Outcome::Ok(try_out!(match_result(env, &parsed, found.as_deref()).await))
}

pub async fn use_for_repo(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let (repo, g) = try_out!(git_repo(&env.user_data, p.get("repoId")));
    let key = try_out!(local_key_for(env, p.get("pubPath")));
    let Some(private) = key.private_path.clone() else {
        return Outcome::Err(err(
            "ssh-key-missing",
            "Private Key Not Found",
            format!(
                "No private key was found next to {}.",
                basename(&key.pub_path)
            ),
            vec![],
        ));
    };
    try_out!(set_ssh_key_path(env, &repo, &private).await);
    // SSH needs an SSH remote: a GitHub HTTPS origin becomes git@host:owner/repo.git.
    let remotes = match g.remotes().await {
        Ok(r) => r,
        Err(e) => return Outcome::Git(e),
    };
    if let Some(origin) = remotes.iter().find(|r| r.name == "origin") {
        if let Some(parsed) =
            crate::git::remote_url::parse_remote_url(&origin.fetch_url, &["github.com"])
        {
            if let (true, Some(h), Some(o), Some(r)) = (
                parsed.protocol == "https",
                parsed.host.filter(|s| !s.is_empty()),
                parsed.owner.filter(|s| !s.is_empty()),
                parsed.repo.filter(|s| !s.is_empty()),
            ) {
                if let Err(e) = g
                    .set_remote("origin", &format!("git@{h}:{o}/{r}.git"))
                    .await
                {
                    return match e {
                        crate::git::history::HistoryError::App(f) => Outcome::Err(f),
                        crate::git::history::HistoryError::Git(e) => Outcome::Git(e),
                    };
                }
            }
        }
    }
    record_operation(env, &repo, "Use SSH key", "SUCCESS", basename(&private));
    Outcome::Done
}

pub async fn generate_key(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let key_type = try_out!(as_enum(
        p.get("type"),
        "key type",
        &["ed25519", "rsa", "ecdsa"]
    ));
    let name_re = regex::Regex::new(r"^[A-Za-z0-9._-]+$").unwrap();
    let file_name = try_out!(as_string(
        p.get("fileName"),
        "File name",
        StrOpts {
            max: 64,
            pattern: Some(&name_re),
            ..Default::default()
        }
    ));
    let reserved = regex::Regex::new(r"^(known_hosts|config|authorized_keys)").unwrap();
    if file_name.ends_with(".pub") || file_name.starts_with('.') || reserved.is_match(&file_name) {
        return Outcome::Err(err(
            "invalid-input",
            "Invalid File Name",
            "Choose a file name such as id_ed25519_work (without .pub).",
            vec![],
        ));
    }
    let comment = if truthy(p.get("comment")) {
        try_out!(as_line(
            p.get("comment"),
            "Comment",
            StrOpts {
                max: 200,
                ..Default::default()
            }
        ))
    } else {
        String::new()
    };
    let pass = try_out!(passphrase(p));
    if !pass.is_empty() && pass.encode_utf16().count() < 5 {
        return Outcome::Err(err(
            "invalid-input",
            "Passphrase Too Short",
            "Use at least 5 characters, or leave the passphrase empty.",
            vec![],
        ));
    }
    let file = join(&ssh_directory(env), &file_name);
    if let Err(e) = ssh_key::generate(&key_type, &file, &comment, &pass, &home_env(env)).await {
        return Outcome::Err(match e {
            ssh_key::GenerateError::Exists => err(
                "ssh-key-exists",
                "Key File Already Exists",
                format!("{} already exists. Choose another file name — existing keys are never overwritten.", basename(&file)),
                vec![],
            ),
            ssh_key::GenerateError::Failed(detail) => {
                let mut f = err("ssh-keygen-failed", "Could Not Generate the Key", "ssh-keygen did not create the key.", vec![]);
                f.extra.insert("technical".into(), json!(detail));
                f
            }
        });
    }
    let text = match std::fs::read(format!("{file}.pub")) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(e) => return Outcome::Git(crate::git::runner::GitError::unexpected(e.to_string())),
    };
    let trimmed = crate::js::trim(&text);
    let first = trimmed.split('\n').next().unwrap_or("");
    let public_key = first.strip_suffix('\r').unwrap_or(first).to_string();
    record_global(
        env,
        "Generate SSH key",
        format!(
            "{key_type} key {file}{}",
            if pass.is_empty() {
                " (no passphrase)"
            } else {
                " (passphrase protected)"
            }
        ),
    );
    let parsed = try_out!(ssh_key::parse_public_key(&public_key).map_err(public_key_error));
    let mut m = try_out!(match_result(env, &parsed, Some(&file)).await);
    m["publicKey"] = json!(public_key);
    m["pubPath"] = json!(format!("{file}.pub"));
    Outcome::Ok(m)
}

pub async fn test_connection(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    let key = try_out!(local_key_for(env, p.get("pubPath")));
    let Some(private) = key.private_path.clone() else {
        return Outcome::Err(err(
            "ssh-key-missing",
            "Private Key Missing",
            format!("{} has no matching private key next to it, so it cannot be tested from this computer.", basename(&key.pub_path)),
            vec![],
        ));
    };
    let pass = try_out!(passphrase(p));
    // An unknown format: let ssh decide.
    let encrypted = ssh_key::inspect(Path::new(&private)).is_some_and(|d| d.encrypted);
    let fail = |reason: &str, message: &str| {
        Outcome::Ok(
            json!({ "ok": false, "login": null, "reason": reason, "message": message, "via": null, "detail": "" }),
        )
    };
    if encrypted && pass.is_empty() {
        return fail(
            "passphrase-needed",
            "This key is protected by a passphrase. Type it to run the test (it is not stored).",
        );
    }
    let henv = home_env(env);
    if encrypted && !ssh_key::verify_passphrase(&private, &pass, &henv).await {
        return fail("passphrase-wrong", "Wrong passphrase for this key.");
    }
    let host = match active_ssh_host(env) {
        Ok(h) => h,
        Err(e) => return Outcome::Git(e),
    };
    let known_hosts = join(&ssh_directory(env), "known_hosts");
    let r = crate::signing::test_ssh_connection(
        &private,
        &known_hosts,
        &host,
        encrypted.then_some(pass.as_str()),
        &henv,
    )
    .await;
    let ok = r["ok"] == json!(true);
    let what = if ok { &r["message"] } else { &r["reason"] };
    super::common::log_operation(
        env,
        None,
        None,
        "Test SSH key",
        if ok { "SUCCESS" } else { "FAILED" },
        format!(
            "{} → {}",
            basename(&key.pub_path),
            what.as_str().unwrap_or("")
        ),
    );
    Outcome::Ok(r)
}

pub async fn signing_config(_payload: &Value, env: &Env) -> Outcome {
    Outcome::Ok(crate::signing::read_signing_config(&home_env(env)).await)
}

pub async fn use_for_signing(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_object(payload));
    try_out!(as_confirmed(p.get("confirmed")));
    let kind = try_out!(as_enum(p.get("kind"), "kind", &["ssh", "gpg"]));
    let sign_all = match p.get("signAll") {
        None => false,
        v => try_out!(as_boolean(v, "signAll")),
    };
    let henv = home_env(env);
    let settings = if kind == "ssh" {
        let key = try_out!(local_key_for(env, p.get("pubPath")));
        if key.private_path.is_none() {
            return Outcome::Err(err(
                "ssh-key-missing",
                "Private Key Missing",
                "Commits can only be signed with a key whose private key is on this computer.",
                vec![],
            ));
        }
        crate::signing::signing_settings_ssh(&key.pub_path, sign_all)
    } else {
        let hex = regex::Regex::new(r"^[0-9A-Fa-f]{8,40}$").unwrap();
        let key_id = try_out!(as_string(
            p.get("keyId"),
            "key",
            StrOpts {
                max: 40,
                pattern: Some(&hex),
                ..Default::default()
            }
        ))
        .to_uppercase();
        let Some((bin, _version)) = crate::signing::gpg_status(&henv).await else {
            return Outcome::Err(err(
                "gpg-missing",
                "GPG Not Found",
                "Install GnuPG (Gpg4win on Windows) first.",
                vec![],
            ));
        };
        let keys = crate::signing::list_local_gpg_keys(&bin, &henv).await;
        if !keys
            .iter()
            .any(|(id, fpr)| id.to_uppercase() == key_id || fpr.to_uppercase().ends_with(&key_id))
        {
            return Outcome::Err(err(
                "gpg-key-missing",
                "Key Not in Your Keyring",
                "Only keys whose secret key is in your local GnuPG keyring can sign commits.",
                vec![],
            ));
        }
        let program = (bin != "gpg").then_some(bin.as_str());
        crate::signing::signing_settings_gpg(&key_id, program, sign_all)
    };
    let res = match crate::signing::write_signing_config(&settings, &henv).await {
        Ok(r) => r,
        Err(e) => return Outcome::Git(e),
    };
    // The original remembers where gpg is; gpg.program may have changed.
    if kind == "gpg" && env.bridge.is_some() {
        let _ = super::auth::ask(env, json!({ "op": "gpgReset" })).await;
    }
    let summary = settings
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(", ");
    record_global(env, "Set commit signing key", summary);
    Outcome::Ok(res)
}

/// `path.resolve(p)` for a path a dialog returned.
fn resolved(p: &str) -> String {
    std::path::absolute(p)
        .map(|x| x.to_string_lossy().into_owned())
        .unwrap_or_else(|_| p.to_string())
}

pub async fn load_public_key_file(_payload: &Value, env: &Env) -> Outcome {
    let o = json!({
        "title": "Select your SSH public key (.pub)", "defaultPath": ssh_directory(env),
        "properties": ["openFile", "showHiddenFiles", "dontAddToRecent"],
        "filters": [{ "name": "SSH public key", "extensions": ["pub"] }, { "name": "All files", "extensions": ["*"] }],
    });
    let res = match env.host_call("dialog.open", &[o]).await {
        Ok(r) => r,
        Err(e) => return Outcome::Err(super::common::unexpected("ssh:loadPublicKeyFile", &e)),
    };
    let Some(first) = res["filePaths"][0]
        .as_str()
        .filter(|f| !f.is_empty() && res["canceled"] != json!(true))
    else {
        return Outcome::Ok(Value::Null);
    };
    let file = resolved(first);
    let size = match std::fs::metadata(&file) {
        Ok(m) => m.len(),
        Err(e) => {
            return Outcome::Err(super::common::unexpected(
                "ssh:loadPublicKeyFile",
                &e.to_string(),
            ))
        }
    };
    if size > 16_384 {
        return Outcome::Err(err(
            "ssh-public-key-invalid",
            "Invalid Public Key",
            "That file is too large to be an SSH public key.",
            vec![],
        ));
    }
    let text = String::from_utf8_lossy(&std::fs::read(&file).unwrap_or_default()).into_owned();
    let parsed = try_out!(ssh_key::parse_public_key(&text).map_err(public_key_error));
    let found =
        ssh_key::find_private_key_for(&parsed.fingerprint, Some(&file), &ssh_directory(env));
    Outcome::Ok(try_out!(match_result(env, &parsed, found.as_deref()).await))
}

pub async fn pick_key_file(payload: &Value, env: &Env) -> Outcome {
    let expected = match payload {
        Value::Object(o) => try_out!(super::common::as_optional_string(
            o.get("fingerprint"),
            "fingerprint",
            StrOpts {
                max: 100,
                ..Default::default()
            }
        )),
        _ => None,
    };
    let o = json!({
        "title": "Select your SSH private key (not the .pub file)", "defaultPath": ssh_directory(env),
        "properties": ["openFile", "showHiddenFiles", "dontAddToRecent"],
    });
    let res = match env.host_call("dialog.open", &[o]).await {
        Ok(r) => r,
        Err(e) => return Outcome::Err(super::common::unexpected("ssh:pickKeyFile", &e)),
    };
    let Some(first) = res["filePaths"][0]
        .as_str()
        .filter(|f| !f.is_empty() && res["canceled"] != json!(true))
    else {
        return Outcome::Ok(Value::Null);
    };
    let file = resolved(first);
    if file.ends_with(".pub") {
        return Outcome::Err(err(
            "ssh-key-invalid",
            "Public Key Selected",
            "You selected the public key (.pub). Choose the matching private key file without .pub.",
            vec![],
        ));
    }
    let d = try_out!(ssh_key::inspect_checked(Path::new(&file)).map_err(|e| key_error(e, &file)));
    if let (Some(x), Some(f)) = (
        expected.as_deref().filter(|s| !s.is_empty()),
        d.fingerprint.as_deref(),
    ) {
        if f != x {
            return Outcome::Err(err(
                "ssh-key-mismatch",
                "Key Does Not Match",
                "This private key does not belong to the public key you provided. Choose the matching private key.",
                vec![],
            ));
        }
    }
    // Only the path is kept (in memory, for this session); ssh reads the key when it is used.
    let handle = try_out!(vault_ssh_key_path(env, &file).await);
    Outcome::Ok(json!({
        "handle": handle, "path": file, "fileName": basename(&file),
        "encrypted": d.encrypted, "fingerprint": d.fingerprint,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(home: &Path) -> Env {
        Env {
            version: "0".into(),
            encryption_available: true,
            user_data: home.join("userData"),
            op_log: None,
            bridge: None,
            home: Some(home.to_path_buf()),
            secrets_key: None,
            github_ca: None,
            host: None,
            dev_menus: false,
        }
    }

    /// A new key is listed, found again from its public key, and its passphrase checks out.
    #[tokio::test]
    async fn generated_keys_round_trip() {
        let home = std::env::temp_dir().join(format!("gb-ssh-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let env = env(&home);
        let Outcome::Ok(plain) = generate_key(
            &json!({ "type": "ed25519", "fileName": "id_new", "comment": "me@test" }),
            &env,
        )
        .await
        else {
            panic!("generating a key failed");
        };
        assert_eq!(plain["type"], "ssh-ed25519");
        assert_eq!(plain["comment"], "me@test");
        assert_eq!(plain["match"]["fileName"], "id_new");
        assert_eq!(plain["match"]["encrypted"], false);
        assert_eq!(plain["match"]["fingerprint"], plain["fingerprint"]);
        assert!(plain["pubPath"].as_str().unwrap().ends_with("id_new.pub"));
        let Outcome::Ok(locked) = generate_key(
            &json!({ "type": "ed25519", "fileName": "id_locked", "passphrase": "secret-pass" }),
            &env,
        )
        .await
        else {
            panic!("generating a protected key failed");
        };
        assert_eq!(locked["match"]["encrypted"], true);
        let private = locked["match"]["path"].as_str().unwrap();
        assert!(ssh_key::verify_passphrase(private, "secret-pass", &home_env(&env)).await);
        assert!(!ssh_key::verify_passphrase(private, "wrong-pass", &home_env(&env)).await);
        let Outcome::Ok(list) = list_keys(&Value::Null, &env).await else {
            panic!("listing failed");
        };
        let names: Vec<&str> = list["keys"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| k["match"]["fileName"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["id_locked", "id_new"]);
        let Outcome::Ok(m) =
            match_public_key(&json!({ "publicKey": plain["publicKey"] }), &env).await
        else {
            panic!("matching failed");
        };
        assert_eq!(m["match"]["fileName"], "id_new");
        let Outcome::Err(e) =
            generate_key(&json!({ "type": "rsa", "fileName": "id_new" }), &env).await
        else {
            panic!("an existing key was overwritten");
        };
        assert_eq!(e.code, "ssh-key-exists");
        let _ = std::fs::remove_dir_all(&home);
    }
}
