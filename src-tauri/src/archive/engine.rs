use crate::archive::detect::{detect_format, Format};
use crate::archive::model::{ArchiveInfo, CreateOptions, ExtractOptions, FileEntry, FilePreview, TestReport};
use crate::archive::progress::Progress;
use crate::archive::safe::unique_temp_dir;
use crate::archive::{cab_impl, iso_impl, rar_impl, sevenz_impl, stream_impl, tar_impl, zip_impl};
use anyhow::{anyhow, bail, Context, Result};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use tauri::AppHandle;
use walkdir::WalkDir;

pub(crate) fn password_option(password: &str) -> Option<&str> {
    if password.is_empty() {
        None
    } else {
        Some(password)
    }
}

pub(crate) fn password_error(err: anyhow::Error) -> anyhow::Error {
    let msg = err.to_string().to_lowercase();
    if msg.contains("password")
        || msg.contains("encrypted")
        || msg.contains("wrong pw")
        || msg.contains("aes")
    {
        anyhow!("PASSWORD_REQUIRED: {}", err)
    } else {
        err
    }
}

pub(crate) fn format_unix_seconds(seconds: u64) -> String {
    chrono::DateTime::from_timestamp(seconds as i64, 0)
        .map(|dt| {
            dt.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "-".to_string())
}

pub(crate) fn format_system_time(time: Option<std::time::SystemTime>) -> String {
    match time {
        Some(time) => {
            let dt: chrono::DateTime<chrono::Utc> = time.into();
            dt.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        }
        None => "-".to_string(),
    }
}

pub(crate) fn crc_hex(crc: u32) -> String {
    format!("{:08X}", crc)
}

#[derive(Debug, Clone)]
pub(crate) struct SourceFile {
    pub entry_name: String,
    pub full_path: PathBuf,
    pub size: u64,
    pub is_dir: bool,
}

/// Expand the user's file/folder selections into archive entries.
pub(crate) fn collect_sources(paths: &[String]) -> Result<Vec<SourceFile>> {
    let mut result = Vec::new();
    for raw in paths {
        let path = PathBuf::from(raw);
        if path.is_file() {
            let size = fs::metadata(&path)?.len();
            result.push(SourceFile {
                entry_name: path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .replace('\\', "/"),
                full_path: path,
                size,
                is_dir: false,
            });
        } else if path.is_dir() {
            let parent = path.parent().unwrap_or(&path);
            for item in WalkDir::new(&path) {
                let item = item?;
                let item_path = item.path();
                let name = item_path
                    .strip_prefix(parent)
                    .unwrap_or(item_path)
                    .to_string_lossy()
                    .replace('\\', "/");
                let meta = item.metadata()?;
                result.push(SourceFile {
                    entry_name: name,
                    full_path: item_path.to_path_buf(),
                    size: if meta.is_file() { meta.len() } else { 0 },
                    is_dir: meta.is_dir(),
                });
            }
        } else {
            bail!("File not found: {}", raw);
        }
    }
    Ok(result)
}

pub(crate) struct ProgressReader<'a, R: Read> {
    inner: R,
    progress: &'a mut Progress,
    label: String,
    base: u64,
    done: u64,
}

impl<'a, R: Read> ProgressReader<'a, R> {
    pub fn new(inner: R, progress: &'a mut Progress, label: String, base: u64) -> Self {
        Self {
            inner,
            progress,
            label,
            base,
            done: 0,
        }
    }
}

impl<R: Read> Read for ProgressReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let read = self.inner.read(buf)?;
        if read > 0 {
            self.done += read as u64;
            self.progress
                .tick(self.base + self.done, &self.label)
                .map_err(|e| std::io::Error::other(e.to_string()))?;
        }
        Ok(read)
    }
}

pub(crate) fn total_source_size(sources: &[SourceFile]) -> u64 {
    sources.iter().map(|s| s.size).sum()
}

fn mime_for(name: &str) -> &'static str {
    let ext = Path::new(name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "txt" | "log" | "md" | "csv" | "ini" | "xml" | "json" | "yaml" | "yml" => "text/plain",
        "html" | "htm" => "text/html",
        "rs" | "ts" | "tsx" | "js" | "jsx" | "c" | "cpp" | "h" | "hpp" | "py" | "java" => "text/plain",
        _ => "application/octet-stream",
    }
}

