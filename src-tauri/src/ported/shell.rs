//! Channels that use the app's shell services: clipboard, dialogs, opening and revealing files,
//! window chrome and menus (src/main/ipc/handlers.ts, extraHandlers.ts, historyHandlers.ts,
//! worktreeHandlers.ts). Each host call answers as the sidecar's host did (host.rs); headless,
//! every call fails as it did in the recording.

use super::common::{
    as_boolean, as_confirmed, as_enum, as_line, as_object, as_string, git_repo, record_operation,
    unexpected, Friendly, Outcome, StrOpts,
};
use super::github::err;
use super::Env;
use crate::git::history::{resolve_inside_repo, HistoryError};
use crate::git::runner::RunOpts;
use crate::git::service::GitService;
use crate::git::staging::back_up;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

macro_rules! tri {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(e) => return Outcome::Err(e),
        }
    };
}

macro_rules! tri_h {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(HistoryError::App(f)) => return Outcome::Err(f),
            Err(HistoryError::Git(e)) => return Outcome::Git(e),
        }
    };
}

fn opts(max: usize) -> StrOpts<'static> {
    StrOpts {
        max,
        ..Default::default()
    }
}

/// A host call whose failure the original let through as a plain Error.
async fn host(env: &Env, channel: &str, method: &str, args: &[Value]) -> Result<Value, Friendly> {
    env.host_call(method, args)
        .await
        .map_err(|e| unexpected(channel, &e))
}

/// A host call the original fired without waiting (`fire`).
fn fire(env: &Env, method: &'static str, args: Vec<Value>) {
    let env = env.clone();
    tokio::spawn(async move {
        let _ = env.host_call(method, &args).await;
    });
}

fn credentials_re() -> &'static regex::Regex {
    static RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        regex::Regex::new(r"gh[pousr]_[A-Za-z0-9]{20,}|github_pat_|PRIVATE KEY").unwrap()
    });
    &RE
}

// ------------------------------------------------------------------ clipboard

pub async fn copy_text(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let text = tri!(as_string(
        p.get("text"),
        "text",
        StrOpts {
            max: 10_000,
            trim: false,
            ..Default::default()
        }
    ));
    if credentials_re().is_match(&text) {
        return Outcome::Err(err(
            "refused",
            "Not Copied",
            "Credentials are not copied through this action.",
            vec![],
        ));
    }
    tri!(host(env, "app:copyText", "clipboard.writeText", &[json!(text)]).await);
    Outcome::Done
}

pub async fn read_clipboard(_payload: &Value, env: &Env) -> Outcome {
    let text = tri!(host(env, "app:readClipboard", "clipboard.readText", &[]).await);
    let t = crate::js::trim(text.as_str().unwrap_or(""));
    let first = t.split('\n').next().unwrap_or("");
    let first = first.strip_suffix('\r').unwrap_or(first);
    Outcome::Ok(json!({ "text": crate::js::slice_utf16(first, 2048) }))
}

/// Everything on the clipboard, up to what a terminal or a file here can take.
pub async fn clipboard_text(_payload: &Value, env: &Env) -> Outcome {
    let text = tri!(host(env, "app:clipboardText", "clipboard.readText", &[]).await);
    Outcome::Ok(json!({ "text": crate::js::slice_utf16(text.as_str().unwrap_or(""), 1_000_000) }))
}

// ------------------------------------------------------------------ app chrome

/// `app:quit`: ends the app, or starts it again, without asking about unsaved edits.
pub async fn quit(payload: &Value, env: &Env) -> Outcome {
    let restart = payload["restart"] == json!(true);
    let env = env.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let _ = env.host_call("app.quit", &[json!(restart)]).await;
    });
    Outcome::Done
}

/// `app:unsaved`: whether the interface holds edits that closing the app would lose.
pub async fn unsaved(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let on = tri!(as_boolean(p.get("unsaved"), "unsaved"));
    tri!(host(env, "app:unsaved", "app.unsaved", &[json!(on)]).await);
    Outcome::Done
}

pub async fn menus(_payload: &Value, env: &Env) -> Outcome {
    Outcome::Ok(if env.dev_menus {
        json!(["file", "view", "help"])
    } else {
        json!(["file", "help"])
    })
}

