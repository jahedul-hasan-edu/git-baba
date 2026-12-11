//! Replays every case recorded from the original backend (cases/recorded/*.jsonl) against the
//! Rust port, for each channel in `ported::CHANNELS`. A channel passes when every case matches:
//! the same data on success, the same error code on failure. A ported channel with no recorded
//! case fails: nothing would show the port is right.

use git_baba_lib::ported::{dispatch, Env, CHANNELS};
use regex::Regex;
use serde_json::Value;
use std::path::PathBuf;

/// Mirrors scripts/normalize.cjs.
fn normalize(v: &Value) -> Value {
    let iso =
        Regex::new(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?(Z|[+-]\d{2}:\d{2})").unwrap();
    let tmp = Regex::new(r"gb-record-[A-Za-z0-9]+").unwrap();
    match v {
        Value::Array(a) => Value::Array(a.iter().map(normalize).collect()),
        Value::Object(o) => {
            Value::Object(o.iter().map(|(k, x)| (k.clone(), normalize(x))).collect())
        }
        Value::String(s) => Value::String(
            tmp.replace_all(&iso.replace_all(s, "<time>"), "<tmp>")
                .into_owned(),
        ),
        other => other.clone(),
    }
}

/// What must match: the data on success; only the error code on failure (messages may be reworded).
fn comparable(res: &Value) -> Value {
    if res["ok"] == Value::Bool(true) {
        serde_json::json!({ "ok": true, "data": normalize(&res["data"]) })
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

#[tokio::test]
async fn ported_channels_match_the_original() {
    // The recording run uses a valid key, and the package version (kept equal to Cargo's).
    let env = Env {
        version: env!("CARGO_PKG_VERSION").to_string(),
        encryption_available: true,
    };
    let mut failures = Vec::new();
    let mut total = 0;
    for channel in CHANNELS {
        let cases = cases_for(channel);
        if cases.is_empty() {
            failures.push(format!("{channel}: no recorded cases (add inputs to cases/inputs.jsonl and run `npm run record`)"));
            continue;
        }
        for (i, case) in cases.iter().enumerate() {
            total += 1;
            let got = dispatch(channel, &case["req"], &env)
                .await
                .expect("channel is ported");
            let (want, got) = (comparable(&case["res"]), comparable(&got));
            if want != got {
                failures.push(format!(
                    "{channel} case {i}:\n  expected {want}\n  got      {got}"
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {total} cases failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
    println!("gate: {total} cases matched on {} channels", CHANNELS.len());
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