fn is_probably_text(name: &str, bytes: &[u8]) -> bool {
    let mime = mime_for(name);
    if mime.starts_with("text/") || mime == "image/svg+xml" {
        return true;
    }
    if Path::new(name).extension().is_none() {
        return std::str::from_utf8(bytes).is_ok();
    }
    false
}

pub fn list(path: &str, password: &str) -> Result<Vec<FileEntry>> {
    let format = detect_format(path)?;
    let password = password_option(password);
    let result = match format {
        Format::Zip | Format::Jar => zip_impl::list(path, password),
        Format::Rar => rar_impl::list(path, password),
        Format::SevenZ => sevenz_impl::list(path, password),
        Format::Tar | Format::TarGz | Format::TarBz2 | Format::TarXz | Format::TarZst => {
            tar_impl::list(path, format)
        }
        Format::Iso => iso_impl::list(path),
        Format::Cab => cab_impl::list(path),
        Format::Gz | Format::Bz2 | Format::Xz | Format::Zst => stream_impl::list(path, format),
        Format::Unknown => bail!(
            "Unsupported archive format. InRar could not identify this file from its magic bytes."
        ),
    };
    result.map_err(password_error)
}

pub fn info(path: &str, password: &str) -> Result<ArchiveInfo> {
    let format = detect_format(path)?;
    let entries = list(path, password)?;
    let total_size: u64 = entries.iter().filter(|e| !e.is_dir).map(|e| e.size).sum();
    let packed_entries: u64 = entries.iter().map(|e| e.compressed_size).sum();
    let file_size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let packed_size = if packed_entries > 0 {
        packed_entries
    } else {
        file_size
    };
    let ratio = if total_size > 0 {
        (packed_size as f64 / total_size as f64) * 100.0
    } else {
        0.0
    };
    let comment = match format {
        Format::Zip | Format::Jar => zip_impl::read_comment(path)?,
        _ => String::new(),
    };
    let encrypted = match format {
        Format::Zip | Format::Jar => zip_impl::has_encrypted_entries(path).unwrap_or(false),
        Format::Rar => false,
        Format::SevenZ => sevenz_impl::list(path, None).is_err(),
        _ => false,
    };
    Ok(ArchiveInfo {
        path: path.to_string(),
        format: format.display().to_string(),
        file_size,
        entries: entries.len(),
        total_size,
        packed_size,
        ratio,
        comment,
        encrypted,
    })
}

pub fn create(options: CreateOptions, app: &AppHandle) -> Result<String> {
    let mut progress = Progress::new(app, &options.job_id, "create");
    let total = total_source_size(&collect_sources(&options.paths)?);
    progress.set_total(total);
    let result = (|| -> Result<String> {
        if options.append && Path::new(&options.output).exists() {
            let format = detect_format(&options.output)?;
            if format.is_zip_like() {
                zip_impl::append(
                    &options.output,
                    &options.paths,
                    password_option(&options.password),
                    &options.prefix,
                    &mut progress,
                )?;
            } else {
                bail!("Adding to an existing archive is currently supported for ZIP archives only.");
            }
        } else {
            match options.format.as_str() {
                "zip" => zip_impl::create(
                    &options.paths,
                    &options.output,
                    options.compression_level,
                    password_option(&options.password),
                    &options.prefix,
                    &mut progress,
                )?,
                "7z" => sevenz_impl::create(
                    &options.paths,
                    &options.output,
                    options.compression_level,
                    password_option(&options.password),
                    &mut progress,
                )?,
                "rar" => bail!("RAR archives cannot be created because the RAR format is proprietary."),
                format if tar_impl::supports_create(format) => tar_impl::create(
                    &options.paths,
                    &options.output,
                    format,
                    options.compression_level,
                    &mut progress,
                )?,
                other => bail!("Unsupported create format: {}", other),
            }
        }

        if options.split_volumes > 0 {
            split_output(&options.output, options.split_volumes * 1024 * 1024)?;
        }

        progress.finish("done", &format!("Created {}", options.output));
        Ok(format!("Created {}", options.output))
    })();

    if let Err(err) = &result {
        let status = if err.to_string() == "__CANCELLED__" {
            "cancelled"
        } else {
            "error"
        };
        progress.finish(status, &err.to_string());
    }
    result
}

