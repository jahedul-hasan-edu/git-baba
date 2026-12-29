//! The integrated terminal (src/main/ipc/terminalHandlers.ts, src/main/terminal/*): a shell in a
//! repository's folder on a pseudo-terminal, its output streamed to the window on `gg:term`.

use super::common::{Friendly, Outcome};
use super::shells::{self, Busy, Shell};
use super::Env;
use once_cell::sync::Lazy;
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

struct Term {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    busy: Arc<AtomicBool>,
    /// A command starts with Enter (the shell itself only reports the next prompt).
    enter: bool,
}

/// Notes whether a command runs in the terminal, and tells the window when that changed.
fn set_busy(env: &Env, id: &str, busy: &AtomicBool, now: bool) {
    if busy.swap(now, Ordering::SeqCst) != now {
        env.emit("gg:term", json!({ "type": "busy", "id": id, "busy": now }));
    }
}

static TERMS: Lazy<Mutex<HashMap<String, Term>>> = Lazy::new(Default::default);
static SEQ: AtomicU64 = AtomicU64::new(0);

fn invalid(m: &str) -> Outcome {
    Outcome::Err(Friendly::invalid(m))
}

/// `dim(v, max)`: a positive whole number up to `max`.
fn dim(v: Option<&Value>, max: u64) -> Option<u16> {
    let n = v?.as_f64()?;
    (n.fract() == 0.0 && n > 0.0 && n <= max as f64).then_some(n as u16)
}

/// `termId(v)`.
fn term_id(v: Option<&Value>) -> Result<String, Friendly> {
    static RE: Lazy<regex::Regex> = Lazy::new(|| regex::Regex::new(r"^t\d{1,9}$").unwrap());
    match v.and_then(Value::as_str) {
        Some(s) if RE.is_match(s) => Ok(s.to_string()),
        _ => Err(Friendly::invalid("Invalid terminal")),
    }
}

fn obj(payload: &Value) -> serde_json::Map<String, Value> {
    payload.as_object().cloned().unwrap_or_default()
}

/// The shell the window asked for by id; none (or "default") means this computer's default one.
async fn pick(id: Option<&Value>) -> Result<Shell, Friendly> {
    let mut all = shells::installed().await;
    let at = match id.and_then(Value::as_str) {
        None | Some("default") => 0,
        Some(id) => all
            .iter()
            .position(|s| s.id == id)
            .ok_or_else(|| Friendly::invalid("This shell is not installed on this computer"))?,
    };
    Ok(all.swap_remove(at))
}

/// The folder of the repository in `payload`.
fn folder(p: &serde_json::Map<String, Value>, env: &Env) -> Result<String, Friendly> {
    let repo = p
        .get("repoId")
        .and_then(Value::as_str)
        .and_then(|id| crate::stores::repos::get(&env.user_data, id))
        .ok_or_else(|| Friendly::invalid("Unknown repository"))?;
    let cwd = repo["path"].as_str().unwrap_or("").to_string();
    if std::path::Path::new(&cwd).exists() {
        Ok(cwd)
    } else {
        Err(Friendly::invalid("The repository folder no longer exists"))
    }
}

/// `term:shells`: what the terminal can run here, the default one first.
pub async fn list(_payload: &Value, _env: &Env) -> Outcome {
    let all: Vec<Value> = shells::installed()
        .await
        .iter()
        .map(|s| json!({ "id": s.id, "name": s.name, "admin": cfg!(windows) && shells::ADMIN.contains(&s.id) }))
        .collect();
    Outcome::Ok(json!(all))
}

/// `term:admin`: the shell in a window of its own, as administrator, once Windows was told yes.
pub async fn admin(payload: &Value, env: &Env) -> Outcome {
    let p = obj(payload);
    let cwd = match folder(&p, env) {
        Ok(c) => c,
        Err(f) => return Outcome::Err(f),
    };
    let id = p.get("shell").and_then(Value::as_str).unwrap_or("");
    open_as_admin(id, &cwd, env).await
}

#[cfg(windows)]
async fn open_as_admin(id: &str, cwd: &str, env: &Env) -> Outcome {
    use tauri::Manager;
    let Some((file, args)) = shells::own_window(id, cwd) else {
        return invalid("This shell cannot be opened as administrator");
    };
    // Windows shows its question in front of the window that asks.
    let owner = env
        .host
        .as_ref()
        .and_then(|h| h.0.get_webview_window("main"))
        .and_then(|w| w.hwnd().ok())
        .map_or(0, |h| h.0 as isize);
    let ran = tokio::task::spawn_blocking(move || shells::run_as_admin(owner, &file, &args)).await;
    match ran {
        Ok(Ok(opened)) => Outcome::Ok(json!({ "opened": opened })),
        Ok(Err(e)) => Outcome::Err(super::common::unexpected("term:admin", &e.to_string())),
        Err(e) => Outcome::Err(super::common::unexpected("term:admin", &e.to_string())),
    }
}

