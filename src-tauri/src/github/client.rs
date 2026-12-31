//! GitHub API access for one token (src/main/github/client/GitHubClient.ts): REST, GraphQL,
//! pagination, one retry for transient failures, and GitHub failures explained without the token.

use crate::ported::common::Friendly;
use crate::redact::redact_secrets;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::time::Duration;

pub(super) const API_VERSION: &str = "2022-11-28";
const USER_AGENT: &str = "GitBaba-Desktop";
const TIMEOUT: Duration = Duration::from_secs(30);

/// `GitHubRequestError`: everything needed to explain a failure, never the token.
#[derive(Debug, Clone)]
pub struct RequestError {
    pub status: u16,
    pub api_message: String,
    pub details: String,
    pub accepted_permissions: Option<String>,
    pub rate_limit_reset: Option<String>,
}

/// A REST answer: status, parsed body (or the text when it is not JSON; Null when empty) and headers.
pub struct RestResponse {
    pub status: u16,
    pub data: Value,
    pub headers: reqwest::header::HeaderMap,
}

#[derive(Default)]
pub struct RequestOptions<'a> {
    pub query: Vec<(&'a str, String)>,
    pub body: Option<Value>,
    pub accept: Option<&'a str>,
    pub action: Option<&'a str>,
    pub allow_status: Vec<u16>,
}

static HTTP: Lazy<std::sync::Mutex<std::collections::HashMap<Option<String>, reqwest::Client>>> =
    Lazy::new(Default::default);

/// Every HTTP client starts here: building one without a TLS provider ends the app.
pub(crate) fn client_builder() -> reqwest::ClientBuilder {
    // ring: aws-lc-rs (rustls' default, with post-quantum key exchange) needs cmake and nasm to build.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
}

/// One HTTP client per trust setting. `ca`: tests only, the single CA to trust (the local
/// stand-in); None: the system's trust store. Redirects are not followed (fetch `redirect: 'error'`)
/// and no proxy is used (Node's fetch uses none either).
pub(crate) fn http(ca: Option<&str>) -> Result<reqwest::Client, String> {
    let mut cache = HTTP.lock().unwrap();
    if let Some(c) = cache.get(&ca.map(str::to_string)) {
        return Ok(c.clone());
    }
    let mut b = client_builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .timeout(TIMEOUT);
    if let Some(pem) = ca {
        let cert = reqwest::Certificate::from_pem(pem.as_bytes()).map_err(|e| e.to_string())?;
        b = b.tls_certs_only([cert]);
    }
    let c = b.build().map_err(|e| e.to_string())?;
    cache.insert(ca.map(str::to_string), c.clone());
    Ok(c)
}

/// The client for pre-signed download URLs: no credentials, redirects followed.
fn download_http(ca: Option<&str>) -> Result<reqwest::Client, String> {
    static CLIENTS: Lazy<
        std::sync::Mutex<std::collections::HashMap<Option<String>, reqwest::Client>>,
    > = Lazy::new(Default::default);
    let mut cache = CLIENTS.lock().unwrap();
    if let Some(c) = cache.get(&ca.map(str::to_string)) {
        return Ok(c.clone());
    }
    let mut b = client_builder().no_proxy().timeout(TIMEOUT);
    if let Some(pem) = ca {
        b = b.tls_certs_only([
            reqwest::Certificate::from_pem(pem.as_bytes()).map_err(|e| e.to_string())?
        ]);
    }
    let c = b.build().map_err(|e| e.to_string())?;
    cache.insert(ca.map(str::to_string), c.clone());
    Ok(c)
}

/// The last `max` UTF-16 units of a text, and whether anything was cut.
pub fn keep_end(text: String, max: usize) -> (String, bool) {
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.len() <= max {
        return (text, false);
    }
    (String::from_utf16_lossy(&units[units.len() - max..]), true)
}

