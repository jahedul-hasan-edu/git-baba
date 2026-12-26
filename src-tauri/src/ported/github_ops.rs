//! Clients for ONE sensitive GitHub operation (githubHandlers.ts `operationClient`,
//! `userOperation`, `configuredApiAuth`; src/main/accounts/accountAuth.ts `authenticateAccount`),
//! authenticated the way the user chose: the signed-in account re-confirmed with its token, a
//! personal access token, or a GitHub App installation token (scoped to the repository and
//! revoked afterwards). Tokens live only for the call.

use super::common::{
    as_enum, as_id, as_line, as_string, truthy as js_truthy, Friendly, Repo, StrOpts,
};
use super::github::{err, js_string, saved_token, DEFAULT_API_BASE};
use super::{accounts, Env};
use crate::github::client::GitHubClient;
use crate::github::service::Service;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Map, Value};

/// A client for one operation; `cleanup` must run when it ends.
pub struct OpClient {
    pub client: GitHubClient,
    pub description: String,
    revoke: Option<(String, String)>,
}

impl OpClient {
    /// Revokes a generated installation token (and says so to the token list).
    pub async fn cleanup(mut self, env: &Env) {
        if let Some((api_base, token)) = self.revoke.take() {
            let ok = Service::new(&api_base, env.github_ca.as_deref())
                .revoke_with_retry(&token)
                .await;
            super::tokens::set_result(&token, ok);
        }
    }
}

/// `asNumericId`.
pub(super) fn as_numeric_id(v: Option<&Value>, name: &str) -> Result<String, Friendly> {
    if let Some(n) = v.and_then(Value::as_f64) {
        if n.fract() == 0.0 && n > 0.0 {
            return Ok(js_string(v.unwrap()));
        }
    }
    static ID: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[1-9][0-9]{0,19}$").unwrap());
    as_line(
        v,
        name,
        StrOpts {
            max: 20,
            pattern: Some(&ID),
            ..Default::default()
        },
    )
}

/// `asOptionalBoolean`.
fn as_optional_boolean(v: Option<&Value>, name: &str) -> Result<Option<bool>, Friendly> {
    match v {
        None => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(Friendly::invalid(format!("{name} must be true or false"))),
    }
}

/// `asObject(value, name)`.
fn as_named_object<'a>(
    v: Option<&'a Value>,
    name: &str,
) -> Result<&'a Map<String, Value>, Friendly> {
    v.and_then(Value::as_object)
        .ok_or_else(|| Friendly::invalid(format!("{name} must be an object")))
}

/// `AccountCredentialInput`.
pub(super) struct Credential {
    pub account_id: String,
    pub use_remembered: bool,
    pub use_cli: bool,
    /// The sign-in this PC already has (GitHub CLI, Git's credential store).
    pub use_machine: bool,
    pub token: Option<String>,
}

impl Credential {
    pub fn machine(account_id: &str) -> Self {
        Credential {
            account_id: account_id.to_string(),
            use_remembered: false,
            use_cli: false,
            use_machine: true,
            token: None,
        }
    }
}

/// `parseAccountCredential` (src/main/ipc/extraHandlers.ts).
pub(super) fn parse_account_credential(v: Option<&Value>) -> Result<Credential, Friendly> {
    let o = as_named_object(v, "credential")?;
    let use_remembered =
        as_optional_boolean(o.get("useRemembered"), "useRemembered")?.unwrap_or(false);
    let use_cli =
        !use_remembered && as_optional_boolean(o.get("useCli"), "useCli")?.unwrap_or(false);
    let account_id = as_id(o.get("accountId"), "accountId")?;
    let token = if use_remembered || use_cli {
        None
    } else {
        Some(as_string(
            o.get("token"),
            "Token",
            StrOpts {
                max: 512,
                ..Default::default()
            },
        )?)
    };
    as_optional_boolean(o.get("remember"), "remember")?;
    Ok(Credential {
        account_id,
        use_remembered,
        use_cli,
        use_machine: false,
        token,
    })
}

/// `hostForApiBase`: https://api.github.com → github.com; https://ghe.example.com/api/v3 → ghe.example.com.
pub(super) fn host_for_api_base(api_base: Option<&str>) -> String {
    let h = super::github::host_of(api_base.unwrap_or(DEFAULT_API_BASE));
    if h == "api.github.com" {
        "github.com".into()
    } else {
        h.strip_prefix("api.").map(str::to_string).unwrap_or(h)
    }
}