pub fn extract(options: ExtractOptions, app: &AppHandle) -> Result<String> {
    let mut progress = Progress::new(app, &options.job_id, "extract");
    let total: u64 = list(&options.archive_path, &options.password)?
        .iter()
        .filter(|e| !e.is_dir)
        .filter(|e| options.entries.is_empty() || options.entries.iter().any(|p| entry_matches(p, &e.path)))
        .map(|e| e.size)
        .sum();
    progress.set_total(total);

    let result = (|| -> Result<String> {
        let mut output_dir = PathBuf::from(&options.output_dir);
        if options.create_archive_folder {
            let name = Path::new(&options.archive_path)
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy();
            output_dir.push(name.as_ref());
        }
        fs::create_dir_all(&output_dir)?;

        let format = detect_format(&options.archive_path)?;
        let password = password_option(&options.password);
        let selected: Vec<String> = options
            .entries
            .iter()
            .map(|e| crate::archive::safe::normalize_entry_name(e))
            .collect();
        let overwrite = options.overwrite.as_str();

        match format {
            Format::Zip | Format::Jar => zip_impl::extract(
                &options.archive_path,
                &output_dir,
                password,
                &selected,
                overwrite,
                &mut progress,
            ),
            Format::Rar => rar_impl::extract(
                &options.archive_path,
                &output_dir,
                password,
                &selected,
                overwrite,
                &mut progress,
            ),
            Format::SevenZ => sevenz_impl::extract(
                &options.archive_path,
                &output_dir,
                password,
                &selected,
                overwrite,
                &mut progress,
            ),
            Format::Tar | Format::TarGz | Format::TarBz2 | Format::TarXz | Format::TarZst => {
                tar_impl::extract(
                    &options.archive_path,
                    &output_dir,
                    format,
                    &selected,
                    overwrite,
                    &mut progress,
                )
            }
            Format::Iso => iso_impl::extract(
                &options.archive_path,
                &output_dir,
                &selected,
                overwrite,
                &mut progress,
            ),
            Format::Cab => cab_impl::extract(
                &options.archive_path,
                &output_dir,
                &selected,
                overwrite,
                &mut progress,
            ),
            Format::Gz | Format::Bz2 | Format::Xz | Format::Zst => stream_impl::extract(
                &options.archive_path,
                &output_dir,
                format,
                overwrite,
                &mut progress,
            ),
            Format::Unknown => bail!("Unsupported archive format."),
        }
        .map_err(password_error)?;

        progress.finish("done", "Extraction complete");
        Ok(format!("Extracted to {}", output_dir.display()))
    })();

    if let Err(err) = &result {
        let status = if err.to_string() == "__CANCELLED__" {
            "cancelled"
        } else {
            "error"
        };
        progress.finish(status, &err.to_string());
    }
    result
}

fn entry_matches(selected: &str, entry: &str) -> bool {
    let selected = crate::archive::safe::normalize_entry_name(selected).trim_end_matches('/').to_string();
    let entry = crate::archive::safe::normalize_entry_name(entry).trim_end_matches('/').to_string();
    entry == selected || entry.starts_with(&format!("{}/", selected))
}

pub fn test(path: &str, password: &str, job_id: &str, app: &AppHandle) -> Result<TestReport> {
    use std::time::Instant;
    let start = Instant::now();
    let mut progress = Progress::new(app, job_id, "test");
    let entries = list(path, password)?;
    progress.set_total(entries.iter().filter(|e| !e.is_dir).map(|e| e.size).sum());

    let result = (|| -> Result<TestReport> {
        let format = detect_format(path)?;
        let password = password_option(password);
        let report = match format {
            Format::Zip | Format::Jar => zip_impl::test(path, password, &mut progress),
            Format::Rar => rar_impl::test(path, password, &mut progress),
            Format::SevenZ => sevenz_impl::test(path, password, &mut progress),
            Format::Tar | Format::TarGz | Format::TarBz2 | Format::TarXz | Format::TarZst => {
                tar_impl::test(path, format, &mut progress)
            }
            Format::Iso => iso_impl::test(path, &mut progress),
            Format::Cab => cab_impl::test(path, &mut progress),
            Format::Gz | Format::Bz2 | Format::Xz | Format::Zst => {
                stream_impl::test(path, format, &mut progress)
            }
            Format::Unknown => bail!("Unsupported archive format."),
        }?;
        Ok(report)
    })();

    let mut report = match result {
        Ok(report) => report,
        Err(err) => TestReport {
            ok: false,
            tested: 0,
            failures: vec![err.to_string()],
            elapsed_ms: start.elapsed().as_millis() as u64,
        },
    };
    report.elapsed_ms = start.elapsed().as_millis() as u64;
    let status = if report.ok { "done" } else { "error" };
    progress.finish(status, &format!("Tested {} entries", report.tested));
    Ok(report)
}