/// `GitHubService.requestWithHeaders` for a GET with a personal token (`Authorization: token …`),
/// without retries: status, headers and body text, or the transport error.
pub async fn plain_get(
    url: &str,
    token: &str,
    ca: Option<&str>,
) -> Result<(u16, reqwest::header::HeaderMap, String), String> {
    let res = http(ca)?
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", API_VERSION)
        .header("User-Agent", USER_AGENT)
        .header("Authorization", format!("token {token}"))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if res.status().is_redirection() {
        return Err("redirect".into());
    }
    let status = res.status().as_u16();
    let headers = res.headers().clone();
    Ok((status, headers, res.text().await.unwrap_or_default()))
}

/// `withoutOrgFields`: the query without team fragments and `organizations(…) { … }` fields.
pub fn without_org_fields(query: &str) -> String {
    static TEAM: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"\.\.\.\s*on\s+Team\s*\{[^{}]*\}").unwrap());
    static ORGS: Lazy<Regex> = Lazy::new(|| Regex::new(r"\borganizations\s*[({]").unwrap());
    let mut out = TEAM.replace_all(query, "").into_owned();
    while let Some(m) = ORGS.find(&out) {
        let i = m.start();
        let Some(mut j) = out[i..].find('{').map(|k| k + i) else {
            break;
        };
        let bytes = out.as_bytes();
        let mut depth = 0;
        while j < bytes.len() {
            if bytes[j] == b'{' {
                depth += 1;
            } else if bytes[j] == b'}' {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            j += 1;
        }
        out = format!("{}{}", &out[..i], out.get(j + 1..).unwrap_or(""));
    }
    out
}

