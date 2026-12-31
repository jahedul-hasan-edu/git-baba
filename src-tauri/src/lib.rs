pub mod git;
pub mod github;
mod host;
mod ipc;
pub mod js;
mod locks;
pub mod notify;
pub mod ported;
pub mod redact;
pub mod secrets;
pub mod security;
pub mod signing;
pub mod ssh_key;
pub mod stores;

use std::path::PathBuf;
use tauri::{Emitter, Manager};

/// What a test of the whole app sets, so it touches nothing of the person's own. Released builds ignore it.
fn test_setting(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|_| cfg!(debug_assertions))
}

/// The same folder older versions used, so their repository list is kept.
fn user_data_dir(app: &tauri::AppHandle) -> PathBuf {
    if let Some(dir) = test_setting("GG_USER_DATA_DIR") {
        return PathBuf::from(dir);
    }
    app.path()
        .config_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("Git Baba")
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let key = test_setting("GG_SECRETS_KEY").or_else(secrets::master_key);
            let env = ported::Env {
                version: env!("CARGO_PKG_VERSION").to_string(),
                encryption_available: key.is_some(),
                user_data: user_data_dir(&handle),
                op_log: None,
                home: None,
                secrets_key: key,
                github_ca: test_setting("GG_GITHUB_CA"),
                host: Some(ported::HostHandle(handle.clone())),
                dev_menus: cfg!(debug_assertions),
            };
            // Accounts found on this PC keep its sign-in (GitHub CLI, Git's credential store).
            tauri::async_runtime::spawn(ported::github::remember_detected(env.clone()));
            // Activity notifications.
            let h = handle.clone();
            ported::notifications::set_emitter(move |v| {
                let _ = h.emit("gg:notify", v);
            });
            tauri::async_runtime::spawn(ported::notifications::run(env.clone()));
            app.manage(ipc::Backend { env });
            Ok(())
        })
        .on_menu_event(|app, event| {
            let id = event.id().as_ref();
            match id {
                "app:restart" if host::may_end(app, "restart") => app.restart(),
                "app:exit" if host::may_end(app, "close") => app.exit(0),
                "app:restart" | "app:exit" => {}
                "app:reload" => {
                    if let Some(w) = app.get_webview_window("main") {
                        let _ = w.eval("location.reload()");
                    }
                }
                #[cfg(debug_assertions)]
                "app:devtools" => {
                    if let Some(w) = app.get_webview_window("main") {
                        if w.is_devtools_open() {
                            w.close_devtools();
                        } else {
                            w.open_devtools();
                        }
                    }
                }
                _ => {
                    if let Some(t) = id.strip_prefix("gb:theme:") {
                        host::sync_theme(app, t);
                    }
                    if let Some(menu_id) = id.strip_prefix("gb:") {
                        let _ = app.emit(
                            "gg:notify",
                            serde_json::json!({ "type": "menu", "id": menu_id }),
                        );
                    }
                }
            }
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if !host::may_end(window.app_handle(), "close") {
                    api.prevent_close();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![ipc::ipc_invoke])
        .build(tauri::generate_context!())
        .expect("error while running Git Baba")
        .run(|_app, event| {
            if let tauri::RunEvent::Exit = event {
                // Integrated terminals' shells end with the app.
                ported::dispose_terminals();
            }
        });
}