pub fn find(path: &str, query: &str, password: &str) -> Result<Vec<FileEntry>> {
    let all = list(path, password)?;
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Ok(all);
    }
    Ok(all
        .into_iter()
        .filter(|entry| entry.name.to_lowercase().contains(&needle) || entry.path.to_lowercase().contains(&needle))
        .collect())
}

pub fn set_password(
    path: &str,
    old_password: &str,
    new_password: &str,
    job_id: &str,
    app: &AppHandle,
) -> Result<String> {
    let format = detect_format(path)?;
    let mut progress = Progress::new(app, job_id, "delete");
    let result = match format {
        Format::Zip | Format::Jar => zip_impl::set_password(
            path,
            password_option(old_password),
            password_option(new_password),
            &mut progress,
        ),
        other => bail!(
            "Changing the archive password is supported for ZIP archives only (this is {}).",
            other.display()
        ),
    };
    match result {
        Ok(()) => {
            let message = if new_password.is_empty() {
                "Archive password removed".to_string()
            } else {
                "Archive protected with a password".to_string()
            };
            progress.finish("done", &message);
            Ok(message)
        }
        Err(err) => {
            progress.finish("error", &err.to_string());
            Err(password_error(err))
        }
    }
}

pub fn delete(path: &str, entries: Vec<String>, password: &str, job_id: &str, app: &AppHandle) -> Result<String> {
    let mut progress = Progress::new(app, job_id, "delete");
    let format = detect_format(path)?;
    let result = match format {
        Format::Zip | Format::Jar => zip_impl::delete(path, &entries, password_option(password), &mut progress),
        other => bail!(
            "Deleting files is not supported for {} archives. ZIP archives are supported.",
            other.display()
        ),
    };
    match &result {
        Ok(()) => progress.finish("done", "Files deleted"),
        Err(err) => progress.finish("error", &err.to_string()),
    }
    result.map(|_| "Files deleted".to_string()).map_err(password_error)
}

pub fn rename(path: &str, from: &str, to: &str, password: &str, job_id: &str, app: &AppHandle) -> Result<String> {
    let format = detect_format(path)?;
    match format {
        Format::Zip | Format::Jar => {
            let mut progress = Progress::new(app, job_id, "delete");
            zip_impl::rename(path, from, to, password_option(password), &mut progress)
                .map_err(password_error)?;
            progress.finish("done", "File renamed");
            Ok("File renamed".to_string())
        }
        other => bail!(
            "Renaming files is not supported for {} archives. ZIP archives are supported.",
            other.display()
        ),
    }
}

pub fn view(
    archive_path: &str,
    entry_path: &str,
    password: &str,
    app: &AppHandle,
) -> Result<FilePreview> {
    let temp = unique_temp_dir("view")?;
    let result = (|| -> Result<FilePreview> {
        let options = ExtractOptions {
            archive_path: archive_path.to_string(),
            output_dir: temp.to_string_lossy().to_string(),
            password: password.to_string(),
            entries: vec![entry_path.to_string()],
            overwrite: "overwrite".to_string(),
            create_archive_folder: false,
            job_id: format!("view-{}", std::process::id()),
        };
        extract(options, app)?;

        let relative = crate::archive::safe::clean_relative(entry_path)?;
        let candidate = temp.join(&relative);
        let mut candidates = vec![candidate];
        // Single-stream formats and some 7z writers strip the outer folder.
        candidates.push(temp.join(relative.file_name().unwrap_or_default()));
        let file_path = candidates
            .into_iter()
            .find(|p| p.is_file())
            .ok_or_else(|| anyhow!("Could not find the requested file after extraction"))?;

        let name = file_path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let size = fs::metadata(&file_path)?.len();
        let file = File::open(&file_path)?;
        let mut buffer = Vec::new();
        let read = file.take(16 * 1024 * 1024).read_to_end(&mut buffer)?;
        let truncated = read == 16 * 1024 * 1024;
        let mime = mime_for(&name);
        let is_text = is_probably_text(&name, &buffer);
        let text = if is_text {
            let limit = buffer.len().min(512 * 1024);
            String::from_utf8_lossy(&buffer[..limit]).to_string()
        } else {
            String::new()
        };
        let base64 = if is_text {
            String::new()
        } else {
            encode_base64(&buffer)
        };
        Ok(FilePreview {
            name,
            mime: mime.to_string(),
            is_text,
            text,
            base64,
            size,
            truncated,
        })
    })();
    let _ = fs::remove_dir_all(&temp);
    result.map_err(password_error)
}