/// `app:window`: minimise, maximise/restore, close, or start dragging the frameless window.
pub async fn window_control(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let action = tri!(as_enum(
        p.get("action"),
        "action",
        &["minimize", "maximize", "close", "drag"]
    ));
    fire(env, "window.control", vec![json!(action)]);
    Outcome::Done
}

pub async fn menu_popup(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let menu = tri!(as_enum(p.get("menu"), "menu", &["file", "view", "help"]));
    let num = |v: Option<&Value>| match v.and_then(Value::as_f64) {
        Some(n) if n.is_finite() && (0.0..100_000.0).contains(&n) => n,
        _ => 0.0,
    };
    let theme = match p.get("theme") {
        None => None,
        v => Some(tri!(as_enum(
            v,
            "theme",
            &["system", "light", "default", "dark"]
        ))),
    };
    let mut o = json!({ "id": menu, "x": num(p.get("x")), "y": num(p.get("y")) });
    if let Some(t) = theme {
        o["theme"] = json!(t);
    }
    tri!(host(env, "app:menuPopup", "menu.popup", &[o]).await);
    Outcome::Done
}

pub async fn title_bar(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let hex = |v: Option<&Value>| {
        v.and_then(Value::as_str)
            .filter(|s| {
                s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
            })
            .map(str::to_string)
    };
    let (Some(color), Some(symbol)) = (hex(p.get("color")), hex(p.get("symbolColor"))) else {
        return Outcome::Done;
    };
    if cfg!(target_os = "macos") {
        return Outcome::Done;
    }
    let mut overlay = json!({ "color": color, "symbolColor": symbol });
    // The theme id ticks the native menu bar's Theme item (Tauri).
    if let Some(t) = p
        .get("theme")
        .and_then(Value::as_str)
        .filter(|t| ["system", "light", "default", "dark"].contains(t))
    {
        overlay["theme"] = json!(t);
    }
    fire(env, "window.setTitleBarOverlay", vec![overlay]);
    fire(env, "window.setBackgroundColor", vec![json!(color)]);
    Outcome::Done
}

/// Whether a release can be installed on a Mac: its Mac files are added later than the Windows ones.
fn has_mac_files(release: &Value) -> bool {
    let files = release["assets"].as_array().into_iter().flatten();
    files
        .filter_map(|f| f["name"].as_str())
        .any(|name| name.ends_with(".dmg"))
}

