//! Replays every case recorded from the original backend (cases/recorded/*.jsonl) against the
//! Rust port, for each channel in `ported::CHANNELS`. A channel passes when every case matches:
//! the same data on success, the same error code on failure. A ported channel with no recorded
//! case fails: nothing would show the port is right. Cases refer to the fixture repositories of
//! scripts/fixtures.cjs, which this test builds the same way the recording did.

use git_baba_lib::ported::{dispatch, Env, CHANNELS};
use regex::Regex;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// "$fixtures" in a request: this worker's fixtures folder (see record.cjs).
fn with_fixtures(v: &Value, fixtures: &Path) -> Value {
    let root = Value::from(fixtures.display().to_string()).to_string();
    let text = v.to_string().replace("$fixtures", &root[1..root.len() - 1]);
    serde_json::from_str(&text).unwrap()
}

/// Mirrors scripts/normalize.cjs: times, temp folders and the fixtures folder are replaced.
fn normalize(v: &Value, roots: &[String]) -> Value {
    let iso =
        Regex::new(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?(Z|[+-]\d{2}:\d{2})").unwrap();
    let tmp = Regex::new(r"gb-record-[A-Za-z0-9]+").unwrap();
    // Backup folder stamps: toISOString() with ':' and '.' replaced by '-'.
    let stamp = Regex::new(r"\d{4}-\d{2}-\d{2}T\d{2}-\d{2}-\d{2}-\d{3}Z").unwrap();
    // git's transfer speed in progress output depends on load.
    let rate = Regex::new(r"\d+(?:\.\d+)? (?:bytes|KiB|MiB|GiB)/s").unwrap();
    // Backup refs named after the time.
    let backup_stamp = Regex::new(r"(refs/gitbaba/backups/(?:reset|rebase)-)\d{14}").unwrap();
    let backup_ms = Regex::new(r"(refs/gitbaba/backup/[A-Za-z0-9._-]+/)\d{10,}").unwrap();
    match v {
        // JavaScript has one number type: 1 and 1.0 are the same answer.
        Value::Number(n) => match n.as_f64() {
            Some(f) if f.fract() == 0.0 && f.abs() < 9e15 => Value::from(f as i64),
            _ => v.clone(),
        },
        Value::Array(a) => Value::Array(a.iter().map(|x| normalize(x, roots)).collect()),
        // A review's one-time id is random.
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, x)| match x {
                    Value::String(_)
                        if k == "confirmationId" || k == "reviewId" || k == "handle" =>
                    {
                        (k.clone(), Value::from("<id>"))
                    }
                    _ => (k.clone(), normalize(x, roots)),
                })
                .collect(),
        ),
        Value::String(s) => {
            let mut s = s.clone();
            for r in roots {
                for form in [r.clone(), r.replace('\\', "/")] {
                    s = s.replace(&form, "<fixtures>");
                }
            }
            let s = rate
                .replace_all(
                    &tmp.replace_all(
                        &stamp.replace_all(&iso.replace_all(&s, "<time>"), "<time>"),
                        "<tmp>",
                    ),
                    "<rate>",
                )
                .into_owned();
            let s = backup_stamp.replace_all(&s, "${1}<stamp>").into_owned();
            Value::String(backup_ms.replace_all(&s, "${1}<stamp>").into_owned())
        }
        other => other.clone(),
    }
}

/// What must match: the data on success; only the error code on failure (messages may be reworded).
fn comparable(res: &Value, roots: &[String]) -> Value {
    if res["ok"] == Value::Bool(true) {
        // `hasData`: a handler that returns nothing (undefined) sends no `data` at all.
        serde_json::json!({ "ok": true, "hasData": res.get("data").is_some(), "data": normalize(&res["data"], roots) })
    } else {
        // Not the wording (git's own messages differ by version), but what the UI acts on.
        serde_json::json!({
            "ok": false,
            "code": res["error"]["code"],
            "actions": res["error"]["actions"],
            "switchAccount": res["error"]["switchAccount"],
            "pushRules": normalize(&res["error"]["pushRules"], roots),
        })
    }
}

