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
mod sidecar;
pub mod signing;
pub mod ssh_key;
pub mod stores;

use std::path::PathBuf;
use tauri::{Emitter, Manager};

/// Same folder as Electron's app.getPath('userData'), so both shells see one repository list.
fn user_data_dir(app: &tauri::AppHandle) -> PathBuf {
    if cfg!(debug_assertions) {
        if let Ok(dir) = std::env::var("GG_USER_DATA_DIR") {
            return PathBuf::from(dir);
        }
    }
    app.path()
        .config_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("Git Baba")
}

fn sidecar_config(app: &tauri::AppHandle, key_b64: String) -> Option<sidecar::SidecarConfig> {
    // Development: scripts/tauri-dev.cjs sets both. Packaged builds bundle them (Phase 4).
    let runtime = std::env::var_os("GB_SIDECAR_RUNTIME")?;
    let entry = std::env::var_os("GB_SIDECAR_ENTRY")?;
    Some(sidecar::SidecarConfig {
        runtime: runtime.into(),
        entry: entry.into(),
        user_data: user_data_dir(app),
        key_b64,
        version: env!("CARGO_PKG_VERSION").to_string(),
        dev_menus: cfg!(debug_assertions),
    })
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let key = secrets::master_key();
            let env = ported::Env {
                version: env!("CARGO_PKG_VERSION").to_string(),
                encryption_available: key.is_some(),
                user_data: user_data_dir(&handle),
                op_log: None,
                bridge: None,
                home: None,
                secrets_key: key.clone(),
                github_ca: None,
                host: Some(ported::HostHandle(handle.clone())),
                dev_menus: cfg!(debug_assertions),
            };
            let mut env = env;
            let sidecar = match sidecar_config(&handle, key.unwrap_or_default()) {
                Some(cfg) => match tauri::async_runtime::block_on(sidecar::Sidecar::spawn(handle.clone(), cfg)) {
                    Ok(sc) => Some(sc),
                    Err(e) => {
                        eprintln!("git-baba: sidecar failed to start: {e}");
                        None
                    }
                },
                None => {
                    eprintln!("git-baba: GB_SIDECAR_RUNTIME / GB_SIDECAR_ENTRY not set; unported channels are unavailable");
                    None
                }
            };
            // Development only: the vault and token list the sidecar shares (ported/tokens.rs).
            if let Some(sc) = sidecar.clone() {
                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(serde_json::Value, tokio::sync::oneshot::Sender<serde_json::Value>)>();
                env.bridge = Some(tx);
                tauri::async_runtime::spawn(async move {
                    while let Some((req, reply)) = rx.recv().await {
                        let sc = sc.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = reply.send(sc.auth(req).await);
                        });
                    }
                });
            }
            // Activity notifications: Rust polls unless the kill switch sends notify:* to the sidecar.
            if ipc::rust_owns("notify:feed") {
                let h = handle.clone();
                ported::notifications::set_emitter(move |v| {
                    let _ = h.emit("gg:notify", v);
                });
                let poll_env = env.clone();
                tauri::async_runtime::spawn(ported::notifications::run(poll_env));
            }
            app.manage(ipc::Backend { env, sidecar });
            Ok(())
        })
        .on_menu_event(|app, event| {
            let id = event.id().as_ref();
            match id {
                "app:restart" => app.restart(),
                "app:exit" => app.exit(0),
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
                        let _ = app.emit("gg:notify", serde_json::json!({ "type": "menu", "id": menu_id }));
                    }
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
