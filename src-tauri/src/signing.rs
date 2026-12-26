//! "Test connection" for one SSH key (`ssh -T git@github.com`), the global commit-signing settings
//! (src/main/git/sshTest.ts) and the local GnuPG keys git can sign with (src/main/git/gpg.ts).
//! `env` is added to every program started here (the gate's fixture home).

use crate::git::runner::{run_git, GitError, RunOpts};
use crate::ssh_key::{command, keygen_binary, passphrase_env, to_ssh_path};
use serde_json::{json, Value};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::AsyncReadExt;

// ---------------------------------------------------------------------------
// ssh -T
// ---------------------------------------------------------------------------

/// `parseSshTestOutput`: what the output of `ssh -T git@<host>` means.
pub fn parse_ssh_test_output(code: Option<i32>, output: &str, host: &str) -> Value {
    let detail = crate::js::slice_utf16(crate::js::trim(output), 4000);
    let ci = |p: &str| regex::Regex::new(&format!("(?i){p}")).unwrap();
    let res = |ok: bool, login: Value, reason: &str, message: String| json!({ "ok": ok, "login": login, "reason": reason, "message": message, "detail": detail });
    // GitHub ends the session with exit code 1 after greeting.
    let hi = regex::Regex::new(
        r"Hi ([A-Za-z0-9][A-Za-z0-9_.-]*(?:/[A-Za-z0-9_.-]+)?)! You've successfully authenticated",
    )
    .unwrap();
    if let Some(c) = hi.captures(output) {
        let login = c[1].to_string();
        return res(
            true,
            json!(login),
            "ok",
            format!("Authenticated as {login}"),
        );
    }
    if ci("Welcome to GitLab|logged in as").is_match(output) && code == Some(0) {
        return res(true, Value::Null, "ok", "Authenticated".into());
    }
    if ci("bad passphrase|incorrect passphrase|passphrase.*(wrong|incorrect)").is_match(output) {
        return res(
            false,
            Value::Null,
            "passphrase-wrong",
            "Wrong passphrase for this key.".into(),
        );
    }
    if ci("UNPROTECTED PRIVATE KEY FILE|bad permissions").is_match(output) {
        return res(
            false,
            Value::Null,
            "key-permissions",
            "ssh refused the key file because other users can read it. Restrict the file to your user only.".into(),
        );
    }
    if ci("Host key verification failed|REMOTE HOST IDENTIFICATION HAS CHANGED").is_match(output) {
        return res(
            false,
            Value::Null,
            "host-key",
            format!("{host}'s host key does not match the one saved in known_hosts. Check https://docs.github.com/authentication/keeping-your-account-and-data-secure/githubs-ssh-key-fingerprints before trusting it."),
        );
    }
    if ci(r"Could not resolve hostname|Connection timed out|Connection refused|Network is unreachable|Operation timed out|connect to host .* port \d+|No route to host|Connection (closed|reset) by|kex_exchange_identification|banner exchange").is_match(output) {
        return res(
            false,
            Value::Null,
            "network",
            format!("Could not reach {host} over SSH. A firewall or proxy may block port 22."),
        );
    }
    if ci(r"Permission denied \(publickey").is_match(output) {
        return res(
            false,
            Value::Null,
            "denied",
            format!("{host} did not accept this key. Add it to your GitHub account (as an authentication key) first."),
        );
    }
    let last = detail
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .rfind(|l| !crate::js::trim(l).is_empty() && !l.starts_with("Warning: Permanently added"))
        .map(str::to_string);
    let message = match last {
        Some(l) => format!("ssh: {l}"),
        None => format!(
            "ssh exited with code {}.",
            code.map_or("unknown".to_string(), |c| c.to_string())
        ),
    };
    res(false, Value::Null, "unknown", message)
}

/// `sshBinary`: the ssh next to the configured ssh-keygen (Git for Windows' OpenSSH), else PATH's.
async fn ssh_binary() -> String {
    let keygen = keygen_binary().await;
    let k = std::path::Path::new(&keygen);
    if k.is_absolute() {
        if let Some(dir) = k.parent() {
            let c = dir.join(if cfg!(windows) { "ssh.exe" } else { "ssh" });
            if c.exists() {
                return c.to_string_lossy().into_owned();
            }
        }
    }
    "ssh".into()
}

