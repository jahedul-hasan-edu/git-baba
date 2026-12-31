//! Shell services the sidecar asks for (src/main/host.ts): clipboard, dialogs, opening
//! files and links, trash, window colour, the title-bar menus and quitting.

use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Emitter, LogicalPosition, Manager, Wry};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

type R = Result<Value, String>;

fn arg_str(args: &[Value], i: usize) -> Result<String, String> {
    args.get(i)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| "bad argument".into())
}

pub async fn call(app: &AppHandle, method: &str, args: &[Value]) -> R {
    match method {
        "clipboard.readText" => Ok(json!(app.clipboard().read_text().unwrap_or_default())),
        "clipboard.writeText" => {
            app.clipboard()
                .write_text(arg_str(args, 0)?)
                .map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "dialog.open" => dialog_open(app, args.first().cloned().unwrap_or_default()).await,
        "dialog.save" => dialog_save(app, args.first().cloned().unwrap_or_default()).await,
        "shell.openExternal" => {
            let url = arg_str(args, 0)?;
            // Same rule as the Electron shell: web links only.
            if !(url.starts_with("https://")
                || url.starts_with("http://")
                || url.starts_with("vscode://"))
            {
                return Err("blocked URL".into());
            }
            app.opener()
                .open_url(url, None::<&str>)
                .map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "shell.openPath" => Ok(json!(
            match app.opener().open_path(arg_str(args, 0)?, None::<&str>) {
                Ok(()) => String::new(),
                Err(e) => e.to_string(),
            }
        )),
        "shell.showItemInFolder" => {
            app.opener()
                .reveal_item_in_dir(arg_str(args, 0)?)
                .map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "shell.trashItem" => {
            let p = arg_str(args, 0)?;
            tokio::task::spawn_blocking(move || trash::delete(p))
                .await
                .map_err(|e| e.to_string())?
                .map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "window.setBackgroundColor" => {
            if let (Some(w), Some(hex)) = (
                app.get_webview_window("main"),
                args.first().and_then(Value::as_str),
            ) {
                if let Some(c) = parse_hex(hex) {
                    let _ = w.set_background_color(Some(c));
                }
            }
            Ok(Value::Null)
        }
        // Tauri draws the native frame and menu bar: follow the page's light or dark colours.
        "window.setTitleBarOverlay" => {
            let dark = args
                .first()
                .and_then(|o| o["color"].as_str())
                .and_then(parse_hex)
                .map(|c| (299 * c.0 as u32 + 587 * c.1 as u32 + 114 * c.2 as u32) / 1000 < 128);
            if let (Some(w), Some(dark)) = (app.get_webview_window("main"), dark) {
                let _ = w.set_theme(Some(if dark {
                    tauri::Theme::Dark
                } else {
                    tauri::Theme::Light
                }));
            }
            if let Some(t) = args.first().and_then(|o| o["theme"].as_str()) {
                sync_theme(app, t);
            }
            Ok(Value::Null)
        }
        "menu.popup" => popup_menu(app, args.first().cloned().unwrap_or_default()),
        "window.control" => {
            if let Some(w) = app.get_webview_window("main") {
                let _ = match args.first().and_then(Value::as_str) {
                    Some("minimize") => w.minimize(),
                    Some("maximize") if w.is_maximized().unwrap_or(false) => w.unmaximize(),
                    Some("maximize") => w.maximize(),
                    Some("close") => w.close(),
                    Some("drag") => w.start_dragging(),
                    _ => Ok(()),
                };
            }
            Ok(Value::Null)
        }
        "app.quit" => {
            if args.first() == Some(&json!(true)) {
                app.restart();
            }
            app.exit(0);
            Ok(Value::Null)
        }
        "app.unsaved" => {
            *UNSAVED.lock().unwrap() = match args.first() {
                Some(Value::Bool(true)) => Unsaved::Edits,
                _ => Unsaved::Nothing,
            };
            Ok(Value::Null)
        }
        _ => Err(format!("unknown host call {method}")),
    }
}

enum Unsaved {
    Nothing,
    Edits,
    /// The interface was asked to ask, at this time.
    Asked(Instant),
}
static UNSAVED: Mutex<Unsaved> = Mutex::new(Unsaved::Nothing);

/// True when the app may end now. With unsaved edits the interface asks first (`how`: "close" or
/// "restart"). A second try goes through: an interface that doesn't answer must not keep the app open.
pub fn may_end(app: &AppHandle, how: &str) -> bool {
    let mut unsaved = UNSAVED.lock().unwrap();
    match *unsaved {
        Unsaved::Nothing => return true,
        Unsaved::Asked(at) if at.elapsed() > Duration::from_secs(5) => return true,
        _ => {}
    }
    if let Unsaved::Edits = *unsaved {
        *unsaved = Unsaved::Asked(Instant::now());
    }
    let _ = app.emit("gg:notify", json!({ "type": "menu", "id": how }));
    false
}

fn parse_hex(hex: &str) -> Option<tauri::window::Color> {
    let h = hex.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(tauri::window::Color(
        (v >> 16) as u8,
        (v >> 8) as u8,
        v as u8,
        255,
    ))
}

fn file_builder(app: &AppHandle, opts: &Value) -> tauri_plugin_dialog::FileDialogBuilder<Wry> {
    let mut b = app.dialog().file();
    if let Some(t) = opts["title"].as_str() {
        b = b.set_title(t);
    }
    if let Some(p) = opts["defaultPath"].as_str() {
        let p = std::path::Path::new(p);
        if p.is_dir() {
            b = b.set_directory(p);
        } else {
            if let Some(d) = p.parent() {
                b = b.set_directory(d);
            }
            if let Some(f) = p.file_name() {
                b = b.set_file_name(f.to_string_lossy());
            }
        }
    }
    for f in opts["filters"].as_array().into_iter().flatten() {
        let exts: Vec<&str> = f["extensions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        b = b.add_filter(f["name"].as_str().unwrap_or(""), &exts);
    }
    b
}

async fn dialog_open(app: &AppHandle, opts: Value) -> R {
    let props: Vec<String> = opts["properties"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    let has = |p: &str| props.iter().any(|x| x == p);
    let (dir, multi) = (has("openDirectory"), has("multiSelections"));
    let b = file_builder(app, &opts);
    let picked = tokio::task::spawn_blocking(move || -> Vec<String> {
        let to_s = |f: tauri_plugin_dialog::FilePath| {
            f.into_path().ok().map(|p| p.to_string_lossy().into_owned())
        };
        match (dir, multi) {
            (true, false) => b
                .blocking_pick_folder()
                .and_then(to_s)
                .into_iter()
                .collect(),
            (true, true) => b
                .blocking_pick_folders()
                .unwrap_or_default()
                .into_iter()
                .filter_map(to_s)
                .collect(),
            (false, false) => b.blocking_pick_file().and_then(to_s).into_iter().collect(),
            (false, true) => b
                .blocking_pick_files()
                .unwrap_or_default()
                .into_iter()
                .filter_map(to_s)
                .collect(),
        }
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(json!({ "canceled": picked.is_empty(), "filePaths": picked }))
}

async fn dialog_save(app: &AppHandle, opts: Value) -> R {
    let b = file_builder(app, &opts);
    let picked = tokio::task::spawn_blocking(move || {
        b.blocking_save_file().and_then(|f| f.into_path().ok())
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(match picked {
        Some(p) => json!({ "canceled": false, "filePath": p.to_string_lossy() }),
        None => json!({ "canceled": true }),
    })
}

/// Menu item ids are "gb:<id>"; lib.rs turns a click into gg:notify {type:'menu', id}.
fn item(
    app: &AppHandle,
    id: &str,
    label: &str,
    accel: Option<&str>,
) -> tauri::Result<MenuItem<Wry>> {
    MenuItem::with_id(app, format!("gb:{id}"), label, true, accel)
}

/// One title-bar menu's items, handed to `add` in order (shared by the pop-ups and the menu bar).
fn fill(
    app: &AppHandle,
    id: &str,
    theme: Option<&str>,
    add: &mut dyn FnMut(&dyn IsMenuItem<Wry>) -> tauri::Result<()>,
) -> tauri::Result<()> {
    let sep = || PredefinedMenuItem::separator(app);
    match id {
        "file" => {
            let add_repo = Submenu::with_items(
                app,
                "Add repository",
                true,
                &[
                    &item(app, "repo-open", "Open existing repository…", None)?,
                    &item(app, "repo-create", "Create repository…", None)?,
                    &item(app, "repo-clone", "Clone repository…", None)?,
                ],
            )?;
            let themes: Vec<CheckMenuItem<Wry>> = [
                ("system", "Auto"),
                ("light", "Light"),
                ("default", "Dusk"),
                ("dark", "Midnight"),
            ]
            .iter()
            .map(|(id, label)| {
                CheckMenuItem::with_id(
                    app,
                    format!("gb:theme:{id}"),
                    *label,
                    true,
                    theme == Some(*id),
                    None::<&str>,
                )
            })
            .collect::<tauri::Result<_>>()?;
            let theme_refs: Vec<&dyn tauri::menu::IsMenuItem<Wry>> = themes
                .iter()
                .map(|t| t as &dyn tauri::menu::IsMenuItem<Wry>)
                .collect();
            let theme_menu = Submenu::with_items(app, "Theme", true, &theme_refs)?;
            add(&add_repo)?;
            add(&theme_menu)?;
            add(&item(
                app,
                "accounts-hub",
                "Accounts…",
                Some("CmdOrCtrl+Shift+A"),
            )?)?;
            add(&sep()?)?;
            add(&item(app, "shortcuts", "Keyboard Shortcuts", None)?)?;
            add(&item(app, "cheatsheet", "Git Cheat Sheet", None)?)?;
            add(&item(app, "practices", "Git Best Practices", None)?)?;
            add(&sep()?)?;
            add(&MenuItem::with_id(
                app,
                "app:restart",
                "Restart",
                true,
                None::<&str>,
            )?)?;
            add(&MenuItem::with_id(
                app,
                "app:exit",
                "Exit",
                true,
                None::<&str>,
            )?)?;
        }
        "view" => {
            add(&MenuItem::with_id(
                app,
                "app:reload",
                "Reload",
                true,
                Some("CmdOrCtrl+R"),
            )?)?;
            add(&MenuItem::with_id(
                app,
                "app:devtools",
                "Developer Tools",
                true,
                Some("F12"),
            )?)?;
        }
        "help" => {
            add(&item(app, "help", "Git Help Center", None)?)?;
            add(&item(app, "update", "Check for Updates…", None)?)?;
            add(&sep()?)?;
            // "&" marks a mnemonic in Windows menus; "&&" shows one ampersand.
            let edition = if cfg!(windows) {
                "Edition && License"
            } else {
                "Edition & License"
            };
            add(&item(app, "edition", edition, None)?)?;
            add(&item(app, "about", "About Git Baba", None)?)?;
        }
        _ => {}
    }
    Ok(())
}

/// Ids of the theme items, as `gb:theme:<id>`.
const THEMES: [&str; 4] = ["system", "light", "default", "dark"];

/// Ticks the current theme in the window menu's Theme submenu, when there is one.
pub fn sync_theme(app: &AppHandle, theme: &str) {
    let Some(bar) = app.menu() else { return };
    let mut stack: Vec<tauri::menu::MenuItemKind<Wry>> = bar.items().unwrap_or_default();
    while let Some(k) = stack.pop() {
        match k {
            tauri::menu::MenuItemKind::Submenu(s) => stack.extend(s.items().unwrap_or_default()),
            tauri::menu::MenuItemKind::Check(c) => {
                if let Some(t) = c.id().as_ref().strip_prefix("gb:theme:") {
                    if THEMES.contains(&t) {
                        let _ = c.set_checked(t == theme);
                    }
                }
            }
            _ => {}
        }
    }
}

fn popup_menu(app: &AppHandle, opts: Value) -> R {
    let build = || -> tauri::Result<Menu<Wry>> {
        let menu = Menu::new(app)?;
        let id = opts["id"].as_str().unwrap_or("");
        fill(app, id, opts["theme"].as_str(), &mut |i| menu.append(i))?;
        Ok(menu)
    };
    let menu = build().map_err(|e| e.to_string())?;
    if let Some(w) = app.get_webview_window("main") {
        let x = opts["x"].as_f64().unwrap_or(0.0);
        let y = opts["y"].as_f64().unwrap_or(0.0);
        w.popup_menu_at(&menu, LogicalPosition::new(x, y))
            .map_err(|e| e.to_string())?;
    }
    Ok(Value::Null)
}
