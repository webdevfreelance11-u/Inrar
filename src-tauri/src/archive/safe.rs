use anyhow::{anyhow, bail, Context, Result};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// Convert an archive entry name into a safe relative path.
///
/// Rejects absolute paths, Windows drive prefixes, traversal segments and
/// alternate directory separators. This is the zip-slip guard used by every
/// extractor in InRar.
pub fn clean_relative(name: &str) -> Result<PathBuf> {
    let normalized = name.replace('\\', "/");
    let mut out = PathBuf::new();

    for part in normalized.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            bail!("Unsafe path in archive: {}", name);
        }
        if part.contains(':') {
            bail!("Absolute path in archive: {}", name);
        }
        // NTFS alternate data stream separator and NUL are never legal here.
        if part.contains('\0') {
            bail!("Invalid path in archive: {}", name);
        }
        out.push(part);
    }

    if out.as_os_str().is_empty() {
        bail!("Empty path in archive");
    }
    Ok(out)
}

/// Join `name` under `base` after sanitising it, creating parent folders.
pub fn safe_join(base: &Path, name: &str) -> Result<PathBuf> {
    let base = if base.exists() {
        base.canonicalize().with_context(|| format!("Cannot resolve {}", base.display()))?
    } else {
        fs::create_dir_all(base)?;
        base.canonicalize()?
    };

    let relative = clean_relative(name)?;
    let target = base.join(relative);
    let parent = target.parent().ok_or_else(|| anyhow!("Invalid target path"))?;
    fs::create_dir_all(parent)?;

    let parent = parent.canonicalize()?;
    if !parent.starts_with(&base) {
        bail!("Entry escapes destination folder: {}", name);
    }
    Ok(target)
}

pub enum WriteDecision {
    Write(PathBuf),
    Skip(PathBuf),
}

/// Resolve an overwrite policy for a destination path.
/// The "ask" mode is resolved by the UI before the command is called;
/// on the Rust side it is treated as overwrite.
pub fn resolve_target(path: PathBuf, overwrite: &str) -> Result<WriteDecision> {
    match overwrite {
        "skip" if path.exists() => Ok(WriteDecision::Skip(path)),
        "ask" | "overwrite" | "skip" => Ok(WriteDecision::Write(path)),
        other => bail!("Unknown overwrite mode: {}", other),
    }
}

pub fn open_target(path: &Path, overwrite: &str) -> Result<Option<File>> {
    match resolve_target(path.to_path_buf(), overwrite)? {
        WriteDecision::Skip(_) => Ok(None),
        WriteDecision::Write(path) => {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let file = OpenOptions::new()
                .create(true)
                .truncate(true)
                .write(true)
                .open(&path)
                .with_context(|| format!("Cannot write {}", path.display()))?;
            Ok(Some(file))
        }
    }
}

/// Copy `reader` to `writer` with a fixed 128 KiB buffer so multi-GB entries
/// never have to be held in memory.
pub fn copy_stream<R: Read + ?Sized, W: Write>(reader: &mut R, writer: &mut W) -> Result<u64> {
    let mut buffer = vec![0u8; 128 * 1024];
    let mut total = 0u64;
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        writer.write_all(&buffer[..read])?;
        total += read as u64;
    }
    Ok(total)
}

pub fn unique_temp_dir(label: &str) -> Result<PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);

    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "inrar-{}-{}-{}",
        label,
        std::process::id(),
        n
    ));
    fs::create_dir_all(&path)?;
    Ok(path)
}

pub fn normalize_entry_name(name: &str) -> String {
    name.replace('\\', "/").trim_start_matches('/').to_string()
}
