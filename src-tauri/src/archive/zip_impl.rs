use crate::archive::engine::{
    collect_sources, crc_hex, total_source_size, ProgressReader, SourceFile,
};
use crate::archive::model::FileEntry;
use crate::archive::progress::Progress;
use crate::archive::safe::{clean_relative, copy_stream, open_target, safe_join};
use anyhow::{bail, Context, Result};
use crc32fast::Hasher;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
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
    // A journal that is still in use belongs to a running "Add"; leave it alone.
    let _ = recover(path);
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

/// Only one change at a time per archive, even across several windows.
static BUSY: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

struct WriteLock(PathBuf);

impl WriteLock {
    fn take(path: &str) -> Result<Self> {
        let key = fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path));
        let mut busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
        if busy.contains(&key) {
            bail!("This archive is being changed by another operation. Please wait.");
        }
        busy.push(key.clone());
        Ok(Self(key))
    }
}

impl Drop for WriteLock {
    fn drop(&mut self) {
        BUSY.lock().unwrap_or_else(|e| e.into_inner()).retain(|p| p != &self.0);
    }
}

fn sidecar(path: &str, suffix: &str) -> PathBuf {
    PathBuf::from(format!("{}{}", path, suffix))
}

const JOURNAL_MAGIC: &[u8; 8] = b"INRARJ01";
const GUARD: u64 = 64;

/// Before appending in place, save the only bytes that get overwritten (the
/// ZIP index at the end of the file) so the archive can always be restored.
fn write_journal(path: &str, index_start: u64) -> Result<()> {
    let mut file = File::open(path)?;
    let guard_start = index_start.saturating_sub(GUARD);
    file.seek(SeekFrom::Start(guard_start))?;
    let mut saved = Vec::new();
    file.read_to_end(&mut saved)?;

    let part = sidecar(path, ".inrar-journal.part");
    let mut journal = File::create(&part)?;
    journal.write_all(JOURNAL_MAGIC)?;
    journal.write_all(&index_start.to_le_bytes())?;
    journal.write_all(&saved)?;
    journal.sync_all()?;
    drop(journal);
    fs::rename(&part, sidecar(path, ".inrar-journal"))?;
    Ok(())
}

fn restore_journal(path: &str) -> Result<()> {
    let journal_path = sidecar(path, ".inrar-journal");
    let data = fs::read(&journal_path)?;
    if data.len() < 16 || &data[..8] != JOURNAL_MAGIC {
        bail!("Damaged recovery file: {}", journal_path.display());
    }
    let index_start = u64::from_le_bytes(data[8..16].try_into()?);
    let saved = &data[16..];
    let guard_len = index_start.min(GUARD) as usize;
    let guard_start = index_start - guard_len as u64;

    let mut file = fs::OpenOptions::new().read(true).write(true).open(path)?;
    let mut current = vec![0u8; guard_len];
    file.seek(SeekFrom::Start(guard_start))?;
    file.read_exact(&mut current)?;
    if saved.len() < guard_len || current != saved[..guard_len] {
        bail!("Recovery file does not match this archive: {}", journal_path.display());
    }
    file.seek(SeekFrom::Start(guard_start))?;
    file.write_all(saved)?;
    file.set_len(guard_start + saved.len() as u64)?;
    file.sync_all()?;
    fs::remove_file(journal_path)?;
    Ok(())
}

/// Repair an archive if the app or the computer stopped during an "Add".
fn recover(path: &str) -> Result<()> {
    if sidecar(path, ".inrar-journal").exists() {
        let _lock = WriteLock::take(path)?;
        restore_journal(path)?;
    }
    Ok(())
}

/// File wrapper used while copying entries: supports Cancel and progress.
struct Tracked<'a> {
    file: File,
    progress: &'a mut Progress,
    written: u64,
    report: bool,
}

impl Write for Tracked<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.file.write(buf)?;
        self.written += n as u64;
        let done = if self.report { self.written } else { 0 };
        self.progress
            .tick(done, "Updating archive")
            .map_err(|e| io::Error::other(e.to_string()))?;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl Seek for Tracked<'_> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.file.seek(pos)
    }
}

/// Copy one entry into the new archive. Plain entries are copied byte for byte.
/// The ZIP library cannot do that safely for encrypted entries, so those are
/// decrypted and encrypted again.
fn copy_entry<W: Write + Seek>(
    archive: &mut ZipArchive<File>,
    writer: &mut ZipWriter<W>,
    index: usize,
    name: &str,
    password: Option<&str>,
) -> Result<()> {
    let entry = archive.by_index_raw(index)?;
    if !entry.encrypted() {
        if entry.name() == name {
            writer.raw_copy_file(entry)?;
        } else {
            writer.raw_copy_file_rename(entry, name)?;
        }
        return Ok(());
    }
    drop(entry);
    if password.is_none() {
        bail!("PASSWORD_REQUIRED");
    }
    let mut entry = open_file(archive, index, password)?;
    let mut opts = options_for(entry.compression(), password);
    if let Some(time) = entry.last_modified() {
        opts = opts.last_modified_time(time);
    }
    if is_dir_name(entry.name()) {
        writer.add_directory(name, opts)?;
    } else {
        writer.start_file(name, opts)?;
        copy_stream(&mut entry, writer)?;
    }
    Ok(())
}

