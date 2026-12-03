use crate::archive::model::{FileEntry, TestReport};
use crate::archive::progress::Progress;
use crate::archive::safe::{copy_stream, open_target, safe_join, unique_temp_dir};
use anyhow::{bail, Context, Result};
use flate2::read::DeflateDecoder;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::Instant;

#[derive(Debug, Clone)]
struct CabFolder {
    coff_cab_start: u32,
    c_cf_data: u16,
    compression: u16,
}

#[derive(Debug, Clone)]
struct CabFile {
    name: String,
    size: u32,
    offset: u32,
    folder: u16,
    modified: String,
}

struct Cab {
    folders: Vec<CabFolder>,
    files: Vec<CabFile>,
    flags: u16,
}

fn u16le(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}

fn u32le(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

fn format_cab_date(date: u16, time: u16) -> String {
    let year = ((date >> 9) & 0x7f) as u32 + 1980;
    let month = (date >> 5) & 0x0f;
    let day = date & 0x1f;
    let hour = time >> 11;
    let minute = (time >> 5) & 0x3f;
    let second = (time & 0x1f) * 2;
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", year, month, day, hour, minute, second)
}

fn parse(path: &str) -> Result<Cab> {
    let mut file = File::open(path).with_context(|| "Cannot open CAB file")?;
    let mut header = [0u8; 36];
    file.read_exact(&mut header)?;
    if &header[0..4] != b"MSCF" {
        bail!("Not a Microsoft CAB archive");
    }
    let coff_files = u32le(&header[16..20]) as usize;
    let folder_count = u16le(&header[28..30]) as usize;
    let file_count = u16le(&header[30..32]) as usize;
    let flags = u16le(&header[32..34]);
    if flags & 0x0004 != 0 {
        bail!("CAB archives with per-folder reserve fields are not supported");
    }
    if coff_files == 0 || coff_files > 64 * 1024 * 1024 {
        bail!("Invalid CAB file table offset");
    }

    file.seek(SeekFrom::Start(36))?;
    let mut folder_buf = vec![0u8; folder_count * 8];
    file.read_exact(&mut folder_buf)?;
    let folders: Vec<CabFolder> = (0..folder_count)
        .map(|i| {
            let record = &folder_buf[i * 8..i * 8 + 8];
            CabFolder {
                coff_cab_start: u32le(&record[0..4]),
                c_cf_data: u16le(&record[4..6]),
                compression: u16le(&record[6..8]) & 0x000f,
            }
        })
        .collect();
    for folder in &folders {
        if folder.compression > 1 {
            bail!(
                "CAB folder uses unsupported compression method {}. Only store and MSZIP are supported.",
                folder.compression
            );
        }
    }

    file.seek(SeekFrom::Start(coff_files as u64))?;
    let mut table = Vec::new();
    file.take(16 * 1024 * 1024).read_to_end(&mut table)?;
    let mut files = Vec::new();
    let mut offset = 0usize;
    for _ in 0..file_count {
        if offset + 16 > table.len() {
            bail!("Truncated CAB file table");
        }
        let record = &table[offset..offset + 16];
        let size = u32le(&record[0..4]);
        let file_offset = u32le(&record[4..8]);
        let folder_index = u16le(&record[8..10]);
        let date = u16le(&record[10..12]);
        let time = u16le(&record[12..14]);
        offset += 16;
        let name_start = offset;
        while offset < table.len() && table[offset] != 0 {
            offset += 1;
        }
        if offset >= table.len() {
            bail!("Truncated CAB filename");
        }
        let name = String::from_utf8_lossy(&table[name_start..offset]).replace('\\', "/");
        offset += 1;
        files.push(CabFile {
            name,
            size,
            offset: file_offset,
            folder: folder_index,
            modified: format_cab_date(date, time),
        });
    }

    Ok(Cab {
        folders,
        files,
        flags,
    })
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

fn decode_folder(
    cab_path: &str,
    folder: &CabFolder,
    output: &mut File,
    progress: &mut Progress,
    label: &str,
) -> Result<u64> {
    let mut file = File::open(cab_path)?;
    file.seek(SeekFrom::Start(folder.coff_cab_start as u64))?;
    let mut done = 0u64;
    for _ in 0..folder.c_cf_data {
        progress.check_cancelled()?;
        let mut head = [0u8; 8];
        file.read_exact(&mut head)?;
        let cb_data = u16le(&head[0..2]) as usize;
        let cb_uncomp = u16le(&head[2..4]) as usize;
        let mut payload = vec![0u8; cb_data];
        file.read_exact(&mut payload)?;

        match folder.compression {
            0 => {
                output.write_all(&payload)?;
                done += payload.len() as u64;
            }
            1 => {
                if payload.len() < 2 || &payload[..2] != b"CK" {
                    bail!("Invalid MSZIP block in CAB archive");
                }
                let mut decoder = DeflateDecoder::new(&payload[2..]);
                let written = copy_stream(&mut decoder, output)?;
                if written != cb_uncomp as u64 {
                    bail!("MSZIP block size mismatch");
                }
                done += written;
            }
            other => bail!("Unsupported CAB compression method {}", other),
        }
        progress.tick(done, label)?;
    }
    Ok(done)
}

pub fn list(path: &str) -> Result<Vec<FileEntry>> {
    let cab = parse(path)?;
    let archive_size = fs::metadata(path)?.len();
    Ok(cab
        .files
        .into_iter()
        .map(|file| FileEntry {
            name: file.name.rsplit('/').next().unwrap_or(&file.name).to_string(),
            path: file.name,
            size: file.size as u64,
            compressed_size: archive_size,
            method: if cab.flags & 1 != 0 { "CAB".to_string() } else { "CAB".to_string() },
            modified: file.modified,
            crc32: "-".to_string(),
            is_dir: false,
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
    let cab = parse(path)?;
    let temp = unique_temp_dir("cab")?;
    let result = (|| -> Result<()> {
        let mut cache: std::collections::HashMap<u16, std::path::PathBuf> = std::collections::HashMap::new();
        let mut done = 0u64;
        for file in cab.files.iter().filter(|f| matches_selected(selected, &f.name)) {
            progress.check_cancelled()?;
            let folder_index = file.folder;
            if folder_index as usize >= cab.folders.len() {
                bail!("Invalid folder index in CAB archive");
            }
            let decoded = if let Some(p) = cache.get(&folder_index) {
                p.clone()
            } else {
                let p = temp.join(format!("folder-{}.bin", folder_index));
                let mut out = File::create(&p)?;
                decode_folder(path, &cab.folders[folder_index as usize], &mut out, progress, &file.name)?;
                drop(out);
                cache.insert(folder_index, p.clone());
                p
            };
            let target = safe_join(output_dir, &file.name)?;
            let Some(mut out) = open_target(&target, overwrite)? else {
                continue;
            };
            let mut decoded_file = File::open(decoded)?;
            decoded_file.seek(SeekFrom::Start(file.offset as u64))?;
            let mut limited = decoded_file.take(file.size as u64);
            let written = copy_stream(&mut limited, &mut out)?;
            done += written;
            progress.tick(done, &file.name)?;
        }
        Ok(())
    })();
    let _ = fs::remove_dir_all(&temp);
    result
}

pub fn test(path: &str, progress: &mut Progress) -> Result<TestReport> {
    let start = Instant::now();
    let cab = parse(path)?;
    let temp = unique_temp_dir("cab-test")?;
    let mut failures = Vec::new();
    let mut tested = 0usize;
    for (index, folder) in cab.folders.iter().enumerate() {
        let out_path = temp.join(format!("folder-{}.bin", index));
        let mut out = File::create(&out_path)?;
        match decode_folder(path, folder, &mut out, progress, &format!("CAB folder {}", index)) {
            Ok(_) => tested += 1,
            Err(err) => failures.push(format!("Folder {}: {}", index, err)),
        }
    }
    let _ = fs::remove_dir_all(&temp);
    Ok(TestReport {
        ok: failures.is_empty(),
        tested,
        failures,
        elapsed_ms: start.elapsed().as_millis() as u64,
    })
}
