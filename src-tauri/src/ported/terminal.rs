//! The integrated terminal (src/main/ipc/terminalHandlers.ts, src/main/terminal/*): a shell in a
//! repository's folder on a pseudo-terminal, its output streamed to the window on `gg:term`.

use super::common::{Friendly, Outcome};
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
}

static TERMS: Lazy<Mutex<HashMap<String, Term>>> = Lazy::new(Default::default);
static SEQ: AtomicU64 = AtomicU64::new(0);

/// PowerShell reports each command's start (OSC 633;C) and the next prompt (633;D), for "busy".
const PS_INTEGRATION: &str = "$global:__gbP=$function:prompt; function global:prompt { [char]27+']633;D'+[char]7+(& $global:__gbP) }; if (Get-Module PSReadLine) { Set-PSReadLineKeyHandler -Chord Enter -ScriptBlock { [Console]::Write([char]27+']633;C'+[char]7); [Microsoft.PowerShell.PSConsoleReadLine]::AcceptLine() } }";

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

/// `defaultShell()`: PowerShell (with busy reporting) on Windows, the login shell elsewhere.
fn default_shell() -> (String, Vec<String>, bool) {
    if cfg!(windows) {
        let sys = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
        let ps = std::path::Path::new(&sys)
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe");
        let file = if ps.exists() {
            ps.display().to_string()
        } else {
            "powershell.exe".into()
        };
        let args = [
            "-NoLogo",
            "-NoExit",
            "-ExecutionPolicy",
            "RemoteSigned",
            "-Command",
            PS_INTEGRATION,
        ];
        (file, args.iter().map(|s| s.to_string()).collect(), true)
    } else {
        let file = std::env::var("SHELL")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if cfg!(target_os = "macos") {
                    "/bin/zsh".into()
                } else {
                    "/bin/bash".into()
                }
            });
        (file, vec!["-l".into()], false)
    }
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
    let repo = p
        .get("repoId")
        .and_then(Value::as_str)
        .and_then(|id| crate::stores::repos::get(&env.user_data, id));
    let Some(repo) = repo else {
        return invalid("Unknown repository");
    };
    let cwd = repo["path"].as_str().unwrap_or("").to_string();
    if !std::path::Path::new(&cwd).exists() {
        return invalid("The repository folder no longer exists");
    }
    let cols = dim(p.get("cols"), 1000).unwrap_or(80);
    let rows = dim(p.get("rows"), 500).unwrap_or(24);
    let (file, args, integrated) = default_shell();
    let shell_name = std::path::Path::new(&file)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| file.clone());
    let spawned = (|| -> Result<_, String> {
        let pair = native_pty_system()
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| e.to_string())?;
        let mut cmd = CommandBuilder::new(&file);
        cmd.args(&args);
        cmd.cwd(&cwd);
        cmd.env_clear();
        for (k, v) in terminal_env() {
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
    let killer = child.clone_killer();
    TERMS.lock().unwrap().insert(
        id.clone(),
        Term {
            master,
            writer,
            killer,
            busy: busy.clone(),
        },
    );

    // Output: streamed as it comes; "busy" follows PowerShell's command markers.
    {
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
                if integrated {
                    let c = data.rfind("\x1b]633;C");
                    let d = data.rfind("\x1b]633;D");
                    let last = match (c, d) {
                        (Some(a), Some(b)) => Some(a.max(b)),
                        (a, b) => a.or(b),
                    };
                    if let Some(i) = last {
                        let now = data.as_bytes().get(i + 6) == Some(&b'C');
                        if busy.swap(now, Ordering::SeqCst) != now {
                            env.emit("gg:term", json!({ "type": "busy", "id": id, "busy": now }));
                        }
                    }
                }
                env.emit("gg:term", json!({ "type": "data", "id": id, "data": data }));
            }
        });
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
    Outcome::Ok(json!({ "id": id, "cwd": cwd, "shell": shell_name }))
}

pub async fn write(payload: &Value, _env: &Env) -> Outcome {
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