/// `app:checkUpdate`: the newest published version of the app on GitHub.
pub async fn check_update(_payload: &Value, env: &Env) -> Outcome {
    const REPO: &str = "jahedul-hasan-edu/git-baba";
    let current = env.version.clone();
    let base = |status: &str, message: Option<&str>| {
        let mut v = json!({ "current": current, "latest": null, "url": null, "notes": null, "publishedAt": null, "status": status });
        if let Some(m) = message {
            v["message"] = json!(m);
        }
        v
    };
    let client = match crate::github::client::client_builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
    {
        Ok(c) => c,
        Err(_) => {
            return Outcome::Ok(base(
                "unknown",
                Some("Could not reach GitHub. Check your connection and try again."),
            ))
        }
    };
    let get = |u: String| {
        let client = client.clone();
        async move {
            let res = client
                .get(u)
                .header("Accept", "application/vnd.github+json")
                .header("User-Agent", "git-baba")
                .send()
                .await
                .map_err(|_| None)?;
            let status = res.status().as_u16();
            if !(200..300).contains(&status) {
                return Err(Some(status));
            }
            let text = res.text().await.map_err(|_| None)?;
            serde_json::from_str::<Value>(&text).map_err(|_| None)
        }
    };
    let parse = |v: &str| -> Vec<i64> {
        let v = v.strip_prefix(['v', 'V']).unwrap_or(v);
        let mut n: Vec<i64> = v
            .split(['.', '-'])
            .take(3)
            .map(|x| crate::js::parse_int(x, 10))
            .map(|f| if f.is_nan() { 0 } else { f as i64 })
            .collect();
        n.resize(3, 0);
        n
    };
    let newer = |a: &str, b: &str| {
        let (x, y) = (parse(a), parse(b));
        (0..3).find(|&i| x[i] != y[i]).is_some_and(|i| x[i] > y[i])
    };
    let outcome: Result<Value, Option<u16>> = async {
        let (mut latest, mut url, mut notes, mut published) = (None, None, None, None);
        let mut ready = true;
        match get(format!(
            "https://api.github.com/repos/{REPO}/releases/latest"
        ))
        .await
        {
            Ok(r) => {
                latest = r["tag_name"].as_str().map(str::to_string);
                url = r["html_url"].as_str().map(str::to_string);
                notes = r["body"]
                    .as_str()
                    .filter(|b| !b.is_empty())
                    .map(|b| crate::js::slice_utf16(b, 4000));
                published = r["published_at"].as_str().map(str::to_string);
                ready = !cfg!(target_os = "macos") || has_mac_files(&r);
            }
            Err(Some(404)) => {
                // No published release yet: the highest version tag.
                let tags: Value = get(format!(
                    "https://api.github.com/repos/{REPO}/tags?per_page=100"
                ))
                .await?;
                let re = regex::Regex::new(r"^v?\d+\.\d+\.\d+$").unwrap();
                for t in tags.as_array().into_iter().flatten() {
                    let n = t["name"].as_str().unwrap_or("");
                    if re.is_match(n) && latest.as_deref().map_or(true, |m| newer(n, m)) {
                        latest = Some(n.to_string());
                    }
                }
                if let Some(l) = &latest {
                    url = Some(format!("https://github.com/{REPO}/releases/tag/{l}"));
                }
            }
            Err(e) => return Err(e),
        }
        let Some(latest) = latest else {
            return Ok(base("unknown", Some("No published version was found yet.")));
        };
        let available = newer(&latest, &current);
        if available && !ready {
            return Ok(base(
                "up-to-date",
                Some(&format!("{latest} is on its way to the Mac.")),
            ));
        }
        let mut v = base(if available { "available" } else { "up-to-date" }, None);
        v["latest"] = json!(latest.strip_prefix(['v', 'V']).unwrap_or(&latest));
        v["url"] = json!(url);
        v["notes"] = json!(notes);
        v["publishedAt"] = json!(published);
        Ok(v)
    }
    .await;
    Outcome::Ok(match outcome {
        Ok(v) => v,
        Err(Some(404 | 403)) => base("unknown", Some("The release page is not reachable (the repository may be private or rate-limited).")),
        Err(_) => base("unknown", Some("Could not reach GitHub. Check your connection and try again.")),
    })
}

// ------------------------------------------------------------------ links