/// `ghAuthToken(home, host, login)`: the GitHub CLI's token for the account, if it has one.
async fn gh_auth_token(env: &Env, host: &str, login: &str) -> Option<String> {
    gh_auth_token_opt(env, host, Some(login)).await
}

/// `ghAuthToken(home, host, login?)`.
pub(super) async fn gh_auth_token_opt(
    env: &Env,
    host: &str,
    login: Option<&str>,
) -> Option<String> {
    let cwd = env
        .home
        .clone()
        .or_else(|| std::env::var_os("USERPROFILE").map(std::path::PathBuf::from))
        .unwrap_or_else(|| ".".into());
    let run = |args: Vec<String>| {
        let cwd = cwd.clone();
        async move {
            let mut cmd = tokio::process::Command::new("gh");
            cmd.args(&args)
                .current_dir(&cwd)
                .env("GH_PROMPT_DISABLED", "1")
                .env("NO_COLOR", "1")
                .stdin(std::process::Stdio::null())
                .kill_on_drop(true);
            #[cfg(windows)]
            cmd.creation_flags(0x0800_0000);
            let out = tokio::time::timeout(std::time::Duration::from_secs(15), cmd.output())
                .await
                .ok()?
                .ok()?;
            let t = crate::js::trim(&String::from_utf8_lossy(&out.stdout)).to_string();
            (out.status.success()
                && !t.is_empty()
                && !t.chars().any(char::is_whitespace)
                && t.encode_utf16().count() <= 512)
                .then_some(t)
        }
    };
    if let Some(login) = login {
        let with_user = vec![
            "auth".into(),
            "token".into(),
            "--hostname".into(),
            host.to_string(),
            "--user".into(),
            login.to_string(),
        ];
        if let Some(t) = run(with_user).await {
            return Some(t);
        }
    }
    run(vec![
        "auth".into(),
        "token".into(),
        "--hostname".into(),
        host.to_string(),
    ])
    .await
}

/// `gitCredentialToken`: what Git on this PC already holds for the account, read without any
/// prompt. Never logged or sent to the window.
async fn git_credential_token(env: &Env, host: &str, login: &str) -> Option<String> {
    use tokio::io::AsyncWriteExt;
    if [host, login].iter().any(|s| s.contains(['\n', '\r'])) {
        return None;
    }
    let cwd = env
        .home
        .clone()
        .unwrap_or_else(|| crate::ssh_key::real_home().into());
    let mut cmd = tokio::process::Command::new("git");
    if env.home.is_some() {
        // Tests have their own home: never this PC's real sign-ins.
        cmd.env("GIT_CONFIG_NOSYSTEM", "1");
    }
    cmd.args(["-c", "credential.interactive=never", "credential", "fill"])
        .envs(super::ssh::home_env(env))
        .current_dir(cwd)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("GIT_ASKPASS", "")
        .env("SSH_ASKPASS", "")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let mut child = cmd.spawn().ok()?;
    let mut input = child.stdin.take()?;
    let request = format!("protocol=https\nhost={host}\nusername={login}\n\n");
    let out = tokio::time::timeout(std::time::Duration::from_secs(10), async move {
        let _ = input.write_all(request.as_bytes()).await;
        drop(input);
        child.wait_with_output().await
    })
    .await
    .ok()?
    .ok()?;
    if !out.status.success() {
        return None;
    }
    credential_password(&String::from_utf8_lossy(&out.stdout), login)
}

/// A sign-in this PC has for the same account that may change workflow files (`workflow` scope).
/// The app's own often may not: the GitHub CLI does not ask for it, Git Credential Manager does.
pub(super) async fn workflow_token(env: &Env, account: &Value) -> Option<String> {
    let login = account["login"].as_str().filter(|l| !l.is_empty())?;
    let api_base = account["apiBaseUrl"].as_str();
    let host = host_for_api_base(api_base);
    let gh = Service::new(
        api_base.unwrap_or(DEFAULT_API_BASE),
        env.github_ca.as_deref(),
    );
    let cli = match env.home {
        None => gh_auth_token(env, &host, login).await,
        Some(_) => None,
    };
    let git = git_credential_token(env, &host, login).await;
    for token in [cli, git].into_iter().flatten() {
        let Ok((who, _, scopes)) = gh.authenticated_user(&token).await else {
            continue;
        };
        let may = scopes.is_some_and(|s| s.iter().any(|x| x == "workflow"));
        if may && who.to_lowercase() == login.to_lowercase() {
            return Some(token);
        }
    }
    None
}

