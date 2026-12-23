use crate::archive::detect::Format;
use crate::archive::engine::{
    collect_sources, format_unix_seconds, total_source_size, ProgressReader, SourceFile,
};
use crate::archive::model::{FileEntry, TestReport};
use crate::archive::progress::Progress;
use crate::archive::safe::{copy_stream, open_target, safe_join};
use anyhow::{bail, Context, Result};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::time::Instant;

pub fn supports_create(format: &str) -> bool {
    matches!(format, "tar" | "tar.gz" | "tgz" | "tar.bz2" | "tbz2" | "tar.xz" | "txz" | "tar.zst" | "tzst")
}

fn method_for(format: Format) -> &'static str {
    match format {
        Format::Tar => "tar",
        Format::TarGz => "gzip",
        Format::TarBz2 => "bzip2",
        Format::TarXz => "xz",
        Format::TarZst => "zstd",
        _ => "tar",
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

fn list_from<R: Read>(reader: R, method: &str) -> Result<Vec<FileEntry>> {
    let mut archive = tar::Archive::new(reader);
    let mut entries = Vec::new();
    for item in archive.entries()? {
        let entry = item?;
        let path = entry.path()?.to_string_lossy().replace('\\', "/");
        let name = path.rsplit('/').next().unwrap_or(&path).to_string();
        entries.push(FileEntry {
            name,
            path: path.clone(),
            size: entry.size(),
            compressed_size: 0,
            method: method.to_string(),
            modified: entry
                .header()
                .mtime()
                .map(format_unix_seconds)
                .unwrap_or_else(|_| "-".to_string()),
            crc32: "-".to_string(),
            is_dir: entry.header().entry_type().is_dir(),
        });
    }
    Ok(entries)
}

pub fn list(path: &str, format: Format) -> Result<Vec<FileEntry>> {
    let file = File::open(path)?;
    let method = method_for(format);
    match format {
        Format::Tar => list_from(file, method),
        Format::TarGz => list_from(flate2::read::GzDecoder::new(file), method),
        Format::TarBz2 => list_from(bzip2::read::BzDecoder::new(file), method),
        Format::TarXz => list_from(xz2::read::XzDecoder::new(file), method),
        Format::TarZst => list_from(zstd::Decoder::new(file)?, method),
        _ => bail!("Unsupported TAR format"),
    }
}

fn extract_from<R: Read>(
    reader: R,
    output_dir: &Path,
    selected: &[String],
    overwrite: &str,
    progress: &mut Progress,
) -> Result<()> {
    let mut archive = tar::Archive::new(reader);
    let mut done = 0u64;
    for item in archive.entries()? {
        progress.check_cancelled()?;
        let mut entry = item?;
        let name = entry.path()?.to_string_lossy().replace('\\', "/");
        if !matches_selected(selected, &name) {
            // Still consume the bytes so subsequent entries in the stream stay aligned.
            let mut sink = std::io::sink();
            copy_stream(&mut entry, &mut sink)?;
            continue;
        }
        if entry.header().entry_type().is_dir() {
            let dir = safe_join(output_dir, &name)?;
            std::fs::create_dir_all(dir)?;
            continue;
        }
        if !entry.header().entry_type().is_file() {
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

pub fn extract(
    path: &str,
    output_dir: &Path,
    format: Format,
    selected: &[String],
    overwrite: &str,
    progress: &mut Progress,
) -> Result<()> {
    std::fs::create_dir_all(output_dir)?;
    let file = File::open(path)?;
    match format {
        Format::Tar => extract_from(file, output_dir, selected, overwrite, progress),
        Format::TarGz => extract_from(flate2::read::GzDecoder::new(file), output_dir, selected, overwrite, progress),
        Format::TarBz2 => extract_from(bzip2::read::BzDecoder::new(file), output_dir, selected, overwrite, progress),
        Format::TarXz => extract_from(xz2::read::XzDecoder::new(file), output_dir, selected, overwrite, progress),
        Format::TarZst => extract_from(zstd::Decoder::new(file)?, output_dir, selected, overwrite, progress),
        _ => bail!("Unsupported TAR format"),
    }
}

fn test_from<R: Read>(reader: R, progress: &mut Progress) -> Result<TestReport> {
    let start = Instant::now();
    let mut archive = tar::Archive::new(reader);
    let failures = Vec::new();
    let mut tested = 0usize;
    let mut done = 0u64;
    for item in archive.entries()? {
        progress.check_cancelled()?;
        let mut entry = item?;
        let name = entry.path()?.to_string_lossy().to_string();
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let mut sink = std::io::sink();
        let mut buffer = vec![0u8; 128 * 1024];
        loop {
            let read = entry.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            done += read as u64;
            progress.tick(done, &name)?;
        }
        let _ = &mut sink;
        tested += 1;
    }
    Ok(TestReport {
        ok: failures.is_empty(),
        tested,
        failures,
        elapsed_ms: start.elapsed().as_millis() as u64,
    })
}

pub fn test(path: &str, format: Format, progress: &mut Progress) -> Result<TestReport> {
    let file = File::open(path)?;
    match format {
        Format::Tar => test_from(file, progress),
        Format::TarGz => test_from(flate2::read::GzDecoder::new(file), progress),
        Format::TarBz2 => test_from(bzip2::read::BzDecoder::new(file), progress),
        Format::TarXz => test_from(xz2::read::XzDecoder::new(file), progress),
        Format::TarZst => test_from(zstd::Decoder::new(file)?, progress),
        _ => bail!("Unsupported TAR format"),
    }
}

fn append_source<W: Write>(
    builder: &mut tar::Builder<W>,
    source: &SourceFile,
    progress: &mut Progress,
    done: u64,
) -> Result<()> {
    let mut header = tar::Header::new_gnu();
    header.set_size(source.size);
    header.set_mode(if source.is_dir { 0o755 } else { 0o644 });
    header.set_mtime(
        std::fs::metadata(&source.full_path)?
            .modified()?
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
    );
    if source.is_dir {
        header.set_entry_type(tar::EntryType::Directory);
        header.set_size(0);
        header.set_cksum();
        builder.append_data(&mut header, &source.entry_name, std::io::empty())?;
    } else {
        header.set_entry_type(tar::EntryType::Regular);
        header.set_cksum();
        let input = File::open(&source.full_path)?;
        let mut reader = ProgressReader::new(input, progress, source.entry_name.clone(), done);
        builder.append_data(&mut header, &source.entry_name, &mut reader)?;
    }
    Ok(())
}

fn build_tar<W: Write>(sources: &[SourceFile], writer: W, progress: &mut Progress) -> Result<W> {
    let mut builder = tar::Builder::new(writer);
    let mut done = 0u64;
    for source in sources {
        progress.check_cancelled()?;
        append_source(&mut builder, source, progress, done)?;
        done += source.size;
    }
    builder.finish()?;
    builder
        .into_inner()
        .context("Failed to finalise TAR archive")
}

pub fn create(
    paths: &[String],
    output: &str,
    format: &str,
    level: i32,
    progress: &mut Progress,
) -> Result<()> {
    let sources = collect_sources(paths)?;
    progress.set_total(total_source_size(&sources));
    let level = level.clamp(0, 9) as u32;
    let file = File::create(output)?;

    match format {
        "tar" => {
            build_tar(&sources, file, progress)?;
        }
        "tar.gz" | "tgz" => {
            let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::new(level));
            let encoder = build_tar(&sources, encoder, progress)?;
            encoder.finish()?;
        }
        "tar.bz2" | "tbz2" => {
            let encoder = bzip2::write::BzEncoder::new(file, bzip2::Compression::new(level));
            let encoder = build_tar(&sources, encoder, progress)?;
            encoder.finish()?;
        }
        "tar.xz" | "txz" => {
            let encoder = xz2::write::XzEncoder::new(file, level);
            let encoder = build_tar(&sources, encoder, progress)?;
            encoder.finish()?;
        }
        "tar.zst" | "tzst" => {
            let mut encoder = zstd::Encoder::new(file, level as i32)?;
            build_tar(&sources, &mut encoder, progress)?;
            encoder.finish()?;
        }
        other => bail!("Unsupported TAR format: {}", other),
    }
    Ok(())
}