/// `parseNextLink`: the rel="next" URL of a Link header.
pub fn parse_next_link(link: Option<&str>) -> Option<String> {
    static NEXT: Lazy<Regex> = Lazy::new(|| Regex::new(r#"<([^>]+)>;\s*rel="next""#).unwrap());
    link?
        .split(',')
        .find_map(|part| NEXT.captures(part).map(|c| c[1].to_string()))
}

pub struct GitHubClient {
    api_base: String,
    token: String,
    http: reqwest::Client,
    ca: Option<String>,
    /// Set: requests go through the user's own GitHub CLI login (`gh api`), run in this folder.
    cli: Option<String>,
}

fn header(h: &reqwest::header::HeaderMap, name: &str) -> Option<String> {
    h.get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
}

/// `new Date(ms).toISOString()` for a unix time in seconds.
fn iso_from_secs(s: f64) -> String {
    crate::js::iso_from_millis((s * 1000.0) as i64)
}

impl GitHubClient {
    pub fn new(api_base: &str, token: &str, ca: Option<&str>) -> Result<Self, Friendly> {
        let http = http(ca).map_err(|e| Friendly {
            code: "network",
            title: "Cannot Reach GitHub".into(),
            message: format!("The HTTPS client could not start: {e}"),
            ..Default::default()
        })?;
        Ok(GitHubClient {
            api_base: api_base.to_string(),
            token: token.to_string(),
            http,
            ca: ca.map(str::to_string),
            cli: None,
        })
    }

    /// `ghFetch`: a client that talks through the GitHub CLI's login. gh adds its token itself;
    /// the app never sees it.
    pub fn via_cli(api_base: &str, cwd: &str, ca: Option<&str>) -> Result<Self, Friendly> {
        let mut c = Self::new(api_base, "", ca)?;
        c.cli = Some(cwd.to_string());
        Ok(c)
    }

    pub fn graphql_url(&self) -> String {
        match self.api_base.strip_suffix("/api/v3") {
            Some(host) => format!("{host}/api/graphql"),
            None => format!("{}/graphql", self.api_base),
        }
    }

    fn redact(&self, s: &str) -> String {
        redact_secrets(s, &[self.token.as_str()])
    }

    /// `buildUrl`: only ever the configured API host.
    fn build_url(&self, path: &str, query: &[(&str, String)]) -> Result<url::Url, Friendly> {
        let full = if path.starts_with("http") {
            path.to_string()
        } else {
            format!("{}{path}", self.api_base)
        };
        let mut u = url::Url::parse(&full).map_err(|_| Friendly::invalid("Invalid URL"))?;
        if !query.is_empty() {
            let mut pairs: Vec<(String, String)> = u.query_pairs().into_owned().collect();
            for (k, v) in query {
                if v.is_empty() {
                    continue;
                }
                // URLSearchParams.set: replaces the first, drops the rest.
                match pairs.iter().position(|(pk, _)| pk == k) {
                    Some(i) => {
                        pairs[i].1 = v.clone();
                        let mut seen = 0;
                        pairs.retain(|(pk, _)| {
                            pk != k || {
                                seen += 1;
                                seen == 1
                            }
                        });
                    }
                    None => pairs.push((k.to_string(), v.clone())),
                }
            }
            u.query_pairs_mut().clear().extend_pairs(pairs);
        }
        let base = url::Url::parse(&self.api_base).map_err(|_| Friendly::invalid("Invalid URL"))?;
        if u.origin() != base.origin() {
            return Err(Friendly {
                code: "invalid-url",
                title: "Unexpected API URL".into(),
                message: "Refusing to send credentials to another host.".into(),
                ..Default::default()
            });
        }
        Ok(u)
    }

    fn request(
        &self,
        method: &reqwest::Method,
        url: &url::Url,
        accept: Option<&str>,
        body: Option<&Value>,
    ) -> reqwest::RequestBuilder {
        let mut r = self
            .http
            .request(method.clone(), url.as_str())
            .header("Accept", accept.unwrap_or("application/vnd.github+json"))
            .header("X-GitHub-Api-Version", API_VERSION)
            .header("User-Agent", USER_AGENT)
            .header("Authorization", format!("Bearer {}", self.token));
        if let Some(b) = body {
            r = r
                .header("Content-Type", "application/json")
                .body(b.to_string());
        }
        r
    }

    /// `send`: one retry for network failures, 502/503/504 and short secondary rate limits.
    async fn send(
        &self,
        method: &reqwest::Method,
        url: &url::Url,
        accept: Option<&str>,
        body: Option<&Value>,
        action: Option<&str>,
    ) -> Result<reqwest::Response, Friendly> {
        self.send_with(method, url, accept, body, action, false)
            .await
    }

    /// `send`; `manual`: a redirect is the answer (`redirect: 'manual'`), not a failure.
    async fn send_with(
        &self,
        method: &reqwest::Method,
        url: &url::Url,
        accept: Option<&str>,
        body: Option<&Value>,
        action: Option<&str>,
        manual: bool,
    ) -> Result<reqwest::Response, Friendly> {
        let mut attempt = 0;
        loop {
            let sent = match &self.cli {
                Some(cwd) => super::cli::send(cwd, &self.api_base, method, url, accept, body).await,
                None => self
                    .request(method, url, accept, body)
                    .send()
                    .await
                    .map_err(|e| e.to_string()),
            };
            let res = match sent {
                Ok(r) if r.status().is_redirection() && !manual => Err(format!(
                    "redirect to {}",
                    header(r.headers(), "location").unwrap_or_default()
                )),
                Ok(r) => Ok(r),
                Err(e) => Err(e),
            };
            let res = match res {
                Ok(r) => r,
                Err(e) => {
                    if attempt == 0 {
                        attempt += 1;
                        tokio::time::sleep(Duration::from_millis(800)).await;
                        continue;
                    }
                    let details = self.redact(&format!("{method} {}: {e}", url.path()));
                    return Err(map_github_error(
                        &RequestError {
                            status: 0,
                            api_message: "network".into(),
                            details,
                            accepted_permissions: None,
                            rate_limit_reset: None,
                        },
                        action,
                    ));
                }
            };
            let status = res.status().as_u16();
            if attempt == 0 && matches!(status, 502..=504) {
                attempt += 1;
                tokio::time::sleep(Duration::from_millis(1000)).await;
                continue;
            }
            let retry_after = crate::js::number(
                &header(res.headers(), "retry-after").unwrap_or_else(|| "0".into()),
            );
            if attempt == 0
                && (status == 403 || status == 429)
                && retry_after > 0.0
                && retry_after <= 10.0
            {
                attempt += 1;
                tokio::time::sleep(Duration::from_secs_f64(retry_after)).await;
                continue;
            }
            return Ok(res);
        }
    }

    /// `toError`.
    async fn to_error(&self, res: reqwest::Response, method: &str, url: &url::Url) -> RequestError {
        let status = res.status().as_u16();
        let headers = res.headers().clone();
        let reason = res.status().canonical_reason().unwrap_or("");
        let text = res.text().await.unwrap_or_default();
        let mut message = if reason.is_empty() {
            "Request failed".to_string()
        } else {
            reason.to_string()
        };
        if let Ok(parsed) = serde_json::from_str::<Value>(&text) {
            if let Some(m) = parsed.get("message").filter(|m| !m.is_null()) {
                message = m
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| m.to_string());
            }
            if let Some(errs) = parsed.get("errors").and_then(Value::as_array) {
                let extra: Vec<String> = errs
                    .iter()
                    .filter_map(|e| match e {
                        Value::String(s) => Some(s.clone()),
                        o => o
                            .get("message")
                            .and_then(Value::as_str)
                            .or(o.get("code").and_then(Value::as_str))
                            .map(str::to_string),
                    })
                    .filter(|s| !s.is_empty())
                    .collect();
                if !extra.is_empty() {
                    message = format!("{message}: {}", extra.join("; "));
                }
            }
        }
        let path = url.path();
        let reset = header(&headers, "x-ratelimit-reset");
        let retry_after =
            crate::js::number(&header(&headers, "retry-after").unwrap_or_else(|| "0".into()));
        static SECONDARY: Lazy<Regex> = Lazy::new(|| {
            Regex::new(r"(?i)secondary rate limit|abuse detection|exceeded a .*rate limit").unwrap()
        });
        let details = self.redact(&format!("{method} {path} → HTTP {status}\n{message}"));
        if SECONDARY.is_match(&message) || (status == 403 && retry_after > 0.0) {
            let when = if retry_after > 0.0 {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs_f64())
                    .unwrap_or(0.0);
                iso_from_secs(now + retry_after)
            } else {
                "soon".into()
            };
            return RequestError {
                status,
                api_message: self.redact(&message),
                details,
                accepted_permissions: None,
                rate_limit_reset: Some(when),
            };
        }
        let exhausted =
            header(&headers, "x-ratelimit-remaining").as_deref() == Some("0") || status == 429;
        let rate_limit_reset = match (&reset, exhausted) {
            (Some(r), true) => Some(iso_from_secs(crate::js::number(r))),
            (None, true) => Some("soon".into()),
            _ => None,
        };
        RequestError {
            status,
            api_message: self.redact(&message),
            details,
            accepted_permissions: header(&headers, "x-accepted-github-permissions"),
            rate_limit_reset,
        }
    }

    pub async fn rest(
        &self,
        method: &str,
        path: &str,
        opts: RequestOptions<'_>,
    ) -> Result<RestResponse, Friendly> {
        let url = self.build_url(path, &opts.query)?;
        let m = reqwest::Method::from_bytes(method.as_bytes())
            .map_err(|_| Friendly::invalid("Invalid method"))?;
        let res = self
            .send(&m, &url, opts.accept, opts.body.as_ref(), opts.action)
            .await?;
        let status = res.status().as_u16();
        if !res.status().is_success() && !opts.allow_status.contains(&status) {
            let e = self.to_error(res, method, &url).await;
            return Err(map_github_error(&e, opts.action));
        }
        let headers = res.headers().clone();
        if status == 204 || status == 205 {
            return Ok(RestResponse {
                status,
                data: Value::Null,
                headers,
            });
        }
        let text = res.text().await.unwrap_or_default();
        let data = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap_or(Value::String(text))
        };
        Ok(RestResponse {
            status,
            data,
            headers,
        })
    }

    pub async fn get(&self, path: &str, opts: RequestOptions<'_>) -> Result<Value, Friendly> {
        Ok(self.rest("GET", path, opts).await?.data)
    }

    /// `paginate`: follows rel="next" until `max_items` are collected.
    pub async fn paginate(
        &self,
        path: &str,
        query: Vec<(&str, String)>,
        max_items: usize,
        action: Option<&str>,
    ) -> Result<(Vec<Value>, bool), Friendly> {
        self.paginate_key(path, query, max_items, action, None)
            .await
    }

    /// `paginate` with `itemsKey`: the list is a field of each page (`{ workflows: [...] }`).
    pub async fn paginate_key(
        &self,
        path: &str,
        query: Vec<(&str, String)>,
        max_items: usize,
        action: Option<&str>,
        items_key: Option<&str>,
    ) -> Result<(Vec<Value>, bool), Friendly> {
        let mut items: Vec<Value> = Vec::new();
        let mut q = vec![("per_page", "100".to_string())];
        for (k, v) in query {
            match q.iter().position(|(qk, _)| *qk == k) {
                Some(i) => q[i].1 = v,
                None => q.push((k, v)),
            }
        }
        let mut next = Some(self.build_url(path, &q)?.to_string());
        while let Some(u) = next.take() {
            if items.len() >= max_items {
                next = Some(u);
                break;
            }
            let res = self
                .rest(
                    "GET",
                    &u,
                    RequestOptions {
                        action,
                        ..Default::default()
                    },
                )
                .await?;
            let page = match items_key {
                Some(k) => res.data.get(k),
                None => Some(&res.data),
            };
            if let Some(page) = page.and_then(Value::as_array) {
                items.extend(page.iter().cloned());
            }
            next = parse_next_link(res.headers.get("link").and_then(|v| v.to_str().ok()));
        }
        let more = next.is_some() || items.len() > max_items;
        items.truncate(max_items);
        Ok((items, more))
    }

    /// The keys of a JSON object answer in the order GitHub sent them (`Object.keys`), which a
    /// parsed `Value` does not keep.
    pub async fn get_keys_in_order(&self, path: &str) -> Result<Vec<String>, Friendly> {
        let url = self.build_url(path, &[])?;
        let res = self
            .send(&reqwest::Method::GET, &url, None, None, None)
            .await?;
        if !res.status().is_success() {
            let e = self.to_error(res, "GET", &url).await;
            return Err(map_github_error(&e, None));
        }
        let text = res.text().await.unwrap_or_default();
        struct Keys(Vec<String>);
        impl<'de> serde::Deserialize<'de> for Keys {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                struct V;
                impl<'de> serde::de::Visitor<'de> for V {
                    type Value = Keys;
                    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                        f.write_str("an object")
                    }
                    fn visit_map<A: serde::de::MapAccess<'de>>(
                        self,
                        mut m: A,
                    ) -> Result<Keys, A::Error> {
                        let mut out = Vec::new();
                        while let Some((k, _)) = m.next_entry::<String, serde::de::IgnoredAny>()? {
                            if !out.contains(&k) {
                                out.push(k);
                            }
                        }
                        Ok(Keys(out))
                    }
                }
                d.deserialize_map(V)
            }
        }
        Ok(serde_json::from_str::<Keys>(&text)
            .map(|k| k.0)
            .unwrap_or_default())
    }

    /// `downloadBytes`: a binary resource (a run-log archive). GitHub answers with a redirect to a
    /// short-lived pre-signed URL on another host, fetched without credentials.
    pub async fn download_bytes(
        &self,
        path: &str,
        action: Option<&str>,
        max_bytes: usize,
    ) -> Result<Vec<u8>, Friendly> {
        let url = self.build_url(path, &[])?;
        let unavailable = |title: &str, message: String| Friendly {
            code: "logs-unavailable",
            title: title.into(),
            message,
            ..Default::default()
        };
        let res = self
            .send_with(&reqwest::Method::GET, &url, None, None, action, true)
            .await?;
        let res = if res.status().is_redirection() {
            let location = header(res.headers(), "location").unwrap_or_default();
            if !location.starts_with("https://") {
                return Err(unavailable(
                    "Logs Unavailable",
                    "GitHub did not provide a download location for these logs.".into(),
                ));
            }
            let fetched = match download_http(self.ca.as_deref()) {
                Ok(c) => c.get(&location).send().await.map_err(|e| e.to_string()),
                Err(e) => Err(e),
            };
            let r = fetched.map_err(|e| {
                unavailable(
                    "Logs Download Failed",
                    format!("GitHub's log storage could not be reached ({e}). Check proxy or firewall rules for *.blob.core.windows.net / *.actions.githubusercontent.com."),
                )
            })?;
            if !r.status().is_success() {
                return Err(unavailable(
                    "Logs Download Failed",
                    format!("GitHub's log storage answered HTTP {}. The download link may have expired — try again.", r.status().as_u16()),
                ));
            }
            r
        } else if !res.status().is_success() {
            let e = self.to_error(res, "GET", &url).await;
            return Err(map_github_error(&e, action));
        } else {
            res
        };
        let buf = res
            .bytes()
            .await
            .map_err(|e| unavailable("Logs Download Failed", e.to_string()))?
            .to_vec();
        if buf.len() > max_bytes {
            return Err(Friendly {
                code: "too-large",
                title: "Logs Too Large".into(),
                message: "These logs are too large to show here. Open them on GitHub.".into(),
                ..Default::default()
            });
        }
        Ok(buf)
    }

    /// `downloadText`: keeps the end of a long log (that is where failures are).
    pub async fn download_text(
        &self,
        path: &str,
        max: usize,
        action: Option<&str>,
    ) -> Result<(String, bool), Friendly> {
        let text =
            String::from_utf8_lossy(&self.download_bytes(path, action, 64 * 1024 * 1024).await?)
                .into_owned();
        Ok(keep_end(text, max))
    }

    /// GraphQL query or mutation; GraphQL "errors" are explained like REST failures.
    pub async fn graphql(
        &self,
        query: &str,
        variables: Value,
        action: Option<&str>,
    ) -> Result<Value, Friendly> {
        let url =
            url::Url::parse(&self.graphql_url()).map_err(|_| Friendly::invalid("Invalid URL"))?;
        let body = json!({ "query": query, "variables": variables });
        let res = self
            .send(
                &reqwest::Method::POST,
                &url,
                Some("application/json"),
                Some(&body),
                action,
            )
            .await?;
        if !res.status().is_success() {
            let e = self.to_error(res, "POST", &url).await;
            return Err(map_github_error(&e, action));
        }
        let text = res.text().await.unwrap_or_default();
        let parsed: Value = serde_json::from_str(&text).map_err(|e| Friendly {
            code: "github-unexpected",
            title: "GitHub Request Failed".into(),
            message: format!("GitHub sent an answer that is not JSON: {e}"),
            ..Default::default()
        })?;
        let errors = parsed["errors"].as_array().cloned().unwrap_or_default();
        if errors.is_empty() {
            return Ok(parsed["data"].clone());
        }
        let typ = |e: &Value| e["type"].as_str().map(str::to_string);
        if errors
            .iter()
            .any(|e| typ(e).as_deref() == Some("INSUFFICIENT_SCOPES"))
        {
            let lighter = without_org_fields(query);
            if lighter != query {
                return Box::pin(self.graphql(&lighter, variables, action)).await;
            }
        }
        let first = &errors[0];
        let first_msg = first["message"].as_str().unwrap_or("").to_string();
        static RATE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)rate limit").unwrap());
        let status = match typ(first).as_deref() {
            Some("NOT_FOUND") => 404,
            Some("RATE_LIMITED") => 429,
            _ if RATE.is_match(&first_msg) => 429,
            Some("FORBIDDEN") | Some("INSUFFICIENT_SCOPES") => 403,
            _ => 422,
        };
        let data = &parsed["data"];
        let truthy = !(data.is_null() || data == &json!(false));
        if truthy
            && errors
                .iter()
                .all(|e| matches!(typ(e).as_deref(), Some("NOT_FOUND") | Some("FORBIDDEN")))
        {
            return Ok(data.clone());
        }
        let lines: Vec<String> = errors
            .iter()
            .map(|e| {
                format!(
                    "{}: {}",
                    typ(e).unwrap_or_else(|| "ERROR".into()),
                    e["message"].as_str().unwrap_or("undefined")
                )
            })
            .collect();
        let details = self.redact(&format!(
            "GraphQL {}\n{}",
            action.unwrap_or(""),
            lines.join("\n")
        ));
        Err(map_github_error(
            &RequestError {
                status,
                api_message: self.redact(&first_msg),
                details,
                accepted_permissions: None,
                rate_limit_reset: None,
            },
            action,
        ))
    }
}

