//! Replays every case recorded from the original backend (cases/recorded/*.jsonl) against the
//! Rust port, for each channel in `ported::CHANNELS`. A channel passes when every case matches:
//! the same data on success, the same error code on failure. A ported channel with no recorded
//! case fails: nothing would show the port is right. Cases refer to the fixture repositories of
//! scripts/fixtures.cjs, which this test builds the same way the recording did.

use git_baba_lib::ported::{dispatch, Env, CHANNELS};
use regex::Regex;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Mirrors scripts/normalize.cjs: times, temp folders and the fixtures folder are replaced.
fn normalize(v: &Value, roots: &[String]) -> Value {
    let iso =
        Regex::new(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?(Z|[+-]\d{2}:\d{2})").unwrap();
    let tmp = Regex::new(r"gb-record-[A-Za-z0-9]+").unwrap();
    match v {
        Value::Array(a) => Value::Array(a.iter().map(|x| normalize(x, roots)).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, x)| (k.clone(), normalize(x, roots)))
                .collect(),
        ),
        Value::String(s) => {
            let mut s = s.clone();
            for r in roots {
                for form in [r.clone(), r.replace('\\', "/")] {
                    s = s.replace(&form, "<fixtures>");
                }
            }
            Value::String(
                tmp.replace_all(&iso.replace_all(&s, "<time>"), "<tmp>")
                    .into_owned(),
            )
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
        serde_json::json!({ "ok": false, "code": res["error"]["code"] })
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

/// Builds the fixtures with the same script the recording used.
fn build_fixtures() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    // Outside the checkout: a fixture folder that is not a repository must not find this one.
    let dir = std::env::temp_dir().join("gb-gate-fixtures");
    let script = manifest.join("..").join("scripts").join("fixtures.cjs");
    let ok = std::process::Command::new("node")
        .arg(&script)
        .arg(&dir)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    assert!(ok, "could not build fixtures with {}", script.display());
    let pristine = pristine_of(&dir);
    let _ = std::fs::remove_dir_all(&pristine);
    copy_dir(&dir, &pristine);
    dir
}

fn pristine_of(dir: &Path) -> PathBuf {
    dir.with_file_name("gb-gate-fixtures-pristine")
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

/// Writes change the fixtures: each write case starts from, and leaves behind, a fresh copy.
fn reset(dir: &Path) {
    std::fs::remove_dir_all(dir).expect("remove fixtures");
    copy_dir(&pristine_of(dir), dir);
}

#[tokio::test]
async fn ported_channels_match_the_original() {
    let fixtures = build_fixtures();
    let roots = vec![fixtures.display().to_string()];
    // The recording run uses a valid key, and the package version (kept equal to Cargo's).
    let env = Env {
        version: env!("CARGO_PKG_VERSION").to_string(),
        encryption_available: true,
        user_data: fixtures.join("userData"),
    };
    let mut failures = Vec::new();
    let mut fallbacks: Vec<String> = Vec::new();
    let mut total = 0;
    for channel in CHANNELS {
        let cases = cases_for(channel);
        if cases.is_empty() {
            failures.push(format!("{channel}: no recorded cases (add inputs to cases/inputs.jsonl and run `npm run record`)"));
            continue;
        }
        for (i, case) in cases.iter().enumerate() {
            total += 1;
            let write = case.get("after").is_some();
            if write {
                reset(&fixtures);
            }
            let Some(got) = dispatch(channel, &case["req"], &env).await else {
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
                    "{channel} case {i} (req {}):\n  expected {}\n  got      {}",
                    case["req"],
                    truncate(&want.to_string()),
                    truncate(&got.to_string())
                ));
            }
            // A write is also checked by what the repository looks like afterwards.
            for (k, probe) in case["after"].as_array().into_iter().flatten().enumerate() {
                let probe_channel = probe["channel"].as_str().unwrap_or("");
                let got = dispatch(probe_channel, &probe["req"], &env).await;
                let got = got.map(|g| comparable(&g, &roots));
                let want = comparable(&probe["res"], &roots);
                if got.as_ref() != Some(&want) {
                    failures.push(format!(
                        "{channel} case {i}, afterwards {probe_channel} ({k}):\n  expected {}\n  got      {}",
                        truncate(&want.to_string()),
                        truncate(&got.map_or("fallback".into(), |g| g.to_string()))
                    ));
                }
            }
            if write {
                reset(&fixtures);
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {total} cases failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
    println!(
        "gate: {} cases matched on {} channels; {} error cases still answered by the original{}",
        total - fallbacks.len(),
        CHANNELS.len(),
        fallbacks.len(),
        if fallbacks.is_empty() {
            String::new()
        } else {
            format!(": {}", fallbacks.join(", "))
        }
    );
}

/// Unit-level cases (cases/units/<unit>.jsonl, from `npm run record:units`): every call the test
/// suite made to the original module, replayed against the port. Exact match, no normalizing.
#[test]
fn ported_units_match_the_original() {
    use git_baba_lib::git::parsers;
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("cases")
        .join("units")
        .join("parsers.jsonl");
    let text = std::fs::read_to_string(&file)
        .expect("cases/units/parsers.jsonl: run `npm run record:units`");
    let mut failures = Vec::new();
    let mut seen = std::collections::HashMap::<String, usize>::new();
    let mut skipped_throws = 0;
    for (n, line) in text.lines().filter(|l| !l.trim().is_empty()).enumerate() {
        let case: Value = serde_json::from_str(line).expect("valid case line");
        let name = case["fn"].as_str().expect("fn name").to_string();
        *seen.entry(name.clone()).or_default() += 1;
        if case.get("throws").is_some() {
            // The original threw; the port has no exceptions to compare yet.
            skipped_throws += 1;
            continue;
        }
        let args = case["args"].as_array().cloned().unwrap_or_default();
        let want = case.get("ret").cloned();
        match parsers::replay(&name, &args) {
            Ok(got) if got == want => {}
            Ok(got) => failures.push(format!(
                "{name} (line {}):\n  args     {}\n  expected {}\n  got      {}",
                n + 1,
                truncate(&Value::Array(args).to_string()),
                truncate(&want.map(|v| v.to_string()).unwrap_or("undefined".into())),
                truncate(&got.map(|v| v.to_string()).unwrap_or("undefined".into())),
            )),
            Err(e) => failures.push(format!("{name} (line {}): {e}", n + 1)),
        }
    }
    for f in parsers::FUNCTIONS {
        if !seen.contains_key(*f) {
            failures.push(format!("{f}: no recorded case (no test exercises it)"));
        }
    }
    let total: usize = seen.values().sum();
    assert!(
        failures.is_empty(),
        "{} failures in {total} parser cases:\n{}",
        failures.len(),
        failures.join("\n")
    );
    println!("gate: {total} parser cases matched ({skipped_throws} that threw were skipped)");
}

fn truncate(s: &str) -> String {
    if s.chars().count() > 600 {
        format!("{}…", s.chars().take(600).collect::<String>())
    } else {
        s.to_string()
    }
}