struct SshRun {
    code: Option<i32>,
    output: String,
    spawn_error: Option<String>,
}

/// `runSsh`: stdout and stderr together (up to about 8000 characters), killed after `timeout`.
async fn run_ssh(
    bin: &str,
    args: &[String],
    env: &[(String, String)],
    timeout: Duration,
) -> SshRun {
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut cmd = command(bin, &refs, env);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return SshRun {
                code: None,
                output: String::new(),
                spawn_error: Some(crate::ssh_key::spawn_error(&e, bin)),
            }
        }
    };
    let output = Arc::new(Mutex::new(String::new()));
    let pump = |mut r: Box<dyn tokio::io::AsyncRead + Unpin + Send>, out: Arc<Mutex<String>>| async move {
        let mut buf = [0u8; 4096];
        while let Ok(n) = r.read(&mut buf).await {
            if n == 0 {
                break;
            }
            let mut o = out.lock().unwrap_or_else(|e| e.into_inner());
            if o.encode_utf16().count() < 8000 {
                o.push_str(&String::from_utf8_lossy(&buf[..n]));
            }
        }
    };
    let so = child
        .stdout
        .take()
        .map(|s| tokio::spawn(pump(Box::new(s), output.clone())));
    let se = child
        .stderr
        .take()
        .map(|s| tokio::spawn(pump(Box::new(s), output.clone())));
    let code = match tokio::time::timeout(timeout, child.wait()).await {
        Ok(Ok(st)) => st.code(),
        _ => {
            let _ = child.kill().await;
            None
        }
    };
    for h in [so, se].into_iter().flatten() {
        let _ = h.await;
    }
    let output = output.lock().unwrap_or_else(|e| e.into_inner()).clone();
    SshRun {
        code,
        output,
        spawn_error: None,
    }
}

/// `testSshConnection`: `ssh -T git@<host>` with exactly one key. ~/.ssh/config is not read, new
/// host keys are accepted into `known_hosts`, changed ones refused. When port 22 is blocked on
/// github.com, the test is repeated once over ssh.github.com:443.
pub async fn test_ssh_connection(
    private_key: &str,
    known_hosts: &str,
    host: &str,
    passphrase: Option<&str>,
    env: &[(String, String)],
) -> Value {
    let bin = ssh_binary().await;
    let mut base: Vec<String> = [
        "-F",
        "none",
        "-T",
        "-o",
        "StrictHostKeyChecking=accept-new",
        "-o",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    base.push(format!("UserKnownHostsFile={}", to_ssh_path(known_hosts)));
    for o in [
        "IdentitiesOnly=yes",
        "IdentityAgent=none",
        "ConnectTimeout=10",
        "PasswordAuthentication=no",
        "KbdInteractiveAuthentication=no",
    ] {
        base.push("-o".into());
        base.push(o.into());
    }
    // BatchMode also disables askpass, so it is only used without a passphrase.
    let pass = passphrase.filter(|p| !p.is_empty());
    if pass.is_none() {
        base.push("-o".into());
        base.push("BatchMode=yes".into());
    }
    base.push("-i".into());
    base.push(to_ssh_path(private_key));
    let mut all = env.to_vec();
    if let Some(p) = pass {
        all.extend(passphrase_env(p));
    }
    let scrub = |s: &str| match pass {
        Some(p) => s.split(p).collect::<Vec<_>>().join("***"),
        None => s.to_string(),
    };
    let attempt = |target: Vec<String>, label: Option<&'static str>| {
        let mut args = base.clone();
        args.extend(target);
        let (bin, all) = (bin.clone(), all.clone());
        async move {
            let r = run_ssh(&bin, &args, &all, Duration::from_secs(25)).await;
            if let Some(e) = r.spawn_error {
                return json!({
                    "ok": false, "login": null, "reason": "no-ssh",
                    "message": "ssh was not found. Install Git for Windows (it ships OpenSSH) and restart Git Baba.",
                    "via": null, "detail": e,
                });
            }
            let mut v = parse_ssh_test_output(r.code, &scrub(&r.output), host);
            v["via"] = json!(label);
            v
        }
    };
    let first = attempt(vec![format!("git@{host}")], None).await;
    if first["reason"] == "network" && host == "github.com" {
        let second = attempt(
            vec!["-p".into(), "443".into(), "git@ssh.github.com".into()],
            Some("ssh.github.com:443"),
        )
        .await;
        if second["ok"] == json!(true) {
            let mut s = second;
            let m = s["message"].as_str().unwrap_or("").to_string();
            s["message"] = json!(format!(
                "{m} (port 22 is blocked here; works over ssh.github.com:443)"
            ));
            return s;
        }
    }
    first
}