fn permission_hint(accepted: Option<&str>) -> Vec<String> {
    match accepted {
        Some(a) => vec![format!(
            "The token needs these permissions: {}",
            Regex::new(r",\s*")
                .unwrap()
                .replace_all(&a.replace('=', ": "), ", ")
        )],
        None => vec![],
    }
}

fn app(
    code: &'static str,
    title: &str,
    message: String,
    reasons: Vec<String>,
    actions: Vec<&'static str>,
    technical: &str,
) -> Friendly {
    let mut extra = Map::new();
    extra.insert("technical".into(), json!(technical));
    if !reasons.is_empty() {
        extra.insert("reasons".into(), json!(reasons));
    }
    Friendly {
        code,
        title: title.into(),
        message,
        actions,
        extra,
    }
}

/// `mapGitHubError`: GitHub failures as actionable, credential-free messages.
pub fn map_github_error(err: &RequestError, action: Option<&str>) -> Friendly {
    let action = action.unwrap_or("complete this action");
    let t = err.details.as_str();
    let m = err.api_message.as_str();
    let s = |x: &str| x.to_string();
    match err.status {
        0 => app("network", "Cannot Reach GitHub", format!("GitHub could not be reached to {action}. Check your connection or proxy."), vec![], vec!["retry"], t),
        401 => app(
            "session-expired",
            "Authentication Expired",
            s("GitHub rejected the session token. It may have expired or been revoked. Sign in again."),
            vec![s("The token expired or was revoked"), s("The token was regenerated on GitHub")],
            vec!["review-auth"],
            t,
        ),
        403 => {
            if err.rate_limit_reset.is_some() {
                return rate_limited(err, t);
            }
            static SSO: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)saml|sso").unwrap());
            static PAT: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)resource not accessible by personal access token").unwrap());
            static DISABLED: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)advanced security|code scanning is not enabled|not enabled for this repository|disabled").unwrap());
            static BARE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^forbidden$").unwrap());
            if SSO.is_match(m) {
                return app("sso-required", "Single Sign-On Required", s("This organisation requires SAML SSO. Authorise the token for the organisation on GitHub (Settings → Tokens → Configure SSO)."), vec![], vec![], t);
            }
            if PAT.is_match(m) {
                let mut reasons = permission_hint(err.accepted_permissions.as_deref());
                reasons.extend([
                    s("The token's \"Resource owner\" is your personal account instead of the organisation that owns this repository"),
                    s("This repository is not in the token's \"Selected repositories\""),
                    s("The organisation has not approved the token yet, or blocks fine-grained tokens"),
                ]);
                return app(
                    "pat-permission",
                    "Token Not Allowed Here",
                    format!("The signed-in account uses a fine-grained personal access token that cannot {action} in this repository. Your GitHub role may allow it (the gh CLI uses a different token), but this token does not."),
                    reasons,
                    vec![],
                    t,
                );
            }
            if DISABLED.is_match(m) {
                return app("feature-disabled", "Feature Not Enabled", s(m), vec![], vec![], t);
            }
            let quoted = if !m.is_empty() && !BARE.is_match(m) { format!(": “{m}”") } else { s(".") };
            let mut reasons = permission_hint(err.accepted_permissions.as_deref());
            reasons.extend([
                s("Your role in the repository may be too low (read/triage/write/admin)"),
                s("The token the app holds may lack access even if your role allows it (fine-grained tokens list their own permissions; classic tokens need \"repo\")"),
            ]);
            app("forbidden", "Permission Required", format!("GitHub refused to {action}{quoted}"), reasons, vec![], t)
        }
        404 => {
            let mut reasons = vec![
                s("The repository was renamed, transferred or deleted"),
                s("The branch or pull request no longer exists"),
                s("The token has no access (private resources appear as \"not found\")"),
            ];
            reasons.extend(permission_hint(err.accepted_permissions.as_deref()));
            app(
                "not-found",
                "Not Found",
                format!("GitHub could not find what was needed to {action}. It may have been deleted, renamed, or the account cannot see it."),
                reasons,
                vec!["retry"],
                t,
            )
        }
        405 | 409 => app(
            "conflict",
            "GitHub Refused the Change",
            if m.is_empty() { format!("GitHub could not {action} because of a conflict.") } else { s(m) },
            vec![],
            vec!["retry"],
            t,
        ),
        410 => app("gone", "Not Available", if m.is_empty() { s("This feature is disabled for the repository.") } else { s(m) }, vec![], vec![], t),
        422 => app("validation", "GitHub Rejected the Request", if m.is_empty() { format!("GitHub could not {action}.") } else { s(m) }, vec![], vec![], t),
        429 => rate_limited(err, t),
        n => app("github-error", "GitHub Request Failed", format!("GitHub returned an error (HTTP {n}) while trying to {action}."), vec![], vec!["retry"], t),
    }
}

