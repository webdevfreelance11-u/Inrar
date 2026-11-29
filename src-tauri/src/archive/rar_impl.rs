use crate::archive::engine::crc_hex;
use crate::archive::model::{FileEntry, TestReport};
use crate::archive::progress::Progress;
use crate::archive::safe::{open_target, safe_join};
use anyhow::{Context, Result};
use std::fs;
use std::path::Path;
use std::time::Instant;
use unrar::Archive;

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

fn open_archive<'a>(path: &'a str, password: Option<&'a str>) -> Archive<'a> {
    match password {
        Some(pw) if !pw.is_empty() => Archive::with_password(path, pw),
        _ => Archive::new(path),
    }
}

pub fn list(path: &str, password: Option<&str>) -> Result<Vec<FileEntry>> {
    let archive = open_archive(path, password);
    let mut entries = Vec::new();
    for item in archive
        .open_for_listing()
        .with_context(|| "Cannot open RAR archive")?
    {
        let header = item?;
        let name = header.filename.to_string_lossy().replace('\\', "/");
        entries.push(FileEntry {
            name: name.rsplit('/').next().unwrap_or(&name).to_string(),
            path: name.clone(),
            size: header.unpacked_size,
            compressed_size: 0,
            method: "RAR".to_string(),
            modified: "-".to_string(),
            crc32: crc_hex(header.file_crc),
            is_dir: header.is_directory(),
        });
    }
    Ok(entries)
}

pub fn extract(
    path: &str,
    output_dir: &Path,
    password: Option<&str>,
    selected: &[String],
    overwrite: &str,
    progress: &mut Progress,
) -> Result<()> {
    fs::create_dir_all(output_dir)?;
    let archive = open_archive(path, password);
    let mut processor = archive
        .open_for_processing()
        .with_context(|| "Cannot open RAR archive for extraction")?;
    let mut done = 0u64;

    while let Some(header) = processor.read_header()? {
        progress.check_cancelled()?;
        let name = header.entry().filename.to_string_lossy().replace('\\', "/");
        let size = header.entry().unpacked_size;
        let is_dir = header.entry().is_directory();
        let is_file = header.entry().is_file();

        if !matches_selected(selected, &name) {
            processor = header.skip()?;
            continue;
        }
        if is_dir {
            let dir = safe_join(output_dir, &name)?;
            fs::create_dir_all(dir)?;
            processor = header.skip()?;
            continue;
        }
        if !is_file {
            processor = header.skip()?;
            continue;
        }

        let target = safe_join(output_dir, &name)?;
        match open_target(&target, overwrite)? {
            Some(_) => {
                processor = header.extract_to(&target)?;
                done += size;
                progress.tick(done, &name)?;
            }
            None => {
                processor = header.skip()?;
            }
        }
    }
    Ok(())
}

pub fn test(path: &str, password: Option<&str>, progress: &mut Progress) -> Result<TestReport> {
    let start = Instant::now();
    let archive = open_archive(path, password);
    let mut processor = archive.open_for_processing()?;
    let mut failures = Vec::new();
    let mut tested = 0usize;
    let mut done = 0u64;

    while let Some(header) = processor.read_header()? {
        progress.check_cancelled()?;
        let name = header.entry().filename.to_string_lossy().replace('\\', "/");
        let size = header.entry().unpacked_size;
        if !header.entry().is_file() {
            processor = header.skip()?;
            continue;
        }
        match header.test() {
            Ok(next) => {
                processor = next;
                tested += 1;
                done += size;
                progress.tick(done, &name)?;
            }
            Err(err) => {
                failures.push(format!("{}: {}", name, err));
                break;
            }
        }
    }

    Ok(TestReport {
        ok: failures.is_empty(),
        tested,
        failures,
        elapsed_ms: start.elapsed().as_millis() as u64,
    })
}