// ---------------------------------------------------------------------------
// Global signing config
// ---------------------------------------------------------------------------

fn cwd() -> std::path::PathBuf {
    std::env::current_dir().unwrap_or_else(|_| std::env::temp_dir())
}

async fn get_global(key: &str, env: &[(String, String)]) -> Option<String> {
    let opts = RunOpts {
        env: env.to_vec(),
        ok_exit_codes: vec![1],
        ..Default::default()
    };
    let out = run_git(&cwd(), &["config", "--global", "--get", key], opts)
        .await
        .ok()?;
    let v = crate::js::trim(&out);
    (!v.is_empty()).then(|| v.to_string())
}

/// `readSigningConfig`.
pub async fn read_signing_config(env: &[(String, String)]) -> Value {
    let (format, key, program, sign) = tokio::join!(
        get_global("gpg.format", env),
        get_global("user.signingkey", env),
        get_global("gpg.program", env),
        get_global("commit.gpgsign", env)
    );
    let format = match format.as_deref() {
        Some(f @ ("ssh" | "x509" | "openpgp")) => json!(f),
        _ if key.is_some() => json!("openpgp"),
        _ => Value::Null,
    };
    let yes = regex::Regex::new(r"(?i)^(true|yes|on|1)$").unwrap();
    json!({
        "format": format,
        "signingKey": key,
        "gpgProgram": program,
        "commitGpgSign": yes.is_match(sign.as_deref().unwrap_or("")),
    })
}

/// `signingSettings`: the exact `git config --global` settings for signing with a key.
pub fn signing_settings_ssh(pub_path: &str, sign_all: bool) -> Vec<(String, String)> {
    let mut out = vec![
        ("gpg.format".to_string(), "ssh".to_string()),
        ("user.signingkey".to_string(), to_ssh_path(pub_path)),
    ];
    if sign_all {
        out.push(("commit.gpgsign".into(), "true".into()));
    }
    out
}

/// `signingSettings` for a GnuPG key.
pub fn signing_settings_gpg(
    key_id: &str,
    gpg_program: Option<&str>,
    sign_all: bool,
) -> Vec<(String, String)> {
    let mut out = vec![
        ("gpg.format".to_string(), "openpgp".to_string()),
        ("user.signingkey".to_string(), key_id.to_string()),
    ];
    if let Some(p) = gpg_program {
        out.push(("gpg.program".into(), to_ssh_path(p)));
    }
    if sign_all {
        out.push(("commit.gpgsign".into(), "true".into()));
    }
    out
}

/// `writeSigningConfig`: writes the settings one by one, then reads them back.
pub async fn write_signing_config(
    settings: &[(String, String)],
    env: &[(String, String)],
) -> Result<Value, GitError> {
    for (k, v) in settings {
        let opts = RunOpts {
            env: env.to_vec(),
            ..Default::default()
        };
        run_git(&cwd(), &["config", "--global", k, v], opts).await?;
    }
    Ok(read_signing_config(env).await)
}

// ---------------------------------------------------------------------------
// GnuPG
// ---------------------------------------------------------------------------

struct Run {
    code: Option<i32>,
    stdout: String,
}

/// gpg's `run`: English output, stdin closed, killed after `timeout`. Err when it cannot start.
async fn run(
    bin: &str,
    args: &[&str],
    env: &[(String, String)],
    timeout: Duration,
) -> Result<Run, ()> {
    let mut all = env.to_vec();
    all.push(("LANG".into(), "C".into()));
    all.push(("LC_ALL".into(), "C".into()));
    let mut cmd = command(bin, args, &all);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = cmd.spawn().map_err(|_| ())?;
    match tokio::time::timeout(timeout, child.wait_with_output()).await {
        Ok(Ok(o)) => Ok(Run {
            code: o.status.code(),
            stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
        }),
        Ok(Err(_)) => Err(()),
        Err(_) => Ok(Run {
            code: None,
            stdout: String::new(),
        }),
    }
}

