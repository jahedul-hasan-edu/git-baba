//! The original TypeScript backend (dist/main/main/sidecar.js) as a child process.
//! Every channel not ported to Rust is answered here. Protocol: JSON lines, see src/main/sidecar.ts.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{oneshot, Mutex};

pub struct SidecarConfig {
    /// Node-compatible runtime (node, or electron with ELECTRON_RUN_AS_NODE).
    pub runtime: PathBuf,
    /// Compiled entry point (dist/main/main/sidecar.js).
    pub entry: PathBuf,
    pub user_data: PathBuf,
    pub key_b64: String,
    pub version: String,
    pub dev_menus: bool,
}

pub struct Sidecar {
    stdin: Mutex<ChildStdin>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Value>>>,
    next: AtomicU64,
    alive: AtomicBool,
    _child: Mutex<Child>,
}

pub fn unavailable(message: &str) -> Value {
    json!({ "ok": false, "error": {
        "code": "backend-unavailable", "title": "Backend Not Available",
        "message": message, "reasons": [], "actions": []
    }})
}

impl Sidecar {
    pub async fn spawn(app: AppHandle, cfg: SidecarConfig) -> std::io::Result<Arc<Self>> {
        let mut cmd = Command::new(&cfg.runtime);
        cmd.arg(&cfg.entry)
            .env("ELECTRON_RUN_AS_NODE", "1")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::inherit())
            .kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut child = cmd.spawn()?;
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");

        let me = Arc::new(Sidecar {
            stdin: Mutex::new(stdin),
            pending: Mutex::new(HashMap::new()),
            next: AtomicU64::new(1),
            alive: AtomicBool::new(true),
            _child: Mutex::new(child),
        });

        // The key travels on stdin, never in argv or the environment.
        me.write(&json!({
            "t": "init",
            "userData": cfg.user_data,
            "key": cfg.key_b64,
            "version": cfg.version,
            "secretsDir": "secrets-tauri",
            "devMenus": cfg.dev_menus,
        }))
        .await?;

        let reader = me.clone();
        let history_dir = cfg.user_data.clone();
        tauri::async_runtime::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                match msg["t"].as_str() {
                    Some("result") => {
                        if let Some(id) = msg["id"].as_u64() {
                            if let Some(tx) = reader.pending.lock().await.remove(&id) {
                                let _ = tx.send(msg["res"].clone());
                            }
                        }
                    }
                    Some("event") => {
                        if let Some(ch) = msg["channel"].as_str() {
                            if matches!(ch, "gg:progress" | "gg:notify" | "gg:term") {
                                let _ = app.emit(ch, msg["payload"].clone());
                            }
                        }
                    }
                    // The history is written here, in order: an entry the sidecar made before
                    // answering a call is in the file before that answer is read.
                    Some("host") if msg["method"] == "history.add" => {
                        if let Some(entry) = msg["args"].get(0).filter(|e| e.is_object()) {
                            crate::stores::history::insert(&history_dir, entry.clone());
                        }
                        let id = msg["id"].as_u64().unwrap_or(0);
                        let sc = reader.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = sc.write(&json!({ "t": "hostReply", "id": id, "ok": true, "value": null })).await;
                        });
                    }
                    Some("host") => {
                        let (app, sc) = (app.clone(), reader.clone());
                        tauri::async_runtime::spawn(async move {
                            let id = msg["id"].as_u64().unwrap_or(0);
                            let method = msg["method"].as_str().unwrap_or("").to_string();
                            let args = msg["args"].as_array().cloned().unwrap_or_default();
                            let reply = match crate::host::call(&app, &method, &args).await {
                                Ok(value) => {
                                    json!({ "t": "hostReply", "id": id, "ok": true, "value": value })
                                }
                                Err(e) => {
                                    json!({ "t": "hostReply", "id": id, "ok": false, "error": e })
                                }
                            };
                            let _ = sc.write(&reply).await;
                        });
                    }
                    _ => {}
                }
            }
            // The process ended: fail everything still waiting.
            reader.alive.store(false, Ordering::SeqCst);
            for (_, tx) in reader.pending.lock().await.drain() {
                let _ = tx.send(unavailable(
                    "The background service stopped. Restart Git Baba.",
                ));
            }
        });
        Ok(me)
    }

    async fn write(&self, msg: &Value) -> std::io::Result<()> {
        let mut line = serde_json::to_vec(msg)?;
        line.push(b'\n');
        let mut stdin = self.stdin.lock().await;
        stdin.write_all(&line).await?;
        stdin.flush().await
    }

    /// A sign-in request answered by the original (ported/auth.rs, src/main/sidecar.ts `auth`).
    pub async fn auth(&self, req: Value) -> Value {
        if !self.alive.load(Ordering::SeqCst) {
            return unavailable("The background service stopped. Restart Git Baba.");
        }
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);
        if self
            .write(&json!({ "t": "auth", "id": id, "req": req }))
            .await
            .is_err()
        {
            self.pending.lock().await.remove(&id);
            return unavailable("The background service is not responding.");
        }
        rx.await
            .unwrap_or_else(|_| unavailable("The background service stopped."))
    }

    pub async fn call(&self, channel: &str, payload: Value) -> Value {
        if !self.alive.load(Ordering::SeqCst) {
            return unavailable("The background service stopped. Restart Git Baba.");
        }
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);
        let msg = json!({ "t": "call", "id": id, "channel": channel, "payload": payload });
        if self.write(&msg).await.is_err() {
            self.pending.lock().await.remove(&id);
            return unavailable("The background service is not responding.");
        }
        rx.await
            .unwrap_or_else(|_| unavailable("The background service stopped."))
    }
}