pub async fn open_external(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let raw = tri!(as_line(p.get("url"), "url", opts(2048)));
    let Ok(u) = url::Url::parse(&raw) else {
        return Outcome::Err(Friendly::invalid("Invalid URL"));
    };
    let host_name = u.host_str().unwrap_or("").to_string();
    let mut allowed: Vec<String> = [
        "github.com",
        "docs.github.com",
        "git-scm.com",
        "gitlab.com",
        "bitbucket.org",
        "id.atlassian.com",
        "dev.azure.com",
        "learn.microsoft.com",
        "codeberg.org",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    allowed.extend(super::providers::all(env).iter().filter_map(|c| {
        c["host"]
            .as_str()
            .map(|h| h.split(':').next().unwrap_or("").to_string())
    }));
    allowed.extend(
        super::repos::PROVIDER_WEB_HOSTS
            .lock()
            .unwrap()
            .iter()
            .cloned(),
    );
    let aws = regex::Regex::new(r"^[a-z0-9-]+\.console\.aws\.amazon\.com$").unwrap();
    if aws.is_match(&host_name) {
        allowed.push(host_name.clone());
    }
    allowed.extend(
        crate::stores::repos::list(&env.user_data)
            .iter()
            .filter_map(|r| {
                r["settings"]["apiBaseUrl"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .and_then(|s| url::Url::parse(s).ok())
                    .and_then(|x| x.host_str().map(str::to_string))
            }),
    );
    if u.scheme() != "https" || !allowed.contains(&host_name) {
        return Outcome::Err(Friendly::invalid(
            "Only https links to your Git providers and Git documentation can be opened",
        ));
    }
    tri!(
        host(
            env,
            "shell:openExternal",
            "shell.openExternal",
            &[json!(u.as_str())]
        )
        .await
    );
    Outcome::Done
}

/// `encodeURI`.
fn encode_uri(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b";,/?:@&=+$-_.!~*'()#".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub async fn open_in_editor(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let (repo, _) = tri!(git_repo(&env.user_data, p.get("repoId")));
    // VS Code's own link opens the folder; nothing from the repository is run.
    let mut folder = repo.path.replace('\\', "/");
    if !folder.starts_with('/') {
        folder.insert(0, '/');
    }
    let link = format!("vscode://file{}", encode_uri(&folder));
    if env
        .host_call("shell.openExternal", &[json!(link)])
        .await
        .is_err()
    {
        return Outcome::Err(err(
            "reveal-failed",
            "VS Code Not Found",
            "Install Visual Studio Code (it registers the vscode:// link), then try again.",
            vec![],
        ));
    }
    Outcome::Done
}

/// `path.join(root, ...segments)`.
fn inside(root: &str, segments: &[String]) -> PathBuf {
    let mut p = PathBuf::from(root);
    for s in segments {
        p.push(s);
    }
    p
}

pub async fn graph_reveal(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let (repo, _) = tri!(git_repo(&env.user_data, p.get("repoId")));
    let rel = tri!(as_string(
        p.get("path"),
        "path",
        StrOpts {
            min: 0,
            trim: false,
            ..Default::default()
        }
    ));
    // Files are revealed, never opened; the repository root is a folder, so it is shown.
    let root_only = regex::Regex::new(r"^\.?[\\/]*$").unwrap();
    if root_only.is_match(&rel) {
        let e = tri!(host(env, "graph:reveal", "shell.openPath", &[json!(repo.path)]).await);
        if let Some(m) = e.as_str().filter(|m| !m.is_empty()) {
            return Outcome::Err(err("reveal-failed", "Could Not Open the Folder", m, vec![]));
        }
        return Outcome::Done;
    }
    let segs = tri_h!(resolve_inside_repo(&rel));
    fire(
        env,
        "shell.showItemInFolder",
        vec![json!(inside(&repo.path, &segs).to_string_lossy())],
    );
    Outcome::Done
}

pub async fn worktree_reveal(payload: &Value, env: &Env) -> Outcome {
    let (_, trees, p) = tri!(super::worktrees::trees(env, payload));
    let path = tri!(as_line(p.get("path"), "Worktree", opts(1024)));
    let target = tri_h!(trees.get(&path).await);
    let e = tri!(
        host(
            env,
            "git:worktreeReveal",
            "shell.openPath",
            &[target["path"].clone()]
        )
        .await
    );
    if let Some(m) = e.as_str().filter(|m| !m.is_empty()) {
        return Outcome::Err(unexpected("git:worktreeReveal", m));
    }
    Outcome::Done
}

// ------------------------------------------------------------------ dialogs

/// `path.resolve(p)` for a path a dialog returned.
fn resolved(p: &str) -> String {
    std::path::absolute(p)
        .map(|x| x.to_string_lossy().into_owned())
        .unwrap_or_else(|_| p.to_string())
}

pub async fn pick_directory(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let purpose = tri!(as_enum(
        p.get("purpose"),
        "purpose",
        &["open", "create", "clone-parent"]
    ));
    let title = match purpose.as_str() {
        "open" => "Open existing repository",
        "create" => "Choose or create a project folder",
        _ => "Choose where to clone the repository",
    };
    let o = json!({ "title": title, "properties": ["openDirectory", "createDirectory", "promptToCreate", "dontAddToRecent"] });
    let res = tri!(host(env, "dialog:pickDirectory", "dialog.open", &[o]).await);
    let Some(first) = res["filePaths"][0]
        .as_str()
        .filter(|_| res["canceled"] != json!(true))
    else {
        return Outcome::Ok(Value::Null);
    };
    let chosen = resolved(first);
    let id = super::picks::register(&chosen, &purpose);
    Outcome::Ok(json!({ "selectionId": id, "path": chosen }))
}

pub async fn pick_worktree_dir(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let (repo, _) = tri!(git_repo(&env.user_data, p.get("repoId")));
    let parent = Path::new(&repo.path)
        .parent()
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_else(|| repo.path.clone());
    let o = json!({
        "title": "Choose an empty folder for the new worktree", "defaultPath": parent,
        "properties": ["openDirectory", "createDirectory", "promptToCreate", "dontAddToRecent"],
    });
    let res = tri!(host(env, "history:pickWorktreeDir", "dialog.open", &[o]).await);
    Outcome::Ok(match res["filePaths"][0].as_str() {
        Some(f) if res["canceled"] != json!(true) && !f.is_empty() => json!(f),
        _ => Value::Null,
    })
}

// ------------------------------------------------------------------ patches

/// `git.commitPatch(hash)`: the commit as a mail patch, and a file name for it.
async fn commit_patch(git: &GitService, hash: &str) -> Result<(String, String), HistoryError> {
    crate::git::history::assert_oid(hash)?;
    let patch = git
        .git(
            &["format-patch", "-1", "--stdout", "--no-signature", hash],
            RunOpts {
                max_buffer: Some(64 * 1024 * 1024),
                ..Default::default()
            },
        )
        .await?;
    let subject = git.out(&["show", "-s", "--format=%s", hash]).await?;
    let mut slug = String::new();
    let mut dash = false;
    for c in crate::js::trim(&subject).to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            slug.push(c);
            dash = false;
        } else if !dash {
            slug.push('-');
            dash = true;
        }
    }
    let slug = slug.strip_prefix('-').unwrap_or(&slug);
    let slug = slug.strip_suffix('-').unwrap_or(slug);
    let slug: String = slug.chars().take(52).collect();
    let slug = if slug.is_empty() {
        "commit".into()
    } else {
        slug
    };
    Ok((format!("{}-{slug}.patch", &hash[..8]), patch))
}

fn as_hash(v: Option<&Value>) -> Result<String, Friendly> {
    let re = regex::Regex::new(r"^[0-9a-f]{40}([0-9a-f]{24})?$").unwrap();
    as_string(
        v,
        "commit",
        StrOpts {
            max: 64,
            pattern: Some(&re),
            ..Default::default()
        },
    )
}

pub async fn copy_patch(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let (_, git) = tri!(git_repo(&env.user_data, p.get("repoId")));
    let hash = tri!(as_hash(p.get("hash")));
    let (_, patch) = tri_h!(commit_patch(&git, &hash).await);
    let len = patch.encode_utf16().count();
    if len > 20 * 1024 * 1024 {
        return Outcome::Err(err(
            "too-large",
            "Patch Too Large",
            "This patch is too large for the clipboard. Save it as a file instead.",
            vec![],
        ));
    }
    let creds =
        regex::Regex::new(r"gh[pousr]_[A-Za-z0-9]{20,}|github_pat_|PRIVATE KEY-----").unwrap();
    if creds.is_match(&patch) {
        return Outcome::Err(err(
            "refused",
            "Not Copied",
            "The patch appears to contain credentials, so it was not copied.",
            vec![],
        ));
    }
    fire(env, "clipboard.writeText", vec![json!(patch)]);
    Outcome::Ok(json!({ "bytes": len }))
}

pub async fn save_patch(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let (repo, git) = tri!(git_repo(&env.user_data, p.get("repoId")));
    let hash = tri!(as_hash(p.get("hash")));
    let (file_name, patch) = tri_h!(commit_patch(&git, &hash).await);
    let default = Path::new(&repo.path)
        .parent()
        .unwrap_or(Path::new(&repo.path))
        .join(&file_name);
    let o = json!({
        "title": "Save patch", "defaultPath": default.to_string_lossy(),
        "filters": [{ "name": "Patch", "extensions": ["patch", "diff"] }],
    });
    let res = tri!(host(env, "history:savePatch", "dialog.save", &[o]).await);
    let Some(file) = res["filePath"]
        .as_str()
        .filter(|f| !f.is_empty() && res["canceled"] != json!(true))
    else {
        return Outcome::Ok(Value::Null);
    };
    if let Err(e) = tokio::fs::write(file, patch).await {
        return Outcome::Err(unexpected("history:savePatch", &e.to_string()));
    }
    record_operation(env, &repo, "Create patch", "SUCCESS", file.to_string());
    Outcome::Ok(json!({ "path": file }))
}

// ------------------------------------------------------------------ files in the working copy

fn rel_path(p: &serde_json::Map<String, Value>) -> Result<String, Friendly> {
    Ok(as_string(p.get("path"), "path", opts(1024))?.replace('\\', "/"))
}

pub async fn write_file(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    let (repo, git) = tri!(git_repo(&env.user_data, p.get("repoId")));
    let rel = tri!(rel_path(p));
    let segs = tri_h!(resolve_inside_repo(&rel));
    let full = inside(&repo.path, &segs);
    let create = tri!(as_boolean(p.get("create"), "create"));
    let text = || StrOpts {
        min: 0,
        max: 5 * 1024 * 1024,
        trim: false,
        ..Default::default()
    };
    let mut content = tri!(as_string(p.get("content"), "content", text()));
    // The text the edit started from.
    let original = if create {
        None
    } else {
        Some(tri!(as_string(p.get("original"), "original", text())))
    };
    let existing = tokio::fs::read(&full).await.ok();
    if create && existing.is_some() {
        return Outcome::Err(err(
            "file-exists",
            "File Already Exists",
            format!("{rel} already exists. Open it to edit instead."),
            vec![],
        ));
    }
    if !create && existing.is_none() {
        return Outcome::Err(err(
            "file-missing",
            "File Not Found",
            format!("{rel} no longer exists in your working copy."),
            vec![],
        ));
    }
    // It was shown with its unreadable letters replaced: saving that text would replace them in the file.
    if existing
        .as_ref()
        .is_some_and(|b| std::str::from_utf8(b).is_err())
    {
        return Outcome::Err(err(
            "not-utf8",
            "Not UTF-8 Text",
            format!("{rel} is not UTF-8 text, so saving it here would damage it. Edit it in your editor instead."),
            vec![],
        ));
    }
    // Another program saved the file meanwhile, and its text is not what is being saved.
    let mut replaced = None;
    if let (Some(original), Some(now)) = (&original, &existing) {
        let lines = |s: &str| s.replace("\r\n", "\n");
        let now = lines(&String::from_utf8_lossy(now));
        if now != lines(original) && now != lines(&content) {
            if as_confirmed(p.get("confirmed")).is_err() {
                return Outcome::Err(err(
                    "file-changed",
                    "File Changed",
                    format!("{rel} changed on disk after you opened it, so it was not saved."),
                    vec![],
                ));
            }
            let dir = super::staging::backup_dir(env, &repo.id);
            tri_h!(back_up(Path::new(&repo.path), &segs, &dir, "saved"));
            replaced = Some(dir);
        }
    }
    // Keep Windows line endings when the file already used them.
    if existing
        .as_ref()
        .is_some_and(|b| b.windows(2).any(|w| w == b"\r\n"))
        && !content.contains("\r\n")
    {
        content = content.replace('\n', "\r\n");
    }
    if let Some(d) = full.parent() {
        let _ = tokio::fs::create_dir_all(d).await;
    }
    let written = if create {
        tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&full)
            .await
            .map(|_| ())
            .and(std::fs::write(&full, &content))
    } else {
        tokio::fs::write(&full, &content).await
    };
    if let Err(e) = written {
        return Outcome::Err(unexpected("code:writeFile", &e.to_string()));
    }
    // A file .gitignore excludes is saved to disk only: Git never stages it.
    let is_ignored = git_exit_zero(&git, &segs).await;
    if !is_ignored {
        if let Err(e) = git.stage(&[segs.join("/")]).await {
            return match e {
                HistoryError::App(f) => Outcome::Err(f),
                HistoryError::Git(g) => Outcome::Git(g),
            };
        }
    }
    record_operation(
        env,
        &repo,
        if create { "Create file" } else { "Edit file" },
        "SUCCESS",
        rel,
    );
    match replaced {
        Some(dir) => Outcome::Ok(json!({ "backupDir": dir.display().to_string() })),
        None => Outcome::Done,
    }
}