/// git's own gpg.program, so keys made here are the ones git signs with.
async fn configured_gpg_program(env: &[(String, String)]) -> Option<String> {
    let r = run(
        "git",
        &["config", "--global", "--get", "gpg.program"],
        env,
        Duration::from_secs(60),
    )
    .await
    .ok()?;
    let v = crate::js::trim(&r.stdout);
    (r.code == Some(0) && !v.is_empty()).then(|| v.to_string())
}

/// `gpgStatus` (`locate`): git's gpg.program → Gpg4win → gpg on PATH → the gpg bundled with Git
/// for Windows. Returns the binary and its version.
pub async fn gpg_status(env: &[(String, String)]) -> Option<(String, String)> {
    let mut candidates: Vec<String> = Vec::new();
    if let Some(c) = configured_gpg_program(env).await {
        candidates.push(c);
    }
    if cfg!(windows) {
        for var in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Ok(base) = std::env::var(var) {
                let c = std::path::Path::new(&base)
                    .join("GnuPG")
                    .join("bin")
                    .join("gpg.exe");
                if c.exists() {
                    candidates.push(c.to_string_lossy().into_owned());
                }
            }
        }
    }
    candidates.push("gpg".into());
    if cfg!(windows) {
        if let Some(c) = crate::ssh_key::git_exec_path()
            .await
            .and_then(|e| crate::ssh_key::next_to_git(&e, "gpg.exe"))
        {
            candidates.push(c);
        }
    }
    let version = regex::Regex::new(r"gpg \(GnuPG\) ([\w.-]+)").unwrap();
    for bin in candidates {
        if let Ok(r) = run(&bin, &["--version"], env, Duration::from_secs(10)).await {
            if r.code == Some(0) {
                let v = version
                    .captures(&r.stdout)
                    .map_or("unknown".to_string(), |c| c[1].to_string());
                return Some((bin, v));
            }
        }
    }
    None
}

/// `listLocalGpgKeys`: (key id, fingerprint) of each secret key in the local keyring.
pub async fn list_local_gpg_keys(bin: &str, env: &[(String, String)]) -> Vec<(String, String)> {
    let Ok(r) = run(
        bin,
        &[
            "--batch",
            "--list-secret-keys",
            "--with-colons",
            "--fixed-list-mode",
        ],
        env,
        Duration::from_secs(60),
    )
    .await
    else {
        return Vec::new();
    };
    let mut keys: Vec<(String, String)> = Vec::new();
    for line in r.stdout.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let f: Vec<&str> = line.split(':').collect();
        match f[0] {
            "sec" => keys.push((f.get(4).unwrap_or(&"").to_string(), String::new())),
            // Subkey ("ssb") fingerprints follow; the primary's fingerprint is the first one.
            "fpr" => {
                if let Some(k) = keys.last_mut().filter(|k| k.1.is_empty()) {
                    k.1 = f.get(9).unwrap_or(&"").to_string();
                }
            }
            _ => {}
        }
    }
    keys
}

/// gpg's `run` with stdin text and stderr kept (key generation and export).
async fn run_input(
    bin: &str,
    args: &[&str],
    env: &[(String, String)],
    input: &str,
    timeout: Duration,
) -> Result<(Option<i32>, String, String), ()> {
    use tokio::io::AsyncWriteExt;
    let mut all = env.to_vec();
    all.push(("LANG".into(), "C".into()));
    all.push(("LC_ALL".into(), "C".into()));
    let mut cmd = command(bin, args, &all);
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|_| ())?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes()).await;
    }
    match tokio::time::timeout(timeout, child.wait_with_output()).await {
        Ok(Ok(o)) => Ok((
            o.status.code(),
            String::from_utf8_lossy(&o.stdout).into_owned(),
            String::from_utf8_lossy(&o.stderr).into_owned(),
        )),
        Ok(Err(_)) => Err(()),
        Err(_) => Ok((None, String::new(), String::new())),
    }
}

fn gpg_date(secs: &str) -> Value {
    match secs.parse::<i64>() {
        Ok(n) if !secs.is_empty() => json!(crate::git::service::iso_millis(
            std::time::UNIX_EPOCH + Duration::from_secs(n.max(0) as u64)
        )),
        _ => Value::Null,
    }
}

