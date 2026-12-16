//! `GitHubService` (src/main/github/GitHubService.ts): the thin REST client used for sign-in and
//! GitHub App credentials, with its staged error messages, and GitHub App JWTs (RS256).

use crate::ported::common::Friendly;
use base64::Engine;
use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::pkcs8::DecodePrivateKey;
use rsa::RsaPrivateKey;
use serde_json::{json, Value};

const API_VERSION: &str = "2022-11-28";
const USER_AGENT: &str = "GitBaba-Desktop";

/// `GitHubApiError`: status 0 for network failures.
#[derive(Debug)]
pub struct ApiError {
    pub status: u16,
    pub message: String,
    pub details: String,
}

/// Where a request was made, for its error message (`toAppError`'s `stage`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Authenticate,
    Installations,
    Installation,
    Token,
    Repositories,
    PullRequest,
}

pub enum Auth<'a> {
    Bearer(&'a str),
    Token(&'a str),
}

impl Auth<'_> {
    fn value(&self) -> &str {
        match self {
            Auth::Bearer(v) | Auth::Token(v) => v,
        }
    }
}

pub struct Service {
    api_base: String,
    ca: Option<String>,
}

fn redact(s: &str, secret: &str) -> String {
    crate::redact::redact_secrets(s, &[secret])
}

impl Service {
    pub fn new(api_base: &str, ca: Option<&str>) -> Self {
        Service {
            api_base: api_base.to_string(),
            ca: ca.map(str::to_string),
        }
    }