fn rate_limited(err: &RequestError, technical: &str) -> Friendly {
    let when = match err.rate_limit_reset.as_deref() {
        Some(r) if r != "soon" => local_time(r).unwrap_or_else(|| "in a few minutes".into()),
        _ => "in a few minutes".into(),
    };
    app(
        "rate-limited",
        "GitHub Rate Limit Reached",
        format!("Too many requests were sent to GitHub. The limit resets at {when}."),
        vec![],
        vec!["retry"],
        technical,
    )
}

/// `new Date(iso).toLocaleTimeString()` in the en-US form ("3:04:05 PM"), in UTC: Rust has no
/// local time zone database here, so this differs from the original outside UTC.
fn local_time(iso: &str) -> Option<String> {
    let t = iso.get(11..19)?;
    let (h, rest) = t.split_once(':')?;
    let h: u32 = h.parse().ok()?;
    let (h12, ampm) = match h {
        0 => (12, "AM"),
        1..=11 => (h, "AM"),
        12 => (12, "PM"),
        _ => (h - 12, "PM"),
    };
    Some(format!("{h12}:{rest} {ampm}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_org_fields() {
        let q = "q { a ... on Team { name } organizations(first: 5) { nodes { login } } b }";
        assert_eq!(without_org_fields(q), "q { a   b }");
        assert_eq!(without_org_fields("q { x }"), "q { x }");
    }

    #[test]
    fn next_links() {
        let l = r#"<https://h/a?page=2>; rel="next", <https://h/a?page=9>; rel="last""#;
        assert_eq!(
            parse_next_link(Some(l)).as_deref(),
            Some("https://h/a?page=2")
        );
        assert_eq!(
            parse_next_link(Some(r#"<https://h/a?page=1>; rel="prev""#)),
            None
        );
        assert_eq!(parse_next_link(None), None);
    }

    #[test]
    fn graphql_urls() {
        let c = GitHubClient::new("https://api.github.com", "t", None).unwrap();
        assert_eq!(c.graphql_url(), "https://api.github.com/graphql");
        let c = GitHubClient::new("https://ghe.example/api/v3", "t", None).unwrap();
        assert_eq!(c.graphql_url(), "https://ghe.example/api/graphql");
    }
}
