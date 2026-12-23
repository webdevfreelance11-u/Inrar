use crate::archive::detect::Format;
use crate::archive::engine::ProgressReader;
use crate::archive::model::{FileEntry, TestReport};
use crate::archive::progress::Progress;
use crate::archive::safe::{clean_relative, copy_stream, open_target};
use anyhow::{bail, Result};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::time::Instant;

enum StreamDecoder<R: Read> {
    Gz(flate2::read::GzDecoder<R>),
    Bz2(bzip2::read::BzDecoder<R>),
    Xz(xz2::read::XzDecoder<R>),
    Zst(zstd::stream::Decoder<'static, std::io::BufReader<R>>),
}

impl<R: Read> Read for StreamDecoder<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            StreamDecoder::Gz(d) => d.read(buf),
            StreamDecoder::Bz2(d) => d.read(buf),
            StreamDecoder::Xz(d) => d.read(buf),
            StreamDecoder::Zst(d) => d.read(buf),
        }
    }
}

fn decoder(path: &str, format: Format) -> Result<StreamDecoder<File>> {
    let file = File::open(path)?;
    Ok(match format {
        Format::Gz => StreamDecoder::Gz(flate2::read::GzDecoder::new(file)),
        Format::Bz2 => StreamDecoder::Bz2(bzip2::read::BzDecoder::new(file)),
        Format::Xz => StreamDecoder::Xz(xz2::read::XzDecoder::new(file)),
        Format::Zst => StreamDecoder::Zst(zstd::stream::Decoder::new(file)?),
        _ => bail!("Not a single-stream format"),
    })
}

fn output_name(path: &str, format: Format) -> String {
    let p = Path::new(path);
    let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
    let suffix = match format {
        Format::Gz => ".gz",
        Format::Bz2 => ".bz2",
        Format::Xz => ".xz",
        Format::Zst => ".zst",
        _ => "",
    };
    name.strip_suffix(suffix).unwrap_or(&name).to_string()
}

fn method(format: Format) -> &'static str {
    match format {
        Format::Gz => "gzip",
        Format::Bz2 => "bzip2",
        Format::Xz => "xz",
        Format::Zst => "zstd",
        _ => "stream",
    }
}

fn stream_size(path: &str, format: Format) -> Result<u64> {
    let mut decoder = decoder(path, format)?;
    let mut buffer = vec![0u8; 128 * 1024];
    let mut total = 0u64;
    loop {
        let read = decoder.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        total += read as u64;
    }
    Ok(total)
}

pub fn list(path: &str, format: Format) -> Result<Vec<FileEntry>> {
    let name = output_name(path, format);
    let size = stream_size(path, format).unwrap_or(0);
    Ok(vec![FileEntry {
        name: name.clone(),
        path: name,
        size,
        compressed_size: std::fs::metadata(path)?.len(),
        method: method(format).to_string(),
        modified: "-".to_string(),
        crc32: "-".to_string(),
        is_dir: false,
    }])
}

pub fn extract(
    path: &str,
    output_dir: &Path,
    format: Format,
    overwrite: &str,
    progress: &mut Progress,
) -> Result<()> {
    let name = output_name(path, format);
    let target = clean_relative(&name)?;
    let target = output_dir.join(target);
    let Some(mut out) = open_target(&target, overwrite)? else {
        return Ok(());
    };
    let decoder = decoder(path, format)?;
    let mut reader = ProgressReader::new(decoder, progress, name, 0);
    copy_stream(&mut reader, &mut out)?;
    out.flush()?;
    Ok(())
}

pub fn test(path: &str, format: Format, progress: &mut Progress) -> Result<TestReport> {
    let start = Instant::now();
    let name = output_name(path, format);
    let decoder = decoder(path, format)?;
    let mut reader = ProgressReader::new(decoder, progress, name, 0);
    let mut sink = std::io::sink();
    copy_stream(&mut reader, &mut sink)?;
    Ok(TestReport {
        ok: true,
        tested: 1,
        failures: Vec::new(),
        elapsed_ms: start.elapsed().as_millis() as u64,
    })
}