    /// `requestWithHeaders`.
    pub async fn request(
        &self,
        method: &str,
        path: &str,
        auth: Auth<'_>,
        body: Option<Value>,
    ) -> Result<(Value, reqwest::header::HeaderMap), ApiError> {
        let url = format!("{}{path}", self.api_base);
        let secret = auth.value().to_string();
        let http = crate::github::client::http(self.ca.as_deref()).map_err(|e| ApiError {
            status: 0,
            message: "network".into(),
            details: redact(&format!("{method} {path}: {e}"), &secret),
        })?;
        let m = reqwest::Method::from_bytes(method.as_bytes()).unwrap_or(reqwest::Method::GET);
        let authorization = match &auth {
            Auth::Bearer(v) => format!("Bearer {v}"),
            Auth::Token(v) => format!("token {v}"),
        };
        let mut req = http
            .request(m, &url)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", API_VERSION)
            .header("User-Agent", USER_AGENT)
            .header("Authorization", authorization)
            .timeout(std::time::Duration::from_secs(30));
        if let Some(b) = &body {
            req = req
                .header("Content-Type", "application/json")
                .body(b.to_string());
        }
        let res = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                return Err(ApiError {
                    status: 0,
                    message: "network".into(),
                    details: redact(&format!("{method} {path}: {e}"), &secret),
                })
            }
        };
        let status = res.status().as_u16();
        let headers = res.headers().clone();
        if status == 204 {
            return Ok((Value::Null, headers));
        }
        // `redirect: 'error'`: fetch fails on a redirect, like a network error.
        if (300..400).contains(&status) {
            return Err(ApiError {
                status: 0,
                message: "network".into(),
                details: redact(&format!("{method} {path}: fetch failed"), &secret),
            });
        }
        let reason = res.status().canonical_reason().unwrap_or("").to_string();
        let text = res.text().await.unwrap_or_default();
        if !(200..300).contains(&status) {
            let mut message = reason;
            if let Ok(parsed) = serde_json::from_str::<Value>(&text) {
                if let Some(m) = parsed.get("message").filter(|m| !m.is_null()) {
                    message = crate::ported::github::js_string(m);
                }
                let extra: Vec<String> = parsed["errors"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|e| {
                        let m = e
                            .get("message")
                            .filter(|m| !m.is_null())
                            .or_else(|| e.get("code"));
                        m.filter(|m| crate::ported::github::truthy(m))
                            .map(crate::ported::github::js_string)
                    })
                    .collect();
                if !extra.is_empty() {
                    message = format!("{message}: {}", extra.join("; "));
                }
            }
            let exhausted = headers
                .get("x-ratelimit-remaining")
                .and_then(|v| v.to_str().ok())
                == Some("0");
            let details = redact(
                &format!(
                    "{method} {path} → HTTP {status}\n{message}{}",
                    if exhausted {
                        "\n(rate limit exhausted)"
                    } else {
                        ""
                    }
                ),
                &secret,
            );
            return Err(ApiError {
                status,
                message: redact(&message, &secret),
                details,
            });
        }
        let data = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap_or(Value::Null)
        };
        Ok((data, headers))
    }

    /// `getAuthenticatedUser`: login, name and classic scopes (None for fine-grained tokens).
    pub async fn authenticated_user(
        &self,
        token: &str,
    ) -> Result<(String, Value, Option<Vec<String>>), Friendly> {
        match self.request("GET", "/user", Auth::Token(token), None).await {
            Ok((data, headers)) => {
                let scopes = headers
                    .get("x-oauth-scopes")
                    .and_then(|v| v.to_str().ok())
                    .map(|raw| {
                        raw.split(',')
                            .map(|s| crate::js::trim(s).to_string())
                            .filter(|s| !s.is_empty())
                            .collect()
                    });
                let name = data
                    .get("name")
                    .filter(|n| !n.is_null())
                    .cloned()
                    .unwrap_or(Value::Null);
                Ok((
                    data["login"].as_str().unwrap_or("").to_string(),
                    name,
                    scopes,
                ))
            }
            Err(e) => Err(to_app_error(&e, Stage::Repositories, None)),
        }
    }

    /// `getUserOrgs`: empty when they cannot be read.
    pub async fn user_orgs(&self, token: &str) -> Vec<String> {
        match self
            .request("GET", "/user/orgs?per_page=100", Auth::Token(token), None)
            .await
        {
            Ok((Value::Array(a), _)) => a
                .iter()
                .map(|o| {
                    o.get("login")
                        .map(crate::ported::github::js_string)
                        .unwrap_or_else(|| "undefined".into())
                })
                .collect(),
            _ => vec![],
        }
    }

    /// `authenticate(appId, key)`: the App the key belongs to ({ id, slug, name, owner }).
    pub async fn authenticate_app(
        &self,
        app_id: &str,
        key: &RsaPrivateKey,
    ) -> Result<Value, Friendly> {
        let jwt = create_app_jwt(app_id, key, now_secs())?;
        match self.request("GET", "/app", Auth::Bearer(&jwt), None).await {
            Ok((a, _)) => Ok(json!({
                "id": a.get("id").map(crate::ported::github::js_string).unwrap_or_else(|| "undefined".into()),
                "slug": a.get("slug").cloned().unwrap_or(Value::Null),
                "name": a.get("name").cloned().unwrap_or(Value::Null),
                "owner": a["owner"]["login"].as_str().unwrap_or(""),
            })),
            Err(e) => Err(to_app_error(&e, Stage::Authenticate, None)),
        }
    }

    fn installation_summary(i: &Value) -> Value {
        json!({
            "id": i.get("id").map(crate::ported::github::js_string).unwrap_or_else(|| "undefined".into()),
            "account": i["account"]["login"].as_str().unwrap_or(""),
            "targetType": i.get("target_type").cloned().unwrap_or(Value::Null),
            "repositorySelection": i.get("repository_selection").cloned().unwrap_or(Value::Null),
            "permissions": i.get("permissions").cloned().unwrap_or(Value::Null),
        })
    }

    /// `getInstallations(appId, key)`.
    pub async fn installations(
        &self,
        app_id: &str,
        key: &RsaPrivateKey,
    ) -> Result<Vec<Value>, Friendly> {
        let jwt = create_app_jwt(app_id, key, now_secs())?;
        match self
            .request(
                "GET",
                "/app/installations?per_page=100",
                Auth::Bearer(&jwt),
                None,
            )
            .await
        {
            Ok((list, _)) => Ok(list
                .as_array()
                .into_iter()
                .flatten()
                .map(Self::installation_summary)
                .collect()),
            Err(e) => Err(to_app_error(&e, Stage::Installations, None)),
        }
    }

    /// `getRepoInstallation(appId, key, owner, repo)`: the installation that covers owner/repo.
    pub async fn repo_installation(
        &self,
        app_id: &str,
        key: &RsaPrivateKey,
        owner: &str,
        repo: &str,
    ) -> Result<Value, Friendly> {
        let jwt = create_app_jwt(app_id, key, now_secs())?;
        let path = format!("/repos/{}/{}/installation", enc(owner), enc(repo));
        match self.request("GET", &path, Auth::Bearer(&jwt), None).await {
            Ok((i, _)) => Ok(Self::installation_summary(&i)),
            Err(e) => Err(to_app_error(&e, Stage::Installation, Some((owner, repo)))),
        }
    }

    /// `getRepoInstallation(...).id`.
    pub async fn repo_installation_id(
        &self,
        app_id: &str,
        key: &RsaPrivateKey,
        owner: &str,
        repo: &str,
    ) -> Result<String, Friendly> {
        let jwt = create_app_jwt(app_id, key, now_secs())?;
        let path = format!("/repos/{}/{}/installation", enc(owner), enc(repo));
        match self.request("GET", &path, Auth::Bearer(&jwt), None).await {
            Ok((data, _)) => Ok(data
                .get("id")
                .map(crate::ported::github::js_string)
                .unwrap_or_else(|| "undefined".into())),
            Err(e) => Err(to_app_error(&e, Stage::Installation, Some((owner, repo)))),
        }
    }

    /// `generateInstallationToken`: a token for one repository and only the given permissions.
    pub async fn installation_token(
        &self,
        app_id: &str,
        key: &RsaPrivateKey,
        owner: &str,
        repo: &str,
        installation_id: Option<String>,
        permissions: Option<Value>,
    ) -> Result<InstallationToken, Friendly> {
        let installation_id = match installation_id {
            Some(i) => i,
            None => self.repo_installation_id(app_id, key, owner, repo).await?,
        };
        let jwt = create_app_jwt(app_id, key, now_secs())?;
        let mut body = json!({ "repositories": [repo] });
        if let Some(p) = permissions {
            body["permissions"] = p;
        }
        let path = format!("/app/installations/{}/access_tokens", enc(&installation_id));
        match self
            .request("POST", &path, Auth::Bearer(&jwt), Some(body))
            .await
        {
            Ok((res, _)) => Ok(InstallationToken {
                installation_id: installation_id.clone(),
                token: res
                    .get("token")
                    .map(crate::ported::github::js_string)
                    .unwrap_or_default(),
                expires_at: res.get("expires_at").cloned().unwrap_or(Value::Null),
                permissions: res.get("permissions").cloned().unwrap_or(Value::Null),
                repositories: match res["repositories"].as_array() {
                    Some(r) => r
                        .iter()
                        .map(|x| x.get("full_name").cloned().unwrap_or(Value::Null))
                        .collect(),
                    None => vec![json!(format!("{owner}/{repo}"))],
                },
            }),
            Err(e) => Err(to_app_error(&e, Stage::Token, Some((owner, repo)))),
        }
    }

    /// `revokeInstallationToken`: false when GitHub could not be told.
    pub async fn revoke_installation_token(&self, token: &str) -> bool {
        self.request("DELETE", "/installation/token", Auth::Token(token), None)
            .await
            .is_ok()
    }

    /// `revokeWithRetry` (src/main/github/authResolver.ts): three attempts.
    pub async fn revoke_with_retry(&self, token: &str) -> bool {
        for i in 0..3u64 {
            if self.revoke_installation_token(token).await {
                return true;
            }
            if i < 2 {
                tokio::time::sleep(std::time::Duration::from_millis(500 * (i + 1))).await;
            }
        }
        false
    }
}

