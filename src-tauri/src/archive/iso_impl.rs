use crate::archive::model::{FileEntry, TestReport};
use crate::archive::progress::Progress;
use crate::archive::safe::{copy_stream, open_target, safe_join};
use anyhow::{bail, Context, Result};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Instant;

const SECTOR: u64 = 2048;

#[derive(Debug, Clone)]
struct IsoNode {
    path: String,
    lba: u64,
    size: u64,
    is_dir: bool,
    modified: String,
}

fn le32(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

fn format_iso_date(bytes: &[u8]) -> String {
    if bytes.len() < 6 {
        return "-".to_string();
    }
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        bytes[0] as u16 + 1900,
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5]
    )
}

fn read_root(file: &mut File) -> Result<(u64, u64)> {
    file.seek(SeekFrom::Start(32768))?;
    let mut pvd = [0u8; 2048];
    file.read_exact(&mut pvd)?;
    if &pvd[1..6] != b"CD001" {
        bail!("Not an ISO 9660 image");
    }
    let record = &pvd[156..190];
    let len = record[0] as usize;
    if len < 34 {
        bail!("Invalid ISO root directory record");
    }
    Ok((le32(&record[2..6]) as u64, le32(&record[10..14]) as u64))
}

fn read_dir(
    file: &mut File,
    lba: u64,
    size: u64,
    prefix: &str,
    entries: &mut Vec<IsoNode>,
    depth: usize,
) -> Result<()> {
    if depth > 32 {
        bail!("ISO directory nesting is too deep");
    }
    file.seek(SeekFrom::Start(lba * SECTOR))?;
    let mut data = vec![0u8; size as usize];
    file.read_exact(&mut data)?;

    let mut offset = 0usize;
    while offset < data.len() {
        let len = data[offset] as usize;
        if len == 0 {
            // Directory records are padded to sector boundaries; skip to next sector.
            let next = ((offset / SECTOR as usize) + 1) * SECTOR as usize;
            offset = next;
            continue;
        }
        if offset + len > data.len() {
            break;
        }
        let record = &data[offset..offset + len];
        if len >= 34 {
            let child_lba = le32(&record[2..6]) as u64;
            let child_size = le32(&record[10..14]) as u64;
            let is_dir = record[25] & 0x02 != 0;
            let id_len = record[32] as usize;
            let id_bytes = if 33 + id_len <= record.len() {
                &record[33..33 + id_len]
            } else {
                &[]
            };
            let raw = String::from_utf8_lossy(id_bytes).to_string();
            let mut name = raw.trim_end_matches('\0').to_string();
            if !is_dir {
                if let Some(pos) = name.rfind(';') {
                    name.truncate(pos);
                }
            }
            if name == "\u{0}" || name.is_empty() {
                name = if is_dir { ".".to_string() } else { "".to_string() };
            }
            if name != "." && name != ".." && !name.is_empty() {
                let path = if prefix.is_empty() {
                    name.clone()
                } else {
                    format!("{}/{}", prefix, name)
                };
                entries.push(IsoNode {
                    path: path.clone(),
                    lba: child_lba,
                    size: child_size,
                    is_dir,
                    modified: format_iso_date(&record[18..25]),
                });
                if is_dir {
                    read_dir(file, child_lba, child_size, &path, entries, depth + 1)?;
                }
            }
        }
        offset += len;
    }
    Ok(())
}

fn nodes(path: &str) -> Result<Vec<IsoNode>> {
    let mut file = File::open(path).with_context(|| "Cannot open ISO image")?;
    let (lba, size) = read_root(&mut file)?;
    let mut entries = Vec::new();
    read_dir(&mut file, lba, size, "", &mut entries, 0)?;
    Ok(entries)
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

pub fn list(path: &str) -> Result<Vec<FileEntry>> {
    let nodes = nodes(path)?;
    Ok(nodes
        .into_iter()
        .map(|node| FileEntry {
            name: node.path.rsplit('/').next().unwrap_or(&node.path).to_string(),
            path: node.path,
            size: node.size,
            compressed_size: node.size,
            method: "ISO".to_string(),
            modified: node.modified,
            crc32: "-".to_string(),
            is_dir: node.is_dir,
        })
        .collect())
}

pub fn extract(
    path: &str,
    output_dir: &Path,
    selected: &[String],
    overwrite: &str,
    progress: &mut Progress,
) -> Result<()> {
    let nodes = nodes(path)?;
    let mut file = File::open(path)?;
    let mut done = 0u64;
    for node in nodes {
        progress.check_cancelled()?;
        if node.is_dir {
            if matches_selected(selected, &node.path) {
                let dir = safe_join(output_dir, &node.path)?;
                std::fs::create_dir_all(dir)?;
            }
            continue;
        }
        if !matches_selected(selected, &node.path) {
            continue;
        }
        let target = safe_join(output_dir, &node.path)?;
        let Some(mut out) = open_target(&target, overwrite)? else {
            continue;
        };
        file.seek(SeekFrom::Start(node.lba * SECTOR))?;
        let mut limited = file.by_ref().take(node.size);
        let mut reader = crate::archive::engine::ProgressReader::new(
            &mut limited,
            progress,
            node.path.clone(),
            done,
        );
        let written = copy_stream(&mut reader, &mut out)?;
        done += written;
    }
    Ok(())
}

pub fn test(path: &str, progress: &mut Progress) -> Result<TestReport> {
    let start = Instant::now();
    let nodes = nodes(path)?;
    let mut file = File::open(path)?;
    let mut done = 0u64;
    let mut tested = 0usize;
    let mut failures = Vec::new();
    for node in nodes.iter().filter(|n| !n.is_dir) {
        progress.check_cancelled()?;
        file.seek(SeekFrom::Start(node.lba * SECTOR))?;
        let mut limited = file.by_ref().take(node.size);
        let mut sink = std::io::sink();
        match copy_stream(&mut limited, &mut sink) {
            Ok(written) => {
                done += written;
                tested += 1;
                progress.tick(done, &node.path)?;
            }
            Err(err) => failures.push(format!("{}: {}", node.path, err)),
        }
    }
    Ok(TestReport {
        ok: failures.is_empty(),
        tested,
        failures,
        elapsed_ms: start.elapsed().as_millis() as u64,
    })
}
