//! The account centre's reads (githubHandlers.ts "account centre", src/main/github/services/
//! account.ts): profile and contributions, repositories, e-mail addresses, SSH and GPG keys.
//! Everything here uses the active account's session.

use super::common::{as_boolean, as_int, as_string, Friendly, Outcome, StrOpts};
use super::github::{err, session, session_scopes, truthy, SessionClient, DEFAULT_API_BASE};
use super::Env;
use crate::github::client::RequestOptions;
use serde_json::{json, Map, Value};

macro_rules! try_out {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(f) => return Outcome::Err(f),
        }
    };
}

/// `asObject(value, name)`.
fn as_named_object<'a>(
    v: Option<&'a Value>,
    name: &str,
) -> Result<&'a Map<String, Value>, Friendly> {
    v.and_then(Value::as_object)
        .ok_or_else(|| Friendly::invalid(format!("{name} must be an object")))
}

/// `payload ?? {}` as an object.
fn payload_or_empty(payload: &Value) -> Result<Map<String, Value>, Friendly> {
    match payload {
        Value::Null => Ok(Map::new()),
        v => as_named_object(Some(v), "payload").cloned(),
    }
}

fn put(m: &mut Map<String, Value>, key: &str, v: Option<&Value>) {
    if let Some(x) = v {
        m.insert(key.to_string(), x.clone());
    }
}

fn path<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    let mut cur = v;
    for k in keys {
        cur = cur.as_object()?.get(*k)?;
    }
    Some(cur)
}

/// `x ?? null`.
fn nn(v: Option<&Value>) -> Value {
    v.filter(|x| !x.is_null()).cloned().unwrap_or(Value::Null)
}

/// `x || null`.
fn or_null(v: Option<&Value>) -> Value {
    v.filter(|x| truthy(x)).cloned().unwrap_or(Value::Null)
}

/// `ctx.recordOperation(null, …)`: an account-level entry of the history.
pub(super) fn record_account_operation(env: &Env, operation: &str, status: &str, summary: String) {
    if let Some(tx) = &env.op_log {
        let _ = tx.send(json!({ "operation": operation, "status": status, "summary": summary }));
    }
}

/// `keyTokenInfo(account)`: token kind (fine-grained tokens report no scopes) and the web host.
pub(super) fn key_token_info(account: &Value) -> (&'static str, String) {
    let api = account["apiBaseUrl"].as_str().unwrap_or(DEFAULT_API_BASE);
    let hostname = url::Url::parse(api)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_default();
    let host = if hostname == "api.github.com" {
        "github.com".to_string()
    } else {
        hostname
    };
    let id = account["id"].as_str().unwrap_or("");
    let kind = if session_scopes(id).is_none() {
        "fine-grained"
    } else {
        "classic"
    };
    (kind, format!("https://{host}"))
}

// ------------------------------------------------------------------ profile

const PROFILE_QUERY: &str = "query($from: DateTime!, $to: DateTime!) { viewer {
      login name avatarUrl url bio company location websiteUrl twitterUsername isHireable createdAt
      followers { totalCount } following { totalCount }
      repositories(ownerAffiliations: OWNER) { totalCount }
      starredRepositories { totalCount }
      organizations(first: 20) { nodes { login avatarUrl } }
      contributionsCollection(from: $from, to: $to) {
        contributionYears
        totalCommitContributions totalPullRequestContributions totalPullRequestReviewContributions totalIssueContributions
        totalRepositoriesWithContributedCommits
        contributionCalendar { totalContributions weeks { contributionDays { date contributionCount contributionLevel } } }
        commitContributionsByRepository(maxRepositories: 8) { repository { nameWithOwner } contributions { totalCount } }
      }
    } }";

fn level(v: Option<&Value>) -> i64 {
    match v.and_then(Value::as_str) {
        Some("FIRST_QUARTILE") => 1,
        Some("SECOND_QUARTILE") => 2,
        Some("THIRD_QUARTILE") => 3,
        Some("FOURTH_QUARTILE") => 4,
        _ => 0,
    }
}

/// `x.count > 0` for a JS value (undefined and non-numbers are not).
fn positive(v: Option<&Value>) -> bool {
    v.and_then(Value::as_f64).is_some_and(|n| n > 0.0)
}