#[cfg(not(windows))]
async fn open_as_admin(_id: &str, _cwd: &str, _env: &Env) -> Outcome {
    invalid("This shell cannot be opened as administrator")
}

/// `terminalEnv(process.env)`: this app's environment without what npm / Volta added to run it.
fn terminal_env() -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = std::env::vars().collect();
    let has = |k: &str| env.iter().any(|(n, v)| n == k && !v.is_empty());
    let from_npm = has("npm_lifecycle_event");
    let from_volta = has("_VOLTA_TOOL_RECURSION");
    if from_npm || from_volta {
        let bin = regex::Regex::new(r"/node_modules/\.bin/?$").unwrap();
        let gyp = regex::Regex::new(r"/node-gyp-bin/?$").unwrap();
        let npm_key = regex::Regex::new(r"(?i)^npm_").unwrap();
        env = env
            .into_iter()
            .filter_map(|(k, v)| {
                if k.eq_ignore_ascii_case("path") {
                    let sep = if v.contains(';') { ';' } else { ':' };
                    let kept: Vec<&str> = v
                        .split(sep)
                        .filter(|dir| {
                            let d = dir.replace('\\', "/").to_lowercase();
                            !(from_volta && d.contains("/volta/tools/image/")
                                || from_npm && (bin.is_match(&d) || gyp.is_match(&d)))
                        })
                        .collect();
                    Some((k, kept.join(&sep.to_string())))
                } else if from_npm && (npm_key.is_match(&k) || k == "INIT_CWD" || k == "NODE") {
                    None
                } else {
                    Some((k, v))
                }
            })
            .filter(|(k, _)| k != "_VOLTA_TOOL_RECURSION")
            .collect();
    }
    env.retain(|(k, _)| k != "ELECTRON_RUN_AS_NODE" && k != "TERM_PROGRAM");
    env.push(("TERM_PROGRAM".into(), "GitBaba".into()));
    env
}

/// Bytes read so far that end in the middle of a UTF-8 character wait for the rest.
fn take_utf8(pending: &mut Vec<u8>) -> String {
    match std::str::from_utf8(pending) {
        Ok(s) => {
            let out = s.to_string();
            pending.clear();
            out
        }
        Err(e) if e.error_len().is_none() => {
            let valid = e.valid_up_to();
            let out = String::from_utf8_lossy(&pending[..valid]).into_owned();
            pending.drain(..valid);
            out
        }
        Err(_) => {
            let out = String::from_utf8_lossy(pending).into_owned();
            pending.clear();
            out
        }
    }
}

pub async fn create(payload: &Value, env: &Env) -> Outcome {
    let p = obj(payload);
    let cwd = match folder(&p, env) {
        Ok(c) => c,
        Err(f) => return Outcome::Err(f),
    };
    let shell = match pick(p.get("shell")).await {
        Ok(s) => s,
        Err(f) => return Outcome::Err(f),
    };
    let cols = dim(p.get("cols"), 1000).unwrap_or(80);
    let rows = dim(p.get("rows"), 500).unwrap_or(24);
    let spawned = (|| -> Result<_, String> {
        let pair = native_pty_system()
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| e.to_string())?;
        let mut cmd = CommandBuilder::new(&shell.file);
        cmd.args(&shell.args);
        cmd.cwd(&cwd);
        cmd.env_clear();
        for (k, v) in terminal_env() {
            cmd.env(k, v);
        }
        for (k, v) in &shell.env {
            cmd.env(k, v);
        }
        cmd.env("TERM", "xterm-256color");
        let child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
        drop(pair.slave);
        let reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let writer = pair.master.take_writer().map_err(|e| e.to_string())?;
        Ok((pair.master, child, reader, writer))
    })();
    let (master, mut child, mut reader, writer) = match spawned {
        Ok(x) => x,
        Err(e) => return Outcome::Err(super::common::unexpected("term:create", &e)),
    };
    let id = format!("t{}", SEQ.fetch_add(1, Ordering::SeqCst) + 1);
    let busy = Arc::new(AtomicBool::new(false));
    #[cfg(unix)]
    let foreground = busy.clone();
    let killer = child.clone_killer();
    TERMS.lock().unwrap().insert(
        id.clone(),
        Term {
            master,
            writer,
            killer,
            busy: busy.clone(),
            enter: shell.busy == Busy::Enter,
        },
    );

    // Output: streamed as it comes; "busy" follows the shell's command markers.
    {
        let marked = shell.busy != Busy::Foreground;
        let env = env.clone();
        let id = id.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            let mut pending: Vec<u8> = Vec::new();
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 {
                    break;
                }
                pending.extend_from_slice(&buf[..n]);
                let data = take_utf8(&mut pending);
                if data.is_empty() {
                    continue;
                }
                if marked {
                    let c = data.rfind("\x1b]633;C");
                    let d = data.rfind("\x1b]633;D");
                    let last = match (c, d) {
                        (Some(a), Some(b)) => Some(a.max(b)),
                        (a, b) => a.or(b),
                    };
                    if let Some(i) = last {
                        let now = data.as_bytes().get(i + 6) == Some(&b'C');
                        set_busy(&env, &id, &busy, now);
                    }
                }
                env.emit("gg:term", json!({ "type": "data", "id": id, "data": data }));
            }
        });
    }
    #[cfg(unix)]
    if let (Busy::Foreground, Some(pid)) = (shell.busy, child.process_id()) {
        watch_foreground(env.clone(), id.clone(), foreground, pid);
    }
    // Exit: the terminal goes away and the window is told its exit code.
    {
        let env = env.clone();
        let id = id.clone();
        std::thread::spawn(move || {
            let code = child.wait().map(|s| s.exit_code()).unwrap_or(1);
            TERMS.lock().unwrap().remove(&id);
            env.emit("gg:term", json!({ "type": "exit", "id": id, "code": code }));
        });
    }
    Outcome::Ok(json!({ "id": id, "cwd": cwd, "shell": shell.name }))
}

