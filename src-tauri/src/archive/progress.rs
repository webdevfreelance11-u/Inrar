use crate::archive::model::ProgressPayload;
use anyhow::bail;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use tauri::Emitter;

static JOBS: OnceLock<Mutex<HashMap<String, Arc<AtomicBool>>>> = OnceLock::new();

fn jobs() -> &'static Mutex<HashMap<String, Arc<AtomicBool>>> {
    JOBS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn register_job(job_id: &str) -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));
    if let Ok(mut map) = jobs().lock() {
        map.insert(job_id.to_string(), flag.clone());
    }
    flag
}

pub fn unregister_job(job_id: &str) {
    if let Ok(mut map) = jobs().lock() {
        map.remove(job_id);
    }
}

pub fn cancel_job(job_id: &str) {
    if let Ok(map) = jobs().lock() {
        if let Some(flag) = map.get(job_id) {
            flag.store(true, Ordering::SeqCst);
        }
    }
}

pub fn is_cancelled(job_id: &str) -> bool {
    jobs()
        .lock()
        .ok()
        .and_then(|map| map.get(job_id).map(|f| f.load(Ordering::SeqCst)))
        .unwrap_or(false)
}

pub struct Progress {
    app: tauri::AppHandle,
    job_id: String,
    phase: &'static str,
    total: u64,
    start: Instant,
    flag: Arc<AtomicBool>,
    last_emit_ms: u64,
    last_percent: f64,
}

impl Progress {
    pub fn new(app: &tauri::AppHandle, job_id: &str, phase: &'static str) -> Self {
        Self {
            app: app.clone(),
            job_id: job_id.to_string(),
            phase,
            total: 0,
            start: Instant::now(),
            flag: register_job(job_id),
            last_emit_ms: 0,
            last_percent: -1.0,
        }
    }

    pub fn set_total(&mut self, total: u64) {
        self.total = total;
    }

    pub fn check_cancelled(&self) -> anyhow::Result<()> {
        if self.flag.load(Ordering::SeqCst) {
            bail!("__CANCELLED__");
        }
        Ok(())
    }

    pub fn tick(&mut self, bytes_done: u64, current: &str) -> anyhow::Result<()> {
        self.check_cancelled()?;
        let elapsed_ms = self.start.elapsed().as_millis() as u64;
        let percent = if self.total == 0 {
            0.0
        } else {
            (bytes_done as f64 / self.total as f64 * 100.0).min(100.0)
        };
        if elapsed_ms.saturating_sub(self.last_emit_ms) < 80 && (percent - self.last_percent).abs() < 1.0 {
            return Ok(());
        }
        self.last_emit_ms = elapsed_ms;
        self.last_percent = percent;
        self.emit("running", percent, bytes_done, current, "");
        Ok(())
    }

    pub fn finish(&mut self, status: &str, message: &str) {
        let done = if status == "done" {
            self.total
        } else {
            self.last_bytes()
        };
        self.emit(status, if status == "done" { 100.0 } else { self.last_percent }, done, "", message);
        unregister_job(&self.job_id);
    }

    fn last_bytes(&self) -> u64 {
        if self.total == 0 || self.last_percent < 0.0 {
            return 0;
        }
        ((self.last_percent / 100.0) * self.total as f64) as u64
    }

    fn emit(&self, status: &str, percent: f64, bytes_done: u64, current: &str, message: &str) {
        let elapsed_ms = self.start.elapsed().as_millis() as u64;
        let speed_bps = if elapsed_ms > 0 {
            bytes_done as f64 / (elapsed_ms as f64 / 1000.0)
        } else {
            0.0
        };
        let remaining_ms = if speed_bps > 0.0 && bytes_done < self.total {
            ((self.total - bytes_done) as f64 / speed_bps * 1000.0) as u64
        } else {
            0
        };
        let payload = ProgressPayload {
            job_id: self.job_id.clone(),
            phase: self.phase.to_string(),
            percent,
            bytes_done,
            bytes_total: self.total,
            speed_bps,
            elapsed_ms,
            remaining_ms,
            current: current.to_string(),
            status: status.to_string(),
            message: message.to_string(),
        };
        let _ = self.app.emit("progress", payload);
    }
}