fn add_sources<W: Write + Seek>(
    writer: &mut ZipWriter<W>,
    sources: &[SourceFile],
    folders: &[String],
    password: Option<&str>,
    progress: &mut Progress,
) -> Result<()> {
    let opts = options(6, password);
    for folder in folders {
        writer.add_directory(folder.as_str(), opts)?;
    }
    let mut done = 0u64;
    for source in sources.iter().filter(|s| !s.is_dir) {
        progress.check_cancelled()?;
        let input = File::open(&source.full_path)?;
        writer.start_file(source.entry_name.as_str(), opts)?;
        let mut reader = ProgressReader::new(input, progress, source.entry_name.clone(), done);
        copy_stream(&mut reader, writer)?;
        done += source.size;
    }
    Ok(())
}

/// Add files to a ZIP. New names are written straight to the end of the
/// archive, so existing data is neither read nor recompressed. Only when a file
/// is being replaced is the archive rebuilt (by copying the packed bytes).
pub fn append(
    output: &str,
    paths: &[String],
    password: Option<&str>,
    prefix: &str,
    progress: &mut Progress,
) -> Result<()> {
    recover(output)?;
    let _lock = WriteLock::take(output)?;

    let mut sources = collect_sources(paths)?;
    for source in &mut sources {
        source.entry_name =
            crate::archive::safe::normalize_entry_name(&with_prefix(prefix, &source.entry_name));
    }

    let mut archive = ZipArchive::new(File::open(output)?)?;
    let index_start = archive.central_directory_start();
    let mut existing = HashSet::new();
    for i in 0..archive.len() {
        let name = archive.by_index_raw(i)?.name().to_string();
        existing.insert(crate::archive::safe::normalize_entry_name(&name));
    }

    // Folders that do not exist yet.
    let mut folders = Vec::new();
    let mut wanted = Vec::new();
    let mut parent = String::new();
    for part in clean_prefix(prefix).split('/').filter(|p| !p.is_empty()) {
        parent.push_str(part);
        parent.push('/');
        wanted.push(parent.clone());
    }
    wanted.extend(
        sources
            .iter()
            .filter(|s| s.is_dir)
            .map(|s| format!("{}/", s.entry_name.trim_end_matches('/'))),
    );
    for folder in wanted {
        if !existing.contains(&folder) && !folders.contains(&folder) {
            folders.push(folder);
        }
    }

    let replaced: HashSet<String> = sources
        .iter()
        .filter(|s| !s.is_dir && existing.contains(&s.entry_name))
        .map(|s| s.entry_name.clone())
        .collect();

    if replaced.is_empty() {
        drop(archive);
        write_journal(output, index_start)?;
        let result = (|| -> Result<()> {
            let file = fs::OpenOptions::new().read(true).write(true).open(output)?;
            let mut writer = ZipWriter::new_append(file)?;
            add_sources(&mut writer, &sources, &folders, password, progress)?;
            writer.finish()?.sync_all()?;
            Ok(())
        })();
        return match result {
            Ok(()) => {
                fs::remove_file(sidecar(output, ".inrar-journal"))?;
                Ok(())
            }
            Err(err) => {
                restore_journal(output).context("Could not restore the archive")?;
                progress.check_cancelled()?;
                Err(err)
            }
        };
    }

    let temp = sidecar(output, ".inrar.tmp");
    let result = (|| -> Result<()> {
        let tracked = Tracked {
            file: File::create(&temp)?,
            progress: &mut *progress,
            written: 0,
            report: false,
        };
        let mut writer = ZipWriter::new(tracked);
        writer.set_raw_comment(archive.comment().to_vec().into_boxed_slice());
        for i in 0..archive.len() {
            let name = archive.by_index_raw(i)?.name().to_string();
            if !replaced.contains(&crate::archive::safe::normalize_entry_name(&name)) {
                copy_entry(&mut archive, &mut writer, i, &name, password)?;
            }
        }
        // Stop reporting through the writer; new files report their own bytes.
        let mut file = writer.finish()?.file;
        file.flush()?;
        drop(file);
        let file = fs::OpenOptions::new().read(true).write(true).open(&temp)?;
        let mut writer = ZipWriter::new_append(file)?;
        add_sources(&mut writer, &sources, &folders, password, progress)?;
        writer.finish()?.sync_all()?;
        Ok(())
    })();
    drop(archive);
    if result.is_err() {
        progress.check_cancelled()?; // report "Cancelled", not an I/O error
    }
    finish_temp(result, &temp, output)
}