pub struct InstallationToken {
    pub token: String,
    pub installation_id: String,
    pub expires_at: Value,
    pub permissions: Value,
    pub repositories: Vec<Value>,
}

fn enc(s: &str) -> String {
    crate::ported::github::encode_uri_component(s)
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// `toAppError`: API failures as friendly, credential-free messages.
pub fn to_app_error(e: &ApiError, stage: Stage, ctx: Option<(&str, &str)>) -> Friendly {
    let repo_name = match ctx {
        Some((o, r)) if !o.is_empty() && !r.is_empty() => format!("{o}/{r}"),
        _ => "the repository".to_string(),
    };
    let make = |code: &'static str,
                title: &str,
                message: String,
                reasons: &[&str],
                actions: Vec<&'static str>| {
        let mut f = Friendly {
            code,
            title: title.into(),
            message,
            actions,
            ..Default::default()
        };
        if !reasons.is_empty() {
            f.extra.insert("reasons".into(), json!(reasons));
        }
        f.extra.insert("technical".into(), json!(e.details));
        f
    };
    let user_stage = matches!(stage, Stage::PullRequest | Stage::Repositories);
    match e.status {
        0 => make(
            "network",
            "Cannot Reach GitHub",
            "GitHub could not be reached. Check your internet connection, proxy, or the API URL."
                .into(),
            &[],
            vec!["retry"],
        ),
        401 => {
            if user_stage {
                make(
                    "github-auth-failed",
                    "Authentication Failed",
                    "GitHub rejected the token.".into(),
                    &[
                        "Token expired or was revoked",
                        "Token was copied incompletely",
                    ],
                    vec!["review-auth"],
                )
            } else {
                make(
                    "github-auth-failed",
                    "Authentication Failed",
                    "GitHub rejected the GitHub App credentials.".into(),
                    &[
                        "The App ID does not match the private key",
                        "The private key was revoked or regenerated",
                        "Your computer's clock is wrong (the JWT appears expired)",
                    ],
                    vec!["review-auth"],
                )
            }
        }
        404 if matches!(stage, Stage::Installation | Stage::Token) => make(
            "installation-not-found",
            "GitHub App Not Installed",
            format!(
                "The GitHub App is not installed on {repo_name}, or the repository does not exist."
            ),
            &[
                "Install the App on the repository (or its organization)",
                "If the App is installed on selected repositories only, add this repository",
                "Check the owner and repository name",
            ],
            vec!["review-auth"],
        ),
        404 => make(
            "github-not-found",
            "Not Found",
            format!("GitHub could not find {repo_name}, or the credentials cannot access it."),
            &[
                "The repository is private and the token has no access",
                "The owner or repository name is misspelled",
            ],
            vec!["review-auth"],
        ),
        403 => {
            let rate = e.message.to_lowercase().contains("rate limit")
                || e.details.to_lowercase().contains("rate limit");
            if rate {
                make(
                    "rate-limited",
                    "GitHub Rate Limit Reached",
                    "Too many requests were sent to GitHub. Wait a few minutes and try again."
                        .into(),
                    &[],
                    vec!["retry"],
                )
            } else if stage == Stage::PullRequest {
                make(
                    "github-forbidden",
                    "Permission Denied",
                    format!("The credentials are valid but lack permission for this action on {repo_name}."),
                    &["The GitHub App needs \"Pull requests: Read & write\" permission", "A fine-grained token needs \"Pull requests: Write\" for this repository"],
                    vec!["review-auth"],
                )
            } else {
                make(
                    "github-forbidden",
                    "Permission Denied",
                    format!("The credentials are valid but lack permission for this action on {repo_name}."),
                    &["The GitHub App installation does not grant the requested permission", "The App needs \"Contents: Read & write\" to push", "The organization restricts this App"],
                    vec!["review-auth"],
                )
            }
        }
        422 => {
            use once_cell::sync::Lazy;
            use regex::Regex;
            static EXISTS: Lazy<Regex> =
                Lazy::new(|| Regex::new(r"(?i)A pull request already exists").unwrap());
            static NO_COMMITS: Lazy<Regex> =
                Lazy::new(|| Regex::new(r"(?i)No commits between").unwrap());
            static HEAD: Lazy<Regex> =
                Lazy::new(|| Regex::new(r"(?i)head.*invalid|field.*head").unwrap());
            static BASE: Lazy<Regex> =
                Lazy::new(|| Regex::new(r"(?i)base.*invalid|field.*base").unwrap());
            static PERMS: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)permissions").unwrap());
            let m = &e.message;
            let friendly = if EXISTS.is_match(m) {
                "A pull request for this branch already exists.".to_string()
            } else if NO_COMMITS.is_match(m) {
                "There are no commits between the target and source branch.".to_string()
            } else if HEAD.is_match(m) {
                "The source branch does not exist on GitHub. Push it first.".to_string()
            } else if BASE.is_match(m) {
                "The target branch does not exist on GitHub.".to_string()
            } else if PERMS.is_match(m) {
                "The requested token permissions exceed what the GitHub App installation grants."
                    .to_string()
            } else {
                m.clone()
            };
            make(
                "github-validation",
                "GitHub Rejected the Request",
                friendly,
                &[],
                vec![],
            )
        }
        n => make(
            "github-error",
            "GitHub Request Failed",
            format!("GitHub returned an error (HTTP {n})."),
            &[],
            vec!["retry"],
        ),
    }
}

