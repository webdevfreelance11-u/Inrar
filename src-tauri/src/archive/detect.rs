use anyhow::{Context, Result};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Zip,
    Jar,
    Rar,
    SevenZ,
    Tar,
    TarGz,
    Gz,
    TarBz2,
    Bz2,
    TarXz,
    Xz,
    TarZst,
    Zst,
    Iso,
    Cab,
    Unknown,
}

impl Format {
    pub fn key(self) -> &'static str {
        match self {
            Format::Zip => "zip",
            Format::Jar => "jar",
            Format::Rar => "rar",
            Format::SevenZ => "7z",
            Format::Tar => "tar",
            Format::TarGz => "tar.gz",
            Format::Gz => "gz",
            Format::TarBz2 => "tar.bz2",
            Format::Bz2 => "bz2",
            Format::TarXz => "tar.xz",
            Format::Xz => "xz",
            Format::TarZst => "tar.zst",
            Format::Zst => "zst",
            Format::Iso => "iso",
            Format::Cab => "cab",
            Format::Unknown => "unknown",
        }
    }

    pub fn display(self) -> &'static str {
        match self {
            Format::Jar => "JAR (ZIP)",
            Format::Gz => "GZIP",
            Format::Bz2 => "BZIP2",
            Format::Xz => "XZ",
            Format::Zst => "ZSTD",
            Format::Iso => "ISO 9660",
            Format::Cab => "Microsoft CAB",
            Format::Zip => "ZIP",
            Format::Rar => "RAR",
            Format::SevenZ => "7Z",
            Format::Tar => "TAR",
            Format::TarGz => "TAR.GZ",
            Format::TarBz2 => "TAR.BZ2",
            Format::TarXz => "TAR.XZ",
            Format::TarZst => "TAR.ZST",
            Format::Unknown => "Unknown",
        }
    }

    pub fn is_zip_like(self) -> bool {
        matches!(self, Format::Zip | Format::Jar)
    }

    pub fn is_tar_like(self) -> bool {
        matches!(
            self,
            Format::Tar | Format::TarGz | Format::TarBz2 | Format::TarXz | Format::TarZst
        )
    }

    pub fn is_single_stream(self) -> bool {
        matches!(self, Format::Gz | Format::Bz2 | Format::Xz | Format::Zst)
    }
}

fn read_head(path: &str, len: usize) -> Result<Vec<u8>> {
    let mut file = File::open(path).with_context(|| format!("Cannot open {}", path))?;
    let mut buf = vec![0u8; len];
    let read = file.read(&mut buf)?;
    buf.truncate(read);
    Ok(buf)
}

fn has_tar_magic(head: &[u8]) -> bool {
    head.len() >= 262 && &head[257..262] == b"ustar"
}

fn compressed_starts_with_tar(path: &str, kind: &str) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    let mut buf = [0u8; 512];
    let read = match kind {
        "gz" => {
            let mut decoder = flate2::read::GzDecoder::new(file);
            decoder.read(&mut buf)
        }
        "bz2" => {
            let mut decoder = bzip2::read::BzDecoder::new(file);
            decoder.read(&mut buf)
        }
        "xz" => {
            let mut decoder = xz2::read::XzDecoder::new(file);
            decoder.read(&mut buf)
        }
        "zst" => match zstd::Decoder::new(file) {
            Ok(mut decoder) => decoder.read(&mut buf),
            Err(_) => return false,
        },
        _ => return false,
    };
    match read {
        Ok(n) => has_tar_magic(&buf[..n]),
        Err(_) => false,
    }
}

fn extension(path: &str) -> String {
    Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// Detect the archive format primarily from magic bytes. Extensions are only
/// used to distinguish ZIP-based JAR files and to provide a fallback for old
/// TAR files that do not carry the `ustar` signature.
pub fn detect_format(path: &str) -> Result<Format> {
    let head = read_head(path, 1024)?;
    let ext = extension(path);

    if head.len() >= 4 {
        let m = &head[..4];
        if m == b"PK\x03\x04" || m == b"PK\x05\x06" || m == b"PK\x07\x08" {
            return Ok(if ext == "jar" || ext == "war" {
                Format::Jar
            } else {
                Format::Zip
            });
        }
        if m == b"Rar!" {
            return Ok(Format::Rar);
        }
        if m == b"7z\xBC\xAF" {
            return Ok(Format::SevenZ);
        }
        if m == b"MSCF" {
            return Ok(Format::Cab);
        }
        if &m[..2] == b"\x1F\x8B" {
            return Ok(if compressed_starts_with_tar(path, "gz") {
                Format::TarGz
            } else {
                Format::Gz
            });
        }
        if &m[..3] == b"BZh" {
            return Ok(if compressed_starts_with_tar(path, "bz2") {
                Format::TarBz2
            } else {
                Format::Bz2
            });
        }
        if head.len() >= 6 && &head[..6] == b"\xFD7zXZ\x00" {
            return Ok(if compressed_starts_with_tar(path, "xz") {
                Format::TarXz
            } else {
                Format::Xz
            });
        }
        if m == b"\x28\xB5\x2F\xFD" {
            return Ok(if compressed_starts_with_tar(path, "zst") {
                Format::TarZst
            } else {
                Format::Zst
            });
        }
    }

    if has_tar_magic(&head) {
        return Ok(Format::Tar);
    }

    // ISO 9660 primary volume descriptor lives at sector 16 (offset 32768).
    if let Ok(mut file) = File::open(path) {
        if file.seek(SeekFrom::Start(32768)).is_ok() {
            let mut sig = [0u8; 5];
            if file.read_exact(&mut sig).is_ok() && &sig == b"CD001" {
                return Ok(Format::Iso);
            }
        }
    }

    // Fallback for ancient TAR variants without the ustar marker.
    match ext.as_str() {
        "tar" => Ok(Format::Tar),
        "tgz" => Ok(Format::TarGz),
        "tbz" | "tbz2" => Ok(Format::TarBz2),
        "txz" => Ok(Format::TarXz),
        "tzst" => Ok(Format::TarZst),
        "gz" => Ok(Format::Gz),
        "bz2" => Ok(Format::Bz2),
        "xz" => Ok(Format::Xz),
        "zst" => Ok(Format::Zst),
        _ => Ok(Format::Unknown),
    }
}