/// The password in `git credential fill` output, unless it belongs to another username.
fn credential_password(out: &str, login: &str) -> Option<String> {
    let field = |k: &str| {
        out.lines()
            .find_map(|l| l.strip_prefix(k))
            .map(|v| crate::js::trim(v).to_string())
            .filter(|v| !v.is_empty())
    };
    let pass = field("password=")?;
    let usable = !pass.chars().any(char::is_whitespace) && pass.encode_utf16().count() <= 512;
    let same = field("username=").map_or(true, |u| u.to_lowercase() == login.to_lowercase());
    (usable && same).then_some(pass)
}

fn credential_error(message: String) -> Friendly {
    err(
        "auth-input",
        "Authentication Required",
        message,
        vec!["review-auth"],
    )
}

/// The account an operation was authenticated as, and its token.
pub(super) struct Authenticated {
    pub login: String,
    pub token: String,
    /// `VerifiedAccount`: { login, name, orgs, scopes }.
    pub verified: Value,
    pub scopes: Option<Vec<String>>,
    pub api_base: String,
}

/// `authenticateAccount`: the token must belong to the selected account.
pub(super) async fn authenticate_account(
    env: &Env,
    input: &Credential,
) -> Result<Authenticated, Friendly> {
    let Some(account) = accounts::account(env, &input.account_id) else {
        return Err(err(
            "unknown-account",
            "Account Not Found",
            "This GitHub account is no longer in the app. Add it again.",
            vec![],
        ));
    };
    let login = account["login"].as_str().unwrap_or("").to_string();
    let api_base = account["apiBaseUrl"].as_str().map(str::to_string);
    let token = if input.use_remembered {
        saved_token(env, &input.account_id).unwrap_or_default()
    } else if input.use_machine {
        let host = host_for_api_base(api_base.as_deref());
        match gh_auth_token(env, &host, &login).await {
            Some(t) => t,
            None => git_credential_token(env, &host, &login)
                .await
                .unwrap_or_default(),
        }
    } else if input.use_cli {
        gh_auth_token(env, &host_for_api_base(api_base.as_deref()), &login)
            .await
            .unwrap_or_default()
    } else {
        crate::js::trim(input.token.as_deref().unwrap_or("")).to_string()
    };
    if token.is_empty() {
        return Err(credential_error(if input.use_remembered {
            format!("No credential is remembered for {login}. Enter a token.")
        } else if input.use_machine {
            format!("No saved GitHub sign-in for {login} was found on this PC.")
        } else if input.use_cli {
            format!("The GitHub CLI is not signed in to {login}. Use “Sign in with browser” again, or enter a token.")
        } else {
            format!("Enter a token for {login}.")
        }));
    }
    // `verifyToken`
    if token.chars().any(char::is_whitespace) || token.encode_utf16().count() > 512 {
        return Err(credential_error("Enter a valid GitHub token.".into()));
    }
    let gh = Service::new(
        api_base.as_deref().unwrap_or(DEFAULT_API_BASE),
        env.github_ca.as_deref(),
    );
    let (verified, name, scopes) = gh.authenticated_user(&token).await?;
    let orgs = gh.user_orgs(&token).await;
    if verified.to_lowercase() != login.to_lowercase() {
        return Err(err(
            "account-mismatch",
            "Token Belongs to Another Account",
            format!("This token belongs to \"{verified}\", but the selected account is \"{login}\". Use a token of {login}, or switch the account."),
            vec!["review-auth"],
        ));
    }
    // Keep the (non-secret) organisation list fresh, and a newly verified token so the user stays signed in.
    let method = if input.use_cli || input.use_machine {
        "browser"
    } else if account["method"] == json!("ssh") {
        "token"
    } else {
        account["method"].as_str().unwrap_or("token")
    };
    let kept_orgs = if orgs.is_empty() {
        account["orgs"].clone()
    } else {
        json!(orgs)
    };
    let name = json!(name);
    accounts::upsert(
        env,
        &verified,
        &name,
        &kept_orgs,
        api_base.as_deref(),
        method,
    );
    if !input.use_remembered && env.encryption_available {
        super::github::save_secret(env, &input.account_id, &token);
    }
    Ok(Authenticated {
        login: verified.clone(),
        token,
        verified: json!({ "login": verified, "name": name, "orgs": orgs, "scopes": scopes }),
        scopes,
        api_base: api_base.unwrap_or_else(|| DEFAULT_API_BASE.to_string()),
    })
}