fn invalid_key(message: &str) -> Friendly {
    Friendly {
        code: "invalid-private-key",
        title: "Invalid Private Key".into(),
        message: message.into(),
        ..Default::default()
    }
}

/// `parsePrivateKey`: a pasted PEM ("\n" escapes and Windows line endings allowed) that must be RSA.
pub fn parse_private_key(pem: &str) -> Result<RsaPrivateKey, Friendly> {
    let normalized = pem.replace("\\n", "\n").replace("\r\n", "\n");
    let normalized = crate::js::trim(&normalized);
    if !normalized.contains("-----BEGIN PRIVATE KEY-----")
        && !normalized.contains("-----BEGIN RSA PRIVATE KEY-----")
    {
        return Err(invalid_key(
            "The private key must be the .pem file downloaded from the GitHub App settings page (it begins with \"-----BEGIN RSA PRIVATE KEY-----\").",
        ));
    }
    let unreadable = || {
        invalid_key(
            "The private key could not be read. Make sure the whole .pem file was supplied.",
        )
    };
    if let Ok(k) = RsaPrivateKey::from_pkcs1_pem(normalized) {
        return Ok(k);
    }
    if let Ok(k) = RsaPrivateKey::from_pkcs8_pem(normalized) {
        return Ok(k);
    }
    // A readable PKCS#8 key of another type (EC, Ed25519) is a wrong kind of key, not an unreadable one.
    if let Ok((label, der)) = rsa::pkcs8::der::pem::decode_vec(normalized.as_bytes()) {
        if label == "PRIVATE KEY" && rsa::pkcs8::PrivateKeyInfo::try_from(der.as_slice()).is_ok() {
            return Err(invalid_key("GitHub App keys must be RSA keys."));
        }
    }
    Err(unreadable())
}