fn cases_for(channel: &str) -> Vec<Value> {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("cases")
        .join("recorded")
        .join(format!("{}.jsonl", channel.replace(':', "__")));
    let Ok(text) = std::fs::read_to_string(&file) else {
        return vec![];
    };
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("valid case line"))
        .collect()
}

/// Builds `n` sets of fixtures (one per worker), in parallel, with the same script the recording
/// used. Built, not copied: a worktree's links hold absolute paths.
fn build_fixtures(n: usize) -> Vec<PathBuf> {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let script = manifest.join("..").join("scripts").join("fixtures.cjs");
    // Outside the checkout: a fixture folder that is not a repository must not find this one.
    let dirs: Vec<PathBuf> = (0..n)
        .map(|w| std::env::temp_dir().join(format!("gb-gate-fixtures-{w}")))
        .collect();
    let children: Vec<_> = dirs
        .iter()
        .map(|d| {
            std::process::Command::new("node")
                .arg(&script)
                .arg(d)
                .spawn()
                .expect("start node")
        })
        .collect();
    for mut c in children {
        let ok = c.wait().map(|s| s.success()).unwrap_or(false);
        assert!(ok, "could not build fixtures with {}", script.display());
    }
    for d in &dirs {
        let pristine = pristine_of(d);
        let _ = std::fs::remove_dir_all(&pristine);
        copy_dir(d, &pristine);
    }
    dirs
}

fn pristine_of(dir: &Path) -> PathBuf {
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    dir.with_file_name(format!("{name}-pristine"))
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let target = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &target);
        } else {
            std::fs::copy(e.path(), &target).unwrap();
        }
    }
}

/// Writes change the fixtures: puts them back as built. Only what differs is touched: files a case
/// added go, files whose size or modification time changed are copied back (git rewrites few
/// files per operation, and copying keeps the modification time).
fn reset(dir: &Path) {
    sync_dir(&pristine_of(dir), dir);
}