/// While a command runs, it has the terminal instead of the shell. Ends with the terminal.
#[cfg(unix)]
fn watch_foreground(env: Env, id: String, busy: Arc<AtomicBool>, shell: u32) {
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(500));
        let front = match TERMS.lock().unwrap().get(&id) {
            Some(t) => t.master.process_group_leader(),
            None => return,
        };
        set_busy(&env, &id, &busy, front.is_some_and(|g| g as u32 != shell));
    });
}

pub async fn write(payload: &Value, env: &Env) -> Outcome {
    let p = obj(payload);
    let data = match p.get("data").and_then(Value::as_str) {
        Some(d) if d.encode_utf16().count() <= 1_000_000 => d.to_string(),
        _ => return invalid("Invalid input"),
    };
    let id = match term_id(p.get("id")) {
        Ok(i) => i,
        Err(f) => return Outcome::Err(f),
    };
    if let Some(t) = TERMS.lock().unwrap().get_mut(&id) {
        if t.enter && data.contains('\r') {
            set_busy(env, &id, &t.busy, true);
        }
        let _ = t.writer.write_all(data.as_bytes());
        let _ = t.writer.flush();
    }
    Outcome::Done
}

pub async fn resize(payload: &Value, _env: &Env) -> Outcome {
    let p = obj(payload);
    let (cols, rows) = (dim(p.get("cols"), 1000), dim(p.get("rows"), 500));
    if let (Some(c), Some(r)) = (cols, rows) {
        let id = match term_id(p.get("id")) {
            Ok(i) => i,
            Err(f) => return Outcome::Err(f),
        };
        if let Some(t) = TERMS.lock().unwrap().get(&id) {
            let _ = t.master.resize(PtySize {
                rows: r.max(1),
                cols: c.max(2),
                pixel_width: 0,
                pixel_height: 0,
            });
        }
    }
    Outcome::Done
}

pub async fn kill(payload: &Value, _env: &Env) -> Outcome {
    let p = obj(payload);
    let id = match term_id(p.get("id")) {
        Ok(i) => i,
        Err(f) => return Outcome::Err(f),
    };
    if let Some(mut t) = TERMS.lock().unwrap().remove(&id) {
        let _ = t.killer.kill();
    }
    Outcome::Done
}

pub async fn busy(_payload: &Value, _env: &Env) -> Outcome {
    let terms = TERMS.lock().unwrap();
    let mut out = serde_json::Map::new();
    let mut ids: Vec<&String> = terms.keys().collect();
    ids.sort_by_key(|i| i[1..].parse::<u64>().unwrap_or(0));
    for id in ids {
        out.insert(id.clone(), json!(terms[id].busy.load(Ordering::SeqCst)));
    }
    Outcome::Ok(Value::Object(out))
}

/// `disposeTerminals()`: every shell ends with the app.
pub fn dispose_all() {
    for (_, mut t) in TERMS.lock().unwrap().drain() {
        let _ = t.killer.kill();
    }
}