fn b64url(b: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

/// `createAppJwt`: the short-lived RS256 JWT a GitHub App authenticates with (iat back-dated 60s).
pub fn create_app_jwt(app_id: &str, key: &RsaPrivateKey, now: i64) -> Result<String, Friendly> {
    let header = r#"{"alg":"RS256","typ":"JWT"}"#;
    let payload = format!(
        r#"{{"iat":{},"exp":{},"iss":{}}}"#,
        now - 60,
        now + 9 * 60,
        json!(app_id)
    );
    let signing_input = format!(
        "{}.{}",
        b64url(header.as_bytes()),
        b64url(payload.as_bytes())
    );
    let digest = <sha2::Sha256 as sha2::Digest>::digest(signing_input.as_bytes());
    let sig = key
        .sign(rsa::Pkcs1v15Sign::new::<sha2::Sha256>(), &digest)
        .map_err(|_| {
            invalid_key(
                "The private key could not be read. Make sure the whole .pem file was supplied.",
            )
        })?;
    Ok(format!("{signing_input}.{}", b64url(&sig)))
}

/// `privateKeyFingerprint(key)`: SHA256 of the public key (SPKI DER), base64.
pub fn private_key_fingerprint(key: &RsaPrivateKey) -> String {
    use rsa::pkcs8::EncodePublicKey;
    use sha2::Digest;
    let der = key
        .to_public_key()
        .to_public_key_der()
        .map(|d| d.as_bytes().to_vec())
        .unwrap_or_default();
    format!(
        "SHA256:{}",
        base64::engine::general_purpose::STANDARD.encode(sha2::Sha256::digest(der))
    )
}

/// `maskToken(token)`.
pub fn mask_token(token: &str) -> String {
    let units: Vec<u16> = token.encode_utf16().collect();
    if units.len() <= 8 {
        return "••••••••".into();
    }
    format!(
        "{}••••••••{}",
        String::from_utf16_lossy(&units[..4]),
        String::from_utf16_lossy(&units[units.len() - 4..])
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_keys() {
        assert_eq!(
            parse_private_key("hello").unwrap_err().code,
            "invalid-private-key"
        );
        let e = parse_private_key(
            "-----BEGIN RSA PRIVATE KEY-----\nAAAA\n-----END RSA PRIVATE KEY-----",
        )
        .unwrap_err();
        assert!(e.message.contains("could not be read"));
    }

    #[test]
    fn signs_jwts() {
        let mut rng = rsa::rand_core::OsRng;
        let key = RsaPrivateKey::new(&mut rng, 1024).unwrap();
        let jwt = create_app_jwt("123", &key, 1_700_000_000).unwrap();
        let parts: Vec<&str> = jwt.split('.').collect();
        assert_eq!(parts.len(), 3);
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(parts[1])
            .unwrap();
        assert_eq!(
            String::from_utf8(payload).unwrap(),
            r#"{"iat":1699999940,"exp":1700000540,"iss":"123"}"#
        );
        let digest =
            <sha2::Sha256 as sha2::Digest>::digest(format!("{}.{}", parts[0], parts[1]).as_bytes());
        let sig = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(parts[2])
            .unwrap();
        rsa::RsaPublicKey::from(&key)
            .verify(rsa::Pkcs1v15Sign::new::<sha2::Sha256>(), &digest, &sig)
            .unwrap();
    }
}