async fn get_profile(s: &SessionClient, year: Option<i64>) -> Result<Value, Friendly> {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let now_iso = crate::js::iso_from_millis(now_ms);
    let this_year: i64 = now_iso[..4].parse().unwrap_or(1970);
    let y = year.filter(|y| *y != 0 && *y <= this_year);
    let from = match y {
        Some(y) => format!("{y}-01-01T00:00:00Z"),
        None => crate::js::iso_from_millis(now_ms - 364 * 86_400_000),
    };
    let to = match y {
        Some(y) if y < this_year => format!("{y}-12-31T23:59:59Z"),
        _ => now_iso,
    };
    let d = s
        .client
        .graphql(
            PROFILE_QUERY,
            json!({ "from": from, "to": to }),
            Some("load your profile"),
        )
        .await?;
    let v = d.get("viewer").cloned().unwrap_or(Value::Null);
    let email = match s
        .client
        .get(
            "/user",
            RequestOptions {
                action: Some("load your profile"),
                ..Default::default()
            },
        )
        .await
    {
        Ok(Value::Null) | Err(_) => Value::Null,
        Ok(u) => nn(u.get("email")),
    };
    let empty = json!({});
    let cc = v.get("contributionsCollection").unwrap_or(&empty);
    let weeks: Vec<Vec<Value>> = path(cc, &["contributionCalendar", "weeks"])
        .and_then(Value::as_array)
        .map(|w| {
            w.iter()
                .map(|w| {
                    w["contributionDays"]
                        .as_array()
                        .map(|d| {
                            d.iter()
                                .map(|x| {
                                    let mut m = Map::new();
                                    put(&mut m, "date", x.get("date"));
                                    put(&mut m, "count", x.get("contributionCount"));
                                    m.insert(
                                        "level".into(),
                                        json!(level(x.get("contributionLevel"))),
                                    );
                                    Value::Object(m)
                                })
                                .collect()
                        })
                        .unwrap_or_default()
                })
                .collect()
        })
        .unwrap_or_default();
    let days: Vec<&Value> = weeks.iter().flatten().collect();
    let (mut longest, mut run) = (0, 0);
    for x in &days {
        run = if positive(x.get("count")) { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let mut current = 0;
    for i in (0..days.len()).rev() {
        if positive(days[i].get("count")) {
            current += 1;
        } else if i == days.len() - 1 {
            continue;
        } else {
            break;
        }
    }
    let count = |x: &Value| x.get("count").and_then(Value::as_f64);
    let mut busiest: Option<&Value> = None;
    for x in &days {
        // `x.count > m.count` (undefined compares false).
        let better = match busiest {
            None => true,
            Some(m) => matches!((count(x), count(m)), (Some(a), Some(b)) if a > b),
        };
        if better {
            busiest = Some(x);
        }
    }
    let busiest = busiest
        .filter(|b| positive(b.get("count")))
        .cloned()
        .unwrap_or(Value::Null);
    let top: Vec<Value> = cc["commitContributionsByRepository"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|r| {
                    let mut m = Map::new();
                    put(&mut m, "name", path(r, &["repository", "nameWithOwner"]));
                    put(&mut m, "count", path(r, &["contributions", "totalCount"]));
                    Value::Object(m)
                })
                .collect()
        })
        .unwrap_or_default();
    let mut years: Vec<Value> = cc["contributionYears"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    years.sort_by(|a, b| {
        b.as_f64()
            .unwrap_or(0.0)
            .partial_cmp(&a.as_f64().unwrap_or(0.0))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut c = Map::new();
    c.insert("year".into(), json!(y.unwrap_or(this_year)));
    put(
        &mut c,
        "total",
        path(cc, &["contributionCalendar", "totalContributions"]),
    );
    put(&mut c, "commits", cc.get("totalCommitContributions"));
    put(
        &mut c,
        "pullRequests",
        cc.get("totalPullRequestContributions"),
    );
    put(
        &mut c,
        "reviews",
        cc.get("totalPullRequestReviewContributions"),
    );
    put(&mut c, "issues", cc.get("totalIssueContributions"));
    put(
        &mut c,
        "reposContributed",
        cc.get("totalRepositoriesWithContributedCommits"),
    );
    c.insert("weeks".into(), json!(weeks));
    c.insert("topRepos".into(), json!(top));
    c.insert("currentStreak".into(), json!(current));
    c.insert("longestStreak".into(), json!(longest));
    c.insert("busiestDay".into(), busiest);
    let orgs: Vec<Value> = path(&v, &["organizations", "nodes"])
        .and_then(Value::as_array)
        .map(|n| n.iter().filter(|x| truthy(x)).cloned().collect())
        .unwrap_or_default();
    let mut m = Map::new();
    put(&mut m, "login", v.get("login"));
    m.insert("name".into(), nn(v.get("name")));
    put(&mut m, "avatarUrl", v.get("avatarUrl"));
    put(&mut m, "url", v.get("url"));
    m.insert("bio".into(), or_null(v.get("bio")));
    m.insert("company".into(), or_null(v.get("company")));
    m.insert("location".into(), or_null(v.get("location")));
    m.insert("blog".into(), or_null(v.get("websiteUrl")));
    m.insert("twitter".into(), or_null(v.get("twitterUsername")));
    m.insert("email".into(), or_null(Some(&email)));
    m.insert(
        "hireable".into(),
        json!(v.get("isHireable").is_some_and(truthy)),
    );
    put(&mut m, "createdAt", v.get("createdAt"));
    put(&mut m, "followers", path(&v, &["followers", "totalCount"]));
    put(&mut m, "following", path(&v, &["following", "totalCount"]));
    put(
        &mut m,
        "ownedRepos",
        path(&v, &["repositories", "totalCount"]),
    );
    put(
        &mut m,
        "starred",
        path(&v, &["starredRepositories", "totalCount"]),
    );
    m.insert("organizations".into(), json!(orgs));
    m.insert("contributions".into(), Value::Object(c));
    m.insert("years".into(), json!(years));
    Ok(Value::Object(m))
}

pub async fn acct_profile(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(payload_or_empty(payload));
    let year = match p.get("year") {
        None | Some(Value::Null) => None,
        v => Some(try_out!(as_int(v, "year", 2008, 2100))),
    };
    let s = try_out!(session(env, None).await);
    Outcome::Ok(try_out!(get_profile(&s, year).await))
}

const REPOS_QUERY: &str = "query($after: String) { viewer { repositories(first: 30, after: $after, ownerAffiliations: [OWNER, COLLABORATOR, ORGANIZATION_MEMBER], orderBy: { field: PUSHED_AT, direction: DESC }) {
      totalCount pageInfo { endCursor hasNextPage }
      nodes {
        nameWithOwner name owner { login } url description isPrivate isFork isArchived diskUsage stargazerCount forkCount pushedAt viewerPermission
        primaryLanguage { name color }
        defaultBranchRef { name target { ... on Commit { history { totalCount } } } }
        refs(refPrefix: \"refs/tags/\", first: 0) { totalCount }
        collaborators(first: 0) { totalCount }
      }
    } } }";

pub async fn acct_repos(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(payload_or_empty(payload));
    let after = if p.get("after").is_some_and(truthy) {
        json!(try_out!(as_string(
            p.get("after"),
            "cursor",
            StrOpts {
                max: 200,
                ..Default::default()
            }
        )))
    } else {
        Value::Null
    };
    let s = try_out!(session(env, None).await);
    let d = try_out!(
        s.client
            .graphql(
                REPOS_QUERY,
                json!({ "after": after }),
                Some("load your repositories")
            )
            .await
    );
    let r = path(&d, &["viewer", "repositories"])
        .cloned()
        .unwrap_or(Value::Null);
    let repos: Vec<Value> = r["nodes"]
        .as_array()
        .map(|n| {
            n.iter()
                .filter(|x| truthy(x))
                .map(|n| {
                    let mut m = Map::new();
                    put(&mut m, "fullName", n.get("nameWithOwner"));
                    put(&mut m, "owner", path(n, &["owner", "login"]));
                    put(&mut m, "name", n.get("name"));
                    put(&mut m, "url", n.get("url"));
                    m.insert("description".into(), nn(n.get("description")));
                    put(&mut m, "isPrivate", n.get("isPrivate"));
                    put(&mut m, "isFork", n.get("isFork"));
                    put(&mut m, "isArchived", n.get("isArchived"));
                    m.insert(
                        "sizeKb".into(),
                        n.get("diskUsage")
                            .filter(|x| !x.is_null())
                            .cloned()
                            .unwrap_or(json!(0)),
                    );
                    put(&mut m, "stars", n.get("stargazerCount"));
                    put(&mut m, "forks", n.get("forkCount"));
                    m.insert("language".into(), nn(path(n, &["primaryLanguage", "name"])));
                    m.insert(
                        "languageColor".into(),
                        nn(path(n, &["primaryLanguage", "color"])),
                    );
                    m.insert("pushedAt".into(), nn(n.get("pushedAt")));
                    m.insert("permission".into(), nn(n.get("viewerPermission")));
                    m.insert(
                        "defaultBranch".into(),
                        nn(path(n, &["defaultBranchRef", "name"])),
                    );
                    m.insert(
                        "commits".into(),
                        nn(path(
                            n,
                            &["defaultBranchRef", "target", "history", "totalCount"],
                        )),
                    );
                    m.insert("tags".into(), nn(path(n, &["refs", "totalCount"])));
                    m.insert(
                        "collaborators".into(),
                        nn(path(n, &["collaborators", "totalCount"])),
                    );
                    Value::Object(m)
                })
                .collect()
        })
        .unwrap_or_default();
    let mut out = Map::new();
    put(&mut out, "total", r.get("totalCount"));
    out.insert("endCursor".into(), nn(path(&r, &["pageInfo", "endCursor"])));
    out.insert(
        "hasNextPage".into(),
        json!(path(&r, &["pageInfo", "hasNextPage"]).is_some_and(truthy)),
    );
    out.insert("repos".into(), json!(repos));
    Outcome::Ok(Value::Object(out))
}

pub async fn acct_update_profile(payload: &Value, env: &Env) -> Outcome {
    let outer = try_out!(as_named_object(Some(payload), "payload"));
    let patch = try_out!(as_named_object(outer.get("patch"), "profile"));
    let mut out = Map::new();
    for (k, max) in [
        ("name", 255),
        ("blog", 255),
        ("company", 255),
        ("location", 255),
        ("bio", 160),
        ("twitter_username", 15),
    ] {
        if let Some(v) = patch.get(k) {
            out.insert(
                k.into(),
                json!(try_out!(as_string(
                    Some(v),
                    k,
                    StrOpts {
                        min: 0,
                        max,
                        trim: true,
                        ..Default::default()
                    }
                ))),
            );
        }
    }
    if let Some(v) = patch.get("hireable") {
        out.insert(
            "hireable".into(),
            json!(try_out!(as_boolean(Some(v), "hireable"))),
        );
    }
    let s = try_out!(session(env, None).await);
    let keys: Vec<String> = out.keys().cloned().collect();
    // Object.keys order: insertion order of the fields above.
    let order = [
        "name",
        "blog",
        "company",
        "location",
        "bio",
        "twitter_username",
        "hireable",
    ];
    let keys: Vec<&str> = order
        .iter()
        .filter(|k| keys.iter().any(|x| x == *k))
        .copied()
        .collect();
    try_out!(
        s.client
            .rest(
                "PATCH",
                "/user",
                RequestOptions {
                    body: Some(Value::Object(out)),
                    action: Some("update your public profile"),
                    ..Default::default()
                }
            )
            .await
    );
    record_account_operation(env, "Update profile", "SUCCESS", keys.join(", "));
    Outcome::Done
}

pub async fn acct_emails(_payload: &Value, env: &Env) -> Outcome {
    let s = try_out!(session(env, None).await);
    let list = s
        .client
        .get(
            "/user/emails",
            RequestOptions {
                query: vec![("per_page", "100".into())],
                action: Some("list your email addresses"),
                ..Default::default()
            },
        )
        .await;
    let out: Vec<Value> = match list {
        Ok(Value::Array(a)) => a
            .iter()
            .map(|e| {
                let mut m = Map::new();
                put(&mut m, "email", e.get("email"));
                m.insert(
                    "verified".into(),
                    json!(e.get("verified").is_some_and(truthy)),
                );
                m.insert(
                    "primary".into(),
                    json!(e.get("primary").is_some_and(truthy)),
                );
                Value::Object(m)
            })
            .collect(),
        _ => vec![],
    };
    Outcome::Ok(json!(out))
}

// ------------------------------------------------------------------ keys

struct Need {
    label: &'static str,
    fine_grained: &'static str,
    classic: &'static str,
}

const SSH: Need = Need {
    label: "SSH authentication keys",
    fine_grained: "Git SSH keys",
    classic: "admin:public_key",
};
const SIGNING: Need = Need {
    label: "SSH signing keys",
    fine_grained: "SSH signing keys",
    classic: "admin:ssh_signing_key",
};
const GPG: Need = Need {
    label: "GPG keys",
    fine_grained: "GPG keys",
    classic: "admin:gpg_key",
};

fn need_json(n: &Need) -> Value {
    json!({ "label": n.label, "fineGrained": n.fine_grained, "classic": n.classic })
}

/// `isKeyAccessDenied`.
pub(super) fn is_key_access_denied(e: &Friendly) -> bool {
    matches!(e.code, "pat-permission" | "forbidden" | "not-found")
}

/// `keyAccessError`.
fn key_access_error(needs: &[&Need], token_kind: &str, cause: Option<&Friendly>) -> Friendly {
    let names = needs
        .iter()
        .map(|n| {
            if token_kind == "fine-grained" {
                format!("\"{}\"", n.fine_grained)
            } else {
                n.classic.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    let message = if token_kind == "fine-grained" {
        format!("The signed-in fine-grained token has no access to your account's keys. Edit the token on GitHub → Account permissions → set {names} to \"Read and write\".")
    } else {
        format!("The signed-in classic token is missing the {names} scope. Edit the token on GitHub and tick it.")
    };
    let mut f = err(
        "key-access-denied",
        "Token Cannot Read Your Keys",
        message,
        vec!["retry"],
    );
    let reasons: Vec<String> = needs
        .iter()
        .map(|n| {
            format!(
                "{}: fine-grained \"{}\" (Account permissions) or classic scope {}",
                n.label, n.fine_grained, n.classic
            )
        })
        .collect();
    f.extra.insert("reasons".into(), json!(reasons));
    if let Some(t) = cause.and_then(|c| c.extra.get("technical")) {
        f.extra.insert("technical".into(), t.clone());
    }
    f
}

fn key_access(missing: &[&Need], token_kind: &str, web_base: &str) -> Value {
    json!({ "ok": missing.is_empty(), "tokenKind": token_kind, "missing": missing.iter().map(|n| need_json(n)).collect::<Vec<_>>(), "webBase": web_base })
}

fn to_ssh(k: &Value, kind: &str) -> Value {
    let mut m = Map::new();
    put(&mut m, "id", k.get("id"));
    m.insert(
        "title".into(),
        k.get("title")
            .filter(|x| !x.is_null())
            .cloned()
            .unwrap_or(json!("")),
    );
    put(&mut m, "key", k.get("key"));
    m.insert("createdAt".into(), nn(k.get("created_at")));
    m.insert("kind".into(), json!(kind));
    if kind == "authentication" {
        put(&mut m, "verified", k.get("verified"));
        put(&mut m, "readOnly", k.get("read_only"));
    }
    Value::Object(m)
}

pub async fn acct_ssh_keys(_payload: &Value, env: &Env) -> Outcome {
    let s = try_out!(session(env, None).await);
    let (kind, web) = key_token_info(&s.account);
    let a = s
        .client
        .paginate("/user/keys", vec![], 200, Some("list your SSH keys"))
        .await;
    let sg = s
        .client
        .paginate(
            "/user/ssh_signing_keys",
            vec![],
            200,
            Some("list your SSH signing keys"),
        )
        .await;
    let mut missing: Vec<&Need> = Vec::new();
    let authentication: Vec<Value> = match a {
        Ok((items, _)) => items.iter().map(|k| to_ssh(k, "authentication")).collect(),
        Err(e) if is_key_access_denied(&e) => {
            missing.push(&SSH);
            vec![]
        }
        Err(e) => return Outcome::Err(e),
    };
    let mut signing_error = Value::Null;
    let signing: Vec<Value> = match sg {
        Ok((items, _)) => items.iter().map(|k| to_ssh(k, "signing")).collect(),
        Err(e) if is_key_access_denied(&e) => {
            missing.push(&SIGNING);
            vec![]
        }
        Err(e) => {
            signing_error = json!(e.message);
            vec![]
        }
    };
    Outcome::Ok(
        json!({ "authentication": authentication, "signing": signing, "signingError": signing_error, "access": key_access(&missing, kind, &web) }),
    )
}

/// `listGpgKeysWithAccess`.
async fn gpg_keys_with_access(
    s: &SessionClient,
) -> Result<(Vec<Value>, Value, &'static str), Friendly> {
    let (kind, web) = key_token_info(&s.account);
    match s
        .client
        .paginate("/user/gpg_keys", vec![], 200, Some("list your GPG keys"))
        .await
    {
        Ok((items, _)) => {
            let keys = items
                .iter()
                .map(|k| {
                    let mut m = Map::new();
                    put(&mut m, "id", k.get("id"));
                    put(&mut m, "keyId", k.get("key_id"));
                    let emails: Vec<Value> = k["emails"]
                        .as_array()
                        .map(|e| {
                            e.iter()
                                .map(|e| {
                                    let mut x = Map::new();
                                    put(&mut x, "email", e.get("email"));
                                    x.insert(
                                        "verified".into(),
                                        json!(e.get("verified").is_some_and(truthy)),
                                    );
                                    Value::Object(x)
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    m.insert("emails".into(), json!(emails));
                    m.insert("createdAt".into(), nn(k.get("created_at")));
                    m.insert("expiresAt".into(), nn(k.get("expires_at")));
                    m.insert(
                        "canSign".into(),
                        json!(k.get("can_sign").is_some_and(truthy)),
                    );
                    m.insert(
                        "revoked".into(),
                        json!(k.get("revoked").is_some_and(truthy)),
                    );
                    m.insert(
                        "subkeys".into(),
                        json!(k["subkeys"].as_array().map_or(0, Vec::len)),
                    );
                    Value::Object(m)
                })
                .collect();
            Ok((keys, key_access(&[], kind, &web), kind))
        }
        Err(e) if is_key_access_denied(&e) => Ok((vec![], key_access(&[&GPG], kind, &web), kind)),
        Err(e) => Err(e),
    }
}

pub async fn acct_gpg_keys(_payload: &Value, env: &Env) -> Outcome {
    let s = try_out!(session(env, None).await);
    let (keys, access, kind) = try_out!(gpg_keys_with_access(&s).await);
    if access["ok"] != json!(true) {
        return Outcome::Err(key_access_error(&[&GPG], kind, None));
    }
    Outcome::Ok(json!(keys))
}

pub async fn acct_gpg_key_list(_payload: &Value, env: &Env) -> Outcome {
    let s = try_out!(session(env, None).await);
    let (keys, access, _) = try_out!(gpg_keys_with_access(&s).await);
    Outcome::Ok(json!({ "keys": keys, "access": access }))
}

// ------------------------------------------------------------------ key writes (the user's own credentials)

/// `keyWrite`: a token-permission refusal becomes a precise account-level error.
fn key_write_error(need: &Need, e: Friendly, not_found_is_missing: bool) -> Friendly {
    if is_key_access_denied(&e) && (not_found_is_missing || e.code != "not-found") {
        let kind = if e.code == "pat-permission" {
            "fine-grained"
        } else {
            "classic"
        };
        return key_access_error(&[need], kind, Some(&e));
    }
    e
}

/// Runs one write with the operation's client, then always cleans up.
async fn with_user_op(
    env: &Env,
    auth: Option<&Value>,
    purpose: &str,
    need: &Need,
    not_found_is_missing: bool,
    write: impl for<'c> FnOnce(
        &'c crate::github::client::GitHubClient,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<(), Friendly>> + Send + 'c>,
    >,
    done: impl FnOnce(&str) -> (&'static str, String),
) -> Outcome {
    let op = try_out!(super::github_ops::user_operation(env, auth, purpose).await);
    let result = write(&op.client)
        .await
        .map_err(|e| key_write_error(need, e, not_found_is_missing));
    if result.is_ok() {
        let (operation, summary) = done(&op.description);
        record_account_operation(env, operation, "SUCCESS", summary);
    }
    op.cleanup(env).await;
    match result {
        Ok(()) => Outcome::Done,
        Err(e) => Outcome::Err(e),
    }
}

pub async fn acct_add_ssh_key(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_named_object(Some(payload), "payload"));
    try_out!(super::common::as_confirmed(p.get("confirmed")));
    let kind = try_out!(super::common::as_enum(
        p.get("kind"),
        "kind",
        &["authentication", "signing"]
    ));
    let title = try_out!(super::common::as_line(
        p.get("title"),
        "Title",
        StrOpts {
            max: 100,
            ..Default::default()
        }
    ));
    let key = try_out!(as_string(
        p.get("key"),
        "Public key",
        StrOpts {
            max: 16_384,
            pattern: Some(&super::github_admin::SSH_PUBLIC_KEY),
            ..Default::default()
        }
    ));
    let key = crate::js::trim(&key).to_string();
    let signing = kind == "signing";
    let path = if signing {
        "/user/ssh_signing_keys"
    } else {
        "/user/keys"
    };
    let body = json!({ "title": title, "key": key });
    let summary_title = title.clone();
    let kind2 = kind.clone();
    with_user_op(
        env,
        p.get("auth"),
        &format!("add an SSH {kind} key"),
        if signing { &SIGNING } else { &SSH },
        true,
        move |c| {
            Box::pin(async move {
                c.rest(
                    "POST",
                    path,
                    RequestOptions {
                        body: Some(body),
                        action: Some("add the SSH key"),
                        ..Default::default()
                    },
                )
                .await
                .map(|_| ())
            })
        },
        move |d| {
            (
                "Add SSH key",
                format!("{summary_title} ({kind2}) using {d}"),
            )
        },
    )
    .await
}

pub async fn acct_delete_ssh_key(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_named_object(Some(payload), "payload"));
    try_out!(super::common::as_confirmed(p.get("confirmed")));
    let kind = try_out!(super::common::as_enum(
        p.get("kind"),
        "kind",
        &["authentication", "signing"]
    ));
    let id = try_out!(super::github::as_num(p.get("id"), "key"));
    let signing = kind == "signing";
    let path = if signing {
        format!("/user/ssh_signing_keys/{id}")
    } else {
        format!("/user/keys/{id}")
    };
    let kind2 = kind.clone();
    // A 404 on delete usually means the key is already gone: that message stays.
    with_user_op(
        env,
        p.get("auth"),
        "delete an SSH key",
        if signing { &SIGNING } else { &SSH },
        false,
        move |c| {
            Box::pin(async move {
                c.rest(
                    "DELETE",
                    &path,
                    RequestOptions {
                        action: Some("delete the SSH key"),
                        ..Default::default()
                    },
                )
                .await
                .map(|_| ())
            })
        },
        move |d| ("Delete SSH key", format!("{kind2} key {id} using {d}")),
    )
    .await
}

pub async fn acct_add_gpg_key(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_named_object(Some(payload), "payload"));
    try_out!(super::common::as_confirmed(p.get("confirmed")));
    let name = try_out!(super::common::as_line(
        p.get("name"),
        "Name",
        StrOpts {
            max: 100,
            ..Default::default()
        }
    ));
    let armored = try_out!(as_string(
        p.get("armored"),
        "Public key",
        StrOpts {
            max: 65_536,
            trim: false,
            ..Default::default()
        }
    ));
    if !armored.contains("-----BEGIN PGP PUBLIC KEY BLOCK-----") {
        return Outcome::Err(Friendly::invalid(
            "Paste an ASCII-armoured PUBLIC key (BEGIN PGP PUBLIC KEY BLOCK)",
        ));
    }
    if armored.contains("PRIVATE KEY") {
        return Outcome::Err(Friendly::invalid(
            "That is a private key — never upload it. Export the public key instead.",
        ));
    }
    let body = json!({ "name": name, "armored_public_key": armored });
    with_user_op(
        env,
        p.get("auth"),
        "add a GPG key",
        &GPG,
        true,
        move |c| {
            Box::pin(async move {
                c.rest(
                    "POST",
                    "/user/gpg_keys",
                    RequestOptions {
                        body: Some(body),
                        action: Some("add the GPG key"),
                        ..Default::default()
                    },
                )
                .await
                .map(|_| ())
            })
        },
        move |d| ("Add GPG key", format!("{name} using {d}")),
    )
    .await
}

pub async fn acct_delete_gpg_key(payload: &Value, env: &Env) -> Outcome {
    let p = try_out!(as_named_object(Some(payload), "payload"));
    try_out!(super::common::as_confirmed(p.get("confirmed")));
    let id = try_out!(super::github::as_num(p.get("id"), "key"));
    let path = format!("/user/gpg_keys/{id}");
    with_user_op(
        env,
        p.get("auth"),
        "delete a GPG key",
        &GPG,
        false,
        move |c| {
            Box::pin(async move {
                c.rest(
                    "DELETE",
                    &path,
                    RequestOptions {
                        action: Some("delete the GPG key"),
                        ..Default::default()
                    },
                )
                .await
                .map(|_| ())
            })
        },
        move |d| ("Delete GPG key", format!("key {id} using {d}")),
    )
    .await
}
