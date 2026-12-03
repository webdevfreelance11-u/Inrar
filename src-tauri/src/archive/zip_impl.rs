use crate::archive::engine::{collect_sources, crc_hex, total_source_size, ProgressReader};
use crate::archive::model::FileEntry;
use crate::archive::progress::Progress;
use crate::archive::safe::{clean_relative, copy_stream, open_target, safe_join};
use anyhow::{bail, Context, Result};
use crc32fast::Hasher;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use zip::write::FileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

fn options<'a>(level: i32, password: Option<&'a str>) -> FileOptions<'a, ()> {
    let method = if level <= 0 {
        CompressionMethod::Stored
    } else {
        CompressionMethod::Deflated
    };
    let mut options = FileOptions::default()
        .compression_method(method)
        .compression_level(Some(level.clamp(0, 9) as i64))
        .large_file(true);
    if let Some(pw) = password {
        if !pw.is_empty() {
            options = options.with_aes_encryption(zip::AesMode::Aes256, pw);
        }
    }
    options
}

fn options_for<'a>(method: CompressionMethod, password: Option<&'a str>) -> FileOptions<'a, ()> {
    let mut options = FileOptions::default()
        .compression_method(method)
        .large_file(true);
    if let Some(pw) = password {
        if !pw.is_empty() {
            options = options.with_aes_encryption(zip::AesMode::Aes256, pw);
        }
    }
    options
}

fn open_file<'a>(
    archive: &'a mut ZipArchive<File>,
    index: usize,
    password: Option<&str>,
) -> Result<zip::read::ZipFile<'a, File>> {
    match password {
        Some(pw) => archive
            .by_index_decrypt(index, pw.as_bytes())
            .with_context(|| "Wrong password or corrupt encrypted ZIP entry"),
        None => archive.by_index(index).with_context(|| "Corrupt ZIP entry"),
    }
}

fn is_dir_name(name: &str) -> bool {
    name.ends_with('/') || name.ends_with('\\')
}

fn clean_prefix(prefix: &str) -> String {
    crate::archive::safe::normalize_entry_name(prefix)
        .replace('\\', "/")
        .trim_matches('/')
        .to_string()
}

/// Place `name` inside the archive folder `prefix`, if one is given.
fn with_prefix(prefix: &str, name: &str) -> String {
    let prefix = clean_prefix(prefix);
    let name = name.trim_start_matches(['/', '\\']);
    if prefix.is_empty() {
        name.to_string()
    } else {
        format!("{}/{}", prefix, name)
    }
}

fn matches_selected(selected: &[String], name: &str) -> bool {
    if selected.is_empty() {
        return true;
    }
    let name = crate::archive::safe::normalize_entry_name(name).trim_end_matches('/').to_string();
    selected.iter().any(|s| {
        let s = crate::archive::safe::normalize_entry_name(s).trim_end_matches('/').to_string();
        name == s || name.starts_with(&format!("{}/", s))
    })
}

pub fn list(path: &str, password: Option<&str>) -> Result<Vec<FileEntry>> {
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(file).with_context(|| "Not a valid ZIP archive")?;
    let mut entries = Vec::new();
    for i in 0..archive.len() {
        let file = open_file(&mut archive, i, password)?;
        let name = file.name().to_string();
        entries.push(FileEntry {
            name: name.trim_end_matches('/').rsplit(['/', '\\']).next().unwrap_or("").to_string(),
            path: name.clone(),
            size: file.size(),
            compressed_size: file.compressed_size(),
            method: format!("{:?}", file.compression()),
            modified: file
                .last_modified()
                .map(|t| t.to_string())
                .unwrap_or_else(|| "-".to_string()),
            crc32: crc_hex(file.crc32()),
            is_dir: is_dir_name(&name) || file.is_dir(),
        });
    }
    Ok(entries)
}

pub fn read_comment(path: &str) -> Result<String> {
    let file = File::open(path)?;
    let archive = ZipArchive::new(file).with_context(|| "Not a valid ZIP archive")?;
    Ok(String::from_utf8_lossy(archive.comment()).to_string())
}

