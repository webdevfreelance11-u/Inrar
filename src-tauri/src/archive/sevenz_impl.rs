use crate::archive::engine::{collect_sources, crc_hex, format_system_time, total_source_size, ProgressReader};
use crate::archive::model::{FileEntry, TestReport};
use crate::archive::progress::Progress;
use crate::archive::safe::{copy_stream, open_target, safe_join};
use anyhow::{bail, Result};
use sevenz_rust::{
    AesEncoderOptions, Password, SevenZArchiveEntry, SevenZMethod, SevenZMethodConfiguration,
    SevenZReader, SevenZWriter,
};
use std::fs::File;
use std::io::sink;
use std::path::Path;
use std::time::Instant;

fn password_value(password: Option<&str>) -> Password {
    match password {
        Some(pw) if !pw.is_empty() => Password::from(pw),
        _ => Password::empty(),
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
    let reader = SevenZReader::open(path, password_value(password))
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    let mut entries = Vec::new();
    for file in &reader.archive().files {
        let name = file.name().to_string();
        entries.push(FileEntry {
            name: name.rsplit('/').next().unwrap_or(&name).to_string(),
            path: name,
            size: file.size(),
            compressed_size: file.compressed_size,
            method: "7z/LZMA2".to_string(),
            modified: if file.has_last_modified_date {
                format_system_time(Some(file.last_modified_date().into()))
            } else {
                "-".to_string()
            },
            crc32: if file.has_crc {
                crc_hex(file.crc as u32)
            } else {
                "-".to_string()
            },
            is_dir: file.is_directory(),
        });
    }
    Ok(entries)
}

pub fn create(
    paths: &[String],
    output: &str,
    level: i32,
    password: Option<&str>,
    progress: &mut Progress,
) -> Result<()> {
    let sources = collect_sources(paths)?;
    progress.set_total(total_source_size(&sources));
    let mut writer = SevenZWriter::create(output)?;

    let level = level.clamp(0, 9) as u32;
    let mut methods: Vec<SevenZMethodConfiguration> = if level == 0 {
        vec![SevenZMethod::COPY.into()]
    } else {
        vec![SevenZMethodConfiguration::from(
            sevenz_rust::lzma::LZMA2Options::with_preset(level),
        )]
    };
    let encrypted = password.map(|p| !p.is_empty()).unwrap_or(false);
    if encrypted {
        let pw = password.unwrap_or("");
        methods.insert(0, AesEncoderOptions::new(Password::from(pw)).into());
        writer.set_encrypt_header(true);
    }
    writer.set_content_methods(methods);

    let mut done = 0u64;
    for source in sources {
        progress.check_cancelled()?;
        let name = source.entry_name;
        let mut entry = SevenZArchiveEntry::from_path(&source.full_path, name.clone());
        entry.name = name.clone();
        if source.is_dir {
            entry.is_directory = true;
            writer.push_archive_entry::<File>(entry, None)?;
        } else {
            let input = File::open(&source.full_path)?;
            let reader = ProgressReader::new(input, progress, name, done);
            writer.push_archive_entry(entry, Some(reader))?;
            done += source.size;
        }
    }
    writer.finish()?;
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
    std::fs::create_dir_all(output_dir)?;
    let mut reader = SevenZReader::open(path, password_value(password))
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    let mut done = 0u64;

    let result = reader.for_each_entries(|entry, source| {
        progress.check_cancelled().map_err(|e| sevenz_rust::Error::other(e.to_string()))?;
        let name = entry.name().to_string();
        if entry.is_directory() {
            if matches_selected(selected, &name) {
                let dir = safe_join(output_dir, &name).map_err(|e| sevenz_rust::Error::other(e.to_string()))?;
                std::fs::create_dir_all(dir)
                    .map_err(|e| sevenz_rust::Error::other(e.to_string()))?;
            }
            let mut sink = sink();
            copy_stream(source, &mut sink).map_err(|e| sevenz_rust::Error::other(e.to_string()))?;
            return Ok(true);
        }
        if !matches_selected(selected, &name) {
            let mut sink = sink();
            copy_stream(source, &mut sink).map_err(|e| sevenz_rust::Error::other(e.to_string()))?;
            return Ok(true);
        }
        let target = safe_join(output_dir, &name).map_err(|e| sevenz_rust::Error::other(e.to_string()))?;
        match open_target(&target, overwrite).map_err(|e| sevenz_rust::Error::other(e.to_string()))? {
            Some(mut out) => {
                let written = copy_stream(source, &mut out)
                    .map_err(|e| sevenz_rust::Error::other(e.to_string()))?;
                done += written;
                progress
                    .tick(done, &name)
                    .map_err(|e| sevenz_rust::Error::other(e.to_string()))?;
            }
            None => {
                let mut sink = sink();
                copy_stream(source, &mut sink).map_err(|e| sevenz_rust::Error::other(e.to_string()))?;
            }
        }
        Ok(true)
    });

    result.map_err(|e| anyhow::anyhow!(e.to_string()))?;
    Ok(())
}

pub fn test(path: &str, password: Option<&str>, progress: &mut Progress) -> Result<TestReport> {
    let start = Instant::now();
    let mut reader = SevenZReader::open(path, password_value(password))
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    let mut failures = Vec::new();
    let mut tested = 0usize;
    let mut done = 0u64;

    let result = reader.for_each_entries(|entry, source| {
        progress.check_cancelled().map_err(|e| sevenz_rust::Error::other(e.to_string()))?;
        let name = entry.name().to_string();
        let size = entry.size();
        if entry.is_directory() {
            return Ok(true);
        }
        let mut output = sink();
        let written = copy_stream(source, &mut output)
            .map_err(|e| sevenz_rust::Error::other(e.to_string()))?;
        done += written.max(size);
        tested += 1;
        progress
            .tick(done, &name)
            .map_err(|e| sevenz_rust::Error::other(e.to_string()))?;
        Ok(true)
    });

    if let Err(err) = result {
        failures.push(format!("7z integrity check: {}", err));
    }
    if done == 0 && tested == 0 {
        bail!("Archive contains no testable files");
    }
    Ok(TestReport {
        ok: failures.is_empty(),
        tested,
        failures,
        elapsed_ms: start.elapsed().as_millis() as u64,
    })
}
