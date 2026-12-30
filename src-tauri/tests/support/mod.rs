//! What the tests with real servers share: the Node stand-ins and git itself.
#![allow(dead_code)] // each test file uses its own part

use serde_json::Value;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

pub fn script(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("scripts")
        .join(name)
}

pub fn fixture(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(script(name)).unwrap()).unwrap()
}

/// A Node helper that prints "… listening …" once it is ready; stopped at the end of the test.
pub struct Server {
    child: Child,
    pub first: String,
    log: Arc<Mutex<Vec<String>>>,
}

impl Server {
    pub fn start(name: &str, args: &[&str]) -> Self {
        let mut child = Command::new("node")
            .arg(script(name))
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start node");
        let mut out = std::io::BufReader::new(child.stdout.take().unwrap());
        let mut first = String::new();
        out.read_line(&mut first).unwrap();
        assert!(first.contains("listening"), "{name}: {first}");
        let log = Arc::new(Mutex::new(vec![]));
        let sink = log.clone();
        std::thread::spawn(move || {
            for l in out.lines().map_while(Result::ok) {
                sink.lock().unwrap().push(l);
            }
        });
        Server { child, first, log }
    }

    pub fn take_log(&self) -> Vec<String> {
        // The lines come through a pipe: let the last ones arrive.
        std::thread::sleep(std::time::Duration::from_millis(150));
        std::mem::take(&mut self.log.lock().unwrap())
    }

    /// Waits until the server has printed `line`; the log stays as it is.
    pub async fn wait_for(&self, line: &str, limit: std::time::Duration) {
        let until = std::time::Instant::now() + limit;
        while !self.log.lock().unwrap().iter().any(|l| l == line) {
            assert!(std::time::Instant::now() < until, "never came: {line}");
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // The whole tree: `node` may be a launcher (a version manager's shim) with node under it.
        #[cfg(windows)]
        let _ = Command::new("taskkill")
            .args(["/PID", &self.child.id().to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

pub fn commit(dir: &Path, file: &str) -> String {
    std::fs::write(dir.join(file), format!("{file}\n")).unwrap();
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "-m", &format!("Add {file}")]);
    git(dir, &["rev-parse", "HEAD"])
}
