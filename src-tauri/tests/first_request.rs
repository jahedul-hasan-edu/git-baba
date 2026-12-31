//! The app's first web request, before anything else has made one. v1.1.1 closed as it opened: its check for
//! a newer version built an HTTP client while no TLS provider was installed yet.

use git_baba_lib::ported::{dispatch, Env};
use serde_json::{json, Value};
use std::process::Command;

async fn first(channel: &str, payload: Value) {
    let env = Env {
        version: "0.0.0".into(),
        encryption_available: false,
        user_data: std::env::temp_dir().join("git-baba-first-request"),
        op_log: None,
        home: None,
        secrets_key: None,
        github_ca: None,
        host: None,
        dev_menus: false,
    };
    // Any answer will do: without a connection it says so.
    let answer = dispatch(channel, &payload, &env).await.unwrap();
    assert_eq!(answer["ok"], true, "{answer}");
}

#[tokio::test]
#[ignore = "run by each_request_can_be_the_first"]
async fn update_check() {
    first("app:checkUpdate", Value::Null).await;
}

#[tokio::test]
#[ignore = "run by each_request_can_be_the_first"]
async fn web_image() {
    let url = "https://127.0.0.1:9/a.png";
    first("code:remoteImage", json!({ "url": url })).await;
}

/// The provider stays installed for the whole process, so each request gets a process of its own.
#[test]
fn each_request_can_be_the_first() {
    for name in ["update_check", "web_image"] {
        let out = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--ignored"])
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(said.contains("1 passed"), "{name}: {said}");
    }
}
