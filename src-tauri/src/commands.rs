use crate::archive::engine;
use crate::archive::model::{ArchiveInfo, CreateOptions, ExtractOptions, FileEntry, FilePreview, TestReport};
use crate::archive::progress;

fn error_text(err: anyhow::Error) -> String {
    let message = err.to_string();
    if message == "__CANCELLED__" {
        "Cancelled".to_string()
    } else {
        message
    }
}

#[tauri::command]
pub async fn list_archive(path: String, password: String) -> Result<Vec<FileEntry>, String> {
    tauri::async_runtime::spawn_blocking(move || engine::list(&path, &password))
        .await
        .map_err(|e| e.to_string())?
        .map_err(error_text)
}

#[tauri::command]
pub async fn archive_info(path: String, password: String) -> Result<ArchiveInfo, String> {
    tauri::async_runtime::spawn_blocking(move || engine::info(&path, &password))
        .await
        .map_err(|e| e.to_string())?
        .map_err(error_text)
}

#[tauri::command]
pub async fn extract_archive(app: tauri::AppHandle, options: ExtractOptions) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || engine::extract(options, &app))
        .await
        .map_err(|e| e.to_string())?
        .map_err(error_text)
}

#[tauri::command]
pub async fn create_archive(app: tauri::AppHandle, options: CreateOptions) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || engine::create(options, &app))
        .await
        .map_err(|e| e.to_string())?
        .map_err(error_text)
}

#[tauri::command]
pub async fn test_archive(
    app: tauri::AppHandle,
    path: String,
    password: String,
    job_id: String,
) -> Result<TestReport, String> {
    tauri::async_runtime::spawn_blocking(move || engine::test(&path, &password, &job_id, &app))
        .await
        .map_err(|e| e.to_string())?
        .map_err(error_text)
}

#[tauri::command]
pub async fn view_file(
    app: tauri::AppHandle,
    archive_path: String,
    entry_path: String,
    password: String,
) -> Result<FilePreview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        engine::view(&archive_path, &entry_path, &password, &app)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(error_text)
}

#[tauri::command]
pub async fn set_archive_password(
    app: tauri::AppHandle,
    archive_path: String,
    old_password: String,
    new_password: String,
    job_id: String,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        engine::set_password(&archive_path, &old_password, &new_password, &job_id, &app)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(error_text)
}

#[tauri::command]
pub async fn delete_entries(
    app: tauri::AppHandle,
    archive_path: String,
    entries: Vec<String>,
    password: String,
    job_id: String,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        engine::delete(&archive_path, entries, &password, &job_id, &app)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(error_text)
}

#[tauri::command]
pub async fn rename_entry(
    app: tauri::AppHandle,
    archive_path: String,
    from: String,
    to: String,
    password: String,
    job_id: String,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        engine::rename(&archive_path, &from, &to, &password, &job_id, &app)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(error_text)
}

#[tauri::command]
pub async fn find_entries(
    archive_path: String,
    query: String,
    password: String,
) -> Result<Vec<FileEntry>, String> {
    tauri::async_runtime::spawn_blocking(move || engine::find(&archive_path, &query, &password))
        .await
        .map_err(|e| e.to_string())?
        .map_err(error_text)
}

#[tauri::command]
pub async fn cancel_job(job_id: String) -> Result<(), String> {
    progress::cancel_job(&job_id);
    Ok(())
}

#[tauri::command]
pub async fn extract_entry(
    app: tauri::AppHandle,
    archive_path: String,
    entry_path: String,
    password: String,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        engine::extract_entry(&archive_path, &entry_path, &password, &app)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(error_text)
}

#[tauri::command]
pub async fn copy_entries_to_clipboard(
    app: tauri::AppHandle,
    archive_path: String,
    entries: Vec<String>,
    password: String,
    job_id: String,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        engine::copy_to_clipboard(&archive_path, entries, &password, &job_id, &app)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(error_text)
}

#[tauri::command]
pub async fn open_entry(
    app: tauri::AppHandle,
    archive_path: String,
    entry_path: String,
    password: String,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        engine::open_entry(&archive_path, &entry_path, &password, &app)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(error_text)
}

#[tauri::command]
pub async fn open_path(path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || engine::open_path(&path))
        .await
        .map_err(|e| e.to_string())?
        .map_err(error_text)
}