/// `listLocalGpgKeys` with every field the GPG page shows.
pub async fn local_gpg_keys(bin: &str, env: &[(String, String)]) -> Vec<Value> {
    let Ok(r) = run(
        bin,
        &[
            "--batch",
            "--list-secret-keys",
            "--with-colons",
            "--fixed-list-mode",
        ],
        env,
        Duration::from_secs(60),
    )
    .await
    else {
        return Vec::new();
    };
    let hex = regex::Regex::new(r"(?i)\\x([0-9a-f]{2})").unwrap();
    let mut keys: Vec<Value> = Vec::new();
    for line in r.stdout.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let f: Vec<&str> = line.split(':').collect();
        let at = |i: usize| f.get(i).copied().unwrap_or("");
        match f[0] {
            "sec" => {
                let algo = match at(3) {
                    "1" => "RSA".to_string(),
                    "17" => "DSA".into(),
                    "18" => "ECDH".into(),
                    "19" => "ECDSA".into(),
                    "22" => "EdDSA (ed25519)".into(),
                    a => format!("algo {a}"),
                };
                keys.push(json!({ "keyId": at(4), "fingerprint": "", "uid": "", "algorithm": algo, "createdAt": gpg_date(at(5)), "expiresAt": gpg_date(at(6)) }));
            }
            "fpr" => {
                if let Some(k) = keys.last_mut().filter(|k| k["fingerprint"] == "") {
                    k["fingerprint"] = json!(at(9));
                }
            }
            "uid" => {
                if let Some(k) = keys.last_mut().filter(|k| k["uid"] == "") {
                    let uid = hex.replace_all(at(9), |c: &regex::Captures| {
                        char::from(u8::from_str_radix(&c[1], 16).unwrap_or(b'?')).to_string()
                    });
                    k["uid"] = json!(uid);
                }
            }
            _ => {}
        }
    }
    keys
}

/// `gpgFailureMessage(stderr)`.
pub fn gpg_failure_message(stderr: &str) -> String {
    let noise = regex::Regex::new(r"(?i)^gpg: (keybox|directory|revocation|checking the trustdb|marginals needed|depth:|next trustdb|key [0-9A-F]+ marked)").unwrap();
    let agent = regex::Regex::new(r"^gpg-agent\[\d+\]: (directory|gpg-agent .* started)").unwrap();
    let lines: Vec<&str> = stderr
        .split('\n')
        .map(crate::js::trim)
        .filter(|l| !l.is_empty() && !noise.is_match(l) && !agent.is_match(l))
        .collect();
    let all = lines.join("\n");
    let has = |re: &str| {
        regex::Regex::new(&format!("(?i){re}"))
            .unwrap()
            .is_match(&all)
    };
    if has("Bad passphrase") {
        return "Wrong passphrase.".into();
    }
    if has("agent_genkey failed: No such file or directory") {
        return "gpg-agent could not write to the keyring folder (it may have been moved or deleted). Run \"gpgconf --kill gpg-agent\" and try again.".into();
    }
    if has(
        "no agent running|can't connect to the agent|connection to the agent is in restricted mode",
    ) {
        return "gpg could not reach its gpg-agent. Make sure GnuPG (Gpg4win) is installed completely, then try again — or run \"gpgconf --launch gpg-agent\" once.".into();
    }
    if has("pinentry") && has("loopback|not supported|not allowed") {
        return "gpg-agent refused to take the passphrase from Git Baba. Add \"allow-loopback-pinentry\" to gpg-agent.conf in your GnuPG folder and run \"gpgconf --kill gpg-agent\".".into();
    }
    if has("Operation cancelled|canceled") {
        return "The passphrase prompt was cancelled.".into();
    }
    let errish =
        regex::Regex::new(r"(?i)error|failed|invalid|not supported|no such|denied").unwrap();
    match lines
        .iter()
        .rev()
        .find(|l| errish.is_match(l))
        .or(lines.last())
    {
        Some(l) => l.strip_prefix("gpg: ").unwrap_or(l).to_string(),
        None => "gpg could not create the key.".into(),
    }
}