pub(crate) fn split_output(path: &str, chunk_size: u64) -> Result<()> {
    if chunk_size == 0 {
        return Ok(());
    }
    let input = Path::new(path);
    let mut file = File::open(input)?;
    let total = file.metadata()?.len();
    if total <= chunk_size {
        return Ok(());
    }

    let stem = input
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let ext = input
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let parent = input.parent().unwrap_or_else(|| Path::new("."));

    let mut buffer = vec![0u8; 1024 * 1024];
    let mut index = 1u64;
    let mut remaining = total;
    while remaining > 0 {
        let want = chunk_size.min(remaining) as usize;
        let mut written = 0usize;
        while written < want {
            let chunk_end = (want - written).min(buffer.len());
            let n = file.read(&mut buffer[..chunk_end])?;
            if n == 0 {
                break;
            }
            written += n;
        }
        let is_last = remaining <= chunk_size;
        let part_name = if is_last {
            format!("{}.{}", stem, ext)
        } else {
            format!("{}.{:03}.part", stem, index)
        };
        let mut out = File::create(parent.join(part_name))?;
        out.write_all(&buffer[..written])?;
        remaining -= written as u64;
        index += 1;
    }
    fs::remove_file(input)?;
    Ok(())
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 63) as usize] as char } else { '=' });
    }
    out
}

/// Extract one entry into a persistent temp folder and return the file path.
///
/// Both opening a file with the default app and opening a nested archive inside
/// InRar use the same staging logic, so a nested `.zip`/`.7z`/`.rar` can be
/// browsed in the current window instead of launching a second app window.
fn extract_single_entry(
    archive_path: &str,
    entry_path: &str,
    password: &str,
    app: &AppHandle,
    label: &str,
) -> Result<PathBuf> {
    let temp = unique_temp_dir(label)?;
    let options = ExtractOptions {
        archive_path: archive_path.to_string(),
        output_dir: temp.to_string_lossy().to_string(),
        password: password.to_string(),
        entries: vec![entry_path.to_string()],
        overwrite: "overwrite".to_string(),
        create_archive_folder: false,
        job_id: format!("{}-{}", label, std::process::id()),
    };
    extract(options, app)?;

    let relative = crate::archive::safe::clean_relative(entry_path)?;
    let candidate = temp.join(&relative);
    let mut candidates = vec![candidate];
    candidates.push(temp.join(relative.file_name().unwrap_or_default()));
    candidates
        .into_iter()
        .find(|p| p.is_file())
        .ok_or_else(|| anyhow!("Could not find the requested file after extraction"))
}

pub fn extract_entry(
    archive_path: &str,
    entry_path: &str,
    password: &str,
    app: &AppHandle,
) -> Result<String> {
    let file_path = extract_single_entry(archive_path, entry_path, password, app, "nested")?;
    Ok(file_path.to_string_lossy().to_string())
}

pub fn open_entry(
    archive_path: &str,
    entry_path: &str,
    password: &str,
    app: &AppHandle,
) -> Result<String> {
    let file_path = extract_single_entry(archive_path, entry_path, password, app, "open")?;
    open_path(&file_path.to_string_lossy())?;
    Ok(file_path.to_string_lossy().to_string())
}