/// Swap the finished temporary file in; on any failure keep the original.
fn finish_temp(result: Result<()>, temp: &Path, path: &str) -> Result<()> {
    let result = result.and_then(|_| fs::rename(temp, path).map_err(Into::into));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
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
        // AES (AE-2) entries store no CRC; their data is verified while reading.
        if actual != entry.crc32() && !(entry.crc32() == 0 && password.is_some()) {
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

/// Rebuild the archive, keeping entries for which `transform` returns a name.
/// Unencrypted entries are not recompressed.
fn rewrite(
    path: &str,
    mut transform: impl FnMut(&str) -> Option<String>,
    password: Option<&str>,
    progress: &mut Progress,
) -> Result<()> {
    recover(path)?;
    let _lock = WriteLock::take(path)?;
    let temp = sidecar(path, ".inrar.tmp");
    let mut archive = ZipArchive::new(File::open(path)?)?;

    let mut plan = Vec::new();
    let mut total = 0u64;
    for i in 0..archive.len() {
        let entry = archive.by_index_raw(i)?;
        let old = entry.name().to_string();
        if let Some(new) = transform(&old) {
            total += entry.compressed_size();
            plan.push((i, new));
        }
    }
    progress.set_total(total);

    let result = (|| -> Result<()> {
        let tracked = Tracked {
            file: File::create(&temp)?,
            progress: &mut *progress,
            written: 0,
            report: true,
        };
        let mut writer = ZipWriter::new(tracked);
        writer.set_raw_comment(archive.comment().to_vec().into_boxed_slice());
        for (i, new) in plan {
            copy_entry(&mut archive, &mut writer, i, &new, password)?;
        }
        writer.finish()?.file.sync_all()?;
        Ok(())
    })();
    drop(archive);
    if result.is_err() {
        progress.check_cancelled()?; // report "Cancelled", not an I/O error
    }
    finish_temp(result, &temp, path)
}

/// Re-encrypt every ZIP entry with `new_password` (or remove encryption when
/// `new_password` is empty). Existing entries are preserved.
pub fn set_password(
    path: &str,
    old_password: Option<&str>,
    new_password: Option<&str>,
    progress: &mut Progress,
) -> Result<()> {
    recover(path)?;
    let _lock = WriteLock::take(path)?;
    let temp = sidecar(path, ".inrar.tmp");
    let mut archive = ZipArchive::new(File::open(path)?)?;
    let mut total = 0u64;
    for i in 0..archive.len() {
        total += archive.by_index_raw(i)?.size();
    }
    progress.set_total(total);

    let result = (|| -> Result<()> {
        let mut writer = ZipWriter::new(File::create(&temp)?);
        writer.set_raw_comment(archive.comment().to_vec().into_boxed_slice());
        let mut done = 0u64;
        for i in 0..archive.len() {
            progress.check_cancelled()?;
            let encrypted = archive.by_index_raw(i)?.encrypted();
            let mut entry = open_file(&mut archive, i, old_password.filter(|_| encrypted))?;
            let name = entry.name().to_string();
            let size = entry.size();
            let opts = options_for(entry.compression(), new_password);
            if is_dir_name(&name) {
                writer.add_directory(name, opts)?;
            } else {
                writer.start_file(name.as_str(), opts)?;
                let mut reader = ProgressReader::new(&mut entry, progress, name.clone(), done);
                copy_stream(&mut reader, &mut writer)?;
                done += size;
            }
        }
        writer.finish()?.sync_all()?;
        Ok(())
    })();
    drop(archive);
    if result.is_err() {
        progress.check_cancelled()?; // report "Cancelled", not an I/O error
    }
    finish_temp(result, &temp, path)
}

fn entry_key(name: &str) -> String {
    crate::archive::safe::normalize_entry_name(name).trim_end_matches('/').to_string()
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
    let targets: Vec<String> = entries.iter().map(|e| entry_key(e)).collect();
    rewrite(
        path,
        |name| {
            let key = entry_key(name);
            let gone = targets.iter().any(|t| key == *t || key.starts_with(&format!("{}/", t)));
            (!gone).then(|| name.to_string())
        },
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
    let from = entry_key(from);
    let to = entry_key(to);
    clean_relative(&to)?;
    let prefix = format!("{}/", from);
    let matches = |name: &str| entry_key(name) == from || entry_key(name).starts_with(&prefix);
    if !list_names(path)?.iter().any(|n| matches(n)) {
        bail!("Entry not found in archive: {}", from);
    }
    rewrite(
        path,
        |name| {
            if !matches(name) {
                return Some(name.to_string());
            }
            let normal = crate::archive::safe::normalize_entry_name(name);
            Some(format!("{}{}", to, normal.strip_prefix(&from).unwrap_or("")))
        },
        password,
        progress,
    )
}

fn list_names(path: &str) -> Result<Vec<String>> {
    let archive = ZipArchive::new(File::open(path)?)?;
    Ok(archive.file_names().map(str::to_string).collect())
}