/// `generateGpgKey`: an ed25519 signing key; Err(message, technical) when gpg refuses.
pub async fn generate_gpg_key(
    bin: &str,
    env: &[(String, String)],
    uid: &str,
    passphrase: &str,
    expiry: &str,
) -> Result<Value, (String, String, Option<String>)> {
    let args = [
        "--batch",
        "--pinentry-mode",
        "loopback",
        "--passphrase-fd",
        "0",
        "--quick-gen-key",
        uid,
        "ed25519",
        "sign",
        expiry,
    ];
    let input = format!("{passphrase}\n");
    let two_min = Duration::from_secs(120);
    let mut r = run_input(bin, &args, env, &input, two_min)
        .await
        .unwrap_or((None, String::new(), String::new()));
    let retry = regex::Regex::new(r"(?i)agent_genkey failed|No agent running|can't connect to the agent|IPC connect call failed").unwrap();
    if r.0 != Some(0) && retry.is_match(&r.2) {
        let p = std::path::Path::new(bin);
        let sibling = if p.is_absolute() {
            p.with_file_name(if cfg!(windows) {
                "gpgconf.exe"
            } else {
                "gpgconf"
            })
            .display()
            .to_string()
        } else {
            "gpgconf".into()
        };
        let gpgconf = if std::path::Path::new(&sibling).is_absolute()
            && !std::path::Path::new(&sibling).exists()
        {
            "gpgconf".to_string()
        } else {
            sibling
        };
        let _ = run(
            &gpgconf,
            &["--kill", "gpg-agent"],
            env,
            Duration::from_secs(15),
        )
        .await;
        r = run_input(bin, &args, env, &input, two_min)
            .await
            .unwrap_or((None, String::new(), String::new()));
    }
    if r.0 != Some(0) {
        return Err((
            "GPG Key Not Created".into(),
            gpg_failure_message(&r.2),
            Some(format!("{bin} --quick-gen-key\n{}", r.2)),
        ));
    }
    let mut mine: Vec<Value> = local_gpg_keys(bin, env)
        .await
        .into_iter()
        .filter(|k| k["uid"] == uid)
        .collect();
    mine.sort_by(|a, b| {
        b["createdAt"]
            .as_str()
            .unwrap_or("")
            .cmp(a["createdAt"].as_str().unwrap_or(""))
    });
    mine.into_iter().next().ok_or((
        "GPG Key Not Found".into(),
        "The key was created but could not be read back from the keyring.".into(),
        None,
    ))
}

/// `exportGpgPublicKey(keyId)`: None when gpg could not export it.
pub async fn export_gpg_public_key(
    bin: &str,
    env: &[(String, String)],
    key_id: &str,
) -> Option<String> {
    let r = run(
        bin,
        &["--batch", "--armor", "--export", key_id],
        env,
        Duration::from_secs(60),
    )
    .await
    .ok()?;
    (r.code == Some(0) && r.stdout.contains("BEGIN PGP PUBLIC KEY BLOCK")).then_some(r.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ssh_test_output() {
        let r = parse_ssh_test_output(
            Some(1),
            "Hi octo! You've successfully authenticated, but GitHub does not provide shell access.",
            "github.com",
        );
        assert_eq!(r["login"], "octo");
        assert_eq!(r["message"], "Authenticated as octo");
        let r = parse_ssh_test_output(
            Some(255),
            "git@github.com: Permission denied (publickey).",
            "github.com",
        );
        assert_eq!(r["reason"], "denied");
        let r = parse_ssh_test_output(
            Some(255),
            "ssh: connect to host github.com port 22: Connection timed out",
            "github.com",
        );
        assert_eq!(r["reason"], "network");
        let r = parse_ssh_test_output(None, "", "github.com");
        assert_eq!(r["message"], "ssh exited with code unknown.");
        let r = parse_ssh_test_output(
            Some(3),
            "Warning: Permanently added x\nboom\n",
            "github.com",
        );
        assert_eq!(r["message"], "ssh: boom");
    }

    #[test]
    fn signing_settings() {
        assert_eq!(
            signing_settings_ssh("C:\\k.pub", true),
            vec![
                ("gpg.format".to_string(), "ssh".to_string()),
                ("user.signingkey".to_string(), "C:/k.pub".to_string()),
                ("commit.gpgsign".to_string(), "true".to_string())
            ]
        );
        assert_eq!(signing_settings_gpg("ABCD1234", None, false).len(), 2);
    }
}