/// Extract the selected entries to a stable staging folder and put those files
/// on the OS clipboard as a file list. The user can then paste them into any
/// folder in Explorer/Finder without going through the Extract dialog.
pub fn copy_to_clipboard(
    archive_path: &str,
    entries: Vec<String>,
    password: &str,
    job_id: &str,
    app: &AppHandle,
) -> Result<String> {
    let temp = unique_temp_dir("clipboard")?;
    let options = ExtractOptions {
        archive_path: archive_path.to_string(),
        output_dir: temp.to_string_lossy().to_string(),
        password: password.to_string(),
        entries: entries.clone(),
        overwrite: "overwrite".to_string(),
        create_archive_folder: false,
        job_id: job_id.to_string(),
    };
    extract(options, app)?;

    let mut paths: Vec<PathBuf> = Vec::new();
    for entry in &entries {
        let Ok(relative) = crate::archive::safe::clean_relative(entry) else {
            continue;
        };
        let candidate = temp.join(&relative);
        let fallback = temp.join(relative.file_name().unwrap_or_default());
        if candidate.exists() {
            paths.push(candidate);
        } else if fallback.exists() {
            paths.push(fallback);
        }
    }
    if paths.is_empty() {
        for item in fs::read_dir(&temp)? {
            paths.push(item?.path());
        }
    }

    paths.sort();
    paths.dedup();
    // If both a folder and a file inside it were selected, keep only the folder.
    let mut filtered: Vec<PathBuf> = Vec::new();
    for path in paths {
        if !filtered.iter().any(|parent| path.starts_with(parent)) {
            filtered.push(path);
        }
    }
    if filtered.is_empty() {
        bail!("Nothing was extracted to copy.");
    }

    set_clipboard_files(&filtered)?;
    Ok(format!(
        "Copied {} item(s) — paste them into any folder.",
        filtered.len()
    ))
}

#[cfg(target_os = "windows")]
fn set_clipboard_files(paths: &[PathBuf]) -> Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let script_dir = unique_temp_dir("clipboard-script")?;
    let script = script_dir.join("set-clipboard.ps1");
    let mut text = String::from("$files = @(\r\n");
    for path in paths {
        let escaped = path.to_string_lossy().replace('\'', "''");
        text.push_str(&format!("  '{}'\r\n", escaped));
    }
    text.push_str(")\r\nSet-Clipboard -Path $files\r\n");

    // PowerShell 5.1 reads UTF-8 files without a BOM as ANSI, which breaks
    // non-ASCII paths, so write the script with a BOM.
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(text.as_bytes());
    fs::write(&script, bytes)?;

    let status = std::process::Command::new("powershell")
        .args(["-NoProfile", "-STA", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&script)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .context("Could not start PowerShell to update the clipboard")?;
    if !status.success() {
        bail!("PowerShell could not set the clipboard file list");
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn set_clipboard_files(paths: &[PathBuf]) -> Result<()> {
    let mut items = Vec::new();
    for path in paths {
        let escaped = path.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");
        items.push(format!("\"{}\" as POSIX file as alias", escaped));
    }
    let script = format!("set the clipboard to {{{}}}", items.join(", "));
    let status = std::process::Command::new("osascript")
        .args(["-e", &script])
        .status()
        .context("Could not start osascript to update the clipboard")?;
    if !status.success() {
        bail!("osascript could not set the clipboard file list");
    }
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn set_clipboard_files(paths: &[PathBuf]) -> Result<()> {
    let mut text = String::new();
    for path in paths {
        let uri = path
            .to_string_lossy()
            .replace('%', "%25")
            .replace(' ', "%20")
            .replace('#', "%23")
            .replace('?', "%3F");
        text.push_str("file://");
        text.push_str(&uri);
        text.push_str("\r\n");
    }

    let mut child = std::process::Command::new("xclip")
        .args(["-selection", "clipboard", "-t", "text/uri-list"])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .or_else(|_| {
            std::process::Command::new("wl-copy")
                .args(["--type", "text/uri-list"])
                .stdin(std::process::Stdio::piped())
                .spawn()
        })
        .context("Install xclip or wl-clipboard to copy files from an archive")?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes())?;
    }
    let status = child.wait()?;
    if !status.success() {
        bail!("The clipboard helper could not set the file list");
    }
    Ok(())
}

#[cfg(not(any(target_os = "windows", target_os = "macos", unix)))]
fn set_clipboard_files(_paths: &[PathBuf]) -> Result<()> {
    bail!("Copying files to the clipboard is not supported on this platform")
}

pub fn open_path(path: &str) -> Result<String> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", path])
            .spawn()
            .with_context(|| format!("Cannot open {}", path))?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(path)
            .spawn()
            .with_context(|| format!("Cannot open {}", path))?;
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .with_context(|| format!("Cannot open {}", path))?;
    }
    Ok(path.to_string())
}