/// `git check-ignore -q` exited 0: the path is ignored.
async fn git_exit_zero(git: &GitService, segs: &[String]) -> bool {
    git.git_full(
        &["check-ignore", "-q", "--", &segs.join("/")],
        RunOpts {
            ok_exit_codes: vec![1],
            ..Default::default()
        },
    )
    .await
    .is_ok_and(|(_, code)| code == 0)
}

pub async fn delete_file(payload: &Value, env: &Env) -> Outcome {
    let p = tri!(as_object(payload));
    tri!(as_confirmed(p.get("confirmed")));
    let (repo, git) = tri!(git_repo(&env.user_data, p.get("repoId")));
    let rel = tri!(rel_path(p));
    let segs = tri_h!(resolve_inside_repo(&rel));
    let full = inside(&repo.path, &segs);
    let is_file = tokio::fs::symlink_metadata(&full)
        .await
        .is_ok_and(|m| m.is_file());
    if !is_file {
        return Outcome::Err(err(
            "file-missing",
            "File Not Found",
            format!("{rel} is not a file in your working copy."),
            vec![],
        ));
    }
    // Git can't bring back what was never committed.
    let backup_dir = super::staging::backup_dir(env, &repo.id);
    tri_h!(back_up(
        Path::new(&repo.path),
        &segs,
        &backup_dir,
        "deleted"
    ));
    if let Err(e) = tokio::fs::remove_file(&full).await {
        return Outcome::Err(unexpected("code:deleteFile", &e.to_string()));
    }
    // Untracked files have nothing to stage.
    let _ = git.stage(&[segs.join("/")]).await;
    record_operation(env, &repo, "Delete file", "SUCCESS", rel);
    Outcome::Ok(json!({ "backupDir": backup_dir.display().to_string() }))
}

