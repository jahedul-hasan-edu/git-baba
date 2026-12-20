//! GitHub API requests through the user's own GitHub CLI login (src/main/github/client/ghTransport.ts).
//! gh adds its token itself; the app never sees it. Lets GitHub features work when the signed-in
//! account's token cannot read the repository, or nobody is signed in.

use super::client::API_VERSION;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::Value;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

const TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, PartialEq)]
struct Included {
    status: u16,
    headers: HeaderMap,
    body: Vec<u8>,
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// `HTTP/x.y NNN …`: the status of a status line.
fn status_of(raw: &[u8]) -> Option<u16> {
    let end = raw.iter().position(|b| *b == b'\n').unwrap_or(raw.len());
    let line = std::str::from_utf8(&raw[..end]).ok()?;
    let mut words = line.strip_prefix("HTTP/")?.split_whitespace();
    words.next()?;
    words.next()?.parse().ok().filter(|s| *s >= 100)
}

/// `parseIncluded`: splits `gh api --include` output into status, headers and body.
fn parse_included(raw: &[u8]) -> Option<Included> {
    let status = status_of(raw)?;
    let ends = [(find(raw, b"\r\n\r\n"), 4), (find(raw, b"\n\n"), 2)];
    let sep = ends
        .iter()
        .filter_map(|(at, len)| at.map(|a| (a, *len)))
        .min();
    let (head, body) = match sep {
        Some((at, len)) => (&raw[..at], &raw[at + len..]),
        None => (raw, &raw[raw.len()..]),
    };
    // gh follows redirects and can print every hop's headers; the last block belongs to the body.
    if let Some(last) = parse_included(body) {
        return Some(last);
    }
    let mut headers = HeaderMap::new();
    for line in String::from_utf8_lossy(head).lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            let name = HeaderName::from_bytes(k.trim().as_bytes());
            if let (Ok(k), Ok(v)) = (name, HeaderValue::from_str(v.trim())) {
                headers.append(k, v);
            }
        }
    }
    Some(Included {
        status,
        headers,
        body: body.to_vec(),
    })
}

/// The endpoint gh expects: relative to the API base, or `graphql`.
fn endpoint(base: &url::Url, url: &url::Url) -> String {
    if url.path().ends_with("/graphql") {
        return "graphql".into();
    }
    let prefix = base.path().trim_end_matches('/');
    let path = url.path().strip_prefix(prefix).unwrap_or(url.path());
    let query = url.query().map(|q| format!("?{q}")).unwrap_or_default();
    format!("{path}{query}").trim_start_matches('/').to_string()
}

pub(super) async fn send(
    cwd: &str,
    api_base: &str,
    method: &reqwest::Method,
    url: &url::Url,
    accept: Option<&str>,
    body: Option<&Value>,
) -> Result<reqwest::Response, String> {
    let base = url::Url::parse(api_base).map_err(|e| e.to_string())?;
    if url.host_str() != base.host_str() || url.port() != base.port() {
        return Err("Refusing to call another host through the GitHub CLI.".into());
    }
    let mut cmd = tokio::process::Command::new("gh");
    cmd.args(["api", "--include", "--method", method.as_str()]);
    let host = base.host_str().unwrap_or("");
    if host != "api.github.com" {
        let port = base.port().map(|p| format!(":{p}")).unwrap_or_default();
        cmd.arg("--hostname").arg(format!("{host}{port}"));
    }
    let accept = accept.unwrap_or("application/vnd.github+json");
    cmd.arg("-H").arg(format!("accept: {accept}"));
    if body.is_some() {
        cmd.args(["-H", "content-type: application/json"]);
    }
    cmd.arg("-H")
        .arg(format!("x-github-api-version: {API_VERSION}"));
    if body.is_some() {
        cmd.args(["--input", "-"]);
    }
    cmd.arg(endpoint(&base, url))
        .current_dir(cwd)
        .env("GH_PROMPT_DISABLED", "1")
        .env("NO_COLOR", "1")
        .env("GH_PAGER", "")
        .env("PAGER", "")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let input = child.stdin.take();
    let text = body.map(Value::to_string).unwrap_or_default();
    let write = async move {
        if let Some(mut i) = input {
            let _ = i.write_all(text.as_bytes()).await;
        }
    };
    // Written while the answer is read, so neither side waits for the other.
    let both = async { tokio::join!(write, child.wait_with_output()).1 };
    let out = tokio::time::timeout(TIMEOUT, both)
        .await
        .map_err(|_| "The GitHub CLI did not answer in time.".to_string())?
        .map_err(|e| e.to_string())?;
    let Some(r) = parse_included(&out.stdout) else {
        let errors = String::from_utf8_lossy(&out.stderr);
        let last = errors.trim().lines().last().unwrap_or("").to_string();
        return Err(if last.is_empty() {
            "The GitHub CLI returned no response.".into()
        } else {
            last
        });
    };
    let mut res = tauri::http::Response::new(r.body);
    *res.status_mut() = reqwest::StatusCode::from_u16(r.status).map_err(|e| e.to_string())?;
    *res.headers_mut() = r.headers;
    Ok(res.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_status_headers_and_body() {
        let r = parse_included(b"HTTP/2.0 404 Not Found\nX-Accepted: a=b\r\n\r\n{\"a\":\n\n1}")
            .unwrap();
        assert_eq!((r.status, r.body.as_slice()), (404, &b"{\"a\":\n\n1}"[..]));
        assert_eq!(r.headers["x-accepted"], "a=b");
        let hops = b"HTTP/2.0 302 Found\r\nLocation: x\r\n\r\nHTTP/1.1 200 OK\r\nA: b\r\n\r\nzip";
        let r = parse_included(hops).unwrap();
        assert_eq!((r.status, r.body.as_slice()), (200, &b"zip"[..]));
        assert_eq!(
            parse_included(b"HTTP/1.1 204 No Content\r\n")
                .unwrap()
                .status,
            204
        );
        assert!(parse_included(b"gh: not logged in").is_none());
    }

    #[test]
    fn endpoints_are_relative_to_the_api() {
        let u = |s: &str| url::Url::parse(s).unwrap();
        let gh = u("https://api.github.com");
        let q = u("https://api.github.com/repos/o/r/pulls?per_page=100");
        assert_eq!(endpoint(&gh, &q), "repos/o/r/pulls?per_page=100");
        let ghe = u("https://ghe.example.com/api/v3");
        assert_eq!(
            endpoint(&ghe, &u("https://ghe.example.com/api/v3/user")),
            "user"
        );
        assert_eq!(
            endpoint(&ghe, &u("https://ghe.example.com/api/graphql")),
            "graphql"
        );
    }
}