fn sync_dir(from: &Path, to: &Path) {
    use std::collections::HashMap;
    let entries = |d: &Path| -> HashMap<std::ffi::OsString, std::fs::Metadata> {
        std::fs::read_dir(d)
            .map(|rd| {
                rd.filter_map(Result::ok)
                    .filter_map(|e| {
                        Some((e.file_name(), std::fs::symlink_metadata(e.path()).ok()?))
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    if !to.is_dir() {
        let _ = std::fs::remove_file(to);
        std::fs::create_dir_all(to).unwrap();
    }
    let want = entries(from);
    for (name, meta) in entries(to) {
        let keep = want.get(&name).is_some_and(|w| w.is_dir() == meta.is_dir());
        if !keep {
            let p = to.join(&name);
            if meta.is_dir() {
                std::fs::remove_dir_all(&p).expect("remove added folder");
            } else {
                remove_file(&p);
            }
        }
    }
    for (name, meta) in want {
        let (src, dst) = (from.join(&name), to.join(&name));
        if meta.is_dir() {
            sync_dir(&src, &dst);
            continue;
        }
        let same = std::fs::metadata(&dst)
            .is_ok_and(|m| m.len() == meta.len() && m.modified().ok() == meta.modified().ok());
        if !same {
            if dst.exists() {
                remove_file(&dst);
            }
            std::fs::copy(&src, &dst).expect("restore fixture file");
        }
    }
}

/// Removes a file, read-only ones too (git's objects are read-only on Windows).
fn remove_file(p: &Path) {
    if std::fs::remove_file(p).is_err() {
        let mut perm = std::fs::metadata(p).expect("fixture file").permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perm.set_readonly(false);
        std::fs::set_permissions(p, perm).expect("make writable");
        std::fs::remove_file(p).expect("remove fixture file");
    }
}

/// The local GitHub stand-in, stopped when the gate ends.
struct StandIn(std::process::Child);

impl StandIn {
    fn start() -> Self {
        let script = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("scripts")
            .join("github-standin.cjs");
        let mut child = std::process::Command::new("node")
            .arg(&script)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            // Not the gate's own: a pipe reading the gate's output would wait for the stand-in too.
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("start the GitHub stand-in");
        // It prints one line once it listens.
        let mut line = String::new();
        std::io::BufRead::read_line(
            &mut std::io::BufReader::new(child.stdout.take().unwrap()),
            &mut line,
        )
        .unwrap();
        assert!(
            line.contains("listening"),
            "the GitHub stand-in did not start: {line}"
        );
        StandIn(child)
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        // The whole tree: `node` may be a launcher (a version manager's shim) with node under it.
        #[cfg(windows)]
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &self.0.id().to_string(), "/T", "/F"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn standin_ca() -> String {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("scripts")
        .join("fixture-github-tls.json");
    let tls: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    tls["ca"].as_str().unwrap().to_string()
}

/// base64(sha256("git-baba fixture secrets key")), as fixtures.cjs.
fn fixture_secrets_key() -> String {
    use base64::Engine;
    use sha2::Digest;
    base64::engine::general_purpose::STANDARD
        .encode(sha2::Sha256::digest(b"git-baba fixture secrets key"))
}

/// `accounts:setActive` (AccountStore.setActive): the default account for new operations.
fn set_active_account(user_data: &Path, id: &Value) {
    let file = user_data.join("accounts.json");
    let mut data: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    data["activeAccountId"] = id.clone();
    std::fs::write(&file, serde_json::to_string_pretty(&data).unwrap()).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn ported_channels_match_the_original() {
    // Fixed commit dates, as in the recording: commits made by a case get the same ids.
    std::env::set_var("GIT_AUTHOR_DATE", "2024-06-01T00:00:00Z");
    std::env::set_var("GIT_COMMITTER_DATE", "2024-06-01T00:00:00Z");
    // An empty home, as the recording's (its fixture home has no global git settings): the
    // user's own global settings never change an answer. SSH channels use their worker's home.
    let home = std::env::temp_dir().join("gb-gate-home");
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join(".gnupg")).unwrap();
    // (Not USERPROFILE: Node's version manager needs the real one to build the fixtures. Git
    // reads HOME and GIT_CONFIG_GLOBAL.)
    std::env::set_var("HOME", &home);
    std::env::set_var("GIT_CONFIG_GLOBAL", home.join(".gitconfig"));
    std::env::set_var("GNUPGHOME", home.join(".gnupg"));
    // The GitHub CLI of the fixtures' home: not signed in, never the user's own login.
    std::env::set_var("GH_CONFIG_DIR", home.join(".gh"));
    std::env::remove_var("GH_TOKEN");
    std::env::remove_var("GITHUB_TOKEN");
    std::env::remove_var("GH_ENTERPRISE_TOKEN");
    // No credential helper, as the recording (record.cjs NO_CREDENTIAL_HELPER).
    std::env::set_var("GIT_CONFIG_COUNT", "1");
    std::env::set_var("GIT_CONFIG_KEY_0", "credential.helper");
    std::env::set_var("GIT_CONFIG_VALUE_0", "");
    // GitHub channels talk to the local stand-in the recording used (scripts/github-standin.cjs).
    let _standin = StandIn::start();
    // GB_GATE_ONLY=pull:,git:fetch replays only those channels (while porting; the gate runs all).
    let only: Vec<String> = std::env::var("GB_GATE_ONLY")
        .map(|v| v.split(',').map(str::to_string).collect())
        .unwrap_or_default();
    let selected: Vec<&'static str> = CHANNELS
        .iter()
        .copied()
        .filter(|c| only.is_empty() || only.iter().any(|o| c.starts_with(o.as_str())))
        .collect();
    // Channels run in parallel workers, each on its own fixtures. A review (commit, push, pull,
    // branch switch / merge / publish / delete) is one per repository and kind across the process,
    // so each of those families stays in one worker. Families are spread by weight: cases, writes counted triple.
    let family = |c: &str| -> String {
        let prefix = c.split(':').next().unwrap_or(c);
        if ["commit", "push", "pull"].contains(&prefix) {
            return prefix.to_string();
        }
        // SSH cases check a repository's saved key with commit:prepare (a commit review).
        if prefix == "ssh" {
            return "commit".to_string();
        }
        // GitHub: the sessions, access checks and metadata the original keeps across cases.
        if prefix == "gh" {
            return "gh".to_string();
        }
        // The branch flows: one review kind each (switch, merge, publish, delete).
        for flow in ["switch", "merge", "publish", "delete"] {
            if c.starts_with(&format!("git:{flow}"))
                && c != "git:switchBranch"
                && c != "git:deleteBranch"
            {
                return flow.to_string();
            }
        }
        c.to_string()
    };
    let mut families: std::collections::BTreeMap<String, (usize, Vec<&'static str>)> =
        Default::default();
    for c in &selected {
        let cases = cases_for(c);
        let weight = cases.len() + 2 * cases.iter().filter(|k| k.get("after").is_some()).count();
        let f = families.entry(family(c)).or_default();
        f.0 += weight;
        f.1.push(c);
    }
    let workers: usize = std::env::var("GB_GATE_WORKERS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(4)
        .clamp(1, families.len().max(1));
    let mut ordered: Vec<_> = families.into_values().collect();
    ordered.sort_by_key(|f| std::cmp::Reverse(f.0));
    let mut bins: Vec<(usize, Vec<&'static str>)> = vec![(0, vec![]); workers];
    for (weight, channels) in ordered {
        let bin = bins.iter_mut().min_by_key(|b| b.0).unwrap();
        bin.0 += weight;
        bin.1.extend(channels);
    }
    let dirs = build_fixtures(workers);
    let mut handles = Vec::new();
    for ((_, channels), dir) in bins.into_iter().zip(dirs) {
        handles.push(tokio::spawn(run_worker(channels, dir)));
    }
    let mut report = Report::default();
    for h in handles {
        let r = h.await.expect("worker");
        report.failures.extend(r.failures);
        report.fallbacks.extend(r.fallbacks);
        report.total += r.total;
        report.reset_time += r.reset_time;
        report.times.extend(r.times);
    }
    let Report {
        failures,
        fallbacks,
        total,
        reset_time,
        mut times,
    } = report;
    times.sort();
    let slowest: Vec<String> = times
        .iter()
        .rev()
        .take(5)
        .map(|(t, c)| format!("{c} {:.0}s", t.as_secs_f64()))
        .collect();
    println!(
        "gate: resets {:.0}s; slowest: {}",
        reset_time.as_secs_f64(),
        slowest.join(", ")
    );
    assert!(
        failures.is_empty(),
        "{} of {total} cases failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
    println!(
        "gate: {} cases matched on {} channels; {} error cases still answered by the original{}",
        total - fallbacks.len(),
        selected.len(),
        fallbacks.len(),
        if fallbacks.is_empty() {
            String::new()
        } else {
            format!(": {}", fallbacks.join(", "))
        }
    );
}

#[derive(Default)]
struct Report {
    failures: Vec<String>,
    fallbacks: Vec<String>,
    total: usize,
    reset_time: std::time::Duration,
    times: Vec<(std::time::Duration, &'static str)>,
}

/// Replays the given channels' cases, in order, on one set of fixtures.
async fn run_worker(channels: Vec<&'static str>, fixtures: PathBuf) -> Report {
    // Operations the port hands to the original's history, compared with a recorded history:list.
    let (op_tx, mut op_rx) = tokio::sync::mpsc::unbounded_channel::<Value>();
    let roots = vec![fixtures.display().to_string()];
    // The recording run uses a valid key, and the package version (kept equal to Cargo's).
    let env = Env {
        version: env!("CARGO_PKG_VERSION").to_string(),
        encryption_available: true,
        user_data: fixtures.join("userData"),
        op_log: Some(op_tx),
        // SSH keys and global git settings of the fixtures, never the user's.
        home: Some(fixtures.join("home")),
        // The fixtures' saved sign-ins (fixtures.cjs SECRETS_KEY), and the stand-in's test CA.
        secrets_key: Some(fixture_secrets_key()),
        github_ca: Some(standin_ca()),
        host: None,
        dev_menus: false,
    };
    let mut failures = Vec::new();
    let mut fallbacks: Vec<String> = Vec::new();
    let mut total = 0;
    let mut reset_time = std::time::Duration::ZERO;
    let mut dirty = false;
    let mut times: Vec<(std::time::Duration, &'static str)> = Vec::new();
    for channel in channels {
        let cases = cases_for(channel);
        if cases.is_empty() {
            failures.push(format!("{channel}: no recorded cases (add inputs to cases/inputs.jsonl and run `npm run record`)"));
            continue;
        }
        let started = std::time::Instant::now();
        for (i, case) in cases.iter().enumerate() {
            total += 1;
            let write = case.get("after").is_some();
            // A case starts from pristine fixtures: restore them after a write changed them.
            if dirty {
                let t = std::time::Instant::now();
                reset(&fixtures);
                reset_time += t.elapsed();
                dirty = false;
            }
            if write {
                while op_rx.try_recv().is_ok() {}
            }
            // Set-up calls (`before`), and "$confirmationId" in the request: see record.cjs.
            let mut confirmation: Option<String> = None;
            let mut backup: Option<String> = None;
            let with_confirmation =
                |v: &Value, id: &Option<String>, bk: &Option<String>| -> Value {
                    let text = v
                        .to_string()
                        .replace(
                            "\"$confirmationId\"",
                            &Value::from(id.clone().unwrap_or_else(|| "none".into())).to_string(),
                        )
                        .replace(
                            "\"$backupRef\"",
                            &Value::from(bk.clone().unwrap_or_else(|| "none".into())).to_string(),
                        );
                    with_fixtures(&serde_json::from_str(&text).unwrap(), &fixtures)
                };
            for b in case["before"].as_array().into_iter().flatten() {
                // Not ported (accounts:*): what it changes, done here.
                if b["channel"] == "accounts:setActive" {
                    set_active_account(&env.user_data, &b["payload"]["accountId"]);
                    continue;
                }
                let req = with_confirmation(&b["payload"], &confirmation, &backup);
                let r = dispatch(b["channel"].as_str().unwrap_or(""), &req, &env).await;
                let data = r.as_ref().map(|r| &r["data"]);
                if let Some(id) =
                    data.and_then(|d| d["confirmationId"].as_str().or(d["reviewId"].as_str()))
                {
                    confirmation = Some(id.to_string());
                }
                if let Some(bk) = data.and_then(|d| d["backupRef"].as_str()) {
                    backup = Some(bk.to_string());
                }
            }
            while op_rx.try_recv().is_ok() {}
            let req = with_confirmation(&case["req"], &confirmation, &backup);
            let Some(got) = dispatch(channel, &req, &env).await else {
                // A git failure the port hands to the original (its error mapping is not ported
                // yet): the app answers right, but this must reach zero before the lift.
                if case["res"]["ok"] == Value::Bool(false) {
                    fallbacks.push(format!(
                        "{channel} case {i} ({})",
                        case["res"]["error"]["code"]
                    ));
                } else {
                    failures.push(format!(
                        "{channel} case {i}: the port fell back to the original"
                    ));
                }
                continue;
            };
            let (want, got) = (comparable(&case["res"], &roots), comparable(&got, &roots));
            if want != got {
                failures.push(format!(
                    "{channel} case {i} (req {}):\n  {}\n  expected {}\n  got      {}",
                    case["req"],
                    first_difference(&want, &got, "$"),
                    truncate(&want.to_string()),
                    truncate(&got.to_string())
                ));
            }
            // A write is also checked by what the repository looks like afterwards.
            for (k, probe) in case["after"].as_array().into_iter().flatten().enumerate() {
                let probe_channel = probe["channel"].as_str().unwrap_or("");
                let (want, got) = if probe_channel == "history:list" {
                    // The history stays in the original: compare what the port sent it.
                    let pick = |e: &Value| serde_json::json!({ "repoName": e["repoName"], "operation": e["operation"], "status": e["status"], "summary": e["summary"] });
                    let want: Vec<Value> = probe["res"]["data"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(pick)
                        .collect();
                    let mut sent = Vec::new();
                    while let Ok(op) = op_rx.try_recv() {
                        sent.insert(0, pick(&op)); // newest first, like the history
                    }
                    (
                        normalize(&Value::Array(want), &roots),
                        Some(normalize(&Value::Array(sent), &roots)),
                    )
                } else {
                    let got = dispatch(
                        probe_channel,
                        &with_fixtures(&probe["req"], &fixtures),
                        &env,
                    )
                    .await;
                    (
                        comparable(&probe["res"], &roots),
                        got.map(|g| comparable(&g, &roots)),
                    )
                };
                if got.as_ref() != Some(&want) {
                    failures.push(format!(
                        "{channel} case {i}, afterwards {probe_channel} ({k}):\n  expected {}\n  got      {}",
                        truncate(&want.to_string()),
                        truncate(&got.map_or("fallback".into(), |g| g.to_string()))
                    ));
                }
            }
            dirty |= write;
        }
        times.push((started.elapsed(), channel));
    }
    Report {
        failures,
        fallbacks,
        total,
        reset_time,
        times,
    }
}

/// Unit-level cases (cases/units/<unit>.jsonl, from `npm run record:units`): every call the test
/// suite made to the original module, replayed against the port. Exact match, no normalizing.
#[test]
fn ported_units_match_the_original() {
    use git_baba_lib::git::{parsers, push_rules};
    use git_baba_lib::security::scanner;
    type Replay = fn(&str, &[Value]) -> Result<Option<Value>, String>;
    let units: [(&str, Replay, &[&str]); 3] = [
        ("parsers", parsers::replay, parsers::FUNCTIONS),
        ("pushRules", push_rules::replay, push_rules::FUNCTIONS),
        ("securityScanner", scanner::replay, scanner::FUNCTIONS),
    ];
    let mut failures = Vec::new();
    let mut total = 0;
    let mut skipped_throws = 0;
    for (unit, replay, functions) in units {
        let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("cases")
            .join("units")
            .join(format!("{unit}.jsonl"));
        let text = std::fs::read_to_string(&file)
            .unwrap_or_else(|_| panic!("cases/units/{unit}.jsonl: run `npm run record:units`"));
        let mut seen = std::collections::HashMap::<String, usize>::new();
        for (n, line) in text.lines().filter(|l| !l.trim().is_empty()).enumerate() {
            let case: Value = serde_json::from_str(line).expect("valid case line");
            let name = case["fn"].as_str().expect("fn name").to_string();
            *seen.entry(name.clone()).or_default() += 1;
            total += 1;
            if case.get("throws").is_some() {
                // The original threw; the port has no exceptions to compare yet.
                skipped_throws += 1;
                continue;
            }
            if !functions.contains(&name.as_str()) {
                continue; // a helper of the module that is not part of the port
            }
            let args = case["args"].as_array().cloned().unwrap_or_default();
            let want = case.get("ret").cloned();
            match replay(&name, &args) {
                Ok(got) if got == want => {}
                Ok(got) => failures.push(format!(
                    "{unit}.{name} (line {}):\n  args     {}\n  expected {}\n  got      {}",
                    n + 1,
                    truncate(&Value::Array(args).to_string()),
                    truncate(&want.map(|v| v.to_string()).unwrap_or("undefined".into())),
                    truncate(&got.map(|v| v.to_string()).unwrap_or("undefined".into())),
                )),
                Err(e) => failures.push(format!("{unit}.{name} (line {}): {e}", n + 1)),
            }
        }
        for f in functions {
            if !seen.contains_key(*f) {
                failures.push(format!(
                    "{unit}.{f}: no recorded case (no test exercises it)"
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} failures in {total} unit cases:\n{}",
        failures.len(),
        failures.join("\n")
    );
    println!("gate: {total} unit cases matched ({skipped_throws} that threw were skipped)");
}

/// Where two values first differ, as a path with both sides (long values are hard to compare).
fn first_difference(a: &Value, b: &Value, at: &str) -> String {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
            keys.sort();
            keys.dedup();
            for k in keys {
                let (u, v) = (
                    x.get(k).unwrap_or(&Value::Null),
                    y.get(k).unwrap_or(&Value::Null),
                );
                if u != v {
                    return first_difference(u, v, &format!("{at}.{k}"));
                }
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (n, (u, v)) in x.iter().zip(y).enumerate() {
                if u != v {
                    return first_difference(u, v, &format!("{at}[{n}]"));
                }
            }
        }
        _ => {}
    }
    format!(
        "differs at {at}: expected {} got {}",
        truncate(&a.to_string()),
        truncate(&b.to_string())
    )
}

fn truncate(s: &str) -> String {
    if s.chars().count() > 600 {
        format!("{}…", s.chars().take(600).collect::<String>())
    } else {
        s.to_string()
    }
}

/// `reset` must leave the fixtures exactly as built, whatever a case did to them.
#[test]
fn reset_restores_the_fixtures_exactly() {
    let root = std::env::temp_dir().join("gb-gate-sync-test");
    let _ = std::fs::remove_dir_all(&root);
    let (live, pristine) = (root.join("live"), root.join("live-pristine"));
    let write = |p: &Path, text: &str| {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    };
    write(&pristine.join("a.txt"), "a");
    write(&pristine.join("sub/b.txt"), "b");
    write(&pristine.join("sub/gone.txt"), "x");
    write(&pristine.join("obj/ro"), "object");
    let mut perm = std::fs::metadata(pristine.join("obj/ro"))
        .unwrap()
        .permissions();
    perm.set_readonly(true);
    std::fs::set_permissions(pristine.join("obj/ro"), perm).unwrap();
    copy_dir(&pristine, &live);
    std::thread::sleep(std::time::Duration::from_millis(20));
    write(&live.join("a.txt"), "A"); // same size, newer time
    std::fs::remove_file(live.join("sub/gone.txt")).unwrap();
    write(&live.join("added.txt"), "new");
    write(&live.join("newdir/x/y.txt"), "y");
    remove_file(&live.join("obj/ro"));
    write(&live.join("obj/ro/inner"), "now a folder");
    std::fs::remove_file(live.join("sub/b.txt")).unwrap();
    std::fs::create_dir_all(live.join("sub/b.txt")).unwrap();
    sync_dir(&pristine, &live);
    fn tree(d: &Path, base: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        let mut es: Vec<_> = std::fs::read_dir(d)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        es.sort();
        for p in es {
            let rel = p.strip_prefix(base).unwrap().display().to_string();
            if p.is_dir() {
                out.push((rel + "/", vec![]));
                tree(&p, base, out);
            } else {
                out.push((rel, std::fs::read(&p).unwrap()));
            }
        }
    }
    let (mut a, mut b) = (vec![], vec![]);
    tree(&pristine, &pristine, &mut a);
    tree(&live, &live, &mut b);
    assert_eq!(a, b);
    let _ = std::fs::remove_dir_all(&root);
}