/// `code:remoteImage`: an image a Markdown file links from the web; https only, images only,
/// at most 5 MB, no credentials.
pub async fn remote_image(payload: &Value, _env: &Env) -> Outcome {
    const MAX: usize = 5 * 1024 * 1024;
    let p = tri!(as_object(payload));
    let raw = tri!(as_string(p.get("url"), "url", opts(2048)));
    let Ok(u) = url::Url::parse(&raw) else {
        return Outcome::Ok(Value::Null);
    };
    if u.scheme() != "https" || !u.username().is_empty() || u.password().is_some() {
        return Outcome::Ok(Value::Null);
    }
    let Ok(client) = crate::github::client::client_builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
    else {
        return Outcome::Ok(Value::Null);
    };
    let Ok(res) = client
        .get(u)
        .header("Accept", "image/*")
        .header("User-Agent", "GitBaba")
        .send()
        .await
    else {
        return Outcome::Ok(Value::Null);
    };
    if !res.status().is_success() {
        return Outcome::Ok(Value::Null);
    }
    let header = |n: &str| {
        res.headers()
            .get(n)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string()
    };
    let mime =
        crate::js::trim(header("content-type").split(';').next().unwrap_or("")).to_lowercase();
    let ok = regex::Regex::new(
        r"^image/(png|jpe?g|gif|webp|svg\+xml|bmp|x-icon|vnd\.microsoft\.icon|avif)$",
    )
    .unwrap();
    if !ok.is_match(&mime) {
        return Outcome::Ok(Value::Null);
    }
    let len = crate::js::number(&header("content-length"));
    if len > MAX as f64 {
        return Outcome::Ok(Value::Null);
    }
    let Ok(body) = res.bytes().await else {
        return Outcome::Ok(Value::Null);
    };
    if body.len() > MAX {
        return Outcome::Ok(Value::Null);
    }
    use base64::{engine::general_purpose::STANDARD, Engine};
    Outcome::Ok(json!({ "mime": mime, "base64": STANDARD.encode(&body) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_is_for_the_mac_once_its_mac_files_are_there() {
        let windows = json!({ "assets": [{ "name": "GitBaba-Setup-1.1.0.exe" }, { "name": "SHA256SUMS.txt" }] });
        let both = json!({ "assets": [{ "name": "GitBaba-Setup-1.1.0.exe" }, { "name": "GitBaba-1.1.0-mac-arm64.dmg" }] });
        assert!(!has_mac_files(&windows));
        assert!(has_mac_files(&both));
        assert!(!has_mac_files(&json!({})));
    }
}
