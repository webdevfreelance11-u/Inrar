pub mod archive;
pub mod commands;

use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use tauri::{Emitter, Manager};

#[derive(Debug, Clone, Serialize)]
struct ContextCommand {
    action: &'static str,
    path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
enum StartupAction {
    OpenFile(String),
    Command(ContextCommand),
}

/// Actions queued before the webview has registered its event listeners.
///
/// The frontend drains this queue once it is ready and whenever the
/// single-instance plugin notifies the running window about a new launch.
#[derive(Default)]
struct PendingStartupActions(Mutex<HashMap<String, Vec<StartupAction>>>);

fn actions_from_values(values: Vec<String>) -> Vec<StartupAction> {
    let mut values = values.into_iter().peekable();
    let mut actions = Vec::new();

    while let Some(arg) = values.next() {
        let action = match arg.as_str() {
            "--extract-here" | "/EXTRACT_HERE" => Some("extract-here"),
            "--extract-to" | "/EXTRACT_TO" => Some("extract-to"),
            "--add-to-archive" | "/ADD_TO_ARCHIVE" => Some("add-to-archive"),
            _ => None,
        };
        if let Some(action) = action {
            if let Some(path) = values.next() {
                actions.push(StartupAction::Command(ContextCommand { action, path }));
            }
        } else if !arg.starts_with('-') && !arg.starts_with('/') {
            actions.push(StartupAction::OpenFile(arg));
        }
    }
    actions
}

fn startup_actions() -> Vec<StartupAction> {
    let values = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().to_string())
        .collect();
    actions_from_values(values)
}

fn queue_actions(app: &tauri::AppHandle, actions: Vec<StartupAction>) {
    if actions.is_empty() {
        return;
    }
    // Hand the actions to one window only ("main" may already be closed).
    let label = if app.get_webview_window("main").is_some() {
        "main".to_string()
    } else {
        app.webview_windows().into_keys().next().unwrap_or_else(|| "main".to_string())
    };
    match app.state::<PendingStartupActions>().0.lock() {
        Ok(mut queue) => queue.entry(label.clone()).or_default().extend(actions),
        Err(err) => {
            eprintln!("InRar: startup action lock poisoned: {}", err);
            return;
        }
    }
    if let Err(err) = app.emit_to(label.as_str(), "startup-actions", ()) {
        eprintln!("InRar: failed to notify the window about startup actions: {}", err);
    }
}

#[tauri::command]
fn take_startup_actions(window: tauri::WebviewWindow) -> Result<Vec<StartupAction>, String> {
    let pending = window.state::<PendingStartupActions>();
    let mut queue = pending.0.lock().map_err(|err| err.to_string())?;
    Ok(queue.remove(window.label()).unwrap_or_default())
}

/// Open another archive in its own window. Must stay `async`: creating a window
/// from a synchronous command deadlocks on Windows.
#[tauri::command]
async fn open_archive_window(
    app: tauri::AppHandle,
    path: String,
    action: Option<String>,
) -> Result<(), String> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let label = format!("archive-{}", number);
    let queued = match action.as_deref() {
        Some("extract-here") => StartupAction::Command(ContextCommand { action: "extract-here", path }),
        Some("extract-to") => StartupAction::Command(ContextCommand { action: "extract-to", path }),
        _ => StartupAction::OpenFile(path),
    };
    app.state::<PendingStartupActions>()
        .0
        .lock()
        .map_err(|err| err.to_string())?
        .insert(label.clone(), vec![queued]);

    let offset = 40.0 + (number % 8) as f64 * 30.0;
    tauri::WebviewWindowBuilder::new(&app, label, tauri::WebviewUrl::App("index.html".into()))
        .title("InRar")
        .inner_size(1000.0, 680.0)
        .min_inner_size(780.0, 520.0)
        .position(offset, offset)
        .decorations(false)
        .build()
        .map_err(|err| err.to_string())?;
    Ok(())
}

fn focus_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Registered before the plugins so that a second instance can queue
        // its file even while the first instance is still starting up.
        .manage(PendingStartupActions::default())
        // The single-instance plugin must be registered first so that a second
        // launch never reaches the rest of the builder.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            focus_main_window(app);
            let values = args.into_iter().skip(1).collect();
            queue_actions(app, actions_from_values(values));
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_shell::init())
        .setup(|app| {
            queue_actions(app.handle(), startup_actions());
            focus_main_window(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            take_startup_actions,
            open_archive_window,
            commands::list_archive,
            commands::archive_info,
            commands::extract_archive,
            commands::create_archive,
            commands::set_archive_password,
            commands::test_archive,
            commands::view_file,
            commands::extract_entry,
            commands::copy_entries_to_clipboard,
            commands::open_entry,
            commands::delete_entries,
            commands::rename_entry,
            commands::find_entries,
            commands::cancel_job,
            commands::open_path,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
