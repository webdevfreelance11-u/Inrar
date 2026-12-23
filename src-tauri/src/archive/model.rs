use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub compressed_size: u64,
    pub method: String,
    pub modified: String,
    pub crc32: String,
    pub is_dir: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchiveInfo {
    pub path: String,
    pub format: String,
    pub file_size: u64,
    pub entries: usize,
    pub total_size: u64,
    pub packed_size: u64,
    pub ratio: f64,
    pub comment: String,
    pub encrypted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestReport {
    pub ok: bool,
    pub tested: usize,
    pub failures: Vec<String>,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilePreview {
    pub name: String,
    pub mime: String,
    pub is_text: bool,
    pub text: String,
    pub base64: String,
    pub size: u64,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProgressPayload {
    pub job_id: String,
    pub phase: String,
    pub percent: f64,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub speed_bps: f64,
    pub elapsed_ms: u64,
    pub remaining_ms: u64,
    pub current: String,
    pub status: String,
    pub message: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExtractOptions {
    pub archive_path: String,
    pub output_dir: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub entries: Vec<String>,
    #[serde(default = "default_overwrite")]
    pub overwrite: String,
    #[serde(default)]
    pub create_archive_folder: bool,
    #[serde(default)]
    pub job_id: String,
}

fn default_overwrite() -> String {
    "ask".to_string()
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateOptions {
    pub paths: Vec<String>,
    pub output: String,
    pub format: String,
    #[serde(default = "default_level")]
    pub compression_level: i32,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub split_volumes: u64,
    #[serde(default)]
    pub append: bool,
    /// Folder inside the archive where new entries are placed (forward slashes).
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub job_id: String,
}

fn default_level() -> i32 {
    6
}
