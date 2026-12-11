//! Shell services the sidecar asks for (src/main/host.ts): clipboard, dialogs, opening
//! files and links, trash, window colour, the title-bar menus and quitting.

use serde_json::{json, Value};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, LogicalPosition, Manager, Wry};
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
        // Tauri draws the native frame; there is no overlay to paint yet.
        "window.setTitleBarOverlay" => Ok(Value::Null),
        "menu.popup" => popup_menu(app, args.first().cloned().unwrap_or_default()),
        "app.quit" => {
            app.exit(0);
            Ok(Value::Null)
        }
        _ => Err(format!("unknown host call {method}")),
    }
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

fn popup_menu(app: &AppHandle, opts: Value) -> R {
    let build = || -> tauri::Result<Menu<Wry>> {
        let theme = opts["theme"].as_str().unwrap_or("");
        let menu = Menu::new(app)?;
        let sep = || PredefinedMenuItem::separator(app);
        match opts["id"].as_str().unwrap_or("") {
            "file" => {
                let add = Submenu::with_items(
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
                        theme == *id,
                        None::<&str>,
                    )
                })
                .collect::<tauri::Result<_>>()?;
                let theme_refs: Vec<&dyn tauri::menu::IsMenuItem<Wry>> = themes
                    .iter()
                    .map(|t| t as &dyn tauri::menu::IsMenuItem<Wry>)
                    .collect();
                let theme_menu = Submenu::with_items(app, "Theme", true, &theme_refs)?;
                menu.append(&add)?;
                menu.append(&theme_menu)?;
                menu.append(&item(
                    app,
                    "accounts-hub",
                    "Accounts…",
                    Some("CmdOrCtrl+Shift+A"),
                )?)?;
                menu.append(&sep()?)?;
                menu.append(&item(app, "shortcuts", "Keyboard Shortcuts", None)?)?;
                menu.append(&item(app, "cheatsheet", "Git Cheat Sheet", None)?)?;
                menu.append(&item(app, "practices", "Git Best Practices", None)?)?;
                menu.append(&sep()?)?;
                menu.append(&MenuItem::with_id(
                    app,
                    "app:restart",
                    "Restart",
                    true,
                    None::<&str>,
                )?)?;
                menu.append(&MenuItem::with_id(
                    app,
                    "app:exit",
                    "Exit",
                    true,
                    None::<&str>,
                )?)?;
            }
            "help" => {
                menu.append(&item(app, "help", "Git Help Center", None)?)?;
                menu.append(&item(app, "update", "Check for Updates…", None)?)?;
                menu.append(&sep()?)?;
                menu.append(&item(app, "edition", "Edition & License", None)?)?;
                menu.append(&item(app, "about", "About Git Baba", None)?)?;
            }
            _ => {}
        }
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