/// `configuredApiAuth(repo)`: the repository's saved "Sign in as" for GitHub API actions.
/// With an App, the key read from its file (the original puts it in its vault for the next step).
pub(super) async fn configured_api_auth(
    env: &Env,
    repo: &Repo,
) -> Result<(Map<String, Value>, Option<String>), Friendly> {
    let si = &repo.settings["signIn"];
    if !si.is_object() {
        let name = repo.name.clone().unwrap_or_else(|| "undefined".into());
        return Err(err(
            "auth-required",
            "Choose How to Sign In",
            format!("Set \"Sign in as\" for {name} in Security & Access."),
            vec!["open-settings"],
        ));
    }
    if si["others"] != json!("app") {
        // SSH cannot call GitHub's API: the repository's account signs in for these.
        let account_id = match repo.settings.get("accountId").filter(|v| !v.is_null()) {
            Some(v) => v.clone(),
            None => accounts::active_account(env)
                .map(|a| a["id"].clone())
                .unwrap_or(Value::Null),
        };
        let mut m = Map::new();
        m.insert("method".into(), json!("session"));
        m.insert(
            "credential".into(),
            json!({ "accountId": account_id, "useRemembered": true }),
        );
        return Ok((m, None));
    }
    let (Some(app_id), Some(path)) = (
        si.get("appId").filter(|v| js_truthy(Some(v))),
        si.get("appKeyPath").filter(|v| js_truthy(Some(v))),
    ) else {
        return Err(err(
            "auth-required",
            "GitHub App Not Ready",
            "Choose the App key in Security & Access.",
            vec!["open-settings"],
        ));
    };
    let path = js_string(path);
    let Ok(pem) = std::fs::read(&path) else {
        return Err(err(
            "invalid-private-key",
            "Key File Not Found",
            format!("{path} is missing. Choose the key again in Security & Access."),
            vec!["open-settings"],
        ));
    };
    let mut m = Map::new();
    m.insert("method".into(), json!("github-app"));
    m.insert("appId".into(), app_id.clone());
    Ok((m, Some(String::from_utf8_lossy(&pem).into_owned())))
}

/// `operationClient(repo, r, apiBase, login, auth, permissions, purpose)`.
#[allow(clippy::too_many_arguments)]
pub(super) async fn operation_client(
    env: &Env,
    repo: &Repo,
    owner: &str,
    name: &str,
    api_base: &str,
    login: &str,
    raw_auth: Option<&Value>,
    permissions: Value,
    purpose: &str,
) -> Result<OpClient, Friendly> {
    let mut auth = as_named_object(raw_auth, "authentication")?.clone();
    let mut configured_pem: Option<String> = None;
    if auth.get("method") == Some(&json!("configured")) {
        (auth, configured_pem) = configured_api_auth(env, repo).await?;
    }
    let method = as_enum(
        auth.get("method"),
        "authentication",
        &["session", "pat", "github-app"],
    )?;
    let ca = env.github_ca.as_deref();
    if method == "session" {
        let credential = parse_account_credential(auth.get("credential"))?;
        let a = authenticate_account(env, &credential).await?;
        if a.login.to_lowercase() != login.to_lowercase() {
            return Err(err(
                "account-mismatch",
                "Different Account",
                format!("This repository is used with {login}. Confirm with {login}'s token, or switch the account in the header."),
                vec!["review-auth"],
            ));
        }
        return Ok(OpClient {
            client: GitHubClient::new(api_base, &a.token, ca)?,
            description: format!("GitHub account {} (token re-verified)", a.login),
            revoke: None,
        });
    }
    if method == "pat" {
        let token = as_string(
            auth.get("token"),
            "Personal access token",
            StrOpts {
                max: 512,
                ..Default::default()
            },
        )?;
        if token.chars().any(char::is_whitespace) {
            return Err(err(
                "auth-input",
                "Invalid Token",
                "The token contains spaces.",
                vec!["review-auth"],
            ));
        }
        let (user, _, _) = Service::new(api_base, ca)
            .authenticated_user(&token)
            .await?;
        return Ok(OpClient {
            client: GitHubClient::new(api_base, &token, ca)?,
            description: format!("personal access token of {user}"),
            revoke: None,
        });
    }
    app_client(
        env,
        repo,
        owner,
        name,
        api_base,
        &auth,
        configured_pem,
        permissions,
        purpose,
    )
    .await
}

