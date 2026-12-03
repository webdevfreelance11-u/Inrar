pub mod archive;
pub mod commands;

use serde::Serialize;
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
struct PendingStartupActions(Mutex<Vec<StartupAction>>);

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
    match app.try_state::<PendingStartupActions>() {
        Some(pending) => match pending.0.lock() {
            Ok(mut queue) => queue.extend(actions),
            Err(err) => {
                eprintln!("InRar: startup action lock poisoned: {}", err);
                return;
            }
        },
        None => {
            eprintln!("InRar: startup action state is not registered");
            return;
        }
    }
    if let Err(err) = app.emit("startup-actions", ()) {
        eprintln!("InRar: failed to notify the window about startup actions: {}", err);
    }
}

#[tauri::command]
fn take_startup_actions(app: tauri::AppHandle) -> Result<Vec<StartupAction>, String> {
    let pending = app.state::<PendingStartupActions>();
    let mut queue = pending.0.lock().map_err(|err| err.to_string())?;
    Ok(queue.drain(..).collect())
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
