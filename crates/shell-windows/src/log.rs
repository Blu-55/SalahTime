//! Small rotating log file (256 KB, one `.old` backup), identical in shape to the original
//! `Log.cs`: UTC timestamp, level, message. Logging never fails the application.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use chrono::Utc;

const MAX_BYTES: u64 = 256 * 1024;

struct LogState {
    path: Option<PathBuf>,
}

fn state() -> &'static Mutex<LogState> {
    static STATE: OnceLock<Mutex<LogState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(LogState { path: None }))
}

/// Sets the log file that receives subsequent messages.
pub fn configure(path: impl Into<PathBuf>) {
    if let Ok(mut guard) = state().lock() {
        guard.path = Some(path.into());
    }
}

pub fn info(message: &str) {
    write("INFO", message);
}

pub fn warn(message: &str) {
    write("WARN", message);
}

pub fn error(message: &str) {
    write("ERROR", message);
}

fn write(level: &str, message: &str) {
    let Ok(guard) = state().lock() else {
        return;
    };
    let Some(path) = guard.path.as_ref() else {
        return;
    };
    if let Some(directory) = path.parent() {
        let _ = fs::create_dir_all(directory);
    }
    if let Ok(metadata) = fs::metadata(path) {
        if metadata.len() > MAX_BYTES {
            let mut old = path.clone().into_os_string();
            old.push(".old");
            let old = PathBuf::from(old);
            let _ = fs::remove_file(&old);
            let _ = fs::rename(path, &old);
        }
    }
    let line = format!(
        "{}Z {level} {message}\r\n",
        Utc::now().format("%Y-%m-%d %H:%M:%S")
    );
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(line.as_bytes());
    }
}