pub fn has_encrypted_entries(path: &str) -> Result<bool> {
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(file)?;
    for i in 0..archive.len() {
        let entry = archive.by_index_raw(i)?;
        if entry.encrypted() {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn create(
    paths: &[String],
    output: &str,
    level: i32,
    password: Option<&str>,
    prefix: &str,
    progress: &mut Progress,
) -> Result<()> {
    let mut sources = collect_sources(paths)?;
    for source in &mut sources {
        source.entry_name = with_prefix(prefix, &source.entry_name);
    }
    progress.set_total(total_source_size(&sources));
    let options = options(level, password);

    let file = File::create(output).with_context(|| format!("Cannot create {}", output))?;
    let mut writer = ZipWriter::new(file);
    let mut done = 0u64;

    for source in sources {
        progress.check_cancelled()?;
        let name = source.entry_name;
        if source.is_dir {
            writer.add_directory(&name, options)?;
            continue;
        }
        let input = File::open(&source.full_path)?;
        let mut reader = ProgressReader::new(input, progress, name.clone(), done);
        writer.start_file(&name, options)?;
        copy_stream(&mut reader, &mut writer)?;
        done += source.size;
    }
    writer.finish()?;
    Ok(())
}

pub fn append(
    output: &str,
    paths: &[String],
    password: Option<&str>,
    prefix: &str,
    progress: &mut Progress,
) -> Result<()> {
    let input_path = PathBuf::from(output);
    let temp_path = input_path.with_extension("inrar.tmp");
    let mut new_sources = collect_sources(paths)?;
    for source in &mut new_sources {
        source.entry_name = with_prefix(prefix, &source.entry_name);
    }

    let mut new_names = HashSet::new();
    for source in &new_sources {
        if !source.is_dir {
            new_names.insert(crate::archive::safe::normalize_entry_name(&source.entry_name));
        }
    }

    let archive_file = File::open(&input_path)?;
    let mut archive = ZipArchive::new(archive_file)?;
    let mut existing_names = HashSet::new();
    for i in 0..archive.len() {
        let name = archive.by_index_raw(i)?.name().to_string();
        let normalized = crate::archive::safe::normalize_entry_name(&name);
        existing_names.insert(normalized.clone());
        existing_names.insert(normalized.trim_end_matches('/').to_string());
    }

    let mut file = File::create(&temp_path)?;
    let mut writer = ZipWriter::new(&mut file);
    let opts = options(6, password);
    let mut done = 0u64;

    for i in 0..archive.len() {
        let entry = open_file(&mut archive, i, password)?;
        let name = entry.name().to_string();
        let normalized = crate::archive::safe::normalize_entry_name(&name);
        // Only replace files the user is explicitly re-adding. Existing folders
        // and their contents are merged, never discarded.
        let replaced = new_names.contains(&normalized);
        if replaced {
            continue;
        }
        let method = entry.compression();
        let is_dir = is_dir_name(entry.name());
        let entry_size = entry.size();
        drop(entry);
        // Re-open to avoid holding a borrow on `archive` while writing.
        let mut entry = open_file(&mut archive, i, password)?;
        let opts = options_for(method, password);
        if is_dir {
            writer.add_directory(entry.name(), opts)?;
        } else {
            writer.start_file(entry.name(), opts)?;
            let mut reader = ProgressReader::new(&mut entry, progress, name.clone(), done);
            copy_stream(&mut reader, &mut writer)?;
            done += entry_size;
        }
    }

    // Make sure the destination folder exists and any new files are inserted
    // beside the archive's current contents instead of replacing them.
    let mut folder = String::new();
    for part in clean_prefix(prefix).split('/').filter(|part| !part.is_empty()) {
        if !folder.is_empty() {
            folder.push('/');
        }
        folder.push_str(part);
        let dir_name = format!("{}/", folder);
        let existing = existing_names.contains(&folder) || existing_names.contains(&dir_name);
        if !existing {
            writer.add_directory(&dir_name, opts)?;
            existing_names.insert(folder.clone());
            existing_names.insert(dir_name);
        }
    }

    for source in &new_sources {
        if source.is_dir {
            let dir_name = if is_dir_name(&source.entry_name) {
                source.entry_name.clone()
            } else {
                format!("{}/", source.entry_name.trim_end_matches(['/', '\\']))
            };
            writer.add_directory(&dir_name, opts)?;
        } else {
            let input = File::open(&source.full_path)?;
            let mut reader = ProgressReader::new(input, progress, source.entry_name.clone(), done);
            writer.start_file(&source.entry_name, opts)?;
            copy_stream(&mut reader, &mut writer)?;
            done += source.size;
        }
    }
    writer.finish()?;
    drop(file);
    fs::rename(&temp_path, &input_path)?;
    Ok(())
}

pub fn extract(
    path: &str,
    output_dir: &Path,
    password: Option<&str>,
    selected: &[String],
    overwrite: &str,
    progress: &mut Progress,
) -> Result<()> {
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(file)?;
    let mut done = 0u64;

    for i in 0..archive.len() {
        progress.check_cancelled()?;
        let mut entry = open_file(&mut archive, i, password)?;
        let name = entry.name().to_string();
        if !matches_selected(selected, &name) {
            continue;
        }

        if is_dir_name(&name) || entry.is_dir() {
            let dir = safe_join(output_dir, &name)?;
            fs::create_dir_all(&dir)?;
            continue;
        }

        let target = safe_join(output_dir, &name)?;
        let Some(mut out) = open_target(&target, overwrite)? else {
            continue;
        };
        let mut reader = ProgressReader::new(&mut entry, progress, name.clone(), done);
        let written = copy_stream(&mut reader, &mut out)?;
        done += written;
    }
    Ok(())
}

pub fn test(path: &str, password: Option<&str>, progress: &mut Progress) -> Result<super::model::TestReport> {
    use super::model::TestReport;
    use std::time::Instant;
    let start = Instant::now();
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(file)?;
    let mut failures = Vec::new();
    let mut tested = 0usize;
    let mut done = 0u64;

    for i in 0..archive.len() {
        progress.check_cancelled()?;
        let mut entry = open_file(&mut archive, i, password)?;
        let name = entry.name().to_string();
        if is_dir_name(&name) {
            continue;
        }
        let mut hasher = Hasher::new();
        let mut buffer = vec![0u8; 128 * 1024];
        let mut file_done = 0u64;
        loop {
            let read = entry.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            file_done += read as u64;
            progress.tick(done + file_done, &name)?;
        }
        done += file_done;
        tested += 1;
        let actual = hasher.finalize();
        if actual != entry.crc32() {
            failures.push(format!(
                "{}: CRC mismatch (expected {:08X}, got {:08X})",
                name,
                entry.crc32(),
                actual
            ));
        }
    }

    Ok(TestReport {
        ok: failures.is_empty(),
        tested,
        failures,
        elapsed_ms: start.elapsed().as_millis() as u64,
    })
}

fn rewrite(
    path: &str,
    mut transform: impl FnMut(&str) -> Option<String>,
    read_password: Option<&str>,
    write_password: Option<&str>,
    progress: &mut Progress,
) -> Result<()> {
    let input_path = PathBuf::from(path);
    let temp_path = input_path.with_extension("inrar.tmp");
    let original = File::open(&input_path)?;
    let mut archive = ZipArchive::new(original)?;
    let mut file = File::create(&temp_path)?;
    let mut writer = ZipWriter::new(&mut file);

    for i in 0..archive.len() {
        let entry = open_file(&mut archive, i, read_password)?;
        let old_name = entry.name().to_string();
        let new_name = match transform(&old_name) {
            Some(name) => name,
            None => continue,
        };
        let method = entry.compression();
        let is_dir = is_dir_name(&old_name);
        let opts = options_for(method, write_password);
        drop(entry);

        let mut entry = open_file(&mut archive, i, read_password)?;
        if is_dir {
            writer.add_directory(&new_name, opts)?;
        } else {
            writer.start_file(&new_name, opts)?;
            let mut reader = ProgressReader::new(&mut entry, progress, new_name.clone(), 0);
            copy_stream(&mut reader, &mut writer)?;
        }
        progress.tick(i as u64 + 1, &new_name)?;
    }
    writer.finish()?;
    drop(file);
    fs::rename(&temp_path, &input_path)?;
    Ok(())
}

/// Re-encrypt every ZIP entry with `new_password` (or remove encryption when
/// `new_password` is empty). Existing entries are preserved.
pub fn set_password(
    path: &str,
    old_password: Option<&str>,
    new_password: Option<&str>,
    progress: &mut Progress,
) -> Result<()> {
    rewrite(
        path,
        |name| Some(name.to_string()),
        old_password,
        new_password,
        progress,
    )
}

pub fn delete(
    path: &str,
    entries: &[String],
    password: Option<&str>,
    progress: &mut Progress,
) -> Result<()> {
    if entries.is_empty() {
        bail!("No files selected for deletion");
    }
    let targets: Vec<String> = entries
        .iter()
        .map(|e| crate::archive::safe::normalize_entry_name(e).trim_end_matches('/').to_string())
        .collect();
    rewrite(
        path,
        |name| {
            let name = crate::archive::safe::normalize_entry_name(name).trim_end_matches('/').to_string();
            if targets.iter().any(|t| name == *t || name.starts_with(&format!("{}/", t))) {
                None
            } else {
                Some(name)
            }
        },
        password,
        password,
        progress,
    )
}

pub fn rename(
    path: &str,
    from: &str,
    to: &str,
    password: Option<&str>,
    progress: &mut Progress,
) -> Result<()> {
    let from = crate::archive::safe::normalize_entry_name(from).trim_end_matches('/').to_string();
    let to = crate::archive::safe::normalize_entry_name(to).trim_end_matches('/').to_string();
    clean_relative(&to)?;
    let mut used = false;
    rewrite(
        path,
        |name| {
            let name = crate::archive::safe::normalize_entry_name(name).trim_end_matches('/').to_string();
            if name == from || name.starts_with(&format!("{}/", from)) {
                used = true;
                Some(format!("{}{}", to, name.strip_prefix(&from).unwrap_or("")))
            } else {
                Some(name)
            }
        },
        password,
        password,
        progress,
    )?;
    if !used {
        bail!("Entry not found in archive: {}", from);
    }
    Ok(())
}