/// The GitHub App branch of `operationClient` (also `gh:merge`'s): an installation token for one
/// repository with only `permissions`, tracked and revoked by `cleanup`.
#[allow(clippy::too_many_arguments)]
pub(super) async fn app_client(
    env: &Env,
    repo: &Repo,
    owner: &str,
    name: &str,
    api_base: &str,
    auth: &Map<String, Value>,
    configured_pem: Option<String>,
    permissions: Value,
    purpose: &str,
) -> Result<OpClient, Friendly> {
    let ca = env.github_ca.as_deref();
    let app_id = as_numeric_id(auth.get("appId"), "App ID")?;
    let pem: Option<String> = if configured_pem.is_some() {
        configured_pem
    } else if js_truthy(auth.get("keyHandle")) {
        let handle = as_string(
            auth.get("keyHandle"),
            "keyHandle",
            StrOpts {
                max: 64,
                ..Default::default()
            },
        )?;
        super::vault::take(&handle, "private-key")
    } else if js_truthy(auth.get("privateKey")) {
        Some(as_string(
            auth.get("privateKey"),
            "Private key",
            StrOpts {
                max: 16_384,
                trim: false,
                ..Default::default()
            },
        )?)
    } else if auth.get("useSavedKey") == Some(&json!(true)) {
        if !js_truthy(repo.settings.get("allowSavedCredentials")) {
            return Err(err(
                "auth-input",
                "Saved Key Unavailable",
                "Saved credentials are disabled for this repository.",
                vec![],
            ));
        }
        super::repo_secrets::github_app_key(env, &repo.id)
    } else {
        None
    };
    let Some(pem) = pem.filter(|p| !p.is_empty()) else {
        return Err(err(
            "auth-input",
            "Private Key Required",
            "Load or paste the GitHub App private key.",
            vec!["review-auth"],
        ));
    };
    let key = crate::github::service::parse_private_key(&pem)?;
    drop(pem);
    let installation = if js_truthy(auth.get("installationId")) {
        Some(as_numeric_id(
            auth.get("installationId"),
            "Installation ID",
        )?)
    } else {
        None
    };
    let gh = Service::new(api_base, ca);
    let tok = gh
        .installation_token(&app_id, &key, owner, name, installation, Some(permissions))
        .await?;
    super::tokens::track(
        &tok.token,
        json!({
            "source": "operation", "apiBase": api_base, "appId": app_id,
            "repositories": [format!("{owner}/{name}")], "permissions": tok.permissions, "expiresAt": tok.expires_at, "purpose": purpose,
        }),
    );
    Ok(OpClient {
        client: GitHubClient::new(api_base, &tok.token, ca)?,
        description: format!(
            "GitHub App {app_id} installation token (repository-scoped, revoked after use)"
        ),
        revoke: Some((api_base.to_string(), tok.token)),
    })
}

/// `PLACEHOLDER_REPO`: account-wide operations belong to no repository.
fn placeholder_repo() -> Repo {
    Repo {
        id: "account".into(),
        name: Some(String::new()),
        path: String::new(),
        run_hooks: false,
        settings: json!({ "runHooks": false, "allowSystemCredentials": false, "allowSavedCredentials": false }),
    }
}

/// `userOperation(auth, purpose)`: account-wide operations (SSH / GPG keys) act on the user, so only
/// user credentials apply.
pub(super) async fn user_operation(
    env: &Env,
    raw_auth: Option<&Value>,
    purpose: &str,
) -> Result<OpClient, Friendly> {
    let a = as_named_object(raw_auth, "authentication")?;
    if a.get("method") == Some(&json!("github-app")) {
        return Err(err(
            "auth-not-applicable",
            "Not Available for Apps",
            format!("GitHub Apps cannot {purpose} on a personal account. Use your account's token or a personal access token."),
            vec!["review-auth"],
        ));
    }
    let s = super::github::session(env, None).await?;
    let api_base = s.account["apiBaseUrl"]
        .as_str()
        .unwrap_or(DEFAULT_API_BASE)
        .to_string();
    operation_client(
        env,
        &placeholder_repo(),
        &s.login,
        "",
        &api_base,
        &s.login,
        raw_auth,
        json!({}),
        purpose,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::credential_password;

    #[test]
    fn reads_gits_own_credential_only_for_the_same_login() {
        let out = "protocol=https\nhost=github.com\nusername=Octo\npassword=tok\n";
        assert_eq!(credential_password(out, "octo").as_deref(), Some("tok"));
        assert_eq!(credential_password(out, "other"), None);
        assert_eq!(credential_password("username=octo\n", "octo"), None);
        assert_eq!(credential_password("password=a b\n", "octo"), None);
    }
}
